//! Arabic and Urdu shaping for egui, which has no bidi or shaping engine.
//!
//! Logical Unicode is converted to contextual presentation forms, then shown
//! in visual order by reversing the line and restoring left-to-right runs.

const LAM: char = '\u{0644}';

struct Forms {
    iso: char,
    fin: Option<char>,
    ini: Option<char>,
    med: Option<char>,
}

fn single(iso: char) -> Forms {
    Forms {
        iso,
        fin: None,
        ini: None,
        med: None,
    }
}

fn right_joining(iso: char, fin: char) -> Forms {
    Forms {
        iso,
        fin: Some(fin),
        ini: None,
        med: None,
    }
}

fn forms(c: char) -> Option<Forms> {
    let (iso, fin, ini, med) = match c {
        '\u{0621}' => return Some(single('\u{FE80}')), // hamza
        '\u{0622}' => ('\u{FE81}', Some('\u{FE82}'), None, None), // alef madda
        '\u{0623}' => ('\u{FE83}', Some('\u{FE84}'), None, None), // alef hamza above
        '\u{0624}' => ('\u{FE85}', Some('\u{FE86}'), None, None), // waw hamza
        '\u{0625}' => ('\u{FE87}', Some('\u{FE88}'), None, None), // alef hamza below
        '\u{0626}' => (
            '\u{FE89}',
            Some('\u{FE8A}'),
            Some('\u{FE8B}'),
            Some('\u{FE8C}'),
        ),
        '\u{0627}' => ('\u{FE8D}', Some('\u{FE8E}'), None, None), // alef
        '\u{0628}' => (
            '\u{FE8F}',
            Some('\u{FE90}'),
            Some('\u{FE91}'),
            Some('\u{FE92}'),
        ),
        '\u{0629}' => ('\u{FE93}', Some('\u{FE94}'), None, None), // ta marbuta
        '\u{062A}' => (
            '\u{FE95}',
            Some('\u{FE96}'),
            Some('\u{FE97}'),
            Some('\u{FE98}'),
        ),
        '\u{062B}' => (
            '\u{FE99}',
            Some('\u{FE9A}'),
            Some('\u{FE9B}'),
            Some('\u{FE9C}'),
        ),
        '\u{062C}' => (
            '\u{FE9D}',
            Some('\u{FE9E}'),
            Some('\u{FE9F}'),
            Some('\u{FEA0}'),
        ),
        '\u{062D}' => (
            '\u{FEA1}',
            Some('\u{FEA2}'),
            Some('\u{FEA3}'),
            Some('\u{FEA4}'),
        ),
        '\u{062E}' => (
            '\u{FEA5}',
            Some('\u{FEA6}'),
            Some('\u{FEA7}'),
            Some('\u{FEA8}'),
        ),
        '\u{062F}' => ('\u{FEA9}', Some('\u{FEAA}'), None, None),
        '\u{0630}' => ('\u{FEAB}', Some('\u{FEAC}'), None, None),
        '\u{0631}' => ('\u{FEAD}', Some('\u{FEAE}'), None, None),
        '\u{0632}' => ('\u{FEAF}', Some('\u{FEB0}'), None, None),
        '\u{0633}' => (
            '\u{FEB1}',
            Some('\u{FEB2}'),
            Some('\u{FEB3}'),
            Some('\u{FEB4}'),
        ),
        '\u{0634}' => (
            '\u{FEB5}',
            Some('\u{FEB6}'),
            Some('\u{FEB7}'),
            Some('\u{FEB8}'),
        ),
        '\u{0635}' => (
            '\u{FEB9}',
            Some('\u{FEBA}'),
            Some('\u{FEBB}'),
            Some('\u{FEBC}'),
        ),
        '\u{0636}' => (
            '\u{FEBD}',
            Some('\u{FEBE}'),
            Some('\u{FEBF}'),
            Some('\u{FEC0}'),
        ),
        '\u{0637}' => (
            '\u{FEC1}',
            Some('\u{FEC2}'),
            Some('\u{FEC3}'),
            Some('\u{FEC4}'),
        ),
        '\u{0638}' => (
            '\u{FEC5}',
            Some('\u{FEC6}'),
            Some('\u{FEC7}'),
            Some('\u{FEC8}'),
        ),
        '\u{0639}' => (
            '\u{FEC9}',
            Some('\u{FECA}'),
            Some('\u{FECB}'),
            Some('\u{FECC}'),
        ),
        '\u{063A}' => (
            '\u{FECD}',
            Some('\u{FECE}'),
            Some('\u{FECF}'),
            Some('\u{FED0}'),
        ),
        '\u{0641}' => (
            '\u{FED1}',
            Some('\u{FED2}'),
            Some('\u{FED3}'),
            Some('\u{FED4}'),
        ),
        '\u{0642}' => (
            '\u{FED5}',
            Some('\u{FED6}'),
            Some('\u{FED7}'),
            Some('\u{FED8}'),
        ),
        '\u{0643}' => (
            '\u{FED9}',
            Some('\u{FEDA}'),
            Some('\u{FEDB}'),
            Some('\u{FEDC}'),
        ),
        '\u{0644}' => (
            '\u{FEDD}',
            Some('\u{FEDE}'),
            Some('\u{FEDF}'),
            Some('\u{FEE0}'),
        ),
        '\u{0645}' => (
            '\u{FEE1}',
            Some('\u{FEE2}'),
            Some('\u{FEE3}'),
            Some('\u{FEE4}'),
        ),
        '\u{0646}' => (
            '\u{FEE5}',
            Some('\u{FEE6}'),
            Some('\u{FEE7}'),
            Some('\u{FEE8}'),
        ),
        '\u{0647}' => (
            '\u{FEE9}',
            Some('\u{FEEA}'),
            Some('\u{FEEB}'),
            Some('\u{FEEC}'),
        ),
        '\u{0648}' => ('\u{FEED}', Some('\u{FEEE}'), None, None),
        '\u{0649}' => ('\u{FEEF}', Some('\u{FEF0}'), None, None),
        '\u{064A}' => (
            '\u{FEF1}',
            Some('\u{FEF2}'),
            Some('\u{FEF3}'),
            Some('\u{FEF4}'),
        ),
        // Persian and Urdu letters
        '\u{0679}' => (
            '\u{FB66}',
            Some('\u{FB67}'),
            Some('\u{FB68}'),
            Some('\u{FB69}'),
        ), // ٹ
        '\u{067E}' => (
            '\u{FB56}',
            Some('\u{FB57}'),
            Some('\u{FB58}'),
            Some('\u{FB59}'),
        ), // پ
        '\u{0686}' => (
            '\u{FB7A}',
            Some('\u{FB7B}'),
            Some('\u{FB7C}'),
            Some('\u{FB7D}'),
        ), // چ
        '\u{0688}' => ('\u{FB88}', Some('\u{FB89}'), None, None), // ڈ
        '\u{0691}' => ('\u{FB8C}', Some('\u{FB8D}'), None, None), // ڑ
        '\u{0698}' => ('\u{FB8A}', Some('\u{FB8B}'), None, None), // ژ
        '\u{06A9}' => (
            '\u{FB8E}',
            Some('\u{FB8F}'),
            Some('\u{FB90}'),
            Some('\u{FB91}'),
        ), // ک
        '\u{06AF}' => (
            '\u{FB92}',
            Some('\u{FB93}'),
            Some('\u{FB94}'),
            Some('\u{FB95}'),
        ), // گ
        '\u{06BA}' => ('\u{FB9E}', Some('\u{FB9F}'), None, None), // ں
        '\u{06BE}' => (
            '\u{FBAA}',
            Some('\u{FBAB}'),
            Some('\u{FBAC}'),
            Some('\u{FBAD}'),
        ), // ھ
        '\u{06C1}' => (
            '\u{FBA6}',
            Some('\u{FBA7}'),
            Some('\u{FBA8}'),
            Some('\u{FBA9}'),
        ), // ہ
        '\u{06CC}' => (
            '\u{FBFC}',
            Some('\u{FBFD}'),
            Some('\u{FBFE}'),
            Some('\u{FBFF}'),
        ), // ی
        '\u{06D2}' => ('\u{FBAE}', Some('\u{FBAF}'), None, None), // ے
        _ => return None,
    };
    let _ = right_joining;
    Some(Forms { iso, fin, ini, med })
}

