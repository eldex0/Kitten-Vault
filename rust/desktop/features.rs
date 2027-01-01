use super::*;

use kitten_vault::{ImportPreset, NoteTemplate, SecurityMetrics, markdown, preview, time_util};

/// UI state for the extended feature set. Everything is loaded from small JSON
/// files stored next to the vault and never contains secrets.
pub(super) struct FeatureState {
    pub bulk_mode: bool,
    pub bulk: BTreeSet<String>,
    pub bulk_category: String,
    pub bulk_tag: String,
    pub saved_filters: SavedFilters,
    pub saved_filters_path: PathBuf,
    pub search_history: Vec<String>,
    pub save_filter_name: String,
    pub templates: TemplateStore,
    pub templates_path: PathBuf,
    pub template_name: String,
    pub template_title: String,
    pub template_notes: String,
    pub template_category: String,
    pub template_message: Option<String>,
    pub trends: TrendStore,
    pub trends_path: PathBuf,
    pub last_recorded: Option<(u8, u32, u32, u32, u32, u32)>,
    pub expiry_draft: String,
    pub md_preview: bool,
    pub detail_md_preview: bool,
    pub import_preset: Option<ImportPreset>,
    pub import_password: Zeroizing<String>,
    pub import_error: Option<String>,
    pub export_ids: Vec<String>,
    pub export_destination: Option<PathBuf>,
    pub export_profile: String,
    pub export_password: Zeroizing<String>,
    pub export_confirm: Zeroizing<String>,
    pub restore_pick_open: bool,
    pub restore_catalog_open: bool,
    pub restore_path: Option<PathBuf>,
    pub restore_profile: String,
    pub restore_password: Zeroizing<String>,
    pub restore_catalog: Vec<(String, String)>,
    pub restore_ids: BTreeSet<String>,
    pub restore_query: String,
    pub compare_left: Option<String>,
    pub compare_right: Option<String>,
    pub compare_query: String,
    pub compare_fields: BTreeSet<String>,
    pub preview_target: Option<(String, usize, String)>,
    pub preview_texture: Option<(String, egui::TextureHandle, Vec2)>,
    pub preview_zoom: f32,
    pub preview_rotation: u8,
    pub audit_entries: Option<Vec<audit::AuditEntry>>,
    pub audit_query: String,
    pub audit_confirm: bool,
    pub temp_path: String,
    pub temp_confirm: bool,
    pub last_temp_export: Option<PathBuf>,
    pub purge_keep: usize,
    pub purge_days: u64,
    pub last_restore_test_day: Option<String>,
}

impl FeatureState {
    pub(super) fn load(vault_path: &Path, settings_path: &Path, _book: &ProfileBook) -> Self {
        let saved_filters_path = SavedFilters::path_for(vault_path);
        let templates_path = TemplateStore::path_for(vault_path);
        let trends_path = TrendStore::path_for(vault_path);
        let _ = settings_path;
        Self {
            bulk_mode: false,
            bulk: BTreeSet::new(),
            bulk_category: String::new(),
            bulk_tag: String::new(),
            saved_filters: SavedFilters::load(&saved_filters_path),
            saved_filters_path,
            search_history: Vec::new(),
            save_filter_name: String::new(),
            // Templates now live encrypted in the vault (see Workspace::new).
            templates: TemplateStore::default(),
            templates_path,
            template_name: String::new(),
            template_title: String::new(),
            template_notes: String::new(),
            template_category: String::new(),
            template_message: None,
            trends: TrendStore::load(&trends_path),
            trends_path,
            last_recorded: None,
            expiry_draft: String::new(),
            md_preview: false,
            detail_md_preview: false,
            import_preset: None,
            import_password: Zeroizing::default(),
            import_error: None,
            export_ids: Vec::new(),
            export_destination: None,
            export_profile: String::new(),
            export_password: Zeroizing::default(),
            export_confirm: Zeroizing::default(),
            restore_pick_open: false,
            restore_catalog_open: false,
            restore_path: None,
            restore_profile: String::new(),
            restore_password: Zeroizing::default(),
            restore_catalog: Vec::new(),
            restore_ids: BTreeSet::new(),
            restore_query: String::new(),
            compare_left: None,
            compare_right: None,
            compare_query: String::new(),
            compare_fields: BTreeSet::new(),
            preview_target: None,
            preview_texture: None,
            preview_zoom: 1.0,
            preview_rotation: 0,
            audit_entries: None,
            audit_query: String::new(),
            audit_confirm: false,
            temp_path: String::new(),
            temp_confirm: false,
            last_temp_export: None,
            purge_keep: 5,
            purge_days: 30,
            last_restore_test_day: None,
        }
    }

    pub(super) fn begin_edit(&mut self, document: Option<&Document>) {
        self.expiry_draft = document
            .and_then(Document::expiration)
            .unwrap_or("")
            .to_owned();
        self.md_preview = false;
        self.template_message = None;
        self.compare_left = None;
        self.compare_right = None;
        self.compare_fields.clear();
        self.preview_target = None;
    }
}

/// Adds a search term to the in-memory history. Nothing is written to disk.
pub(super) fn remember_search(workspace: &mut Workspace, query: &str) {
    let term = query.trim().to_owned();
    if term.is_empty() {
        return;
    }
    workspace.fx.search_history.retain(|item| *item != term);
    workspace.fx.search_history.insert(0, term);
    workspace.fx.search_history.truncate(5);
}

pub(super) fn is_previewable(name: &str) -> bool {
    preview::is_image(name)
        || matches!(
            preview::extension(name).as_str(),
            "txt"
                | "md"
                | "log"
                | "csv"
                | "tsv"
                | "json"
                | "xml"
                | "ini"
                | "toml"
                | "yaml"
                | "yml"
                | "rs"
                | "py"
                | "js"
                | "ts"
                | "css"
                | "html"
                | "htm"
                | "sh"
                | "ps1"
                | "bat"
        )
}

fn field_label(lang: &str, field: &str) -> String {
    t(
        lang,
        match field {
            "site" => "Titre",
            "username" => "Identifiant",
            "password" => "Mot de passe",
            "url" => "Adresse web",
            "notes" => "Notes",
            "category" => "Catégorie",
            "tags" => "Étiquettes",
            "kind" => "Type",
            "favorite" => "Favori",
            "pinned" => "Épinglé",
            "totp" => "Codes TOTP",
            "custom_fields" => "Champs personnalisés",
            "expiration" => "Date d'expiration",
            "reminder_days" => "Rappel",
            other => other,
        },
    )
}

fn human_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} Mio", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} Kio", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} o")
    }
}

