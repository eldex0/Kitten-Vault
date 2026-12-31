use std::{fs, path::Path};

use kitten_vault::settings::reset_to_defaults;
use kitten_vault::{Document, Kind, Settings, Vault, VaultError, VaultFile};

const PASSWORD: &str = "fixture-password-only";

fn note(title: &str) -> Document {
    let mut document = Document::new(Kind::Note);
    document.site = title.into();
    document.notes = format!("Contenu {title}");
    document
}

fn reopen(path: &Path, password: &str) -> Vault {
    VaultFile::read(path)
        .unwrap()
        .unlock("Synthetic", password, false)
        .unwrap()
}

#[test]
fn permanent_delete_empty_trash_and_retention_follow_the_expected_rules() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trash.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let first = note("Première");
    let first_id = first.id.clone();
    let second = note("Deuxième");
    let second_id = second.id.clone();
    vault.save_document(first).unwrap();
    vault.save_document(second).unwrap();
    vault.move_to_trash(&first_id).unwrap();
    vault.move_to_trash(&second_id).unwrap();
    // A fresh entry is kept by the 30-day retention.
    assert_eq!(vault.purge_trash(30).unwrap(), 0);
    assert_eq!(vault.trash().len(), 2);
    vault.permanently_delete(&first_id).unwrap();
    assert_eq!(vault.trash().len(), 1);
    assert!(vault.trash().iter().all(|item| item.id != first_id));
    assert!(vault.history().iter().all(|item| item.entry_id != first_id));
    // Zero days removes every trashed entry older than the current day boundary.
    let _ = vault.purge_trash(0).unwrap();
    vault.empty_trash().unwrap();
    assert!(vault.trash().is_empty());
    let reopened = reopen(&path, PASSWORD);
    assert!(reopened.trash().is_empty());
    assert_eq!(reopened.entries().len(), 0);

    let mut read_only = VaultFile::read(&path)
        .unwrap()
        .unlock("Synthetic", PASSWORD, true)
        .unwrap();
    assert!(matches!(
        read_only.permanently_delete("missing"),
        Err(VaultError::ReadOnly)
    ));
}

#[test]
fn permanent_deletion_and_trash_purges_keep_no_history_or_orphan_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("purge-history.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();

    let mut first = note("Historique");
    let first_id = first.id.clone();
    vault.save_document(first.clone()).unwrap();
    let attachment = dir.path().join("preuve.txt");
    fs::write(&attachment, b"secret attachment").unwrap();
    vault.add_attachment(&first_id, &attachment).unwrap();
    first = vault.entries()[0].clone();
    first.notes = "Version 2".into();
    vault.save_document(first).unwrap();
    let second = note("Autre");
    let second_id = second.id.clone();
    vault.save_document(second).unwrap();
    let third = note("Retention");
    let third_id = third.id.clone();
    vault.save_document(third).unwrap();
    for id in [&first_id, &second_id, &third_id] {
        vault.move_to_trash(id).unwrap();
    }

    vault.permanently_delete(&first_id).unwrap();
    assert!(vault.history().iter().all(|item| item.entry_id != first_id));
    assert!(
        vault
            .history()
            .iter()
            .any(|item| item.entry_id == second_id)
    );
    assert_eq!(vault.cleanup_orphan_attachments().unwrap(), 0);

    assert_eq!(vault.purge_trash(0).unwrap(), 2);
    assert!(vault.history().is_empty());
    let fourth = note("Vider");
    let fourth_id = fourth.id.clone();
    vault.save_document(fourth).unwrap();
    vault.move_to_trash(&fourth_id).unwrap();
    assert!(
        vault
            .history()
            .iter()
            .any(|item| item.entry_id == fourth_id)
    );
    vault.empty_trash().unwrap();
    assert!(vault.history().is_empty());
    assert!(vault.trash().is_empty());

    let reopened = reopen(&path, PASSWORD);
    assert!(reopened.history().is_empty());
    assert_eq!(reopened.entries().len(), 0);
}

