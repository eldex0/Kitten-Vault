//! Local audit log of sensitive actions in `kitten-audit.log` next to the vault.
//! The log never contains passwords, notes or other secret values.

use std::io::Write;
use std::path::Path;

pub fn log(vault_path: &Path, action: &str, detail: &str) {
    let Some(parent) = vault_path.parent() else {
        return;
    };
    let path = parent.join("kitten-audit.log");
    let clean: String = detail
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let line = format!(
        "{}\t{}\t{}\n",
        chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        action,
        clean
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}
