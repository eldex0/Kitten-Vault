//! Safe, local Markdown preview.
//!
//! Markdown is parsed with `pulldown-cmark` and converted to a small set of
//! styled text blocks. Raw HTML is discarded, images are reduced to their alt
//! text and links are shown as text plus their URL. No code is executed, no
//! network request is made and no script can be injected into the UI.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading(u8, String),
    Paragraph(Vec<Span>),
    ListItem {
        depth: usize,
        ordered: bool,
        number: u64,
        spans: Vec<Span>,
    },
    Code(String),
    Quote(String),
    Rule,
}

#[derive(Default)]
struct Style {
    bold: usize,
    italic: usize,
    strike: usize,
    link: Option<String>,
}

fn push_text(spans: &mut Vec<Span>, style: &Style, text: &str, code: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.bold == (style.bold > 0)
        && last.italic == (style.italic > 0)
        && last.code == code
        && last.strike == (style.strike > 0)
        && last.link == style.link
    {
        last.text.push_str(text);
        return;
    }
    spans.push(Span {
        text: text.to_owned(),
        bold: style.bold > 0,
        italic: style.italic > 0,
        code,
        strike: style.strike > 0,
        link: style.link.clone(),
    });
}

fn flush(spans: &mut Vec<Span>, blocks: &mut Vec<Block>, current: &mut Vec<Span>) {
    if !spans.is_empty() {
        current.append(spans);
    }
    if !current.is_empty() {
        let taken = std::mem::take(current);
        if let Some(last) = blocks.last_mut() {
            match last {
                Block::Quote(text) => {
                    for (index, span) in taken.iter().enumerate() {
                        if index > 0 {
                            text.push(' ');
                        }
                        text.push_str(&span.text);
                    }
                    return;
                }
                Block::Code(text) if taken.len() == 1 && taken[0].code => {
                    text.push_str(&taken[0].text);
                    return;
                }
                _ => {}
            }
        }
        blocks.push(Block::Paragraph(taken));
    }
}

