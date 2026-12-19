//! `--self-test` mode: checks the vault engine without opening a window.

use std::path::Path;

use kitten_vault::{Document, Kind, Vault, VaultFile};

fn run_checks() -> Result<Vec<&'static str>, String> {
    let mut passed = Vec::new();
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let path = directory.path().join("self-test.pmvault");
    let password = "self-test-password-only";
    let mut vault =
        Vault::create(&path, "SelfTest", password).map_err(|error| error.to_string())?;
    passed.push("create");
    let mut account = Document::new(Kind::Account);
    account.site = "Service fictif".into();
    account.username = "test".into();
    account.password = "fixture-password-123!".into();
    let id = account.id.clone();
    vault
        .save_document(account)
        .map_err(|error| error.to_string())?;
    passed.push("save_document");
    let backup = vault
        .create_backup("self_test")
        .map_err(|error| error.to_string())?
        .ok_or("backup not created")?;
    vault
        .cleanup_backups(10)
        .map_err(|error| error.to_string())?;
    passed.push("backup");
    let copy = directory.path().join("copy.pmvault");
    vault
        .export_copy(&copy, "SelfTest", "copy-password-123")
        .map_err(|error| error.to_string())?;
    let reopened = VaultFile::read(&copy)
        .map_err(|error| error.to_string())?
        .unlock("SelfTest", "copy-password-123", true)
        .map_err(|error| error.to_string())?;
    if reopened.entries().len() != 1 || reopened.entries()[0].id != id {
        return Err("copie exportée incorrecte".into());
    }
    passed.push("export_copy");
    if !backup.is_file() {
        return Err("sauvegarde absente".into());
    }
    vault
        .test_backup_restore(&backup, "SelfTest", password)
        .map_err(|error| error.to_string())?;
    passed.push("test_backup_restore");
    let reopened = VaultFile::read(&path)
        .map_err(|error| error.to_string())?
        .unlock("SelfTest", password, true)
        .map_err(|error| error.to_string())?;
    if reopened.entries().len() != 1 {
        return Err("réouverture incorrecte".into());
    }
    passed.push("reopen");
    Ok(passed)
}

/// Runs the self-test and returns the JSON report. Writes it to `output` when given.
pub fn run(output: Option<&Path>) -> (bool, String) {
    let version = env!("CARGO_PKG_VERSION");
    let report = match run_checks() {
        Ok(passed) => serde_json::json!({
            "ok": true,
            "version": version,
            "checks": passed,
        }),
        Err(error) => serde_json::json!({
            "ok": false,
            "version": version,
            "error": error,
        }),
    };
    let ok = report["ok"].as_bool().unwrap_or(false);
    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    if let Some(path) = output
        && let Err(error) = std::fs::write(path, &text)
    {
        let failure = serde_json::json!({
            "ok": false,
            "version": version,
            "error": format!("écriture du rapport : {error}"),
        });
        return (
            false,
            serde_json::to_string_pretty(&failure).unwrap_or_default(),
        );
    }
    (ok, text)
}
