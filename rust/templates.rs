//! User-defined note templates stored locally next to the vault.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NoteTemplate {
    pub name: String,
    pub title: String,
    pub notes: String,
    pub category: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateStore {
    pub templates: Vec<NoteTemplate>,
}

impl TemplateStore {
    pub fn path_for(vault_path: &Path) -> PathBuf {
        vault_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("kitten-templates.json")
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            return Self::default();
        };
        let mut store = Self::default();
        for item in map
            .get("templates")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let field = |name: &str| item.get(name).and_then(Value::as_str).unwrap_or("");
            let name = field("name").trim();
            if name.is_empty() || name.chars().count() > 60 || store.templates.len() >= 50 {
                continue;
            }
            if store
                .templates
                .iter()
                .any(|template| template.name.eq_ignore_ascii_case(name))
            {
                continue;
            }
            store.templates.push(NoteTemplate {
                name: name.to_owned(),
                title: field("title").chars().take(200).collect(),
                notes: field("notes").chars().take(100_000).collect(),
                category: field("category").chars().take(100).collect(),
            });
        }
        store
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let items: Vec<Value> = self
            .templates
            .iter()
            .map(|template| {
                json!({
                    "name": template.name,
                    "title": template.title,
                    "notes": template.notes,
                    "category": template.category,
                })
            })
            .collect();
        let bytes = serde_json::to_vec_pretty(&json!({"templates": items}))
            .map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged
            .persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }

    /// Creates or updates a template by name (case-insensitive).
    pub fn upsert(&mut self, template: NoteTemplate) -> Result<(), ()> {
        let name = template.name.trim();
        if name.is_empty()
            || name.chars().count() > 60
            || template.title.chars().count() > 200
            || template.notes.chars().count() > 100_000
            || template.category.chars().count() > 100
        {
            return Err(());
        }
        let clean = NoteTemplate {
            name: name.to_owned(),
            title: template.title.trim().to_owned(),
            notes: template.notes,
            category: if template.category.trim().is_empty() {
                "Général".into()
            } else {
                template.category.trim().to_owned()
            },
        };
        if let Some(existing) = self
            .templates
            .iter_mut()
            .find(|item| item.name.eq_ignore_ascii_case(&clean.name))
        {
            *existing = clean;
        } else {
            if self.templates.len() >= 50 {
                return Err(());
            }
            self.templates.push(clean);
        }
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.templates.retain(|template| template.name != name);
    }
}

/// Moves the legacy plaintext `kitten-templates.json` file into the encrypted
/// vault profile. The old file is renamed to `.legacy` after a successful copy.
pub fn migrate_legacy_to_vault(vault: &mut crate::Vault, legacy_path: &Path) -> bool {
    if vault.is_read_only() || !vault.templates().is_empty() {
        return false;
    }
    let store = TemplateStore::load(legacy_path);
    if store.templates.is_empty() {
        return false;
    }
    if vault.save_templates(&store.templates).is_err() {
        return false;
    }
    let _ = std::fs::rename(legacy_path, legacy_path.with_extension("json.legacy"));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_round_trip_and_validate_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-templates.json");
        let mut store = TemplateStore::default();
        store
            .upsert(NoteTemplate {
                name: "Réunion".into(),
                title: "Compte rendu".into(),
                notes: "## Ordre du jour".into(),
                category: "Travail".into(),
            })
            .unwrap();
        assert!(
            store
                .upsert(NoteTemplate {
                    name: " ".into(),
                    ..store.templates[0].clone()
                })
                .is_err()
        );
        store.save(&path).unwrap();
        let loaded = TemplateStore::load(&path);
        assert_eq!(loaded, store);
        store.remove("Réunion");
        assert!(store.templates.is_empty());
    }
}
