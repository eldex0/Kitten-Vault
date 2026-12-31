use std::{fs, path::Path};

use kitten_vault::{
    Document, Kind, LabelField, Vault, VaultError, VaultFile, changed_fields,
    export::{ExportFormat, export_document},
    known_breach, password_age_days, password_strength,
};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};

const PASSWORD: &str = "fixture-password-only";

fn note(title: &str) -> Document {
    let mut document = Document::new(Kind::Note);
    document.site = title.into();
    document.notes = format!("Contenu {title}");
    document
}

fn account(title: &str, password: &str) -> Document {
    let mut document = Document::new(Kind::Account);
    document.site = title.into();
    document.username = format!("user-{title}");
    document.password = password.into();
    document
}

fn reopen(path: &Path, password: &str) -> Vault {
    VaultFile::read(path)
        .unwrap()
        .unlock("Synthetic", password, false)
        .unwrap()
}

#[test]
fn rename_label_updates_entries_trash_and_rejects_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labels.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let mut first = account("Banque", "un-mot-de-passe-solide-1!");
    first.category = "Finance".into();
    first.tags = vec!["banque/carte".into(), "perso".into()];
    let first_id = first.id.clone();
    vault.save_document(first).unwrap();
    let mut second = note("Assurance");
    second.category = "Finance".into();
    second.tags = vec!["perso".into()];
    vault.save_document(second).unwrap();
    let mut trashed = note("Ancienne banque");
    trashed.category = "Finance".into();
    trashed.tags = vec!["banque/carte".into()];
    vault.save_document(trashed.clone()).unwrap();
    vault.move_to_trash(&trashed.id).unwrap();

    assert_eq!(
        vault
            .rename_label(LabelField::Category, "Finance", "Argent")
            .unwrap(),
        3
    );
    assert_eq!(
        vault
            .rename_label(LabelField::Tag, "banque/carte", "banque/cb")
            .unwrap(),
        2
    );
    let reopened = reopen(&path, PASSWORD);
    assert!(
        reopened
            .entries()
            .iter()
            .all(|item| item.category == "Argent")
    );
    assert!(
        reopened
            .trash()
            .iter()
            .all(|item| item.category == "Argent")
    );
    let stored = reopened
        .entries()
        .iter()
        .find(|item| item.id == first_id)
        .unwrap();
    assert!(stored.tags.contains(&"banque/cb".to_owned()));
    assert!(reopened.trash()[0].tags.contains(&"banque/cb".to_owned()));
    assert!(
        reopened
            .history()
            .iter()
            .any(|item| item.action == "before_label_rename")
    );

    assert!(matches!(
        vault.rename_label(LabelField::Category, "Argent", " "),
        Err(VaultError::InvalidLabel)
    ));
    assert!(matches!(
        vault.rename_label(LabelField::Category, "Argent", &"x".repeat(101)),
        Err(VaultError::InvalidLabel)
    ));
    assert_eq!(
        vault
            .rename_label(LabelField::Category, "Argent", "Argent")
            .unwrap(),
        0
    );
    vault
        .save_document({
            let mut other = note("Autre");
            other.category = "Maison".into();
            other
        })
        .unwrap();
    assert!(matches!(
        vault.rename_label(LabelField::Category, "Maison", "Voyage"),
        Ok(1)
    ));
    let mut conflict = note("Conflit");
    conflict.category = "Travail".into();
    vault.save_document(conflict).unwrap();
    assert!(matches!(
        vault.rename_label(LabelField::Category, "Travail", "Voyage"),
        Err(VaultError::LabelExists)
    ));
}

