use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use crate::{csv_store, update};
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, Frame, Id, Layout, Margin, Rect, Response,
    RichText, ScrollArea, Stroke, TextEdit, Ui, Vec2,
};
use kitten_vault::{
    ACCENTS, AUTO_LOCK_MINUTES, BackupComparison, BackupInfo, CSV_FIELDS, CsvImport, CsvPreview,
    CsvStatus, Document, Kind, LANGUAGES, LabelField, PasswordOptions, Settings,
    TRASH_RETENTION_DAYS, Totp, Vault, VaultError, VaultFile, Wordlist, changed_fields,
    diagnostics,
    export::{ExportFormat, export_document},
    export_accounts_csv, generate_identity, generate_passphrase, generate_password_with,
    generate_recovery_key, known_breach, migrate_v7, passphrase_entropy, password_age_days,
    password_strength, spellcheck,
    tools::{note_templates, report_as_text},
};
use zeroize::{Zeroize, Zeroizing};

use crate::audit;
use crate::hello;
use crate::hotkey::GlobalHotkey;
use crate::i18n::{self, t, tf};
use crate::icons::{self, Icon};
use crate::options::Options;
use crate::session::{self, Clipboard};
use crate::shortcuts::Shortcuts;
use crate::theme;
use crate::window_state::{self, WindowState};

const REVEAL_TIME: Duration = Duration::from_secs(15);
const PAGE_SIZE: usize = 40;
const WINDOW_SAVE_DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    Modified,
    Created,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommandKind {
    Documents,
    Settings,
    Backups,
    NewAccount,
    NewNote,
    Import,
    Profiles,
    BackupNow,
    Report,
    ToggleTheme,
    Lock,
}

const UNLOCK_FAILURE_LIMIT: u8 = 5;
const UNLOCK_DELAY: Duration = Duration::from_secs(30);

fn lockout_path(vault_path: &Path) -> PathBuf {
    vault_path.with_extension("lockout.json")
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn load_lockout(vault_path: &Path) -> (u8, Option<Instant>) {
    use std::io::Read;
    const MAX_LOCKOUT_BYTES: u64 = 4096;
    let path = lockout_path(vault_path);
    let Ok(file) = std::fs::File::open(&path) else {
        return (0, None);
    };
    let mut raw = Vec::new();
    if file
        .take(MAX_LOCKOUT_BYTES + 1)
        .read_to_end(&mut raw)
        .is_err()
        || raw.len() > MAX_LOCKOUT_BYTES as usize
    {
        return (0, None);
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) else {
        return (0, None);
    };
    let failures = value
        .get("failures")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u8::MAX)) as u8;
    if failures < UNLOCK_FAILURE_LIMIT {
        return (failures, None);
    }
    let now = unix_now_ms();
    match value
        .get("retry_until_ms")
        .and_then(serde_json::Value::as_u64)
    {
        Some(retry) if retry > now => (
            failures,
            Some(Instant::now() + Duration::from_millis(retry - now)),
        ),
        Some(_) => {
            let _ = std::fs::remove_file(&path);
            (0, None)
        }
        None => (failures, Some(Instant::now() + UNLOCK_DELAY)),
    }
}

fn save_lockout(vault_path: &Path, failures: u8, retry_at: Option<Instant>) {
    let path = lockout_path(vault_path);
    if failures == 0 {
        let _ = std::fs::remove_file(path);
        return;
    }
    let now = Instant::now();
    let retry_until_ms = retry_at.map(|retry| {
        unix_now_ms().saturating_add(retry.saturating_duration_since(now).as_millis() as u64)
    });
    let Ok(bytes) = serde_json::to_vec_pretty(&serde_json::json!({
        "failures": failures,
        "retry_until_ms": retry_until_ms,
    })) else {
        return;
    };
    let _ = write_atomic(&path, &bytes);
}

struct Locked {
    path: PathBuf,
    names: Vec<String>,
    selected: String,
    version: Option<u64>,
    password: Zeroizing<String>,
    confirmation: Zeroizing<String>,
    read_only: bool,
    migration: Option<BTreeMap<String, Zeroizing<String>>>,
    failures: u8,
    retry_at: Option<Instant>,
}

impl Locked {
    fn new(path: PathBuf) -> (Self, Option<String>) {
        let (names, version, error) = match VaultFile::read(&path) {
            Ok(file) => (
                file.profiles().map(str::to_owned).collect::<Vec<_>>(),
                Some(file.version()),
                None,
            ),
            Err(VaultError::Missing) => (Vec::new(), None, None),
            Err(error) => (Vec::new(), None, Some(error.to_string())),
        };
        let selected = names.first().cloned().unwrap_or_default();
        let (failures, retry_at) = load_lockout(&path);
        (
            Self {
                path,
                names,
                selected,
                version,
                password: Zeroizing::default(),
                confirmation: Zeroizing::default(),
                read_only: false,
                migration: None,
                failures,
                retry_at,
            },
            error,
        )
    }

    fn record_failure(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= UNLOCK_FAILURE_LIMIT {
            self.retry_at = Some(Instant::now() + UNLOCK_DELAY);
        }
        save_lockout(&self.path, self.failures, self.retry_at);
    }

    fn clear_failures(&mut self) {
        self.failures = 0;
        self.retry_at = None;
        save_lockout(&self.path, 0, None);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Documents,
    Settings,
    Backups,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    All,
    Favorites,
    Trash,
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

struct GeneratorForm {
    length: usize,
    digits: bool,
    symbols: bool,
    words: usize,
    french: bool,
    result: Option<Zeroizing<String>>,
    history: Vec<Zeroizing<String>>,
}

impl GeneratorForm {
    fn new() -> Self {
        Self {
            length: 24,
            digits: true,
            symbols: true,
            words: 6,
            french: true,
            result: None,
            history: Vec::new(),
        }
    }

    fn remember(&mut self, value: &str) {
        self.history.retain(|item| item.as_str() != value);
        self.history.insert(0, Zeroizing::new(value.to_owned()));
        self.history.truncate(5);
        self.result = Some(Zeroizing::new(value.to_owned()));
    }
}

enum ConfirmAction {
    Delete(String, String),
    EmptyTrash,
    RestoreBackup(
        PathBuf,
        String,
        String,
        Result<BackupComparison, VaultError>,
    ),
    ExportCsv,
}

struct ExportForm {
    doc_id: String,
    markdown: bool,
    include_secrets: bool,
}

struct ExportVaultForm {
    destination: PathBuf,
    password: Zeroizing<String>,
    confirmation: Zeroizing<String>,
}

struct BackupTestForm {
    path: PathBuf,
    profile: String,
    password: Zeroizing<String>,
}

struct Workspace {
    vault: Vault,
    filter: Zeroizing<String>,
    selection: Option<String>,
    filter_category: Option<String>,
    filter_tag: Option<String>,
    filter_kind: Option<Kind>,
    sort: SortBy,
    sort_asc: bool,
    page: usize,
    opened_at: Option<Instant>,
    tab: Tab,
    screen: Screen,
    edit: Option<Document>,
    custom_fields: Vec<(String, String)>,
    import: Option<ImportPanel>,
    profiles: Option<ProfileForm>,
    report: bool,
    reveal_until: Option<Instant>,
    reveal_pending: bool,
    confirm: Option<ConfirmAction>,
    confirm_reveal: bool,
    close_confirm: bool,
    last_activity: Instant,
    previous_frame: SystemTime,
    last_session_check: Option<Instant>,
    clock_anchor: (SystemTime, Instant),
    clock_skew: i64,
    previews: BTreeMap<String, (egui::TextureHandle, Vec2)>,
    history_preview: Option<String>,
    conflict: bool,
    pending_edit: Option<String>,
    merge_picker: bool,
    rename_open: bool,
    rename_field: LabelField,
    rename_old: String,
    rename_new: String,
    export_doc: Option<ExportForm>,
    export_vault: Option<ExportVaultForm>,
    restore_category: String,
    backup_oldest_first: bool,
    restore_backup_profiles: BTreeMap<String, String>,
    backup_test: Option<BackupTestForm>,
    report_motif: ReportMotif,
    report_filter: String,
    generator: Option<GeneratorForm>,
    spell_results: Option<Vec<String>>,
    spell_french: bool,
    last_schedule_check: Instant,
}

impl Workspace {
    fn new(vault: Vault) -> Self {
        Self {
            vault,
            filter: Zeroizing::default(),
            selection: None,
            filter_category: None,
            filter_tag: None,
            filter_kind: None,
            sort: SortBy::Name,
            sort_asc: true,
            page: 0,
            opened_at: None,
            tab: Tab::All,
            screen: Screen::Documents,
            edit: None,
            custom_fields: Vec::new(),
            import: None,
            profiles: None,
            report: false,
            reveal_until: None,
            reveal_pending: false,
            confirm: None,
            confirm_reveal: true,
            close_confirm: false,
            last_activity: Instant::now(),
            previous_frame: SystemTime::now(),
            last_session_check: None,
            clock_anchor: (SystemTime::now(), Instant::now()),
            clock_skew: 0,
            previews: BTreeMap::new(),
            history_preview: None,
            conflict: false,
            pending_edit: None,
            merge_picker: false,
            rename_open: false,
            rename_field: LabelField::Category,
            rename_old: String::new(),
            rename_new: String::new(),
            export_doc: None,
            export_vault: None,
            restore_category: "Général".into(),
            backup_oldest_first: false,
            restore_backup_profiles: BTreeMap::new(),
            backup_test: None,
            report_motif: ReportMotif::All,
            report_filter: String::new(),
            generator: None,
            spell_results: None,
            spell_french: true,
            last_schedule_check: Instant::now() - Duration::from_secs(120),
        }
    }

    fn modal_open(&self) -> bool {
        self.profiles.is_some()
            || self.import.is_some()
            || self.confirm.is_some()
            || self.close_confirm
            || self.conflict
            || self.merge_picker
            || self.rename_open
            || self.history_preview.is_some()
            || self.export_doc.is_some()
            || self.export_vault.is_some()
            || self.backup_test.is_some()
            || self.generator.is_some()
            || self.reveal_pending
    }

    /// A native dialog blocks the UI thread. Reset activity and the frame
    /// clock so returning from it does not look like a sleep or an idle period.
    fn after_native_dialog(&mut self) {
        let wall = SystemTime::now();
        let now = Instant::now();
        self.last_activity = now;
        self.previous_frame = wall;
        self.clock_anchor = (wall, now);
    }

    fn should_lock(&mut self, ctx: &Context, settings: &Settings) -> bool {
        let now = SystemTime::now();
        let gap = now.duration_since(self.previous_frame);
        self.previous_frame = now;
        let expected = self.clock_anchor.0 + self.clock_anchor.1.elapsed();
        self.clock_skew = match now.duration_since(expected) {
            Ok(ahead) => ahead.as_secs() as i64,
            Err(behind) => -(behind.duration().as_secs() as i64),
        };
        let idle = Duration::from_secs(settings.auto_lock_minutes * 60);
        if self.last_activity.elapsed() >= idle
            || session::pause_requires_lock(gap.ok().map(|duration| duration.as_secs_f64()))
        {
            return true;
        }
        if self
            .last_session_check
            .is_none_or(|instant| instant.elapsed() >= Duration::from_secs(1))
        {
            self.last_session_check = Some(Instant::now());
            if session::locked() {
                return true;
            }
        }
        ctx.input(|input| {
            if input.focused && !input.events.is_empty() {
                self.last_activity = Instant::now();
            }
            (settings.lock_on_minimize && input.viewport().minimized == Some(true))
                || (input.key_pressed(egui::Key::Escape)
                    && self.confirm.is_none()
                    && self.backup_test.is_none()
                    && !self.close_confirm)
        })
    }
}

enum JobResult {
    Open(Box<Vault>),
    Migrated(PathBuf),
}

enum WorkspaceAction {
    Lock,
    New(Kind),
    Edit(String),
    Save,
    Cancel,
    Copy(Zeroizing<String>),
    Trash(String),
    RestoreTo(String, String),
    DeletePermanent(String),
    EmptyTrash,
    Revision(String),
    RegeneratePassword(String),
    SetCategory(String, String),
    Merge(String, String),
    RenameLabel(LabelField, String, String),
    CleanupAttachments,
    ExportDocument(String, bool, bool),
    AddAttachment(String),
    AddAttachments(String),
    RemoveAttachment(String, usize),
    ExportAttachment(String, usize),
    ToggleReadOnly,
    Reload,
    CancelConflict,
    RequestExportVault,
    ExportEncryptedVault,
    CreateRecoveryKey,
    Backup,
    BackupNow,
    RestoreBackup(PathBuf, String),
    TestBackup(PathBuf, String),
    SubmitBackupTest,
    CancelBackupTest,
    ExportBackups,
    SyncBackups,
    BackupToFolder,
    ExportCsv,
    ExportReport,
    OpenGenerator,
    CheckUpdates,
    ReadCsv,
    ImportCsv,
    CancelCsv,
    Profiles,
    SaveProfile,
    CancelProfile,
    ToggleReport,
    Show(Screen),
    ToggleTheme,
    SaveSettings,
    ResetSettings,
    Confirm,
    CancelConfirm,
    ConfirmClose,
    CancelClose,
    PickRestoreBackup,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileMode {
    Create,
    Rename,
    Password,
}

struct ProfileForm {
    mode: ProfileMode,
    name: String,
    previous: Zeroizing<String>,
    password: Zeroizing<String>,
    confirmation: Zeroizing<String>,
}

impl ProfileForm {
    fn new() -> Self {
        Self {
            mode: ProfileMode::Create,
            name: String::new(),
            previous: Zeroizing::default(),
            password: Zeroizing::default(),
            confirmation: Zeroizing::default(),
        }
    }

    fn show(&mut self, ui: &mut Ui, lang: &str) -> Option<WorkspaceAction> {
        let palette = theme::palette_of(ui.ctx());
        theme::eyebrow(ui, &t(lang, "Profils"), palette.accent_bright);
        ui.add_space(2.0);
        ui.label(
            RichText::new(t(lang, "Profils"))
                .font(theme::bold(22.0))
                .color(palette.text),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (ProfileMode::Create, "Nouveau profil"),
                (ProfileMode::Rename, "Renommer le profil actif"),
                (ProfileMode::Password, "Changer le mot de passe maître"),
            ] {
                if theme::nav_link(ui, &t(lang, label), self.mode == mode).clicked() {
                    self.mode = mode;
                }
            }
        });
        ui.add_space(8.0);
        if self.mode != ProfileMode::Password && self.mode != ProfileMode::Rename {
            field(ui, &t(lang, "Nom du profil"), &mut self.name, false);
        }
        if self.mode == ProfileMode::Password {
            field(
                ui,
                &t(lang, "Mot de passe maître actuel"),
                &mut self.previous,
                true,
            );
        }
        if self.mode != ProfileMode::Rename {
            field(
                ui,
                &t(lang, "Nouveau mot de passe maître"),
                &mut self.password,
                true,
            );
            field(ui, &t(lang, "Confirmation"), &mut self.confirmation, true);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if theme::pill_button(ui, &t(lang, "Enregistrer"), true).clicked() {
                Some(WorkspaceAction::SaveProfile)
            } else if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                Some(WorkspaceAction::CancelProfile)
            } else {
                None
            }
        })
        .inner
    }
}

struct ImportPanel {
    csv: CsvImport,
    mapping: [Option<usize>; 6],
    preview: Result<Vec<CsvPreview>, VaultError>,
}

impl ImportPanel {
    fn new(csv: CsvImport, entries: &[Document]) -> Self {
        let mapping = csv.default_mapping();
        let preview = csv.preview(&mapping, entries);
        Self {
            csv,
            mapping,
            preview,
        }
    }

    fn show(&mut self, ui: &mut Ui, entries: &[Document], lang: &str) -> Option<WorkspaceAction> {
        let palette = theme::palette_of(ui.ctx());
        let mut action = None;
        theme::eyebrow(ui, &t(lang, "Import CSV"), palette.accent_bright);
        ui.label(
            RichText::new(t(lang, "Importer un CSV"))
                .font(theme::bold(22.0))
                .color(palette.text),
        );
        ui.add_space(8.0);
        let before = self.mapping;
        egui::Grid::new("csv-mapping")
            .num_columns(2)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                for (field, label) in CSV_FIELDS.iter().enumerate() {
                    ui.label(
                        RichText::new(t(lang, label))
                            .font(theme::semibold(12.5))
                            .color(palette.muted),
                    );
                    let current = &mut self.mapping[field];
                    egui::ComboBox::from_id_salt(label)
                        .width(260.0)
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .selected_text(current.map_or(t(lang, "Ignorer"), |index| {
                            self.csv.headers()[index].clone()
                        }))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(current, None, t(lang, "Ignorer"));
                            for (index, header) in self.csv.headers().iter().enumerate() {
                                ui.selectable_value(current, Some(index), header);
                            }
                        });
                    ui.end_row();
                }
            });
        if before != self.mapping {
            self.preview = self.csv.preview(&self.mapping, entries);
        }
        ui.add_space(6.0);
        let mut ready = 0;
        match &self.preview {
            Ok(rows) => {
                ready = rows.iter().filter(|row| row.status.importable()).count();
                ui.label(
                    RichText::new(tf(
                        lang,
                        "{} à importer · {} ignorés",
                        &[&ready.to_string(), &(rows.len() - ready).to_string()],
                    ))
                    .color(palette.mint),
                );
                Frame::new()
                    .fill(palette.canvas)
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .id_salt("csv-preview")
                            .max_height(260.0)
                            .show_rows(ui, 22.0, rows.len().min(200), |ui, range| {
                                for index in range {
                                    let row = &rows[index];
                                    let status = match row.status {
                                        CsvStatus::Ready => t(lang, "À importer"),
                                        CsvStatus::Duplicate => t(lang, "Doublon"),
                                        CsvStatus::Similar => t(lang, "Quasi-doublon"),
                                        CsvStatus::MissingTitle => t(lang, "Titre manquant"),
                                    };
                                    ui.label(
                                        RichText::new(format!("{status} · {}", row.document.site))
                                            .color(palette.muted),
                                    );
                                }
                            });
                    });
            }
            Err(_) => {
                ui.label(
                    RichText::new(t(
                        lang,
                        "Associez une colonne distincte à chaque champ utilisé, dont le titre.",
                    ))
                    .color(palette.orange),
                );
            }
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if ui
                .add_enabled(ready > 0, egui::Button::new(t(lang, "Importer")))
                .clicked()
            {
                action = Some(WorkspaceAction::ImportCsv);
            }
            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                action = Some(WorkspaceAction::CancelCsv);
            }
        });
        action
    }
}

pub struct Desktop {
    locked: Locked,
    workspace: Option<Workspace>,
    clipboard: Option<Clipboard>,
    pending: Option<Receiver<Result<JobResult, VaultError>>>,
    status: Option<(String, bool)>,
    settings: Settings,
    draft: Settings,
    settings_path: PathBuf,
    language: &'static str,
    palette: theme::Palette,
    style_key: (bool, String, u64, String),
    style_applied: bool,
    backdrop: Option<egui::TextureHandle>,
    backdrop_key: String,
    window_fitted: bool,
    shortcuts: Shortcuts,
    palette_open: bool,
    palette_query: String,
    palette_index: usize,
    palette_focus: bool,
    window_path: PathBuf,
    window_saved: Option<WindowState>,
    window_pending: Option<WindowState>,
    window_dirty_at: Option<Instant>,
    sidebar_dirty: bool,
    options: Options,
    options_draft: Options,
    options_path: PathBuf,
    hello_available: bool,
    hotkey: Option<GlobalHotkey>,
    update_rx: Option<(bool, Receiver<Result<update::Status, String>>)>,
    update_target: Option<update::InstallTarget>,
    update_ready: Option<update::PendingUpdate>,
    next_update: Instant,
}

impl Desktop {
    pub fn new(path: std::io::Result<PathBuf>, ctx: &Context) -> Self {
        let (path, startup_error) = match path {
            Ok(path) => (path, None),
            Err(error) => (PathBuf::from("kitten.pmvault"), Some(error.to_string())),
        };
        let settings_path = Settings::path_for(&path);
        let settings = Settings::load(&settings_path);
        let (shortcuts, shortcuts_warning) = Shortcuts::load(&Shortcuts::path_for(&settings_path));
        let palette = theme::palette(settings.resolved_dark(system_dark(ctx)), &settings.accent);
        let language = settings.resolved_language();
        let style_key = (
            palette.dark,
            settings.accent.clone(),
            settings.font_size,
            language.to_owned(),
        );
        let draft = settings.clone();
        let options_path = Options::path_for(&settings_path);
        let options = Options::load(&options_path);
        let options_draft = options.clone();
        let window_path = window_state::path_for(&path);
        let window_saved = window_state::load(&window_path);
        let (locked, error) = Locked::new(path);
        let mut status = startup_error.or(error).map(|error| (error, true));
        if status.is_none()
            && let Some(warning) = settings.warning()
        {
            status = Some((warning.to_owned(), true));
        }
        if status.is_none()
            && let Some(warning) = shortcuts_warning
        {
            status = Some((warning, true));
        }
        let mut desktop = Self {
            locked,
            workspace: None,
            clipboard: None,
            pending: None,
            status,
            settings,
            draft,
            settings_path,
            language,
            palette,
            style_key,
            style_applied: false,
            backdrop: None,
            backdrop_key: String::new(),
            window_fitted: false,
            shortcuts,
            palette_open: false,
            palette_query: String::new(),
            palette_index: 0,
            palette_focus: false,
            window_path,
            window_saved,
            window_pending: None,
            window_dirty_at: None,
            sidebar_dirty: false,
            options,
            options_draft,
            options_path,
            hello_available: hello::available(),
            hotkey: Some(GlobalHotkey::register()),
            update_rx: None,
            update_target: update::InstallTarget::current(),
            update_ready: None,
            next_update: Instant::now() + Duration::from_secs(8),
        };
        theme::apply(
            ctx,
            &desktop.palette,
            desktop.settings.font_size as f32,
            desktop.language,
        );
        desktop.style_applied = true;
        desktop
    }

    fn select_file(&mut self, path: PathBuf, ctx: &Context) {
        let settings_path = Settings::path_for(&path);
        if settings_path != self.settings_path {
            self.settings_path = settings_path;
            self.settings = Settings::load(&self.settings_path);
            self.draft = self.settings.clone();
            let (shortcuts, warning) = Shortcuts::load(&Shortcuts::path_for(&self.settings_path));
            self.shortcuts = shortcuts;
            self.options_path = Options::path_for(&self.settings_path);
            self.options = Options::load(&self.options_path);
            self.options_draft = self.options.clone();
            self.window_path = window_state::path_for(&path);
            self.window_saved = window_state::load(&self.window_path);
            self.window_pending = None;
            self.window_dirty_at = None;
            self.refresh_language_and_palette(ctx);
            if let Some(warning) = warning {
                self.status = Some((warning, true));
            }
        }
        let (locked, error) = Locked::new(path);
        self.locked = locked;
        self.status = error.map(|message| (message, true));
        self.apply_style_if_needed(ctx);
    }

    fn refresh_language_and_palette(&mut self, ctx: &Context) {
        self.palette = theme::palette(
            self.settings.resolved_dark(system_dark(ctx)),
            &self.settings.accent,
        );
        self.language = self.settings.resolved_language();
    }

    fn apply_style_if_needed(&mut self, ctx: &Context) {
        let wanted_dark = self.settings.resolved_dark(system_dark(ctx));
        if wanted_dark != self.palette.dark {
            self.palette = theme::palette(wanted_dark, &self.settings.accent);
        }
        let key = (
            self.palette.dark,
            self.settings.accent.clone(),
            self.settings.font_size,
            self.language.to_owned(),
        );
        if !self.style_applied || key != self.style_key {
            self.style_key = key;
            self.style_applied = true;
            theme::apply(
                ctx,
                &self.palette,
                self.settings.font_size as f32,
                self.language,
            );
        }
        let backdrop_key = if self.palette.dark { "dark" } else { "light" }.to_owned();
        if self.backdrop.is_none() || self.backdrop_key != backdrop_key {
            self.backdrop = Some(theme::backdrop_texture(
                ctx,
                &self.palette,
                &format!("kv-backdrop-{backdrop_key}"),
            ));
            self.backdrop_key = backdrop_key;
        }
    }

    fn save_settings_quiet(&mut self, ctx: &Context) {
        if let Err(error) = self.settings.save(&self.settings_path) {
            self.status = Some((error, true));
        }
        self.draft = self.settings.clone();
        self.refresh_language_and_palette(ctx);
        self.apply_style_if_needed(ctx);
        ctx.request_repaint();
    }

    fn toggle_theme(&mut self, ctx: &Context) {
        let dark = self.settings.resolved_dark(system_dark(ctx));
        self.settings.theme = if dark { "light".into() } else { "dark".into() };
        self.draft.theme = self.settings.theme.clone();
        self.save_settings_quiet(ctx);
    }

    fn commands(&self, lang: &str) -> Vec<(String, CommandKind)> {
        let mut commands = Vec::new();
        let Some(workspace) = &self.workspace else {
            return commands;
        };
        let mut push = |label: &str, kind: CommandKind| commands.push((t(lang, label), kind));
        push("Ouvrir les documents", CommandKind::Documents);
        push("Ouvrir les réglages", CommandKind::Settings);
        push("Ouvrir les sauvegardes", CommandKind::Backups);
        push("Ouvrir les profils", CommandKind::Profiles);
        if !workspace.vault.is_read_only() {
            push("Nouveau compte", CommandKind::NewAccount);
            push("Nouvelle note", CommandKind::NewNote);
            push("Importer CSV…", CommandKind::Import);
            push("Sauvegarder maintenant", CommandKind::BackupNow);
        }
        push(
            if workspace.report {
                "Fermer le rapport"
            } else {
                "Rapport de sécurité"
            },
            CommandKind::Report,
        );
        push("Basculer le thème", CommandKind::ToggleTheme);
        push("Verrouiller", CommandKind::Lock);
        commands
    }

