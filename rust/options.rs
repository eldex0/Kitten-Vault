//! Rust-only advanced options stored in `kitten-options.json`.
//! Kept apart from `kitten-settings.json` for Rust-only preferences.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub history_limit: u64,
    pub hello_unlock: bool,
    pub backup_schedule: String,
    pub backup_retention_days: u64,
    pub automatic_updates: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            history_limit: 1000,
            hello_unlock: false,
            backup_schedule: "off".into(),
            backup_retention_days: 30,
            automatic_updates: true,
        }
    }
}

impl Options {
    pub fn path_for(settings_path: &Path) -> PathBuf {
        settings_path.with_file_name("kitten-options.json")
    }

    pub fn load(path: &Path) -> Self {
        let mut options = Self::default();
        let Ok(raw) = std::fs::read(path) else {
            return options;
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            return options;
        };
        if let Some(limit) = map.get("history_limit").and_then(Value::as_u64)
            && (10..=100_000).contains(&limit)
        {
            options.history_limit = limit;
        }
        if let Some(flag) = map.get("hello_unlock").and_then(Value::as_bool) {
            options.hello_unlock = flag;
        }
        if let Some(flag) = map.get("automatic_updates").and_then(Value::as_bool) {
            options.automatic_updates = flag;
        }
        if let Some(schedule) = map.get("backup_schedule").and_then(Value::as_str)
            && matches!(schedule, "off" | "daily" | "weekly")
        {
            options.backup_schedule = schedule.to_owned();
        }
        if let Some(days) = map.get("backup_retention_days").and_then(Value::as_u64)
            && days <= 3650
        {
            options.backup_retention_days = days;
        }
        options
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let bytes = serde_json::to_vec_pretty(&json!({
            "history_limit": self.history_limit,
            "hello_unlock": self.hello_unlock,
            "backup_schedule": self.backup_schedule,
            "backup_retention_days": self.backup_retention_days,
            "automatic_updates": self.automatic_updates,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_round_trip_and_ignore_invalid_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-options.json");
        let options = Options {
            history_limit: 250,
            hello_unlock: true,
            backup_schedule: "weekly".into(),
            backup_retention_days: 90,
            automatic_updates: false,
        };
        options.save(&path).unwrap();
        assert_eq!(Options::load(&path), options);
        std::fs::write(
            &path,
            r#"{"history_limit": 2, "hello_unlock": "yes", "backup_schedule": "hourly", "backup_retention_days": 99999}"#,
        )
        .unwrap();
        assert_eq!(Options::load(&path), Options::default());
    }
}
