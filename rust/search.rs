//! Advanced local search syntax and saved filters.
//!
//! Syntax (case-insensitive, combined with AND):
//! `tag:banque`, `category:Perso`, `kind:account|note`, `age:>180`, `age:<30`,
//! `has:totp`, `has:attachment`, `has:notes`, `has:expiration`, `expired`,
//! `favorite`, `pinned`, a quoted phrase, and `-token` to exclude.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Document, Kind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchTerm {
    pub negated: bool,
    pub field: Option<String>,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub terms: Vec<SearchTerm>,
    pub invalid: Vec<String>,
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

impl SearchQuery {
    pub fn parse(input: &str) -> Self {
        let mut query = Self::default();
        for raw in tokenize(input) {
            let negated = raw.starts_with('-') && raw.len() > 1;
            let raw = if negated { &raw[1..] } else { raw.as_str() };
            let (field, value) = match raw.split_once(':') {
                Some((field, value)) if !field.is_empty() => {
                    let field = field.to_ascii_lowercase();
                    match field.as_str() {
                        "tag" | "category" | "kind" | "age" | "has" => {
                            (Some(field), value.to_string())
                        }
                        _ => (None, raw.to_owned()),
                    }
                }
                _ => (None, raw.to_owned()),
            };
            if field.as_deref() == Some("kind")
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "account" | "note" | "compte"
                )
            {
                query.invalid.push(raw.to_owned());
            }
            if field.as_deref() == Some("age") && parse_age(&value).is_none() {
                query.invalid.push(raw.to_owned());
            }
            query.terms.push(SearchTerm {
                negated,
                field,
                value,
            });
        }
        query
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// `age_days` overrides the document's modification age (used in tests).
    pub fn matches(&self, document: &Document, age_days: Option<i64>) -> bool {
        self.terms.iter().all(|term| {
            let hit = match term.field.as_deref() {
                Some("tag") => {
                    let needle = term.value.to_lowercase();
                    document
                        .tags
                        .iter()
                        .any(|tag| tag.to_lowercase().starts_with(&needle))
                }
                Some("category") => document.category.to_lowercase() == term.value.to_lowercase(),
                Some("kind") => match term.value.to_lowercase().as_str() {
                    "account" | "compte" => document.kind == Kind::Account,
                    "note" => document.kind == Kind::Note,
                    _ => false,
                },
                Some("age") => {
                    let age = age_days
                        .or_else(|| crate::time_util::days_since_rfc3339(&document.modified_at));
                    age.zip(parse_age(&term.value))
                        .is_some_and(|(age, (op, days))| match op {
                            '>' => age > days,
                            '<' => age < days,
                            '=' => age == days,
                            _ => age >= days,
                        })
                }
                Some("has") => match term.value.to_lowercase().as_str() {
                    "totp" | "2fa" => !document.totp_list().is_empty(),
                    "attachment" | "attachments" | "piece-jointe" => {
                        !document.attachment_ids().is_empty()
                    }
                    "notes" | "note" => !document.notes.trim().is_empty(),
                    "expiration" | "expiry" => document.expiration().is_some(),
                    _ => false,
                },
                Some(other) => format!("{other}:{}", term.value)
                    .to_lowercase()
                    .chars()
                    .all(|_| false),
                None => match term.value.to_lowercase().as_str() {
                    "favorite" | "favori" => document.favorite,
                    "pinned" | "epingle" | "épinglé" => document.pinned,
                    "expired" | "expire" => document.is_expired(),
                    needle => searchable_text(document).contains(needle),
                },
            };
            hit != term.negated
        })
    }
}

fn parse_age(raw: &str) -> Option<(char, i64)> {
    let (op, digits) = match raw.chars().next()? {
        '>' | '<' | '=' => (raw.chars().next()?, &raw[1..]),
        _ => ('=', raw),
    };
    let days: i64 = digits.parse().ok()?;
    (0..=36_500).contains(&days).then_some((op, days))
}

