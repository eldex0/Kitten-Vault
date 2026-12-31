//! Offline interface translations. Vault contents stay untouched.
//!
//! Source strings are French. Catalogs live in `assets/locales/<code>.json`.

use std::collections::HashMap;
use std::sync::OnceLock;

use kitten_vault::LANGUAGES;

const CATALOG_FILES: [(&str, &str); LANGUAGES.len() - 1] = [
    ("en", include_str!("../assets/locales/en.json")),
    ("zh", include_str!("../assets/locales/zh.json")),
    ("hi", include_str!("../assets/locales/hi.json")),
    ("es", include_str!("../assets/locales/es.json")),
    ("ar", include_str!("../assets/locales/ar.json")),
    ("bn", include_str!("../assets/locales/bn.json")),
    ("pt", include_str!("../assets/locales/pt.json")),
    ("id", include_str!("../assets/locales/id.json")),
    ("ur", include_str!("../assets/locales/ur.json")),
    ("de", include_str!("../assets/locales/de.json")),
    ("it", include_str!("../assets/locales/it.json")),
    ("nl", include_str!("../assets/locales/nl.json")),
    ("da", include_str!("../assets/locales/da.json")),
    ("sv", include_str!("../assets/locales/sv.json")),
    ("nb", include_str!("../assets/locales/nb.json")),
    ("fi", include_str!("../assets/locales/fi.json")),
    ("pl", include_str!("../assets/locales/pl.json")),
    ("cs", include_str!("../assets/locales/cs.json")),
    ("sk", include_str!("../assets/locales/sk.json")),
    ("sl", include_str!("../assets/locales/sl.json")),
    ("hu", include_str!("../assets/locales/hu.json")),
    ("bg", include_str!("../assets/locales/bg.json")),
    ("uk", include_str!("../assets/locales/uk.json")),
    ("ru", include_str!("../assets/locales/ru.json")),
    ("tr", include_str!("../assets/locales/tr.json")),
    ("ja", include_str!("../assets/locales/ja.json")),
    ("ko", include_str!("../assets/locales/ko.json")),
    ("ca", include_str!("../assets/locales/ca.json")),
    ("th", include_str!("../assets/locales/th.json")),
];

fn catalogs() -> &'static HashMap<String, HashMap<String, String>> {
    static CATALOGS: OnceLock<HashMap<String, HashMap<String, String>>> = OnceLock::new();
    CATALOGS.get_or_init(|| {
        let mut all = HashMap::new();
        for (code, raw) in CATALOG_FILES {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
                continue;
            };
            let inner = value
                .get(code)
                .and_then(serde_json::Value::as_object)
                .cloned()
                .or_else(|| value.as_object().cloned())
                .unwrap_or_default();
            let mut messages = HashMap::new();
            for (source, translated) in inner {
                if let Some(text) = translated.as_str() {
                    messages.insert(source, text.to_owned());
                }
            }
            all.insert((*code).to_owned(), messages);
        }
        all
    })
}

fn raw(code: &str, source: &str) -> String {
    if code == "fr" {
        return source.to_owned();
    }
    catalogs()
        .get(code)
        .and_then(|messages| messages.get(source))
        .cloned()
        .unwrap_or_else(|| source.to_owned())
}

/// Translates a French source string and shapes right-to-left scripts.
/// Unknown strings fall back to the source.
pub fn t(code: &str, source: &str) -> String {
    if is_rtl(code) {
        crate::rtl::display(&raw(code, source))
    } else {
        raw(code, source)
    }
}

/// Translates a template, replaces each `{}` with the next argument, then
/// shapes right-to-left scripts.
pub fn tf(code: &str, source: &str, args: &[&str]) -> String {
    let mut text = raw(code, source);
    for arg in args {
        if let Some(index) = text.find("{}") {
            text.replace_range(index..index + 2, arg);
        }
    }
    if is_rtl(code) {
        crate::rtl::display(&text)
    } else {
        text
    }
}

pub fn language_name(code: &str) -> &'static str {
    LANGUAGES
        .iter()
        .find(|(candidate, _)| *candidate == code)
        .map_or("English", |(_, name)| *name)
}

