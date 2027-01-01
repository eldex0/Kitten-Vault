//! Touch-first Android interface.
//!
//! It reuses the portable vault core, catalogs, and theme of the desktop
//! application and keeps the same `kitten.pmvault` format. The vault lives in
//! the app-private data folder given by `AndroidApp::internal_data_path()`.
//!
//! Desktop-only features (Windows Hello, global hotkey, backups folder,
//! import/export dialogs, installer update) are not part of this screen.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Color32, Context, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui,
};
use kitten_vault::settings::THEMES;
use kitten_vault::{
    ACCENTS, AUTO_LOCK_MINUTES, BackupInfo, Document, Kind, LANGUAGES, NoteTemplate,
    PasswordOptions, ProfileBook, SecurityMetrics, Settings, TemplateStore, Totp, Vault,
    VaultError, VaultFile, Wordlist, generate_passphrase, generate_password_with, known_breach,
    passphrase_entropy, time_util,
};
use zeroize::{Zeroize, Zeroizing};

use crate::i18n::{t, tf};
use crate::theme;

#[cfg(target_os = "android")]
mod android;

const UNLOCK_FAILURE_LIMIT: u8 = 5;
const UNLOCK_DELAY: Duration = Duration::from_secs(30);
const HARD_LOCK_FAILURE_LIMIT: u8 = 10;
const HARD_LOCK_DELAY: Duration = Duration::from_secs(300);
const TOUCH_HEIGHT: f32 = 46.0;

/// Space kept free for the status bar on Android. egui-winit does not report
/// the Android safe area, so the interface reserves it itself.
fn top_inset() -> i8 {
    if cfg!(target_os = "android") { 44 } else { 0 }
}

/// Space kept free for the gesture navigation bar on Android.
fn bottom_inset() -> i8 {
    if cfg!(target_os = "android") { 28 } else { 0 }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Documents,
    Settings,
    Tools,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Favorites,
    Trash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Report,
    Generator,
    Backups,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportMotif {
    All,
    Empty,
    Weak,
    Reused,
    Old,
    Breach,
}

fn report_motif_label(motif: ReportMotif) -> &'static str {
    match motif {
        ReportMotif::All => "Tous les motifs",
        ReportMotif::Empty => "Mot de passe vide",
        ReportMotif::Weak => "Mot de passe faible",
        ReportMotif::Reused => "Mot de passe réutilisé",
        ReportMotif::Old => "Mot de passe ancien",
        ReportMotif::Breach => "Site connu pour fuite",
    }
}

/// Maps a stored history action to its translation key.
fn history_label(action: &str) -> &str {
    match action {
        "created" => "Création",
        "before_update" => "Avant modification",
        "updated" => "Modification",
        "moved_to_trash" => "Mise à la corbeille",
        "restored_from_trash" => "Restauration",
        "before_history_restore" => "Avant restauration",
        "csv_import" => "Import CSV",
        "permanently_deleted" => "Suppression définitive",
        "before_label_rename" => "Avant renommage",
        "merged" => "Fusion",
        other => other,
    }
}

/// Maps a stored backup label to its translation key.
fn backup_label_source(label: &str) -> &str {
    match label {
        "manual" => "Manuelle",
        "auto" => "Automatique",
        "lock" => "Verrouillage",
        "before_restore" => "Avant restauration",
        "before_import" => "Avant import CSV",
        "csv" => "Import CSV",
        "password" => "Mot de passe",
        other => other,
    }
}

struct Locked {
    profiles: Vec<String>,
    selected: String,
    password: Zeroizing<String>,
    confirmation: Zeroizing<String>,
    new_profile: String,
    missing: bool,
    creating: bool,
    failures: u8,
    retry_at: Option<Instant>,
    error: Option<String>,
}

impl Locked {
    fn new(path: &Path) -> Self {
        let (profiles, missing, error) = match VaultFile::read(path) {
            Ok(file) => (
                file.profiles().map(str::to_owned).collect::<Vec<_>>(),
                false,
                None,
            ),
            Err(VaultError::Missing) => (Vec::new(), true, None),
            Err(error) => (Vec::new(), false, Some(error.to_string())),
        };
        let (failures, retry_at) = load_lockout(path);
        Self {
            selected: profiles.first().cloned().unwrap_or_default(),
            creating: missing,
            missing,
            profiles,
            password: Zeroizing::default(),
            confirmation: Zeroizing::default(),
            new_profile: String::new(),
            failures,
            retry_at,
            error,
        }
    }

    fn record_failure(&mut self, path: &Path) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= HARD_LOCK_FAILURE_LIMIT {
            self.retry_at = Some(Instant::now() + HARD_LOCK_DELAY);
        } else if self.failures >= UNLOCK_FAILURE_LIMIT {
            self.retry_at = Some(Instant::now() + UNLOCK_DELAY);
        }
        save_lockout(path, self.failures, self.retry_at);
    }

    fn clear_failures(&mut self, path: &Path) {
        self.failures = 0;
        self.retry_at = None;
        save_lockout(path, 0, None);
    }

    /// Clears only the waiting period. The failure count stays until a successful unlock.
    fn clear_retry(&mut self, path: &Path) {
        self.retry_at = None;
        save_lockout(path, self.failures, None);
    }
}