/// Saved filters, advanced search helper and bulk actions shown in the list panel.
pub(super) fn documents_toolbar(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    ui.add_space(4.0);
    ui.label(
        RichText::new(t(
            lang,
            "Recherche avancée : tag:, category:, kind:, age:>180, has:totp, favorite",
        ))
        .font(theme::semibold(10.5))
        .color(palette.dim),
    );
    if !workspace.fx.saved_filters.filters.is_empty() {
        let mut apply: Option<String> = None;
        let mut remove: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "Filtres enregistrés :"))
                    .font(theme::semibold(10.5))
                    .color(palette.dim),
            );
            for filter in &workspace.fx.saved_filters.filters {
                if theme::nav_link(ui, &filter.name, false).clicked() {
                    apply = Some(filter.query.clone());
                }
                if theme::nav_link(ui, "×", false)
                    .on_hover_text(t(lang, "Supprimer le filtre"))
                    .clicked()
                {
                    remove = Some(filter.name.clone());
                }
            }
        });
        if let Some(query) = apply {
            workspace.filter = Zeroizing::new(query);
            workspace.page = 0;
        }
        if let Some(name) = remove {
            workspace.fx.saved_filters.remove(&name);
            let _ = workspace
                .fx
                .saved_filters
                .save(&workspace.fx.saved_filters_path);
        }
    }
    ui.horizontal_wrapped(|ui| {
        input(
            ui,
            &mut workspace.fx.save_filter_name,
            &t(lang, "Nom du filtre"),
            false,
            140.0,
        );
        if theme::nav_link(ui, &t(lang, "Enregistrer le filtre"), false).clicked()
            && workspace
                .fx
                .saved_filters
                .upsert(&workspace.fx.save_filter_name, workspace.filter.trim())
                .is_ok()
        {
            let _ = workspace
                .fx
                .saved_filters
                .save(&workspace.fx.saved_filters_path);
            workspace.fx.save_filter_name.clear();
        }
        if !workspace.vault.is_read_only()
            && theme::nav_link(
                ui,
                &t(lang, "Importer Bitwarden, KeePass, navigateur…"),
                false,
            )
            .clicked()
        {
            workspace.fx.import_preset = Some(ImportPreset::BitwardenJson);
            workspace.fx.import_password = Zeroizing::default();
            workspace.fx.import_error = None;
        }
    });
    if workspace.tab != Tab::Trash {
        ui.horizontal_wrapped(|ui| {
            if theme::nav_link(ui, &t(lang, "Sélection multiple"), workspace.fx.bulk_mode).clicked()
            {
                workspace.fx.bulk_mode = !workspace.fx.bulk_mode;
                if !workspace.fx.bulk_mode {
                    workspace.fx.bulk.clear();
                }
            }
            if workspace.fx.bulk_mode {
                ui.label(
                    RichText::new(tf(
                        lang,
                        "{} sélectionné(s)",
                        &[&workspace.fx.bulk.len().to_string()],
                    ))
                    .font(theme::semibold(11.0))
                    .color(palette.muted),
                );
                if theme::nav_link(ui, &t(lang, "Tout sélectionner"), false).clicked() {
                    workspace.fx.bulk = workspace
                        .vault
                        .entries()
                        .iter()
                        .map(|document| document.id.clone())
                        .collect();
                }
                if theme::nav_link(ui, &t(lang, "Tout désélectionner"), false).clicked() {
                    workspace.fx.bulk.clear();
                }
            }
        });
        if workspace.fx.bulk_mode && !workspace.fx.bulk.is_empty() {
            let ids: Vec<String> = workspace.fx.bulk.iter().cloned().collect();
            ui.horizontal_wrapped(|ui| {
                input(
                    ui,
                    &mut workspace.fx.bulk_category,
                    &t(lang, "Catégorie cible"),
                    false,
                    140.0,
                );
                if !workspace.vault.is_read_only()
                    && theme::nav_link(ui, &t(lang, "Déplacer"), false).clicked()
                    && !workspace.fx.bulk_category.trim().is_empty()
                {
                    action = Some(WorkspaceAction::BulkMove(
                        ids.clone(),
                        workspace.fx.bulk_category.clone(),
                    ));
                }
                input(
                    ui,
                    &mut workspace.fx.bulk_tag,
                    &t(lang, "Étiquette à ajouter"),
                    false,
                    140.0,
                );
                if !workspace.vault.is_read_only()
                    && theme::nav_link(ui, &t(lang, "Étiqueter"), false).clicked()
                    && !workspace.fx.bulk_tag.trim().is_empty()
                {
                    action = Some(WorkspaceAction::BulkTag(
                        ids.clone(),
                        workspace.fx.bulk_tag.trim().to_owned(),
                    ));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !workspace.vault.is_read_only()
                    && theme::nav_link(ui, &t(lang, "Mettre à la corbeille"), false).clicked()
                {
                    action = Some(WorkspaceAction::BulkTrash(ids.clone()));
                }
                if theme::nav_link(ui, &t(lang, "Exporter la sélection…"), false).clicked() {
                    action = Some(WorkspaceAction::RequestBulkExport(ids.clone()));
                }
                if theme::nav_link(ui, &t(lang, "Exporter en Bitwarden (JSON)…"), false).clicked()
                {
                    action = Some(WorkspaceAction::ExportPortable(
                        ids.clone(),
                        PortableFormat::BitwardenJson,
                    ));
                }
                if theme::nav_link(ui, &t(lang, "Exporter en CSV KeePass…"), false).clicked() {
                    action = Some(WorkspaceAction::ExportPortable(
                        ids.clone(),
                        PortableFormat::KeepassCsv,
                    ));
                }
            });
        }
    }
    action
}