fn searchable_text(document: &Document) -> String {
    let mut text = format!(
        "{} {} {} {}",
        document.site, document.username, document.url, document.category
    );
    for tag in &document.tags {
        text.push(' ');
        text.push_str(tag);
    }
    text.push(' ');
    text.push_str(&document.notes);
    for field in document.typed_custom_fields() {
        if field.kind != crate::FieldKind::Hidden {
            text.push(' ');
            text.push_str(&field.name);
            text.push(' ');
            text.push_str(&field.value);
        }
    }
    text.to_lowercase()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedFilter {
    pub name: String,
    pub query: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedFilters {
    pub filters: Vec<SavedFilter>,
}

impl SavedFilters {
    pub fn path_for(vault_path: &Path) -> PathBuf {
        vault_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("kitten-filters.json")
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            return Self::default();
        };
        let mut saved = Self::default();
        for item in map
            .get("filters")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let query = item
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if !name.is_empty()
                && name.chars().count() <= 60
                && query.chars().count() <= 500
                && saved.filters.len() < 30
                && !saved.filters.iter().any(|filter| filter.name == name)
            {
                saved.filters.push(SavedFilter {
                    name: name.to_owned(),
                    query: query.to_owned(),
                });
            }
        }
        saved
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let items: Vec<Value> = self
            .filters
            .iter()
            .map(|filter| json!({"name": filter.name, "query": filter.query}))
            .collect();
        let bytes = serde_json::to_vec_pretty(&json!({"filters": items}))
            .map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged
            .persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }

    pub fn upsert(&mut self, name: &str, query: &str) -> Result<(), ()> {
        let name = name.trim();
        let query = query.trim();
        if name.is_empty() || name.chars().count() > 60 || query.chars().count() > 500 {
            return Err(());
        }
        if let Some(existing) = self.filters.iter_mut().find(|filter| filter.name == name) {
            existing.query = query.to_owned();
        } else {
            if self.filters.len() >= 30 {
                return Err(());
            }
            self.filters.push(SavedFilter {
                name: name.to_owned(),
                query: query.to_owned(),
            });
        }
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.filters.retain(|filter| filter.name != name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Document {
        let mut doc = Document::new(Kind::Account);
        doc.site = "Banque Populaire".into();
        doc.category = "Finance".into();
        doc.tags = vec!["banque/carte".into(), "pro".into()];
        doc.modified_at = crate::time_util::format_rfc3339(
            time::OffsetDateTime::now_utc() - time::Duration::days(200),
        );
        doc.totp = Some(crate::Totp::from_secret("JBSWY3DPEHPK3PXP".into()));
        doc.set_expiration("2020-01-01").unwrap();
        doc
    }

    #[test]
    fn advanced_query_matches_fields_and_negations() {
        let doc = sample();
        for query in [
            "tag:banque",
            "category:finance",
            "kind:account",
            "age:>180",
            "has:totp",
            "has:expiration",
            "expired",
            "banque carte",
            "-tag:perso",
        ] {
            assert!(
                SearchQuery::parse(query).matches(&doc, None),
                "query should match: {query}"
            );
        }
        for query in ["tag:perso", "age:<30", "-tag:banque", "kind:note", "absent"] {
            assert!(
                !SearchQuery::parse(query).matches(&doc, None),
                "query should not match: {query}"
            );
        }
        assert!(!SearchQuery::parse("age:abc").invalid.is_empty());
        assert!(!SearchQuery::parse("kind:other").invalid.is_empty());
    }

    #[test]
    fn saved_filters_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-filters.json");
        let mut saved = SavedFilters::default();
        saved.upsert("Travail", "tag:pro has:totp").unwrap();
        saved.save(&path).unwrap();
        let loaded = SavedFilters::load(&path);
        assert_eq!(loaded, saved);
        assert!(loaded.filters[0].query.contains("tag:pro"));
        saved.upsert("Travail", "tag:perso").unwrap();
        assert_eq!(saved.filters.len(), 1);
        saved.remove("Travail");
        assert!(saved.filters.is_empty());
    }
}
