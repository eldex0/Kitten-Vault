use std::{fs, path::Path};

use kitten_vault::{
    CsvImport, CsvStatus, Document, Kind, Totp, Vault, VaultError, VaultFile, diagnostics,
};

const PASSWORD: &str = "fixture-password-only";

fn reopen(path: &Path, password: &str) -> Vault {
    VaultFile::read(path)
        .unwrap()
        .unlock("Synthetic", password, false)
        .unwrap()
}

fn account(site: &str, username: &str, password: &str) -> Document {
    let mut document = Document::new(Kind::Account);
    document.site = site.into();
    document.username = username.into();
    document.password = password.into();
    document
}

#[test]
fn backups_are_checked_marked_exported_synced_and_pruned_by_days() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault
        .save_document(account("Banque", "alice", "fixture-password-123!"))
        .unwrap();

    let backup_dir = dir.path().join("kitten-backups");
    let first = vault.create_backup("manual").unwrap().unwrap();
    assert!(backup_dir.join(".kitten-backups").is_file());
    let listed = vault.list_backups();
    let first_name = first.file_name().unwrap().to_string_lossy();
    let entry = listed.iter().find(|item| item.name == first_name).unwrap();
    assert!(entry.valid);
    assert_eq!(entry.version, Some(8));
    assert_eq!(entry.profiles, vec!["Synthetic".to_owned()]);
    assert_eq!(entry.label, "manual");

    // Invalid and foreign-format files are listed but refused everywhere.
    let bad = backup_dir.join("vault_bad_20200101_000000_000000_deadbeef.pmvault");
    fs::write(&bad, b"{\"version\":9}").unwrap();
    let listed = vault.list_backups();
    let bad_entry = listed
        .iter()
        .find(|item| item.name == "vault_bad_20200101_000000_000000_deadbeef.pmvault")
        .unwrap();
    assert!(!bad_entry.valid);
    assert_eq!(bad_entry.version, Some(9));
    assert!(matches!(
        vault.test_backup_restore(&bad, "Synthetic", PASSWORD),
        Err(VaultError::InvalidBackup)
    ));
    assert!(matches!(
        vault.restore_backup_as(&bad, None),
        Err(VaultError::InvalidBackup)
    ));
    let foreign = dir.path().join("foreign.pmvault");
    fs::write(&foreign, b"not a vault").unwrap();
    assert!(matches!(
        vault.test_backup_restore(&foreign, "Synthetic", PASSWORD),
        Err(VaultError::InvalidBackup)
    ));
    let wrong_profile = backup_dir.join("vault_wrong_20200101_000000_000000_feedface.pmvault");
    fs::copy(&first, &wrong_profile).unwrap();
    // The copied backup still has the same bytes, so restoring its missing profile fails.
    assert!(matches!(
        vault.restore_backup_as(&first, Some("Absent")),
        Err(VaultError::ProfileNotFound)
    ));
    vault
        .test_backup_restore(&first, "Synthetic", PASSWORD)
        .unwrap();
    assert!(matches!(
        vault.test_backup_restore(&first, "Synthetic", "wrong-password-123"),
        Err(VaultError::WrongPassword)
    ));
    assert!(matches!(
        vault.test_backup_restore(&first, "Absent", PASSWORD),
        Err(VaultError::ProfileNotFound)
    ));

    // Export to a chosen folder (USB, network share) never overwrites files.
    let usb = dir.path().join("usb");
    let (copied, skipped) = vault.export_backups_to(&usb).unwrap();
    assert!(copied >= 1);
    assert_eq!(skipped, 0);
    let (copied_again, skipped_again) = vault.export_backups_to(&usb).unwrap();
    assert_eq!(copied_again, 0);
    assert_eq!(skipped_again, copied);
    // Sync creates a fresh encrypted copy plus the other backups.
    let cloud = dir.path().join("onedrive");
    let (synced, _) = vault.sync_to_folder(&cloud).unwrap();
    assert!(synced >= 2);
    assert!(fs::read_dir(&cloud).unwrap().any(|item| {
        item.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("vault_sync_")
    }));

    // Day-based retention removes old backups and logs the deletion.
    let old = backup_dir.join("vault_manual_20200101_000000_000000_0badf00d.pmvault");
    fs::copy(&first, &old).unwrap();
    vault.cleanup_backups_with_days(100, 7).unwrap();
    assert!(!old.exists());
    let log = fs::read_to_string(backup_dir.join("deleted-backups.log")).unwrap();
    assert!(log.contains("vault_manual_20200101_000000_000000_0badf00d.pmvault"));
    assert!(log.contains("jours"));

    // Restoring with the profile name replaces the vault and locks it.
    let backup = vault.create_backup("before_change").unwrap().unwrap();
    let mut changed = vault.entries()[0].clone();
    changed.username = "alice-2".into();
    vault.save_document(changed).unwrap();
    vault
        .save_document(account("Après", "bob", "fixture-password-456!"))
        .unwrap();
    let comparison = vault.compare_backup(&backup, Some("Synthetic")).unwrap();
    assert!(comparison.added.is_empty());
    assert_eq!(comparison.removed, vec!["Après".to_owned()]);
    assert_eq!(comparison.changed, vec!["Banque".to_owned()]);
    assert_eq!(comparison.unchanged, 0);
    assert!(matches!(
        vault.compare_backup(&backup, Some("Absent")),
        Err(VaultError::InvalidBackup)
    ));
    vault.restore_backup_as(&backup, Some("Synthetic")).unwrap();
    assert!(vault.is_read_only());
    assert!(matches!(
        vault.save_document(account("Bloqué", "eve", "fixture-password-789!")),
        Err(VaultError::ReadOnly)
    ));
    let restored = reopen(&path, PASSWORD);
    let titles: Vec<&str> = restored
        .entries()
        .iter()
        .map(|item| item.site.as_str())
        .collect();
    assert_eq!(titles, vec!["Banque"]);

    // A non-empty backup folder without the sentinel file is refused.
    let other_dir = tempfile::tempdir().unwrap();
    let other_path = other_dir.path().join("other.pmvault");
    let other = Vault::create(&other_path, "Synthetic", PASSWORD).unwrap();
    let foreign_backups = other_dir.path().join("kitten-backups");
    fs::create_dir_all(&foreign_backups).unwrap();
    fs::write(foreign_backups.join("stray.txt"), b"foreign").unwrap();
    assert!(matches!(
        other.cleanup_backups(10),
        Err(VaultError::InvalidBackup)
    ));
}