#[test]
fn merge_documents_completes_fields_unions_and_trashes_the_duplicate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("merge.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let mut primary = account("Site", "");
    primary.username.clear();
    primary.category = "Général".into();
    primary.tags = vec!["travail".into()];
    primary.notes = "Note principale".into();
    primary.set_custom_fields(&[("Question".into(), "Réponse 1".into())]);
    let primary_id = primary.id.clone();
    vault.save_document(primary).unwrap();
    let mut other = account("Site bis", "mot-de-passe-du-doublon-9!");
    other.username = "user-secondaire".into();
    other.category = "Pro".into();
    other.tags = vec!["travail".into(), "pro".into()];
    other.notes = "Note secondaire".into();
    other.favorite = true;
    other.set_custom_fields(&[
        ("Question".into(), "Réponse 2".into()),
        ("Numéro".into(), "42".into()),
    ]);
    let other_id = other.id.clone();
    vault.save_document(other).unwrap();
    let attachment = dir.path().join("piece.txt");
    fs::write(&attachment, b"contenu joint").unwrap();
    vault.add_attachment(&other_id, &attachment).unwrap();

    vault.merge_documents(&primary_id, &other_id).unwrap();
    let merged = vault
        .entries()
        .iter()
        .find(|item| item.id == primary_id)
        .unwrap();
    assert_eq!(merged.username, "user-secondaire");
    assert_eq!(merged.password, "mot-de-passe-du-doublon-9!");
    assert_eq!(merged.category, "Pro");
    assert_eq!(merged.tags, vec!["travail".to_owned(), "pro".to_owned()]);
    assert!(merged.notes.contains("Note principale"));
    assert!(merged.notes.contains("Note secondaire"));
    assert!(merged.favorite);
    assert_eq!(vault.attachments(merged).count(), 1);
    let custom = merged.custom_fields();
    assert_eq!(custom.len(), 2);
    assert_eq!(custom[0], ("Question".into(), "Réponse 1".into()));
    assert_eq!(custom[1], ("Numéro".into(), "42".into()));
    assert!(vault.entries().iter().all(|item| item.id != other_id));
    assert!(vault.trash().iter().any(|item| item.id == other_id));
    assert!(
        vault
            .history()
            .iter()
            .any(|item| item.action == "moved_to_trash")
    );
    assert!(matches!(
        vault.merge_documents(&primary_id, &primary_id),
        Err(VaultError::InvalidDocument)
    ));
    assert!(matches!(
        vault.merge_documents(&primary_id, &other_id),
        Err(VaultError::DocumentNotFound)
    ));
}

#[test]
fn restore_into_a_chosen_category_and_sort_deleted_dates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("restore.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let mut first = note("Premier");
    first.category = "Ancienne".into();
    let first_id = first.id.clone();
    vault.save_document(first).unwrap();
    vault.save_document(note("Deuxième")).unwrap();
    vault.move_to_trash(&first_id).unwrap();
    let deleted = vault.trash()[0].deleted_at().map(str::to_owned);
    assert!(deleted.is_some());
    std::thread::sleep(std::time::Duration::from_millis(10));
    let second_id = vault.entries()[0].id.clone();
    vault.move_to_trash(&second_id).unwrap();
    vault.restore_to(&first_id, Some("Nouvelle")).unwrap();
    let restored = vault
        .entries()
        .iter()
        .find(|item| item.id == first_id)
        .unwrap();
    assert_eq!(restored.category, "Nouvelle");
    assert!(restored.deleted_at().is_none());
    vault.restore_to(&second_id, Some("  ")).unwrap();
    assert!(vault.entries().iter().any(|item| item.id == second_id));
    assert!(vault.trash().is_empty());
    assert!(matches!(
        vault.restore_to(&first_id, Some("X")),
        Err(VaultError::DocumentNotFound)
    ));
}

#[test]
fn history_limit_trims_snapshots_and_orphan_attachments_can_be_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    assert_eq!(vault.history_limit(), 1000);
    vault.set_history_limit(1);
    assert_eq!(vault.history_limit(), 10);
    let document = note("Journal");
    let id = document.id.clone();
    vault.save_document(document).unwrap();
    let attachment = dir.path().join("piece.txt");
    fs::write(&attachment, b"contenu temporaire").unwrap();
    vault.add_attachment(&id, &attachment).unwrap();
    vault.remove_attachment(&id, 0).unwrap();
    for index in 0..14 {
        let mut current = vault
            .entries()
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .clone();
        current.notes = format!("Version {index}");
        vault.save_document(current).unwrap();
    }
    assert!(vault.history().len() <= 10);
    vault.set_history_limit(1000);
    assert!(vault.history().len() <= 10);
    let removed = vault.cleanup_orphan_attachments().unwrap();
    assert!(removed >= 1);
    assert_eq!(vault.cleanup_orphan_attachments().unwrap(), 0);
}

