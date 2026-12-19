//! Document export to JSON or Markdown. Secrets are omitted by default.

use serde_json::{Map, Value, json};

use crate::{Document, Kind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Json,
    Markdown,
}

/// Adds redacted values by default. Secrets cover password, notes, TOTP
/// configuration and custom fields.
pub fn export_document(document: &Document, format: ExportFormat, include_secrets: bool) -> String {
    let mut fields: Vec<(&str, Value)> = vec![
        ("site", json!(document.site)),
        (
            "kind",
            json!(if document.kind == Kind::Note {
                "note"
            } else {
                "account"
            }),
        ),
        ("category", json!(document.category)),
        ("favorite", json!(document.favorite)),
        ("pinned", json!(document.pinned)),
        ("created_at", json!(document.created_at)),
        ("modified_at", json!(document.modified_at)),
        ("password_changed_at", json!(document.password_changed_at)),
        ("tags", json!(document.tags)),
        ("secrets_included", json!(include_secrets)),
    ];
    if document.kind == Kind::Account {
        fields.push(("username", json!(document.username)));
        fields.push(("url", json!(document.url)));
    }
    if include_secrets {
        if document.kind == Kind::Account {
            fields.push(("password", json!(document.password)));
        }
        fields.push(("notes", json!(document.notes)));
        if let Some(totp) = &document.totp {
            fields.push((
                "totp",
                json!({
                    "secret": totp.secret,
                    "algorithm": totp.algorithm,
                    "digits": totp.digits,
                    "period": totp.period,
                    "label": totp.label,
                }),
            ));
        }
        let custom: Vec<Value> = document
            .custom_fields()
            .into_iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect();
        if !custom.is_empty() {
            fields.push(("custom_fields", Value::Array(custom)));
        }
    }
    match format {
        ExportFormat::Json => {
            let mut map = Map::new();
            for (key, value) in fields {
                map.insert(key.to_owned(), value);
            }
            serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default()
        }
        ExportFormat::Markdown => {
            let title = escape_markdown(&document.site);
            let mut out = format!("# {title}\n\n");
            if !include_secrets {
                out.push_str(
                    "_Secrets omis (mot de passe, notes, TOTP, champs personnalisés)._\n\n",
                );
            }
            out.push_str("| Champ | Valeur |\n| --- | --- |\n");
            for (key, value) in fields {
                let text = match value {
                    Value::String(text) => text,
                    Value::Array(items) => items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>()
                        .join(", "),
                    Value::Bool(flag) => if flag { "oui" } else { "non" }.into(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                out.push_str(&format!("| {key} | {} |\n", escape_markdown(&text)));
            }
            out
        }
    }
}

fn escape_markdown(text: &str) -> String {
    text.replace('|', "\\|")
        .replace('\n', "<br>")
        .replace('\r', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    #[test]
    fn default_export_omits_secrets_and_optional_export_includes_them() {
        let mut document = Document::new(Kind::Account);
        document.site = "Compte test".into();
        document.username = "alice".into();
        document.password = "secret-value".into();
        document.notes = "note privée".into();
        document.set_custom_fields(&[("PIN".into(), "1234".into())]);
        let json_out = export_document(&document, ExportFormat::Json, false);
        assert!(json_out.contains("alice"));
        assert!(!json_out.contains("secret-value"));
        assert!(!json_out.contains("note privée"));
        assert!(!json_out.contains("1234"));
        let markdown = export_document(&document, ExportFormat::Markdown, false);
        assert!(markdown.starts_with("# Compte test"));
        assert!(!markdown.contains("secret-value"));
        let full = export_document(&document, ExportFormat::Json, true);
        assert!(full.contains("secret-value"));
        assert!(full.contains("note privée"));
        assert!(full.contains("1234"));
    }
}
