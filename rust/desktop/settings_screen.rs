use super::*;

pub(super) fn settings_screen(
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
                    ("Copier le mot de passe", &mut shortcuts.copy_password),
                    ("Copier l’identifiant", &mut shortcuts.copy_username),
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

pub(super) fn accent_label(code: &str) -> &'static str {
    ACCENTS
        .iter()
        .find(|(name, _)| *name == code)
        .map_or("Violet", |(_, label)| *label)
}

pub(super) fn section(ui: &mut Ui, lang: &str, title: &str) {
    let palette = theme::palette_of(ui.ctx());
    ui.label(
        RichText::new(t(lang, title))
            .font(theme::semibold(15.0))
            .color(palette.text),
    );
    ui.separator();
}
