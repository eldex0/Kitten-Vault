use super::*;

pub(super) type ReportData = (Vec<(String, Vec<String>)>, Vec<(String, String)>);

pub(super) fn report_data(
    workspace: &Workspace,
    lang: &str,
    motif: ReportMotif,
    filter: &str,
) -> ReportData {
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

pub(super) fn report_motif_label(motif: ReportMotif) -> &'static str {
    match motif {
        ReportMotif::All => "Tous les motifs",
        ReportMotif::Empty => "Mot de passe vide",
        ReportMotif::Weak => "Mot de passe faible",
        ReportMotif::Reused => "Mot de passe réutilisé",
        ReportMotif::Old => "Mot de passe ancien",
        ReportMotif::Breach => "Site connu pour fuite",
    }
}

pub(super) fn report(
    ui: &mut Ui,
    lang: &str,
    workspace: &mut Workspace,
) -> Option<WorkspaceAction> {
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