    fn lock(&mut self, ctx: &Context) {
        self.palette_open = false;
        self.palette_query.clear();
        if let Some(workspace) = self.workspace.take() {
            if !workspace.vault.is_read_only() {
                let _ = workspace.vault.create_backup("lock");
                let _ = workspace.vault.cleanup_backups_with_days(
                    self.settings.backup_retention as usize,
                    self.options.backup_retention_days,
                );
            }
            let path = workspace.vault.path().to_owned();
            let profile = workspace.vault.profile().to_owned();
            audit::log(&path, "lock", &profile);
            diagnostics::log("lock", &profile);
            drop(workspace);
            self.clipboard = None;
            self.locked.password.zeroize();
            self.locked.confirmation.zeroize();
            ctx.memory_mut(|memory| memory.data.clear());
            self.select_file(path, ctx);
            if self.locked.names.contains(&profile) {
                self.locked.selected = profile;
            }
        }
    }

    fn run(
        &mut self,
        ctx: &Context,
        operation: impl FnOnce() -> Result<JobResult, VaultError> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.status = None;
        self.pending = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(operation());
            ctx.request_repaint();
        });
    }

    fn start_update_check(&mut self, ctx: &Context, manual: bool) {
        if self.update_rx.is_some() {
            return;
        }
        if let Some(update) = &self.update_ready {
            self.status = Some((
                tf(
                    self.language,
                    "Mise à jour v{} prête. Elle sera installée à la fermeture.",
                    &[&update.version],
                ),
                false,
            ));
            return;
        }
        let target = self
            .update_target
            .clone()
            .filter(|_| self.options.automatic_updates);
        let (sender, receiver) = mpsc::channel();
        self.update_rx = Some((manual, receiver));
        self.next_update = Instant::now() + Duration::from_secs(24 * 3600);
        if manual {
            self.status = Some((t(self.language, "Recherche de mise à jour…"), false));
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(update::check(target));
            ctx.request_repaint();
        });
    }

    fn poll_update(&mut self, ctx: &Context) {
        if let Some((manual, receiver)) = &self.update_rx {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => {
                    Err("Le service de mise à jour s’est arrêté.".into())
                }
                Err(TryRecvError::Empty) => return,
            };
            let manual = *manual;
            self.update_rx = None;
            self.status = match result {
                Ok(update::Status::Ready(update)) if self.options.automatic_updates => {
                    let message = tf(
                        self.language,
                        "Mise à jour v{} prête. Elle sera installée à la fermeture.",
                        &[&update.version],
                    );
                    self.update_ready = Some(update);
                    Some((message, false))
                }
                Ok(update::Status::Available(version))
                    if manual || self.options.automatic_updates =>
                {
                    Some((
                        tf(self.language, "Mise à jour disponible : v{}", &[&version]),
                        false,
                    ))
                }
                Ok(update::Status::UpToDate) if manual => {
                    Some((t(self.language, "Kitten Vault est à jour."), false))
                }
                Err(error) => {
                    self.next_update = Instant::now() + Duration::from_secs(3600);
                    diagnostics::log("update_check", &error);
                    if manual {
                        Some((
                            format!("{}: {error}", t(self.language, "Vérification impossible")),
                            true,
                        ))
                    } else {
                        self.status.take()
                    }
                }
                _ => self.status.take(),
            };
        }
        if cfg!(windows) && self.options.automatic_updates && self.update_ready.is_none() {
            let delay = self.next_update.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                self.start_update_check(ctx, false);
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }

    fn poll(&mut self, ctx: &Context) {
        self.poll_update(ctx);
        let Some(pending) = &self.pending else { return };
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(VaultError::Crypto),
            Err(TryRecvError::Empty) => return,
        };
        self.pending = None;
        match result {
            Ok(JobResult::Open(mut vault)) => {
                self.locked.clear_failures();
                ctx.memory_mut(|memory| memory.data.clear());
                if session::locked() {
                    self.status = Some(("La session Windows est verrouillée.".into(), true));
                } else {
                    let _ = vault.purge_trash(self.settings.trash_retention_days);
                    vault.set_history_limit(self.options.history_limit as usize);
                    audit::log(vault.path(), "unlock", vault.profile());
                    diagnostics::log("unlock", vault.profile());
                    let documents = vault.entries().len();
                    let backups = vault.list_backups().len();
                    let mut workspace = Workspace::new(*vault);
                    workspace.confirm_reveal = self.settings.confirm_password_reveal;
                    workspace.last_activity = Instant::now();
                    workspace.previous_frame = SystemTime::now();
                    if self.settings.animations {
                        workspace.opened_at = Some(Instant::now());
                    }
                    self.workspace = Some(workspace);
                    self.status = Some((
                        tf(
                            self.language,
                            "Intégrité vérifiée : {} document(s), {} sauvegarde(s).",
                            &[&documents.to_string(), &backups.to_string()],
                        ),
                        false,
                    ));
                }
            }
            Ok(JobResult::Migrated(path)) => {
                self.select_file(path, ctx);
                self.status = Some((
                    "Coffre V8 créé. Déverrouillez le profil à utiliser.".into(),
                    false,
                ));
            }
            Err(error) => {
                if matches!(error, VaultError::WrongPassword) {
                    self.locked.record_failure();
                }
                audit::log(&self.locked.path, "unlock_failed", &error.to_string());
                diagnostics::log("unlock_failed", &error.to_string());
                self.status = Some((error.to_string(), true));
            }
        }
    }

    fn handle(&mut self, ctx: &Context, action: WorkspaceAction) {
        use WorkspaceAction::*;
        let lang = self.language;
        let backup_retention = self.settings.backup_retention as usize;
        let backup_retention_days = self.options.backup_retention_days;
        match action {
            Lock => {
                self.lock(ctx);
                return;
            }
            CheckUpdates => {
                self.start_update_check(ctx, true);
                return;
            }
            Show(screen) => {
                if screen == Screen::Settings {
                    self.options_draft = self.options.clone();
                }
                if let Some(workspace) = self.workspace.as_mut() {
                    workspace.screen = screen;
                    workspace.report = false;
                    workspace.reveal_until = None;
                    workspace.reveal_pending = false;
                }
                ctx.memory_mut(|memory| memory.data.clear());
                return;
            }
            ToggleTheme => {
                self.toggle_theme(ctx);
                return;
            }
            SaveSettings => {
                if let Err(error) = self.shortcuts.validate() {
                    self.status = Some((tf(lang, "Raccourci invalide : {}", &[&error]), true));
                    return;
                }
                let shortcuts_path = Shortcuts::path_for(&self.settings_path);
                if let Err(error) = self.shortcuts.save(&shortcuts_path) {
                    self.status = Some((error, true));
                    return;
                }
                if let Err(error) = self.options_draft.save(&self.options_path) {
                    self.status = Some((error, true));
                    return;
                }
                if self.options.automatic_updates != self.options_draft.automatic_updates {
                    self.next_update = Instant::now();
                    if !self.options_draft.automatic_updates {
                        self.update_ready = None;
                    }
                }
                self.options = self.options_draft.clone();
                self.settings = self.draft.clone();
                // Keep language and theme drafts aligned with what is saved.
                if let Err(error) = self.settings.save(&self.settings_path) {
                    self.status = Some((error, true));
                } else {
                    self.status = Some((t(lang, "Réglages enregistrés."), false));
                }
                self.draft = self.settings.clone();
                if let Some(workspace) = self.workspace.as_mut() {
                    workspace.confirm_reveal = self.settings.confirm_password_reveal;
                    workspace
                        .vault
                        .set_history_limit(self.options.history_limit as usize);
                }
                audit::log(&self.locked.path, "settings_saved", "ok");
                self.refresh_language_and_palette(ctx);
                self.apply_style_if_needed(ctx);
                ctx.request_repaint();
                return;
            }
            ResetSettings => {
                kitten_vault::settings::reset_to_defaults(&mut self.draft);
                self.options_draft = Options::default();
                self.status = Some((t(lang, "Réglages réinitialisés."), false));
                return;
            }
            ConfirmClose => {
                if let Some(workspace) = self.workspace.as_mut() {
                    workspace.edit = None;
                    workspace.custom_fields.clear();
                    workspace.close_confirm = false;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            CancelClose => {
                if let Some(workspace) = self.workspace.as_mut() {
                    workspace.close_confirm = false;
                }
                return;
            }
            _ => {}
        }
        let Some(workspace) = self.workspace.as_mut() else {
            return;
        };
        let audit_label = action_name(&action);
        let dialog_action = matches!(
            &action,
            WorkspaceAction::AddAttachment(_)
                | WorkspaceAction::AddAttachments(_)
                | WorkspaceAction::ExportDocument(..)
                | WorkspaceAction::RequestExportVault
                | WorkspaceAction::CreateRecoveryKey
                | WorkspaceAction::ExportAttachment(..)
                | WorkspaceAction::Backup
                | WorkspaceAction::ExportBackups
                | WorkspaceAction::SyncBackups
                | WorkspaceAction::BackupToFolder
                | WorkspaceAction::ExportReport
                | WorkspaceAction::ReadCsv
                | WorkspaceAction::PickRestoreBackup
                | WorkspaceAction::Confirm
        );
        let result = match action {
            New(kind) => {
                workspace.edit = Some(Document::new(kind));
                workspace.custom_fields.clear();
                workspace.spell_results = None;
                workspace.screen = Screen::Documents;
                Ok(())
            }
            Edit(id) => {
                if workspace.vault.file_changed() {
                    workspace.conflict = true;
                    workspace.pending_edit = Some(id);
                    return;
                }
                let document = workspace
                    .vault
                    .entries()
                    .iter()
                    .find(|item| item.id == id)
                    .cloned();
                workspace.custom_fields = document
                    .as_ref()
                    .map(Document::custom_fields)
                    .unwrap_or_default();
                workspace.edit = document;
                workspace.spell_results = None;
                Ok(())
            }
            Save => {
                let mut document = workspace.edit.as_ref().expect("open editor").clone();
                document.set_custom_fields(&workspace.custom_fields);
                let mut totps = document.totp_list();
                for totp in &mut totps {
                    if totp.secret.trim().starts_with("otpauth://") {
                        match Totp::from_uri(totp.secret.trim()) {
                            Ok(config) => *totp = config,
                            Err(error) => {
                                self.status = Some((error.to_string(), true));
                                return;
                            }
                        }
                    }
                }
                document.set_totp_list(&totps);
                let id = document.id.clone();
                match workspace.vault.save_document(document) {
                    Ok(()) => {
                        workspace.edit = None;
                        workspace.custom_fields.clear();
                        workspace.spell_results = None;
                        workspace.tab = Tab::All;
                        workspace.screen = Screen::Documents;
                        workspace.filter.zeroize();
                        workspace.selection = Some(id);
                        ctx.memory_mut(|memory| memory.data.clear());
                        Ok(())
                    }
                    Err(VaultError::Conflict) => {
                        workspace.conflict = true;
                        workspace.pending_edit = None;
                        return;
                    }
                    Err(error) => Err(error),
                }
            }
            Cancel => {
                workspace.edit = None;
                workspace.custom_fields.clear();
                workspace.spell_results = None;
                ctx.memory_mut(|memory| memory.data.clear());
                Ok(())
            }
            Copy(text) => {
                self.clipboard = None;
                let duration = Duration::from_secs(self.settings.clipboard_clear_seconds);
                match Clipboard::set(&text, duration) {
                    Ok(clipboard) => {
                        self.clipboard = Some(clipboard);
                        self.status = Some((
                            tf(
                                lang,
                                "Copié pour {} secondes.",
                                &[&self.settings.clipboard_clear_seconds.to_string()],
                            ),
                            false,
                        ));
                    }
                    Err(_) => {
                        self.status = Some(("Le presse-papiers est indisponible.".into(), true))
                    }
                }
                return;
            }
            Trash(id) => workspace
                .vault
                .move_to_trash(&id)
                .map(|()| workspace.selection = None),
            RestoreTo(id, category) => {
                let category = category.trim();
                workspace
                    .vault
                    .restore_to(&id, (!category.is_empty()).then_some(category))
                    .map(|()| workspace.selection = None)
            }
            DeletePermanent(id) => {
                let name = workspace
                    .vault
                    .trash()
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| item.site.clone())
                    .unwrap_or_default();
                workspace.confirm = Some(ConfirmAction::Delete(id, name));
                return;
            }
            EmptyTrash => {
                workspace.confirm = Some(ConfirmAction::EmptyTrash);
                return;
            }
            RestoreBackup(path, profile) => {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let chosen = if profile.trim().is_empty() {
                    workspace
                        .vault
                        .list_backups()
                        .into_iter()
                        .find(|backup| backup.path == path)
                        .and_then(|backup| backup.profiles.into_iter().next())
                        .unwrap_or_default()
                } else {
                    profile
                };
                let comparison = workspace
                    .vault
                    .compare_backup(&path, (!chosen.is_empty()).then_some(chosen.as_str()));
                workspace.confirm =
                    Some(ConfirmAction::RestoreBackup(path, name, chosen, comparison));
                return;
            }
            Confirm => {
                let Some(confirm) = workspace.confirm.take() else {
                    return;
                };
                match confirm {
                    ConfirmAction::Delete(id, _) => {
                        workspace.vault.permanently_delete(&id).map(|()| {
                            workspace.selection = None;
                            workspace.reveal_until = None;
                        })
                    }
                    ConfirmAction::EmptyTrash => workspace.vault.empty_trash().map(|()| {
                        workspace.selection = None;
                        workspace.reveal_until = None;
                    }),
                    ConfirmAction::RestoreBackup(path, _, profile, _) => {
                        let outcome = workspace.vault.restore_backup_as(
                            &path,
                            (!profile.is_empty()).then_some(profile.as_str()),
                        );
                        match outcome {
                            Ok(()) => {
                                let chosen = profile;
                                self.lock(ctx);
                                if !chosen.is_empty() && self.locked.names.contains(&chosen) {
                                    self.locked.selected = chosen;
                                }
                                self.status = Some((
                                    "Sauvegarde restaurée. Déverrouillez le coffre.".into(),
                                    false,
                                ));
                            }
                            Err(error) => self.status = Some((error.to_string(), true)),
                        }
                        return;
                    }
                    ConfirmAction::ExportCsv => {
                        let picked = rfd::FileDialog::new()
                            .set_file_name("kitten-comptes.csv")
                            .add_filter("CSV", &["csv"])
                            .save_file();
                        workspace.after_native_dialog();
                        let outcome = (|| -> Result<bool, VaultError> {
                            let Some(path) = picked else {
                                return Ok(false);
                            };
                            let csv = export_accounts_csv(workspace.vault.entries())?;
                            write_atomic(&path, csv.as_bytes())?;
                            Ok(true)
                        })();
                        match outcome {
                            Ok(true) => {
                                self.status =
                                    Some((t(lang, "Comptes exportés en CSV.").to_owned(), false));
                                Ok(())
                            }
                            Ok(false) => Ok(()),
                            Err(error) => Err(error),
                        }
                    }
                }
            }
            CancelConfirm => {
                workspace.confirm = None;
                return;
            }
            Revision(id) => workspace.vault.restore_revision(&id),
            AddAttachment(id) => {
                let picked = rfd::FileDialog::new().pick_file();
                workspace.after_native_dialog();
                match picked {
                    Some(path) => workspace
                        .vault
                        .add_attachment(&id, &path)
                        .map(|()| workspace.previews.clear()),
                    None => return,
                }
            }
            AddAttachments(id) => {
                let picked = rfd::FileDialog::new().pick_files();
                workspace.after_native_dialog();
                let Some(files) = picked else {
                    return;
                };
                let mut added = 0usize;
                let mut failure = None;
                for path in files {
                    match workspace.vault.add_attachment(&id, &path) {
                        Ok(()) => added += 1,
                        Err(error) => {
                            failure = Some(error);
                            break;
                        }
                    }
                }
                workspace.previews.clear();
                if added > 0 {
                    self.status = Some((
                        tf(
                            lang,
                            "{} pièce(s) jointe(s) ajoutée(s).",
                            &[&added.to_string()],
                        ),
                        false,
                    ));
                }
                match failure {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            }
            RemoveAttachment(id, index) => workspace
                .vault
                .remove_attachment(&id, index)
                .map(|()| workspace.previews.clear()),
            RegeneratePassword(id) => (|| -> Result<(), VaultError> {
                let mut document = workspace
                    .vault
                    .entries()
                    .iter()
                    .find(|item| item.id == id)
                    .cloned()
                    .ok_or(VaultError::DocumentNotFound)?;
                document.password = generate_password_with(&PasswordOptions::default())?;
                workspace.vault.save_document(document)
            })(),
            SetCategory(id, category) => (|| -> Result<(), VaultError> {
                let mut document = workspace
                    .vault
                    .entries()
                    .iter()
                    .find(|item| item.id == id)
                    .cloned()
                    .ok_or(VaultError::DocumentNotFound)?;
                document.category = category;
                workspace.vault.save_document(document)
            })(),
            Merge(primary, other) => match workspace.vault.merge_documents(&primary, &other) {
                Ok(()) => {
                    workspace.selection = Some(primary);
                    workspace.merge_picker = false;
                    self.status = Some((t(lang, "Documents fusionnés."), false));
                    Ok(())
                }
                Err(error) => Err(error),
            },
            RenameLabel(field, old, new) => match workspace.vault.rename_label(field, &old, &new) {
                Ok(count) => {
                    workspace.rename_open = false;
                    workspace.rename_old.clear();
                    workspace.rename_new.clear();
                    self.status = Some((
                        tf(lang, "{} document(s) renommé(s).", &[&count.to_string()]),
                        false,
                    ));
                    Ok(())
                }
                Err(error) => Err(error),
            },
            CleanupAttachments => match workspace.vault.cleanup_orphan_attachments() {
                Ok(count) => {
                    workspace.previews.clear();
                    self.status = Some((
                        tf(
                            lang,
                            "{} pièce(s) jointe(s) inutilisée(s) supprimée(s).",
                            &[&count.to_string()],
                        ),
                        false,
                    ));
                    Ok(())
                }
                Err(error) => Err(error),
            },
            ExportDocument(id, markdown, include_secrets) => {
                let Some(document) = workspace
                    .vault
                    .entries()
                    .iter()
                    .chain(workspace.vault.trash())
                    .find(|item| item.id == id)
                    .cloned()
                else {
                    return;
                };
                let format = if markdown {
                    ExportFormat::Markdown
                } else {
                    ExportFormat::Json
                };
                let content = export_document(&document, format, include_secrets);
                let extension = if markdown { "md" } else { "json" };
                let base: String = document
                    .site
                    .chars()
                    .map(|c| {
                        if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') {
                            c
                        } else {
                            '_'
                        }
                    })
                    .collect();
                let base = base.trim();
                let base = if base.is_empty() { "document" } else { base };
                let picked = rfd::FileDialog::new()
                    .set_file_name(format!("{base}.{extension}"))
                    .add_filter(
                        t(lang, if markdown { "Markdown" } else { "JSON" }),
                        &[extension],
                    )
                    .save_file();
                workspace.after_native_dialog();
                let Some(path) = picked else {
                    return;
                };
                match write_atomic(&path, content.as_bytes()) {
                    Ok(()) => {
                        workspace.export_doc = None;
                        self.status = Some((t(lang, "Document exporté."), false));
                        Ok(())
                    }
                    Err(error) => Err(error.into()),
                }
            }
            ToggleReadOnly => match workspace.vault.toggle_temporary_read_only() {
                Ok(true) => {
                    self.status = Some((t(lang, "Lecture seule temporaire activée."), false));
                    Ok(())
                }
                Ok(false) => {
                    self.status = Some((t(lang, "Lecture seule temporaire désactivée."), false));
                    Ok(())
                }
                Err(error) => Err(error),
            },
            Reload => match workspace.vault.reload() {
                Ok(()) => {
                    workspace.conflict = false;
                    workspace.edit = None;
                    workspace.custom_fields.clear();
                    if let Some(id) = workspace.pending_edit.take() {
                        let document = workspace
                            .vault
                            .entries()
                            .iter()
                            .find(|item| item.id == id)
                            .cloned();
                        if let Some(document) = document {
                            workspace.custom_fields = document.custom_fields();
                            workspace.edit = Some(document);
                        }
                    }
                    workspace.previews.clear();
                    self.status = Some((t(lang, "Coffre rechargé."), false));
                    Ok(())
                }
                Err(VaultError::Crypto) => {
                    workspace.conflict = false;
                    self.status = Some((
                        t(
                            lang,
                            "Le mot de passe a changé dans l'autre instance. Verrouillez puis rouvrez le coffre.",
                        ),
                        true,
                    ));
                    Ok(())
                }
                Err(error) => Err(error),
            },
            CancelConflict => {
                workspace.conflict = false;
                workspace.pending_edit = None;
                Ok(())
            }
            RequestExportVault => {
                if workspace.vault.is_read_only() {
                    return;
                }
                let picked = save_dialog("kitten-export.pmvault");
                workspace.after_native_dialog();
                let Some(destination) = picked else {
                    return;
                };
                workspace.export_vault = Some(ExportVaultForm {
                    destination,
                    password: Zeroizing::default(),
                    confirmation: Zeroizing::default(),
                });
                Ok(())
            }
            ExportEncryptedVault => {
                let Some(form) = workspace.export_vault.take() else {
                    return;
                };
                if form.password.chars().count() < 8 || form.password != form.confirmation {
                    workspace.export_vault = Some(form);
                    self.status = Some((
                        t(
                            lang,
                            "Le mot de passe doit comporter au moins 8 caractères et être identique.",
                        ),
                        true,
                    ));
                    return;
                }
                let profile = workspace.vault.profile().to_owned();
                match workspace
                    .vault
                    .export_copy(&form.destination, &profile, &form.password)
                {
                    Ok(()) => {
                        self.status = Some((t(lang, "Copie chiffrée exportée."), false));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            CreateRecoveryKey => {
                if workspace.vault.is_read_only() {
                    return;
                }
                let picked = save_dialog("kitten-recuperation.pmvault");
                workspace.after_native_dialog();
                let Some(destination) = picked else {
                    return;
                };
                let outcome = (|| -> Result<PathBuf, VaultError> {
                    let key = generate_recovery_key()?;
                    let profile = workspace.vault.profile().to_owned();
                    workspace.vault.export_copy(&destination, &profile, &key)?;
                    let sheet = destination.with_extension("recovery.html");
                    write_atomic(
                        &sheet,
                        recovery_sheet(&profile, &key, &destination).as_bytes(),
                    )?;
                    Ok(sheet)
                })();
                match outcome {
                    Ok(sheet) => {
                        let sheet_name = sheet
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.status = Some((
                            tf(lang, "Clé de récupération créée : {}", &[&sheet_name]),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            ExportAttachment(id, index) => {
                let Some(document) = workspace
                    .vault
                    .entries()
                    .iter()
                    .chain(workspace.vault.trash())
                    .find(|item| item.id == id)
                else {
                    return;
                };
                let Some(attachment) = workspace.vault.attachments(document).nth(index) else {
                    return;
                };
                let name = Path::new(&attachment.name)
                    .file_name()
                    .and_then(|path| path.to_str())
                    .unwrap_or("piece-jointe")
                    .to_owned();
                let picked = rfd::FileDialog::new().set_file_name(&name).save_file();
                let outcome = picked.map(|path| attachment.export(&path));
                workspace.after_native_dialog();
                match outcome {
                    Some(result) => result,
                    None => return,
                }
            }
            Backup => {
                let picked = save_dialog("kitten-sauvegarde.pmvault");
                workspace.after_native_dialog();
                match picked {
                    Some(path) => workspace.vault.backup(&path),
                    None => return,
                }
            }
            BackupNow => workspace.vault.create_backup("manual").and_then(|created| {
                if created.is_some() {
                    workspace
                        .vault
                        .cleanup_backups_with_days(backup_retention, backup_retention_days)?;
                }
                Ok(())
            }),
            TestBackup(path, profile) => {
                let profile = if profile.trim().is_empty() {
                    workspace
                        .vault
                        .list_backups()
                        .into_iter()
                        .find(|backup| backup.path == path)
                        .and_then(|backup| backup.profiles.into_iter().next())
                        .unwrap_or_default()
                } else {
                    profile
                };
                workspace.backup_test = Some(BackupTestForm {
                    path,
                    profile,
                    password: Zeroizing::default(),
                });
                return;
            }
            SubmitBackupTest => {
                let Some(form) = workspace.backup_test.take() else {
                    return;
                };
                match workspace
                    .vault
                    .test_backup_restore(&form.path, &form.profile, &form.password)
                {
                    Ok(()) => {
                        self.status = Some((
                            t(lang, "Restauration testée : la sauvegarde est lisible.").to_owned(),
                            false,
                        ));
                        audit::log(workspace.vault.path(), "test_backup", "ok");
                        return;
                    }
                    Err(error) => {
                        workspace.backup_test = Some(form);
                        Err(error)
                    }
                }
            }
            CancelBackupTest => {
                workspace.backup_test = None;
                Ok(())
            }
            ExportBackups => {
                if workspace.vault.list_backups().is_empty() {
                    self.status = Some((t(lang, "Aucune sauvegarde").to_owned(), false));
                    return;
                }
                let picked = rfd::FileDialog::new().pick_folder();
                workspace.after_native_dialog();
                let Some(folder) = picked else {
                    return;
                };
                match workspace.vault.export_backups_to(&folder) {
                    Ok((copied, skipped)) => {
                        self.status = Some((
                            tf(
                                lang,
                                "{} sauvegarde(s) copiée(s), {} ignorée(s).",
                                &[&copied.to_string(), &skipped.to_string()],
                            ),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            SyncBackups => {
                let picked = rfd::FileDialog::new().pick_folder();
                workspace.after_native_dialog();
                let Some(folder) = picked else {
                    return;
                };
                match workspace.vault.sync_to_folder(&folder) {
                    Ok((copied, skipped)) => {
                        self.status = Some((
                            tf(
                                lang,
                                "Synchronisation terminée : {} fichier(s) copié(s), {} ignoré(s).",
                                &[&copied.to_string(), &skipped.to_string()],
                            ),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            BackupToFolder => {
                let picked = rfd::FileDialog::new().pick_folder();
                workspace.after_native_dialog();
                let Some(folder) = picked else {
                    return;
                };
                match workspace.vault.create_backup_in(&folder, "manual") {
                    Ok(_) => {
                        self.status = Some((
                            t(lang, "Sauvegarde créée dans le dossier choisi.").to_owned(),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            ExportCsv => {
                workspace.confirm = Some(ConfirmAction::ExportCsv);
                return;
            }
            ExportReport => {
                let (rows, breaches) = report_data(workspace, lang, ReportMotif::All, "");
                let picked = rfd::FileDialog::new()
                    .set_file_name("kitten-rapport.txt")
                    .add_filter("Texte", &["txt"])
                    .save_file();
                workspace.after_native_dialog();
                let Some(path) = picked else {
                    return;
                };
                match write_atomic(&path, report_as_text(&rows, &breaches).as_bytes()) {
                    Ok(()) => {
                        self.status = Some((t(lang, "Rapport exporté.").to_owned(), false));
                        Ok(())
                    }
                    Err(error) => Err(error.into()),
                }
            }
            OpenGenerator => {
                if workspace.generator.is_none() {
                    workspace.generator = Some(GeneratorForm::new());
                }
                Ok(())
            }
            ReadCsv => {
                let picked = rfd::FileDialog::new()
                    .add_filter(t(lang, "Fichier CSV"), &["csv"])
                    .pick_file();
                workspace.after_native_dialog();
                match picked {
                    Some(path) => CsvImport::read(&path).map(|csv| {
                        let mut panel = ImportPanel::new(csv, workspace.vault.entries());
                        if let Some(mapping) =
                            csv_store::load_for(workspace.vault.path(), panel.csv.headers())
                            && let Ok(preview) =
                                panel.csv.preview(&mapping, workspace.vault.entries())
                        {
                            panel.mapping = mapping;
                            panel.preview = Ok(preview);
                        }
                        workspace.import = Some(panel);
                    }),
                    None => return,
                }
            }
            PickRestoreBackup => {
                let picked = rfd::FileDialog::new()
                    .add_filter(t(lang, "Coffre Kitten"), &["pmvault"])
                    .pick_file();
                workspace.after_native_dialog();
                let Some(path) = picked else {
                    return;
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let chosen = workspace
                    .vault
                    .list_backups()
                    .into_iter()
                    .find(|backup| backup.path == path)
                    .and_then(|backup| backup.profiles.into_iter().next())
                    .unwrap_or_default();
                let comparison = workspace
                    .vault
                    .compare_backup(&path, (!chosen.is_empty()).then_some(chosen.as_str()));
                workspace.after_native_dialog();
                workspace.confirm =
                    Some(ConfirmAction::RestoreBackup(path, name, chosen, comparison));
                return;
            }
            ImportCsv => {
                let (headers, mapping) = {
                    let panel = workspace.import.as_ref().expect("open import");
                    (panel.csv.headers().to_vec(), panel.mapping)
                };
                let panel = workspace.import.as_ref().expect("open import");
                let result = panel
                    .csv
                    .preview(&panel.mapping, workspace.vault.entries())
                    .and_then(|rows| {
                        workspace.vault.import_accounts(
                            rows.into_iter()
                                .filter(|row| row.status.importable())
                                .map(|row| row.document),
                        )
                    });
                match result {
                    Ok(count) => {
                        workspace.import = None;
                        workspace.tab = Tab::All;
                        workspace.screen = Screen::Documents;
                        workspace.filter.zeroize();
                        let _ = csv_store::save_for(workspace.vault.path(), &headers, &mapping);
                        let _ = workspace
                            .vault
                            .cleanup_backups_with_days(backup_retention, backup_retention_days);
                        self.status = Some((
                            tf(lang, "{} compte(s) importé(s).", &[&count.to_string()]),
                            false,
                        ));
                        return;
                    }
                    Err(error) => Err(error),
                }
            }
            CancelCsv => {
                workspace.import = None;
                Ok(())
            }
            Profiles => {
                workspace.profiles = Some(ProfileForm::new());
                Ok(())
            }
            SaveProfile => {
                let profile = workspace.profiles.as_ref().expect("open profile form");
                if profile.mode != ProfileMode::Rename && profile.password != profile.confirmation {
                    self.status = Some(("Les mots de passe diffèrent.".into(), true));
                    return;
                }
                let result = match profile.mode {
                    ProfileMode::Create => workspace
                        .vault
                        .create_profile(&profile.name, &profile.password),
                    ProfileMode::Rename => workspace.vault.rename_profile(&profile.name),
                    ProfileMode::Password => workspace
                        .vault
                        .change_password(&profile.previous, &profile.password),
                };
                if result.is_ok() {
                    workspace.profiles = None;
                    ctx.memory_mut(|memory| memory.data.clear());
                    self.status = Some(("Profil enregistré.".into(), false));
                    return;
                }
                result
            }
            CancelProfile => {
                workspace.profiles = None;
                ctx.memory_mut(|memory| memory.data.clear());
                Ok(())
            }
            ToggleReport => {
                workspace.report = !workspace.report;
                workspace.screen = Screen::Documents;
                Ok(())
            }
            Lock | Show(_) | ToggleTheme | SaveSettings | ResetSettings | CheckUpdates
            | ConfirmClose | CancelClose => Ok(()),
        };
        if dialog_action {
            workspace.after_native_dialog();
        }
        if let Some(label) = audit_label {
            let detail = match &result {
                Ok(()) => "ok".to_owned(),
                Err(error) => format!("erreur: {error}"),
            };
            audit::log(workspace.vault.path(), label, &detail);
        }
        self.status = result.err().map(|error| (error.to_string(), true));
    }
}

fn action_name(action: &WorkspaceAction) -> Option<&'static str> {
    use WorkspaceAction::*;
    match action {
        Lock => Some("lock"),
        New(_) => Some("new_document"),
        Edit(_) => Some("edit_document"),
        Save => Some("save_document"),
        Copy(_) => Some("copy_secret"),
        Trash(_) => Some("trash_document"),
        RestoreTo(..) => Some("restore_document"),
        DeletePermanent(_) => Some("delete_permanent"),
        EmptyTrash => Some("empty_trash"),
        Revision(_) => Some("restore_revision"),
        RegeneratePassword(_) => Some("regenerate_password"),
        SetCategory(..) => Some("set_category"),
        Merge(..) => Some("merge_documents"),
        RenameLabel(..) => Some("rename_label"),
        CleanupAttachments => Some("cleanup_attachments"),
        ExportDocument(..) => Some("export_document"),
        AddAttachment(_) => Some("add_attachment"),
        AddAttachments(_) => Some("add_attachments"),
        RemoveAttachment(..) => Some("remove_attachment"),
        ExportAttachment(..) => Some("export_attachment"),
        ToggleReadOnly => Some("toggle_read_only"),
        Reload => Some("reload_vault"),
        RequestExportVault => Some("export_vault_request"),
        ExportEncryptedVault => Some("export_encrypted_vault"),
        CreateRecoveryKey => Some("create_recovery_key"),
        Backup => Some("backup_file"),
        BackupNow => Some("backup_now"),
        RestoreBackup(..) => Some("restore_backup"),
        SubmitBackupTest => Some("test_backup"),
        ExportBackups => Some("export_backups"),
        SyncBackups => Some("sync_backups"),
        BackupToFolder => Some("backup_to_folder"),
        ExportCsv => Some("export_csv"),
        ExportReport => Some("export_report"),
        CheckUpdates => Some("check_updates"),
        OpenGenerator => None,
        ImportCsv => Some("import_csv"),
        Profiles => Some("profiles_open"),
        SaveProfile => Some("profile_save"),
        ToggleReport => Some("security_report"),
        Confirm => Some("confirm_action"),
        TestBackup(..) | CancelBackupTest | Cancel | CancelCsv | CancelProfile | CancelConfirm
        | ConfirmClose | CancelClose | PickRestoreBackup | CancelConflict | Show(_)
        | ToggleTheme | SaveSettings | ResetSettings | ReadCsv => None,
    }
}

fn recovery_sheet(profile: &str, key: &str, copy: &Path) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let date = chrono::Local::now().format("%Y-%m-%d %H:%M");
    format!(
        "<!doctype html>\n<html lang=\"fr\"><head><meta charset=\"utf-8\"><title>Kitten Vault — clé de récupération</title>\n<style>body{{font-family:Segoe UI,Arial,sans-serif;max-width:720px;margin:40px auto;padding:0 24px;color:#16152b}}h1{{font-size:24px}}.key{{font:700 26px Consolas,monospace;letter-spacing:2px;padding:18px;border:2px solid #16152b;border-radius:10px;text-align:center;margin:24px 0}}li{{margin:6px 0}}small{{color:#555}}</style></head><body>\n<h1>Kitten Vault — clé de récupération</h1>\n<p>Profil : <strong>{profile}</strong><br>Copie chiffrée : <strong>{copy}</strong><br>Créée le {date}</p>\n<div class=\"key\">{key}</div>\n<ol>\n<li>Conservez cette feuille et la copie chiffrée hors ligne, dans un lieu sûr.</li>\n<li>Pour récupérer le coffre, ouvrez la copie chiffrée avec Kitten Vault et choisissez le profil ci-dessus.</li>\n<li>Saisissez la clé de récupération comme mot de passe (les tirets sont facultatifs).</li>\n<li>Créez ensuite un nouveau mot de passe maître solide.</li>\n</ol>\n<p><small>Cette feuille contient la clé : toute personne qui la lit peut ouvrir la copie chiffrée.</small></p>\n</body></html>\n",
        profile = escape(profile),
        copy = escape(&copy.display().to_string()),
        key = escape(key),
        date = date,
    )
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.clipboard = None;
        if let Some(workspace) = &self.workspace {
            audit::log(workspace.vault.path(), "exit", "app_closed");
        }
        diagnostics::log("exit", "app_closed");
        self.flush_window(true);
        drop(self.workspace.take());
        if !std::thread::panicking()
            && self.options.automatic_updates
            && let Some(update) = self.update_ready.take()
            && let Err(error) = update.launch()
        {
            diagnostics::log("update_install", &error.to_string());
        }
    }
}

fn system_dark(ctx: &Context) -> bool {
    ctx.system_theme()
        .map_or(true, |theme| theme == egui::Theme::Dark)
}

impl Desktop {
    fn render(&mut self, ctx: &Context) {
        self.poll(ctx);
        if ctx.input(|input| input.viewport().close_requested())
            && self
                .workspace
                .as_ref()
                .is_some_and(|workspace| workspace.edit.is_some())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if let Some(workspace) = self.workspace.as_mut() {
                workspace.close_confirm = true;
            }
            self.palette_open = false;
        }
        if let Some(workspace) = &mut self.workspace {
            if workspace.last_schedule_check.elapsed() >= Duration::from_secs(60) {
                workspace.last_schedule_check = Instant::now();
                let interval = match self.options.backup_schedule.as_str() {
                    "daily" => 86_400_i64,
                    "weekly" => 604_800_i64,
                    _ => 0,
                };
                if interval > 0 && !workspace.vault.is_read_only() {
                    let latest = workspace
                        .vault
                        .list_backups()
                        .iter()
                        .filter(|backup| backup.valid)
                        .map(|backup| backup.timestamp)
                        .max()
                        .unwrap_or(0);
                    let now = chrono::Utc::now().timestamp_micros();
                    if now.saturating_sub(latest) >= interval * 1_000_000
                        && let Ok(Some(_)) = workspace.vault.create_backup("auto")
                    {
                        let _ = workspace.vault.cleanup_backups_with_days(
                            self.settings.backup_retention as usize,
                            self.options.backup_retention_days,
                        );
                        diagnostics::log("scheduled_backup", "auto");
                    }
                }
            }
        }
        self.fit_window(ctx);
        if self.clipboard.as_ref().is_some_and(Clipboard::expired) {
            self.clipboard = None;
            if self
                .status
                .as_ref()
                .is_some_and(|(message, _)| message.starts_with("Copié pour "))
            {
                self.status = None;
            }
        }
        let mut palette_escape = false;
        if self.palette_open && ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.palette_open = false;
            self.palette_query.clear();
            palette_escape = true;
        }
        if !palette_escape
            && self
                .workspace
                .as_mut()
                .is_some_and(|workspace| workspace.should_lock(ctx, &self.settings))
        {
            self.lock(ctx);
        }
        if self.workspace.is_some() && self.hotkey.as_ref().is_some_and(GlobalHotkey::pressed) {
            audit::log(&self.locked.path, "global_hotkey", "lock");
            self.lock(ctx);
        }
        if let Some(workspace) = &mut self.workspace {
            if workspace.reveal_until.is_some() && !ctx.input(|input| input.focused) {
                workspace.reveal_until = None;
                workspace.reveal_pending = false;
                self.status = Some((
                    t(
                        self.language,
                        "Mot de passe masqué : la fenêtre a perdu le focus.",
                    ),
                    true,
                ));
            }
        }
        if self.workspace.is_some() && !self.palette_open {
            let modal = self.workspace.as_ref().is_some_and(Workspace::modal_open);
            if !modal && let Some(pressed) = self.shortcuts.pressed(ctx) {
                match pressed {
                    "lock" => self.lock(ctx),
                    "palette" => {
                        self.palette_open = true;
                        self.palette_query.clear();
                        self.palette_index = 0;
                        self.palette_focus = true;
                    }
                    "new_account"
                        if !self
                            .workspace
                            .as_ref()
                            .is_some_and(|w| w.vault.is_read_only()) =>
                    {
                        self.handle(ctx, WorkspaceAction::New(Kind::Account));
                    }
                    "new_note"
                        if !self
                            .workspace
                            .as_ref()
                            .is_some_and(|w| w.vault.is_read_only()) =>
                    {
                        self.handle(ctx, WorkspaceAction::New(Kind::Note));
                    }
                    "settings" => self.handle(ctx, WorkspaceAction::Show(Screen::Settings)),
                    "backups" => self.handle(ctx, WorkspaceAction::Show(Screen::Backups)),
                    "toggle_theme" => self.toggle_theme(ctx),
                    _ => {}
                }
            }
        }
        if self.workspace.is_some() || self.clipboard.is_some() {
            ctx.request_repaint_after(Duration::from_millis(300));
        }
        self.apply_style_if_needed(ctx);
        if let Some(backdrop) = &self.backdrop {
            let rect = ctx.content_rect();
            theme::paint_backdrop(ctx, backdrop, rect);
        }
        self.window_edges(ctx);

        let lang = self.language;
        let palette = self.palette;
        let rtl = i18n::is_rtl(lang);
        let content_width = ctx.content_rect().width();
        let compact = self.settings.compact_mode || content_width < 980.0;
        let wide_nav = !self.settings.compact_mode && content_width >= 1500.0;
        let labelled_nav = !self.settings.compact_mode && content_width >= 1080.0;
        let mut action: Option<WorkspaceAction> = None;

        // Custom title bar (Studio style).
        egui::TopBottomPanel::top("title_bar")
            .exact_height(34.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let handle = ui.interact(
                    rect,
                    ui.id().with("title_drag"),
                    egui::Sense::click_and_drag(),
                );
                if handle.double_clicked() {
                    let maximized = ui
                        .ctx()
                        .input(|input| input.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                } else if handle.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.horizontal_centered(|ui| {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Kitten Vault")
                            .font(theme::semibold(11.5))
                            .color(palette.dim),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if theme::window_control(ui, theme::WindowGlyph::Close).clicked() {
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        let maximized = ui
                            .ctx()
                            .input(|input| input.viewport().maximized.unwrap_or(false));
                        let glyph = if maximized {
                            theme::WindowGlyph::Restore
                        } else {
                            theme::WindowGlyph::Maximize
                        };
                        if theme::window_control(ui, glyph).clicked() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if theme::window_control(ui, theme::WindowGlyph::Minimize).clicked() {
                            ui.ctx()
                                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        ui.add_space(16.0);
                    });
                });
            });

        // Navigation bar: brand, pill links, centred eyebrow, language and lock.
        egui::TopBottomPanel::top("navigation")
            .frame(
                Frame::new()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(18, 6)),
            )
            .show_separator_line(false)
            .show(ctx, |ui| {
                let (bar, _) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 46.0),
                    egui::Sense::hover(),
                );
                let (nav_rect, ctrl_rect) = if wide_nav {
                    let title_rect = egui::Rect::from_center_size(
                        bar.center(),
                        Vec2::new(190.0, bar.height()),
                    );
                    if rtl {
                        (
                            egui::Rect::from_min_max(
                                egui::pos2(title_rect.right() + 8.0, bar.top()),
                                bar.max,
                            ),
                            egui::Rect::from_min_max(
                                bar.min,
                                egui::pos2(title_rect.left() - 8.0, bar.bottom()),
                            ),
                        )
                    } else {
                        (
                            egui::Rect::from_min_max(
                                bar.min,
                                egui::pos2(title_rect.left() - 8.0, bar.bottom()),
                            ),
                            egui::Rect::from_min_max(
                                egui::pos2(title_rect.right() + 8.0, bar.top()),
                                bar.max,
                            ),
                        )
                    }
                } else {
                    let language_width = if wide_nav { 118.0 } else { 110.0 };
                    let lock_width = if self.workspace.is_some() {
                        let label = t(lang, "Verrouiller");
                        ui.painter()
                            .layout_no_wrap(label, theme::semibold(13.0), palette.text)
                            .size()
                            .x
                            + 40.0
                    } else {
                        0.0
                    };
                    let controls = language_width
                        + 10.0
                        + 37.0
                        + if self.workspace.is_some() {
                            10.0 + lock_width
                        } else {
                            0.0
                        }
                        + 8.0;
                    if rtl {
                        (
                            egui::Rect::from_min_max(
                                egui::pos2(bar.left() + controls + 8.0, bar.top()),
                                bar.max,
                            ),
                            egui::Rect::from_min_max(
                                bar.min,
                                egui::pos2(bar.left() + controls, bar.bottom()),
                            ),
                        )
                    } else {
                        (
                            egui::Rect::from_min_max(
                                bar.min,
                                egui::pos2(bar.right() - controls - 8.0, bar.bottom()),
                            ),
                            egui::Rect::from_min_max(
                                egui::pos2(bar.right() - controls, bar.top()),
                                bar.max,
                            ),
                        )
                    }
                };
                let nav_layout = if rtl {
                    Layout::right_to_left(Align::Center)
                } else {
                    Layout::left_to_right(Align::Center)
                };
                let mut left =
                    ui.new_child(egui::UiBuilder::new().max_rect(nav_rect).layout(nav_layout));
                left.set_clip_rect(left.clip_rect().intersect(nav_rect));
                left.label(
                    RichText::new("KittenCode")
                        .font(theme::bold(16.0))
                        .color(palette.text),
                );
                if let Some(workspace) = &self.workspace {
                    for (screen, icon, label) in [
                        (Screen::Documents, Icon::Search, "Documents"),
                        (Screen::Settings, Icon::Settings, "Réglages"),
                        (Screen::Backups, Icon::Backups, "Sauvegardes"),
                    ] {
                        let text = if labelled_nav {
                            t(lang, label)
                        } else {
                            String::new()
                        };
                        let response = theme::nav_link_icon(
                            &mut left,
                            icon,
                            &text,
                            workspace.screen == screen,
                        )
                        .on_hover_text(t(lang, label));
                        if response.clicked() {
                            action = Some(WorkspaceAction::Show(screen));
                        }
                    }
                    let text = if labelled_nav {
                        t(lang, "Profils")
                    } else {
                        String::new()
                    };
                    let response = theme::nav_link_icon(
                        &mut left,
                        Icon::Profiles,
                        &text,
                        workspace.profiles.is_some(),
                    )
                    .on_hover_text(t(lang, "Profils"));
                    if response.clicked() {
                        action = Some(WorkspaceAction::Profiles);
                    }
                } else if self.pending.is_none() && labelled_nav {
                    if theme::nav_link_icon(
                        &mut left,
                        Icon::Plus,
                        &t(lang, "Nouveau fichier…"),
                        false,
                    )
                    .clicked()
                        && let Some(path) = save_dialog("kitten.pmvault")
                    {
                        if path.exists() {
                            self.status = Some((VaultError::Conflict.to_string(), true));
                        } else {
                            self.select_file(path, ctx);
                        }
                    }
                    if theme::nav_link_icon(
                        &mut left,
                        Icon::Import,
                        &t(lang, "Ouvrir un fichier…"),
                        false,
                    )
                    .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Coffre Kitten", &["pmvault", "txt"])
                            .pick_file()
                    {
                        self.select_file(path, ctx);
                    }
                }

                if wide_nav {
                    let title_rect = egui::Rect::from_center_size(
                        bar.center(),
                        Vec2::new(190.0, bar.height()),
                    );
                    let mut title = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(title_rect)
                            .layout(Layout::top_down(Align::Center)),
                    );
                    title.add_space(1.0);
                    theme::eyebrow(&mut title, &t(lang, "Kitten Vault"), palette.text);
                    if let Some(workspace) = &self.workspace {
                        if workspace.vault.is_read_only() {
                            theme::badge(&mut title, &t(lang, "LECTURE SEULE"), palette.orange);
                        } else {
                            theme::badge(&mut title, workspace.vault.profile(), palette.mint);
                        }
                    } else {
                        theme::badge(&mut title, &t(lang, "COFFRE LOCAL"), palette.dim);
                    }
                }

                let ctrl_layout = if rtl {
                    Layout::left_to_right(Align::Center)
                } else {
                    Layout::right_to_left(Align::Center)
                };
                let mut right = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(ctrl_rect)
                        .layout(ctrl_layout),
                );
                right.set_clip_rect(right.clip_rect().intersect(ctrl_rect));
                // Language picker.
                let automatic = format!(
                    "{} ({})",
                    t(lang, "Automatique"),
                    i18n::language_name(kitten_vault::detect_language())
                );
                let selected = if self.settings.language == "auto" {
                    automatic.clone()
                } else {
                    i18n::language_name(&self.settings.language).to_owned()
                };
                let previous = self.settings.language.clone();
                let language_full = selected.clone();
                let language_width = if wide_nav { 118.0 } else { 110.0 };
                fixed_width(&mut right, language_width, |ui| {
                    egui::ComboBox::from_id_salt("language-select")
                        .selected_text(RichText::new(selected).font(theme::semibold(12.0)))
                        .width(language_width)
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.settings.language,
                                "auto".into(),
                                automatic.clone(),
                            );
                            for (code, name) in LANGUAGES {
                                ui.selectable_value(
                                    &mut self.settings.language,
                                    code.to_owned(),
                                    name,
                                );
                            }
                        })
                })
                .response
                .on_hover_text(language_full);
                if self.settings.language != previous {
                    self.save_settings_quiet(ctx);
                }
                // Theme toggle.
                let dark = self.settings.resolved_dark(system_dark(ctx));
                let theme_tip = if dark {
                    t(lang, "Thème clair")
                } else {
                    t(lang, "Thème sombre")
                };
                let theme_label = if wide_nav {
                    theme_tip.clone()
                } else {
                    String::new()
                };
                let theme_response =
                    theme::nav_link_icon(&mut right, Icon::Palette, &theme_label, false);
                if theme_response.on_hover_text(theme_tip).clicked() {
                    self.toggle_theme(ctx);
                }
                if self.workspace.is_some() {
                    if theme::pill_button(&mut right, &t(lang, "Verrouiller"), true).clicked() {
                        action = Some(WorkspaceAction::Lock);
                    }
                }
            });

        if let Some((message, error)) = &self.status {
            let translated = t(lang, message);
            egui::TopBottomPanel::bottom("status")
                .frame(
                    Frame::new()
                        .fill(Color32::TRANSPARENT)
                        .inner_margin(Margin::symmetric(22, 7)),
                )
                .show_separator_line(false)
                .show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let color = if *error { palette.error } else { palette.mint };
                        ui.label(RichText::new("●").color(color).size(8.0));
                        ui.label(
                            RichText::new(translated)
                                .font(theme::semibold(11.5))
                                .color(palette.muted),
                        );
                    });
                });
        }

        let mut profiles_window = false;
        let mut import_window = false;
        let mut sidebar_width: Option<u64> = None;
        if let Some(workspace) = &mut self.workspace {
            let page_margin = if compact { 8 } else { 14 };
            match workspace.screen {
                Screen::Settings => {
                    egui::CentralPanel::default()
                        .frame(
                            Frame::new()
                                .fill(Color32::TRANSPARENT)
                                .inner_margin(Margin::symmetric(page_margin, 8)),
                        )
                        .show(ctx, |ui| {
                            ScrollArea::vertical().show(ui, |ui| {
                                let settings_action = settings_screen(
                                    ui,
                                    lang,
                                    &mut self.draft,
                                    self.settings.warning(),
                                    &mut self.shortcuts,
                                    &mut self.options_draft,
                                    self.hello_available,
                                );
                                action = action.take().or(settings_action);
                            });
                        });
                }
                Screen::Backups => {
                    let mut backups = workspace.vault.list_backups();
                    if workspace.backup_oldest_first {
                        backups.reverse();
                    }
                    let read_only = workspace.vault.is_read_only();
                    egui::CentralPanel::default()
                        .frame(
                            Frame::new()
                                .fill(Color32::TRANSPARENT)
                                .inner_margin(Margin::symmetric(page_margin, 8)),
                        )
                        .show(ctx, |ui| {
                            ScrollArea::vertical().show(ui, |ui| {
                                let backups_action = backups_screen(
                                    ui,
                                    lang,
                                    &mut backups,
                                    read_only,
                                    &mut workspace.backup_oldest_first,
                                    &mut workspace.restore_backup_profiles,
                                );
                                action = action.take().or(backups_action);
                            });
                        });
                }
                Screen::Documents => {
                    if workspace.edit.is_some() {
                        egui::CentralPanel::default()
                            .frame(
                                Frame::new()
                                    .fill(Color32::TRANSPARENT)
                                    .inner_margin(Margin::symmetric(page_margin, 8)),
                            )
                            .show(ctx, |ui| {
                                theme::themed_card(ui, |ui| {
                                    ScrollArea::vertical().show(ui, |ui| {
                                        let editor_action = editor(
                                            ui,
                                            lang,
                                            workspace.edit.as_mut().expect("open editor"),
                                            &mut workspace.custom_fields,
                                            &mut workspace.spell_results,
                                            &mut workspace.spell_french,
                                        );
                                        action = action.take().or(editor_action);
                                    });
                                });
                            });
                    } else if compact {
                        egui::CentralPanel::default()
                            .frame(
                                Frame::new()
                                    .fill(Color32::TRANSPARENT)
                                    .inner_margin(Margin::symmetric(8, 8)),
                            )
                            .show(ctx, |ui| {
                                theme::themed_card(ui, |ui| {
                                    if workspace.report {
                                        let report_action = report(ui, lang, workspace);
                                        action = action.take().or(report_action);
                                    } else if workspace.selection.is_some() {
                                        let back_icon = if rtl {
                                            Icon::ChevronRight
                                        } else {
                                            Icon::ChevronLeft
                                        };
                                        if theme::nav_link_icon(
                                            ui,
                                            back_icon,
                                            &t(lang, "Retour"),
                                            false,
                                        )
                                        .clicked()
                                        {
                                            workspace.selection = None;
                                            workspace.reveal_until = None;
                                            workspace.reveal_pending = false;
                                        }
                                        let detail_action = detail(ui, lang, workspace);
                                        action = action.take().or(detail_action);
                                    } else {
                                        let list_action = documents(ui, lang, workspace, true);
                                        action = action.take().or(list_action);
                                    }
                                });
                            });
                    } else {
                        let panel = if rtl {
                            egui::SidePanel::right("documents")
                        } else {
                            egui::SidePanel::left("documents")
                        };
                        let response = panel
                            .frame(
                                Frame::new()
                                    .fill(Color32::TRANSPARENT)
                                    .inner_margin(Margin::symmetric(14, 8)),
                            )
                            .resizable(true)
                            .width_range(180.0..=360.0)
                            .default_width(self.settings.sidebar_width as f32)
                            .show(ctx, |ui| {
                                theme::themed_card(ui, |ui| {
                                    let list_action = documents(ui, lang, workspace, false);
                                    action = action.take().or(list_action);
                                });
                            });
                        let width = response.response.rect.width().round() as u64;
                        if (180..=360).contains(&width) && width != self.settings.sidebar_width {
                            self.settings.sidebar_width = width;
                            sidebar_width = Some(width);
                        }
                        egui::CentralPanel::default()
                            .frame(
                                Frame::new()
                                    .fill(Color32::TRANSPARENT)
                                    .inner_margin(Margin::symmetric(4, 8)),
                            )
                            .show(ctx, |ui| {
                                theme::themed_card(ui, |ui| {
                                    if workspace.report {
                                        let report_action = report(ui, lang, workspace);
                                        action = action.take().or(report_action);
                                    } else {
                                        let detail_action = detail(ui, lang, workspace);
                                        action = action.take().or(detail_action);
                                    }
                                });
                            });
                    }
                }
            }
            profiles_window = workspace.profiles.is_some();
            import_window = workspace.import.is_some();
        } else {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(Color32::TRANSPARENT))
                .show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        let gate_action = self.gate(ctx, ui);
                        action = action.take().or(gate_action);
                    });
                });
        }

        if let Some(width) = sidebar_width {
            self.sidebar_dirty = true;
            self.draft.sidebar_width = width;
        }
        if self.sidebar_dirty && !ctx.input(|input| input.pointer.primary_down()) {
            self.sidebar_dirty = false;
            if let Err(error) = self.settings.save(&self.settings_path) {
                self.status = Some((error, true));
            }
        }

        // Dropping files onto an open account adds them as attachments.
        if let Some(workspace) = &mut self.workspace {
            if workspace.screen == Screen::Documents
                && !self.palette_open
                && !workspace.modal_open()
                && workspace.edit.is_none()
                && !workspace.report
                && workspace.tab != Tab::Trash
                && !workspace.vault.is_read_only()
                && let Some(id) = workspace.selection.clone()
            {
                let dropped: Vec<PathBuf> = ctx.input(|input| {
                    input
                        .raw
                        .dropped_files
                        .iter()
                        .filter_map(|file| file.path.clone())
                        .collect()
                });
                if !dropped.is_empty() {
                    let mut added = 0usize;
                    let mut failure = None;
                    for path in dropped {
                        if !path.is_file() {
                            continue;
                        }
                        match workspace.vault.add_attachment(&id, &path) {
                            Ok(()) => added += 1,
                            Err(error) => {
                                failure = Some(error);
                                break;
                            }
                        }
                    }
                    if added > 0 {
                        workspace.previews.clear();
                        self.status = Some((
                            tf(
                                lang,
                                "{} pièce(s) jointe(s) ajoutée(s).",
                                &[&added.to_string()],
                            ),
                            false,
                        ));
                        audit::log(
                            workspace.vault.path(),
                            "attachment_drop",
                            &format!("ajoutées={added}"),
                        );
                    }
                    if let Some(error) = failure {
                        self.status = Some((error.to_string(), true));
                    }
                }
            }
        }

        if let Some(workspace) = &mut self.workspace {
            if profiles_window {
                let mut profile_action = None;
                dialog(ctx, "profiles-dialog", 470.0, |ui| {
                    if let Some(profiles) = &mut workspace.profiles {
                        profile_action = profiles.show(ui, lang);
                    }
                });
                action = action.take().or(profile_action);
            }
            if import_window {
                let mut import_action = None;
                dialog(ctx, "import-dialog", 620.0, |ui| {
                    if let Some(import) = &mut workspace.import {
                        import_action = import.show(ui, workspace.vault.entries(), lang);
                    }
                });
                action = action.take().or(import_action);
            }
            if workspace.confirm.is_some() {
                let mut confirm_action = None;
                dialog(ctx, "confirm-dialog", 420.0, |ui| {
                    if let Some(confirm) = &workspace.confirm {
                        let (title, message) = match confirm {
                            ConfirmAction::Delete(_, name) => (
                                t(lang, "Supprimer définitivement"),
                                tf(
                                    lang,
                                    "Supprimer définitivement « {} » ? Cette action est irréversible.",
                                    &[name],
                                ),
                            ),
                            ConfirmAction::EmptyTrash => (
                                t(lang, "Vider la corbeille"),
                                t(lang, "Vider la corbeille ? Cette action est irréversible."),
                            ),
                            ConfirmAction::RestoreBackup(_, name, profile, _) => (
                                t(lang, "Restaurer la sauvegarde"),
                                if profile.is_empty() {
                                    tf(
                                        lang,
                                        "Restaurer la sauvegarde « {} » ? Le coffre sera verrouillé.",
                                        &[name],
                                    )
                                } else {
                                    tf(
                                        lang,
                                        "Restaurer la sauvegarde « {} » ? Le coffre sera verrouillé. Profil rouvert : {}.",
                                        &[name, profile],
                                    )
                                },
                            ),
                            ConfirmAction::ExportCsv => (
                                t(lang, "Exporter les comptes en CSV"),
                                t(
                                    lang,
                                    "Le fichier CSV contient les mots de passe en clair. Gardez-le dans un endroit sûr.",
                                ),
                            ),
                        };
                        theme::eyebrow(ui, &title, palette.orange);
                        ui.label(
                            RichText::new(&title)
                                .font(theme::bold(20.0))
                                .color(palette.text),
                        );
                        ui.add_space(6.0);
                        ui.label(RichText::new(message).color(palette.muted));
                        if let Some(ConfirmAction::RestoreBackup(_, _, _, comparison)) =
                            &workspace.confirm
                        {
                            ui.add_space(8.0);
                            match comparison {
                                Ok(comparison) => {
                                    let current = workspace.vault.entries().len();
                                    ui.label(
                                        RichText::new(tf(
                                            lang,
                                            "Avant restauration : {} document(s) actuel(s), {} ajouté(s), {} retiré(s), {} modifié(s).",
                                            &[
                                                &current.to_string(),
                                                &comparison.added.len().to_string(),
                                                &comparison.removed.len().to_string(),
                                                &comparison.changed.len().to_string(),
                                            ],
                                        ))
                                        .font(theme::semibold(11.5))
                                        .color(palette.text),
                                    );
                                    for (label, list) in [
                                        ("Ajoutés : {}", &comparison.added),
                                        ("Retirés : {}", &comparison.removed),
                                        ("Modifiés : {}", &comparison.changed),
                                    ] {
                                        if !list.is_empty() {
                                            ui.label(
                                                RichText::new(tf(
                                                    lang,
                                                    label,
                                                    &[&truncate_chars(&list.join(", "), 160)],
                                                ))
                                                .font(theme::semibold(11.0))
                                                .color(palette.muted),
                                            );
                                        }
                                    }
                                    ui.label(
                                        RichText::new(tf(
                                            lang,
                                            "{} document(s) inchangé(s).",
                                            &[&comparison.unchanged.to_string()],
                                        ))
                                        .font(theme::semibold(11.0))
                                        .color(palette.dim),
                                    );
                                }
                                Err(_) => {
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Comparaison impossible : le mot de passe maître diffère ou le profil est absent.",
                                        ))
                                        .font(theme::semibold(11.0))
                                        .color(palette.orange),
                                    );
                                }
                            }
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if theme::pill_button(ui, &t(lang, "Confirmer"), true).clicked() {
                                confirm_action = Some(WorkspaceAction::Confirm);
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                confirm_action = Some(WorkspaceAction::CancelConfirm);
                            }
                        });
                    }
                });
                action = action.take().or(confirm_action);
            }
            if workspace.close_confirm {
                let mut close_action = None;
                dialog(ctx, "close-dialog", 430.0, |ui| {
                    theme::eyebrow(
                        ui,
                        &t(lang, "Modifications non enregistrées"),
                        palette.orange,
                    );
                    ui.label(
                        RichText::new(t(lang, "Fermer sans enregistrer ?"))
                            .font(theme::bold(20.0))
                            .color(palette.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t(
                            lang,
                            "Un document en cours d'édition n'a pas été enregistré. Fermer la fenêtre va perdre ces modifications.",
                        ))
                        .color(palette.muted),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if theme::pill_button(ui, &t(lang, "Fermer sans enregistrer"), true)
                            .clicked()
                        {
                            close_action = Some(WorkspaceAction::ConfirmClose);
                        }
                        if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                            close_action = Some(WorkspaceAction::CancelClose);
                        }
                    });
                });
                action = action.take().or(close_action);
            }
            if workspace.generator.is_some() {
                let mut close = false;
                let mut use_value: Option<String> = None;
                let mut copy_value: Option<String> = None;
                dialog(ctx, "generator-dialog", 520.0, |ui| {
                    if let Some(form) = &mut workspace.generator {
                        theme::eyebrow(ui, &t(lang, "GÉNÉRATEUR"), palette.accent_bright);
                        ui.label(
                            RichText::new(t(lang, "Générateur de secrets"))
                                .font(theme::bold(20.0))
                                .color(palette.text),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "{} : {} {}",
                                t(lang, "Longueur"),
                                form.length,
                                t(lang, "caractères")
                            ))
                            .color(palette.muted),
                        );
                        ui.add(egui::Slider::new(&mut form.length, 16..=64));
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut form.digits, t(lang, "Chiffres"));
                            ui.checkbox(&mut form.symbols, t(lang, "Symboles"));
                            if theme::pill_button(ui, &t(lang, "Générer un mot de passe"), true)
                                .clicked()
                                && let Ok(password) = generate_password_with(&PasswordOptions {
                                    length: form.length,
                                    digits: form.digits,
                                    symbols: form.symbols,
                                })
                            {
                                form.remember(&password);
                            }
                        });
                        ui.add_space(8.0);
                        let wordlist = if form.french {
                            Wordlist::French
                        } else {
                            Wordlist::English
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} : {} {}",
                                    t(lang, "Mots"),
                                    form.words,
                                    t(lang, "mots")
                                ))
                                .color(palette.muted),
                            );
                            ui.add(egui::Slider::new(&mut form.words, 3..=12));
                            ui.selectable_value(&mut form.french, true, t(lang, "Français"));
                            ui.selectable_value(&mut form.french, false, t(lang, "Anglais"));
                            if theme::pill_button(
                                ui,
                                &t(lang, "Générer une phrase de passe"),
                                false,
                            )
                            .clicked()
                                && let Ok(password) = generate_passphrase(form.words, wordlist)
                            {
                                form.remember(&password);
                            }
                        });
                        ui.label(
                            RichText::new(tf(
                                lang,
                                "Entropie estimée : ~{} bits",
                                &[&format!("{:.1}", passphrase_entropy(form.words, wordlist))],
                            ))
                            .font(theme::semibold(11.0))
                            .color(palette.dim),
                        );
                        if let Some(result) = &form.result {
                            ui.add_space(8.0);
                            Frame::new()
                                .fill(palette.canvas)
                                .corner_radius(CornerRadius::same(12))
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(result.as_str())
                                            .monospace()
                                            .color(palette.text),
                                    );
                                });
                            ui.horizontal_wrapped(|ui| {
                                if theme::pill_button(ui, &t(lang, "Utiliser ce secret"), true)
                                    .clicked()
                                {
                                    use_value = Some(result.as_str().to_owned());
                                    close = true;
                                }
                                if theme::nav_link(ui, &t(lang, "Copier"), false).clicked() {
                                    copy_value = Some(result.as_str().to_owned());
                                }
                            });
                        }
                        if !form.history.is_empty() {
                            ui.add_space(8.0);
                            section(ui, lang, "Historique temporaire");
                            ui.label(
                                RichText::new(t(lang, "Les secrets générés restent en mémoire seulement et disparaissent au verrouillage."))
                                    .font(theme::semibold(10.5))
                                    .color(palette.dim),
                            );
                            for item in &form.history {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new(truncate_chars(item.as_str(), 46))
                                            .monospace()
                                            .color(palette.muted),
                                    );
                                    if theme::nav_link(ui, &t(lang, "Utiliser"), false).clicked() {
                                        use_value = Some(item.as_str().to_owned());
                                        close = true;
                                    }
                                    if theme::nav_link(ui, &t(lang, "Copier"), false).clicked() {
                                        copy_value = Some(item.as_str().to_owned());
                                    }
                                });
                            }
                            if theme::nav_link(ui, &t(lang, "Effacer l’historique"), false)
                                .clicked()
                            {
                                form.history.clear();
                                form.result = None;
                            }
                        }
                        ui.add_space(10.0);
                        if theme::pill_button(ui, &t(lang, "Fermer"), false).clicked() {
                            close = true;
                        }
                    }
                });
                if let Some(value) = use_value {
                    if let Some(document) = workspace.edit.as_mut() {
                        document.password.zeroize();
                        document.password = value;
                    }
                    workspace.generator = None;
                } else if let Some(value) = copy_value {
                    action = Some(WorkspaceAction::Copy(Zeroizing::new(value)));
                } else if close {
                    workspace.generator = None;
                }
            }
            if workspace.merge_picker {
                let primary = workspace
                    .selection
                    .as_ref()
                    .and_then(|id| workspace.vault.entries().iter().find(|item| item.id == *id))
                    .cloned();
                if let Some(primary) = primary {
                    let others: Vec<(String, String, String)> = workspace
                        .vault
                        .entries()
                        .iter()
                        .filter(|item| item.id != primary.id)
                        .map(|item| (item.id.clone(), item.site.clone(), item.username.clone()))
                        .collect();
                    let mut merge_action = None;
                    let mut close = false;
                    dialog(ctx, "merge-dialog", 460.0, |ui| {
                        theme::eyebrow(ui, &t(lang, "Fusionner"), palette.accent_bright);
                        ui.label(
                            RichText::new(tf(lang, "Fusionner « {} » avec :", &[&primary.site]))
                                .font(theme::bold(18.0))
                                .color(palette.text),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Les champs vides sont complétés et le doublon part à la corbeille.",
                            ))
                            .color(palette.muted),
                        );
                        ui.add_space(8.0);
                        ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            if others.is_empty() {
                                ui.label(
                                    RichText::new(t(lang, "Aucun autre document"))
                                        .color(palette.dim),
                                );
                            }
                            for (id, site, username) in &others {
                                let label = if username.is_empty() {
                                    site.clone()
                                } else {
                                    format!("{site} · {username}")
                                };
                                if theme::row_widget(ui, &label, false, palette.accent).clicked() {
                                    merge_action = Some(WorkspaceAction::Merge(
                                        primary.id.clone(),
                                        id.clone(),
                                    ));
                                    close = true;
                                }
                            }
                        });
                        ui.add_space(8.0);
                        if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                            close = true;
                        }
                    });
                    if close {
                        workspace.merge_picker = false;
                    }
                    action = action.take().or(merge_action);
                } else {
                    workspace.merge_picker = false;
                }
            }
            if workspace.rename_open {
                let mut labels: BTreeSet<String> = BTreeSet::new();
                for document in workspace
                    .vault
                    .entries()
                    .iter()
                    .chain(workspace.vault.trash())
                {
                    match workspace.rename_field {
                        LabelField::Category => {
                            if !document.category.trim().is_empty() {
                                labels.insert(document.category.clone());
                            }
                        }
                        LabelField::Tag => {
                            for tag in &document.tags {
                                if !tag.trim().is_empty() {
                                    labels.insert(tag.clone());
                                }
                            }
                        }
                    }
                }
                if workspace.rename_old.is_empty() {
                    workspace.rename_old = labels.iter().next().cloned().unwrap_or_default();
                }
                let mut rename_action = None;
                let mut close = false;
                dialog(ctx, "rename-dialog", 480.0, |ui| {
                    theme::eyebrow(ui, &t(lang, "Renommer"), palette.accent_bright);
                    ui.label(
                        RichText::new(t(lang, "Renommer une catégorie ou une étiquette"))
                            .font(theme::bold(19.0))
                            .color(palette.text),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if theme::nav_link(
                            ui,
                            &t(lang, "Catégorie"),
                            workspace.rename_field == LabelField::Category,
                        )
                        .clicked()
                        {
                            workspace.rename_field = LabelField::Category;
                            workspace.rename_old.clear();
                        }
                        if theme::nav_link(
                            ui,
                            &t(lang, "Étiquette"),
                            workspace.rename_field == LabelField::Tag,
                        )
                        .clicked()
                        {
                            workspace.rename_field = LabelField::Tag;
                            workspace.rename_old.clear();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t(lang, "Libellé actuel"))
                            .font(theme::semibold(12.0))
                            .color(palette.muted),
                    );
                    egui::ComboBox::from_id_salt("rename-old")
                        .width(360.0)
                        .selected_text(if workspace.rename_old.is_empty() {
                            t(lang, "Aucun")
                        } else {
                            workspace.rename_old.clone()
                        })
                        .show_ui(ui, |ui| {
                            for label in &labels {
                                ui.selectable_value(
                                    &mut workspace.rename_old,
                                    label.clone(),
                                    label,
                                );
                            }
                        });
                    ui.add_space(6.0);
                    field(
                        ui,
                        &t(lang, "Nouveau libellé"),
                        &mut workspace.rename_new,
                        false,
                    );
                    ui.add_space(10.0);
                    let ready =
                        !workspace.rename_old.is_empty() && !workspace.rename_new.trim().is_empty();
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(ready, egui::Button::new(t(lang, "Renommer")))
                            .clicked()
                        {
                            rename_action = Some(WorkspaceAction::RenameLabel(
                                workspace.rename_field,
                                workspace.rename_old.clone(),
                                workspace.rename_new.clone(),
                            ));
                        }
                        if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                            close = true;
                        }
                    });
                });
                if close {
                    workspace.rename_open = false;
                }
                action = action.take().or(rename_action);
            }
            if let Some(revision_id) = workspace.history_preview.clone() {
                let revision = workspace
                    .vault
                    .history()
                    .iter()
                    .find(|item| item.id == revision_id)
                    .cloned();
                if let Some(revision) = revision {
                    let current = workspace
                        .vault
                        .entries()
                        .iter()
                        .find(|item| item.id == revision.entry_id);
                    let changes: Vec<String> = match current {
                        Some(current) => changed_fields(&revision.entry, current)
                            .into_iter()
                            .map(|label| t(lang, label))
                            .collect(),
                        None => Vec::new(),
                    };
                    let mut preview_action = None;
                    let mut close = false;
                    dialog(ctx, "history-preview", 520.0, |ui| {
                        theme::eyebrow(ui, &t(lang, "APERÇU"), palette.accent_bright);
                        ui.label(
                            RichText::new(&revision.entry.site)
                                .font(theme::bold(20.0))
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                revision.timestamp,
                                t(lang, history_label(&revision.action))
                            ))
                            .font(theme::semibold(11.0))
                            .color(palette.dim),
                        );
                        ui.add_space(8.0);
                        ui.label(format!(
                            "{} : {}",
                            t(lang, "Type"),
                            t(
                                lang,
                                if revision.entry.kind == Kind::Note {
                                    "Note sécurisée"
                                } else {
                                    "Compte"
                                }
                            )
                        ));
                        ui.label(format!(
                            "{} : {}",
                            t(lang, "Catégorie"),
                            revision.entry.category
                        ));
                        if !revision.entry.tags.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for tag in &revision.entry.tags {
                                    theme::badge(ui, tag, theme::tag_color(tag));
                                }
                            });
                        }
                        if !revision.entry.username.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} : {}",
                                    t(lang, "Identifiant"),
                                    revision.entry.username
                                ))
                                .color(palette.muted),
                            );
                        }
                        if !revision.entry.url.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{} : {}",
                                    t(lang, "Adresse web"),
                                    revision.entry.url
                                ))
                                .color(palette.muted),
                            );
                        }
                        if revision.entry.kind == Kind::Account {
                            ui.label(
                                RichText::new(format!(
                                    "{} : {}",
                                    t(lang, "Mot de passe"),
                                    if revision.entry.password.is_empty() {
                                        "—"
                                    } else {
                                        "••••••••"
                                    }
                                ))
                                .color(palette.muted),
                            );
                        }
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Champs modifiés par rapport à la version actuelle",
                            ))
                            .font(theme::semibold(12.0))
                            .color(palette.muted),
                        );
                        if changes.is_empty() {
                            ui.label(
                                RichText::new(t(lang, "Aucune modification")).color(palette.dim),
                            );
                        } else {
                            ui.label(RichText::new(changes.join(" · ")).color(palette.mint));
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if !workspace.vault.is_read_only()
                                && workspace.tab != Tab::Trash
                                && theme::pill_button(ui, &t(lang, "Restaurer cette version"), true)
                                    .clicked()
                            {
                                preview_action =
                                    Some(WorkspaceAction::Revision(revision.id.clone()));
                                close = true;
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                close = true;
                            }
                        });
                    });
                    if close {
                        workspace.history_preview = None;
                    }
                    action = action.take().or(preview_action);
                } else {
                    workspace.history_preview = None;
                }
            }
            if workspace.export_doc.is_some() {
                let mut export_action = None;
                let mut close = false;
                dialog(ctx, "export-document", 460.0, |ui| {
                    if let Some(form) = &mut workspace.export_doc {
                        theme::eyebrow(ui, &t(lang, "EXPORTER"), palette.accent_bright);
                        ui.label(
                            RichText::new(t(lang, "Exporter le document"))
                                .font(theme::bold(19.0))
                                .color(palette.text),
                        );
                        ui.add_space(8.0);
                        ui.checkbox(&mut form.markdown, t(lang, "Format Markdown (sinon JSON)"));
                        ui.checkbox(
                            &mut form.include_secrets,
                            t(
                                lang,
                                "Inclure les secrets (mot de passe, notes, TOTP, champs personnalisés)",
                            ),
                        );
                        ui.label(
                            RichText::new(t(
                                lang,
                                "Sans cette option, les secrets ne sont pas écrits dans le fichier.",
                            ))
                            .font(theme::semibold(11.0))
                            .color(palette.dim),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if theme::pill_button(ui, &t(lang, "Exporter…"), true).clicked() {
                                export_action = Some(WorkspaceAction::ExportDocument(
                                    form.doc_id.clone(),
                                    form.markdown,
                                    form.include_secrets,
                                ));
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                close = true;
                            }
                        });
                    }
                });
                if close {
                    workspace.export_doc = None;
                }
                action = action.take().or(export_action);
            }
            if workspace.export_vault.is_some() {
                let mut export_action = None;
                let mut close = false;
                dialog(ctx, "export-vault", 480.0, |ui| {
                    if let Some(form) = &mut workspace.export_vault {
                        theme::eyebrow(ui, &t(lang, "EXPORTER"), palette.accent_bright);
                        ui.label(
                            RichText::new(t(lang, "Copie chiffrée avec un mot de passe distinct"))
                                .font(theme::bold(18.0))
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(form.destination.display().to_string())
                                .font(theme::semibold(11.0))
                                .color(palette.dim),
                        );
                        ui.add_space(8.0);
                        field(
                            ui,
                            &t(lang, "Nouveau mot de passe de la copie"),
                            &mut form.password,
                            true,
                        );
                        field(ui, &t(lang, "Confirmation"), &mut form.confirmation, true);
                        if form.password != form.confirmation {
                            ui.label(
                                RichText::new(t(lang, "Les mots de passe diffèrent."))
                                    .color(palette.orange),
                            );
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if theme::pill_button(ui, &t(lang, "Exporter la copie chiffrée"), true)
                                .clicked()
                            {
                                export_action = Some(WorkspaceAction::ExportEncryptedVault);
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                close = true;
                            }
                        });
                    }
                });
                if close {
                    workspace.export_vault = None;
                }
                action = action.take().or(export_action);
            }
            if workspace.backup_test.is_some() {
                let mut backup_test_action = None;
                dialog(ctx, "backup-test-dialog", 430.0, |ui| {
                    if let Some(form) = &mut workspace.backup_test {
                        theme::eyebrow(ui, &t(lang, "Sauvegardes"), palette.accent_bright);
                        ui.label(
                            RichText::new(t(lang, "Tester la restauration"))
                                .font(theme::bold(20.0))
                                .color(palette.text),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{} : {}", t(lang, "Profil"), form.profile))
                                .font(theme::semibold(11.5))
                                .color(palette.muted),
                        );
                        ui.add_space(8.0);
                        field(ui, &t(lang, "Mot de passe"), &mut form.password, true);
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if theme::pill_button(ui, &t(lang, "Confirmer"), true).clicked() {
                                backup_test_action = Some(WorkspaceAction::SubmitBackupTest);
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                backup_test_action = Some(WorkspaceAction::CancelBackupTest);
                            }
                        });
                    }
                });
                action = action.take().or(backup_test_action);
            }
            if workspace.conflict {
                let mut conflict_action = None;
                dialog(ctx, "conflict-dialog", 460.0, |ui| {
                    theme::eyebrow(ui, &t(lang, "CONFLIT"), palette.orange);
                    ui.label(
                        RichText::new(t(lang, "Le coffre a changé"))
                            .font(theme::bold(20.0))
                            .color(palette.text),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(t(
                            lang,
                            "Le coffre a été modifié par une autre instance. Rechargez-le avant de continuer.",
                        ))
                        .color(palette.muted),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if theme::pill_button(ui, &t(lang, "Recharger le coffre"), true).clicked() {
                            conflict_action = Some(WorkspaceAction::Reload);
                        }
                        if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                            conflict_action = Some(WorkspaceAction::CancelConflict);
                        }
                    });
                });
                action = action.take().or(conflict_action);
            }
        }

        if self.palette_open && self.workspace.is_some() {
            if let Some(palette_action) = self.command_palette(ctx) {
                action = Some(palette_action);
            }
        }

        if let Some(workspace) = &mut self.workspace
            && let Some(started) = workspace.opened_at
        {
            let total = 0.62_f32;
            let elapsed = started.elapsed().as_secs_f32();
            if elapsed >= total || !self.settings.animations {
                workspace.opened_at = None;
            } else {
                let t = (elapsed / total).clamp(0.0, 1.0);
                let eased = 1.0 - (1.0 - t).powi(3);
                let painter = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Foreground,
                    Id::new("unlock-animation"),
                ));
                let rect = ctx.content_rect();
                let bg = palette.background;
                let alpha = ((1.0 - eased) * 220.0).round() as u8;
                painter.rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), alpha),
                );
                let glow = palette.accent_bright;
                let ring_alpha = ((1.0 - eased) * 140.0).round() as u8;
                painter.circle_stroke(
                    rect.center(),
                    90.0 + eased * 120.0,
                    Stroke::new(
                        2.0_f32,
                        Color32::from_rgba_unmultiplied(glow.r(), glow.g(), glow.b(), ring_alpha),
                    ),
                );
                ctx.request_repaint();
            }
        }

        if let Some(action) = action {
            self.handle(ctx, action);
            ctx.request_repaint();
        }
        self.track_window(ctx);
        self.flush_window(false);
    }

    fn command_palette(&mut self, ctx: &Context) -> Option<WorkspaceAction> {
        let lang = self.language;
        let palette = self.palette;
        let commands = self.commands(lang);
        let query = self.palette_query.trim().to_lowercase();
        let filtered: Vec<(String, CommandKind)> = commands
            .into_iter()
            .filter(|(label, _)| query.is_empty() || label.to_lowercase().contains(&query))
            .collect();
        if filtered.is_empty() {
            self.palette_index = 0;
        } else if self.palette_index >= filtered.len() {
            self.palette_index = filtered.len() - 1;
        }
        let mut chosen: Option<CommandKind> = None;
        let mut close = false;
        dialog(ctx, "command-palette", 520.0, |ui| {
            theme::eyebrow(ui, &t(lang, "Palette de commandes"), palette.accent_bright);
            ui.add_space(4.0);
            let input_response = input(
                ui,
                &mut self.palette_query,
                &t(lang, "Rechercher une commande…"),
                false,
                470.0,
            );
            if self.palette_focus {
                input_response.request_focus();
                self.palette_focus = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !filtered.is_empty() {
                self.palette_index = (self.palette_index + 1) % filtered.len();
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !filtered.is_empty() {
                self.palette_index = (self.palette_index + filtered.len() - 1) % filtered.len();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some((_, kind)) = filtered.get(self.palette_index)
            {
                chosen = Some(*kind);
            }
            ui.add_space(6.0);
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if filtered.is_empty() {
                    ui.label(RichText::new(t(lang, "Aucune commande")).color(palette.dim));
                }
                for (index, (label, kind)) in filtered.iter().enumerate() {
                    let selected = index == self.palette_index;
                    let response = theme::row_widget(ui, label, selected, palette.accent_bright);
                    if response.clicked() {
                        chosen = Some(*kind);
                    }
                    if response.hovered() {
                        self.palette_index = index;
                    }
                }
            });
        });
        if close {
            self.palette_open = false;
            self.palette_query.clear();
        }
        if let Some(kind) = chosen {
            self.palette_open = false;
            self.palette_query.clear();
            return Some(match kind {
                CommandKind::Documents => WorkspaceAction::Show(Screen::Documents),
                CommandKind::Settings => WorkspaceAction::Show(Screen::Settings),
                CommandKind::Backups => WorkspaceAction::Show(Screen::Backups),
                CommandKind::NewAccount => WorkspaceAction::New(Kind::Account),
                CommandKind::NewNote => WorkspaceAction::New(Kind::Note),
                CommandKind::Import => WorkspaceAction::ReadCsv,
                CommandKind::Profiles => WorkspaceAction::Profiles,
                CommandKind::BackupNow => WorkspaceAction::BackupNow,
                CommandKind::Report => WorkspaceAction::ToggleReport,
                CommandKind::ToggleTheme => WorkspaceAction::ToggleTheme,
                CommandKind::Lock => WorkspaceAction::Lock,
            });
        }
        None
    }

    fn track_window(&mut self, ctx: &Context) {
        let info = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        let (Some(rect), false, false) = info else {
            return;
        };
        let state = WindowState {
            x: rect.min.x,
            y: rect.min.y,
            width: rect.width(),
            height: rect.height(),
        };
        if state.valid().is_none() {
            return;
        }
        let changed = self.window_saved.is_none_or(|saved| {
            (saved.x - state.x).abs() > 0.5
                || (saved.y - state.y).abs() > 0.5
                || (saved.width - state.width).abs() > 0.5
                || (saved.height - state.height).abs() > 0.5
        });
        if changed {
            self.window_pending = Some(state);
            self.window_dirty_at.get_or_insert_with(Instant::now);
        }
    }

    fn flush_window(&mut self, force: bool) {
        let Some(state) = self.window_pending else {
            return;
        };
        if !force
            && self
                .window_dirty_at
                .is_some_and(|at| at.elapsed() < WINDOW_SAVE_DELAY)
        {
            return;
        }
        if window_state::save(&self.window_path, state).is_ok() {
            self.window_saved = Some(state);
            self.window_pending = None;
            self.window_dirty_at = None;
        }
    }

    fn fit_window(&mut self, ctx: &Context) {
        if self.window_fitted {
            return;
        }
        let (monitor, outer, maximized) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.monitor_size,
                viewport.outer_rect,
                viewport.maximized.unwrap_or(false),
            )
        });
        let (Some(monitor), Some(outer)) = (monitor, outer) else {
            return;
        };
        if monitor.x < 200.0 || monitor.y < 200.0 {
            return;
        }
        self.window_fitted = true;
        if maximized {
            return;
        }
        let available = Vec2::new(monitor.x - 32.0, monitor.y - 80.0);
        let mut size = outer.size();
        if size.x > available.x || size.y > available.y {
            size = Vec2::new(
                size.x.min(available.x).max(320.0),
                size.y.min(available.y).max(240.0),
            );
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        let mut position = outer.min;
        let mut moved = false;
        if position.x < 0.0 {
            position.x = 8.0;
            moved = true;
        } else if position.x < monitor.x && position.x + size.x > monitor.x {
            position.x = (monitor.x - size.x - 8.0).max(8.0);
            moved = true;
        }
        if position.y < 0.0 {
            position.y = 8.0;
            moved = true;
        } else if position.y < monitor.y && position.y + size.y > monitor.y {
            position.y = (monitor.y - size.y - 24.0).max(8.0);
            moved = true;
        }
        if moved {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
        }
    }

    /// A frameless window loses the native resize border; the outer pixels act as grips.
    fn window_edges(&self, ctx: &Context) {
        use egui::viewport::ResizeDirection;
        if ctx.input(|input| input.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(pos) = ctx.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let screen = ctx.content_rect();
        const GRIP: f32 = 6.0;
        let west = pos.x <= screen.left() + GRIP;
        let east = pos.x >= screen.right() - GRIP;
        let north = pos.y <= screen.top() + GRIP;
        let south = pos.y >= screen.bottom() - GRIP;
        let (direction, cursor) = match (north, south, west, east) {
            (true, _, true, _) => (
                ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNorthWest,
            ),
            (true, _, _, true) => (
                ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNorthEast,
            ),
            (_, true, true, _) => (
                ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeSouthWest,
            ),
            (_, true, _, true) => (
                ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeSouthEast,
            ),
            (true, _, _, _) => (ResizeDirection::North, egui::CursorIcon::ResizeNorth),
            (_, true, _, _) => (ResizeDirection::South, egui::CursorIcon::ResizeSouth),
            (_, _, true, _) => (ResizeDirection::West, egui::CursorIcon::ResizeWest),
            (_, _, _, true) => (ResizeDirection::East, egui::CursorIcon::ResizeEast),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|input| input.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }

    fn gate(&mut self, ctx: &Context, ui: &mut Ui) -> Option<WorkspaceAction> {
        let lang = self.language;
        let palette = self.palette;
        let mut new_file = None;
        let mut open_file = None;
        ui.add_space(36.0);
        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            let gate_eyebrow = t(
                lang,
                match (self.locked.version, self.locked.migration.is_some()) {
                    (_, true) => "CONVERSION V7",
                    (Some(_), false) => "COFFRE LOCAL",
                    (None, false) => "NOUVEAU COFFRE",
                },
            );
            Frame::new()
                .fill(palette.surface)
                .corner_radius(CornerRadius::same(24))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .inner_margin(Margin::same(30))
                .show(ui, |ui| {
                    let card_width = (ui.available_width() - 8.0).clamp(260.0, 420.0);
                    ui.set_width(card_width);
                    ui.vertical_centered(|ui| {
                        theme::eyebrow(ui, &gate_eyebrow, palette.accent_bright);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(t(
                                lang,
                                match (self.locked.version, self.locked.migration.is_some()) {
                                    (_, true) => "Convertir le coffre V7",
                                    (Some(_), false) => "Déverrouiller le coffre",
                                    (None, false) => "Créer un coffre",
                                },
                            ))
                            .font(theme::bold(26.0))
                            .color(palette.text),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                self.locked
                                    .path
                                    .file_name()
                                    .unwrap_or(self.locked.path.as_os_str())
                                    .to_string_lossy(),
                            )
                            .color(palette.dim)
                            .font(theme::semibold(12.0)),
                        )
                        .on_hover_text(self.locked.path.display().to_string());
                    });
                    ui.add_space(16.0);
                    if self.pending.is_some() {
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(t(lang, "Vérification en cours…"))
                                    .color(palette.muted),
                            );
                        });
                        return;
                    }
                    if let Some(retry) = self.locked.retry_at {
                        if retry > Instant::now() {
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(tf(
                                        lang,
                                        "Réessayez dans {} s",
                                        &[&(retry
                                            .saturating_duration_since(Instant::now())
                                            .as_secs()
                                            + 1)
                                        .to_string()],
                                    ))
                                    .color(palette.orange),
                                );
                            });
                            ctx.request_repaint_after(Duration::from_secs(1));
                            return;
                        }
                        self.locked.clear_failures();
                    }
                    if self.locked.migration.is_some() {
                        let mut passwords = self.locked.migration.take().expect("migration active");
                        ui.label(
                            RichText::new(t(lang, "Saisissez le mot de passe de chaque profil."))
                                .color(palette.muted),
                        );
                        ui.add_space(6.0);
                        for (name, password) in passwords.iter_mut() {
                            field(ui, name.as_str(), password, true);
                        }
                        ui.add_space(10.0);
                        let ready = passwords.values().all(|value| !value.is_empty());
                        let mut destination = None;
                        let mut cancelled = false;
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    ready,
                                    egui::Button::new(t(lang, "Enregistrer un nouveau coffre V8")),
                                )
                                .clicked()
                            {
                                destination = save_dialog("kitten-v8.pmvault");
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                cancelled = true;
                            }
                        });
                        if let Some(destination) = destination {
                            let path = self.locked.path.clone();
                            self.run(ctx, move || {
                                migrate_v7(VaultFile::read(path)?, &destination, &passwords)?;
                                Ok(JobResult::Migrated(destination))
                            });
                        } else if cancelled {
                            ctx.memory_mut(|memory| memory.data.clear());
                        } else {
                            self.locked.migration = Some(passwords);
                        }
                        return;
                    }
                    let exists = self.locked.version.is_some();
                    if exists {
                        ui.label(
                            RichText::new(t(lang, "Profil"))
                                .font(theme::semibold(12.0))
                                .color(palette.muted),
                        );
                        egui::ComboBox::from_id_salt("profile")
                            .width(card_width.min(360.0))
                            .wrap_mode(egui::TextWrapMode::Truncate)
                            .selected_text(&self.locked.selected)
                            .show_ui(ui, |ui| {
                                for name in &self.locked.names {
                                    ui.selectable_value(
                                        &mut self.locked.selected,
                                        name.clone(),
                                        name,
                                    );
                                }
                            });
                    } else {
                        input(
                            ui,
                            &mut self.locked.selected,
                            &t(lang, "Nom du profil"),
                            false,
                            360.0,
                        );
                    }
                    ui.add_space(6.0);
                    let pw_label = t(lang, "Mot de passe maître");
                    let pw_response = field(ui, &pw_label, &mut self.locked.password, true);
                    if !exists {
                        let confirm = t(lang, "Confirmer le mot de passe");
                        field(ui, &confirm, &mut self.locked.confirmation, true);
                    } else if self.locked.version == Some(7) {
                        ui.label(
                            RichText::new(t(lang, "Format 7 · Lecture seule"))
                                .color(palette.orange),
                        );
                    } else {
                        ui.checkbox(
                            &mut self.locked.read_only,
                            t(lang, "Ouvrir en lecture seule"),
                        );
                    }
                    if self.locked.failures > 0 {
                        ui.label(
                            RichText::new(tf(
                                lang,
                                "Tentatives échouées : {}/5",
                                &[&self.locked.failures.min(5).to_string()],
                            ))
                            .font(theme::semibold(11.5))
                            .color(palette.orange),
                        );
                        ctx.request_repaint_after(Duration::from_secs(1));
                    }
                    ui.add_space(12.0);
                    let can_submit =
                        !self.locked.selected.trim().is_empty() && !self.locked.password.is_empty();
                    let label = if exists {
                        t(lang, "Déverrouiller")
                    } else {
                        t(lang, "Créer le coffre V8")
                    };
                    let mut submit = ui
                        .add_enabled(can_submit, egui::Button::new(&label))
                        .clicked();
                    if !submit
                        && can_submit
                        && pw_response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        submit = true;
                    }
                    if submit && can_submit {
                        if !exists && self.locked.password != self.locked.confirmation {
                            self.status = Some(("Les mots de passe diffèrent.".into(), true));
                        } else {
                            let mut allowed = true;
                            if exists && self.options.hello_unlock && self.hello_available {
                                match hello::verify(&t(
                                    lang,
                                    "Confirmer l'ouverture de Kitten Vault",
                                )) {
                                    Ok(true) => {}
                                    Err(error) => {
                                        self.status = Some((
                                            format!(
                                                "{}: {error}",
                                                t(lang, "Windows Hello indisponible")
                                            ),
                                            true,
                                        ));
                                        allowed = false;
                                    }
                                    Ok(false) => {
                                        self.status = Some((
                                            t(lang, "Windows Hello a refusé la confirmation."),
                                            true,
                                        ));
                                        allowed = false;
                                    }
                                }
                            }
                            if allowed {
                                let path = self.locked.path.clone();
                                let name = self.locked.selected.clone();
                                let password = std::mem::take(&mut self.locked.password);
                                let read_only = self.locked.read_only;
                                self.locked.confirmation.zeroize();
                                ctx.memory_mut(|memory| memory.data.clear());
                                self.run(ctx, move || {
                                    let vault = if exists {
                                        VaultFile::read(path)?
                                            .unlock(&name, &password, read_only)?
                                    } else {
                                        Vault::create(&path, &name, &password)?
                                    };
                                    Ok(JobResult::Open(Box::new(vault)))
                                });
                            }
                        }
                    }
                    if self.locked.version == Some(7) {
                        ui.add_space(6.0);
                        if theme::nav_link(ui, &t(lang, "Convertir au format V8…"), false).clicked()
                        {
                            self.locked.password.zeroize();
                            self.locked.migration = Some(
                                self.locked
                                    .names
                                    .iter()
                                    .map(|name| (name.clone(), Zeroizing::default()))
                                    .collect(),
                            );
                        }
                    }
                });
            ui.add_space(22.0);
            ui.horizontal(|ui| {
                if self.pending.is_none() {
                    if theme::nav_link(ui, &t(lang, "Nouveau fichier…"), false).clicked() {
                        new_file = Some(());
                    }
                    if theme::nav_link(ui, &t(lang, "Ouvrir un fichier…"), false).clicked() {
                        open_file = Some(());
                    }
                }
            });
        });
        if new_file.is_some()
            && let Some(path) = save_dialog("kitten.pmvault")
        {
            if path.exists() {
                self.status = Some((VaultError::Conflict.to_string(), true));
            } else {
                self.select_file(path, ctx);
            }
        }
        if open_file.is_some()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Coffre Kitten", &["pmvault", "txt"])
                .pick_file()
        {
            self.select_file(path, ctx);
        }
        None
    }
}

