use super::*;

impl Desktop {
    pub(super) fn render(&mut self, ctx: &Context) {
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
                if !workspace.vault.is_read_only() {
                    features::scheduled_restore_test(workspace);
                }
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
                    let now = kitten_vault::time_util::now_timestamp_micros();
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
            self.palette_quick = false;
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
        if self.workspace.is_some()
            && !self.palette_open
            && self
                .hotkey
                .as_ref()
                .is_some_and(GlobalHotkey::quick_pressed)
        {
            self.palette_open = true;
            self.palette_quick = true;
            self.palette_query.clear();
            self.palette_index = 0;
            self.palette_focus = true;
            audit::log(&self.locked.path, "global_hotkey", "quick_search");
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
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
                        self.palette_quick = false;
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
                    "copy_password" => self.copy_selected(ctx, false),
                    "copy_username" => self.copy_selected(ctx, true),
                    _ => {}
                }
            }
        }
        if self.workspace.is_some() && !self.palette_open {
            let modal = self.workspace.as_ref().is_some_and(Workspace::modal_open);
            if !modal
                && let Some(workspace) = self.workspace.as_mut()
                && features::shortcuts(workspace, ctx)
            {
                ctx.request_repaint();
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
                    let title_rect =
                        egui::Rect::from_center_size(bar.center(), Vec2::new(190.0, bar.height()));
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
                    let title_rect =
                        egui::Rect::from_center_size(bar.center(), Vec2::new(190.0, bar.height()));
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
                                let extra_action =
                                    features::settings_extras(ui, lang, &mut self.draft, workspace);
                                action = action.take().or(settings_action).or(extra_action);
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
                                let extra_action = features::backups_extras(ui, lang, workspace);
                                action = action.take().or(backups_action).or(extra_action);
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
                                            &mut workspace.fx,
                                            &mut workspace.vault,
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
                                        features::dashboard(ui, lang, workspace);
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
                                        features::dashboard(ui, lang, workspace);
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
            if workspace.verify_form.is_some() {
                let mut verify_action = None;
                dialog(ctx, "verify-dialog", 430.0, |ui| {
                    if let Some(form) = &mut workspace.verify_form {
                        theme::eyebrow(ui, &t(lang, "Sauvegardes"), palette.accent_bright);
                        ui.label(
                            RichText::new(t(lang, "Vérifier l’intégrité du coffre"))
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
                                verify_action = Some(WorkspaceAction::SubmitVerifyVault);
                            }
                            if theme::pill_button(ui, &t(lang, "Annuler"), false).clicked() {
                                verify_action = Some(WorkspaceAction::CancelVerifyVault);
                            }
                        });
                    }
                });
                action = action.take().or(verify_action);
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
            if let Some(feature_action) = features::dialogs(ctx, lang, workspace) {
                action = Some(feature_action);
            }
        }

        if self.palette_open && self.workspace.is_some() {
            if self.palette_quick {
                if let Some(palette_action) = self.quick_palette(ctx) {
                    action = Some(palette_action);
                }
            } else if let Some(palette_action) = self.command_palette(ctx) {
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

    pub(super) fn command_palette(&mut self, ctx: &Context) -> Option<WorkspaceAction> {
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
            self.palette_quick = false;
            self.palette_query.clear();
        }
        if let Some(kind) = chosen {
            self.palette_open = false;
            self.palette_quick = false;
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

    /// Quick-search palette: filter vault entries and copy a password or a
    /// TOTP code without leaving the current screen.
    pub(super) fn quick_palette(&mut self, ctx: &Context) -> Option<WorkspaceAction> {
        let lang = self.language;
        let palette = self.palette;
        let query = SearchQuery::parse(self.palette_query.trim());
        let mut rows: Vec<(String, WorkspaceAction)> = Vec::new();
        if let Some(workspace) = &self.workspace {
            let now = (kitten_vault::time_util::now_timestamp_micros() / 1_000_000) as u64;
            for document in workspace.vault.entries() {
                if rows.len() >= 60 {
                    break;
                }
                if !query.is_empty() && !query.matches(document, None) {
                    continue;
                }
                let base = if document.username.is_empty() {
                    document.site.clone()
                } else {
                    format!("{} · {}", document.site, document.username)
                };
                if document.kind == Kind::Account && !document.password.is_empty() {
                    rows.push((
                        format!("{base} — {}", t(lang, "Copier le mot de passe")),
                        WorkspaceAction::Copy(Zeroizing::new(document.password.clone())),
                    ));
                } else if document.kind == Kind::Note && !document.notes.trim().is_empty() {
                    rows.push((
                        format!("{base} — {}", t(lang, "Copier la note")),
                        WorkspaceAction::Copy(Zeroizing::new(document.notes.clone())),
                    ));
                }
                for totp in document.totp_list() {
                    if rows.len() >= 60 {
                        break;
                    }
                    if let Ok(code) = totp.code(now) {
                        let label = if totp.label.trim().is_empty() {
                            t(lang, "Copier le code TOTP")
                        } else {
                            format!("{} ({})", t(lang, "Copier le code TOTP"), totp.label)
                        };
                        rows.push((
                            format!("{base} — {label}"),
                            WorkspaceAction::Copy(Zeroizing::new(code)),
                        ));
                    }
                }
            }
        }
        if rows.is_empty() {
            self.palette_index = 0;
        } else if self.palette_index >= rows.len() {
            self.palette_index = rows.len() - 1;
        }
        let mut chosen: Option<usize> = None;
        let mut close = false;
        dialog(ctx, "quick-palette", 540.0, |ui| {
            theme::eyebrow(ui, &t(lang, "RECHERCHE RAPIDE"), palette.accent_bright);
            ui.label(
                RichText::new(t(lang, "Copier un secret sans quitter la fenêtre"))
                    .font(theme::semibold(11.5))
                    .color(palette.muted),
            );
            ui.add_space(4.0);
            let input_response = input(
                ui,
                &mut self.palette_query,
                &t(lang, "Rechercher un document…"),
                false,
                490.0,
            );
            if self.palette_focus {
                input_response.request_focus();
                self.palette_focus = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) && !rows.is_empty() {
                self.palette_index = (self.palette_index + 1) % rows.len();
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) && !rows.is_empty() {
                self.palette_index = (self.palette_index + rows.len() - 1) % rows.len();
            }
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) && !rows.is_empty() {
                chosen = Some(self.palette_index);
            }
            ui.add_space(6.0);
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                if rows.is_empty() {
                    ui.label(RichText::new(t(lang, "Aucun document")).color(palette.dim));
                }
                for (index, (label, _)) in rows.iter().enumerate() {
                    let selected = index == self.palette_index;
                    let response = theme::row_widget(ui, label, selected, palette.accent_bright);
                    if response.clicked() {
                        chosen = Some(index);
                    }
                    if response.hovered() {
                        self.palette_index = index;
                    }
                }
            });
        });
        if close {
            self.palette_open = false;
            self.palette_quick = false;
            self.palette_query.clear();
            return None;
        }
        if let Some(index) = chosen {
            self.palette_open = false;
            self.palette_quick = false;
            self.palette_query.clear();
            return rows.into_iter().nth(index).map(|(_, action)| action);
        }
        None
    }

    pub(super) fn track_window(&mut self, ctx: &Context) {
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

    pub(super) fn flush_window(&mut self, force: bool) {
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

    pub(super) fn fit_window(&mut self, ctx: &Context) {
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
    pub(super) fn window_edges(&self, ctx: &Context) {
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

    pub(super) fn gate(&mut self, ctx: &Context, ui: &mut Ui) -> Option<WorkspaceAction> {
        let lang = self.language;
        let palette = self.palette;
        let mut new_file = None;
        let mut open_file = None;
        let mut recent_chosen = None;
        let recent: Vec<PathBuf> = self
            .profile_book
            .recent_existing()
            .into_iter()
            .filter(|path| *path != self.locked.path)
            .take(5)
            .collect();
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
                        self.locked.clear_retry();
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
                        let choices: Vec<(String, String, Color32)> = self
                            .locked
                            .names
                            .iter()
                            .map(|name| {
                                let style = self.profile_book.style(name);
                                let color =
                                    theme::palette(palette.dark, &style.color).accent_bright;
                                (name.clone(), profile_label(name, &style), color)
                            })
                            .collect();
                        let selected_text = choices
                            .iter()
                            .find(|(name, ..)| *name == self.locked.selected)
                            .map_or_else(
                                || RichText::new(&self.locked.selected).color(palette.text),
                                |(_, label, color)| RichText::new(label).color(*color),
                            );
                        let mut picked = None;
                        egui::ComboBox::from_id_salt("profile")
                            .width(card_width.min(360.0))
                            .wrap_mode(egui::TextWrapMode::Truncate)
                            .selected_text(selected_text)
                            .show_ui(ui, |ui| {
                                for (name, label, color) in &choices {
                                    if ui
                                        .selectable_label(
                                            *name == self.locked.selected,
                                            RichText::new(label).color(*color),
                                        )
                                        .clicked()
                                    {
                                        picked = Some(name.clone());
                                    }
                                }
                            });
                        if let Some(name) = picked {
                            self.locked.selected = name;
                        }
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
                    if !exists && !self.locked.password.is_empty() {
                        let strength = password_strength(&self.locked.password);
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
                                "Tentatives échouées : {}/10",
                                &[&self.locked.failures.min(10).to_string()],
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
            if !recent.is_empty() && self.pending.is_none() && self.locked.migration.is_none() {
                ui.add_space(18.0);
                Frame::new()
                    .fill(palette.surface)
                    .corner_radius(CornerRadius::same(18))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width((ui.available_width() - 8.0).clamp(260.0, 420.0));
                        ui.label(
                            RichText::new(t(lang, "Coffres récents"))
                                .font(theme::semibold(12.0))
                                .color(palette.muted),
                        );
                        ui.add_space(4.0);
                        for path in &recent {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy()
                                .into_owned();
                            let folder = path
                                .parent()
                                .and_then(|parent| parent.file_name())
                                .map(|dir| dir.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let label = if folder.is_empty() {
                                name
                            } else {
                                format!("{name} · {folder}")
                            };
                            if theme::nav_link(ui, &label, false)
                                .on_hover_text(path.display().to_string())
                                .clicked()
                            {
                                recent_chosen = Some(path.clone());
                            }
                        }
                    });
            }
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
        if let Some(path) = recent_chosen {
            self.select_file(path, ctx);
        }
        None
    }
}

/// Shows the profile avatar before its name when one is set.
fn profile_label(name: &str, style: &ProfileStyle) -> String {
    let avatar = style.clean_avatar();
    if avatar.is_empty() {
        name.to_owned()
    } else {
        format!("{avatar}  {name}")
    }
}