fn is_transparent(c: char) -> bool {
    matches!(
        c as u32,
        0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06ED
            | 0x0640
    )
}

fn connects_next(c: char) -> bool {
    forms(c).is_some_and(|f| f.ini.is_some())
}

fn prev_base(chars: &[char], index: usize) -> Option<char> {
    let mut i = index;
    while i > 0 {
        i -= 1;
        if !is_transparent(chars[i]) {
            return Some(chars[i]);
        }
    }
    None
}

fn next_base(chars: &[char], index: usize) -> Option<char> {
    let mut i = index + 1;
    while i < chars.len() {
        if !is_transparent(chars[i]) {
            return Some(chars[i]);
        }
        i += 1;
    }
    None
}

pub fn reshape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if is_transparent(c) {
            out.push(c);
            i += 1;
            continue;
        }
        // Lam followed by alef becomes a ligature.
        if c == LAM
            && let Some(next) = next_base(&chars, i)
        {
            let ligature = match next {
                '\u{0622}' => Some(('\u{FEF5}', '\u{FEF6}')),
                '\u{0623}' => Some(('\u{FEF7}', '\u{FEF8}')),
                '\u{0625}' => Some(('\u{FEF9}', '\u{FEFA}')),
                '\u{0627}' => Some(('\u{FEFB}', '\u{FEFC}')),
                _ => None,
            };
            if let Some((iso, fin)) = ligature {
                let connects = prev_base(&chars, i).is_some_and(connects_next);
                out.push(if connects { fin } else { iso });
                i += 1;
                while i < chars.len() && is_transparent(chars[i]) {
                    out.push(chars[i]);
                    i += 1;
                }
                i += 1;
                continue;
            }
        }
        if let Some(f) = forms(c) {
            let connect_prev = prev_base(&chars, i).is_some_and(connects_next);
            let connect_next = next_base(&chars, i)
                .is_some_and(|next| forms(next).is_some_and(|f| f.fin.is_some()));
            let glyph = match (connect_prev, connect_next) {
                (false, false) => Some(f.iso),
                (true, false) => f.fin,
                (false, true) => f.ini,
                (true, true) => f.med,
            };
            out.push(glyph.unwrap_or(f.iso));
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

fn is_rtl_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
    )
}