fn dialog(ctx: &Context, id: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let frame = theme::themed_card_frame(ctx).inner_margin(Margin::same(24));
    egui::Window::new(id)
        .id(Id::new(id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            add(ui);
        });
}

/// Gives a child UI a fixed width so a combo box truncates instead of widening.
fn fixed_width<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        add(ui)
    })
    .inner
}

/// Writes exports through a synced temporary file and atomically replaces the target.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn save_dialog(name: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter("Coffre Kitten", &["pmvault"])
        .save_file()
}

fn input(ui: &mut Ui, value: &mut String, hint: &str, secret: bool, width: f32) -> Response {
    let palette = theme::palette_of(ui.ctx());
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(value)
                    .frame(false)
                    .password(secret)
                    .hint_text(RichText::new(hint).color(palette.dim))
                    .text_color(palette.text)
                    .desired_width(width),
            )
        })
        .inner
}

fn input_multiline(ui: &mut Ui, value: &mut String, width: f32, rows: usize) -> Response {
    let palette = theme::palette_of(ui.ctx());
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                TextEdit::multiline(value)
                    .frame(false)
                    .text_color(palette.text)
                    .desired_width(width)
                    .desired_rows(rows),
            )
        })
        .inner
}

fn field(ui: &mut Ui, label: &str, value: &mut String, secret: bool) -> Response {
    let palette = theme::palette_of(ui.ctx());
    ui.label(
        RichText::new(label)
            .font(theme::semibold(12.0))
            .color(palette.muted),
    );
    input(
        ui,
        value,
        "",
        secret,
        ui.available_width().min(360.0) - 24.0,
    )
}

