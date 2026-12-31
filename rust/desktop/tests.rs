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
            let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0], size[1]));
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
    let (mut expired, _) = Locked::new(path.clone());
    // The waiting period is over, but the count stays for escalation.
    assert_eq!(expired.failures, 5);
    assert!(expired.retry_at.is_none());
    expired.clear_retry();
    for _ in 0..5 {
        expired.record_failure();
    }
    assert_eq!(expired.failures, 10);
    let hard_delay = expired
        .retry_at
        .expect("hard lockout")
        .saturating_duration_since(Instant::now());
    assert!(hard_delay > Duration::from_secs(30));
    expired.clear_failures();
    let (cleared, _) = Locked::new(path);
    assert_eq!(cleared.failures, 0);
    assert!(!lockout_path(&cleared.path).exists());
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
