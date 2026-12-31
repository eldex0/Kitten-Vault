//! Preferences stored in `kitten-settings.json`, strictly validated.
//!
//! An unreadable file is kept on disk and reported; the original bytes are
//! copied to a `.invalid` companion before the first explicit save.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

pub fn detect_language() -> &'static str {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
        // Safety: the call takes no pointer and reads the current user's locale.
        let language = unsafe { GetUserDefaultUILanguage() } as u32;
        let code = match language & 0x3ff {
            0x09 => "en",
            0x04 => "zh",
            0x39 => "hi",
            0x0a => "es",
            0x01 => "ar",
            0x0c => "fr",
            0x45 => "bn",
            0x16 => "pt",
            0x21 => "id",
            0x20 => "ur",
            0x07 => "de",
            0x10 => "it",
            0x13 => "nl",
            0x06 => "da",
            0x1d => "sv",
            0x14 => "nb",
            0x0b => "fi",
            0x15 => "pl",
            0x05 => "cs",
            0x1b => "sk",
            0x24 => "sl",
            0x0e => "hu",
            0x02 => "bg",
            0x22 => "uk",
            0x19 => "ru",
            0x1f => "tr",
            0x11 => "ja",
            0x12 => "ko",
            0x03 => "ca",
            0x1e => "th",
            _ => "en",
        };
        return code;
    }
    #[cfg(not(windows))]
    {
        if let Ok(value) = std::env::var("LANG") {
            let base = value.split(['.', '_', '-']).next().unwrap_or("en");
            let base = if matches!(base, "no" | "nn") {
                "nb"
            } else {
                base
            };
            if let Some((code, _)) = LANGUAGES.iter().find(|(code, _)| *code == base) {
                return code;
            }
        }
        "en"
    }
}

pub const LANGUAGES: [(&str, &str); 30] = [
    ("en", "English"),
    ("zh", "中文"),
    ("hi", "हिन्दी"),
    ("es", "Español"),
    ("ar", "العربية"),
    ("fr", "Français"),
    ("bn", "বাংলা"),
    ("pt", "Português"),
    ("id", "Bahasa Indonesia"),
    ("ur", "اردو"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("da", "Dansk"),
    ("sv", "Svenska"),
    ("nb", "Norsk bokmål"),
    ("fi", "Suomi"),
    ("pl", "Polski"),
    ("cs", "Čeština"),
    ("sk", "Slovenčina"),
    ("sl", "Slovenščina"),
    ("hu", "Magyar"),
    ("bg", "Български"),
    ("uk", "Українська"),
    ("ru", "Русский"),
    ("tr", "Türkçe"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("ca", "Català"),
    ("th", "ไทย"),
];

pub const THEMES: [&str; 3] = ["system", "dark", "light"];
pub const ACCENTS: [(&str, &str); 9] = [
    ("purple", "Violet"),
    ("blue", "Bleu"),
    ("green", "Vert"),
    ("orange", "Orange"),
    ("red", "Rouge"),
    ("rose", "Rose"),
    ("cyan", "Cyan"),
    ("amber", "Ambre"),
    ("indigo", "Indigo"),
];
pub const AUTO_LOCK_MINUTES: [u64; 6] = [1, 5, 10, 15, 30, 60];
pub const TRASH_RETENTION_DAYS: [u64; 5] = [7, 30, 60, 90, 365];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: String,
    pub accent: String,
    pub font_size: u64,
    pub sidebar_width: u64,
    pub language: String,
    pub auto_lock_minutes: u64,
    pub lock_on_minimize: bool,
    pub clipboard_clear_seconds: u64,
    pub confirm_password_reveal: bool,
    pub backup_retention: u64,
    pub trash_retention_days: u64,
    pub animations: bool,
    pub reduced_motion: bool,
    pub compact_mode: bool,
    pub high_contrast: bool,
    pub screenshot_protection: bool,
    pub remember_last_profile: bool,
    pub passphrase_separator: String,
    pub passphrase_case: String,
    warning: Option<String>,
    preserve_invalid: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            accent: "purple".into(),
            font_size: 14,
            sidebar_width: 220,
            language: "auto".into(),
            auto_lock_minutes: 5,
            lock_on_minimize: true,
            clipboard_clear_seconds: 30,
            confirm_password_reveal: true,
            backup_retention: 10,
            trash_retention_days: 30,
            animations: true,
            reduced_motion: false,
            compact_mode: false,
            high_contrast: false,
            screenshot_protection: false,
            remember_last_profile: true,
            passphrase_separator: "-".into(),
            passphrase_case: "lower".into(),
            warning: None,
            preserve_invalid: false,
        }
    }
}