fn screen_title(ui: &mut Ui, lang: &str, eyebrow: &str, title: &str) {
    let palette = theme::palette_of(ui.ctx());
    theme::eyebrow(ui, &t(lang, eyebrow), palette.accent_bright);
    ui.add_space(2.0);
    ui.label(
        RichText::new(t(lang, title))
            .font(theme::bold(24.0))
            .color(palette.text),
    );
}

fn settings_screen(
    ui: &mut Ui,
    lang: &str,
    draft: &mut Settings,
    warning: Option<&str>,
    shortcuts: &mut Shortcuts,
    options: &mut Options,
    hello_available: bool,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    theme::themed_card(ui, |ui| {
        screen_title(ui, lang, "RÉGLAGES", "Réglages");
        if let Some(warning) = warning {
            ui.add_space(4.0);
            ui.label(RichText::new(t(lang, warning)).color(palette.orange));
        }
        ui.add_space(12.0);

        // Appearance
        section(ui, lang, "Apparence");
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t(lang, "Thème")).color(palette.muted));
            for (value, label) in [
                ("system", "Système"),
                ("dark", "Sombre"),
                ("light", "Clair"),
            ] {
                if theme::nav_link(ui, &t(lang, label), draft.theme == value).clicked() {
                    draft.theme = value.into();
                }
            }
        });
        egui::Grid::new("settings-appearance")
            .num_columns(2)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new(t(lang, "Accent")).color(palette.muted));
                egui::ComboBox::from_id_salt("accent")
                    .selected_text(t(lang, accent_label(&draft.accent)))
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for (code, label) in ACCENTS {
                            ui.selectable_value(&mut draft.accent, code.to_owned(), t(lang, label));
                        }
                    });
                ui.end_row();
                ui.label(RichText::new(t(lang, "Taille du texte")).color(palette.muted));
                ui.add(egui::Slider::new(&mut draft.font_size, 10..=24));
                ui.end_row();
                ui.label(
                    RichText::new(t(lang, "Largeur de la barre latérale")).color(palette.muted),
                );
                ui.add(egui::Slider::new(&mut draft.sidebar_width, 180..=360));
                ui.end_row();
            });
        ui.checkbox(&mut draft.compact_mode, t(lang, "Mode compact"));
        ui.checkbox(&mut draft.animations, t(lang, "Animations"));
        ui.add_space(10.0);

        // Language
        section(ui, lang, "Langue");
        ui.horizontal(|ui| {
            ui.label(RichText::new(t(lang, "Langue de l’interface")).color(palette.muted));
            egui::ComboBox::from_id_salt("settings-language")
                .selected_text(if draft.language == "auto" {
                    t(lang, "Automatique")
                } else {
                    i18n::language_name(&draft.language).to_owned()
                })
                .width(180.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut draft.language, "auto".into(), t(lang, "Automatique"));
                    for (code, name) in LANGUAGES {
                        ui.selectable_value(&mut draft.language, code.to_owned(), name);
                    }
                });
        });
        ui.add_space(10.0);

        // Security
        section(ui, lang, "Sécurité");
        egui::Grid::new("settings-security")
            .num_columns(2)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new(t(lang, "Verrouillage automatique")).color(palette.muted));
                egui::ComboBox::from_id_salt("auto-lock")
                    .selected_text(format!(
                        "{} {}",
                        draft.auto_lock_minutes,
                        t(lang, "minutes")
                    ))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for minutes in AUTO_LOCK_MINUTES {
                            ui.selectable_value(
                                &mut draft.auto_lock_minutes,
                                minutes,
                                format!("{minutes} {}", t(lang, "minutes")),
                            );
                        }
                    });
                ui.end_row();
                ui.label(
                    RichText::new(t(lang, "Effacer le presse-papiers après")).color(palette.muted),
                );
                ui.add(
                    egui::Slider::new(&mut draft.clipboard_clear_seconds, 5..=300)
                        .suffix(format!(" {}", t(lang, "secondes"))),
                );
                ui.end_row();
            });
        ui.checkbox(
            &mut draft.lock_on_minimize,
            t(lang, "Verrouiller si la fenêtre est réduite"),
        );
        ui.checkbox(
            &mut draft.confirm_password_reveal,
            t(lang, "Confirmer avant d’afficher un mot de passe"),
        );
        ui.add_space(10.0);

        // Backups and trash
        section(ui, lang, "Sauvegardes et corbeille");
        egui::Grid::new("settings-backups")
            .num_columns(2)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(RichText::new(t(lang, "Sauvegardes conservées")).color(palette.muted));
                ui.add(egui::Slider::new(&mut draft.backup_retention, 1..=100));
                ui.end_row();
                ui.label(RichText::new(t(lang, "Corbeille conservée")).color(palette.muted));
                egui::ComboBox::from_id_salt("trash-retention")
                    .selected_text(format!(
                        "{} {}",
                        draft.trash_retention_days,
                        t(lang, "jours")
                    ))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for days in TRASH_RETENTION_DAYS {
                            ui.selectable_value(
                                &mut draft.trash_retention_days,
                                days,
                                format!("{days} {}", t(lang, "jours")),
                            );
                        }
                    });
                ui.end_row();
            });
        ui.add_space(14.0);
        section(ui, lang, "Raccourcis clavier");
        let hint = t(lang, "Exemple : Ctrl+L");
        egui::Grid::new("settings-shortcuts")
            .num_columns(2)
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                for (label, value) in [
                    ("Verrouiller", &mut shortcuts.lock),
                    ("Palette de commandes", &mut shortcuts.palette),
                    ("Nouveau compte", &mut shortcuts.new_account),
                    ("Nouvelle note", &mut shortcuts.new_note),
                    ("Ouvrir les réglages", &mut shortcuts.settings),
                    ("Ouvrir les sauvegardes", &mut shortcuts.backups),
                    ("Changer de thème", &mut shortcuts.toggle_theme),
                ] {
                    ui.label(RichText::new(t(lang, label)).color(palette.muted));
                    input(ui, value, &hint, false, 160.0);
                    ui.end_row();
                }
            });
        ui.add_space(14.0);
        section(ui, lang, "Options avancées");
        ui.label(
            RichText::new(t(lang, "Limite de l’historique par document")).color(palette.muted),
        );
        ui.add(egui::Slider::new(&mut options.history_limit, 50..=5000));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t(lang, "Sauvegardes automatiques")).color(palette.muted));
            egui::ComboBox::from_id_salt("backup-schedule")
                .selected_text(t(
                    lang,
                    match options.backup_schedule.as_str() {
                        "daily" => "Quotidiennes",
                        "weekly" => "Hebdomadaires",
                        _ => "Désactivées",
                    },
                ))
                .width(180.0)
                .show_ui(ui, |ui| {
                    for (code, label) in [
                        ("off", "Désactivées"),
                        ("daily", "Quotidiennes"),
                        ("weekly", "Hebdomadaires"),
                    ] {
                        ui.selectable_value(
                            &mut options.backup_schedule,
                            code.to_owned(),
                            t(lang, label),
                        );
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "Rétention en jours (0 = illimité)")).color(palette.muted),
            );
            ui.add(egui::Slider::new(
                &mut options.backup_retention_days,
                0..=3650,
            ));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Kitten Vault {}", crate::update::CURRENT_VERSION))
                    .color(palette.muted),
            );
            if theme::nav_link(ui, &t(lang, "Vérifier les mises à jour"), false).clicked() {
                action = Some(WorkspaceAction::CheckUpdates);
            }
        });
        if cfg!(windows) {
            ui.checkbox(
                &mut options.automatic_updates,
                t(lang, "Mises à jour automatiques"),
            );
        }
        if hello_available {
            ui.checkbox(
                &mut options.hello_unlock,
                t(lang, "Confirmer avec Windows Hello (mot de passe requis)"),
            );
        } else {
            options.hello_unlock = false;
            ui.add_enabled(
                false,
                egui::Checkbox::new(
                    &mut options.hello_unlock,
                    t(lang, "Confirmer avec Windows Hello (mot de passe requis)"),
                ),
            );
            ui.label(
                RichText::new(t(lang, "Windows Hello indisponible sur cet appareil"))
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
        }
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if theme::pill_button(ui, &t(lang, "Enregistrer les réglages"), true).clicked() {
                action = Some(WorkspaceAction::SaveSettings);
            }
            if theme::pill_button(ui, &t(lang, "Réinitialiser"), false).clicked() {
                action = Some(WorkspaceAction::ResetSettings);
            }
            if theme::nav_link(ui, &t(lang, "Sauvegarder maintenant"), false).clicked() {
                action = Some(WorkspaceAction::BackupNow);
            }
        });
    });
    action
}

