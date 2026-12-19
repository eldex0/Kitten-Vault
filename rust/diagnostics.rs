//! Diagnostic logs written to `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`.
//! No secret, password or document value is ever logged.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;

const MAX_LOG_BYTES: u64 = 1_048_576;

pub fn log_directory() -> PathBuf {
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("Open Kitten")
            .join("Kitten Vault")
            .join("logs");
    }
    std::env::temp_dir().join("kitten-vault-logs")
}

pub fn log(event: &str, detail: &str) {
    let _ = log_to(&log_directory(), event, detail);
}

/// Appends a line to `kitten-vault.log`, rotating the file above 1 MiB.
pub fn log_to(directory: &Path, event: &str, detail: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let path = directory.join("kitten-vault.log");
    if let Ok(metadata) = std::fs::metadata(&path)
        && metadata.len() > MAX_LOG_BYTES
    {
        let rotated = directory.join("kitten-vault.old.log");
        let _ = std::fs::remove_file(&rotated);
        let _ = std::fs::rename(&path, &rotated);
    }
    let clean_event: String = event.chars().filter(|c| !c.is_control()).take(40).collect();
    let clean_detail: String = detail
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(500)
        .collect();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    writeln!(
        file,
        "{}\t{}\t{}",
        Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
        clean_event,
        clean_detail
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_rotates_diagnostic_logs() {
        let dir = tempfile::tempdir().unwrap();
        log_to(dir.path(), "startup", "version=test\nline2").unwrap();
        let path = dir.path().join("kitten-vault.log");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\tstartup\tversion=test line2"));
        std::fs::write(&path, vec![b'x'; MAX_LOG_BYTES as usize + 10]).unwrap();
        log_to(dir.path(), "second", "ok").unwrap();
        assert!(dir.path().join("kitten-vault.old.log").exists());
        assert!(std::fs::read_to_string(&path).unwrap().contains("second"));
    }
}
