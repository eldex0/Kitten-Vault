use super::*;

fn is_web_url(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    url.starts_with("https://") || url.starts_with("http://")
}

/// Opens an http(s) URL in the default browser.
fn open_url(url: &str) {
    let url = url.trim();
    if !is_web_url(url) {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let wide =
            |text: &str| -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() };
        let operation = wide("open");
        let target = wide(url);
        // SAFETY: both strings are null-terminated and live for the call.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                operation.as_ptr(),
                target.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

pub(super) fn detail(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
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
                        let response = ui
                            .scope(|ui| theme::badge(ui, tag, theme::tag_color(tag)))
                            .response
                            .interact(egui::Sense::click())
                            .on_hover_text(t(lang, "Filtrer sur cette étiquette"));
                        if response.clicked() {
                            workspace.filter_tag = Some(tag.clone());
                            workspace.page = 0;
                        }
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
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&document.url).color(palette.accent_bright));
                                if is_web_url(&document.url)
                                    && theme::nav_link(ui, &t(lang, "Ouvrir le site"), false)
                                        .clicked()
                                {
                                    open_url(&document.url);
                                }
                            });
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
                    if features::is_previewable(&attachment.name)
                        && theme::nav_link(ui, &t(lang, "Aperçu"), false).clicked()
                    {
                        workspace.fx.preview_target =
                            Some((document.id.clone(), index, attachment.name.clone()));
                        workspace.fx.preview_texture = None;
                        workspace.fx.preview_zoom = 1.0;
                        workspace.fx.preview_rotation = 0;
                    }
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
                    if active
                        && theme::nav_link(ui, &t(lang, "Comparer / restaurer des champs"), false)
                            .clicked()
                    {
                        workspace.fx.compare_left = Some(item.id.clone());
                        workspace.fx.compare_right = None;
                        workspace.fx.compare_query.clear();
                        workspace.fx.compare_fields.clear();
                    }
                });
            }
            features::detail_extras(ui, lang, workspace, &document, &mut action);
        });
    action
}