fn accent_label(code: &str) -> &'static str {
    ACCENTS
        .iter()
        .find(|(name, _)| *name == code)
        .map_or("Violet", |(_, label)| *label)
}

fn section(ui: &mut Ui, lang: &str, title: &str) {
    let palette = theme::palette_of(ui.ctx());
    ui.label(
        RichText::new(t(lang, title))
            .font(theme::semibold(15.0))
            .color(palette.text),
    );
    ui.separator();
}

fn backup_label_source(label: &str) -> &str {
    match label {
        "manual" => "Manuelle",
        "auto" => "Automatique",
        "lock" => "Verrouillage",
        "before_restore" => "Avant restauration",
        "csv" => "Import CSV",
        "password" => "Mot de passe",
        other => other,
    }
}

fn backups_screen(
    ui: &mut Ui,
    lang: &str,
    backups: &mut [BackupInfo],
    read_only: bool,
    oldest_first: &mut bool,
    restore_profiles: &mut BTreeMap<String, String>,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    theme::themed_card(ui, |ui| {
        screen_title(ui, lang, "SAUVEGARDES", "Sauvegardes");
        ui.add_space(6.0);
        ui.label(
            RichText::new(t(
                lang,
                "Les copies chiffrées sont rangées dans kitten-backups à côté du coffre.",
            ))
            .color(palette.muted),
        );
        let total_bytes: u64 = backups.iter().map(|backup| backup.size).sum();
        ui.label(
            RichText::new(tf(
                lang,
                "Espace utilisé par les sauvegardes : {} o",
                &[&total_bytes.to_string()],
            ))
            .font(theme::semibold(11.0))
            .color(palette.dim),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if !read_only
                && theme::pill_button(ui, &t(lang, "Sauvegarder maintenant"), true).clicked()
            {
                action = Some(WorkspaceAction::BackupNow);
            }
            if theme::pill_button(ui, &t(lang, "Sauvegarder le coffre…"), false).clicked() {
                action = Some(WorkspaceAction::Backup);
            }
            if theme::pill_button(ui, &t(lang, "Restaurer un fichier…"), false).clicked() {
                action = Some(WorkspaceAction::PickRestoreBackup);
            }
            if !read_only
                && theme::pill_button(
                    ui,
                    &t(lang, "Nettoyer les pièces jointes inutilisées"),
                    false,
                )
                .clicked()
            {
                action = Some(WorkspaceAction::CleanupAttachments);
            }
            if theme::pill_button(ui, &t(lang, "Exporter une copie chiffrée…"), false).clicked()
            {
                action = Some(WorkspaceAction::RequestExportVault);
            }
            if !read_only
                && theme::pill_button(ui, &t(lang, "Créer une clé de récupération…"), false)
                    .clicked()
            {
                action = Some(WorkspaceAction::CreateRecoveryKey);
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if theme::nav_link(ui, &t(lang, "Exporter les sauvegardes…"), false).clicked() {
                action = Some(WorkspaceAction::ExportBackups);
            }
            if !read_only
                && theme::nav_link(ui, &t(lang, "Sauvegarder dans un dossier…"), false).clicked()
            {
                action = Some(WorkspaceAction::BackupToFolder);
            }
            if !read_only
                && theme::nav_link(ui, &t(lang, "Synchroniser vers un dossier…"), false).clicked()
            {
                action = Some(WorkspaceAction::SyncBackups);
            }
            if theme::nav_link(
                ui,
                &t(
                    lang,
                    if *oldest_first {
                        "Plus récentes d’abord"
                    } else {
                        "Plus anciennes d’abord"
                    },
                ),
                false,
            )
            .clicked()
            {
                *oldest_first = !*oldest_first;
                backups.reverse();
            }
        });
        if !read_only {
            ui.label(
                RichText::new(t(
                    lang,
                    "Les dossiers OneDrive, Nextcloud, clé USB ou réseau sont acceptés.",
                ))
                .font(theme::semibold(10.5))
                .color(palette.dim),
            );
        }
        ui.add_space(10.0);
        if backups.is_empty() {
            ui.label(RichText::new(t(lang, "Aucune sauvegarde")).color(palette.dim));
        }
        for backup in backups.iter() {
            let date = chrono::DateTime::from_timestamp_micros(backup.timestamp)
                .map(|date| date.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|| backup.timestamp.to_string());
            let initial_profile = if backup.profiles.len() > 1 {
                restore_profiles
                    .get(&backup.name)
                    .filter(|profile| backup.profiles.contains(profile))
                    .cloned()
                    .unwrap_or_else(|| backup.profiles[0].clone())
            } else {
                backup.profiles.first().cloned().unwrap_or_default()
            };
            let mut chosen_profile = initial_profile.clone();
            Frame::new()
                .fill(palette.canvas)
                .corner_radius(CornerRadius::same(16))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(t(lang, backup_label_source(&backup.label)))
                                    .font(theme::semibold(13.0))
                                    .color(palette.text),
                            );
                            ui.label(
                                RichText::new(format!("{date} · {} o", backup.size))
                                    .font(theme::semibold(11.0))
                                    .color(palette.dim),
                            );
                            if backup.valid {
                                let version = backup.version.unwrap_or(8);
                                ui.label(
                                    RichText::new(tf(
                                        lang,
                                        "Format V{} · profils : {}",
                                        &[&version.to_string(), &backup.profiles.join(", ")],
                                    ))
                                    .font(theme::semibold(10.5))
                                    .color(palette.muted),
                                );
                            } else {
                                ui.label(
                                    RichText::new(t(
                                        lang,
                                        "Sauvegarde invalide ou d’un autre format : restauration impossible ici.",
                                    ))
                                    .font(theme::semibold(10.5))
                                    .color(palette.orange),
                                );
                            }
                        });
                        if !backup.valid {
                            return;
                        }
                        if theme::nav_link(ui, &t(lang, "Tester la restauration"), false).clicked()
                        {
                            action = Some(WorkspaceAction::TestBackup(
                                backup.path.clone(),
                                chosen_profile.clone(),
                            ));
                        }
                        if !read_only {
                            if backup.profiles.len() > 1 {
                                egui::ComboBox::from_id_salt(("restore-profile", &backup.name))
                                    .width(130.0)
                                    .wrap_mode(egui::TextWrapMode::Truncate)
                                    .selected_text(chosen_profile.clone())
                                    .show_ui(ui, |ui| {
                                        for profile in &backup.profiles {
                                            ui.selectable_value(
                                                &mut chosen_profile,
                                                profile.clone(),
                                                profile,
                                            );
                                        }
                                    });
                            } else if let Some(profile) = backup.profiles.first() {
                                ui.label(
                                    RichText::new(format!("{} : {}", t(lang, "Profil"), profile))
                                        .font(theme::semibold(10.5))
                                        .color(palette.dim),
                                );
                            }
                            if theme::nav_link(ui, &t(lang, "Restaurer"), false).clicked() {
                                action = Some(WorkspaceAction::RestoreBackup(
                                    backup.path.clone(),
                                    chosen_profile.clone(),
                                ));
                            }
                        }
                    });
                });
            if backup.profiles.len() > 1 && chosen_profile != initial_profile {
                restore_profiles.insert(backup.name.clone(), chosen_profile);
            }
            ui.add_space(6.0);
        }
    });
    action
}