#[test]
fn backup_restore_test_checks_integrity_with_the_profile_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault
        .save_document(account("Banque", "alice", "fixture-password-123!"))
        .unwrap();
    let backup = vault.create_backup("before_password").unwrap().unwrap();
    vault.change_password(PASSWORD, "new-password-123").unwrap();
    vault
        .test_backup_restore(&backup, "Synthetic", PASSWORD)
        .unwrap();
    assert!(matches!(
        vault.test_backup_restore(&backup, "Synthetic", "new-password-123"),
        Err(VaultError::WrongPassword)
    ));
    // Altering the encrypted payload leaves a valid envelope but breaks the
    // profile integrity check, so the restore test must reject it.
    let mut envelope: serde_json::Value =
        serde_json::from_slice(&fs::read(&backup).unwrap()).unwrap();
    let entries = envelope["profiles"]["Synthetic"]["entries"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut bytes = entries.into_bytes();
    let index = bytes.len() / 2;
    bytes[index] = if bytes[index] == b'A' { b'B' } else { b'A' };
    envelope["profiles"]["Synthetic"]["entries"] =
        serde_json::Value::String(String::from_utf8(bytes).unwrap());
    let tampered = dir.path().join("tampered.pmvault");
    fs::write(&tampered, serde_json::to_vec(&envelope).unwrap()).unwrap();
    assert!(matches!(
        vault.test_backup_restore(&tampered, "Synthetic", PASSWORD),
        Err(VaultError::Corrupt)
    ));
}

#[test]
fn several_totp_codes_and_icons_round_trip_through_the_vault() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("totp.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let first = Totp {
        secret: "JBSWY3DPEHPK3PXP".into(),
        algorithm: "SHA1".into(),
        digits: 6,
        period: 30,
        label: "Compte principal".into(),
    };
    let second = Totp {
        secret: "GEZDGNBVGY3TQOJQ".into(),
        algorithm: "SHA256".into(),
        digits: 8,
        period: 60,
        label: "Secours".into(),
    };
    let mut document = account("Service", "alice", "fixture-password-123!");
    document.set_totp_list(&[first.clone(), second.clone()]);
    document.set_totp_icon(&first.secret, "shield");
    document.set_totp_icon(&second.secret, "lock");
    let id = document.id.clone();
    vault.save_document(document).unwrap();

    let reopened = reopen(&path, PASSWORD);
    let stored = reopened
        .entries()
        .iter()
        .find(|item| item.id == id)
        .unwrap();
    // The first code stays in the legacy-compatible field.
    assert_eq!(
        stored.totp.as_ref().map(|totp| totp.secret.as_str()),
        Some("JBSWY3DPEHPK3PXP")
    );
    let codes = stored.totp_list();
    assert_eq!(codes.len(), 2);
    assert_eq!(codes[0].label, "Compte principal");
    assert_eq!(codes[1].label, "Secours");
    assert_eq!(codes[1].digits, 8);
    assert_eq!(codes[1].period, 60);
    assert_eq!(stored.totp_icon(&first.secret), "shield");
    assert_eq!(stored.totp_icon(&second.secret), "lock");

    let mut edited = stored.clone();
    edited.set_totp_icon(&second.secret, "");
    assert_eq!(edited.totp_icon(&second.secret), "");
    edited.set_totp_list(std::slice::from_ref(&first));
    assert_eq!(edited.totp_list().len(), 1);
    assert_eq!(edited.totp_icon(&first.secret), "shield");
    assert_eq!(edited.totp_icon(&second.secret), "");
    let mut broken = stored.clone();
    broken.set_totp_list(&[first, Totp::from_secret("not@base32!".repeat(4))]);
    assert!(matches!(
        vault.save_document(broken),
        Err(VaultError::InvalidDocument)
    ));
}