#[test]
fn reload_detects_external_changes_and_temporary_read_only_toggles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reload.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault.save_document(note("Avant")).unwrap();
    assert!(!vault.file_changed());
    assert!(vault.toggle_temporary_read_only().unwrap());
    assert!(vault.is_read_only());
    assert!(vault.is_temporary_read_only());
    assert!(matches!(
        vault.save_document(note("Bloqué")),
        Err(VaultError::ReadOnly)
    ));
    assert!(!vault.toggle_temporary_read_only().unwrap());
    assert!(!vault.is_read_only());

    // Another instance opens a copy of the same vault (same salt and keys),
    // writes a change, and that copy replaces the original file.
    let external = dir.path().join("external.pmvault");
    fs::copy(&path, &external).unwrap();
    let mut other = VaultFile::read(&external)
        .unwrap()
        .unlock("Synthetic", PASSWORD, false)
        .unwrap();
    other.save_document(note("Deux")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::copy(&external, &path).unwrap();
    assert!(vault.file_changed());
    vault.reload().unwrap();
    assert!(!vault.file_changed());
    let sites: Vec<&str> = vault
        .entries()
        .iter()
        .map(|item| item.site.as_str())
        .collect();
    assert_eq!(sites, vec!["Avant", "Deux"]);

    // A changed password makes reload fail with a clear crypto error.
    let changed = dir.path().join("changed.pmvault");
    let mut protected = Vault::create(&changed, "Synthetic", "changed-password-123").unwrap();
    protected.save_document(note("Secret")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::copy(&changed, &path).unwrap();
    assert!(matches!(vault.reload(), Err(VaultError::Crypto)));

    // A vault opened read-only cannot leave permanent read-only mode.
    let read_only = VaultFile::read(&external)
        .unwrap()
        .unlock("Synthetic", PASSWORD, true)
        .unwrap();
    let mut read_only = read_only;
    assert!(read_only.is_read_only());
    assert!(!read_only.is_temporary_read_only());
    assert!(matches!(
        read_only.toggle_temporary_read_only(),
        Err(VaultError::ReadOnly)
    ));
}

#[test]
fn export_copy_creates_a_full_vault_with_a_distinct_password() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("source.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    let document = account("Export", "mot-de-passe-solide-8!");
    let id = document.id.clone();
    vault.save_document(document).unwrap();
    let destination = dir.path().join("export.pmvault");
    vault
        .export_copy(&destination, "Synthetic", "copie-distincte-123")
        .unwrap();
    assert!(destination.exists());
    assert!(matches!(
        vault.export_copy(&destination, "Synthetic", "autre-copie-123"),
        Err(VaultError::Conflict)
    ));
    assert!(matches!(
        vault.export_copy(&dir.path().join("short.pmvault"), "Synthetic", "court"),
        Err(VaultError::InvalidCredentials)
    ));
    assert!(matches!(
        VaultFile::read(&destination)
            .unwrap()
            .unlock("Synthetic", PASSWORD, false),
        Err(VaultError::WrongPassword)
    ));
    let copy = reopen(&destination, "copie-distincte-123");
    assert_eq!(copy.entries().len(), 1);
    assert_eq!(copy.entries()[0].id, id);
    assert_eq!(copy.entries()[0].password, "mot-de-passe-solide-8!");
}

#[test]
fn helpers_for_age_diff_strength_export_breach_and_backup_cleanup() {
    let recent = OffsetDateTime::now_utc().format(&Rfc3339).unwrap();
    assert_eq!(password_age_days(&recent), Some(0));
    let old = (OffsetDateTime::now_utc() - Duration::days(200))
        .format(&Rfc3339)
        .unwrap();
    assert!(password_age_days(&old).unwrap() >= 199);
    assert_eq!(password_age_days("pas une date"), None);
    assert_eq!(password_age_days(""), None);

    let mut before = account("Avant", "Ancien-mot-de-passe-1!");
    before.notes = "Note A".into();
    let mut after = before.clone();
    after.site = "Après".into();
    after.password = "Nouveau-mot-de-passe-2!".into();
    after.notes = "Note B".into();
    after.set_custom_fields(&[("Clé".into(), "Valeur".into())]);
    let fields = changed_fields(&before, &after);
    assert!(fields.contains(&"Titre"));
    assert!(fields.contains(&"Mot de passe"));
    assert!(fields.contains(&"Notes"));
    assert!(fields.contains(&"Champs personnalisés"));
    assert!(!fields.iter().any(|field| field.contains("Nouveau")));

    assert_eq!(password_strength("").score, 0);
    assert_eq!(password_strength("").label, "Vide");
    assert!(password_strength("abcdefgh").score < password_strength("Très-Long-Mot-2!").score);

    let json = export_document(&after, ExportFormat::Json, false);
    assert!(json.contains("Après"));
    assert!(!json.contains("Nouveau-mot-de-passe-2!"));
    assert!(!json.contains("Note B"));
    assert!(!json.contains("Valeur"));
    let md = export_document(&after, ExportFormat::Markdown, false);
    assert!(!md.contains("Nouveau-mot-de-passe-2!"));
    let full = export_document(&after, ExportFormat::Json, true);
    assert!(full.contains("Nouveau-mot-de-passe-2!"));
    assert!(full.contains("Note B"));

    assert!(known_breach("LinkedIn", "https://linkedin.com").is_some());
    assert!(known_breach("Mon site perso", "https://example.test").is_none());

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backups.pmvault");
    let mut vault = Vault::create(&path, "Synthetic", PASSWORD).unwrap();
    vault.save_document(note("Document")).unwrap();
    let first = vault.create_backup("manual").unwrap().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    vault.create_backup("manual").unwrap().unwrap();
    vault.cleanup_backups(1).unwrap();
    assert!(
        !first.exists(),
        "removed backups are overwritten and deleted"
    );
}