fn is_ltr_run_char(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(
            c,
            '.' | ','
                | ':'
                | ';'
                | '/'
                | '\\'
                | '-'
                | '_'
                | '+'
                | '='
                | '@'
                | '#'
                | '%'
                | '&'
                | '*'
                | '!'
                | '?'
                | '$'
                | '\''
                | '"'
                | '~'
                | '^'
                | '`'
                | '|'
        )
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '«' => '»',
        '»' => '«',
        '<' => '>',
        '>' => '<',
        _ => c,
    }
}

/// Shapes right-to-left text and returns the visual order expected by an
/// egui renderer that draws characters from left to right.
pub fn display(text: &str) -> String {
    if !text.chars().any(is_rtl_char) {
        return text.to_owned();
    }
    let shaped = reshape(text);
    let mut chars: Vec<char> = shaped.chars().rev().map(mirror).collect();
    // Restore the internal order of Latin and digit runs (numbers, URLs, dates).
    let mut index = 0;
    while index < chars.len() {
        if is_ltr_run_char(chars[index]) {
            let mut end = index;
            while end < chars.len() && is_ltr_run_char(chars[end]) {
                end += 1;
            }
            chars[index..end].reverse();
            index = end;
        } else {
            index += 1;
        }
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_isolated_initial_medial_final_forms() {
        // Arabic letters are isolated outside a word.
        assert_eq!(reshape("ب"), "\u{FE8F}");
        // "سلام": seen initial, lam-alef final ligature, meem isolated.
        assert_eq!(reshape("سلام"), "\u{FEB3}\u{FEFC}\u{FEE1}");
        // "كتب": kaf initial, ta medial, ba final.
        assert_eq!(reshape("كتب"), "\u{FEDB}\u{FE98}\u{FE90}");
    }

    #[test]
    fn shapes_lam_alef_ligature() {
        assert_eq!(reshape("لا"), "\u{FEFB}");
        assert_eq!(reshape("بلا"), "\u{FE91}\u{FEFC}");
    }

    #[test]
    fn visual_order_keeps_numbers_left_to_right() {
        let visual = display("30 دن");
        // Reversed for right-to-left display, with "30" restored in reading order.
        assert_eq!(visual, "\u{FEE5}\u{FEA9} 30");
        assert!(display("Kitten Vault").eq("Kitten Vault"));
        assert!(display("مرحبا").chars().next().unwrap() as u32 >= 0xFE70);
    }

    #[test]
    fn shapes_urdu_letters() {
        assert_eq!(reshape("ٹ"), "\u{FB66}");
        assert_eq!(reshape("گ"), "\u{FB92}");
        assert_eq!(reshape("ے"), "\u{FBAE}");
    }
}
