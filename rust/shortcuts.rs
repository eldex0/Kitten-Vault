//! Configurable keyboard shortcuts stored in `kitten-shortcuts.json`.

use std::path::{Path, PathBuf};

use eframe::egui::{Context, Key, Modifiers};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Binding {
    pub fn parse(input: &str) -> Result<Self, String> {
        let parts: Vec<&str> = input
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            return Err("Raccourci vide".into());
        }
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        for part in &parts[..parts.len() - 1] {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                _ => return Err(format!("Modificateur inconnu : {part}")),
            }
        }
        let last = parts[parts.len() - 1];
        let key = parse_key(last).ok_or_else(|| format!("Touche inconnue : {last}"))?;
        if matches!(
            key,
            Key::Backspace | Key::Enter | Key::Tab | Key::Space | Key::Escape
        ) && (ctrl || shift || alt)
        {
            // still allowed, but keep parser permissive
        }
        Ok(Self {
            ctrl,
            shift,
            alt,
            key,
        })
    }

    pub fn matches(&self, ctx: &Context) -> bool {
        ctx.input(|input| {
            let modifiers: Modifiers = input.modifiers;
            modifiers.ctrl == self.ctrl
                && modifiers.shift == self.shift
                && modifiers.alt == self.alt
                && input.key_pressed(self.key)
        })
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        parts.push(key_label(self.key));
        parts.join("+")
    }
}

fn parse_key(text: &str) -> Option<Key> {
    let mapping = [
        (",", Key::Comma),
        (".", Key::Period),
        ("/", Key::Slash),
        ("-", Key::Minus),
        ("=", Key::Equals),
        (";", Key::Semicolon),
        ("'", Key::Quote),
        ("[", Key::OpenBracket),
        ("]", Key::CloseBracket),
        ("\\", Key::Backslash),
        ("`", Key::Backtick),
        ("Escape", Key::Escape),
        ("Esc", Key::Escape),
        ("Enter", Key::Enter),
        ("Space", Key::Space),
        ("Tab", Key::Tab),
        ("Backspace", Key::Backspace),
        ("Up", Key::ArrowUp),
        ("Down", Key::ArrowDown),
        ("Left", Key::ArrowLeft),
        ("Right", Key::ArrowRight),
        ("Plus", Key::Plus),
        ("Delete", Key::Delete),
        ("Home", Key::Home),
        ("End", Key::End),
    ];
    for (name, key) in mapping {
        if text.eq_ignore_ascii_case(name) {
            return Some(key);
        }
    }
    Key::from_name(&text.to_uppercase())
}

fn key_label(key: Key) -> String {
    match key {
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Slash => "/".into(),
        Key::Minus => "-".into(),
        Key::Equals => "=".into(),
        Key::Semicolon => ";".into(),
        Key::Quote => "'".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::Backslash => "\\".into(),
        Key::Backtick => "`".into(),
        Key::Plus => "Plus".into(),
        other => other.name().to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcuts {
    pub lock: String,
    pub palette: String,
    pub new_account: String,
    pub new_note: String,
    pub settings: String,
    pub backups: String,
    pub toggle_theme: String,
    pub copy_password: String,
    pub copy_username: String,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            lock: "Ctrl+L".into(),
            palette: "Ctrl+K".into(),
            new_account: "Ctrl+N".into(),
            new_note: "Ctrl+Shift+N".into(),
            settings: "Ctrl+,".into(),
            backups: "Ctrl+B".into(),
            toggle_theme: "Ctrl+T".into(),
            copy_password: "Ctrl+Shift+C".into(),
            copy_username: "Ctrl+Shift+U".into(),
        }
    }
}

impl Shortcuts {
    pub fn path_for(settings_path: &Path) -> PathBuf {
        settings_path.with_file_name("kitten-shortcuts.json")
    }

