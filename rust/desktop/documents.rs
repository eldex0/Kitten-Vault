use super::*;

pub(super) fn documents(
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
    let search_response = Frame::new()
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
            )
        })
        .inner;
    if search_response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
        let query = workspace.filter.trim().to_owned();
        features::remember_search(workspace, &query);
    }
    if workspace.filter.trim().is_empty() && !workspace.fx.search_history.is_empty() {
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(t(lang, "Recherches récentes"))
                    .font(theme::semibold(10.5))
                    .color(palette.dim),
            );
            for term in &workspace.fx.search_history {
                if theme::nav_link(ui, term, false).clicked() {
                    picked = Some(term.clone());
                }
            }
        });
        if let Some(term) = picked {
            *workspace.filter = term;
        }
    }
    if let Some(toolbar_action) = features::documents_toolbar(ui, lang, workspace) {
        action = Some(toolbar_action);
    }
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
    let parsed_query = SearchQuery::parse(workspace.filter.trim());
    let mut visible: Vec<&Document> = list
        .iter()
        .copied()
        .filter(|document| {
            let matches_query = parsed_query.is_empty() || parsed_query.matches(document, None);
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
                if workspace.fx.bulk_mode && workspace.tab != Tab::Trash {
                    let mut checked = workspace.fx.bulk.contains(&document.id);
                    if ui.checkbox(&mut checked, "").changed() {
                        if checked {
                            workspace.fx.bulk.insert(document.id.clone());
                        } else {
                            workspace.fx.bulk.remove(&document.id);
                        }
                    }
                }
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
                    if workspace.fx.bulk_mode && workspace.tab != Tab::Trash {
                        if !workspace.fx.bulk.remove(&document.id) {
                            workspace.fx.bulk.insert(document.id.clone());
                        }
                    } else {
                        clicked = Some(document.id.clone());
                    }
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

pub(super) fn truncate_chars(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

pub(super) fn title_job(
    text: &str,
    filter: &str,
    palette: &theme::Palette,
) -> egui::text::LayoutJob {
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

pub(super) fn document_row(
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

pub(super) fn preview_card(
    ui: &mut Ui,
    lang: &str,
    document: &Document,
    attachments: usize,
    rtl: bool,
) {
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

pub(super) fn statistics(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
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
