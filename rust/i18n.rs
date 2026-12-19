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
}