fn documents(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
    compact: bool,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let rtl = i18n::is_rtl(lang);
    let mut action = None;
    ui.add_space(4.0);
    theme::eyebrow(ui, &t(lang, "DOCUMENTS"), palette.mint);
    ui.add_space(4.0);
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut *workspace.filter)
                    .frame(false)
                    .hint_text(RichText::new(t(lang, "Rechercher un document")).color(palette.dim))
                    .text_color(palette.text)
                    .desired_width(ui.available_width()),
            );
        });
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for (tab, label) in [
            (Tab::All, "Tous"),
            (Tab::Favorites, "Favoris"),
            (Tab::Trash, "Corbeille"),
        ] {
            if theme::nav_link(ui, &t(lang, label), workspace.tab == tab).clicked() {
                workspace.tab = tab;
                workspace.selection = None;
                workspace.page = 0;
                workspace.reveal_until = None;
                workspace.reveal_pending = false;
            }
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if !workspace.vault.is_read_only() {
            if theme::pill_button(ui, &format!("+ {}", t(lang, "Compte")), true).clicked() {
                action = Some(WorkspaceAction::New(Kind::Account));
            }
            if theme::pill_button(ui, &format!("+ {}", t(lang, "Note")), false).clicked() {
                action = Some(WorkspaceAction::New(Kind::Note));
            }
            if theme::nav_link(ui, &t(lang, "Importer CSV…"), false).clicked() {
                action = Some(WorkspaceAction::ReadCsv);
            }
        }
        if workspace
            .vault
            .entries()
            .iter()
            .any(|item| item.kind == Kind::Account)
            && theme::nav_link(ui, &t(lang, "Exporter en CSV…"), false).clicked()
        {
            action = Some(WorkspaceAction::ExportCsv);
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if theme::nav_link(
            ui,
            &t(
                lang,
                if workspace.report {
                    "Fermer le rapport"
                } else {
                    "Rapport de sécurité"
                },
            ),
            workspace.report,
        )
        .clicked()
        {
            action = Some(WorkspaceAction::ToggleReport);
        }
        if workspace.tab == Tab::Trash
            && !workspace.vault.trash().is_empty()
            && !workspace.vault.is_read_only()
            && theme::nav_link(ui, &t(lang, "Vider la corbeille"), false).clicked()
        {
            action = Some(WorkspaceAction::EmptyTrash);
        }
        if (!workspace.vault.is_read_only() || workspace.vault.is_temporary_read_only())
            && theme::nav_link(
                ui,
                &t(
                    lang,
                    if workspace.vault.is_temporary_read_only() {
                        "Quitter la lecture seule"
                    } else {
                        "Lecture seule temporaire"
                    },
                ),
                workspace.vault.is_temporary_read_only(),
            )
            .clicked()
        {
            action = Some(WorkspaceAction::ToggleReadOnly);
        }
    });
    let list: Vec<&Document> = if workspace.tab == Tab::Trash {
        let mut trash: Vec<&Document> = workspace.vault.trash().iter().collect();
        trash.sort_by(|left, right| {
            right
                .deleted_at()
                .cmp(&left.deleted_at())
                .then_with(|| right.modified_at.cmp(&left.modified_at))
        });
        trash
    } else {
        workspace.vault.entries().iter().collect()
    };
    if workspace.tab != Tab::Trash {
        let mut categories = std::collections::BTreeSet::new();
        let mut tags = std::collections::BTreeSet::new();
        for document in &list {
            if !document.category.trim().is_empty() {
                categories.insert(document.category.clone());
            }
            for tag in &document.tags {
                if !tag.trim().is_empty() {
                    tags.insert(tag.clone());
                }
            }
        }
        let mut changed = false;
        let gap = ui.spacing().item_spacing.x;
        let row_width = ui.available_width();
        let combo_width: f32 = (if compact { 180.0_f32 } else { 150.0 })
            .min(((row_width - gap) / 2.0).max(120.0))
            .min((row_width - 12.0).max(120.0));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let mut used = 0.0_f32;
            let mut place = |ui: &mut Ui, width: f32| {
                if used > 0.0 && used + gap + width > row_width + 0.5 {
                    ui.end_row();
                    used = 0.0;
                }
                used += if used > 0.0 { gap + width } else { width };
            };
            place(ui, combo_width);
            fixed_width(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("filter-category")
                    .width(combo_width)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(
                        workspace
                            .filter_category
                            .clone()
                            .unwrap_or_else(|| t(lang, "Toutes les catégories")),
                    )
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut workspace.filter_category,
                                None,
                                t(lang, "Toutes les catégories"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        for category in &categories {
                            if ui
                                .selectable_value(
                                    &mut workspace.filter_category,
                                    Some(category.clone()),
                                    category,
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            place(ui, combo_width);
            fixed_width(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("filter-tag")
                    .width(combo_width)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(
                        workspace
                            .filter_tag
                            .clone()
                            .unwrap_or_else(|| t(lang, "Toutes les étiquettes")),
                    )
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut workspace.filter_tag,
                                None,
                                t(lang, "Toutes les étiquettes"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        for tag in &tags {
                            if ui
                                .selectable_value(&mut workspace.filter_tag, Some(tag.clone()), tag)
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            let kind_width = combo_width.min(120.0);
            place(ui, kind_width);
            fixed_width(ui, kind_width, |ui| {
                egui::ComboBox::from_id_salt("filter-kind")
                    .width(kind_width)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(match workspace.filter_kind {
                        None => t(lang, "Tous les types"),
                        Some(Kind::Account) => t(lang, "Compte"),
                        Some(Kind::Note) => t(lang, "Note"),
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(
                                &mut workspace.filter_kind,
                                None,
                                t(lang, "Tous les types"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .selectable_value(
                                &mut workspace.filter_kind,
                                Some(Kind::Account),
                                t(lang, "Compte"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                        if ui
                            .selectable_value(
                                &mut workspace.filter_kind,
                                Some(Kind::Note),
                                t(lang, "Note"),
                            )
                            .changed()
                        {
                            changed = true;
                        }
                    });
            });
            let sort_label = match workspace.sort {
                SortBy::Name => t(lang, "Nom"),
                SortBy::Modified => t(lang, "Date de modification"),
                SortBy::Created => t(lang, "Date de création"),
            };
            place(ui, combo_width);
            fixed_width(ui, combo_width, |ui| {
                egui::ComboBox::from_id_salt("sort-by")
                    .width(combo_width)
                    .wrap_mode(egui::TextWrapMode::Truncate)
                    .selected_text(format!("{} : {}", t(lang, "Tri"), sort_label))
                    .show_ui(ui, |ui| {
                        for (value, label) in [
                            (SortBy::Name, "Nom"),
                            (SortBy::Modified, "Date de modification"),
                            (SortBy::Created, "Date de création"),
                        ] {
                            if ui
                                .selectable_value(&mut workspace.sort, value, t(lang, label))
                                .changed()
                            {
                                changed = true;
                            }
                        }
                    });
            });
            if theme::nav_link_icon(
                ui,
                Icon::Sort,
                &t(
                    lang,
                    if workspace.sort_asc {
                        "Ordre croissant"
                    } else {
                        "Ordre décroissant"
                    },
                ),
                false,
            )
            .clicked()
            {
                workspace.sort_asc = !workspace.sort_asc;
                changed = true;
            }
            let has_filters = workspace.filter_category.is_some()
                || workspace.filter_tag.is_some()
                || workspace.filter_kind.is_some();
            if has_filters && theme::nav_link(ui, &t(lang, "Effacer les filtres"), false).clicked()
            {
                workspace.filter_category = None;
                workspace.filter_tag = None;
                workspace.filter_kind = None;
                changed = true;
            }
        });
        if changed {
            workspace.page = 0;
        }
        if !workspace.vault.is_read_only() && !categories.is_empty() {
            let mut drop_action = None;
            ui.add_space(4.0);
            ui.label(
                RichText::new(t(lang, "Déposer un document sur une catégorie :"))
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
            ui.horizontal_wrapped(|ui| {
                for category in &categories {
                    let chip = theme::pill_button(ui, category, false);
                    if chip.dnd_hover_payload::<String>().is_some() {
                        ui.painter().rect_stroke(
                            chip.rect.expand(2.0),
                            CornerRadius::same(12),
                            Stroke::new(1.5_f32, palette.accent),
                            egui::StrokeKind::Outside,
                        );
                        ui.ctx().request_repaint();
                    }
                    if let Some(payload) = chip.dnd_release_payload::<String>() {
                        drop_action = Some(WorkspaceAction::SetCategory(
                            (*payload).clone(),
                            category.clone(),
                        ));
                    }
                }
            });
            action = action.take().or(drop_action);
        }
    }
    ui.add_space(4.0);
    ui.separator();
    let filter = Zeroizing::new(workspace.filter.trim().to_lowercase());
    let mut visible: Vec<&Document> = list
        .iter()
        .copied()
        .filter(|document| {
            let matches_query = filter.is_empty()
                || [
                    &document.site,
                    &document.username,
                    &document.url,
                    &document.category,
                ]
                .into_iter()
                .chain(&document.tags)
                .any(|value| Zeroizing::new(value.to_lowercase()).contains(filter.as_str()));
            matches_query
                && (workspace.tab != Tab::Favorites || document.favorite)
                && workspace
                    .filter_category
                    .as_ref()
                    .is_none_or(|category| document.category == *category)
                && workspace
                    .filter_tag
                    .as_ref()
                    .is_none_or(|tag| document.tags.contains(tag))
                && workspace
                    .filter_kind
                    .is_none_or(|kind| document.kind == kind)
        })
        .collect();
    visible.sort_by(|left, right| {
        let order = match workspace.sort {
            SortBy::Name => left.site.to_lowercase().cmp(&right.site.to_lowercase()),
            SortBy::Modified => left.modified_at.cmp(&right.modified_at),
            SortBy::Created => left.created_at.cmp(&right.created_at),
        };
        let order = if workspace.sort_asc {
            order
        } else {
            order.reverse()
        };
        right
            .pinned
            .cmp(&left.pinned)
            .then(order)
            .then_with(|| left.site.cmp(&right.site))
    });
    let total = visible.len();
    let pages = total.div_ceil(PAGE_SIZE).max(1);
    if workspace.page >= pages {
        workspace.page = pages - 1;
    }
    let start = workspace.page * PAGE_SIZE;
    let end = (start + PAGE_SIZE).min(total);
    if visible.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new(t(lang, "Aucun document")).color(palette.dim));
    }
    let mut clicked: Option<String> = None;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for document in &visible[start.min(total)..end] {
                let attachments = workspace.vault.attachments(document).count();
                let selected = workspace.selection.as_ref() == Some(&document.id);
                let response = if !workspace.vault.is_read_only() && workspace.tab != Tab::Trash {
                    ui.dnd_drag_source(
                        Id::new(("doc-drag", &document.id)),
                        document.id.clone(),
                        |ui| {
                            document_row(
                                ui,
                                lang,
                                document,
                                selected,
                                filter.as_str(),
                                rtl,
                                attachments,
                            )
                        },
                    )
                    .inner
                } else {
                    document_row(
                        ui,
                        lang,
                        document,
                        selected,
                        filter.as_str(),
                        rtl,
                        attachments,
                    )
                };
                if response.clicked() {
                    clicked = Some(document.id.clone());
                }
                ui.add_space(2.0);
            }
        });
    if let Some(id) = clicked {
        if workspace.tab == Tab::Trash {
            workspace.restore_category = workspace
                .vault
                .trash()
                .iter()
                .find(|item| item.id == id)
                .map(|item| item.category.clone())
                .unwrap_or_default();
        }
        workspace.selection = Some(id);
        workspace.reveal_until = None;
        workspace.reveal_pending = false;
        workspace.report = false;
    }
    if pages > 1 {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if workspace.page > 0
                && theme::nav_link_icon(
                    ui,
                    if rtl {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronLeft
                    },
                    &t(lang, "Précédent"),
                    false,
                )
                .clicked()
            {
                workspace.page -= 1;
            }
            ui.label(
                RichText::new(tf(
                    lang,
                    "Page {} / {}",
                    &[&(workspace.page + 1).to_string(), &pages.to_string()],
                ))
                .font(theme::semibold(12.0))
                .color(palette.muted),
            );
            if workspace.page + 1 < pages
                && theme::nav_link_icon(
                    ui,
                    if rtl {
                        Icon::ChevronLeft
                    } else {
                        Icon::ChevronRight
                    },
                    &t(lang, "Suivant"),
                    false,
                )
                .clicked()
            {
                workspace.page += 1;
            }
        });
    }
    action
}

fn truncate_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

fn title_job(text: &str, filter: &str, palette: &theme::Palette) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let base = egui::TextFormat {
        font_id: theme::semibold(13.0),
        color: palette.text,
        ..Default::default()
    };
    let highlighted = egui::TextFormat {
        font_id: theme::semibold(13.0),
        color: palette.text,
        background: Color32::from_rgba_unmultiplied(
            palette.accent.r(),
            palette.accent.g(),
            palette.accent.b(),
            120,
        ),
        ..Default::default()
    };
    let lower = text.to_lowercase();
    if filter.is_empty() || lower.len() != text.len() {
        job.append(text, 0.0, base);
        return job;
    }
    let mut cursor = 0;
    for (index, _) in lower.match_indices(filter) {
        if index < cursor {
            continue;
        }
        if index > cursor {
            job.append(&text[cursor..index], 0.0, base.clone());
        }
        let end = (index + filter.len()).min(text.len());
        job.append(&text[index..end], 0.0, highlighted.clone());
        cursor = end;
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, base);
    }
    job
}

fn document_row(
    ui: &mut Ui,
    lang: &str,
    document: &Document,
    selected: bool,
    filter: &str,
    rtl: bool,
    attachments: usize,
) -> Response {
    let palette = theme::palette_of(ui.ctx());
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = CornerRadius::same(12);
    if selected {
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_rgba_unmultiplied(
                palette.accent.r(),
                palette.accent.g(),
                palette.accent.b(),
                34,
            ),
        );
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, palette.accent),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, radius, palette.hover);
    }
    let badge_size = 30.0;
    let badge_rect = if rtl {
        Rect::from_min_size(
            egui::pos2(
                rect.right() - 10.0 - badge_size,
                rect.center().y - badge_size / 2.0,
            ),
            Vec2::splat(badge_size),
        )
    } else {
        Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.center().y - badge_size / 2.0),
            Vec2::splat(badge_size),
        )
    };
    icons::site_badge(ui.painter(), badge_rect, &document.site, &document.url);
    let text_left = if rtl {
        rect.left() + 26.0
    } else {
        badge_rect.right() + 10.0
    };
    let text_right = if rtl {
        badge_rect.left() - 10.0
    } else {
        rect.right() - 26.0
    };
    let text_width = (text_right - text_left).max(30.0);
    let title = truncate_chars(&document.site, ((text_width / 7.4).floor() as usize).max(6));
    let mut job = title_job(&title, filter, &palette);
    job.wrap.max_width = text_width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let title_x = if rtl {
        text_right - galley.size().x.min(text_width)
    } else {
        text_left
    };
    ui.painter()
        .galley(egui::pos2(title_x, rect.top() + 9.0), galley, palette.text);
    let kind_label = t(
        lang,
        if document.kind == Kind::Note {
            "Note"
        } else {
            "Compte"
        },
    );
    let date_source = document.deleted_at().unwrap_or(&document.modified_at);
    let date = date_source.get(..10).unwrap_or(date_source);
    let mut secondary = kind_label;
    if !document.category.trim().is_empty() {
        secondary.push_str(" · ");
        secondary.push_str(&document.category);
    }
    if !date.is_empty() {
        secondary.push_str(" · ");
        secondary.push_str(date);
    }
    let secondary = truncate_chars(&secondary, ((text_width / 6.4).floor() as usize).max(8));
    let secondary_galley =
        ui.painter()
            .layout_no_wrap(secondary, theme::semibold(10.5), palette.dim);
    let secondary_x = if rtl {
        text_right - secondary_galley.size().x.min(text_width)
    } else {
        text_left
    };
    ui.painter().galley(
        egui::pos2(secondary_x, rect.top() + 31.0),
        secondary_galley,
        palette.dim,
    );
    let marker_x = if rtl {
        rect.left() + 8.0
    } else {
        rect.right() - 18.0
    };
    if document.favorite {
        let marker = Rect::from_min_size(egui::pos2(marker_x, rect.top() + 9.0), Vec2::splat(11.0));
        icons::paint(ui.painter(), marker, Icon::Star, palette.orange);
    }
    if document.pinned {
        let marker =
            Rect::from_min_size(egui::pos2(marker_x, rect.top() + 32.0), Vec2::splat(11.0));
        icons::paint(ui.painter(), marker, Icon::Pin, palette.mint);
    }
    response.on_hover_ui(|ui| preview_card(ui, lang, document, attachments, rtl))
}