pub const PASSPHRASE_CASES: [&str; 4] = ["lower", "upper", "capitalize", "mixed"];

impl Settings {
    pub fn path_for(vault_path: &Path) -> PathBuf {
        vault_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("kitten-settings.json")
    }

    pub fn load(path: &Path) -> Self {
        let mut settings = Self::default();
        let raw = match std::fs::read(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return settings,
            Err(_) => {
                settings.warning =
                    Some("Paramètres illisibles : valeurs par défaut utilisées.".into());
                settings.preserve_invalid = true;
                return settings;
            }
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            settings.warning = Some("Paramètres illisibles : valeurs par défaut utilisées.".into());
            settings.preserve_invalid = true;
            return settings;
        };
        let mut ignored = false;
        for (key, value) in map {
            if !settings.assign(&key, &value) {
                ignored = true;
            }
        }
        if ignored {
            settings.warning = Some("Certains paramètres invalides ont été ignorés.".into());
            settings.preserve_invalid = true;
        }
        settings
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    fn assign(&mut self, key: &str, value: &Value) -> bool {
        match key {
            "theme" => match value.as_str() {
                Some("dark") => self.theme = "dark".into(),
                Some("light") => self.theme = "light".into(),
                Some("system") => self.theme = "system".into(),
                _ => return false,
            },
            "accent" => match value.as_str() {
                Some(accent) if ACCENTS.iter().any(|(name, _)| *name == accent) => {
                    self.accent = accent.into()
                }
                _ => return false,
            },
            "language" => match value.as_str() {
                Some(code) if code == "auto" || LANGUAGES.iter().any(|(name, _)| *name == code) => {
                    self.language = code.into()
                }
                _ => return false,
            },
            "auto_lock_minutes" => match value.as_u64() {
                Some(minutes) if AUTO_LOCK_MINUTES.contains(&minutes) => {
                    self.auto_lock_minutes = minutes
                }
                _ => return false,
            },
            "trash_retention_days" => match value.as_u64() {
                Some(days) if TRASH_RETENTION_DAYS.contains(&days) => {
                    self.trash_retention_days = days
                }
                _ => return false,
            },
            "font_size" => match value.as_u64() {
                Some(size) if (10..=24).contains(&size) => self.font_size = size,
                _ => return false,
            },
            "sidebar_width" => match value.as_u64() {
                Some(width) if (180..=360).contains(&width) => self.sidebar_width = width,
                _ => return false,
            },
            "clipboard_clear_seconds" => match value.as_u64() {
                Some(seconds) if (5..=300).contains(&seconds) => {
                    self.clipboard_clear_seconds = seconds
                }
                _ => return false,
            },
            "backup_retention" => match value.as_u64() {
                Some(count) if (1..=100).contains(&count) => self.backup_retention = count,
                _ => return false,
            },
            "lock_on_minimize" => match value.as_bool() {
                Some(flag) => self.lock_on_minimize = flag,
                None => return false,
            },
            "confirm_password_reveal" => match value.as_bool() {
                Some(flag) => self.confirm_password_reveal = flag,
                None => return false,
            },
            "animations" => match value.as_bool() {
                Some(flag) => self.animations = flag,
                None => return false,
            },
            "compact_mode" => match value.as_bool() {
                Some(flag) => self.compact_mode = flag,
                None => return false,
            },
            "reduced_motion" => match value.as_bool() {
                Some(flag) => self.reduced_motion = flag,
                None => return false,
            },
            "high_contrast" => match value.as_bool() {
                Some(flag) => self.high_contrast = flag,
                None => return false,
            },
            "screenshot_protection" => match value.as_bool() {
                Some(flag) => self.screenshot_protection = flag,
                None => return false,
            },
            "remember_last_profile" => match value.as_bool() {
                Some(flag) => self.remember_last_profile = flag,
                None => return false,
            },
            "passphrase_separator" => match value.as_str() {
                Some(separator)
                    if separator.chars().count() <= 3
                        && !separator
                            .chars()
                            .any(|c| c.is_control() || c.is_alphanumeric()) =>
                {
                    self.passphrase_separator = separator.to_owned()
                }
                _ => return false,
            },
            "passphrase_case" => match value.as_str() {
                Some(case) if PASSPHRASE_CASES.contains(&case) => {
                    self.passphrase_case = case.to_owned()
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    pub fn to_json(&self) -> Value {
        json!({
            "theme": self.theme,
            "accent": self.accent,
            "font_size": self.font_size,
            "sidebar_width": self.sidebar_width,
            "language": self.language,
            "auto_lock_minutes": self.auto_lock_minutes,
            "lock_on_minimize": self.lock_on_minimize,
            "clipboard_clear_seconds": self.clipboard_clear_seconds,
            "confirm_password_reveal": self.confirm_password_reveal,
            "backup_retention": self.backup_retention,
            "trash_retention_days": self.trash_retention_days,
            "animations": self.animations,
            "reduced_motion": self.reduced_motion,
            "compact_mode": self.compact_mode,
            "high_contrast": self.high_contrast,
            "screenshot_protection": self.screenshot_protection,
            "remember_last_profile": self.remember_last_profile,
            "passphrase_separator": self.passphrase_separator,
            "passphrase_case": self.passphrase_case,
        })
    }

    /// True when interface animations should be disabled.
    pub fn prefers_reduced_motion(&self) -> bool {
        !self.animations || self.reduced_motion
    }

    pub fn save(&mut self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        if self.preserve_invalid && path.exists() {
            let recovery = path.with_file_name(format!(
                "{}.{}.invalid",
                path.file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("kitten-settings.json"),
                uuid::Uuid::new_v4().simple()
            ));
            std::fs::copy(path, recovery).map_err(|error| error.to_string())?;
        }
        let mut map = Map::new();
        if let Value::Object(values) = self.to_json() {
            map.extend(values);
        }
        let bytes =
            serde_json::to_vec_pretty(&Value::Object(map)).map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged.persist(path).map_err(|error| error.to_string())?;
        self.warning = None;
        self.preserve_invalid = false;
        Ok(())
    }

    pub fn automatic_lock_minutes(&self) -> u64 {
        self.auto_lock_minutes
    }

    pub fn effective_dark(&self) -> bool {
        self.theme != "light"
    }

    /// Resolves the theme choice against the current Windows app mode.
    pub fn resolved_dark(&self, system_dark: bool) -> bool {
        match self.theme.as_str() {
            "light" => false,
            "system" => system_dark,
            _ => true,
        }
    }

    pub fn resolved_language(&self) -> &'static str {
        if self.language == "auto" {
            detect_language()
        } else {
            LANGUAGES
                .iter()
                .find(|(code, _)| *code == self.language)
                .map_or("en", |(code, _)| *code)
        }
    }
}

pub fn reset_to_defaults(settings: &mut Settings) {
    let language = settings.language.clone();
    *settings = Settings::default();
    settings.language = language;
}
