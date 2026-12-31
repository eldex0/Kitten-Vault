//! Local audit log of sensitive actions in `kitten-audit.log` next to the vault.
//! The log never contains passwords, notes or other secret values.

use std::io::Write;
use std::path::{Path, PathBuf};

const MAX_AUDIT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub timestamp: String,
    pub action: String,
    pub detail: String,
}

pub fn path(vault_path: &Path) -> PathBuf {
    vault_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("kitten-audit.log")
}

pub fn log(vault_path: &Path, action: &str, detail: &str) {
    let path = path(vault_path);
    let clean = |text: &str| -> String {
        text.chars()
            .map(|c| {
                if matches!(c, '\t' | '\n' | '\r') {
                    ' '
                } else {
                    c
                }
            })
            .collect()
    };
    let line = format!(
        "{}\t{}\t{}\n",
        crate::time_util::now_rfc3339(),
        clean(action),
        clean(detail)
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Reads the log (bounded) and returns entries from oldest to newest.
pub fn read(vault_path: &Path) -> Vec<AuditEntry> {
    use std::io::Read;
    let Ok(file) = std::fs::File::open(path(vault_path)) else {
        return Vec::new();
    };
    let mut bytes = Vec::new();
    if file.take(MAX_AUDIT_BYTES).read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    // If the file was truncated, drop the first partial line.
    let text = if bytes.len() as u64 >= MAX_AUDIT_BYTES {
        text.split_once('\n').map_or("", |(_, rest)| rest)
    } else {
        text.as_ref()
    };
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let timestamp = parts.next()?.to_owned();
            let action = parts.next()?.to_owned();
            let detail = parts.next().unwrap_or_default().to_owned();
            (!timestamp.is_empty() && !action.is_empty()).then_some(AuditEntry {
                timestamp,
                action,
                detail,
            })
        })
        .collect()
}

/// Filters entries whose action or detail contains `needle` (case-insensitive).
pub fn filter<'a>(entries: &'a [AuditEntry], needle: &str) -> Vec<&'a AuditEntry> {
    let needle = needle.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| {
            needle.is_empty()
                || entry.action.to_lowercase().contains(&needle)
                || entry.detail.to_lowercase().contains(&needle)
        })
        .collect()
}

pub fn as_text(entries: &[AuditEntry]) -> String {
    let mut out = String::from("Kitten Vault — Journal d’audit\n\n");
    for entry in entries {
        if entry.detail.is_empty() {
            out.push_str(&format!("{}\t{}\n", entry.timestamp, entry.action));
        } else {
            out.push_str(&format!(
                "{}\t{}\t{}\n",
                entry.timestamp, entry.action, entry.detail
            ));
        }
    }
    out
}

/// Overwrites the audit log with random bytes before deleting it.
pub fn purge(vault_path: &Path) -> Result<usize, String> {
    let path = path(vault_path);
    let entries = read(vault_path).len();
    let Ok(metadata) = std::fs::metadata(&path) else {
        return Ok(0);
    };
    let len = metadata.len().min(MAX_AUDIT_BYTES * 4) as usize;
    if len > 0 {
        let mut random = vec![0u8; len];
        if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random).is_ok()
            && let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(&path)
        {
            let _ = file.write_all(&random);
            let _ = file.sync_all();
        }
        random.fill(0);
    }
    std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_entries_round_trip_filter_and_purge() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("kitten.pmvault");
        log(&vault, "unlock", "profil");
        log(&vault, "backup", "ok\tavec\ttab");
        let entries = read(&vault);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].action, "unlock");
        assert_eq!(entries[1].detail, "ok avec tab");
        assert_eq!(filter(&entries, "BACK").len(), 1);
        assert_eq!(filter(&entries, "").len(), 2);
        assert_eq!(purge(&vault).unwrap(), 2);
        assert!(read(&vault).is_empty());
    }
}