pub fn is_rtl(code: &str) -> bool {
    matches!(code, "ar" | "ur")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_catalog_covers_the_same_keys_and_keeps_placeholders() {
        let reference = catalogs().get("en").expect("English catalog");
        assert_eq!(catalogs().len(), LANGUAGES.len() - 1);
        assert!(!reference.is_empty());
        for (code, _) in LANGUAGES.into_iter().filter(|(code, _)| *code != "fr") {
            let messages = catalogs().get(code).expect("catalog present");
            assert_eq!(messages.len(), reference.len(), "{code}");
            for (source, english) in reference {
                let translated = messages
                    .get(source)
                    .unwrap_or_else(|| panic!("{code} misses {source:?} (en: {english:?})"));
                assert!(
                    !translated.trim().is_empty(),
                    "{code} has an empty translation for {source:?}"
                );
                assert_eq!(
                    translated.matches("{}").count(),
                    source.matches("{}").count(),
                    "placeholders differ for {source:?} in {code}"
                );
                assert_eq!(
                    translated.matches('\n').count(),
                    source.matches('\n').count(),
                    "line breaks differ for {source:?} in {code}"
                );
            }
        }
    }

    #[test]
    fn new_catalogs_translate_primary_controls() {
        assert_eq!(t("de", "Déverrouiller"), "Entsperren");
        assert_eq!(t("ja", "Mot de passe maître"), "マスターパスワード");
        assert_eq!(
            t("uk", "Exporter en clair…"),
            "Експортувати без шифрування…"
        );
        assert_eq!(t("th", "Supprimer définitivement"), "ลบถาวร");
    }

    #[test]
    fn right_to_left_translations_use_presentation_forms() {
        let arabic = t("ar", "Verrouiller");
        assert_ne!(arabic, "Verrouiller");
        assert!(
            arabic
                .chars()
                .any(|c| ('\u{FE70}'..='\u{FEFF}').contains(&c)),
            "expected shaped Arabic glyphs, got {arabic:?}"
        );
        let urdu = tf("ur", "Page {} / {}", &["1", "2"]);
        assert!(urdu.contains('1') && urdu.contains('2'));
        assert!(urdu.chars().any(|c| c as u32 >= 0x0600));
        assert_eq!(t("en", "Verrouiller"), "Lock");
    }

    #[derive(Debug, PartialEq)]
    enum Token {
        Ident(String),
        Literal(String),
        Punct(char),
    }

    fn read_string(chars: &[char], start: usize) -> (String, usize) {
        let mut text = String::new();
        let mut cursor = start;
        while cursor < chars.len() {
            match chars[cursor] {
                '"' => return (text, cursor + 1),
                '\\' => {
                    cursor += 1;
                    let Some(&escaped) = chars.get(cursor) else {
                        break;
                    };
                    match escaped {
                        'n' => text.push('\n'),
                        't' => text.push('\t'),
                        'r' => text.push('\r'),
                        '0' => text.push('\0'),
                        '\\' => text.push('\\'),
                        '\'' => text.push('\''),
                        '"' => text.push('"'),
                        '\n' => {
                            cursor += 1;
                            while cursor < chars.len() && chars[cursor].is_whitespace() {
                                cursor += 1;
                            }
                            continue;
                        }
                        'u' => {
                            cursor += 1;
                            if chars.get(cursor) == Some(&'{') {
                                cursor += 1;
                                let mut hex = String::new();
                                while cursor < chars.len() && chars[cursor] != '}' {
                                    hex.push(chars[cursor]);
                                    cursor += 1;
                                }
                                if let Ok(value) = u32::from_str_radix(&hex, 16)
                                    && let Some(character) = char::from_u32(value)
                                {
                                    text.push(character);
                                }
                            }
                            continue;
                        }
                        other => text.push(other),
                    }
                    cursor += 1;
                }
                other => {
                    text.push(other);
                    cursor += 1;
                }
            }
        }
        (text, chars.len())
    }

    fn read_raw_string(chars: &[char], start: usize) -> Option<(String, usize)> {
        let mut cursor = start + 1;
        let mut hashes = 0;
        while chars.get(cursor) == Some(&'#') {
            hashes += 1;
            cursor += 1;
        }
        if chars.get(cursor) != Some(&'"') {
            return None;
        }
        cursor += 1;
        let mut text = String::new();
        while cursor < chars.len() {
            if chars[cursor] == '"' {
                let mut closing = 0;
                let mut probe = cursor + 1;
                while closing < hashes && chars.get(probe) == Some(&'#') {
                    closing += 1;
                    probe += 1;
                }
                if closing == hashes {
                    return Some((text, probe));
                }
            }
            text.push(chars[cursor]);
            cursor += 1;
        }
        None
    }

    fn tokenize(source: &str) -> Vec<Token> {
        let chars: Vec<char> = source.chars().collect();
        let mut tokens = Vec::new();
        let mut index = 0;
        while index < chars.len() {
            let current = chars[index];
            if current.is_whitespace() {
                index += 1;
            } else if current == '/' && chars.get(index + 1) == Some(&'/') {
                while index < chars.len() && chars[index] != '\n' {
                    index += 1;
                }
            } else if current == '/' && chars.get(index + 1) == Some(&'*') {
                let mut depth = 1;
                index += 2;
                while index < chars.len() && depth > 0 {
                    if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
                        depth += 1;
                        index += 2;
                    } else if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                        depth -= 1;
                        index += 2;
                    } else {
                        index += 1;
                    }
                }
            } else if current == '"' {
                let (text, next) = read_string(&chars, index + 1);
                tokens.push(Token::Literal(text));
                index = next;
            } else if matches!(current, 'b' | 'c') && chars.get(index + 1) == Some(&'"') {
                let (text, next) = read_string(&chars, index + 2);
                tokens.push(Token::Literal(text));
                index = next;
            } else if (current == 'r'
                || (matches!(current, 'b' | 'c') && chars.get(index + 1) == Some(&'r')))
                && let Some((text, next)) =
                    read_raw_string(&chars, if current == 'r' { index } else { index + 1 })
            {
                tokens.push(Token::Literal(text));
                index = next;
            } else if current == '\'' {
                let mut end = index + 1;
                if chars.get(end) == Some(&'\\') {
                    end += 2;
                    if chars.get(index + 2) == Some(&'u') {
                        while end < chars.len() && chars[end] != '}' {
                            end += 1;
                        }
                        end += 1;
                    }
                } else {
                    end += 1;
                }
                if chars.get(end) == Some(&'\'') {
                    index = end + 1;
                } else {
                    index += 1;
                    while index < chars.len()
                        && (chars[index].is_alphanumeric() || chars[index] == '_')
                    {
                        index += 1;
                    }
                }
            } else if current.is_alphabetic() || current == '_' {
                let mut ident = String::new();
                while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_')
                {
                    ident.push(chars[index]);
                    index += 1;
                }
                tokens.push(Token::Ident(ident));
            } else if matches!(current, '(' | ')' | '[' | ']' | '{' | '}' | ',' | '.') {
                tokens.push(Token::Punct(current));
                index += 1;
            } else {
                index += 1;
            }
        }
        tokens
    }

    fn literal_translation_keys(source: &str) -> Vec<String> {
        let tokens = tokenize(source);
        let mut keys = Vec::new();
        for start in 0..tokens.len() {
            let Token::Ident(name) = &tokens[start] else {
                continue;
            };
            let positions: &[usize] = match name.as_str() {
                "t" | "tf" => &[1],
                "section" => &[2],
                "screen_title" => &[2, 3],
                _ => continue,
            };
            if tokens.get(start + 1) != Some(&Token::Punct('(')) {
                continue;
            }
            let mut args: Vec<Vec<&Token>> = vec![Vec::new()];
            let mut depth = 0usize;
            let mut cursor = start + 2;
            let mut closed = false;
            while cursor < tokens.len() {
                match &tokens[cursor] {
                    Token::Punct('(' | '[' | '{') => {
                        depth += 1;
                        args.last_mut()
                            .expect("argument list")
                            .push(&tokens[cursor]);
                    }
                    Token::Punct(')') if depth == 0 => {
                        closed = true;
                        break;
                    }
                    Token::Punct(')' | ']' | '}') => {
                        depth = depth.saturating_sub(1);
                        args.last_mut()
                            .expect("argument list")
                            .push(&tokens[cursor]);
                    }
                    Token::Punct(',') if depth == 0 => args.push(Vec::new()),
                    token => args.last_mut().expect("argument list").push(token),
                }
                cursor += 1;
            }
            if !closed {
                continue;
            }
            for &position in positions {
                if let Some([Token::Literal(text)]) = args.get(position).map(Vec::as_slice) {
                    keys.push(text.clone());
                }
            }
        }
        keys
    }

    fn rust_source_files(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).expect("read Rust sources") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                rust_source_files(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && path.file_name().is_some_and(|name| name != "i18n.rs")
            {
                files.push(path);
            }
        }
    }

    #[test]
    fn every_literal_passed_to_translation_helpers_exists_in_catalogs() {
        let mut files = Vec::new();
        rust_source_files(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("rust"),
            &mut files,
        );
        assert!(!files.is_empty());
        let reference = catalogs().get("en").expect("English catalog");
        let mut total = 0usize;
        let mut missing: Vec<(String, String)> = Vec::new();
        for file in &files {
            let source = std::fs::read_to_string(file).expect("read Rust source");
            for key in literal_translation_keys(&source) {
                total += 1;
                if !reference.contains_key(&key) {
                    missing.push((
                        key,
                        file.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    ));
                }
            }
        }
        assert!(
            total >= 250,
            "expected at least 250 literal translation keys, found {total}"
        );
        assert!(
            missing.is_empty(),
            "translation keys used in code but missing from catalogs: {missing:?}"
        );
    }
}