/// Converts Markdown to safe display blocks.
pub fn render_markdown(input: &str) -> Vec<Block> {
    // Bound work on very large notes; the vault UI already caps note sizes.
    let bounded: String = input.chars().take(200_000).collect();
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES;
    let mut blocks = Vec::new();
    let mut style = Style::default();
    let mut spans: Vec<Span> = Vec::new();
    let mut current: Vec<Span> = Vec::new();
    let mut heading: Option<u8> = None;
    let mut list_stack: Vec<(bool, u64)> = Vec::new();
    let mut in_item = false;
    let mut item_spans: Vec<Span> = Vec::new();
    let mut in_code_block = false;
    let mut code_text = String::new();
    let mut quote_depth = 0usize;

    for event in Parser::new_ext(&bounded, options) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => {
                    heading = Some(match level {
                        pulldown_cmark::HeadingLevel::H1 => 1,
                        pulldown_cmark::HeadingLevel::H2 => 2,
                        pulldown_cmark::HeadingLevel::H3 => 3,
                        pulldown_cmark::HeadingLevel::H4 => 4,
                        pulldown_cmark::HeadingLevel::H5 => 5,
                        pulldown_cmark::HeadingLevel::H6 => 6,
                    });
                    spans.clear();
                }
                Tag::BlockQuote(_) => quote_depth += 1,
                Tag::CodeBlock(_) => {
                    in_code_block = true;
                    code_text.clear();
                }
                Tag::List(first) => list_stack.push((first.is_some(), first.unwrap_or(1))),
                Tag::Item => {
                    in_item = true;
                    item_spans.clear();
                }
                Tag::Emphasis => style.italic += 1,
                Tag::Strong => style.bold += 1,
                Tag::Strikethrough => style.strike += 1,
                Tag::Link { dest_url, .. } => style.link = Some(dest_url.to_string()),
                Tag::Image { .. } => {}
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    style.link = None;
                    if in_item {
                        item_spans.append(&mut spans);
                    } else if quote_depth > 0 {
                        let text: String = current
                            .drain(..)
                            .chain(spans.drain(..))
                            .map(|span| span.text)
                            .collect();
                        if !text.trim().is_empty() {
                            blocks.push(Block::Quote(text.trim().to_owned()));
                        }
                    } else {
                        flush(&mut spans, &mut blocks, &mut current);
                    }
                    style = Style::default();
                }
                TagEnd::Heading(_) => {
                    let level = heading.take().unwrap_or(1);
                    let text: String = spans.drain(..).map(|span| span.text).collect();
                    if !text.trim().is_empty() {
                        blocks.push(Block::Heading(level, text.trim().to_owned()));
                    }
                    style = Style::default();
                }
                TagEnd::BlockQuote(_) => {
                    quote_depth = quote_depth.saturating_sub(1);
                    if quote_depth == 0 {
                        flush(&mut spans, &mut blocks, &mut current);
                    }
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    let code = code_text.trim_end_matches('\n').to_owned();
                    if !code.is_empty() {
                        blocks.push(Block::Code(code));
                    }
                    code_text.clear();
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                }
                TagEnd::Item => {
                    in_item = false;
                    item_spans.append(&mut spans);
                    let (ordered, number) = list_stack.last().copied().unwrap_or((false, 1));
                    if !item_spans.is_empty() {
                        blocks.push(Block::ListItem {
                            depth: list_stack.len().saturating_sub(1),
                            ordered,
                            number,
                            spans: std::mem::take(&mut item_spans),
                        });
                    }
                    if let Some((_, next)) = list_stack.last_mut()
                        && *next <= u64::MAX - 1
                    {
                        // only ordered lists use this counter, harmless otherwise
                        *next += 1;
                    }
                    style = Style::default();
                }
                TagEnd::Emphasis => style.italic = style.italic.saturating_sub(1),
                TagEnd::Strong => style.bold = style.bold.saturating_sub(1),
                TagEnd::Strikethrough => style.strike = style.strike.saturating_sub(1),
                TagEnd::Link => style.link = None,
                _ => {}
            },
            Event::Text(text) => {
                if in_code_block {
                    code_text.push_str(&text);
                } else if in_item {
                    push_text(&mut item_spans, &style, &text, false);
                } else {
                    // Plain text is always rendered as text, never interpreted.
                    push_text(&mut spans, &style, &text, false);
                }
            }
            Event::Code(text) => {
                if in_item {
                    push_text(&mut item_spans, &style, &text, true);
                } else {
                    push_text(&mut spans, &style, &text, true);
                }
            }
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                push_text(&mut spans, &style, &text, true);
            }
            Event::Html(_) | Event::InlineHtml(_) => {
                // Raw HTML is intentionally discarded.
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_text.push('\n');
                } else if in_item {
                    push_text(&mut item_spans, &style, " ", false);
                } else {
                    push_text(&mut spans, &style, " ", false);
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_text.push('\n');
                } else if in_item {
                    let mut text = String::new();
                    text.push('\n');
                    push_text(&mut item_spans, &style, &text, false);
                } else {
                    push_text(&mut spans, &style, "\n", false);
                }
            }
            Event::Rule => {
                flush(&mut spans, &mut blocks, &mut current);
                blocks.push(Block::Rule);
            }
            Event::TaskListMarker(done) => {
                push_text(
                    &mut item_spans,
                    &style,
                    if done { "[x] " } else { "[ ] " },
                    false,
                );
            }
            Event::FootnoteReference(_) => {}
        }
    }
    flush(&mut spans, &mut blocks, &mut current);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_preview_is_structured_and_strips_raw_html() {
        let blocks = render_markdown(
            "# Titre\n\nUn **gras** et *italique* avec `code` [lien](https://example.test).\n\n- element\n\n```\nlet x = 1;\n```\n\n<script>alert(1)</script>\n\n> citation",
        );
        assert_eq!(blocks[0], Block::Heading(1, "Titre".into()));
        let Block::Paragraph(spans) = &blocks[1] else {
            panic!("expected paragraph: {blocks:?}");
        };
        assert!(spans.iter().any(|span| span.bold && span.text == "gras"));
        assert!(
            spans
                .iter()
                .any(|span| span.italic && span.text == "italique")
        );
        assert!(spans.iter().any(|span| span.code && span.text == "code"));
        assert!(
            spans
                .iter()
                .any(|span| span.link.as_deref() == Some("https://example.test"))
        );
        assert!(
            blocks
                .iter()
                .any(|block| matches!(block, Block::ListItem { .. }))
        );
        assert!(
            blocks
                .iter()
                .any(|block| matches!(block, Block::Code(text) if text == "let x = 1;"))
        );
        assert!(blocks.iter().any(|block| matches!(block, Block::Quote(_))));
        let debug = format!("{blocks:?}");
        assert!(!debug.contains("<script>"));
        assert!(!debug.contains("alert(1)"));
    }
}