#[test]
fn backups_are_listed_cleaned_and_keep_the_restore_safety_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backups.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault.save_document(note("Document")).unwrap();
    let first = vault.create_backup("manual").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let second = vault.create_backup("manual").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    let safety = vault.create_backup("before_restore").unwrap().unwrap();
    assert!(first.exists() && second.exists() && safety.exists());
    assert!(
        first
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("vault_manual_")
    );
    let listed = vault.list_backups();
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[0].path, safety);
    assert_eq!(listed[0].label, "before_restore");
    assert_eq!(listed[1].path, second);
    assert_eq!(listed[1].label, "manual");

    vault.cleanup_backups(1).unwrap();
    assert!(safety.exists(), "the safety copy is always kept");
    assert!(second.exists());
    assert!(!first.exists());
    assert!(matches!(
        vault.cleanup_backups(0),
        Err(VaultError::InvalidRetention)
    ));
    assert!(matches!(
        vault.cleanup_backups(101),
        Err(VaultError::InvalidRetention)
    ));
}

#[test]
fn restoring_a_backup_creates_a_safety_copy_and_requires_the_backup_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("restore.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault.save_document(note("Avant")).unwrap();
    let backup = vault.create_backup("manual").unwrap().unwrap();
    vault
        .change_password(PASSWORD, "other-password-123")
        .unwrap();
    vault.save_document(note("Après")).unwrap();

    let invalid = dir.path().join("not-a-vault.pmvault");
    fs::write(&invalid, b"not a vault").unwrap();
    assert!(matches!(
        vault.restore_backup(&invalid),
        Err(VaultError::InvalidBackup)
    ));

    vault.restore_backup(&backup).unwrap();
    assert!(vault.is_read_only());
    let backups = vault.list_backups();
    assert!(
        backups
            .iter()
            .any(|item| item.name.starts_with("vault_before_restore_"))
    );
    assert!(matches!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Synthetic", "other-password-123", true),
        Err(VaultError::WrongPassword)
    ));
    let restored = VaultFile::read(&path)
        .unwrap()
        .unlock("Synthetic", PASSWORD, true)
        .unwrap();
    let sites: Vec<&str> = restored
        .entries()
        .iter()
        .map(|doc| doc.site.as_str())
        .collect();
    assert_eq!(sites, vec!["Avant"]);
}

#[test]
fn settings_round_trip_validation_and_invalid_file_preservation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kitten-settings.json");
    let mut settings = Settings::default();
    settings.theme = "light".into();
    settings.accent = "green".into();
    settings.font_size = 16;
    settings.sidebar_width = 260;
    settings.language = "es".into();
    settings.auto_lock_minutes = 15;
    settings.lock_on_minimize = false;
    settings.clipboard_clear_seconds = 45;
    settings.confirm_password_reveal = false;
    settings.backup_retention = 7;
    settings.trash_retention_days = 90;
    settings.animations = false;
    settings.compact_mode = true;
    settings.save(&path).unwrap();
    let loaded = Settings::load(&path);
    assert_eq!(loaded, settings);
    assert!(loaded.warning().is_none());

    // Invalid values are ignored with a warning, valid ones are kept.
    let mixed = dir.path().join("mixed.json");
    fs::write(
        &mixed,
        r#"{"theme":"light","font_size":99,"language":"es","backup_retention":5,"unknown":1,"trash_retention_days":30,"clipboard_clear_seconds":30,"auto_lock_minutes":5,"lock_on_minimize":true,"confirm_password_reveal":true,"animations":true,"compact_mode":false,"sidebar_width":220,"accent":"purple"}"#,
    )
    .unwrap();
    let mut loaded = Settings::load(&mixed);
    assert_eq!(loaded.theme, "light");
    assert_eq!(loaded.language, "es");
    assert_eq!(loaded.font_size, 14);
    assert_eq!(loaded.backup_retention, 5);
    assert!(loaded.warning().is_some());
    // The original invalid file is preserved once before the first explicit save.
    loaded.save(&mixed).unwrap();
    let preserved: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".invalid"))
        .collect();
    assert_eq!(preserved.len(), 1);
    assert!(
        fs::read_to_string(preserved[0].path())
            .unwrap()
            .contains("99")
    );

    let broken = dir.path().join("broken.json");
    fs::write(&broken, b"{not json").unwrap();
    let mut fallback = Settings::load(&broken);
    assert_eq!(fallback.language, "auto");
    assert_eq!(fallback.font_size, 14);
    assert!(fallback.warning().is_some());
    fallback.language = "fr".into();
    fallback.save(&broken).unwrap();
    assert_eq!(Settings::load(&broken).language, "fr");

    reset_to_defaults(&mut loaded);
    assert_eq!(loaded.font_size, 14);
    assert_eq!(
        loaded.language, "es",
        "the interface language is kept on reset"
    );
    let mut explicit = Settings::default();
    explicit.language = "en".into();
    assert_eq!(explicit.resolved_language(), "en");
}