#[test]
fn csv_preview_finds_near_duplicates_and_handles_many_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut existing = account("Bank", "alice", "other-secret");
    existing.url = "https://www.example.test".into();
    let mut csv_text = String::from("Site,Username,Password,URL\n");
    csv_text.push_str("Other,bob,pass-b,https://www.example.test\n");
    csv_text.push_str("Banq,Alice,pass-a,https://other.test\n");
    csv_text.push_str("Totally Different,bob,pass-b,https://x.test\n");
    csv_text.push_str("Other,Alice,pass-c,https://www.example.test\n");
    csv_text.push_str("Totall Different,carol,pass-b,https://w.test\n");
    csv_text.push_str("Unrelated,alice,unique-password,https://unrelated.test\n");
    let long_site = "A".repeat(1024);
    csv_text.push_str(&format!("{long_site},long,longpass,https://long.test\n"));
    for index in 0..2000 {
        csv_text.push_str(&format!(
            "Service {index},user{index},pw{index},https://site{index}.test\n"
        ));
    }
    let csv_path = dir.path().join("many.csv");
    fs::write(&csv_path, csv_text).unwrap();
    let csv = CsvImport::read(&csv_path).unwrap();
    let started = std::time::Instant::now();
    let rows = csv.preview(&csv.default_mapping(), &[existing]).unwrap();
    let elapsed = started.elapsed();
    assert_eq!(rows.len(), 2007);
    assert_eq!(rows[0].status, CsvStatus::Ready);
    assert_eq!(rows[1].status, CsvStatus::Similar);
    assert_eq!(rows[2].status, CsvStatus::Ready);
    // Same host and username as the existing account.
    assert_eq!(rows[3].status, CsvStatus::Similar);
    // Same password and a spelling variant of an importable row.
    assert_eq!(rows[4].status, CsvStatus::Similar);
    assert_eq!(rows[5].status, CsvStatus::Ready);
    assert_eq!(rows[6].status, CsvStatus::Ready);
    assert!(rows[7..].iter().all(|row| row.status == CsvStatus::Ready));
    assert!(elapsed.as_secs() < 10, "preview took {elapsed:?}");
}

#[test]
fn csv_preview_flags_near_duplicates_and_diagnostics_write_logs() {
    let dir = tempfile::tempdir().unwrap();
    let mut existing = account("Ma Banque", "Alice", "fixture-password-123!");
    existing.url = "https://a.test".into();
    let csv_path = dir.path().join("comptes.csv");
    fs::write(
        &csv_path,
        "Site,Username,Password,URL\nMa Banque,Alice,secret1,https://a.test\nSite neuf,bob,secret2,https://b.test\nMA BANQUE,Alice,secret3,https://c.test\n",
    )
    .unwrap();
    let csv = CsvImport::read(&csv_path).unwrap();
    let rows = csv.preview(&csv.default_mapping(), &[existing]).unwrap();
    assert_eq!(rows.len(), 3);
    // Duplicate account: same site, username and URL.
    assert_eq!(rows[0].status, CsvStatus::Duplicate);
    // New account.
    assert_eq!(rows[1].status, CsvStatus::Ready);
    // Near-duplicate: same site and username, different URL.
    assert_eq!(rows[2].status, CsvStatus::Similar);
    let mapping = [None; 6];
    assert!(csv.preview(&mapping, &[]).is_err());

    let logs = dir.path().join("logs");
    diagnostics::log_to(&logs, "test_event", "detail").unwrap();
    let content = fs::read_dir(&logs)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| fs::read_to_string(entry.path()).unwrap_or_default())
        .collect::<String>();
    assert!(content.contains("test_event"));
    assert!(content.contains("detail"));
}
