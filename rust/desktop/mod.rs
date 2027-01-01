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
    CsvStatus, CustomField, Document, FieldKind, Kind, LANGUAGES, LabelField, PasswordOptions,
    ProfileBook, ProfileStyle, SavedFilters, SearchQuery, Settings, TRASH_RETENTION_DAYS,
    TemplateStore, Totp, TrendStore, Vault, VaultError, VaultFile, Wordlist, changed_fields,
    diagnostics,
    export::{ExportFormat, export_document},
    export_accounts_csv, export_bitwarden_json, export_keepass_csv, generate_identity,
    generate_passphrase, generate_password_with, generate_recovery_key, known_breach, migrate_v7,
    passphrase_entropy, password_age_days, password_strength, spellcheck,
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
const HARD_LOCK_FAILURE_LIMIT: u8 = 10;
const HARD_LOCK_DELAY: Duration = Duration::from_secs(300);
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
        Some(_) => (failures, None),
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
        if self.failures >= HARD_LOCK_FAILURE_LIMIT {
            self.retry_at = Some(Instant::now() + HARD_LOCK_DELAY);
        } else if self.failures >= UNLOCK_FAILURE_LIMIT {
            self.retry_at = Some(Instant::now() + UNLOCK_DELAY);
        }
        save_lockout(&self.path, self.failures, self.retry_at);
    }

    fn clear_failures(&mut self) {
        self.failures = 0;
        self.retry_at = None;
        save_lockout(&self.path, 0, None);
    }

    /// Clears only the waiting period. The failure count stays until a successful unlock.
    fn clear_retry(&mut self) {
        self.retry_at = None;
        save_lockout(&self.path, self.failures, None);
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

struct VerifyForm {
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
    custom_fields: Vec<CustomField>,
    fx: FeatureState,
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
    verify_form: Option<VerifyForm>,
    report_motif: ReportMotif,
    report_filter: String,
    generator: Option<GeneratorForm>,
    spell_results: Option<Vec<String>>,
    spell_french: bool,
    last_schedule_check: Instant,
}

impl Workspace {
    fn new(mut vault: Vault) -> Self {
        let settings_path = Settings::path_for(vault.path());
        let mut fx = FeatureState::load(
            vault.path(),
            &settings_path,
            &ProfileBook::load(&ProfileBook::path_for(&settings_path)),
        );
        kitten_vault::templates::migrate_legacy_to_vault(&mut vault, &fx.templates_path);
        fx.templates = kitten_vault::TemplateStore {
            templates: vault.templates(),
        };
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
            fx,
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
            verify_form: None,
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
            || self.verify_form.is_some()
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
        let dialog_or_editor = self.modal_open() || self.edit.is_some();
        ctx.input(|input| {
            if input.focused && !input.events.is_empty() {
                self.last_activity = Instant::now();
            }
            (settings.lock_on_minimize && input.viewport().minimized == Some(true))
                || (input.key_pressed(egui::Key::Escape)
                    && !dialog_or_editor
                    && self.confirm.is_none()
                    && self.backup_test.is_none()
                    && self.verify_form.is_none()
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
    BulkTrash(Vec<String>),
    BulkMove(Vec<String>, String),
    BulkTag(Vec<String>, String),
    RequestBulkExport(Vec<String>),
    BulkExport {
        destination: PathBuf,
        profile: String,
        password: Zeroizing<String>,
        ids: Vec<String>,
    },
    ImportDocuments(Vec<Document>, String),
    ScanQr(bool),
    LoadRestoreCatalog {
        path: PathBuf,
        profile: String,
        password: Zeroizing<String>,
    },
    RestoreSelected {
        path: PathBuf,
        profile: String,
        password: Zeroizing<String>,
        ids: Vec<String>,
    },
    RestoreFields(String, Vec<String>),
    PurgeBackups(usize, u64),
    TestLatestBackup,
    SecureDelete(PathBuf),
    PurgeAudit,
    ExportAudit,
    VerifyVault,
    SubmitVerifyVault,
    CancelVerifyVault,
    ExportPortable(Vec<String>, PortableFormat),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PortableFormat {
    BitwardenJson,
    KeepassCsv,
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
    style: ProfileStyle,
}

impl ProfileForm {
    fn new() -> Self {
        Self {
            mode: ProfileMode::Create,
            name: String::new(),
            previous: Zeroizing::default(),
            password: Zeroizing::default(),
            confirmation: Zeroizing::default(),
            style: ProfileStyle::default(),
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
        if self.mode != ProfileMode::Password {
            let name = if self.name.trim().is_empty() {
                "—"
            } else {
                self.name.as_str()
            };
            let heading = tf(lang, "Avatar et couleur du profil « {} »", &[name]);
            ui.label(
                RichText::new(heading)
                    .font(theme::semibold(12.0))
                    .color(palette.muted),
            );
            let avatar = field(ui, &t(lang, "Avatar"), &mut self.style.avatar, false);
            if avatar.changed() {
                self.style.avatar = self.style.clean_avatar();
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t(lang, "Accent")).color(palette.muted));
                for (code, label) in ACCENTS {
                    let swatch = theme::palette(palette.dark, code).accent_bright;
                    let selected = self.style.color == code;
                    if ui
                        .selectable_label(selected, RichText::new(t(lang, label)).color(swatch))
                        .clicked()
                    {
                        self.style.color = code.to_owned();
                    }
                }
            });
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
            if !self.password.is_empty() {
                let strength = password_strength(&self.password);
                let color = match strength.score {
                    0..=2 => palette.error,
                    3..=4 => palette.orange,
                    _ => palette.mint,
                };
                ui.horizontal_wrapped(|ui| {
                    strength_bar(ui, strength.percent, color);
                    ui.label(
                        RichText::new(tf(
                            lang,
                            "Force : {} ({} %)",
                            &[&t(lang, strength.label), &strength.percent.to_string()],
                        ))
                        .font(theme::semibold(11.0))
                        .color(color),
                    );
                });
            }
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
    style_key: (bool, String, u64, String, bool, bool),
    style_applied: bool,
    backdrop: Option<egui::TextureHandle>,
    backdrop_key: String,
    window_fitted: bool,
    shortcuts: Shortcuts,
    palette_open: bool,
    palette_quick: bool,
    palette_query: String,
    palette_index: usize,
    palette_focus: bool,
    profile_book: ProfileBook,
    profile_book_path: PathBuf,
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
    capture_protection: Option<bool>,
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
        let profile_book_path = ProfileBook::path_for(&settings_path);
        let profile_book = ProfileBook::load(&profile_book_path);
        let (shortcuts, shortcuts_warning) = Shortcuts::load(&Shortcuts::path_for(&settings_path));
        let palette = theme::palette(settings.resolved_dark(system_dark(ctx)), &settings.accent);
        let language = settings.resolved_language();
        let style_key = (
            palette.dark,
            settings.accent.clone(),
            settings.font_size,
            language.to_owned(),
            settings.high_contrast,
            settings.prefers_reduced_motion(),
        );
        let draft = settings.clone();
        let options_path = Options::path_for(&settings_path);
        let options = Options::load(&options_path);
        let options_draft = options.clone();
        let window_path = window_state::path_for(&path);
        let window_saved = window_state::load(&window_path);
        let (mut locked, error) = Locked::new(path.clone());
        if settings.remember_last_profile {
            if let Some(last) = profile_book.last_profile(&path).map(str::to_owned) {
                if locked.names.iter().any(|name| *name == last) {
                    locked.selected = last;
                }
            }
        }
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
            palette_quick: false,
            palette_query: String::new(),
            palette_index: 0,
            palette_focus: false,
            profile_book,
            profile_book_path,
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
            capture_protection: None,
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
            self.profile_book_path = ProfileBook::path_for(&self.settings_path);
            self.profile_book = ProfileBook::load(&self.profile_book_path);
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
        let (mut locked, error) = Locked::new(path.clone());
        if self.settings.remember_last_profile {
            if let Some(last) = self.profile_book.last_profile(&path).map(str::to_owned) {
                if locked.names.iter().any(|name| *name == last) {
                    locked.selected = last;
                }
            }
        }
        self.locked = locked;
        self.status = error.map(|message| (message, true));
        self.apply_style_if_needed(ctx);
    }

    /// Applies or removes the Windows capture exclusion when the setting changes.
    fn apply_capture_protection(&mut self, frame: &eframe::Frame) {
        let wanted = cfg!(windows) && self.settings.screenshot_protection;
        if self.capture_protection == Some(wanted) {
            return;
        }
        self.capture_protection = Some(wanted);
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
            };
            let mut outcome = "unavailable";
            if let Ok(handle) = frame.window_handle()
                && let RawWindowHandle::Win32(win32) = handle.as_raw()
            {
                let affinity = if wanted {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                };
                // SAFETY: the handle belongs to this process's main window.
                let applied =
                    unsafe { SetWindowDisplayAffinity(win32.hwnd.get() as *mut _, affinity) != 0 };
                outcome = match (applied, wanted) {
                    (true, true) => "on",
                    (true, false) => "off",
                    _ => "unavailable",
                };
            }
            diagnostics::log("capture_protection", outcome);
        }
        #[cfg(not(windows))]
        {
            let _ = frame;
        }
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
            self.settings.high_contrast,
            self.settings.prefers_reduced_motion(),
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
            let high_contrast = self.settings.high_contrast;
            let reduced_motion = self.settings.prefers_reduced_motion();
            let text = self.palette.text;
            let border = self.palette.border;
            ctx.style_mut(|style| {
                style.animation_time = if reduced_motion { 0.0 } else { 0.1 };
                if high_contrast {
                    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.5_f32, text);
                    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.5_f32, border);
                    style.visuals.override_text_color = Some(text);
                } else {
                    style.visuals.override_text_color = None;
                }
            });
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

    /// Copies the password or the user name of the selected document.
    fn copy_selected(&mut self, ctx: &Context, username: bool) {
        let Some(workspace) = self.workspace.as_ref() else {
            return;
        };
        if workspace.tab == Tab::Trash || workspace.report {
            return;
        }
        let Some(document) = workspace.selection.as_ref().and_then(|id| {
            workspace
                .vault
                .entries()
                .iter()
                .find(|document| document.id == *id)
        }) else {
            return;
        };
        let value = if username {
            document.username.clone()
        } else {
            document.password.clone()
        };
        if value.is_empty() {
            return;
        }
        self.handle(ctx, WorkspaceAction::Copy(Zeroizing::new(value)));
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
                    self.profile_book.record_open(vault.path(), vault.profile());
                    if let Err(error) = self.profile_book.save(&self.profile_book_path) {
                        diagnostics::log("profiles_save", &error);
                    }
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
                workspace.fx.begin_edit(None);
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
                    .map(Document::typed_custom_fields)
                    .unwrap_or_default();
                workspace.fx.begin_edit(document.as_ref());
                workspace.edit = document;
                workspace.spell_results = None;
                Ok(())
            }
            Save => {
                let mut document = workspace.edit.as_ref().expect("open editor").clone();
                document.set_typed_custom_fields(&workspace.custom_fields);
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
                            if !export_target_allowed(&path, workspace.vault.path()) {
                                return Err(VaultError::Conflict);
                            }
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
                if !export_target_allowed(&path, workspace.vault.path()) {
                    self.status = Some((VaultError::Conflict.to_string(), true));
                    return;
                }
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
                            workspace.custom_fields = document.typed_custom_fields();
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
                if !export_target_allowed(&path, workspace.vault.path()) {
                    self.status = Some((VaultError::Conflict.to_string(), true));
                    return;
                }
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
                if !workspace.vault.is_read_only() {
                    let _ = workspace.vault.create_backup("before_import");
                }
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
                let mut form = ProfileForm::new();
                form.style = self.profile_book.style(workspace.vault.profile());
                workspace.profiles = Some(form);
                Ok(())
            }
            SaveProfile => {
                let profile = workspace.profiles.as_ref().expect("open profile form");
                if profile.mode != ProfileMode::Rename && profile.password != profile.confirmation {
                    self.status = Some(("Les mots de passe diffèrent.".into(), true));
                    return;
                }
                let mode = profile.mode;
                let name = profile.name.clone();
                let style = profile.style.clone();
                let result = match mode {
                    ProfileMode::Create => workspace
                        .vault
                        .create_profile(&profile.name, &profile.password),
                    ProfileMode::Rename => workspace.vault.rename_profile(&profile.name),
                    ProfileMode::Password => workspace
                        .vault
                        .change_password(&profile.previous, &profile.password),
                };
                if result.is_ok() {
                    if mode != ProfileMode::Password {
                        self.profile_book.set_style(&name, style);
                        if let Err(error) = self.profile_book.save(&self.profile_book_path) {
                            diagnostics::log("profiles_save", &error);
                        }
                    }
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
            VerifyVault => {
                workspace.verify_form = Some(VerifyForm {
                    profile: workspace.vault.profile().to_owned(),
                    password: Zeroizing::default(),
                });
                Ok(())
            }
            SubmitVerifyVault => {
                let Some(form) = workspace.verify_form.take() else {
                    return;
                };
                // Same failure counter and delay as the unlock screen.
                if let Some(wait) = self.locked.retry_at {
                    if wait > Instant::now() {
                        let seconds = wait.saturating_duration_since(Instant::now()).as_secs() + 1;
                        workspace.verify_form = Some(form);
                        self.status = Some((
                            tf(lang, "Réessayez dans {} s", &[&seconds.to_string()]),
                            true,
                        ));
                        return;
                    }
                    self.locked.clear_retry();
                }
                let path = workspace.vault.path().to_path_buf();
                match VaultFile::read(&path)
                    .and_then(|file| file.unlock(&form.profile, &form.password, true))
                {
                    Ok(vault) => {
                        self.status = Some((
                            tf(
                                lang,
                                "Intégrité vérifiée : {} document(s), {} sauvegarde(s).",
                                &[
                                    &vault.entries().len().to_string(),
                                    &vault.verified_backup_count().to_string(),
                                ],
                            ),
                            false,
                        ));
                        audit::log(&path, "verify_integrity", "ok");
                        Ok(())
                    }
                    Err(error) => {
                        if matches!(error, VaultError::WrongPassword) {
                            self.locked.record_failure();
                        }
                        workspace.verify_form = Some(form);
                        Err(error)
                    }
                }
            }
            CancelVerifyVault => {
                workspace.verify_form = None;
                Ok(())
            }
            ExportPortable(ids, format) => {
                let (file_name, filter_name, extension) = match format {
                    PortableFormat::BitwardenJson => ("kitten-bitwarden.json", "JSON", "json"),
                    PortableFormat::KeepassCsv => ("kitten-keepass.csv", "CSV", "csv"),
                };
                let picked = rfd::FileDialog::new()
                    .set_file_name(file_name)
                    .add_filter(filter_name, &[extension])
                    .save_file();
                workspace.after_native_dialog();
                let Some(path) = picked else {
                    return;
                };
                if !export_target_allowed(&path, workspace.vault.path()) {
                    self.status = Some((VaultError::Conflict.to_string(), true));
                    return;
                }
                let entries: Vec<Document> = ids
                    .iter()
                    .filter_map(|id| {
                        workspace
                            .vault
                            .entries()
                            .iter()
                            .find(|document| document.id == *id)
                            .cloned()
                    })
                    .collect();
                let content = match format {
                    PortableFormat::BitwardenJson => export_bitwarden_json(&entries),
                    PortableFormat::KeepassCsv => export_keepass_csv(&entries),
                };
                let written = content.and_then(|content| {
                    write_atomic(&path, content.as_bytes())?;
                    Ok(())
                });
                written.map(|()| {
                    let message = match format {
                        PortableFormat::BitwardenJson => {
                            "Export Bitwarden écrit dans le fichier choisi."
                        }
                        PortableFormat::KeepassCsv => {
                            "Export KeePass écrit dans le fichier choisi."
                        }
                    };
                    self.status = Some((t(lang, message).to_owned(), false));
                    audit::log(
                        workspace.vault.path(),
                        "export_portable",
                        match format {
                            PortableFormat::BitwardenJson => "bitwarden_json",
                            PortableFormat::KeepassCsv => "keepass_csv",
                        },
                    );
                })
            }
            BulkTrash(ids) => workspace.vault.bulk_trash(&ids).map(|count| {
                for id in &ids {
                    workspace.fx.bulk.remove(id);
                }
                if workspace
                    .selection
                    .as_ref()
                    .is_some_and(|id| ids.contains(id))
                {
                    workspace.selection = None;
                }
                self.status = Some((
                    tf(
                        lang,
                        "{} document(s) déplacé(s) vers la corbeille.",
                        &[&count.to_string()],
                    ),
                    false,
                ));
            }),
            BulkMove(ids, category) => workspace
                .vault
                .bulk_update(&ids, Some(&category), &[], &[])
                .map(|count| {
                    workspace.fx.bulk.clear();
                    workspace.fx.bulk_mode = false;
                    self.status = Some((
                        tf(lang, "{} document(s) déplacé(s).", &[&count.to_string()]),
                        false,
                    ));
                }),
            BulkTag(ids, tag) => workspace
                .vault
                .bulk_update(&ids, None, std::slice::from_ref(&tag), &[])
                .map(|count| {
                    self.status = Some((
                        tf(lang, "{} document(s) étiqueté(s).", &[&count.to_string()]),
                        false,
                    ));
                }),
            RequestBulkExport(ids) => {
                let picked = save_dialog("kitten-selection.pmvault");
                workspace.after_native_dialog();
                if let Some(destination) = picked {
                    workspace.fx.export_ids = ids;
                    workspace.fx.export_destination = Some(destination);
                    workspace.fx.export_password = Zeroizing::default();
                    workspace.fx.export_confirm = Zeroizing::default();
                    workspace.fx.export_profile = workspace.vault.profile().to_owned();
                }
                Ok(())
            }
            BulkExport {
                destination,
                profile,
                password,
                ids,
            } => {
                let profile = if profile.trim().is_empty() {
                    workspace.vault.profile().to_owned()
                } else {
                    profile
                };
                workspace
                    .vault
                    .export_selected(&destination, &profile, &password, &ids)
                    .map(|count| {
                        workspace.fx.export_ids.clear();
                        workspace.fx.export_destination = None;
                        workspace.fx.export_password = Zeroizing::default();
                        workspace.fx.export_confirm = Zeroizing::default();
                        audit::log(
                            workspace.vault.path(),
                            "export_selected",
                            &format!("{count}"),
                        );
                        self.status = Some((
                            tf(lang, "{} document(s) exporté(s).", &[&count.to_string()]),
                            false,
                        ));
                    })
            }
            ImportDocuments(documents, label) => {
                if !workspace.vault.is_read_only() {
                    let _ = workspace.vault.create_backup("before_import");
                }
                let result = workspace.vault.import_documents(documents, "import_preset");
                match result {
                    Ok(count) => {
                        workspace.tab = Tab::All;
                        workspace.screen = Screen::Documents;
                        workspace.filter.zeroize();
                        let _ = workspace
                            .vault
                            .cleanup_backups_with_days(backup_retention, backup_retention_days);
                        audit::log(workspace.vault.path(), "import_preset", &label);
                        self.status = Some((
                            tf(lang, "{} document(s) importé(s).", &[&count.to_string()]),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            ScanQr(clipboard_mode) => {
                let outcome = if clipboard_mode {
                    arboard::Clipboard::new()
                        .ok()
                        .and_then(|mut clipboard| clipboard.get_image().ok())
                        .ok_or(VaultError::InvalidQr)
                        .and_then(|image| {
                            kitten_vault::qr::totp_from_rgba(
                                image.width,
                                image.height,
                                image.bytes.as_ref(),
                            )
                        })
                } else {
                    let picked = rfd::FileDialog::new()
                        .add_filter(
                            t(lang, "Image"),
                            &["png", "jpg", "jpeg", "bmp", "gif", "webp"],
                        )
                        .pick_file();
                    workspace.after_native_dialog();
                    let Some(path) = picked else {
                        return;
                    };
                    let too_big = std::fs::metadata(&path)
                        .map(|meta| meta.len() > 25 * 1024 * 1024)
                        .unwrap_or(true);
                    if too_big {
                        Err(VaultError::InvalidQr)
                    } else {
                        std::fs::read(&path)
                            .map_err(|_| VaultError::InvalidQr)
                            .and_then(|bytes| kitten_vault::qr::totp_from_image(&bytes))
                    }
                };
                match outcome {
                    Ok(totp) => {
                        if let Some(document) = workspace.edit.as_mut() {
                            let mut list = document.totp_list();
                            if list
                                .first()
                                .is_some_and(|first| first.secret.trim().is_empty())
                            {
                                list[0] = totp;
                            } else {
                                list.push(totp);
                            }
                            document.set_totp_list(&list);
                        }
                        self.status = Some((
                            t(lang, "Code TOTP ajouté depuis le QR code.").to_owned(),
                            false,
                        ));
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            LoadRestoreCatalog {
                path,
                profile,
                password,
            } => (|| -> Result<(), VaultError> {
                let file = VaultFile::read(&path).map_err(|_| VaultError::InvalidBackup)?;
                let profile = if profile.trim().is_empty() {
                    file.profiles().next().unwrap_or("").to_owned()
                } else {
                    profile
                };
                let backup = file.unlock(&profile, &password, true)?;
                workspace.fx.restore_path = Some(path);
                workspace.fx.restore_profile = profile;
                workspace.fx.restore_password = Zeroizing::default();
                workspace.fx.restore_ids.clear();
                workspace.fx.restore_catalog = backup
                    .entries()
                    .iter()
                    .map(|document| (document.id.clone(), document.site.clone()))
                    .collect();
                workspace.fx.restore_query.clear();
                workspace.fx.restore_catalog_open = true;
                Ok(())
            })(),
            RestoreSelected {
                path,
                profile,
                password,
                ids,
            } => workspace
                .vault
                .restore_selected_from_backup(&path, &profile, &password, &ids)
                .map(|count| {
                    workspace.fx.restore_catalog_open = false;
                    workspace.fx.restore_catalog.clear();
                    workspace.fx.restore_ids.clear();
                    workspace.fx.restore_path = None;
                    workspace.fx.restore_password = Zeroizing::default();
                    self.status = Some((
                        tf(lang, "{} document(s) restauré(s).", &[&count.to_string()]),
                        false,
                    ));
                }),
            RestoreFields(revision_id, fields) => {
                let refs: Vec<&str> = fields.iter().map(String::as_str).collect();
                workspace
                    .vault
                    .restore_fields_from_revision(&revision_id, &refs)
                    .map(|count| {
                        self.status = Some((
                            tf(lang, "{} champ(s) restauré(s).", &[&count.to_string()]),
                            false,
                        ));
                    })
            }
            PurgeBackups(keep, days) => {
                let before = workspace.vault.list_backups().len();
                workspace
                    .vault
                    .cleanup_backups_with_days(keep, days)
                    .map(|()| {
                        let removed = before.saturating_sub(workspace.vault.list_backups().len());
                        self.status = Some((
                            tf(
                                lang,
                                "{} sauvegarde(s) supprimée(s).",
                                &[&removed.to_string()],
                            ),
                            false,
                        ));
                    })
            }
            TestLatestBackup => {
                let latest = workspace
                    .vault
                    .list_backups()
                    .into_iter()
                    .filter(|backup| backup.valid)
                    .max_by_key(|backup| backup.timestamp);
                match latest {
                    Some(backup) => {
                        let result = workspace.vault.test_backup_with_current_keys(&backup.path);
                        let detail = match &result {
                            Ok(()) => "ok".to_owned(),
                            Err(error) => format!("erreur: {error}"),
                        };
                        audit::log(workspace.vault.path(), "restore_test", &detail);
                        if result.is_ok() {
                            self.status = Some((
                                t(lang, "Restauration testée : la sauvegarde est lisible.")
                                    .to_owned(),
                                false,
                            ));
                        }
                        result
                    }
                    None => Err(VaultError::InvalidBackup),
                }
            }
            SecureDelete(path) => {
                match kitten_vault::secure_delete(&path) {
                    Ok(bytes) => {
                        self.status = Some((
                            tf(
                                lang,
                                "Fichier écrasé puis supprimé ({} octets).",
                                &[&bytes.to_string()],
                            ),
                            false,
                        ));
                        audit::log(workspace.vault.path(), "secure_delete", "ok");
                    }
                    Err(error) => {
                        self.status = Some((error, true));
                    }
                }
                Ok(())
            }
            PurgeAudit => match audit::purge(workspace.vault.path()) {
                Ok(count) => {
                    workspace.fx.audit_entries = None;
                    audit::log(workspace.vault.path(), "audit_purge", "ok");
                    self.status = Some((
                        tf(
                            lang,
                            "{} entrée(s) de journal supprimée(s).",
                            &[&count.to_string()],
                        ),
                        false,
                    ));
                    Ok(())
                }
                Err(error) => Err(VaultError::Io(std::io::Error::other(error))),
            },
            ExportAudit => {
                let entries = audit::read(workspace.vault.path());
                let picked = rfd::FileDialog::new()
                    .set_file_name("kitten-audit.txt")
                    .add_filter("Texte", &["txt", "log"])
                    .save_file();
                workspace.after_native_dialog();
                let Some(path) = picked else {
                    return;
                };
                if !export_target_allowed(&path, workspace.vault.path()) {
                    self.status = Some((VaultError::Conflict.to_string(), true));
                    return;
                }
                match write_atomic(&path, audit::as_text(&entries).as_bytes()) {
                    Ok(()) => {
                        self.status = Some((t(lang, "Journal exporté.").to_owned(), false));
                        Ok(())
                    }
                    Err(error) => Err(error.into()),
                }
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
        BulkTrash(_) => Some("bulk_trash"),
        BulkMove(..) => Some("bulk_move"),
        BulkTag(..) => Some("bulk_tag"),
        RequestBulkExport(_) => None,
        BulkExport { .. } => Some("export_selected"),
        ImportDocuments(..) => Some("import_preset"),
        ScanQr(_) => Some("scan_qr"),
        LoadRestoreCatalog { .. } => None,
        RestoreSelected { .. } => Some("restore_selected"),
        RestoreFields(..) => Some("restore_fields"),
        PurgeBackups(..) => Some("purge_backups"),
        TestLatestBackup => Some("restore_test"),
        SecureDelete(_) => Some("secure_delete"),
        PurgeAudit => Some("audit_purge"),
        ExportAudit => Some("audit_export"),
        VerifyVault => Some("verify_integrity"),
        ExportPortable(..) => Some("export_portable"),
        Confirm => Some("confirm_action"),
        TestBackup(..) | CancelBackupTest | SubmitVerifyVault | CancelVerifyVault | Cancel
        | CancelCsv | CancelProfile | CancelConfirm | ConfirmClose | CancelClose
        | PickRestoreBackup | CancelConflict | Show(_) | ToggleTheme | SaveSettings
        | ResetSettings | ReadCsv => None,
    }
}

fn recovery_sheet(profile: &str, key: &str, copy: &Path) -> String {
    let escape = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let date = kitten_vault::time_util::local_display_now();
    format!(
        "<!doctype html>\n<html lang=\"fr\"><head><meta charset=\"utf-8\"><title>Kitten Vault — clé de récupération</title>\n<style>body{{font-family:Segoe UI,Arial,sans-serif;max-width:720px;margin:40px auto;padding:0 24px;color:#16152b}}h1{{font-size:24px}}.key{{font:700 26px Consolas,monospace;letter-spacing:2px;padding:18px;border:2px solid #16152b;border-radius:10px;text-align:center;margin:24px 0}}li{{margin:6px 0}}small{{color:#555}}</style></head><body>\n<h1>Kitten Vault — clé de récupération</h1>\n<p>Profil : <strong>{profile}</strong><br>Copie chiffrée : <strong>{copy}</strong><br>Créée le {date}</p>\n<div class=\"key\">{key}</div>\n<ol>\n<li>Conservez cette feuille et la copie chiffrée hors ligne, dans un lieu sûr.</li>\n<li>Pour récupérer le coffre, ouvrez la copie chiffrée avec Kitten Vault et choisissez le profil ci-dessus.</li>\n<li>Saisissez la clé de récupération comme mot de passe (les tirets sont facultatifs).</li>\n<li>Créez ensuite un nouveau mot de passe maître solide.</li>\n</ol>\n<p><small>Cette feuille contient la clé : toute personne qui la lit peut ouvrir la copie chiffrée.</small></p>\n</body></html>\n",
        profile = escape(profile),
        copy = escape(&copy.display().to_string()),
        key = escape(key),
        date = date,
    )
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.apply_capture_protection(frame);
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

mod backups;
mod detail;
mod dialogs;
mod documents;
mod editor;
mod features;
mod render;
mod report;
mod settings_screen;
#[cfg(test)]
mod tests;

use backups::*;
use detail::*;
use dialogs::*;
use documents::*;
use editor::*;
use features::*;
use report::*;
use settings_screen::*;