fn preview_card(ui: &mut Ui, lang: &str, document: &Document, attachments: usize, rtl: bool) {
    let palette = theme::palette_of(ui.ctx());
    ui.set_max_width(300.0);
    theme::eyebrow(ui, &t(lang, "Aperçu"), palette.accent_bright);
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
        icons::site_badge(ui.painter(), badge_rect, &document.site, &document.url);
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&document.site)
                    .font(theme::semibold(14.0))
                    .color(palette.text),
            );
            let kind_label = t(
                lang,
                if document.kind == Kind::Note {
                    "Note sécurisée"
                } else {
                    "Compte"
                },
            );
            let mut meta = kind_label;
            if !document.category.trim().is_empty() {
                meta.push_str(" · ");
                meta.push_str(&document.category);
            }
            ui.label(
                RichText::new(meta)
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
        });
    });
    if !document.tags.is_empty() {
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            for tag in document.tags.iter().take(6) {
                theme::badge(ui, tag, theme::tag_color(tag));
            }
        });
    }
    if document.kind == Kind::Account {
        let mut lines: Vec<String> = Vec::new();
        if !document.username.is_empty() {
            lines.push(format!(
                "{} : {}",
                t(lang, "Identifiant"),
                document.username
            ));
        }
        if !document.url.is_empty() {
            lines.push(format!("{} : {}", t(lang, "Adresse web"), document.url));
        }
        if !lines.is_empty() {
            ui.add_space(4.0);
            for line in lines {
                ui.label(
                    RichText::new(truncate_chars(&line, 60))
                        .font(theme::semibold(11.5))
                        .color(palette.muted),
                );
            }
        }
    }
    ui.add_space(4.0);
    if document.notes.trim().is_empty() {
        ui.label(
            RichText::new(t(lang, "Aucune note"))
                .font(egui::FontId::proportional(12.0))
                .color(palette.dim),
        );
    } else {
        ui.label(
            RichText::new(truncate_chars(document.notes.trim(), 160))
                .font(egui::FontId::proportional(12.0))
                .color(palette.text),
        );
    }
    let date = document
        .modified_at
        .get(..16)
        .unwrap_or(&document.modified_at);
    let mut footer = format!("{} {}", t(lang, "Date de modification"), date);
    if attachments > 0 {
        footer.push_str(&format!(
            " · {} : {}",
            t(lang, "Pièces jointes"),
            attachments
        ));
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(footer)
            .font(theme::semibold(10.5))
            .color(palette.dim),
    );
    let _ = rtl;
}

fn statistics(ui: &mut Ui, lang: &str, workspace: &mut Workspace) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let entries = workspace.vault.entries();
    let trash = workspace.vault.trash();
    let accounts = entries
        .iter()
        .filter(|item| item.kind == Kind::Account)
        .count();
    let notes = entries
        .iter()
        .filter(|item| item.kind == Kind::Note)
        .count();
    let favorites = entries
        .iter()
        .chain(trash.iter())
        .filter(|item| item.favorite)
        .count();
    let mut attachments = 0usize;
    let mut attachment_bytes = 0usize;
    let mut categories = std::collections::BTreeSet::new();
    let mut tags = std::collections::BTreeSet::new();
    for document in entries.iter().chain(trash.iter()) {
        for attachment in workspace.vault.attachments(document) {
            attachments += 1;
            attachment_bytes += attachment.size;
        }
        if !document.category.trim().is_empty() {
            categories.insert(document.category.clone());
        }
        for tag in &document.tags {
            if !tag.trim().is_empty() {
                tags.insert(tag.clone());
            }
        }
    }
    let history = workspace.vault.history().len();
    let backups = workspace.vault.list_backups().len();
    let tiles: Vec<(String, String)> = vec![
        (t(lang, "Comptes"), accounts.to_string()),
        (t(lang, "Notes"), notes.to_string()),
        (t(lang, "Favoris"), favorites.to_string()),
        (t(lang, "Corbeille"), trash.len().to_string()),
        (t(lang, "Pièces jointes"), attachments.to_string()),
        (
            t(lang, "Taille des pièces jointes"),
            tf(lang, "{} o", &[&attachment_bytes.to_string()]),
        ),
        (t(lang, "Étiquettes"), tags.len().to_string()),
        (t(lang, "Catégories"), categories.len().to_string()),
        (t(lang, "Historique"), history.to_string()),
        (t(lang, "Sauvegardes"), backups.to_string()),
    ];
    ScrollArea::vertical().show(ui, |ui| {
        ui.add_space(6.0);
        theme::eyebrow(ui, &t(lang, "STATISTIQUES"), palette.accent_bright);
        ui.label(
            RichText::new(t(lang, "Statistiques du coffre"))
                .font(theme::bold(24.0))
                .color(palette.text),
        );
        ui.add_space(10.0);
        let available = ui.available_width();
        let columns = if available >= 620.0 {
            3
        } else if available >= 410.0 {
            2
        } else {
            1
        };
        let tile_width =
            ((available - (columns as f32 - 1.0) * 12.0) / columns as f32 - 34.0).max(110.0);
        egui::Grid::new("vault-stats")
            .num_columns(columns)
            .spacing([12.0, 12.0])
            .show(ui, |ui| {
                for (index, (label, value)) in tiles.iter().enumerate() {
                    Frame::new()
                        .fill(palette.canvas)
                        .corner_radius(CornerRadius::same(16))
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .inner_margin(Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_width(tile_width);
                            ui.label(
                                RichText::new(value)
                                    .font(theme::bold(22.0))
                                    .color(palette.text),
                            );
                            ui.label(
                                RichText::new(label)
                                    .font(theme::semibold(11.0))
                                    .color(palette.muted),
                            );
                        });
                    if (index + 1) % columns == 0 {
                        ui.end_row();
                    }
                }
            });
    });
    None
}

type ReportData = (Vec<(String, Vec<String>)>, Vec<(String, String)>);

fn report_data(workspace: &Workspace, lang: &str, motif: ReportMotif, filter: &str) -> ReportData {
    let needle = filter.trim().to_lowercase();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let motif_accepts = |raw: &str| match motif {
        ReportMotif::All => true,
        ReportMotif::Empty => raw == "Mot de passe vide",
        ReportMotif::Weak => raw.starts_with("Mot de passe faible"),
        ReportMotif::Reused => raw == "Mot de passe réutilisé",
        ReportMotif::Old => raw.starts_with("Mot de passe ancien"),
        ReportMotif::Breach => false,
    };
    let rows = workspace
        .vault
        .security_report()
        .into_iter()
        .filter_map(|(site, reasons)| {
            let kept: Vec<String> = reasons
                .into_iter()
                .filter(|reason| motif_accepts(reason))
                .map(|reason| t(lang, reason).to_owned())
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
    let breaches = workspace
        .vault
        .entries()
        .iter()
        .filter_map(|item| {
            known_breach(&item.site, &item.url).map(|domain| (item.site.clone(), domain.to_owned()))
        })
        .filter(|(site, domain)| show_breaches && (matches(site) || matches(domain)))
        .collect();
    (rows, breaches)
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

fn report(ui: &mut Ui, lang: &str, workspace: &mut Workspace) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    ui.vertical_centered(|ui| {
        screen_title(ui, lang, "SÉCURITÉ", "Rapport de sécurité");
    });
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        if theme::pill_button(ui, &t(lang, "Fermer le rapport"), false).clicked() {
            action = Some(WorkspaceAction::ToggleReport);
        }
        if theme::pill_button(ui, &t(lang, "Exporter le rapport (.txt)"), false).clicked() {
            action = Some(WorkspaceAction::ExportReport);
        }
        egui::ComboBox::from_id_salt("report-motif")
            .width(210.0)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .selected_text(t(lang, report_motif_label(workspace.report_motif)))
            .show_ui(ui, |ui| {
                for motif in [
                    ReportMotif::All,
                    ReportMotif::Empty,
                    ReportMotif::Weak,
                    ReportMotif::Reused,
                    ReportMotif::Old,
                    ReportMotif::Breach,
                ] {
                    ui.selectable_value(
                        &mut workspace.report_motif,
                        motif,
                        t(lang, report_motif_label(motif)),
                    );
                }
            });
    });
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut workspace.report_filter)
                    .frame(false)
                    .hint_text(RichText::new(t(lang, "Filtrer le rapport")).color(palette.dim))
                    .text_color(palette.text)
                    .desired_width(ui.available_width()),
            );
        });
    ui.add_space(8.0);
    let motif = workspace.report_motif;
    let needle = workspace.report_filter.trim().to_lowercase();
    let (report, breaches) = report_data(workspace, lang, motif, &workspace.report_filter);
    let show_breaches = matches!(motif, ReportMotif::All | ReportMotif::Breach);
    ScrollArea::vertical().show(ui, |ui| {
        if report.is_empty() && (!show_breaches || breaches.is_empty()) {
            ui.label(
                RichText::new(t(
                    lang,
                    if needle.is_empty() && motif == ReportMotif::All {
                        "Aucun mot de passe vide, faible ou réutilisé détecté."
                    } else {
                        "Aucun élément ne correspond au filtre."
                    },
                ))
                .color(palette.mint),
            );
        }
        for (site, reasons) in report {
            Frame::new()
                .fill(palette.canvas)
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .inner_margin(Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(site)
                            .font(theme::semibold(13.0))
                            .color(palette.text),
                    );
                    ui.label(RichText::new(reasons.join(" · ")).color(palette.orange));
                });
            ui.add_space(6.0);
        }
        if show_breaches {
            ui.add_space(12.0);
            ui.label(
                RichText::new(t(lang, "Sites connus pour des fuites (liste hors ligne)"))
                    .font(theme::semibold(15.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(t(lang, "Liste locale indicative, sans contrôle en ligne."))
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
            if breaches.is_empty() {
                ui.label(
                    RichText::new(t(lang, "Aucun site de la liste locale détecté."))
                        .color(palette.mint),
                );
            }
            for (site, domain) in breaches {
                Frame::new()
                    .fill(palette.canvas)
                    .corner_radius(CornerRadius::same(14))
                    .stroke(Stroke::new(1.0_f32, palette.orange))
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(site)
                                .font(theme::semibold(13.0))
                                .color(palette.text),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                domain,
                                t(
                                    lang,
                                    "Ce site figure dans la liste hors ligne des fuites connues."
                                )
                            ))
                            .color(palette.orange),
                        );
                    });
                ui.add_space(6.0);
            }
        }
    });
    action
}

fn detail(ui: &mut Ui, lang: &str, workspace: &mut Workspace) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let list = if workspace.tab == Tab::Trash {
        workspace.vault.trash()
    } else {
        workspace.vault.entries()
    };
    let document = workspace
        .selection
        .as_ref()
        .and_then(|id| list.iter().find(|item| item.id == *id))
        .cloned();
    let Some(document) = document else {
        return statistics(ui, lang, workspace);
    };
    let mut action = None;
    let writable = !workspace.vault.is_read_only();
    let active = workspace.tab != Tab::Trash;
    let mut restore_categories: Vec<String> = workspace
        .vault
        .entries()
        .iter()
        .map(|item| item.category.clone())
        .filter(|category| !category.trim().is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !document.category.trim().is_empty() && !restore_categories.contains(&document.category) {
        restore_categories.push(document.category.clone());
    }
    if !active && workspace.restore_category.trim().is_empty() {
        workspace.restore_category = document.category.clone();
    }
    ScrollArea::vertical()
        .id_salt(&document.id)
        .show(ui, |ui| {
            ui.add_space(6.0);
            theme::eyebrow(
                ui,
                &t(
                    lang,
                    if document.kind == Kind::Note {
                        "NOTE SÉCURISÉE"
                    } else {
                        "COMPTE"
                    },
                ),
                palette.accent_bright,
            );
            ui.label(
                RichText::new(&document.site)
                    .font(theme::bold(24.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(format!("{} · {}", t(lang, if document.kind == Kind::Note { "Note sécurisée" } else { "Compte" }), document.category))
                    .color(palette.dim),
            );
            if !document.tags.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &document.tags {
                        theme::badge(ui, tag, theme::tag_color(tag));
                    }
                });
            }
            ui.add_space(10.0);
            if writable && active {
                ui.horizontal_wrapped(|ui| {
                    if theme::pill_button(ui, &t(lang, "Modifier"), true).clicked() {
                        action = Some(WorkspaceAction::Edit(document.id.clone()));
                    }
                    if theme::pill_button(ui, &t(lang, "Mettre à la corbeille"), false).clicked(){
                        action = Some(WorkspaceAction::Trash(document.id.clone()));
                    }
                    if theme::pill_button(ui, &t(lang, "Fusionner avec un doublon…"), false)
                        .clicked()
                    {
                        workspace.merge_picker = true;
                    }
                    ui.menu_button(t(lang, "Exporter…"), |ui| {
                        for (label, markdown, secrets) in [
                            ("JSON (sans secrets)", false, false),
                            ("JSON (avec secrets)", false, true),
                            ("Markdown (sans secrets)", true, false),
                            ("Markdown (avec secrets)", true, true),
                        ] {
                            if ui.button(t(lang, label)).clicked() {
                                workspace.export_doc = Some(ExportForm {
                                    doc_id: document.id.clone(),
                                    markdown,
                                    include_secrets: secrets,
                                });
                                ui.close();
                            }
                        }
                    });
                });
                ui.add_space(8.0);
            } else if writable && !active {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t(lang, "Restaurer dans la catégorie"))
                            .font(theme::semibold(11.5))
                            .color(palette.dim),
                    );
                    egui::ComboBox::from_id_salt("restore-category")
                        .width(180.0)
                        .selected_text(if workspace.restore_category.trim().is_empty() {
                            t(lang, "Catégorie d’origine")
                        } else {
                            workspace.restore_category.clone()
                        })
                        .show_ui(ui, |ui| {
                            for category in &restore_categories {
                                ui.selectable_value(
                                    &mut workspace.restore_category,
                                    category.clone(),
                                    category,
                                );
                            }
                        });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if theme::pill_button(ui, &t(lang, "Restaurer le document"), true).clicked() {
                        action = Some(WorkspaceAction::RestoreTo(
                            document.id.clone(),
                            workspace.restore_category.clone(),
                        ));
                    }
                    if theme::pill_button(ui, &t(lang, "Supprimer définitivement"), false)
                        .clicked()
                    {
                        action = Some(WorkspaceAction::DeletePermanent(document.id.clone()));
                    }
                });
                ui.add_space(8.0);
            }
            if document.kind == Kind::Account {
                Frame::new()
                    .fill(palette.canvas)
                    .corner_radius(CornerRadius::same(16))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        if !document.username.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(t(lang, "Identifiant"))
                                        .font(theme::semibold(11.5))
                                        .color(palette.dim),
                                );
                                ui.label(RichText::new(&document.username).color(palette.text));
                                if theme::nav_link_icon(
                                    ui,
                                    Icon::Copy,
                                    &t(lang, "Copier l’identifiant"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(WorkspaceAction::Copy(Zeroizing::new(
                                        document.username.clone(),
                                    )));
                                }
                            });
                        }
                        if !document.url.is_empty() {
                            ui.label(RichText::new(&document.url).color(palette.accent_bright));
                        }
                        if !document.password.is_empty() {
                            let revealed = workspace
                                .reveal_until
                                .is_some_and(|until| until > Instant::now());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(t(lang, "Mot de passe"))
                                        .font(theme::semibold(11.5))
                                        .color(palette.dim),
                                );
                                ui.label(
                                    RichText::new(if revealed {
                                        document.password.as_str()
                                    } else {
                                        "••••••••"
                                    })
                                    .monospace()
                                    .color(palette.text),
                                );
                                if revealed {
                                    if theme::nav_link(ui, &t(lang, "Masquer"), false).clicked() {
                                        workspace.reveal_until = None;
                                        workspace.reveal_pending = false;
                                    }
                                } else if workspace.reveal_pending {
                                    if theme::nav_link(
                                        ui,
                                        &t(lang, "Confirmer l’affichage"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        workspace.reveal_pending = false;
                                        workspace.reveal_until = Some(Instant::now() + REVEAL_TIME);
                                    }
                                } else if theme::nav_link(ui, &t(lang, "Afficher 15 s"), false)
                                    .clicked()
                                {
                                    if workspace.confirm_reveal {
                                        workspace.reveal_pending = true;
                                    } else {
                                        workspace.reveal_until = Some(Instant::now() + REVEAL_TIME);
                                    }
                                }
                                if theme::nav_link_icon(
                                    ui,
                                    Icon::Copy,
                                    &t(lang, "Copier le mot de passe"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(WorkspaceAction::Copy(Zeroizing::new(
                                        document.password.clone(),
                                    )));
                                }
                            });
                            let strength = password_strength(&document.password);
                            let strength_color = match strength.score {
                                0..=2 => palette.error,
                                3..=4 => palette.orange,
                                _ => palette.mint,
                            };
                            ui.horizontal_wrapped(|ui| {
                                strength_bar(ui, strength.percent, strength_color);
                                ui.label(
                                    RichText::new(tf(
                                        lang,
                                        "Force : {} ({} %)",
                                        &[
                                            &t(lang, strength.label),
                                            &strength.percent.to_string(),
                                        ],
                                    ))
                                    .font(theme::semibold(11.0))
                                    .color(strength_color),
                                );
                            });
                            if writable
                                && active
                                && theme::nav_link(
                                    ui,
                                    &t(lang, "Générer un nouveau mot de passe"),
                                    false,
                                )
                                .clicked()
                            {
                                action = Some(WorkspaceAction::RegeneratePassword(document.id.clone()));
                            }
                            if let Some(days) = password_age_days(&document.modified_at) {
                                ui.label(
                                    RichText::new(tf(
                                        lang,
                                        "Âge du mot de passe : {} jour(s)",
                                        &[&days.to_string()],
                                    ))
                                    .font(theme::semibold(11.0))
                                    .color(if days >= 180 { palette.orange } else { palette.dim }),
                                );
                                if days >= 180 {
                                    ui.label(
                                        RichText::new(t(
                                            lang,
                                            "Mot de passe ancien : pensez à le changer.",
                                        ))
                                        .font(theme::semibold(11.0))
                                        .color(palette.orange),
                                    );
                                }
                            }
                        }
                        let totps = document.totp_list();
                        if !totps.is_empty() {
                            let seconds = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            for totp in &totps {
                                let icon = totp_icon_name(&document.totp_icon(&totp.secret));
                                if let Ok(code) = totp.code(seconds) {
                                    let code = Zeroizing::new(code);
                                    let remaining = totp.period - seconds % totp.period;
                                    let urgent = remaining <= 5;
                                    let bar_color = if urgent { palette.orange } else { palette.mint };
                                    ui.horizontal_wrapped(|ui| {
                                        if let Some(icon) = icon {
                                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                                            icons::paint(ui.painter(), rect, icon, palette.accent_bright);
                                        }
                                        if !totp.label.is_empty() {
                                            ui.label(
                                                RichText::new(&totp.label)
                                                    .font(theme::semibold(11.5))
                                                    .color(palette.muted),
                                            );
                                        }
                                        ui.label(
                                            RichText::new(code.as_str())
                                                .monospace()
                                                .font(theme::bold(18.0))
                                                .color(palette.mint),
                                        );
                                        ui.label(
                                            RichText::new(format!("{} s", remaining))
                                                .color(palette.dim),
                                        );
                                        if theme::nav_link(ui, &t(lang, "Copier le code TOTP"), false)
                                            .clicked()
                                        {
                                            action = Some(WorkspaceAction::Copy(code.clone()));
                                        }
                                    });
                                    totp_bar(ui, remaining as f32 / totp.period.max(1) as f32, bar_color);
                                }
                            }
                            if workspace.clock_skew.abs() >= 5 {
                                ui.label(
                                    RichText::new(tf(
                                        lang,
                                        "L’horloge système a changé de {} s : vérifiez l’heure avant d’utiliser le code TOTP.",
                                        &[&workspace.clock_skew.abs().to_string()],
                                    ))
                                    .font(theme::semibold(11.0))
                                    .color(palette.orange),
                                );
                            }
                        }
                    });
                ui.add_space(10.0);
            }
            let custom_fields = document.custom_fields();
            if !custom_fields.is_empty() {
                section(ui, lang, "Champs personnalisés");
                egui::Grid::new(("doc-custom", &document.id))
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        for (name, value) in &custom_fields {
                            ui.label(
                                RichText::new(name)
                                    .font(theme::semibold(11.5))
                                    .color(palette.muted),
                            );
                            ui.label(RichText::new(value).color(palette.text));
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
            }
            if !document.notes.is_empty() {
                ui.label(
                    RichText::new(&document.notes)
                        .color(palette.text)
                        .size(self::base_text(ui)),
                );
                ui.add_space(10.0);
            }
            ui.separator();
            ui.add_space(4.0);
            section(ui, lang, "Pièces jointes");
            if writable && active {
                ui.horizontal_wrapped(|ui| {
                    if theme::pill_button(ui, &t(lang, "Ajouter un fichier…"), false).clicked() {
                        action = Some(WorkspaceAction::AddAttachment(document.id.clone()));
                    }
                    if theme::pill_button(ui, &t(lang, "Importer des fichiers…"), false).clicked()
                    {
                        action = Some(WorkspaceAction::AddAttachments(document.id.clone()));
                    }
                });
                ui.label(
                    RichText::new(t(lang, "Glissez-déposez des fichiers ici."))
                        .font(theme::semibold(10.5))
                        .color(palette.dim),
                );
            }
            let attachments: Vec<_> = workspace.vault.attachments(&document).collect();
            if attachments.is_empty() {
                ui.label(RichText::new(t(lang, "Aucune pièce jointe")).color(palette.dim));
            }
            for (index, attachment) in attachments.into_iter().enumerate() {
                let (kind_icon, kind_label) = attachment_kind(&attachment.name);
                let key = format!("{}:{}:{}", document.id, index, attachment.name);
                ui.horizontal_wrapped(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), egui::Sense::hover());
                    icons::paint(ui.painter(), icon_rect, kind_icon, palette.muted);
                    ui.label(
                        RichText::new(tf(
                            lang,
                            "{} · {} octets",
                            &[&attachment.name, &attachment.size.to_string()],
                        ))
                        .color(palette.muted),
                    );
                    theme::badge(ui, &t(lang, kind_label), palette.accent_bright);
                    if theme::nav_link(ui, &t(lang, "Exporter en clair…"), false).clicked() {
                        action = Some(WorkspaceAction::ExportAttachment(
                            document.id.clone(),
                            index,
                        ));
                    }
                    if writable
                        && active
                        && theme::nav_link(ui, &t(lang, "Retirer"), false).clicked()
                    {
                        action = Some(WorkspaceAction::RemoveAttachment(
                            document.id.clone(),
                            index,
                        ));
                    }
                });
                if kind_label == "Image" {
                    if !workspace.previews.contains_key(&key)
                        && let Ok(bytes) = attachment.bytes()
                        && let Ok(image) = ::image::load_from_memory(&bytes)
                    {
                        let image = image.thumbnail(240, 160).to_rgba8();
                        let size = Vec2::new(image.width() as f32, image.height() as f32);
                        let texture = ui.ctx().load_texture(
                            &key,
                            eframe::egui::ColorImage::from_rgba_unmultiplied(
                                [image.width() as usize, image.height() as usize],
                                image.as_raw(),
                            ),
                            egui::TextureOptions::LINEAR,
                        );
                        workspace.previews.insert(key.clone(), (texture, size));
                    }
                    if let Some((texture, size)) = workspace.previews.get(&key) {
                        ui.add(
                            egui::Image::new((texture.id(), *size))
                                .corner_radius(CornerRadius::same(10)),
                        );
                        ui.add_space(4.0);
                    }
                }
            }
            ui.add_space(10.0);
            ui.separator();
            let history: Vec<_> = workspace
                .vault
                .history()
                .iter()
                .rev()
                .filter(|item| item.entry_id == document.id)
                .cloned()
                .collect();
            ui.label(
                RichText::new(t(lang, "Historique"))
                    .font(theme::semibold(15.0))
                    .color(palette.text),
            );
            if history.is_empty() {
                ui.label(RichText::new(t(lang, "Aucune version")).color(palette.dim));
            }
            for item in history {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            item.timestamp,
                            t(lang, history_label(&item.action))
                        ))
                        .color(palette.muted),
                    );
                    if writable
                        && active
                        && theme::nav_link(ui, &t(lang, "Restaurer cette version"), false).clicked()
                    {
                        workspace.history_preview = Some(item.id.clone());
                    }
                });
            }
        });
    action
}

fn base_text(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map_or(14.0, |font| font.size)
}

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
        action => action,
    }
}

fn strength_bar(ui: &mut Ui, percent: u8, color: Color32) {
    let palette = theme::palette_of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(120.0, 6.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(3), palette.border);
    let width = rect.width() * f32::from(percent.min(100)) / 100.0;
    if width > 0.5 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(width, rect.height())),
            CornerRadius::same(3),
            color,
        );
    }
}

fn totp_bar(ui: &mut Ui, fraction: f32, color: Color32) {
    let palette = theme::palette_of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 4.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(2), palette.border);
    let width = rect.width() * fraction.clamp(0.0, 1.0);
    if width > 0.5 {
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(width, rect.height())),
            CornerRadius::same(2),
            color,
        );
    }
}

fn attachment_kind(name: &str) -> (Icon, &'static str) {
    let extension = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" => (Icon::Image, "Image"),
        "pdf" => (Icon::File, "PDF"),
        "txt" | "md" | "log" | "csv" => (Icon::Note, "Texte"),
        "zip" | "rar" | "7z" | "tar" | "gz" => (Icon::Archive, "Archive"),
        "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" => {
            (Icon::Note, "Document")
        }
        _ => (Icon::File, "Autre"),
    }
}

const TOTP_ICONS: [(&str, &str); 5] = [
    ("", "Aucune"),
    ("shield", "Bouclier"),
    ("lock", "Cadenas"),
    ("star", "Favori"),
    ("note", "Note"),
];

fn totp_icon_label(code: &str) -> &'static str {
    TOTP_ICONS
        .iter()
        .find(|(value, _)| *value == code)
        .map_or("Aucune", |(_, label)| label)
}

