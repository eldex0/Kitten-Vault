use super::*;

pub(super) fn backup_label_source(label: &str) -> &str {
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

pub(super) fn backups_screen(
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
            if theme::pill_button(ui, &t(lang, "Vérifier l’intégrité du coffre"), false).clicked()
            {
                action = Some(WorkspaceAction::VerifyVault);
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
            let date = kitten_vault::time_util::format_utc_micros(backup.timestamp)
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
