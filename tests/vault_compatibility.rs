use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use kitten_vault::{
    CsvImport, Document, Kind, Totp, Vault, VaultError, VaultFile, Wordlist, generate_passphrase,
    migrate_v7,
};
use zeroize::Zeroizing;

const PASSWORD: &str = "fixture-password-only";

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("test/fixtures")
        .join(name)
}

fn unlock(path: &Path) -> Vault {
    VaultFile::read(path)
        .unwrap()
        .unlock("Synthetic", PASSWORD, false)
        .unwrap()
}

#[test]
fn v8_fixture_round_trip_preserves_its_data_and_rejects_stale_saves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vault.pmvault");
    fs::copy(fixture("v9-coffre.txt"), &path).unwrap();
    let mut vault = unlock(&path);
    let mut stale = unlock(&path);
    assert!(vault.entries().iter().any(|entry| entry.kind == Kind::Note));
    let old_history = vault.history().len();
    let account = vault
        .entries()
        .iter()
        .find(|doc| doc.totp.is_some())
        .unwrap();
    let original_account = account.id.clone();
    assert_eq!(vault.attachments(account).count(), 1);
    vault
        .attachments(account)
        .next()
        .unwrap()
        .export(&dir.path().join("clear.txt"))
        .unwrap();
    assert_eq!(
        fs::read(dir.path().join("clear.txt")).unwrap(),
        b"Synthetic attachment"
    );

    let mut document = Document::new(Kind::Note);
    document.site = "Note Rust — été".into();
    document.notes = "Contenu fictif".into();
    let id = document.id.clone();
    vault.save_document(document.clone()).unwrap();
    assert!(matches!(
        stale.save_document(document),
        Err(VaultError::Conflict)
    ));
    assert!(!stale.entries().iter().any(|doc| doc.id == id));
    vault.move_to_trash(&id).unwrap();
    assert_eq!(vault.trash()[0].id, id);
    vault.restore(&id).unwrap();

    let reopened = unlock(&path);
    let restored = reopened
        .entries()
        .iter()
        .find(|document| document.id == id)
        .unwrap();
    assert_eq!(restored.notes, "Contenu fictif");
    assert_eq!(reopened.history().len(), old_history + 3);
    let account = reopened
        .entries()
        .iter()
        .find(|doc| doc.id == original_account)
        .unwrap();
    assert!(account.totp.is_some());
    assert_eq!(reopened.attachments(account).count(), 1);
}

#[test]
fn detects_wrong_password_and_modified_authenticated_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("altered.pmvault");
    let mut envelope: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture("v9-coffre.txt")).unwrap()).unwrap();
    envelope["profiles"]["Synthetic"]["updated_at"] = "altered".into();
    fs::write(&path, serde_json::to_vec(&envelope).unwrap()).unwrap();
    assert!(matches!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Synthetic", "wrong", true),
        Err(VaultError::WrongPassword)
    ));
    assert!(matches!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Synthetic", PASSWORD, true),
        Err(VaultError::Corrupt)
    ));
}

#[test]
fn converts_v7_into_a_separate_v8_file_and_preserves_the_source() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.pmvault");
    let destination = dir.path().join("converted.pmvault");
    fs::copy(fixture("v7-coffre.txt"), &source).unwrap();
    let original = fs::read(&source).unwrap();
    let legacy = unlock(&source);
    assert!(legacy.is_read_only());
    let passwords = BTreeMap::from([("Synthetic".into(), Zeroizing::new(PASSWORD.into()))]);
    migrate_v7(VaultFile::read(&source).unwrap(), &destination, &passwords).unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(VaultFile::read(&destination).unwrap().version(), 8);
    assert_eq!(unlock(&destination).entries()[0].id, legacy.entries()[0].id);
    assert!(matches!(
        migrate_v7(VaultFile::read(&source).unwrap(), &destination, &passwords),
        Err(VaultError::Conflict)
    ));
}

#[test]
fn totp_matches_a_published_sha1_test_vector() {
    let mut config = Totp::from_secret("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".into());
    config.digits = 8;
    assert_eq!(config.code(59).unwrap(), "94287082");
    let imported = Totp::from_uri(
        "otpauth://totp/Fixture%20TOTP?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&digits=8",
    )
    .unwrap();
    assert_eq!(imported.label, "Fixture TOTP");
    assert_eq!(imported.code(59).unwrap(), "94287082");
}

#[test]
fn csv_preview_is_read_only_and_imports_only_unique_accounts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("csv.pmvault");
    let csv = dir.path().join("source.csv");
    fs::write(&csv, "nom;login;password;url\nStraße;exemple;fictif;https://example.test/a\nSTRASSE;exemple;doublon;https://example.test/a\nSTRASSE;exemple;autre;https://example.test/A\n;exemple;ignoré;\n").unwrap();
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let before = fs::read(&path).unwrap();
    let import = CsvImport::read(&csv).unwrap();
    let rows = import
        .preview(&import.default_mapping(), vault.entries())
        .unwrap();
    assert_eq!(rows.iter().filter(|row| row.status.importable()).count(), 2);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        vault
            .import_accounts(
                rows.into_iter()
                    .filter(|row| row.status.importable())
                    .map(|row| row.document)
            )
            .unwrap(),
        2
    );
    assert_eq!(unlock(&path).entries().len(), 2);
    assert_eq!(
        fs::read_dir(dir.path().join("kitten-backups"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|item| item.path().extension().is_some_and(|ext| ext == "pmvault"))
            .count(),
        1
    );
}

#[test]
fn changes_the_active_profile_key_without_altering_other_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault
        .create_profile("Autre", "deuxième-coffre-fictif")
        .unwrap();
    let mut note = Document::new(Kind::Note);
    note.site = "Note de test".into();
    vault.save_document(note).unwrap();
    vault.rename_profile("Principal").unwrap();
    assert!(matches!(
        vault.change_password("wrong", "nouveau-fictif"),
        Err(VaultError::WrongPassword)
    ));
    vault.change_password(PASSWORD, "nouveau-fictif").unwrap();
    assert!(matches!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Principal", PASSWORD, true),
        Err(VaultError::WrongPassword)
    ));
    assert_eq!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Principal", "nouveau-fictif", true)
            .unwrap()
            .entries()
            .len(),
        1
    );
    assert!(
        VaultFile::read(&path)
            .unwrap()
            .unlock("Autre", "deuxième-coffre-fictif", true)
            .unwrap()
            .entries()
            .is_empty()
    );
}

#[test]
fn both_bundled_wordlists_generate_phrases() {
    for language in [Wordlist::French, Wordlist::English] {
        assert_eq!(
            generate_passphrase(6, language).unwrap().split('-').count(),
            6
        );
    }
}