/// Inline extras rendered below the entry editor: expiration, QR import,
/// custom templates and Markdown preview.
pub(super) fn editor_extras(
    ui: &mut Ui,
    lang: &str,
    document: &mut Document,
    fx: &mut FeatureState,
    vault: &mut Vault,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    ui.add_space(4.0);
    ui.collapsing(t(lang, "Expiration et rappel"), |ui| {
        field(
            ui,
            &t(lang, "Date d'expiration (AAAA-MM-JJ)"),
            &mut fx.expiry_draft,
            false,
        );
        let trimmed = fx.expiry_draft.trim().to_owned();
        if trimmed.is_empty() {
            let _ = document.set_expiration("");
        } else if let Some(normalized) = time_util::normalize_date(&trimmed) {
            let _ = document.set_expiration(&normalized);
        } else {
            ui.label(
                RichText::new(t(lang, "Date invalide : utilisez AAAA-MM-JJ."))
                    .font(theme::semibold(11.0))
                    .color(palette.orange),
            );
        }
        if let Some(days) = document.days_until_expiration() {
            let message = if days < 0 {
                tf(lang, "Expiré depuis {} jour(s)", &[&(-days).to_string()])
            } else {
                tf(lang, "Expire dans {} jour(s)", &[&days.to_string()])
            };
            ui.label(
                RichText::new(message)
                    .font(theme::semibold(11.0))
                    .color(if days < 0 {
                        palette.error
                    } else if days <= 30 {
                        palette.orange
                    } else {
                        palette.muted
                    }),
            );
        }
        let mut reminder = document.reminder_days();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "Rappel avant expiration (jours)")).color(palette.muted),
            );
            if ui
                .add(egui::DragValue::new(&mut reminder).range(0..=365))
                .changed()
            {
                let _ = document.set_reminder_days(reminder);
            }
        });
        if let Some(days) = document.reminder_due() {
            ui.label(
                RichText::new(if days < 0 {
                    t(lang, "Rappel : document expiré")
                } else {
                    t(lang, "Rappel : expiration proche")
                })
                .font(theme::semibold(11.0))
                .color(palette.orange),
            );
        }
    });
    if document.kind == Kind::Account {
        ui.collapsing(t(lang, "Scanner un QR code TOTP"), |ui| {
            ui.horizontal_wrapped(|ui| {
                if theme::pill_button(ui, &t(lang, "Depuis une image…"), false).clicked() {
                    action = Some(WorkspaceAction::ScanQr(false));
                }
                if theme::pill_button(ui, &t(lang, "Depuis le presse-papiers"), false).clicked() {
                    action = Some(WorkspaceAction::ScanQr(true));
                }
            });
            ui.label(
                RichText::new(t(
                    lang,
                    "Décodage local et hors ligne de l'image, sans envoi réseau.",
                ))
                .font(theme::semibold(10.5))
                .color(palette.dim),
            );
        });
    }
    ui.collapsing(t(lang, "Modèles personnalisés"), |ui| {
        let mut apply: Option<usize> = None;
        let mut remove: Option<String> = None;
        let templates = fx.templates.templates.clone();
        for (index, template) in templates.iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if theme::nav_link(ui, &template.name, false).clicked() {
                    apply = Some(index);
                }
                if theme::nav_link(ui, &t(lang, "Supprimer"), false).clicked() {
                    remove = Some(template.name.clone());
                }
            });
        }
        if let Some(index) = apply
            && let Some(template) = templates.get(index)
        {
            document.site = template.title.clone();
            document.notes = template.notes.clone();
            document.category = template.category.clone();
        }
        if let Some(name) = remove {
            fx.templates.remove(&name);
            if let Err(error) = vault.save_templates(&fx.templates.templates) {
                fx.template_message = Some(error.to_string());
            }
        }
        ui.add_space(4.0);
        field(ui, &t(lang, "Nom du modèle"), &mut fx.template_name, false);
        field(
            ui,
            &t(lang, "Titre par défaut"),
            &mut fx.template_title,
            false,
        );
        field(
            ui,
            &t(lang, "Catégorie par défaut"),
            &mut fx.template_category,
            false,
        );
        ui.label(
            RichText::new(t(lang, "Contenu du modèle"))
                .font(theme::semibold(12.0))
                .color(palette.muted),
        );
        input_multiline(ui, &mut fx.template_notes, 460.0, 3);
        if theme::pill_button(ui, &t(lang, "Enregistrer le modèle"), false).clicked() {
            let template = NoteTemplate {
                name: fx.template_name.trim().to_owned(),
                title: fx.template_title.trim().to_owned(),
                notes: fx.template_notes.clone(),
                category: fx.template_category.trim().to_owned(),
            };
            if fx.templates.upsert(template).is_ok() {
                if let Err(error) = vault.save_templates(&fx.templates.templates) {
                    fx.template_message = Some(error.to_string());
                } else {
                    fx.template_message = Some(t(lang, "Modèle enregistré.").to_owned());
                }
                fx.template_name.clear();
            } else {
                fx.template_message =
                    Some(t(lang, "Nom de modèle requis (60 caractères maximum).").to_owned());
            }
        }
        if let Some(message) = &fx.template_message {
            ui.label(
                RichText::new(message)
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
        }
    });
    if !document.notes.trim().is_empty() {
        ui.checkbox(&mut fx.md_preview, t(lang, "Aperçu Markdown des notes"));
        if fx.md_preview {
            render_markdown_blocks(ui, markdown::render_markdown(&document.notes), palette);
        }
    }
    action
}

fn render_spans(ui: &mut Ui, spans: &[markdown::Span], palette: theme::Palette) {
    for span in spans {
        let mut text = RichText::new(span.text.as_str()).color(if span.link.is_some() {
            palette.accent_bright
        } else {
            palette.text
        });
        if span.bold {
            text = text.strong();
        }
        if span.italic {
            text = text.italics();
        }
        if span.code {
            text = text.monospace();
        }
        if span.strike {
            text = text.strikethrough();
        }
        ui.label(text);
    }
}

fn render_markdown_blocks(ui: &mut Ui, blocks: Vec<markdown::Block>, palette: theme::Palette) {
    Frame::new()
        .fill(palette.canvas)
        .corner_radius(CornerRadius::same(12))
        .stroke(Stroke::new(1.0_f32, palette.border))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| match blocks {
            blocks => {
                for block in blocks {
                    match block {
                        markdown::Block::Heading(level, text) => {
                            let size = match level {
                                1 => 20.0,
                                2 => 17.0,
                                3 => 15.0,
                                _ => 13.5,
                            };
                            ui.label(
                                RichText::new(text)
                                    .font(theme::bold(size))
                                    .color(palette.text),
                            );
                        }
                        markdown::Block::Paragraph(spans) => {
                            ui.horizontal_wrapped(|ui| render_spans(ui, &spans, palette));
                        }
                        markdown::Block::ListItem {
                            depth,
                            ordered,
                            number,
                            spans,
                        } => {
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space((depth.min(6) as f32) * 14.0);
                                let marker = if ordered {
                                    format!("{number}.")
                                } else {
                                    "•".to_owned()
                                };
                                ui.label(RichText::new(marker).color(palette.muted));
                                render_spans(ui, &spans, palette);
                            });
                        }
                        markdown::Block::Code(code) => {
                            ui.label(RichText::new(code).monospace().color(palette.mint));
                        }
                        markdown::Block::Quote(text) => {
                            ui.label(RichText::new(text).italics().color(palette.muted));
                        }
                        markdown::Block::Rule => {
                            ui.separator();
                        }
                    }
                }
            }
        });
}