fn totp_icon_name(code: &str) -> Option<Icon> {
    match code {
        "shield" => Some(Icon::Shield),
        "lock" => Some(Icon::Lock),
        "star" => Some(Icon::Star),
        "note" => Some(Icon::Note),
        _ => None,
    }
}

fn editor(
    ui: &mut Ui,
    lang: &str,
    document: &mut Document,
    custom_fields: &mut Vec<(String, String)>,
    spell_results: &mut Option<Vec<String>>,
    spell_french: &mut bool,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    ScrollArea::vertical().show(ui, |ui| {
        screen_title(
            ui,
            lang,
            match document.kind {
                Kind::Note => "NOTE SÉCURISÉE",
                Kind::Account => "COMPTE",
            },
            match document.kind {
                Kind::Note => "Note sécurisée",
                Kind::Account => "Compte",
            },
        );
        ui.add_space(10.0);
        field(ui, &t(lang, "Titre"), &mut document.site, false);
        if document.kind == Kind::Account {
            field(ui, &t(lang, "Identifiant"), &mut document.username, false);
            if theme::nav_link(ui, &t(lang, "Générer un identifiant fictif"), false).clicked()
                && let Ok((username, email)) = generate_identity()
            {
                document.username = username;
                if document.notes.trim().is_empty() {
                    document.notes = format!("{} : {email}", t(lang, "Adresse fictive"));
                }
            }
            field(ui, &t(lang, "Adresse web"), &mut document.url, false);
            ui.label(
                RichText::new(t(lang, "Mot de passe"))
                    .font(theme::semibold(12.0))
                    .color(palette.muted),
            );
            input(ui, &mut document.password, "", true, 360.0);
            if !document.password.is_empty() {
                let strength = password_strength(&document.password);
                let strength_color = match strength.score {
                    0..=2 => palette.error,
                    3..=4 => palette.orange,
                    _ => palette.mint,
                };
                ui.horizontal_wrapped(|ui| {
                    strength_bar(ui, strength.percent, strength_color);
                    ui.label(
                        RichText::new(tf(
                            lang,
                            "Force : {} ({} %)",
                            &[&t(lang, strength.label), &strength.percent.to_string()],
                        ))
                        .font(theme::semibold(11.0))
                        .color(strength_color),
                    );
                });
                if let Some(days) = password_age_days(&document.modified_at) {
                    ui.label(
                        RichText::new(tf(
                            lang,
                            "Âge du mot de passe : {} jour(s)",
                            &[&days.to_string()],
                        ))
                        .font(theme::semibold(11.0))
                        .color(if days >= 180 {
                            palette.orange
                        } else {
                            palette.dim
                        }),
                    );
                }
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if theme::nav_link(ui, &t(lang, "Générer un mot de passe"), false).clicked()
                    && let Ok(password) = generate_password_with(&PasswordOptions::default())
                {
                    document.password.zeroize();
                    document.password = password;
                }
                if theme::nav_link(ui, &t(lang, "Générateur…"), false).clicked() {
                    action = Some(WorkspaceAction::OpenGenerator);
                }
                ui.menu_button(t(lang, "Générer une phrase de passe"), |ui| {
                    for (language, name) in [
                        (Wordlist::French, "6 mots en français"),
                        (Wordlist::English, "6 mots en anglais"),
                    ] {
                        if ui.button(t(lang, name)).clicked() {
                            match generate_passphrase(6, language) {
                                Ok(password) => {
                                    document.password.zeroize();
                                    document.password = password;
                                    ui.close();
                                }
                                Err(error) => {
                                    ui.label(error.to_string());
                                }
                            }
                        }
                    }
                });
            });
            ui.add_space(8.0);
            ui.collapsing(t(lang, "Codes TOTP"), |ui| {
                let mut totps = document.totp_list();
                let mut remove = None;
                for (index, totp) in totps.iter_mut().enumerate() {
                    let old_secret = totp.secret.clone();
                    let mut icon = document.totp_icon(&old_secret);
                    ui.group(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{} {}", t(lang, "Code"), index + 1))
                                    .font(theme::semibold(12.0))
                                    .color(palette.muted),
                            );
                            if theme::nav_link(ui, &t(lang, "Retirer"), false).clicked() {
                                remove = Some(index);
                            }
                        });
                        field(ui, &t(lang, "Étiquette du code"), &mut totp.label, false);
                        field(
                            ui,
                            &t(lang, "Clé Base32 ou lien otpauth"),
                            &mut totp.secret,
                            true,
                        );
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt(("totp-algorithm", index))
                                .selected_text(&totp.algorithm)
                                .show_ui(ui, |ui| {
                                    for name in ["SHA1", "SHA256", "SHA512"] {
                                        ui.selectable_value(
                                            &mut totp.algorithm,
                                            name.to_owned(),
                                            name,
                                        );
                                    }
                                });
                            ui.selectable_value(&mut totp.digits, 6, t(lang, "6 chiffres"));
                            ui.selectable_value(&mut totp.digits, 8, t(lang, "8 chiffres"));
                            ui.add(
                                egui::DragValue::new(&mut totp.period)
                                    .range(15..=120)
                                    .suffix(" s"),
                            );
                            egui::ComboBox::from_id_salt(("totp-icon", index))
                                .selected_text(t(lang, totp_icon_label(&icon)))
                                .show_ui(ui, |ui| {
                                    for (code, label) in TOTP_ICONS {
                                        ui.selectable_value(
                                            &mut icon,
                                            code.to_owned(),
                                            t(lang, label),
                                        );
                                    }
                                });
                        });
                    });
                    if icon != document.totp_icon(&totp.secret) || old_secret != totp.secret {
                        if !old_secret.is_empty() {
                            document.set_totp_icon(&old_secret, "");
                        }
                        if !totp.secret.is_empty() {
                            document.set_totp_icon(&totp.secret, &icon);
                        }
                    }
                }
                if let Some(index) = remove {
                    totps.remove(index);
                }
                if theme::nav_link(ui, &t(lang, "Ajouter un code TOTP"), false).clicked() {
                    totps.push(Totp::from_secret(String::new()));
                }
                document.set_totp_list(&totps);
            });
        }
        ui.add_space(6.0);
        field(ui, &t(lang, "Catégorie"), &mut document.category, false);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut document.favorite, t(lang, "Favori"));
            ui.checkbox(&mut document.pinned, t(lang, "Épinglé"));
        });
        ui.add_space(4.0);
        ui.collapsing(t(lang, "Étiquettes"), |ui| {
            let mut remove = None;
            for (index, tag) in document.tags.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    input(ui, tag, "", false, 200.0);
                    if theme::nav_link(ui, &t(lang, "Retirer"), false).clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                document.tags.remove(index).zeroize();
            }
            if document.tags.len() < 100
                && theme::nav_link(ui, &t(lang, "Ajouter une étiquette"), false).clicked()
            {
                document.tags.push(String::new());
            }
            ui.label(
                RichText::new(t(
                    lang,
                    "Utilisez / pour hiérarchiser les étiquettes (ex. banque/carte).",
                ))
                .font(theme::semibold(10.5))
                .color(palette.dim),
            );
        });
        ui.add_space(4.0);
        ui.collapsing(t(lang, "Champs personnalisés"), |ui| {
            let mut remove = None;
            for (index, (name, value)) in custom_fields.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    input(ui, name, &t(lang, "Nom du champ"), false, 150.0);
                    input(ui, value, &t(lang, "Valeur"), false, 220.0);
                    if theme::nav_link(ui, &t(lang, "Retirer"), false).clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(index) = remove {
                custom_fields.remove(index);
            }
            if theme::nav_link(ui, &t(lang, "Ajouter un champ"), false).clicked() {
                custom_fields.push((String::new(), String::new()));
            }
        });
        if document.kind == Kind::Note {
            ui.add_space(4.0);
            ui.collapsing(t(lang, "Modèles de notes"), |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, title, notes, category) in note_templates() {
                        if theme::nav_link(ui, &t(lang, name), false).clicked() {
                            document.site = title.to_owned();
                            document.notes = notes.to_owned();
                            document.category = category.to_owned();
                        }
                    }
                });
            });
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "Notes"))
                    .font(theme::semibold(12.0))
                    .color(palette.muted),
            );
            ui.label(
                RichText::new(tf(
                    lang,
                    "{} caractères",
                    &[&document.notes.chars().count().to_string()],
                ))
                .font(theme::semibold(10.5))
                .color(palette.dim),
            );
        });
        input_multiline(ui, &mut document.notes, 520.0, 5);
        ui.horizontal_wrapped(|ui| {
            if theme::nav_link(ui, &t(lang, "Vérifier l’orthographe"), false).clicked() {
                let language = if *spell_french {
                    Wordlist::French
                } else {
                    Wordlist::English
                };
                *spell_results = Some(spellcheck(&document.notes, language));
            }
            ui.selectable_value(spell_french, true, t(lang, "Français"));
            ui.selectable_value(spell_french, false, t(lang, "Anglais"));
            ui.label(
                RichText::new(t(lang, "Vérification locale, hors ligne"))
                    .font(theme::semibold(10.5))
                    .color(palette.dim),
            );
        });
        if let Some(words) = spell_results.as_ref() {
            if words.is_empty() {
                ui.label(
                    RichText::new(t(lang, "Aucune faute détectée."))
                        .font(theme::semibold(11.0))
                        .color(palette.mint),
                );
            } else {
                ui.label(
                    RichText::new(tf(
                        lang,
                        "Mots inconnus : {}",
                        &[&truncate_chars(&words.join(", "), 200)],
                    ))
                    .font(theme::semibold(11.0))
                    .color(palette.orange),
                );
            }
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if theme::pill_button(ui, &t(lang, "Enregistrer"), true).clicked() {
                action = Some(WorkspaceAction::Save);
            }
            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                action = Some(WorkspaceAction::Cancel);
            }
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_editor_and_document_render_without_a_native_window() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("screen-test.pmvault");
        let ctx = Context::default();
        let mut desktop = Desktop::new(Ok(path.clone()), &ctx);
        let frame = |desktop: &mut Desktop| {
            let output = ctx.run(egui::RawInput::default(), |ctx| desktop.render(ctx));
            assert!(!output.shapes.is_empty());
        };
        frame(&mut desktop);

        let vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        desktop.workspace = Some(Workspace::new(vault));
        desktop.handle(&ctx, WorkspaceAction::New(Kind::Note));
        let document = desktop.workspace.as_mut().unwrap().edit.as_mut().unwrap();
        document.site = "Note fictive".into();
        document.notes = "Contenu de test".into();
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::Save);
        assert!(desktop.status.is_none());
        frame(&mut desktop);
        assert_eq!(desktop.workspace.as_ref().unwrap().vault.entries().len(), 1);
        // Statistics show when nothing is selected, in compact single-pane mode.
        desktop.workspace.as_mut().unwrap().selection = None;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().selection = Some(
            desktop.workspace.as_ref().unwrap().vault.entries()[0]
                .id
                .clone(),
        );
        frame(&mut desktop);
        desktop.settings.compact_mode = true;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().selection = None;
        frame(&mut desktop);
        desktop.settings.compact_mode = false;
        // Right-to-left language shapes text and mirrors the layout.
        desktop.settings.language = "ar".into();
        desktop.refresh_language_and_palette(&ctx);
        frame(&mut desktop);
        // Command palette renders over the workspace.
        desktop.palette_open = true;
        frame(&mut desktop);
        desktop.palette_open = false;
        desktop.settings.language = "fr".into();
        desktop.refresh_language_and_palette(&ctx);
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Settings));
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Backups));
        frame(&mut desktop);
        // New dialogs, export forms and temporary read-only render headlessly.
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Documents));
        let id = desktop.workspace.as_ref().unwrap().vault.entries()[0]
            .id
            .clone();
        desktop.workspace.as_mut().unwrap().selection = Some(id.clone());
        desktop.workspace.as_mut().unwrap().conflict = true;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().conflict = false;
        desktop.workspace.as_mut().unwrap().merge_picker = true;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().merge_picker = false;
        desktop.workspace.as_mut().unwrap().rename_open = true;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().rename_open = false;
        desktop.workspace.as_mut().unwrap().export_doc = Some(ExportForm {
            doc_id: id.clone(),
            markdown: true,
            include_secrets: false,
        });
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().export_doc = None;
        desktop.workspace.as_mut().unwrap().export_vault = Some(ExportVaultForm {
            destination: path.with_extension("export.pmvault"),
            password: Zeroizing::new("test-password-123".into()),
            confirmation: Zeroizing::new("test-password-123".into()),
        });
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().export_vault = None;
        let history = desktop
            .workspace
            .as_ref()
            .unwrap()
            .vault
            .history()
            .first()
            .map(|item| item.id.clone());
        desktop.workspace.as_mut().unwrap().history_preview = history;
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().history_preview = None;
        desktop.handle(&ctx, WorkspaceAction::ToggleReadOnly);
        assert!(
            desktop
                .workspace
                .as_ref()
                .unwrap()
                .vault
                .is_temporary_read_only()
        );
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::ToggleReadOnly);
        assert!(!desktop.workspace.as_ref().unwrap().vault.is_read_only());
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Backups));
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::Lock);
        frame(&mut desktop);
        assert!(desktop.workspace.is_none());
        assert!(desktop.locked.password.is_empty());
    }

    #[test]
    fn new_backup_report_generator_and_editor_views_render() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new-views.pmvault");
        let ctx = Context::default();
        let mut desktop = Desktop::new(Ok(path.clone()), &ctx);
        let frame = |desktop: &mut Desktop| {
            let output = ctx.run(egui::RawInput::default(), |ctx| desktop.render(ctx));
            assert!(!output.shapes.is_empty());
        };
        let vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        desktop.workspace = Some(Workspace::new(vault));

        let mut entry = Document::new(Kind::Account);
        entry.site = "Service".into();
        entry.username = "alice".into();
        entry.password = "fixture-password-123!".into();
        entry.notes = "note avec xyzzyq".into();
        entry.set_totp_list(&[
            Totp {
                secret: "JBSWY3DPEHPK3PXP".into(),
                algorithm: "SHA1".into(),
                digits: 6,
                period: 30,
                label: "Principal".into(),
            },
            Totp {
                secret: "GEZDGNBVGY3TQOJQ".into(),
                algorithm: "SHA256".into(),
                digits: 8,
                period: 60,
                label: "Secours".into(),
            },
        ]);
        entry.set_totp_icon("JBSWY3DPEHPK3PXP", "shield");
        let id = entry.id.clone();
        desktop
            .workspace
            .as_mut()
            .unwrap()
            .vault
            .save_document(entry)
            .unwrap();

        // Backups screen with a valid backup, an invalid file and profile selector.
        let backup = desktop
            .workspace
            .as_mut()
            .unwrap()
            .vault
            .create_backup("manual")
            .unwrap()
            .unwrap();
        let backup_dir = path.parent().unwrap().join("kitten-backups");
        std::fs::write(
            backup_dir.join("vault_bad_20200101_000000_000000_00000000.pmvault"),
            b"{\"version\":9}",
        )
        .unwrap();
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Backups));
        desktop.workspace.as_mut().unwrap().backup_oldest_first = true;
        desktop.options.backup_schedule = "daily".into();
        desktop.settings.backup_retention = 5;
        desktop.workspace.as_mut().unwrap().last_schedule_check =
            Instant::now() - Duration::from_secs(120);
        frame(&mut desktop);
        assert!(
            desktop
                .workspace
                .as_ref()
                .unwrap()
                .vault
                .list_backups()
                .len()
                >= 2
        );
        desktop.handle(
            &ctx,
            WorkspaceAction::TestBackup(backup.clone(), "Synthetic".into()),
        );
        assert!(desktop.workspace.as_ref().unwrap().backup_test.is_some());
        frame(&mut desktop);
        desktop
            .workspace
            .as_mut()
            .unwrap()
            .backup_test
            .as_mut()
            .unwrap()
            .password = Zeroizing::new("fixture-password-only".into());
        desktop.handle(&ctx, WorkspaceAction::SubmitBackupTest);
        assert!(desktop.workspace.as_ref().unwrap().backup_test.is_none());
        assert!(
            desktop.status.as_ref().is_some_and(|(_, error)| !error),
            "status: {:?}",
            desktop.status
        );
        frame(&mut desktop);
        desktop.handle(
            &ctx,
            WorkspaceAction::RestoreBackup(backup.clone(), "Synthetic".into()),
        );
        assert!(matches!(
            desktop.workspace.as_ref().unwrap().confirm,
            Some(ConfirmAction::RestoreBackup(_, _, _, _))
        ));
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::CancelConfirm);
        desktop.handle(&ctx, WorkspaceAction::ExportCsv);
        assert!(matches!(
            desktop.workspace.as_ref().unwrap().confirm,
            Some(ConfirmAction::ExportCsv)
        ));
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::CancelConfirm);

        // Report with motif filter and text filter.
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Documents));
        desktop.handle(&ctx, WorkspaceAction::ToggleReport);
        desktop.workspace.as_mut().unwrap().report_motif = ReportMotif::Weak;
        desktop.workspace.as_mut().unwrap().report_filter = "Service".into();
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().report_motif = ReportMotif::Breach;
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::ToggleReport);

        // Editor with multiple TOTP codes, spell results and note templates.
        desktop.handle(&ctx, WorkspaceAction::Edit(id.clone()));
        desktop.workspace.as_mut().unwrap().spell_results = Some(vec!["xyzzyq".into()]);
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::Cancel);
        desktop.handle(&ctx, WorkspaceAction::New(Kind::Note));
        desktop.workspace.as_mut().unwrap().spell_french = false;
        frame(&mut desktop);
        desktop.handle(&ctx, WorkspaceAction::Cancel);

        // Generator dialog with temporary history.
        desktop.handle(&ctx, WorkspaceAction::OpenGenerator);
        assert!(desktop.workspace.as_ref().unwrap().generator.is_some());
        desktop
            .workspace
            .as_mut()
            .unwrap()
            .generator
            .as_mut()
            .unwrap()
            .remember("fixture-secret-123!");
        frame(&mut desktop);
        desktop.workspace.as_mut().unwrap().generator = None;
        frame(&mut desktop);

        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Settings));
        desktop.options_draft.backup_schedule = "weekly".into();
        assert_eq!(desktop.options.backup_schedule, "daily");
        frame(&mut desktop);
    }

    #[test]
    fn backup_password_dialog_title_fits_common_sizes_in_all_languages() {
        fn text_rect(shape: &egui::Shape, label: &str) -> Option<egui::Rect> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.galley.rect.translate(text.pos.to_vec2()))
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_rect(shape, label)),
                _ => None,
            }
        }

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("layout.pmvault");
        let vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        let ctx = Context::default();
        let mut desktop = Desktop::new(Ok(path.clone()), &ctx);
        desktop.workspace = Some(Workspace::new(vault));
        desktop.handle(&ctx, WorkspaceAction::Show(Screen::Backups));
        desktop.handle(&ctx, WorkspaceAction::TestBackup(path, "Synthetic".into()));

        for (language, _) in LANGUAGES {
            desktop.settings.language = language.into();
            desktop.refresh_language_and_palette(&ctx);
            for size in [[760.0, 580.0], [1120.0, 780.0], [1920.0, 1080.0]] {
                let area =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0], size[1]));
                let frame = |desktop: &mut Desktop| {
                    ctx.run(
                        egui::RawInput {
                            screen_rect: Some(area),
                            ..Default::default()
                        },
                        |ctx| desktop.render(ctx),
                    )
                };
                let _ = frame(&mut desktop);
                let output = frame(&mut desktop);
                let title = t(language, "Tester la restauration");
                let title_rect = output
                    .shapes
                    .iter()
                    .find_map(|clipped| {
                        let rect = text_rect(&clipped.shape, &title)?;
                        clipped.clip_rect.intersects(rect).then_some(rect)
                    })
                    .unwrap_or_else(|| panic!("Titre du dialogue absent ({language}, {size:?})"));
                assert!(
                    area.contains_rect(title_rect),
                    "{language}, {size:?}: {title_rect:?}"
                );
            }
        }
    }

    #[test]
    fn dropped_image_is_previewed_only_when_the_document_is_interactive() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("drop.pmvault");
        let image = folder.path().join("example.png");
        ::image::RgbaImage::from_pixel(20, 12, ::image::Rgba([10, 20, 30, 255]))
            .save(&image)
            .unwrap();
        let ctx = Context::default();
        let mut desktop = Desktop::new(Ok(path.clone()), &ctx);
        let mut vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        let mut account = Document::new(Kind::Account);
        account.site = "Compte fictif".into();
        let id = account.id.clone();
        vault.save_document(account).unwrap();
        desktop.workspace = Some(Workspace::new(vault));
        desktop.workspace.as_mut().unwrap().selection = Some(id);

        let dropped = || egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(image.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let count = |desktop: &Desktop| {
            let vault = &desktop.workspace.as_ref().unwrap().vault;
            vault.attachments(&vault.entries()[0]).count()
        };
        desktop.handle(&ctx, WorkspaceAction::TestBackup(path, "Synthetic".into()));
        let _ = ctx.run(dropped(), |ctx| desktop.render(ctx));
        assert_eq!(count(&desktop), 0);

        desktop.handle(&ctx, WorkspaceAction::CancelBackupTest);
        let _ = ctx.run(dropped(), |ctx| desktop.render(ctx));
        assert_eq!(count(&desktop), 1);
        let _ = ctx.run(egui::RawInput::default(), |ctx| desktop.render(ctx));
        let previews = &desktop.workspace.as_ref().unwrap().previews;
        let sizes: Vec<_> = previews
            .values()
            .map(|(texture, _)| texture.size())
            .collect();
        assert_eq!(sizes, [[240, 144]]);
    }

    #[test]
    fn native_dialog_resets_activity_to_prevent_spurious_lock() {
        let folder = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let path = folder.path().join("dialog-activity.pmvault");
        let vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        let mut workspace = Workspace::new(vault);
        let settings = Settings::default();
        workspace.last_activity = Instant::now() - Duration::from_secs(30 * 60);
        workspace.previous_frame = SystemTime::now() - Duration::from_secs(30);
        workspace.after_native_dialog();
        workspace.last_session_check = Some(Instant::now());
        assert!(!workspace.should_lock(&ctx, &settings));

        workspace.last_activity = Instant::now() - Duration::from_secs(30 * 60);
        workspace.previous_frame = SystemTime::now() - Duration::from_secs(30);
        workspace.last_session_check = Some(Instant::now());
        assert!(workspace.should_lock(&ctx, &settings));
    }

    #[test]
    fn closing_window_with_open_draft_asks_for_confirmation() {
        let folder = tempfile::tempdir().unwrap();
        let ctx = Context::default();
        let path = folder.path().join("close-confirm.pmvault");
        let mut desktop = Desktop::new(Ok(path.clone()), &ctx);
        let vault = Vault::create(&path, "Synthetic", "fixture-password-only").unwrap();
        desktop.workspace = Some(Workspace::new(vault));
        desktop.handle(&ctx, WorkspaceAction::New(Kind::Note));
        desktop.palette_open = true;
        assert!(desktop.workspace.as_ref().unwrap().edit.is_some());

        let close_input = || {
            let mut input = egui::RawInput::default();
            input.viewports.insert(
                egui::ViewportId::ROOT,
                egui::ViewportInfo {
                    events: vec![egui::ViewportEvent::Close],
                    focused: Some(true),
                    ..Default::default()
                },
            );
            input
        };
        let output = ctx.run(close_input(), |ctx| desktop.render(ctx));
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(commands.contains(&egui::ViewportCommand::CancelClose));
        assert!(!desktop.palette_open);
        assert!(desktop.workspace.as_ref().unwrap().close_confirm);
        assert!(desktop.workspace.as_ref().unwrap().edit.is_some());

        desktop.handle(&ctx, WorkspaceAction::CancelClose);
        assert!(!desktop.workspace.as_ref().unwrap().close_confirm);
        assert!(desktop.workspace.as_ref().unwrap().edit.is_some());

        desktop.workspace.as_mut().unwrap().close_confirm = true;
        let _ = ctx.run(egui::RawInput::default(), |ctx| desktop.render(ctx));
        desktop.handle(&ctx, WorkspaceAction::ConfirmClose);
        assert!(desktop.workspace.as_ref().unwrap().edit.is_none());
        assert!(!desktop.workspace.as_ref().unwrap().close_confirm);
        let output = ctx.run(close_input(), |ctx| desktop.render(ctx));
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(!commands.contains(&egui::ViewportCommand::CancelClose));
    }

    #[test]
    fn unlock_lockout_persists_across_restarts_and_clears_after_success() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("lockout.pmvault");
        let (mut locked, error) = Locked::new(path.clone());
        assert!(error.is_none());
        for _ in 0..3 {
            locked.record_failure();
        }
        let (restarted, _) = Locked::new(path.clone());
        assert_eq!(restarted.failures, 3);
        assert!(restarted.retry_at.is_none());

        locked.record_failure();
        locked.record_failure();
        assert_eq!(locked.failures, 5);
        assert!(locked.retry_at.is_some());
        let (mut restarted, _) = Locked::new(path.clone());
        assert_eq!(restarted.failures, 5);
        assert!(
            restarted
                .retry_at
                .is_some_and(|retry| retry > Instant::now())
        );

        restarted.clear_failures();
        let (cleared, _) = Locked::new(path.clone());
        assert_eq!(cleared.failures, 0);
        assert!(cleared.retry_at.is_none());
        assert!(!lockout_path(&path).exists());

        let expired_at = unix_now_ms().saturating_sub(1_000);
        std::fs::write(
            lockout_path(&path),
            format!("{{\"failures\":5,\"retry_until_ms\":{expired_at}}}"),
        )
        .unwrap();
        let (expired, _) = Locked::new(path);
        assert_eq!(expired.failures, 0);
        assert!(expired.retry_at.is_none());
    }

    #[test]
    fn export_writes_replace_targets_atomically() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("export.txt");
        std::fs::write(&path, b"ancien").unwrap();
        write_atomic(&path, b"nouveau").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"nouveau");
        let missing = folder.path().join("missing").join("export.txt");
        assert!(write_atomic(&missing, b"x").is_err());
    }

}
