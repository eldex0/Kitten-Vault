//! Local profile metadata and recent-vault history, stored per settings folder
//! in `kitten-profiles.json` (never contains secrets).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::ACCENTS;

const MAX_RECENT: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileStyle {
    pub color: String,
    pub avatar: String,
}

impl Default for ProfileStyle {
    fn default() -> Self {
        Self {
            color: "purple".into(),
            avatar: String::new(),
        }
    }
}

impl ProfileStyle {
    pub fn valid_color(&self) -> bool {
        ACCENTS.iter().any(|(name, _)| *name == self.color)
    }

    pub fn clean_avatar(&self) -> String {
        self.avatar
            .chars()
            .filter(|c| !c.is_control())
            .take(4)
            .collect::<String>()
            .trim()
            .to_owned()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileBook {
    pub recent: Vec<String>,
    pub last_profiles: BTreeMap<String, String>,
    pub styles: BTreeMap<String, ProfileStyle>,
}

fn clean_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

impl ProfileBook {
    pub fn path_for(settings_path: &Path) -> PathBuf {
        settings_path.with_file_name("kitten-profiles.json")
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            return Self::default();
        };
        let mut book = Self::default();
        if let Some(list) = map.get("recent").and_then(Value::as_array) {
            for item in list {
                if let Some(text) = item.as_str()
                    && !text.is_empty()
                    && book.recent.len() < MAX_RECENT
                    && !book.recent.iter().any(|existing| existing == text)
                {
                    book.recent.push(text.to_owned());
                }
            }
        }
        if let Some(profiles) = map.get("last_profiles").and_then(Value::as_object) {
            for (vault, profile) in profiles {
                if let Some(profile) = profile.as_str()
                    && !profile.is_empty()
                {
                    book.last_profiles.insert(vault.clone(), profile.to_owned());
                }
            }
        }
        if let Some(styles) = map.get("styles").and_then(Value::as_object) {
            for (profile, style) in styles {
                let color = style
                    .get("color")
                    .and_then(Value::as_str)
                    .filter(|color| ACCENTS.iter().any(|(name, _)| name == color))
                    .unwrap_or("purple")
                    .to_owned();
                let avatar = style
                    .get("avatar")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(4)
                    .collect::<String>();
                book.styles
                    .insert(profile.clone(), ProfileStyle { color, avatar });
            }
        }
        book
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let styles: serde_json::Map<String, Value> = self
            .styles
            .iter()
            .map(|(name, style)| {
                (
                    name.clone(),
                    json!({"color": style.color, "avatar": style.clean_avatar()}),
                )
            })
            .collect();
        let bytes = serde_json::to_vec_pretty(&json!({
            "recent": self.recent,
            "last_profiles": self.last_profiles,
            "styles": styles,
        }))
        .map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged
            .persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }

    pub fn record_open(&mut self, vault_path: &Path, profile: &str) {
        let key = clean_key(vault_path);
        self.recent.retain(|item| item != &key);
        self.recent.insert(0, key.clone());
        self.recent.truncate(MAX_RECENT);
        if !profile.is_empty() {
            self.last_profiles.insert(key, profile.to_owned());
        }
    }

    pub fn last_profile(&self, vault_path: &Path) -> Option<&str> {
        self.last_profiles
            .get(&clean_key(vault_path))
            .map(String::as_str)
    }

    pub fn recent_existing(&self) -> Vec<PathBuf> {
        self.recent
            .iter()
            .map(PathBuf::from)
            .filter(|path| path.is_file())
            .collect()
    }

    pub fn style(&self, profile: &str) -> ProfileStyle {
        self.styles.get(profile).cloned().unwrap_or_default()
    }

    pub fn set_style(&mut self, profile: &str, style: ProfileStyle) {
        let avatar = style.clean_avatar();
        let cleaned = ProfileStyle {
            color: if style.valid_color() {
                style.color
            } else {
                "purple".into()
            },
            avatar,
        };
        self.styles.insert(profile.to_owned(), cleaned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_book_round_trips_and_keeps_last_profile() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-profiles.json");
        let mut book = ProfileBook::default();
        let vault = dir.path().join("kitten.pmvault");
        std::fs::write(&vault, b"placeholder").unwrap();
        book.record_open(&vault, "Perso");
        book.set_style(
            "Perso",
            ProfileStyle {
                color: "mint".into(),
                avatar: "🐱".into(),
            },
        );
        // Invalid colors fall back to purple.
        book.set_style(
            "Autre",
            ProfileStyle {
                color: "not-a-color".into(),
                avatar: "AB".into(),
            },
        );
        book.save(&path).unwrap();
        let loaded = ProfileBook::load(&path);
        assert_eq!(loaded.recent, vec![vault.to_string_lossy().into_owned()]);
        assert_eq!(loaded.last_profile(&vault), Some("Perso"));
        assert_eq!(loaded.style("Perso").avatar, "🐱");
        assert_eq!(loaded.style("Autre").color, "purple");
        assert_eq!(loaded.recent_existing().len(), 1);
    }
}