/// Inline extras rendered inside the detail view: expiration, Markdown
/// preview, attachment preview, history comparison and field restore.
pub(super) fn detail_extras(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
    document: &Document,
    action: &mut Option<WorkspaceAction>,
) {
    let palette = theme::palette_of(ui.ctx());
    if let Some(date) = document.expiration() {
        let days = document.days_until_expiration();
        let label = match days {
            Some(days) if days < 0 => tf(
                lang,
                "Expiré depuis {} jour(s) (date : {})",
                &[&(-days).to_string(), date],
            ),
            Some(days) => tf(
                lang,
                "Expire dans {} jour(s) (date : {})",
                &[&days.to_string(), date],
            ),
            None => format!("{} : {date}", t(lang, "Date d'expiration")),
        };
        ui.label(RichText::new(label).font(theme::semibold(11.5)).color(
            if days.is_some_and(|days| days < 0) {
                palette.error
            } else {
                palette.orange
            },
        ));
        if let Some(due) = document.reminder_due() {
            let reminder = if due < 0 {
                t(lang, "Rappel : document expiré")
            } else {
                t(lang, "Rappel : expiration proche")
            };
            ui.label(
                RichText::new(reminder)
                    .font(theme::semibold(11.0))
                    .color(palette.orange),
            );
        }
    }
    if !document.notes.trim().is_empty() {
        ui.checkbox(
            &mut workspace.fx.detail_md_preview,
            t(lang, "Aperçu Markdown des notes"),
        );
        if workspace.fx.detail_md_preview {
            render_markdown_blocks(ui, markdown::render_markdown(&document.notes), palette);
        }
    }
    // Attachment text/image preview.
    if let Some((doc_id, index, name)) = workspace.fx.preview_target.clone() {
        if doc_id == document.id {
            let mut close_preview = false;
            ui.add_space(6.0);
            Frame::new()
                .fill(palette.canvas)
                .corner_radius(CornerRadius::same(12))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tf(lang, "Aperçu : {}", &[&name]))
                                .font(theme::semibold(12.0))
                                .color(palette.text),
                        );
                        if theme::nav_link(ui, &t(lang, "Fermer l'aperçu"), false).clicked() {
                            close_preview = true;
                        }
                    });
                    let attachment = workspace.vault.attachments(document).nth(index);
                    let Some(attachment) = attachment else {
                        ui.label(
                            RichText::new(t(lang, "Pièce jointe introuvable")).color(palette.dim),
                        );
                        return;
                    };
                    let Ok(bytes) = attachment.bytes() else {
                        ui.label(RichText::new(t(lang, "Lecture impossible")).color(palette.error));
                        return;
                    };
                    if preview::is_image(&name) {
                        ui.horizontal_wrapped(|ui| {
                            if theme::nav_link(ui, &t(lang, "Zoom arrière"), false).clicked() {
                                workspace.fx.preview_zoom =
                                    (workspace.fx.preview_zoom - 0.25).max(0.25);
                            }
                            if theme::nav_link(ui, &t(lang, "Zoom avant"), false).clicked() {
                                workspace.fx.preview_zoom =
                                    (workspace.fx.preview_zoom + 0.25).min(3.0);
                            }
                            if theme::nav_link(ui, &t(lang, "Pivoter"), false).clicked() {
                                workspace.fx.preview_rotation =
                                    (workspace.fx.preview_rotation + 1) % 4;
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} %",
                                    (workspace.fx.preview_zoom * 100.0).round() as u32
                                ))
                                .font(theme::semibold(11.0))
                                .color(palette.dim),
                            );
                        });
                        let key = format!(
                            "preview:{}:{}:{}",
                            document.id, name, workspace.fx.preview_rotation
                        );
                        let stale = workspace
                            .fx
                            .preview_texture
                            .as_ref()
                            .is_none_or(|(cached, _, _)| cached != &key);
                        if stale {
                            if let Ok(image) = ::image::load_from_memory(&bytes) {
                                let image = match workspace.fx.preview_rotation {
                                    1 => image.rotate90(),
                                    2 => image.rotate180(),
                                    3 => image.rotate270(),
                                    _ => image,
                                };
                                let rgba = image.thumbnail(1200, 900).to_rgba8();
                                let size = Vec2::new(rgba.width() as f32, rgba.height() as f32);
                                let texture = ui.ctx().load_texture(
                                    &key,
                                    eframe::egui::ColorImage::from_rgba_unmultiplied(
                                        [rgba.width() as usize, rgba.height() as usize],
                                        rgba.as_raw(),
                                    ),
                                    egui::TextureOptions::LINEAR,
                                );
                                workspace.fx.preview_texture = Some((key, texture, size));
                            } else {
                                workspace.fx.preview_texture = None;
                            }
                        }
                        if let Some((_, texture, size)) = &workspace.fx.preview_texture {
                            let scale = workspace.fx.preview_zoom.clamp(0.25, 3.0);
                            ScrollArea::both().max_height(360.0).show(ui, |ui| {
                                ui.add(
                                    egui::Image::new((texture.id(), *size * scale))
                                        .corner_radius(CornerRadius::same(8)),
                                );
                            });
                        } else {
                            ui.label(
                                RichText::new(t(lang, "Image illisible")).color(palette.orange),
                            );
                        }
                    } else if let Some(text) = preview::text_preview(&name, &bytes) {
                        ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                            ui.label(RichText::new(text).monospace().color(palette.text));
                        });
                    } else {
                        ui.label(
                            RichText::new(t(lang, "Aperçu indisponible pour ce type de fichier."))
                                .color(palette.dim),
                        );
                    }
                });
            if close_preview {
                workspace.fx.preview_target = None;
                workspace.fx.preview_texture = None;
                workspace.fx.preview_zoom = 1.0;
                workspace.fx.preview_rotation = 0;
            }
        }
    }
    // History comparison and field-by-field restore.
    if let Some(left_id) = workspace.fx.compare_left.clone() {
        let history: Vec<_> = workspace
            .vault
            .history()
            .iter()
            .filter(|item| item.entry_id == document.id)
            .cloned()
            .collect();
        let Some(left) = history.iter().find(|item| item.id == left_id).cloned() else {
            workspace.fx.compare_left = None;
            return;
        };
        let right_revision = workspace
            .fx
            .compare_right
            .clone()
            .and_then(|id| history.iter().find(|item| item.id == id).cloned());
        let right_is_current = right_revision.is_none();
        let right_doc = right_revision
            .as_ref()
            .map(|item| item.entry.clone())
            .unwrap_or_else(|| document.clone());
        let mut close_compare = false;
        ui.add_space(8.0);
        Frame::new()
            .fill(palette.canvas)
            .corner_radius(CornerRadius::same(12))
            .stroke(Stroke::new(1.0_f32, palette.border))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(t(lang, "Comparer les versions"))
                            .font(theme::semibold(13.0))
                            .color(palette.text),
                    );
                    if theme::nav_link(ui, &t(lang, "Fermer la comparaison"), false).clicked() {
                        close_compare = true;
                    }
                });
                let left_label = format!(
                    "{} · {}",
                    time_util::localized_datetime(&left.timestamp, lang),
                    t(lang, history_label(&left.action))
                );
                let right_label = match &right_revision {
                    Some(item) => format!(
                        "{} · {}",
                        time_util::localized_datetime(&item.timestamp, lang),
                        t(lang, history_label(&item.action))
                    ),
                    None => t(lang, "Version actuelle"),
                };
                ui.label(
                    RichText::new(format!(
                        "{} : {}   →   {} : {}",
                        t(lang, "Gauche"),
                        left_label,
                        t(lang, "Droite"),
                        right_label
                    ))
                    .font(theme::semibold(11.0))
                    .color(palette.muted),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(t(lang, "Comparer avec")).color(palette.muted));
                    egui::ComboBox::from_id_salt("compare-right")
                        .width(260.0)
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .selected_text(right_label.clone())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut workspace.fx.compare_right,
                                    None,
                                    t(lang, "Version actuelle"),
                                )
                                .changed()
                            {
                                workspace.fx.compare_fields.clear();
                            }
                            for item in &history {
                                if item.id == left.id {
                                    continue;
                                }
                                let label = format!(
                                    "{} · {}",
                                    time_util::localized_date(&item.timestamp, lang),
                                    t(lang, history_label(&item.action))
                                );
                                if ui
                                    .selectable_value(
                                        &mut workspace.fx.compare_right,
                                        Some(item.id.clone()),
                                        label,
                                    )
                                    .changed()
                                {
                                    workspace.fx.compare_fields.clear();
                                }
                            }
                        });
                });
                input(
                    ui,
                    &mut workspace.fx.compare_query,
                    &t(lang, "Rechercher dans les différences"),
                    false,
                    260.0,
                );
                let needle = workspace.fx.compare_query.trim().to_lowercase();
                let diffs = kitten_vault::document_diffs(&left.entry, &right_doc);
                let mut any = false;
                for diff in &diffs {
                    let label = field_label(lang, diff.field);
                    let left_value = if diff.sensitive {
                        "••••••••".to_owned()
                    } else {
                        diff.left.clone()
                    };
                    let right_value = if diff.sensitive {
                        "••••••••".to_owned()
                    } else {
                        diff.right.clone()
                    };
                    if !needle.is_empty()
                        && !label.to_lowercase().contains(&needle)
                        && !left_value.to_lowercase().contains(&needle)
                        && !right_value.to_lowercase().contains(&needle)
                    {
                        continue;
                    }
                    any = true;
                    ui.horizontal_wrapped(|ui| {
                        if right_is_current && diff.differs && !workspace.vault.is_read_only() {
                            let mut checked = workspace.fx.compare_fields.contains(diff.field);
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    workspace.fx.compare_fields.insert(diff.field.to_owned());
                                } else {
                                    workspace.fx.compare_fields.remove(diff.field);
                                }
                            }
                        }
                        ui.label(
                            RichText::new(format!("{label} :"))
                                .font(theme::semibold(11.5))
                                .color(palette.muted),
                        );
                        ui.label(RichText::new(truncate_chars(&left_value, 70)).color(
                            if diff.differs {
                                palette.orange
                            } else {
                                palette.muted
                            },
                        ));
                        ui.label(RichText::new("→").color(palette.dim));
                        ui.label(RichText::new(truncate_chars(&right_value, 70)).color(
                            if diff.differs {
                                palette.mint
                            } else {
                                palette.muted
                            },
                        ));
                    });
                }
                if !any {
                    ui.label(
                        RichText::new(t(lang, "Aucune différence correspondante"))
                            .color(palette.dim),
                    );
                }
                if right_is_current && !workspace.vault.is_read_only() {
                    ui.add_space(4.0);
                    if theme::pill_button(ui, &t(lang, "Restaurer les champs cochés"), true)
                        .clicked()
                        && !workspace.fx.compare_fields.is_empty()
                    {
                        *action = Some(WorkspaceAction::RestoreFields(
                            left.id.clone(),
                            workspace.fx.compare_fields.iter().cloned().collect(),
                        ));
                    }
                }
            });
        if close_compare {
            workspace.fx.compare_left = None;
            workspace.fx.compare_right = None;
            workspace.fx.compare_query.clear();
            workspace.fx.compare_fields.clear();
        }
    }
}