    pub fn load(path: &Path) -> (Self, Option<String>) {
        let mut shortcuts = Self::default();
        let Ok(raw) = std::fs::read(path) else {
            return (shortcuts, None);
        };
        let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(&raw)
        else {
            return (
                shortcuts,
                Some("Certains paramètres invalides ont été ignorés.".into()),
            );
        };
        let mut warned = false;
        for (key, value) in map {
            let Some(text) = value.as_str() else {
                warned = true;
                continue;
            };
            if Binding::parse(text).is_err() {
                warned = true;
                continue;
            }
            let slot = match key.as_str() {
                "lock" => &mut shortcuts.lock,
                "palette" => &mut shortcuts.palette,
                "new_account" => &mut shortcuts.new_account,
                "new_note" => &mut shortcuts.new_note,
                "settings" => &mut shortcuts.settings,
                "backups" => &mut shortcuts.backups,
                "toggle_theme" => &mut shortcuts.toggle_theme,
                "copy_password" => &mut shortcuts.copy_password,
                "copy_username" => &mut shortcuts.copy_username,
                _ => {
                    warned = true;
                    continue;
                }
            };
            *slot = text.trim().to_owned();
        }
        (
            shortcuts,
            warned.then(|| "Certains paramètres invalides ont été ignorés.".into()),
        )
    }

    pub fn validate(&self) -> Result<(), String> {
        for text in [
            &self.lock,
            &self.palette,
            &self.new_account,
            &self.new_note,
            &self.settings,
            &self.backups,
            &self.toggle_theme,
            &self.copy_password,
            &self.copy_username,
        ] {
            Binding::parse(text)?;
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let mut map = serde_json::Map::new();
        for (key, value) in [
            ("lock", &self.lock),
            ("palette", &self.palette),
            ("new_account", &self.new_account),
            ("new_note", &self.new_note),
            ("settings", &self.settings),
            ("backups", &self.backups),
            ("toggle_theme", &self.toggle_theme),
            ("copy_password", &self.copy_password),
            ("copy_username", &self.copy_username),
        ] {
            let binding = Binding::parse(value)?;
            map.insert(key.to_owned(), serde_json::Value::String(binding.label()));
        }
        let bytes = serde_json::to_vec_pretty(&serde_json::Value::Object(map))
            .map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged.persist(path).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Returns the action name matched by the pressed keys, if any.
    pub fn pressed(&self, ctx: &Context) -> Option<&'static str> {
        if ctx.wants_keyboard_input() {
            return None;
        }
        for (name, text) in [
            ("lock", &self.lock),
            ("palette", &self.palette),
            ("new_account", &self.new_account),
            ("new_note", &self.new_note),
            ("settings", &self.settings),
            ("backups", &self.backups),
            ("toggle_theme", &self.toggle_theme),
            ("copy_password", &self.copy_password),
            ("copy_username", &self.copy_username),
        ] {
            if Binding::parse(text).is_ok_and(|binding| binding.matches(ctx)) {
                return Some(name);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_shortcuts() {
        let binding = Binding::parse("ctrl + shift + n").unwrap();
        assert_eq!(
            binding,
            Binding {
                ctrl: true,
                shift: true,
                alt: false,
                key: Key::N
            }
        );
        assert_eq!(binding.label(), "Ctrl+Shift+N");
        assert_eq!(Binding::parse("Ctrl+,").unwrap().key, Key::Comma);
        assert_eq!(Binding::parse("Escape").unwrap().label(), "Escape");
        assert!(Binding::parse("Ctrl+Unknown").is_err());
        assert!(Binding::parse("Hyper+L").is_err());
        assert!(Binding::parse("").is_err());
    }

    #[test]
    fn shortcuts_round_trip_and_reject_invalid_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-shortcuts.json");
        let mut shortcuts = Shortcuts::default();
        shortcuts.lock = "Ctrl+Shift+L".into();
        shortcuts.save(&path).unwrap();
        let (loaded, warning) = Shortcuts::load(&path);
        assert_eq!(loaded.lock, "Ctrl+Shift+L");
        assert!(warning.is_none());

        std::fs::write(&path, r#"{"lock":"Ctrl+Nope","backups":"Ctrl+Shift+B"}"#).unwrap();
        let (loaded, warning) = Shortcuts::load(&path);
        assert_eq!(loaded.lock, "Ctrl+L");
        assert_eq!(loaded.backups, "Ctrl+Shift+B");
        assert!(warning.is_some());
    }
}