fn lockout_path(vault_path: &Path) -> PathBuf {
    vault_path.with_file_name("kitten-mobile-lockout.json")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

fn load_lockout(vault_path: &Path) -> (u8, Option<Instant>) {
    let Ok(raw) = std::fs::read(lockout_path(vault_path)) else {
        return (0, None);
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return (0, None);
    };
    let failures = value
        .get("failures")
        .and_then(|value| value.as_u64())
        .unwrap_or(0)
        .min(255) as u8;
    let until = value
        .get("retry_until_ms")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let now = now_ms();
    let retry_at = (until > now).then(|| Instant::now() + Duration::from_millis(until - now));
    (failures, retry_at)
}

fn save_lockout(vault_path: &Path, failures: u8, retry_at: Option<Instant>) {
    let now = now_ms();
    let until = retry_at
        .map(|instant| {
            now + instant
                .saturating_duration_since(Instant::now())
                .as_millis() as u64
        })
        .unwrap_or(0);
    let Ok(bytes) = serde_json::to_vec(&serde_json::json!({
        "failures": failures,
        "retry_until_ms": until,
    })) else {
        return;
    };
    let parent = vault_path.parent().unwrap_or_else(|| Path::new("."));
    if let Ok(mut staged) = tempfile::NamedTempFile::new_in(parent)
        && std::io::Write::write_all(&mut staged, &bytes).is_ok()
    {
        let _ = staged.persist(lockout_path(vault_path));
    }
}

struct Editor {
    doc: Document,
    tags: String,
    totps: Vec<Totp>,
    template_name: String,
    show_password: bool,
    error: Option<String>,
}

pub struct MobileApp {
    path: PathBuf,
    settings_path: PathBuf,
    profile_book_path: PathBuf,
    profile_book: ProfileBook,
    templates: TemplateStore,
    templates_path: PathBuf,
    settings: Settings,
    settings_draft: Settings,
    language: &'static str,
    palette: theme::Palette,
    style_key: (bool, String, String, u64),
    locked: Locked,
    vault: Option<Vault>,
    screen: Screen,
    tool: Tool,
    tab: Tab,
    query: String,
    selected: Option<String>,
    editor: Option<Editor>,
    reveal: bool,
    status: Option<String>,
    lock_notice: Option<String>,
    gen_length: usize,
    gen_digits: bool,
    gen_symbols: bool,
    gen_words: usize,
    gen_french: bool,
    gen_result: Option<String>,
    gen_history: Vec<String>,
    report_motif: ReportMotif,
    report_filter: String,
    backups: Vec<BackupInfo>,
    verify_password: Zeroizing<String>,
    verify_message: Option<String>,
    pending_backup: Option<String>,
    pending_delete: Option<String>,
    pending_empty_trash: bool,
    clipboard_until: Option<Instant>,
    /// Only read on Android, where FLAG_SECURE is applied.
    #[allow(dead_code)]
    secure_applied: Option<bool>,
    last_activity: Instant,
}

fn system_dark(ctx: &Context) -> bool {
    ctx.system_theme()
        .map_or(true, |theme| theme == egui::Theme::Dark)
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn error_text(language: &str, error: &VaultError) -> String {
    let source = match error {
        VaultError::WrongPassword => "Mot de passe incorrect.",
        VaultError::Missing => "Ce fichier de coffre n’existe pas.",
        VaultError::Unsupported => "Le format de coffre est incompatible.",
        VaultError::Corrupt => "Le coffre est invalide ou son intégrité n’a pas pu être vérifiée.",
        VaultError::ProfileNotFound => "Profil introuvable.",
        VaultError::InvalidCredentials => {
            "Le nom du profil est requis et le mot de passe doit comporter au moins 8 caractères."
        }
        VaultError::Busy => {
            "Le coffre est ouvert dans une autre instance. Fermez-la puis réessayez."
        }
        VaultError::ReadOnly => "Ce coffre est en lecture seule.",
        _ => return error.to_string(),
    };
    t(language, source)
}

impl MobileApp {
    pub fn new(cc: &eframe::CreationContext<'_>, data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        let path = data_dir.join("kitten.pmvault");
        let settings_path = Settings::path_for(&path);
        let settings = Settings::load(&settings_path);
        let profile_book_path = ProfileBook::path_for(&settings_path);
        let profile_book = ProfileBook::load(&profile_book_path);
        let language = settings.resolved_language();
        let palette = theme::palette(
            settings.resolved_dark(system_dark(&cc.egui_ctx)),
            &settings.accent,
        );
        let mut locked = Locked::new(&path);
        if settings.remember_last_profile
            && let Some(last) = profile_book.last_profile(&path).map(str::to_owned)
            && locked.profiles.iter().any(|name| *name == last)
        {
            locked.selected = last;
        }
        let templates_path = TemplateStore::path_for(&path);
        let templates = TemplateStore::load(&templates_path);
        let defaults = PasswordOptions::default();
        let mut app = Self {
            settings_draft: settings.clone(),
            path,
            settings_path,
            profile_book_path,
            profile_book,
            templates,
            templates_path,
            settings,
            language,
            palette,
            style_key: (false, String::new(), String::new(), 0),
            locked,
            vault: None,
            screen: Screen::Documents,
            tool: Tool::Report,
            tab: Tab::All,
            query: String::new(),
            selected: None,
            editor: None,
            reveal: false,
            status: None,
            lock_notice: None,
            gen_length: defaults.length,
            gen_digits: defaults.digits,
            gen_symbols: defaults.symbols,
            gen_words: 6,
            gen_french: true,
            gen_result: None,
            gen_history: Vec::new(),
            report_motif: ReportMotif::All,
            report_filter: String::new(),
            backups: Vec::new(),
            verify_password: Zeroizing::default(),
            verify_message: None,
            pending_backup: None,
            pending_delete: None,
            pending_empty_trash: false,
            clipboard_until: None,
            secure_applied: None,
            last_activity: Instant::now(),
        };
        app.apply_style(&cc.egui_ctx);
        app
    }

    fn font_size(&self) -> f32 {
        (self.settings.font_size as f32 + 2.0).max(16.0)
    }

    fn apply_style(&mut self, ctx: &Context) {
        let key = (
            self.palette.dark,
            self.settings.accent.clone(),
            self.language.to_owned(),
            self.settings.font_size,
        );
        if self.style_key == key {
            return;
        }
        theme::apply(ctx, &self.palette, self.font_size(), self.language);
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = egui::Vec2::new(10.0, 10.0);
        style.spacing.button_padding = egui::Vec2::new(16.0, 12.0);
        style.spacing.interact_size.y = 44.0;
        ctx.set_style(style);
        self.style_key = key;
    }

    fn tr(&self, source: &str) -> String {
        t(self.language, source)
    }

    fn trf(&self, source: &str, args: &[&str]) -> String {
        tf(self.language, source, args)
    }

    fn refresh_style(&mut self, ctx: &Context) {
        self.language = self.settings.resolved_language();
        self.palette = theme::palette(
            self.settings.resolved_dark(system_dark(ctx)),
            &self.settings.accent,
        );
    }

    fn lock(&mut self) {
        // Clear the clipboard on lock, as the desktop build does.
        if self.clipboard_until.take().is_some() {
            #[cfg(target_os = "android")]
            {
                let _ = android::clear_clipboard();
            }
        }
        if let Some(vault) = self.vault.take() {
            // Safety copy before the keys leave memory (also covers app exit).
            if !vault.is_read_only() {
                let _ = vault.create_backup("lock");
                let _ = vault.cleanup_backups_with_days(self.settings.backup_retention as usize, 0);
            }
            drop(vault);
        }
        self.screen = Screen::Documents;
        self.tab = Tab::All;
        self.selected = None;
        self.editor = None;
        self.reveal = false;
        self.query.clear();
        self.status = None;
        self.lock_notice = None;
        if let Some(result) = self.gen_result.take() {
            let mut result = result;
            result.zeroize();
        }
        for item in &mut self.gen_history {
            item.zeroize();
        }
        self.gen_history.clear();
        self.report_filter.clear();
        self.backups.clear();
        self.verify_password.clear();
        self.verify_message = None;
        self.pending_backup = None;
        self.pending_delete = None;
        self.pending_empty_trash = false;
        let mut locked = Locked::new(&self.path);
        if self.settings.remember_last_profile
            && let Some(last) = self
                .profile_book
                .last_profile(&self.path)
                .map(str::to_owned)
            && locked.profiles.iter().any(|name| *name == last)
        {
            locked.selected = last;
        }
        self.locked = locked;
    }

    fn create_vault(&mut self) {
        let profile = self.locked.new_profile.trim().to_owned();
        if profile.is_empty()
            || self.locked.password.chars().count() < 8
            || *self.locked.password != *self.locked.confirmation
        {
            self.locked.error = Some(self.tr(
                "Le nom du profil est requis et le mot de passe doit comporter au moins 8 caractères.",
            ));
            return;
        }
        match Vault::create(&self.path, &profile, &self.locked.password) {
            Ok(vault) => {
                self.profile_book.record_open(&self.path, &profile);
                let _ = self.profile_book.save(&self.profile_book_path);
                self.locked.password.clear();
                self.locked.confirmation.clear();
                self.locked.new_profile.clear();
                self.locked.error = None;
                self.locked.clear_failures(&self.path);
                self.vault = Some(vault);
                self.enter_vault();
            }
            Err(error) => {
                self.locked.error = Some(error_text(self.language, &error));
            }
        }
    }

    fn enter_vault(&mut self) {
        self.screen = Screen::Documents;
        self.tab = Tab::All;
        self.selected = None;
        self.editor = None;
        self.reveal = false;
        self.query.clear();
        self.status = None;
        self.lock_notice = None;
        self.settings_draft = self.settings.clone();
        self.last_activity = Instant::now();
    }

    fn unlock(&mut self) {
        if self.locked.retry_at.is_some() {
            return;
        }
        let profile = self.locked.selected.clone();
        if profile.is_empty() {
            return;
        }
        let result = VaultFile::read(&self.path)
            .and_then(|file| file.unlock(&profile, &self.locked.password, false));
        match result {
            Ok(mut vault) => {
                let _ = vault.purge_trash(self.settings.trash_retention_days);
                kitten_vault::templates::migrate_legacy_to_vault(&mut vault, &self.templates_path);
                self.templates = TemplateStore {
                    templates: vault.templates(),
                };
                self.profile_book.record_open(&self.path, &profile);
                let _ = self.profile_book.save(&self.profile_book_path);
                self.locked.password.clear();
                self.locked.error = None;
                self.locked.clear_failures(&self.path);
                self.vault = Some(vault);
                self.enter_vault();
            }
            Err(error) => {
                self.locked.record_failure(&self.path);
                self.locked.error = Some(error_text(self.language, &error));
            }
        }
    }

    fn visible_docs(&self) -> Vec<Document> {
        let Some(vault) = &self.vault else {
            return Vec::new();
        };
        match self.tab {
            Tab::Trash => vault.trash().to_vec(),
            Tab::All | Tab::Favorites => {
                let query = self.query.trim().to_lowercase();
                vault
                    .entries()
                    .iter()
                    .filter(|doc| {
                        if self.tab == Tab::Favorites && !doc.favorite {
                            return false;
                        }
                        if query.is_empty() {
                            return true;
                        }
                        doc.site.to_lowercase().contains(&query)
                            || doc.username.to_lowercase().contains(&query)
                            || doc.url.to_lowercase().contains(&query)
                            || doc.category.to_lowercase().contains(&query)
                            || doc
                                .tags
                                .iter()
                                .any(|tag| tag.to_lowercase().contains(&query))
                    })
                    .cloned()
                    .collect()
            }
        }
    }

    fn new_document(&mut self, kind: Kind) {
        self.editor = Some(Editor {
            doc: Document::new(kind),
            tags: String::new(),
            totps: Vec::new(),
            template_name: String::new(),
            show_password: false,
            error: None,
        });
        self.selected = None;
        self.reveal = false;
    }

    fn edit_selected(&mut self) {
        let Some(doc) = self.selected_doc() else {
            return;
        };
        let tags = doc.tags.join(", ");
        let totps = doc.totp_list();
        self.editor = Some(Editor {
            doc,
            tags,
            totps,
            template_name: String::new(),
            show_password: false,
            error: None,
        });
    }

    fn selected_doc(&self) -> Option<Document> {
        let id = self.selected.as_ref()?;
        self.vault
            .as_ref()?
            .entries()
            .iter()
            .find(|doc| doc.id == *id)
            .cloned()
    }

    fn save_editor(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let mut doc = editor.doc.clone();
        let tags_input = editor.tags.clone();
        let raw_totps = editor.totps.clone();
        let title = doc.site.trim().to_owned();
        if title.is_empty() {
            if let Some(editor) = self.editor.as_mut() {
                editor.error = Some(t(
                    self.language,
                    "Un titre est requis. Vérifiez le type de document, ses étiquettes et sa clé TOTP.",
                ));
            }
            return;
        }
        doc.site = title;
        doc.tags = tags_input
            .split(',')
            .map(str::trim)
            .filter(|tag| !tag.is_empty())
            .map(str::to_owned)
            .collect();
        // Drop empty TOTP rows and expand `otpauth://` links, as the desktop
        // editor does.
        let mut totps = Vec::new();
        for mut totp in raw_totps {
            let secret = totp.secret.trim().to_owned();
            if secret.is_empty() {
                continue;
            }
            if secret.starts_with("otpauth://") {
                match Totp::from_uri(&secret) {
                    Ok(config) => totp = config,
                    Err(error) => {
                        if let Some(editor) = self.editor.as_mut() {
                            editor.error = Some(error_text(self.language, &error));
                        }
                        return;
                    }
                }
            } else {
                totp.secret = secret;
            }
            totps.push(totp);
        }
        doc.set_totp_list(&totps);
        let result = match self.vault.as_mut() {
            Some(vault) => vault.save_document(doc.clone()),
            None => return,
        };
        match result {
            Ok(()) => {
                self.selected = Some(doc.id.clone());
                self.editor = None;
                self.reveal = false;
                self.status = None;
            }
            Err(error) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.error = Some(error_text(self.language, &error));
                }
            }
        }
    }

    fn toggle_favorite(&mut self) {
        let Some(mut doc) = self.selected_doc() else {
            return;
        };
        doc.favorite = !doc.favorite;
        if let Some(vault) = self.vault.as_mut()
            && let Err(error) = vault.save_document(doc)
        {
            self.status = Some(error_text(self.language, &error));
        }
    }

    fn delete_selected(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        if let Some(vault) = self.vault.as_mut() {
            match vault.move_to_trash(&id) {
                Ok(()) => {
                    self.selected = None;
                    self.reveal = false;
                }
                Err(error) => self.status = Some(error_text(self.language, &error)),
            }
        }
    }

    fn restore_document(&mut self, id: &str) {
        if let Some(vault) = self.vault.as_mut() {
            match vault.restore(id) {
                Ok(()) => self.status = None,
                Err(error) => self.status = Some(error_text(self.language, &error)),
            }
        }
    }

    fn copy(&mut self, ctx: &Context, label: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        ctx.copy_text(value.to_owned());
        let translated = t(self.language, label);
        #[cfg(target_os = "android")]
        let copied = android::set_clipboard(&translated, value);
        #[cfg(not(target_os = "android"))]
        let copied = true;
        if copied {
            self.clipboard_until =
                Some(Instant::now() + Duration::from_secs(self.settings.clipboard_clear_seconds));
        }
        self.status = Some(if copied {
            format!("{translated} ✓")
        } else {
            format!("{translated} ✗")
        });
    }

    fn render(&mut self, ctx: &Context) {
        self.refresh_style(ctx);
        self.apply_style(ctx);
        // Android window flag FLAG_SECURE, applied once per setting change.
        #[cfg(target_os = "android")]
        if self.secure_applied != Some(self.settings.screenshot_protection) {
            if android::set_secure_screen(self.settings.screenshot_protection) {
                self.secure_applied = Some(self.settings.screenshot_protection);
            } else {
                // Retry on the next frame only while the Activity is not ready yet.
                self.secure_applied = None;
            }
        }

        // Keep a one-second heartbeat while the vault is open (auto-lock timer,
        // TOTP countdown) or while an unlock delay is running. egui only
        // repaints on input otherwise, so without this nothing would tick.
        if self.vault.is_some() || self.locked.retry_at.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if let Some(until) = self.clipboard_until
            && Instant::now() >= until
        {
            #[cfg(target_os = "android")]
            {
                let _ = android::clear_clipboard();
            }
            self.clipboard_until = None;
            if self
                .status
                .as_deref()
                .is_some_and(|status| status.ends_with('✓'))
            {
                self.status = None;
            }
        }

        // Any pointer or key activity resets the auto-lock timer.
        let active = ctx.input(|input| {
            input.pointer.any_down()
                || input.pointer.any_pressed()
                || input.key_pressed(egui::Key::Tab)
                || !input.events.is_empty()
        });
        if active {
            self.last_activity = Instant::now();
        }
        if self.vault.is_some() {
            let limit = Duration::from_secs(self.settings.automatic_lock_minutes().max(1) * 60);
            if self.last_activity.elapsed() >= limit {
                self.lock();
            }
        }
        if self
            .locked
            .retry_at
            .is_some_and(|until| Instant::now() >= until)
        {
            self.locked.retry_at = None;
            save_lockout(&self.path, self.locked.failures, None);
        }

        if self.vault.is_none() {
            self.render_lock(ctx);
            return;
        }
        self.render_top_bar(ctx);
        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            if self.editor.is_some() {
                self.editor = None;
            } else if self.selected.is_some() {
                self.selected = None;
                self.reveal = false;
            } else if self.screen == Screen::Settings || self.screen == Screen::Tools {
                self.screen = Screen::Documents;
            }
        }
        self.render_bottom_nav(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(self.palette.background))
            .show(ctx, |ui| {
                Frame::new()
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        if let Some(status) = self.status.clone() {
                            ui.label(RichText::new(status).size(13.0).color(self.palette.mint));
                            ui.add_space(4.0);
                        }
                        match self.screen {
                            Screen::Settings => self.render_settings(ui),
                            Screen::Tools => self.render_tools(ui),
                            Screen::Documents => {
                                if self.editor.is_some() {
                                    self.render_editor(ui);
                                } else if self.selected.is_some() {
                                    self.render_detail(ui);
                                } else {
                                    self.render_documents(ui);
                                }
                            }
                        }
                    });
            });
    }

    fn render_top_bar(&mut self, ctx: &Context) {
        let palette = self.palette;
        let mut lock_now = false;
        let mut open_settings = false;
        let mut close_settings = false;
        egui::TopBottomPanel::top("mobile-top")
            .frame(Frame::new().fill(palette.surface).inner_margin(Margin {
                left: 14,
                right: 14,
                top: 10 + top_inset(),
                bottom: 10,
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Kitten Vault")
                            .size(20.0)
                            .strong()
                            .color(palette.text),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new(self.tr("Verrouiller"))))
                            .clicked()
                        {
                            lock_now = true;
                        }
                        let label = if self.screen == Screen::Settings {
                            self.tr("Retour")
                        } else {
                            self.tr("Réglages")
                        };
                        if ui.add(egui::Button::new(RichText::new(label))).clicked() {
                            if self.screen == Screen::Settings {
                                close_settings = true;
                            } else {
                                open_settings = true;
                            }
                        }
                    });
                });
            });
        if lock_now {
            self.lock();
        } else if open_settings {
            self.settings_draft = self.settings.clone();
            self.screen = Screen::Settings;
        } else if close_settings {
            self.screen = Screen::Documents;
            self.status = None;
        }
    }

    fn render_bottom_nav(&mut self, ctx: &Context) {
        if self.screen != Screen::Documents || self.editor.is_some() || self.selected.is_some() {
            return;
        }
        let palette = self.palette;
        let mut changed: Option<Tab> = None;
        egui::TopBottomPanel::bottom("mobile-nav")
            .frame(Frame::new().fill(palette.surface).inner_margin(Margin {
                left: 10,
                right: 10,
                top: 8,
                bottom: 8 + bottom_inset(),
            }))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 20.0) / 3.0;
                    for (tab, label) in [
                        (Tab::All, self.tr("DOCUMENTS")),
                        (Tab::Favorites, self.tr("Favoris")),
                        (Tab::Trash, self.tr("Corbeille")),
                    ] {
                        let active = self.tab == tab;
                        let color = if active {
                            palette.accent_bright
                        } else {
                            palette.muted
                        };
                        let button =
                            egui::Button::new(RichText::new(label).color(color)).fill(if active {
                                palette.selection
                            } else {
                                Color32::TRANSPARENT
                            });
                        if ui.add_sized([width, TOUCH_HEIGHT], button).clicked() {
                            changed = Some(tab);
                        }
                    }
                });
            });
        if let Some(tab) = changed {
            self.tab = tab;
            self.selected = None;
            self.editor = None;
            self.reveal = false;
        }
    }

    fn render_lock(&mut self, ctx: &Context) {
        let palette = self.palette;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.background))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        Frame::new()
                            .inner_margin(Margin::symmetric(20, 16))
                            .show(ui, |ui| {
                                ui.add_space(28.0 + f32::from(top_inset()));
                                ui.label(
                                    RichText::new("Kitten Vault")
                                        .size(28.0)
                                        .strong()
                                        .color(palette.text),
                                );
                                ui.label(
                                    RichText::new(self.tr("COFFRE LOCAL"))
                                        .size(12.0)
                                        .color(palette.accent_bright),
                                );
                                ui.add_space(18.0);
                                if let Some(notice) = self.lock_notice.clone() {
                                    ui.label(RichText::new(notice).color(palette.mint));
                                    ui.add_space(8.0);
                                }

                                if self.locked.creating {
                                    self.lock_creating_form(ui);
                                    return;
                                }

                                if let Ok(file) = VaultFile::read(&self.path) {
                                    let names: Vec<&str> = file.profiles().collect::<Vec<_>>();
                                    ui.label(
                                        RichText::new(self.trf(
                                            "Format V{} · profils : {}",
                                            &[&file.version().to_string(), &names.join(", ")],
                                        ))
                                        .size(13.0)
                                        .color(palette.muted),
                                    );
                                }
                                ui.add_space(8.0);
                                if self.locked.profiles.len() > 1 {
                                    ui.label(RichText::new(self.tr("Profil")).color(palette.muted));
                                    egui::ComboBox::from_id_salt("mobile-profile")
                                        .selected_text(self.locked.selected.clone())
                                        .show_ui(ui, |ui| {
                                            for name in self.locked.profiles.clone() {
                                                ui.selectable_value(
                                                    &mut self.locked.selected,
                                                    name.clone(),
                                                    name,
                                                );
                                            }
                                        });
                                    ui.add_space(8.0);
                                }
                                let master_label = self.tr("Mot de passe maître");
                                ui.label(RichText::new(master_label.clone()).color(palette.muted));
                                ui.add(
                                    TextEdit::singleline(&mut *self.locked.password)
                                        .password(true)
                                        .hint_text(master_label)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.add_space(10.0);

                                let waiting = self
                                    .locked
                                    .retry_at
                                    .map(|until| until.saturating_duration_since(Instant::now()));
                                if let Some(waiting) = waiting {
                                    let seconds = waiting.as_secs() + 1;
                                    ui.label(
                                        RichText::new(format!("⏳ {seconds} s"))
                                            .color(palette.orange),
                                    );
                                }
                                if let Some(error) = self.locked.error.clone() {
                                    ui.label(RichText::new(error).color(palette.error));
                                }
                                ui.add_space(6.0);
                                let unlock_label = self.tr("Déverrouiller");
                                if action_button(ui, &unlock_label, true, &palette)
                                    && waiting.is_none()
                                {
                                    self.unlock();
                                }
                                if self.locked.missing {
                                    ui.add_space(8.0);
                                    let create_label = self.tr("Créer un coffre");
                                    if action_button(ui, &create_label, false, &palette) {
                                        self.locked.creating = true;
                                    }
                                }
                            });
                    });
            });
    }

    fn lock_creating_form(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let title_label = self.tr("NOUVEAU COFFRE");
        let profile_label = self.tr("Nom du profil");
        let master_label = self.tr("Mot de passe maître");
        let confirm_label = self.tr("Confirmer le mot de passe");
        ui.label(
            RichText::new(title_label)
                .size(12.0)
                .color(palette.accent_bright),
        );
        ui.add_space(6.0);
        ui.label(RichText::new(profile_label.clone()).color(palette.muted));
        ui.add(
            TextEdit::singleline(&mut self.locked.new_profile)
                .hint_text(profile_label)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.label(RichText::new(master_label.clone()).color(palette.muted));
        ui.add(
            TextEdit::singleline(&mut *self.locked.password)
                .password(true)
                .hint_text(master_label)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.label(RichText::new(confirm_label.clone()).color(palette.muted));
        ui.add(
            TextEdit::singleline(&mut *self.locked.confirmation)
                .password(true)
                .hint_text(confirm_label)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(10.0);
        if let Some(error) = self.locked.error.clone() {
            ui.label(RichText::new(error).color(palette.error));
            ui.add_space(4.0);
        }
        let create_label = self.tr("Créer le coffre V8");
        if action_button(ui, &create_label, true, &palette) {
            self.create_vault();
        }
        if !self.locked.missing {
            ui.add_space(8.0);
            let cancel_label = self.tr("Annuler");
            if action_button(ui, &cancel_label, false, &palette) {
                self.locked.creating = false;
                self.locked.error = None;
                self.locked.password.clear();
                self.locked.confirmation.clear();
            }
        }
    }

    fn render_documents(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        if self.tab != Tab::Trash {
            let search_hint = self.tr("Rechercher un document…");
            ui.add(
                TextEdit::singleline(&mut self.query)
                    .hint_text(search_hint)
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 8.0) / 2.0;
                if ui
                    .add_sized(
                        [width, TOUCH_HEIGHT],
                        egui::Button::new(RichText::new(self.tr("Nouveau compte"))),
                    )
                    .clicked()
                {
                    self.new_document(Kind::Account);
                }
                if ui
                    .add_sized(
                        [width, TOUCH_HEIGHT],
                        egui::Button::new(RichText::new(self.tr("Nouvelle note"))),
                    )
                    .clicked()
                {
                    self.new_document(Kind::Note);
                }
            });
            ui.add_space(8.0);
            let tools_label = self.tr("Outils");
            if ui
                .add_sized(
                    [ui.available_width(), 40.0],
                    egui::Button::new(RichText::new(tools_label)),
                )
                .clicked()
            {
                self.open_tools(Tool::Report);
            }
            ui.add_space(8.0);
        }
        let docs = self.visible_docs();
        if docs.is_empty() {
            let message = if self.query.trim().is_empty() {
                self.tr("Aucun document")
            } else {
                self.tr("Aucun élément ne correspond au filtre.")
            };
            ui.add_space(24.0);
            ui.label(RichText::new(message).color(palette.muted));
            return;
        }
        let mut cancel_empty = false;
        let mut confirm_empty = false;
        if self.tab == Tab::Trash {
            if self.pending_empty_trash {
                ui.label(RichText::new(self.tr("Vider la corbeille ?")).color(palette.text));
                ui.horizontal(|ui| {
                    if ui.button(self.tr("Confirmer")).clicked() {
                        confirm_empty = true;
                    }
                    if ui.button(self.tr("Annuler")).clicked() {
                        cancel_empty = true;
                    }
                });
            } else if ui.button(self.tr("Vider la corbeille")).clicked() {
                self.pending_empty_trash = true;
            }
            ui.add_space(8.0);
        }
        let mut pending_delete: Option<String> = None;
        let mut delete_now: Option<String> = None;
        let mut cancel_delete = false;
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                for doc in docs {
                    let title = if doc.site.trim().is_empty() {
                        self.tr("Document")
                    } else {
                        doc.site.clone()
                    };
                    let subtitle = match (&doc.kind, self.tab) {
                        (_, Tab::Trash) => doc.category.clone(),
                        (Kind::Account, _) if !doc.username.is_empty() => doc.username.clone(),
                        (_, _) => doc.category.clone(),
                    };
                    let mut clicked = false;
                    let mut restore = false;
                    let frame = Frame::new()
                        .fill(palette.surface)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::symmetric(14, 12));
                    let response = frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let mut title_text =
                                RichText::new(title.clone()).size(16.0).color(palette.text);
                            if doc.favorite {
                                title_text = title_text.strong();
                            }
                            ui.label(title_text);
                            if self.tab == Tab::Trash {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if self.pending_delete.as_deref() == Some(doc.id.as_str()) {
                                            if ui.button(self.tr("Confirmer")).clicked() {
                                                delete_now = Some(doc.id.clone());
                                            }
                                            if ui.button(self.tr("Annuler")).clicked() {
                                                cancel_delete = true;
                                            }
                                        } else {
                                            if ui.button(self.tr("Supprimer")).clicked() {
                                                pending_delete = Some(doc.id.clone());
                                            }
                                            if ui.button(self.tr("Restaurer")).clicked() {
                                                restore = true;
                                            }
                                        }
                                    },
                                );
                            }
                        });
                        let mut line = subtitle;
                        if doc.kind == Kind::Note {
                            line = self.tr("Note");
                        }
                        if !doc.tags.is_empty() {
                            line = format!("{line} · {}", doc.tags.join(", "));
                        }
                        ui.label(RichText::new(line).size(13.0).color(palette.muted));
                    });
                    if self.tab == Tab::Trash {
                        // Do not add a click surface over the card here: it
                        // would sit above the Restore button and swallow taps.
                        if restore {
                            self.restore_document(&doc.id);
                            continue;
                        }
                    } else if response.response.interact(egui::Sense::click()).clicked() {
                        clicked = true;
                    }
                    if clicked {
                        self.selected = Some(doc.id.clone());
                        self.reveal = false;
                        ui.add_space(6.0);
                        break;
                    }
                    ui.add_space(8.0);
                }
            });
        if cancel_empty {
            self.pending_empty_trash = false;
        }
        if confirm_empty {
            let outcome = self.vault.as_mut().map(Vault::empty_trash);
            match outcome {
                Some(Ok(())) => {
                    self.pending_empty_trash = false;
                    self.pending_delete = None;
                    self.status = None;
                }
                Some(Err(error)) => self.status = Some(error_text(self.language, &error)),
                None => {}
            }
        }
        if cancel_delete {
            self.pending_delete = None;
        }
        if let Some(id) = pending_delete {
            self.pending_delete = Some(id);
        }
        if let Some(id) = delete_now
            && let Some(vault) = self.vault.as_mut()
        {
            match vault.permanently_delete(&id) {
                Ok(()) => {
                    self.pending_delete = None;
                    self.status = None;
                }
                Err(error) => self.status = Some(error_text(self.language, &error)),
            }
        }
    }

    fn render_detail(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let Some(doc) = self.selected_doc() else {
            self.selected = None;
            return;
        };
        let mut back = false;
        let mut edit = false;
        let mut favorite = false;
        let mut delete = false;
        let mut restore_revision: Option<String> = None;
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(self.tr("Retour")).clicked() {
                        back = true;
                    }
                    ui.label(
                        RichText::new(doc.site.clone())
                            .size(18.0)
                            .strong()
                            .color(palette.text),
                    );
                });
                ui.add_space(6.0);
                let mut meta = match doc.kind {
                    Kind::Account => self.tr("Compte"),
                    Kind::Note => self.tr("Note"),
                };
                if !doc.category.is_empty() {
                    meta = format!("{meta} · {}", doc.category);
                }
                ui.label(RichText::new(meta).size(13.0).color(palette.muted));
                if !doc.tags.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "{}: {}",
                            self.tr("Étiquettes"),
                            doc.tags.join(", ")
                        ))
                        .size(13.0)
                        .color(palette.muted),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(self.tr("Modifier")).clicked() {
                        edit = true;
                    }
                    let fav_label = if doc.favorite {
                        format!("★ {}", self.tr("Favori"))
                    } else {
                        format!("☆ {}", self.tr("Favori"))
                    };
                    if ui.button(fav_label).clicked() {
                        favorite = true;
                    }
                    if ui
                        .button(RichText::new(self.tr("Supprimer")).color(palette.error))
                        .clicked()
                    {
                        delete = true;
                    }
                });
                ui.add_space(10.0);

                let mut copies: Vec<(&'static str, String, String)> = Vec::new();
                if doc.kind == Kind::Account {
                    if !doc.username.is_empty() {
                        copies.push((
                            "Copier l’identifiant",
                            self.tr("Identifiant"),
                            doc.username.clone(),
                        ));
                    }
                    copies.push((
                        "Copier le mot de passe",
                        self.tr("Mot de passe"),
                        String::new(),
                    ));
                }
                if !doc.url.is_empty() {
                    copies.push(("Copier", self.tr("Adresse web"), doc.url.clone()));
                }
                if !doc.notes.is_empty() {
                    copies.push(("Copier la note", self.tr("Notes"), doc.notes.clone()));
                }
                for (copy_label, label, value) in copies {
                    if label == self.tr("Mot de passe") && value.is_empty() {
                        continue;
                    }
                    card(ui, &palette, |ui| {
                        ui.label(RichText::new(label.clone()).size(12.0).color(palette.muted));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(value.clone()).size(15.0).color(palette.text),
                                )
                                .wrap(),
                            );
                        });
                        if ui.button(self.tr(copy_label)).clicked() {
                            self.copy(ui.ctx(), copy_label, &value);
                        }
                    });
                    ui.add_space(8.0);
                }

                if doc.kind == Kind::Account {
                    card(ui, &palette, |ui| {
                        ui.label(
                            RichText::new(self.tr("Mot de passe"))
                                .size(12.0)
                                .color(palette.muted),
                        );
                        ui.horizontal(|ui| {
                            let shown = if self.reveal {
                                doc.password.clone()
                            } else {
                                "••••••••••••".to_owned()
                            };
                            ui.label(RichText::new(shown).size(15.0).color(palette.text));
                            let toggle = if self.reveal {
                                self.tr("Masquer")
                            } else {
                                self.tr("Afficher")
                            };
                            if ui.button(toggle).clicked() {
                                self.reveal = !self.reveal;
                            }
                            if ui.button(self.tr("Copier")).clicked() {
                                self.copy(ui.ctx(), "Copier le mot de passe", &doc.password);
                            }
                        });
                    });
                    ui.add_space(8.0);
                }

                let totp_list = doc.totp_list();
                if !totp_list.is_empty() {
                    let now = now_epoch();
                    card(ui, &palette, |ui| {
                        ui.label(
                            RichText::new(self.tr("Codes TOTP"))
                                .size(12.0)
                                .color(palette.muted),
                        );
                        let mut copy_code: Option<String> = None;
                        for totp in &totp_list {
                            let code = totp.code(now).unwrap_or_default();
                            let period = totp.period.max(1);
                            let remaining = period - (now % period);
                            ui.horizontal(|ui| {
                                if !totp.label.is_empty() {
                                    ui.label(RichText::new(totp.label.clone()).color(palette.text));
                                }
                                ui.label(
                                    RichText::new(if code.is_empty() {
                                        "------".to_owned()
                                    } else {
                                        code.clone()
                                    })
                                    .size(20.0)
                                    .strong()
                                    .color(palette.accent_bright),
                                );
                                ui.label(
                                    RichText::new(format!("{remaining} s"))
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                            });
                            if ui.button(self.tr("Copier le code TOTP")).clicked() {
                                copy_code = Some(code);
                            }
                        }
                        if let Some(code) = copy_code {
                            self.copy(ui.ctx(), "Copier le code TOTP", &code);
                        }
                    });
                    ui.add_space(8.0);
                }

                let history: Vec<_> = self
                    .vault
                    .as_ref()
                    .map(|vault| {
                        vault
                            .history()
                            .iter()
                            .rev()
                            .filter(|item| item.entry_id == doc.id)
                            .cloned()
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                ui.label(
                    RichText::new(self.tr("Historique"))
                        .size(14.0)
                        .strong()
                        .color(palette.text),
                );
                if history.is_empty() {
                    ui.label(
                        RichText::new(self.tr("Aucune version"))
                            .size(13.0)
                            .color(palette.muted),
                    );
                }
                let restore_label = self.tr("Restaurer cette version");
                for item in &history {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                item.timestamp,
                                self.tr(history_label(&item.action))
                            ))
                            .size(12.0)
                            .color(palette.muted),
                        );
                        if ui.button(restore_label.clone()).clicked() {
                            restore_revision = Some(item.id.clone());
                        }
                    });
                }
            });
        if back {
            self.selected = None;
            self.reveal = false;
            self.status = None;
        }
        if edit {
            self.edit_selected();
        }
        if favorite {
            self.toggle_favorite();
        }
        if delete {
            self.delete_selected();
        }
        if let Some(revision) = restore_revision {
            let result = self
                .vault
                .as_mut()
                .map(|vault| vault.restore_revision(&revision));
            match result {
                Some(Ok(())) => {
                    self.reveal = false;
                    self.status = None;
                }
                Some(Err(error)) => self.status = Some(error_text(self.language, &error)),
                None => {}
            }
        }
    }

    fn render_editor(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let label_title = self.tr("Titre");
        let label_username = self.tr("Identifiant");
        let label_password = self.tr("Mot de passe");
        let label_url = self.tr("Adresse web");
        let label_category = self.tr("Catégorie");
        let label_tags = self.tr("Étiquettes");
        let label_notes = self.tr("Notes");
        let label_cancel = self.tr("Annuler");
        let label_show = self.tr("Afficher");
        let label_hide = self.tr("Masquer");
        let label_save = self.tr("Enregistrer");
        let label_totp = self.tr("Codes TOTP");
        let label_code = self.tr("Code");
        let label_remove = self.tr("Retirer");
        let label_totp_label = self.tr("Étiquette du code");
        let label_totp_secret = self.tr("Clé Base32 ou lien otpauth");
        let label_digits_6 = self.tr("6 chiffres");
        let label_digits_8 = self.tr("8 chiffres");
        let label_add_totp = self.tr("Ajouter un code TOTP");
        let label_templates = self.tr("Modèles");
        let label_template_name = self.tr("Nom du modèle");
        let label_save_template = self.tr("Enregistrer le modèle");
        let label_delete = self.tr("Supprimer");
        let label_generate = self.tr("Générer un mot de passe");
        let label_generate_phrase = self.tr("Générer une phrase de passe");
        let label_open_generator = self.tr("Générateur…");
        let template_list = self.templates.templates.clone();
        let gen_length = self.gen_length;
        let gen_digits = self.gen_digits;
        let gen_symbols = self.gen_symbols;
        let gen_words = self.gen_words;
        let wordlist = if self.gen_french {
            Wordlist::French
        } else {
            Wordlist::English
        };
        let heading = match self.editor.as_ref().map(|editor| {
            (
                editor.doc.site.is_empty() && editor.doc.username.is_empty(),
                editor.doc.kind == Kind::Note,
            )
        }) {
            Some((true, false)) => self.tr("Nouveau compte"),
            Some((true, true)) => self.tr("Nouvelle note"),
            _ => self.tr("Modifier"),
        };
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let mut save = false;
        let mut cancel = false;
        let mut open_generator = false;
        let mut remove_template: Option<String> = None;
        let mut save_template = false;
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(label_cancel.clone()).clicked() {
                        cancel = true;
                    }
                    ui.label(
                        RichText::new(heading.clone())
                            .size(18.0)
                            .strong()
                            .color(palette.text),
                    );
                });
                ui.add_space(8.0);
                field(ui, &label_title, &mut editor.doc.site, false);
                if editor.doc.kind == Kind::Account {
                    field(ui, &label_username, &mut editor.doc.username, false);
                    ui.label(
                        RichText::new(label_password.clone())
                            .size(12.0)
                            .color(palette.muted),
                    );
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut editor.doc.password)
                                .password(!editor.show_password)
                                .desired_width(ui.available_width() - 96.0),
                        );
                        let toggle = if editor.show_password {
                            label_hide.clone()
                        } else {
                            label_show.clone()
                        };
                        if ui.button(toggle).clicked() {
                            editor.show_password = !editor.show_password;
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(label_generate.clone()).clicked()
                            && let Ok(password) = generate_password_with(&PasswordOptions {
                                length: gen_length,
                                digits: gen_digits,
                                symbols: gen_symbols,
                            })
                        {
                            editor.doc.password.zeroize();
                            editor.doc.password = password;
                        }
                        if ui.button(label_generate_phrase.clone()).clicked()
                            && let Ok(password) = generate_passphrase(gen_words, wordlist)
                        {
                            editor.doc.password.zeroize();
                            editor.doc.password = password;
                        }
                        if ui.button(label_open_generator.clone()).clicked() {
                            open_generator = true;
                        }
                    });
                    ui.add_space(8.0);
                    field(ui, &label_url, &mut editor.doc.url, false);
                    ui.label(
                        RichText::new(label_totp.clone())
                            .size(12.0)
                            .color(palette.muted),
                    );
                    let mut remove_totp: Option<usize> = None;
                    for (index, totp) in editor.totps.iter_mut().enumerate() {
                        card(ui, &palette, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{} {}", label_code, index + 1))
                                        .size(12.0)
                                        .color(palette.muted),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button(label_remove.clone()).clicked() {
                                            remove_totp = Some(index);
                                        }
                                    },
                                );
                            });
                            field(ui, &label_totp_label, &mut totp.label, false);
                            field(ui, &label_totp_secret, &mut totp.secret, false);
                            ui.horizontal(|ui| {
                                egui::ComboBox::from_id_salt(("mobile-totp-algorithm", index))
                                    .selected_text(totp.algorithm.clone())
                                    .show_ui(ui, |ui| {
                                        for name in ["SHA1", "SHA256", "SHA512"] {
                                            ui.selectable_value(
                                                &mut totp.algorithm,
                                                name.to_owned(),
                                                name,
                                            );
                                        }
                                    });
                                let digits_text = if totp.digits == 8 {
                                    label_digits_8.clone()
                                } else {
                                    label_digits_6.clone()
                                };
                                egui::ComboBox::from_id_salt(("mobile-totp-digits", index))
                                    .selected_text(digits_text)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut totp.digits,
                                            6,
                                            label_digits_6.clone(),
                                        );
                                        ui.selectable_value(
                                            &mut totp.digits,
                                            8,
                                            label_digits_8.clone(),
                                        );
                                    });
                                egui::ComboBox::from_id_salt(("mobile-totp-period", index))
                                    .selected_text(format!("{} s", totp.period))
                                    .show_ui(ui, |ui| {
                                        for period in [30_u64, 60] {
                                            ui.selectable_value(
                                                &mut totp.period,
                                                period,
                                                format!("{period} s"),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.add_space(8.0);
                    }
                    if let Some(index) = remove_totp {
                        editor.totps.remove(index);
                    }
                    if ui
                        .add_sized(
                            [ui.available_width(), 40.0],
                            egui::Button::new(RichText::new(label_add_totp.clone())),
                        )
                        .clicked()
                    {
                        editor.totps.push(Totp::from_secret(String::new()));
                    }
                    ui.add_space(8.0);
                }
                field(ui, &label_category, &mut editor.doc.category, false);
                ui.label(RichText::new(label_tags).size(12.0).color(palette.muted));
                ui.add(
                    TextEdit::singleline(&mut editor.tags)
                        .hint_text("a, b, c")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);
                ui.label(RichText::new(label_notes).size(12.0).color(palette.muted));
                ui.add(
                    TextEdit::multiline(&mut editor.doc.notes)
                        .desired_width(f32::INFINITY)
                        .desired_rows(6),
                );
                if editor.doc.kind == Kind::Note {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(label_templates.clone())
                            .size(12.0)
                            .color(palette.muted),
                    );
                    let mut apply_template: Option<usize> = None;
                    for (index, template) in template_list.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui.button(template.name.clone()).clicked() {
                                apply_template = Some(index);
                            }
                            if ui.button(label_delete.clone()).clicked() {
                                remove_template = Some(template.name.clone());
                            }
                        });
                    }
                    if let Some(index) = apply_template
                        && let Some(template) = template_list.get(index)
                    {
                        editor.doc.site = template.title.clone();
                        editor.doc.notes = template.notes.clone();
                        editor.doc.category = template.category.clone();
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(label_template_name.clone())
                            .size(12.0)
                            .color(palette.muted),
                    );
                    ui.add(
                        TextEdit::singleline(&mut editor.template_name)
                            .hint_text(label_template_name.clone())
                            .desired_width(f32::INFINITY),
                    );
                    ui.add_space(6.0);
                    if ui
                        .add_sized(
                            [ui.available_width(), 40.0],
                            egui::Button::new(RichText::new(label_save_template.clone())),
                        )
                        .clicked()
                    {
                        save_template = true;
                    }
                }
                if let Some(error) = editor.error.clone() {
                    ui.add_space(6.0);
                    ui.label(RichText::new(error).color(palette.error));
                }
                ui.add_space(10.0);
                let save_label = label_save.clone();
                if action_button(ui, &save_label, true, &palette) {
                    save = true;
                }
            });
        if cancel {
            self.editor = None;
        }
        if save {
            self.save_editor();
        }
        if open_generator && self.editor.is_some() {
            self.open_tools(Tool::Generator);
        }
        if let Some(name) = remove_template {
            self.templates.remove(&name);
            if let Err(error) = self.persist_templates() {
                self.status = Some(error_text(self.language, &error));
            }
        }
        if save_template {
            let template = self.editor.as_ref().map(|editor| NoteTemplate {
                name: editor.template_name.trim().to_owned(),
                title: editor.doc.site.trim().to_owned(),
                notes: editor.doc.notes.clone(),
                category: editor.doc.category.trim().to_owned(),
            });
            if let Some(template) = template {
                if self.templates.upsert(template).is_ok() {
                    match self.persist_templates() {
                        Ok(()) => {
                            if let Some(editor) = self.editor.as_mut() {
                                editor.template_name.clear();
                            }
                            self.status = Some(self.tr("Modèle enregistré."));
                        }
                        Err(error) => self.status = Some(error_text(self.language, &error)),
                    }
                } else {
                    self.status = Some(self.tr("Nom de modèle requis (60 caractères maximum)."));
                }
            }
        }
    }

    fn open_tools(&mut self, tool: Tool) {
        self.screen = Screen::Tools;
        self.tool = tool;
        self.status = None;
        self.verify_message = None;
        self.verify_password.clear();
        self.pending_backup = None;
        self.refresh_backups();
    }

    fn refresh_backups(&mut self) {
        self.backups = self
            .vault
            .as_ref()
            .map(Vault::list_backups)
            .unwrap_or_default();
    }

    fn remember_generated(&mut self, value: String) {
        if let Some(old) = self.gen_result.replace(value.clone()) {
            let mut old = old;
            old.zeroize();
        }
        self.gen_history.retain(|item| *item != value);
        self.gen_history.insert(0, value);
        if self.gen_history.len() > 10 {
            let mut dropped = self.gen_history.split_off(10);
            for item in &mut dropped {
                item.zeroize();
            }
        }
    }

    /// Saves the in-memory templates into the encrypted vault profile.
    fn persist_templates(&mut self) -> Result<(), VaultError> {
        let Some(vault) = self.vault.as_mut() else {
            return Ok(());
        };
        vault.save_templates(&self.templates.templates)
    }

    fn render_tools(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let mut back = false;
        let mut selected: Option<Tool> = None;
        ui.horizontal(|ui| {
            let back_label = self.tr("Retour");
            if ui.button(back_label).clicked() {
                back = true;
            }
            let heading = self.tr("Outils");
            ui.label(
                RichText::new(heading)
                    .size(18.0)
                    .strong()
                    .color(palette.text),
            );
        });
        ui.add_space(6.0);
        let report_label = self.tr("Rapport");
        let generator_label = self.tr("Générateur…");
        let backups_label = self.tr("Sauvegardes");
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 20.0) / 3.0;
            for (candidate, label) in [
                (Tool::Report, report_label),
                (Tool::Generator, generator_label),
                (Tool::Backups, backups_label),
            ] {
                let active = self.tool == candidate;
                let button = egui::Button::new(RichText::new(label).size(14.0).color(if active {
                    palette.accent_bright
                } else {
                    palette.muted
                }))
                .fill(if active {
                    palette.selection
                } else {
                    Color32::TRANSPARENT
                });
                if ui.add_sized([width, 40.0], button).clicked() {
                    selected = Some(candidate);
                }
            }
        });
        ui.add_space(8.0);
        if back {
            self.screen = Screen::Documents;
        }
        if let Some(tool) = selected
            && tool != self.tool
        {
            self.tool = tool;
            self.pending_backup = None;
            if tool == Tool::Backups {
                self.refresh_backups();
            }
        }
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| match self.tool {
                Tool::Report => self.render_report(ui),
                Tool::Generator => self.render_generator(ui),
                Tool::Backups => self.render_backups(ui),
            });
    }

    fn render_report(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let language = self.language;
        let (metrics, rows, breaches) = {
            let Some(vault) = self.vault.as_ref() else {
                return;
            };
            let breached: Vec<(String, String)> = vault
                .entries()
                .iter()
                .filter_map(|doc| {
                    known_breach(&doc.site, &doc.url)
                        .map(|domain| (doc.site.clone(), domain.to_owned()))
                })
                .collect();
            let metrics = SecurityMetrics::compute(vault.entries(), breached.len() as u32);
            let motif = self.report_motif;
            let needle = self.report_filter.trim().to_lowercase();
            let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
            let motif_accepts = |raw: &str| match motif {
                ReportMotif::All => true,
                ReportMotif::Empty => raw == "Mot de passe vide",
                ReportMotif::Weak => raw.starts_with("Mot de passe faible"),
                ReportMotif::Reused => raw == "Mot de passe réutilisé",
                ReportMotif::Old => raw.starts_with("Mot de passe ancien"),
                ReportMotif::Breach => false,
            };
            let rows: Vec<(String, Vec<String>)> = vault
                .security_report()
                .into_iter()
                .filter_map(|(site, reasons)| {
                    let kept: Vec<String> = reasons
                        .into_iter()
                        .filter(|reason| motif_accepts(reason))
                        .map(|reason| t(language, reason))
                        .collect();
                    if kept.is_empty() {
                        return None;
                    }
                    if !matches(site) && !kept.iter().any(|reason| matches(reason)) {
                        return None;
                    }
                    Some((site.to_owned(), kept))
                })
                .collect();
            let show_breaches = matches!(motif, ReportMotif::All | ReportMotif::Breach);
            let breaches: Vec<(String, String)> = breached
                .into_iter()
                .filter(|(site, domain)| show_breaches && (matches(site) || matches(domain)))
                .collect();
            (metrics, rows, breaches)
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} / 100", metrics.score))
                    .size(26.0)
                    .strong()
                    .color(if metrics.score >= 80 {
                        palette.mint
                    } else if metrics.score >= 55 {
                        palette.orange
                    } else {
                        palette.error
                    }),
            );
            let accounts = self.trf("{} compte(s) analysé(s)", &[&metrics.accounts.to_string()]);
            ui.label(RichText::new(accounts).color(palette.muted));
        });
        let counters = [
            (self.tr("Vide"), metrics.empty),
            (self.tr("Faible"), metrics.weak),
            (self.tr("Réutilisé"), metrics.reused),
            (self.tr("Ancien"), metrics.old),
            (self.tr("Fuite connue"), metrics.breached),
        ];
        ui.horizontal_wrapped(|ui| {
            for (label, value) in counters {
                ui.label(
                    RichText::new(format!("{label} : {value}"))
                        .size(12.0)
                        .color(palette.accent_bright),
                );
            }
        });
        ui.add_space(6.0);
        let motif_labels = [
            (ReportMotif::All, self.tr("Tous les motifs")),
            (ReportMotif::Empty, self.tr("Mot de passe vide")),
            (ReportMotif::Weak, self.tr("Mot de passe faible")),
            (ReportMotif::Reused, self.tr("Mot de passe réutilisé")),
            (ReportMotif::Old, self.tr("Mot de passe ancien")),
            (ReportMotif::Breach, self.tr("Site connu pour fuite")),
        ];
        let selected_motif = self.tr(report_motif_label(self.report_motif));
        egui::ComboBox::from_id_salt("mobile-report-motif")
            .selected_text(selected_motif)
            .show_ui(ui, |ui| {
                for (motif, label) in motif_labels {
                    ui.selectable_value(&mut self.report_motif, motif, label);
                }
            });
        ui.add_space(6.0);
        let filter_hint = self.tr("Filtrer le rapport");
        ui.add(
            TextEdit::singleline(&mut self.report_filter)
                .hint_text(filter_hint)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        let show_breaches = matches!(self.report_motif, ReportMotif::All | ReportMotif::Breach);
        if rows.is_empty() && (!show_breaches || breaches.is_empty()) {
            let needle = self.report_filter.trim().to_lowercase();
            let message = if needle.is_empty() && self.report_motif == ReportMotif::All {
                self.tr("Aucun mot de passe vide, faible ou réutilisé détecté.")
            } else {
                self.tr("Aucun élément ne correspond au filtre.")
            };
            ui.label(RichText::new(message).color(palette.mint));
        }
        for (site, reasons) in rows {
            card(ui, &palette, |ui| {
                ui.label(RichText::new(site).size(14.0).strong().color(palette.text));
                ui.label(
                    RichText::new(reasons.join(" · "))
                        .size(12.0)
                        .color(palette.orange),
                );
            });
            ui.add_space(6.0);
        }
        if show_breaches {
            ui.add_space(10.0);
            let heading = self.tr("Sites connus pour des fuites (liste hors ligne)");
            ui.label(
                RichText::new(heading)
                    .size(14.0)
                    .strong()
                    .color(palette.text),
            );
            let note = self.tr("Liste locale indicative, sans contrôle en ligne.");
            ui.label(RichText::new(note).size(11.0).color(palette.muted));
            if breaches.is_empty() {
                let empty = self.tr("Aucun site de la liste locale détecté.");
                ui.label(RichText::new(empty).color(palette.mint));
            }
            let reason = self.tr("Ce site figure dans la liste hors ligne des fuites connues.");
            for (site, domain) in breaches {
                card(ui, &palette, |ui| {
                    ui.label(RichText::new(site).size(14.0).strong().color(palette.text));
                    ui.label(
                        RichText::new(format!("{domain} · {reason}"))
                            .size(12.0)
                            .color(palette.orange),
                    );
                });
                ui.add_space(6.0);
            }
        }
    }

    fn render_generator(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let heading = self.tr("Générateur de secrets");
        ui.label(
            RichText::new(heading)
                .size(16.0)
                .strong()
                .color(palette.text),
        );
        ui.add_space(6.0);
        let length_text = format!(
            "{} : {} {}",
            self.tr("Longueur"),
            self.gen_length,
            self.tr("caractères")
        );
        ui.label(RichText::new(length_text).color(palette.muted));
        ui.add(egui::Slider::new(&mut self.gen_length, 16..=64));
        let digits_label = self.tr("Chiffres");
        let symbols_label = self.tr("Symboles");
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.gen_digits, digits_label);
            ui.checkbox(&mut self.gen_symbols, symbols_label);
        });
        let generate_label = self.tr("Générer un mot de passe");
        if action_button(ui, &generate_label, true, &palette)
            && let Ok(password) = generate_password_with(&PasswordOptions {
                length: self.gen_length,
                digits: self.gen_digits,
                symbols: self.gen_symbols,
            })
        {
            self.remember_generated(password);
        }
        ui.add_space(10.0);
        let words_text = format!(
            "{} : {} {}",
            self.tr("Mots"),
            self.gen_words,
            self.tr("mots")
        );
        ui.label(RichText::new(words_text).color(palette.muted));
        ui.add(egui::Slider::new(&mut self.gen_words, 3..=12));
        let french_label = self.tr("Français");
        let english_label = self.tr("Anglais");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.gen_french, true, french_label);
            ui.selectable_value(&mut self.gen_french, false, english_label);
        });
        let wordlist = if self.gen_french {
            Wordlist::French
        } else {
            Wordlist::English
        };
        let entropy = self.trf(
            "Entropie estimée : ~{} bits",
            &[&format!(
                "{:.1}",
                passphrase_entropy(self.gen_words, wordlist)
            )],
        );
        ui.label(RichText::new(entropy).size(12.0).color(palette.muted));
        let phrase_label = self.tr("Générer une phrase de passe");
        if action_button(ui, &phrase_label, false, &palette)
            && let Ok(phrase) = generate_passphrase(self.gen_words, wordlist)
        {
            self.remember_generated(phrase);
        }
        if let Some(result) = self.gen_result.clone() {
            ui.add_space(10.0);
            card(ui, &palette, |ui| {
                ui.add(
                    egui::Label::new(RichText::new(result.clone()).size(15.0).color(palette.text))
                        .wrap(),
                );
            });
            ui.add_space(6.0);
            let copy_label = self.tr("Copier");
            let use_label = self.tr("Utiliser ce secret");
            let can_use = self.editor.is_some();
            ui.horizontal(|ui| {
                if ui.button(copy_label).clicked() {
                    self.copy(ui.ctx(), "Copier", &result);
                }
                if can_use && ui.button(use_label).clicked() {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.doc.password.zeroize();
                        editor.doc.password = result.clone();
                    }
                    self.screen = Screen::Documents;
                }
            });
        }
        if !self.gen_history.is_empty() {
            ui.add_space(12.0);
            let history_heading = self.tr("Historique temporaire");
            ui.label(
                RichText::new(history_heading)
                    .size(14.0)
                    .strong()
                    .color(palette.text),
            );
            let history_note = self.tr(
                "Les secrets générés restent en mémoire seulement et disparaissent au verrouillage.",
            );
            ui.label(RichText::new(history_note).size(11.0).color(palette.muted));
            let copy_label = self.tr("Copier");
            let use_label = self.tr("Utiliser");
            let can_use = self.editor.is_some();
            let mut use_value: Option<String> = None;
            for item in self.gen_history.clone() {
                card(ui, &palette, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(item.clone()).size(13.0).color(palette.muted),
                        )
                        .wrap(),
                    );
                    ui.horizontal(|ui| {
                        if ui.button(copy_label.clone()).clicked() {
                            self.copy(ui.ctx(), "Copier", &item);
                        }
                        if can_use && ui.button(use_label.clone()).clicked() {
                            use_value = Some(item.clone());
                        }
                    });
                });
                ui.add_space(6.0);
            }
            if let Some(value) = use_value {
                if let Some(editor) = self.editor.as_mut() {
                    editor.doc.password.zeroize();
                    editor.doc.password = value;
                }
                self.screen = Screen::Documents;
            }
            let clear_label = self.tr("Effacer l’historique");
            if ui.button(clear_label).clicked() {
                for item in &mut self.gen_history {
                    item.zeroize();
                }
                self.gen_history.clear();
                if let Some(mut result) = self.gen_result.take() {
                    result.zeroize();
                }
            }
        }
    }

    fn render_backups(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let read_only = self
            .vault
            .as_ref()
            .is_some_and(|vault| vault.is_read_only());
        let total: u64 = self.backups.iter().map(|backup| backup.size).sum();
        let intro =
            self.tr("Les copies chiffrées sont rangées dans kitten-backups à côté du coffre.");
        ui.label(RichText::new(intro).size(12.0).color(palette.muted));
        let total_text = self.trf(
            "Espace utilisé par les sauvegardes : {} o",
            &[&total.to_string()],
        );
        ui.label(RichText::new(total_text).size(12.0).color(palette.muted));
        ui.add_space(6.0);
        if !read_only {
            let backup_label = self.tr("Sauvegarder maintenant");
            if action_button(ui, &backup_label, true, &palette) {
                let outcome = self
                    .vault
                    .as_ref()
                    .map(|vault| vault.create_backup("manual"));
                match outcome {
                    Some(Ok(_)) => self.refresh_backups(),
                    Some(Err(error)) => {
                        self.status = Some(error_text(self.language, &error));
                    }
                    _ => {}
                }
            }
        }
        ui.add_space(10.0);
        let verify_heading = self.tr("Vérifier l’intégrité du coffre");
        ui.label(
            RichText::new(verify_heading.clone())
                .size(14.0)
                .strong()
                .color(palette.text),
        );
        let master_label = self.tr("Mot de passe maître");
        ui.add(
            TextEdit::singleline(&mut *self.verify_password)
                .password(true)
                .hint_text(master_label)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(6.0);
        if action_button(ui, &verify_heading, false, &palette) {
            // Same failure counter and delay as the unlock screen.
            let waiting = self.locked.retry_at.filter(|until| *until > Instant::now());
            if let Some(wait) = waiting {
                let seconds = wait.saturating_duration_since(Instant::now()).as_secs() + 1;
                self.verify_message =
                    Some(self.trf("Réessayez dans {} s", &[&seconds.to_string()]));
            } else {
                self.locked.clear_retry(&self.path);
                let profile = self
                    .vault
                    .as_ref()
                    .map(|vault| vault.profile().to_owned())
                    .unwrap_or_default();
                match VaultFile::read(&self.path)
                    .and_then(|file| file.unlock(&profile, &self.verify_password, true))
                {
                    Ok(vault) => {
                        self.verify_password.clear();
                        self.verify_message = Some(self.trf(
                            "Intégrité vérifiée : {} document(s), {} sauvegarde(s).",
                            &[
                                &vault.entries().len().to_string(),
                                &vault.verified_backup_count().to_string(),
                            ],
                        ));
                    }
                    Err(error) => {
                        if matches!(error, VaultError::WrongPassword) {
                            self.locked.record_failure(&self.path);
                        }
                        self.verify_message = Some(error_text(self.language, &error));
                    }
                }
            }
        }
        if let Some(message) = self.verify_message.clone() {
            ui.label(RichText::new(message).size(12.0).color(palette.muted));
        }
        ui.add_space(10.0);
        if self.backups.is_empty() {
            let empty = self.tr("Aucune sauvegarde");
            ui.label(RichText::new(empty).color(palette.muted));
        }
        let restore_label = self.tr("Restaurer");
        let confirm_label = self.tr("Confirmer");
        let cancel_label = self.tr("Annuler");
        let invalid_label =
            self.tr("Sauvegarde invalide ou d’un autre format : restauration impossible ici.");
        let mut pending: Option<String> = None;
        let mut cancel_pending = false;
        let mut restore: Option<std::path::PathBuf> = None;
        for backup in self.backups.clone() {
            let date = time_util::format_utc_micros(backup.timestamp)
                .unwrap_or_else(|| backup.timestamp.to_string());
            let label = self.tr(backup_label_source(&backup.label));
            card(ui, &palette, |ui| {
                ui.label(RichText::new(label).size(14.0).strong().color(palette.text));
                ui.label(
                    RichText::new(format!("{date} · {} o", backup.size))
                        .size(12.0)
                        .color(palette.muted),
                );
                if backup.valid {
                    let version = backup.version.unwrap_or(8);
                    let meta = self.trf(
                        "Format V{} · profils : {}",
                        &[&version.to_string(), &backup.profiles.join(", ")],
                    );
                    ui.label(RichText::new(meta).size(12.0).color(palette.muted));
                    if !read_only {
                        if self.pending_backup.as_deref() == Some(backup.name.as_str()) {
                            ui.horizontal(|ui| {
                                if ui.button(confirm_label.clone()).clicked() {
                                    restore = Some(backup.path.clone());
                                }
                                if ui.button(cancel_label.clone()).clicked() {
                                    cancel_pending = true;
                                }
                            });
                        } else if ui.button(restore_label.clone()).clicked() {
                            pending = Some(backup.name.clone());
                        }
                    }
                } else {
                    ui.label(
                        RichText::new(invalid_label.clone())
                            .size(12.0)
                            .color(palette.orange),
                    );
                }
            });
            ui.add_space(6.0);
        }
        if cancel_pending {
            self.pending_backup = None;
        }
        if let Some(name) = pending {
            self.pending_backup = Some(name);
        }
        if let Some(path) = restore {
            let outcome = self.vault.as_mut().map(|vault| vault.restore_backup(&path));
            match outcome {
                Some(Ok(())) => {
                    self.lock();
                    self.lock_notice =
                        Some("Sauvegarde restaurée. Déverrouillez le coffre.".to_owned());
                }
                Some(Err(error)) => {
                    self.status = Some(error_text(self.language, &error));
                }
                None => {}
            }
        }
    }

    fn render_settings(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let mut save = false;
        let mut check_updates = false;
        let screenshot_label = self.tr("Protéger la fenêtre contre les captures d'écran");
        let updates_label = self.tr("Vérifier les mises à jour");
        ScrollArea::vertical()
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                ui.label(
                    RichText::new(self.tr("Réglages"))
                        .size(18.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("Langue"))
                        .size(12.0)
                        .color(palette.muted),
                );
                egui::ComboBox::from_id_salt("mobile-language")
                    .selected_text(
                        LANGUAGES
                            .iter()
                            .find(|(code, _)| *code == self.settings_draft.language)
                            .map_or("Auto", |(_, name)| *name),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.settings_draft.language,
                            "auto".to_owned(),
                            "Auto",
                        );
                        for (code, name) in LANGUAGES {
                            ui.selectable_value(
                                &mut self.settings_draft.language,
                                code.to_owned(),
                                name,
                            );
                        }
                    });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("Thème"))
                        .size(12.0)
                        .color(palette.muted),
                );
                let language = self.language;
                egui::ComboBox::from_id_salt("mobile-theme")
                    .selected_text(t(language, theme_label(&self.settings_draft.theme)))
                    .show_ui(ui, |ui| {
                        for theme_name in THEMES {
                            ui.selectable_value(
                                &mut self.settings_draft.theme,
                                theme_name.to_owned(),
                                t(language, theme_label(theme_name)),
                            );
                        }
                    });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("Accent"))
                        .size(12.0)
                        .color(palette.muted),
                );
                egui::ComboBox::from_id_salt("mobile-accent")
                    .selected_text(
                        ACCENTS
                            .iter()
                            .find(|(code, _)| *code == self.settings_draft.accent)
                            .map_or("Violet", |(_, name)| *name),
                    )
                    .show_ui(ui, |ui| {
                        for (code, name) in ACCENTS {
                            ui.selectable_value(
                                &mut self.settings_draft.accent,
                                code.to_owned(),
                                name,
                            );
                        }
                    });
                ui.add_space(8.0);
                ui.label(
                    RichText::new(self.tr("Verrouillage automatique"))
                        .size(12.0)
                        .color(palette.muted),
                );
                egui::ComboBox::from_id_salt("mobile-autolock")
                    .selected_text(format!("{} min", self.settings_draft.auto_lock_minutes))
                    .show_ui(ui, |ui| {
                        for minutes in AUTO_LOCK_MINUTES {
                            ui.selectable_value(
                                &mut self.settings_draft.auto_lock_minutes,
                                minutes,
                                format!("{minutes} min"),
                            );
                        }
                    });
                ui.add_space(8.0);
                ui.checkbox(
                    &mut self.settings_draft.screenshot_protection,
                    screenshot_label,
                );
                ui.add_space(8.0);
                if ui.button(updates_label).clicked() {
                    check_updates = true;
                }
                ui.add_space(14.0);
                let save_label = self.tr("Enregistrer les réglages");
                if action_button(ui, &save_label, true, &palette) {
                    save = true;
                }
            });
        if check_updates {
            #[cfg(target_os = "android")]
            {
                let opened =
                    android::open_url("https://github.com/eldex0/Kitten-Vault/releases/latest");
                if !opened {
                    self.status = Some("Impossible d’ouvrir le navigateur.".to_owned());
                }
            }
        }
        if save {
            self.settings = self.settings_draft.clone();
            match self.settings.save(&self.settings_path) {
                Ok(()) => {
                    self.refresh_style(ui.ctx());
                    self.apply_style(ui.ctx());
                    // The top bar was painted earlier in this frame with the old
                    // palette; repaint now so every panel switches together.
                    ui.ctx().request_repaint();
                    self.status = Some(self.tr("Réglages enregistrés."));
                }
                Err(error) => self.status = Some(error),
            }
        }
    }
}

impl eframe::App for MobileApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.lock();
    }
}

/// Maps a stored theme name to its translation key.
fn theme_label(theme: &str) -> &str {
    match theme {
        "system" => "Système",
        "dark" => "Sombre",
        "light" => "Clair",
        other => other,
    }
}

fn action_button(ui: &mut Ui, label: &str, primary: bool, palette: &theme::Palette) -> bool {
    let (fill, text) = if primary {
        (palette.accent, Color32::WHITE)
    } else {
        (palette.surface, palette.text)
    };
    let button = egui::Button::new(RichText::new(label).size(16.0).color(text))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(12));
    ui.add_sized([ui.available_width(), TOUCH_HEIGHT], button)
        .clicked()
}

fn card(ui: &mut Ui, palette: &theme::Palette, add: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}

fn field(ui: &mut Ui, label: &str, value: &mut String, password: bool) {
    ui.label(
        RichText::new(label)
            .size(12.0)
            .color(theme::palette_of(ui.ctx()).muted),
    );
    ui.add(
        TextEdit::singleline(value)
            .password(password)
            .hint_text(label)
            .desired_width(f32::INFINITY),
    );
    ui.add_space(8.0);
}