/// Settings additions: accessibility, passphrase defaults, audit log UI and
/// secure deletion of temporary plaintext exports.
pub(super) fn settings_extras(
    ui: &mut Ui,
    lang: &str,
    draft: &mut Settings,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    ui.add_space(14.0);
    theme::themed_card(ui, |ui| {
        section(ui, lang, "Accessibilité et affichage");
        ui.checkbox(&mut draft.reduced_motion, t(lang, "Réduire les animations"));
        ui.checkbox(&mut draft.high_contrast, t(lang, "Contraste élevé"));
        ui.checkbox(
            &mut draft.remember_last_profile,
            t(lang, "Mémoriser le dernier profil utilisé"),
        );
        if cfg!(windows) {
            ui.checkbox(
                &mut draft.screenshot_protection,
                t(lang, "Protéger la fenêtre contre les captures d'écran"),
            );
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t(lang, "Séparateur de phrase de passe")).color(palette.muted));
            let response = input(ui, &mut draft.passphrase_separator, "-", false, 60.0);
            if response.changed() {
                draft.passphrase_separator = draft
                    .passphrase_separator
                    .chars()
                    .filter(|c| !c.is_ascii_alphanumeric() && !c.is_control())
                    .take(3)
                    .collect();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t(lang, "Casse de la phrase de passe")).color(palette.muted));
            egui::ComboBox::from_id_salt("passphrase-case")
                .selected_text(t(lang, passphrase_case_label(&draft.passphrase_case)))
                .show_ui(ui, |ui| {
                    for code in kitten_vault::settings::PASSPHRASE_CASES {
                        ui.selectable_value(
                            &mut draft.passphrase_case,
                            code.to_owned(),
                            t(lang, passphrase_case_label(code)),
                        );
                    }
                });
        });
        ui.horizontal_wrapped(|ui| {
            if theme::pill_button(ui, &t(lang, "Enregistrer les réglages"), true).clicked() {
                action = Some(WorkspaceAction::SaveSettings);
            }
            ui.label(
                RichText::new(t(
                    lang,
                    "Les réglages d'accessibilité sont appliqués après enregistrement.",
                ))
                .font(theme::semibold(10.5))
                .color(palette.dim),
            );
        });

        ui.add_space(12.0);
        section(ui, lang, "Journal d'audit");
        ui.horizontal_wrapped(|ui| {
            if theme::nav_link(ui, &t(lang, "Charger le journal"), false).clicked() {
                workspace.fx.audit_entries = Some(audit::read(workspace.vault.path()));
            }
            if theme::nav_link(ui, &t(lang, "Exporter le journal…"), false).clicked() {
                action = Some(WorkspaceAction::ExportAudit);
            }
            if theme::nav_link(ui, &t(lang, "Purger le journal"), false).clicked() {
                workspace.fx.audit_confirm = true;
            }
        });
        if workspace.fx.audit_confirm {
            ui.label(
                RichText::new(t(
                    lang,
                    "Purger définitivement le journal d'audit ? Cette action est irréversible.",
                ))
                .font(theme::semibold(11.5))
                .color(palette.orange),
            );
            ui.horizontal_wrapped(|ui| {
                if theme::pill_button(ui, &t(lang, "Confirmer la purge"), true).clicked() {
                    workspace.fx.audit_confirm = false;
                    action = Some(WorkspaceAction::PurgeAudit);
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    workspace.fx.audit_confirm = false;
                }
            });
        }
        if let Some(entries) = &workspace.fx.audit_entries {
            input(
                ui,
                &mut workspace.fx.audit_query,
                &t(lang, "Filtrer le journal"),
                false,
                280.0,
            );
            let filtered = audit::filter(entries, &workspace.fx.audit_query);
            ui.label(
                RichText::new(tf(
                    lang,
                    "{} entrée(s) affichée(s)",
                    &[&filtered.len().to_string()],
                ))
                .font(theme::semibold(11.0))
                .color(palette.dim),
            );
            ScrollArea::vertical()
                .id_salt("audit-log")
                .max_height(260.0)
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    for entry in filtered.iter().rev() {
                        if shown >= 300 {
                            break;
                        }
                        shown += 1;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(time_util::localized_datetime(
                                    &entry.timestamp,
                                    lang,
                                ))
                                .font(theme::semibold(11.0))
                                .color(palette.muted),
                            );
                            ui.label(
                                RichText::new(&entry.action)
                                    .monospace()
                                    .color(palette.accent_bright),
                            );
                            ui.label(
                                RichText::new(truncate_chars(&entry.detail, 60)).color(palette.dim),
                            );
                        });
                    }
                });
        }

        ui.add_space(12.0);
        section(ui, lang, "Suppression sécurisée d'un export temporaire");
        ui.label(
            RichText::new(t(
                lang,
                "Le fichier est écrasé par des données aléatoires avant d'être supprimé.",
            ))
            .font(theme::semibold(11.0))
            .color(palette.muted),
        );
        field(
            ui,
            &t(lang, "Chemin du fichier temporaire"),
            &mut workspace.fx.temp_path,
            false,
        );
        ui.horizontal_wrapped(|ui| {
            if let Some(path) = workspace.fx.last_temp_export.clone() {
                if theme::nav_link(ui, &t(lang, "Utiliser le dernier export"), false).clicked() {
                    workspace.fx.temp_path = path.display().to_string();
                }
            }
            if theme::pill_button(ui, &t(lang, "Supprimer de façon sécurisée…"), false).clicked()
                && !workspace.fx.temp_path.trim().is_empty()
            {
                workspace.fx.temp_confirm = true;
            }
        });
    });
    action
}

