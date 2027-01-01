use super::*;

pub(super) fn base_text(ui: &Ui) -> f32 {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .map_or(14.0, |font| font.size)
}

pub(super) fn history_label(action: &str) -> &str {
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

pub(super) fn strength_bar(ui: &mut Ui, percent: u8, color: Color32) {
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

pub(super) fn totp_bar(ui: &mut Ui, fraction: f32, color: Color32) {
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

pub(super) fn attachment_kind(name: &str) -> (Icon, &'static str) {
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

pub(super) const TOTP_ICONS: [(&str, &str); 5] = [
    ("", "Aucune"),
    ("shield", "Bouclier"),
    ("lock", "Cadenas"),
    ("star", "Favori"),
    ("note", "Note"),
];

pub(super) fn totp_icon_label(code: &str) -> &'static str {
    TOTP_ICONS
        .iter()
        .find(|(value, _)| *value == code)
        .map_or("Aucune", |(_, label)| label)
}

pub(super) fn field_kind_label(kind: FieldKind) -> &'static str {
    match kind {
        FieldKind::Text => "Texte",
        FieldKind::Hidden => "Masqué",
        FieldKind::Multiline => "Multiligne",
        FieldKind::Url => "URL",
        FieldKind::Date => "Date",
        FieldKind::Checkbox => "Case à cocher",
    }
}

pub(super) fn totp_icon_name(code: &str) -> Option<Icon> {
    match code {
        "shield" => Some(Icon::Shield),
        "lock" => Some(Icon::Lock),
        "star" => Some(Icon::Star),
        "note" => Some(Icon::Note),
        _ => None,
    }
}

pub(super) fn editor(
    ui: &mut Ui,
    lang: &str,
    document: &mut Document,
    custom_fields: &mut Vec<CustomField>,
    spell_results: &mut Option<Vec<String>>,
    spell_french: &mut bool,
    fx: &mut FeatureState,
    vault: &mut Vault,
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
            let mut move_up = None;
            let mut move_down = None;
            for (index, field) in custom_fields.iter_mut().enumerate() {
                Frame::new()
                    .fill(palette.canvas)
                    .corner_radius(CornerRadius::same(10))
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            input(ui, &mut field.name, &t(lang, "Nom du champ"), false, 140.0);
                            egui::ComboBox::from_id_salt(("field-kind", index))
                                .selected_text(t(lang, field_kind_label(field.kind)))
                                .width(120.0)
                                .show_ui(ui, |ui| {
                                    for kind in FieldKind::ALL {
                                        ui.selectable_value(
                                            &mut field.kind,
                                            kind,
                                            t(lang, field_kind_label(kind)),
                                        );
                                    }
                                });
                            if theme::nav_link(ui, "↑", false)
                                .on_hover_text(t(lang, "Monter"))
                                .clicked()
                            {
                                move_up = Some(index);
                            }
                            if theme::nav_link(ui, "↓", false)
                                .on_hover_text(t(lang, "Descendre"))
                                .clicked()
                            {
                                move_down = Some(index);
                            }
                            if theme::nav_link(ui, &t(lang, "Retirer"), false).clicked() {
                                remove = Some(index);
                            }
                        });
                        match field.kind {
                            FieldKind::Multiline => {
                                input_multiline(ui, &mut field.value, 460.0, 2);
                            }
                            FieldKind::Checkbox => {
                                let mut checked =
                                    matches!(field.value.as_str(), "true" | "1" | "oui" | "Oui");
                                if ui.checkbox(&mut checked, t(lang, "Coché")).changed() {
                                    field.value = if checked { "true" } else { "false" }.to_owned();
                                }
                            }
                            FieldKind::Hidden => {
                                input(ui, &mut field.value, &t(lang, "Valeur"), true, 360.0);
                            }
                            _ => {
                                input(ui, &mut field.value, &t(lang, "Valeur"), false, 360.0);
                            }
                        }
                    });
            }
            if let Some(index) = remove {
                custom_fields.remove(index);
            }
            if let Some(index) = move_up
                && index > 0
                && index < custom_fields.len()
            {
                custom_fields.swap(index, index - 1);
            }
            if let Some(index) = move_down
                && index + 1 < custom_fields.len()
            {
                custom_fields.swap(index, index + 1);
            }
            if custom_fields.len() < 100
                && theme::nav_link(ui, &t(lang, "Ajouter un champ"), false).clicked()
            {
                custom_fields.push(CustomField::new(String::new(), String::new()));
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
        if let Some(extra_action) = features::editor_extras(ui, lang, document, fx, vault) {
            action = Some(extra_action);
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