fn passphrase_case_label(code: &str) -> &'static str {
    match code {
        "upper" => "MAJUSCULES",
        "capitalize" => "Capitalisé",
        "mixed" => "Mixte",
        _ => "minuscules",
    }
}

/// Backups additions: guided purge, selective restore and restore tests.
pub(super) fn backups_extras(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ui.ctx());
    let mut action = None;
    let read_only = workspace.vault.is_read_only();
    let backups = workspace.vault.list_backups();
    let total_bytes: u64 = backups.iter().map(|backup| backup.size).sum();
    ui.add_space(14.0);
    theme::themed_card(ui, |ui| {
        section(ui, lang, "Taille et nettoyage guidé");
        ui.label(
            RichText::new(tf(
                lang,
                "{} sauvegarde(s) · {} au total",
                &[&backups.len().to_string(), &human_bytes(total_bytes)],
            ))
            .font(theme::semibold(11.5))
            .color(palette.muted),
        );
        ui.label(
            RichText::new(t(
                lang,
                "Choisissez combien de sauvegardes conserver et leur âge maximal avant purge.",
            ))
            .color(palette.dim),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(t(lang, "À conserver")).color(palette.muted));
            ui.add(egui::DragValue::new(&mut workspace.fx.purge_keep).range(1..=100));
            ui.label(RichText::new(t(lang, "Jours maximum")).color(palette.muted));
            ui.add(egui::DragValue::new(&mut workspace.fx.purge_days).range(0..=3650));
            if !read_only
                && theme::pill_button(ui, &t(lang, "Purger selon ces critères"), false).clicked()
            {
                action = Some(WorkspaceAction::PurgeBackups(
                    workspace.fx.purge_keep,
                    workspace.fx.purge_days,
                ));
            }
        });

        ui.add_space(12.0);
        section(ui, lang, "Restauration sélective et test");
        ui.horizontal_wrapped(|ui| {
            if !read_only
                && theme::pill_button(ui, &t(lang, "Restaurer une sélection…"), false).clicked()
            {
                let picked = rfd::FileDialog::new()
                    .add_filter(t(lang, "Coffre Kitten"), &["pmvault"])
                    .pick_file();
                workspace.after_native_dialog();
                if let Some(path) = picked {
                    workspace.fx.restore_path = Some(path);
                    workspace.fx.restore_profile.clear();
                    workspace.fx.restore_password = Zeroizing::default();
                    workspace.fx.restore_pick_open = true;
                    workspace.fx.restore_catalog_open = false;
                }
            }
            if !read_only
                && theme::pill_button(ui, &t(lang, "Tester la dernière sauvegarde"), false)
                    .clicked()
            {
                action = Some(WorkspaceAction::TestLatestBackup);
            }
        });
        ui.label(
            RichText::new(t(
                lang,
                "Un test de restauration de la dernière sauvegarde est aussi effectué automatiquement une fois par jour et journalisé.",
            ))
            .font(theme::semibold(10.5))
            .color(palette.dim),
        );
    });
    action
}

/// Security dashboard with score and historical trend, rendered in the report screen.
pub(super) fn dashboard(ui: &mut Ui, lang: &str, workspace: &mut Workspace) {
    let palette = theme::palette_of(ui.ctx());
    let breached = workspace
        .vault
        .entries()
        .iter()
        .filter(|document| known_breach(&document.site, &document.url).is_some())
        .count() as u32;
    let metrics = SecurityMetrics::compute(workspace.vault.entries(), breached);
    let signature = (
        metrics.score,
        metrics.accounts,
        metrics.empty,
        metrics.weak,
        metrics.reused,
        metrics.old,
    );
    let timestamp = time_util::now_rfc3339();
    let today = timestamp[..timestamp.len().min(10)].to_owned();
    let latest_is_today = workspace
        .fx
        .trends
        .samples
        .last()
        .is_some_and(|sample| sample.timestamp.starts_with(&today));
    if workspace.fx.last_recorded != Some(signature)
        || (workspace.fx.last_recorded.is_none() && !latest_is_today)
    {
        workspace.fx.trends.record(metrics.clone(), &timestamp);
        workspace.fx.last_recorded = Some(signature);
        let _ = workspace.fx.trends.save(&workspace.fx.trends_path);
    }
    let previous = workspace.fx.trends.previous_before(&timestamp, 30).cloned();
    ui.add_space(12.0);
    theme::themed_card(ui, |ui| {
        section(ui, lang, "Tableau de bord de sécurité");
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} / 100", metrics.score))
                    .font(theme::bold(26.0))
                    .color(if metrics.score >= 80 {
                        palette.mint
                    } else if metrics.score >= 55 {
                        palette.orange
                    } else {
                        palette.error
                    }),
            );
            ui.label(
                RichText::new(tf(
                    lang,
                    "{} compte(s) analysé(s)",
                    &[&metrics.accounts.to_string()],
                ))
                .color(palette.muted),
            );
        });
        if let Some(previous) = previous {
            let delta = i32::from(metrics.score) - i32::from(previous.metrics.score);
            let text = match delta.cmp(&0) {
                std::cmp::Ordering::Greater => tf(
                    lang,
                    "Tendance sur 30 jours : {} points",
                    &[&format!("+{delta}")],
                ),
                std::cmp::Ordering::Less => tf(
                    lang,
                    "Tendance sur 30 jours : {} points",
                    &[&delta.to_string()],
                ),
                std::cmp::Ordering::Equal => t(lang, "Tendance sur 30 jours : stable"),
            };
            ui.label(
                RichText::new(format!(
                    "{text} · {}",
                    time_util::localized_date(&previous.timestamp, lang)
                ))
                .font(theme::semibold(11.5))
                .color(if delta >= 0 {
                    palette.mint
                } else {
                    palette.orange
                }),
            );
        }
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [
                ("Vides", metrics.empty),
                ("Faibles", metrics.weak),
                ("Réutilisés", metrics.reused),
                ("Anciens", metrics.old),
                ("Fuite connue", metrics.breached),
            ] {
                theme::badge(
                    ui,
                    &format!("{} : {}", t(lang, label), value),
                    palette.accent_bright,
                );
            }
        });
        if !workspace.fx.trends.samples.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(t(lang, "Évolution du score"))
                    .font(theme::semibold(12.0))
                    .color(palette.muted),
            );
            ScrollArea::horizontal()
                .id_salt("trend-scroll")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let start = workspace.fx.trends.samples.len().saturating_sub(30);
                        for sample in &workspace.fx.trends.samples[start..] {
                            Frame::new()
                                .fill(palette.canvas)
                                .corner_radius(CornerRadius::same(10))
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(format!("{}", sample.metrics.score))
                                                .font(theme::bold(16.0))
                                                .color(palette.text),
                                        );
                                        ui.label(
                                            RichText::new(time_util::localized_date(
                                                &sample.timestamp,
                                                lang,
                                            ))
                                            .font(theme::semibold(9.5))
                                            .color(palette.dim),
                                        );
                                    });
                                });
                        }
                    });
                });
        }
    });
}

/// Modal dialogs owned by the extended features.
pub(super) fn dialogs(
    ctx: &Context,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
    let palette = theme::palette_of(ctx);
    let mut action = None;

    if let Some(mut preset) = workspace.fx.import_preset {
        let mut close = false;
        let mut picked: Option<(ImportPreset, PathBuf)> = None;
        dialog(ctx, "import-preset", 500.0, |ui| {
            theme::eyebrow(ui, &t(lang, "IMPORTER"), palette.accent_bright);
            ui.label(
                RichText::new(t(lang, "Importer depuis un autre gestionnaire"))
                    .font(theme::bold(20.0))
                    .color(palette.text),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for option in ImportPreset::ALL {
                    if theme::nav_link(ui, &t(lang, option.label()), option == preset).clicked() {
                        preset = option;
                        workspace.fx.import_error = None;
                    }
                }
            });
            ui.add_space(6.0);
            if preset.needs_password() {
                field(
                    ui,
                    &t(lang, "Mot de passe du fichier KDBX"),
                    &mut workspace.fx.import_password,
                    true,
                );
            }
            ui.label(
                RichText::new(tf(
                    lang,
                    "Formats acceptés : {}",
                    &[&preset.extensions().join(", ")],
                ))
                .font(theme::semibold(11.0))
                .color(palette.dim),
            );
            if let Some(error) = &workspace.fx.import_error {
                ui.label(
                    RichText::new(error)
                        .font(theme::semibold(11.5))
                        .color(palette.orange),
                );
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::pill_button(ui, &t(lang, "Choisir un fichier…"), true).clicked() {
                    let picked_file = rfd::FileDialog::new()
                        .add_filter(t(lang, "Fichier d'import"), preset.extensions())
                        .pick_file();
                    if let Some(path) = picked_file {
                        picked = Some((preset, path));
                    }
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    close = true;
                }
            });
        });
        workspace.fx.import_preset = if close { None } else { Some(preset) };
        if let Some((preset, path)) = picked {
            workspace.fx.import_preset = Some(preset);
            workspace.after_native_dialog();
            let outcome = (|| -> Result<Vec<Document>, VaultError> {
                let metadata = std::fs::metadata(&path).map_err(|_| VaultError::InvalidImport)?;
                if metadata.len() > 20 * 1024 * 1024 {
                    return Err(VaultError::InvalidImport);
                }
                let bytes = std::fs::read(&path).map_err(|_| VaultError::InvalidImport)?;
                kitten_vault::importers::parse_import(
                    preset,
                    &bytes,
                    workspace.fx.import_password.as_str(),
                )
            })();
            match outcome {
                Ok(documents) if !documents.is_empty() => {
                    let label = t(lang, preset.label());
                    workspace.fx.import_preset = None;
                    workspace.fx.import_password = Zeroizing::default();
                    workspace.fx.import_error = None;
                    action = Some(WorkspaceAction::ImportDocuments(documents, label));
                }
                Ok(_) => {
                    workspace.fx.import_error =
                        Some(t(lang, "Aucun document importable dans ce fichier.").to_owned());
                }
                Err(error) => {
                    workspace.fx.import_error = Some(error.to_string());
                }
            }
        }
    }

    if let Some(destination) = workspace.fx.export_destination.clone() {
        let mut close = false;
        let mut submit = false;
        dialog(ctx, "export-selected", 480.0, |ui| {
            theme::eyebrow(ui, &t(lang, "EXPORTER"), palette.accent_bright);
            ui.label(
                RichText::new(t(lang, "Exporter la sélection chiffrée"))
                    .font(theme::bold(19.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(destination.display().to_string())
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
            ui.label(
                RichText::new(tf(
                    lang,
                    "{} document(s) sélectionné(s)",
                    &[&workspace.fx.export_ids.len().to_string()],
                ))
                .color(palette.muted),
            );
            ui.add_space(8.0);
            field(
                ui,
                &t(lang, "Profil de la copie"),
                &mut workspace.fx.export_profile,
                false,
            );
            field(
                ui,
                &t(lang, "Mot de passe dédié (8 caractères minimum)"),
                &mut workspace.fx.export_password,
                true,
            );
            field(
                ui,
                &t(lang, "Confirmation"),
                &mut workspace.fx.export_confirm,
                true,
            );
            if workspace.fx.export_password != workspace.fx.export_confirm {
                ui.label(
                    RichText::new(t(lang, "Les mots de passe diffèrent.")).color(palette.orange),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::pill_button(ui, &t(lang, "Exporter la sélection"), true).clicked() {
                    submit = true;
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    close = true;
                }
            });
        });
        if submit {
            if workspace.fx.export_password.chars().count() < 8
                || workspace.fx.export_password != workspace.fx.export_confirm
            {
                // Keep the dialog open; the mismatch message is already shown.
            } else {
                action = Some(WorkspaceAction::BulkExport {
                    destination,
                    profile: workspace.fx.export_profile.clone(),
                    password: workspace.fx.export_password.clone(),
                    ids: workspace.fx.export_ids.clone(),
                });
            }
        } else if close {
            workspace.fx.export_ids.clear();
            workspace.fx.export_destination = None;
            workspace.fx.export_password = Zeroizing::default();
            workspace.fx.export_confirm = Zeroizing::default();
        }
    }

    if workspace.fx.restore_pick_open {
        let mut close = false;
        let mut submit = false;
        let path_label = workspace
            .fx
            .restore_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        dialog(ctx, "restore-selected-login", 460.0, |ui| {
            theme::eyebrow(ui, &t(lang, "SAUVEGARDES"), palette.accent_bright);
            ui.label(
                RichText::new(t(lang, "Restaurer une sélection depuis une sauvegarde"))
                    .font(theme::bold(19.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(path_label.clone())
                    .font(theme::semibold(11.0))
                    .color(palette.dim),
            );
            ui.add_space(8.0);
            field(
                ui,
                &t(lang, "Profil"),
                &mut workspace.fx.restore_profile,
                false,
            );
            field(
                ui,
                &t(lang, "Mot de passe"),
                &mut workspace.fx.restore_password,
                true,
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::pill_button(ui, &t(lang, "Lire la sauvegarde"), true).clicked() {
                    submit = true;
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    close = true;
                }
            });
        });
        if submit && let Some(path) = workspace.fx.restore_path.clone() {
            workspace.fx.restore_pick_open = false;
            action = Some(WorkspaceAction::LoadRestoreCatalog {
                path,
                profile: workspace.fx.restore_profile.clone(),
                password: workspace.fx.restore_password.clone(),
            });
        } else if close {
            workspace.fx.restore_pick_open = false;
            workspace.fx.restore_path = None;
            workspace.fx.restore_password = Zeroizing::default();
        }
    }

    if workspace.fx.restore_catalog_open {
        let mut close = false;
        let mut submit = false;
        dialog(ctx, "restore-selected-catalog", 520.0, |ui| {
            theme::eyebrow(ui, &t(lang, "SAUVEGARDES"), palette.accent_bright);
            ui.label(
                RichText::new(t(lang, "Restaurer une sélection depuis une sauvegarde"))
                    .font(theme::bold(19.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(t(
                    lang,
                    "Les documents cochés sont ajoutés ou remplacés dans le coffre ouvert.",
                ))
                .color(palette.muted),
            );
            ui.add_space(6.0);
            input(
                ui,
                &mut workspace.fx.restore_query,
                &t(lang, "Rechercher un document"),
                false,
                300.0,
            );
            ui.add_space(6.0);
            let query = workspace.fx.restore_query.trim().to_lowercase();
            ScrollArea::vertical()
                .id_salt("restore-catalog")
                .max_height(280.0)
                .show(ui, |ui| {
                    for (id, site) in &workspace.fx.restore_catalog {
                        if !query.is_empty() && !site.to_lowercase().contains(&query) {
                            continue;
                        }
                        let mut checked = workspace.fx.restore_ids.contains(id);
                        if ui.checkbox(&mut checked, site).changed() {
                            if checked {
                                workspace.fx.restore_ids.insert(id.clone());
                            } else {
                                workspace.fx.restore_ids.remove(id);
                            }
                        }
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::pill_button(ui, &t(lang, "Restaurer la sélection"), true).clicked() {
                    submit = true;
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    close = true;
                }
            });
        });
        if submit && !workspace.fx.restore_ids.is_empty() {
            if let Some(path) = workspace.fx.restore_path.clone() {
                let profile = if workspace.fx.restore_profile.trim().is_empty() {
                    workspace.vault.profile().to_owned()
                } else {
                    workspace.fx.restore_profile.clone()
                };
                action = Some(WorkspaceAction::RestoreSelected {
                    path,
                    profile,
                    password: workspace.fx.restore_password.clone(),
                    ids: workspace.fx.restore_ids.iter().cloned().collect(),
                });
            }
        } else if close {
            workspace.fx.restore_catalog_open = false;
            workspace.fx.restore_catalog.clear();
            workspace.fx.restore_ids.clear();
            workspace.fx.restore_path = None;
            workspace.fx.restore_password = Zeroizing::default();
        }
    }

    if workspace.fx.temp_confirm {
        let path = workspace.fx.temp_path.trim().to_owned();
        let mut close = false;
        let mut submit = false;
        dialog(ctx, "secure-delete", 440.0, |ui| {
            theme::eyebrow(ui, &t(lang, "SUPPRESSION SÉCURISÉE"), palette.orange);
            ui.label(
                RichText::new(t(lang, "Écraser puis supprimer ce fichier ?"))
                    .font(theme::bold(19.0))
                    .color(palette.text),
            );
            ui.label(
                RichText::new(path.clone())
                    .font(theme::semibold(11.5))
                    .color(palette.muted),
            );
            ui.label(
                RichText::new(t(
                    lang,
                    "Le contenu est écrasé par des données aléatoires avant suppression. Cette action est irréversible.",
                ))
                .color(palette.muted),
            );
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if theme::pill_button(ui, &t(lang, "Écraser et supprimer"), true).clicked() {
                    submit = true;
                }
                if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                    close = true;
                }
            });
        });
        if submit && !path.is_empty() {
            workspace.fx.temp_confirm = false;
            workspace.fx.temp_path.clear();
            if workspace
                .fx
                .last_temp_export
                .as_ref()
                .is_some_and(|last| last == Path::new(&path))
            {
                workspace.fx.last_temp_export = None;
            }
            action = Some(WorkspaceAction::SecureDelete(PathBuf::from(path)));
        } else if close {
            workspace.fx.temp_confirm = false;
        }
    }

    action
}

/// Daily automated restore test of the latest valid backup, logged to the audit file.
pub(super) fn scheduled_restore_test(workspace: &mut Workspace) {
    let today = time_util::now_rfc3339();
    let today = today[..today.len().min(10)].to_owned();
    if workspace.fx.last_restore_test_day.as_deref() == Some(today.as_str()) {
        return;
    }
    let latest = workspace
        .vault
        .list_backups()
        .into_iter()
        .filter(|backup| backup.valid)
        .max_by_key(|backup| backup.timestamp);
    let Some(backup) = latest else {
        return;
    };
    let result = workspace.vault.test_backup_with_current_keys(&backup.path);
    let detail = match &result {
        Ok(()) => "ok".to_owned(),
        Err(error) => format!("erreur: {error}"),
    };
    audit::log(workspace.vault.path(), "scheduled_restore_test", &detail);
    diagnostics::log("scheduled_restore_test", &detail);
    workspace.fx.last_restore_test_day = Some(today);
}

/// Keyboard shortcuts: Ctrl+1/2/3 switch list tabs and Ctrl+PageUp/PageDown
/// cycle through categories.
pub(super) fn shortcuts(workspace: &mut Workspace, ctx: &Context) -> bool {
    if workspace.screen != Screen::Documents || workspace.edit.is_some() || workspace.report {
        return false;
    }
    let (tab, cycle) = ctx.input(|input| {
        let ctrl = input.modifiers.command && !input.modifiers.alt;
        let tab = if ctrl && input.key_pressed(egui::Key::Num1) {
            Some(Tab::All)
        } else if ctrl && input.key_pressed(egui::Key::Num2) {
            Some(Tab::Favorites)
        } else if ctrl && input.key_pressed(egui::Key::Num3) {
            Some(Tab::Trash)
        } else {
            None
        };
        let cycle = if ctrl && input.key_pressed(egui::Key::PageDown) {
            Some(1_i32)
        } else if ctrl && input.key_pressed(egui::Key::PageUp) {
            Some(-1_i32)
        } else {
            None
        };
        (tab, cycle)
    });
    let mut changed = false;
    if let Some(tab) = tab {
        workspace.tab = tab;
        workspace.selection = None;
        workspace.page = 0;
        workspace.reveal_until = None;
        workspace.reveal_pending = false;
        changed = true;
    }
    if let Some(step) = cycle {
        let mut categories: Vec<String> = workspace
            .vault
            .entries()
            .iter()
            .map(|document| document.category.clone())
            .filter(|category| !category.trim().is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !categories.is_empty() {
            categories.sort();
            let current = workspace
                .filter_category
                .as_ref()
                .and_then(|active| categories.iter().position(|item| item == active));
            let next = match (current, step) {
                (None, 1) => Some(0),
                (None, _) => None,
                (Some(index), 1) => Some((index + 1) % (categories.len() + 1)),
                (Some(index), _) if index == 0 => None,
                (Some(index), _) => Some(index - 1),
            };
            workspace.filter_category = next.and_then(|index| categories.get(index).cloned());
            workspace.page = 0;
            changed = true;
        }
    }
    changed
}
