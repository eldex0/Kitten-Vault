pub mod breach;
mod crypto;
mod csv_import;
pub mod diagnostics;
pub mod export;
mod generator;
pub mod settings;
mod storage;
pub mod tools;
mod vault;

pub use breach::known_breach;
pub use csv_import::{CSV_FIELDS, CsvImport, CsvPreview, CsvStatus};
pub use generator::{Wordlist, generate_passphrase, passphrase_entropy};
pub use settings::{
    ACCENTS, AUTO_LOCK_MINUTES, LANGUAGES, Settings, TRASH_RETENTION_DAYS, detect_language,
};
pub use tools::{
    PasswordOptions, export_accounts_csv, generate_identity, generate_password_with,
    similar_documents, spellcheck,
};
pub use vault::{
    Attachment, BackupComparison, BackupInfo, Document, HistoryItem, Kind, LabelField, Totp, Vault,
    VaultError, VaultFile, changed_fields, migrate_v7, password_age_days,
};

/// Local password strength estimate, on a scale from 0 to 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PasswordStrength {
    pub score: u8,
    pub label: &'static str,
    pub percent: u8,
}

pub fn password_strength(password: &str) -> PasswordStrength {
    const SYMBOLS: &str = "!@#$%^&*()-_=+[]{};:,.?/";
    if password.is_empty() {
        return PasswordStrength {
            score: 0,
            label: "Vide",
            percent: 0,
        };
    }
    let mut score: i32 = 0;
    let length = password.chars().count();
    if length >= 8 {
        score += 1;
    }
    if length >= 12 {
        score += 1;
    }
    if length >= 16 {
        score += 1;
    }
    if length >= 24 {
        score += 1;
    }
    if password.chars().any(char::is_lowercase) {
        score += 1;
    }
    if password.chars().any(char::is_uppercase) {
        score += 1;
    }
    if password.chars().any(|c| c.is_ascii_digit()) {
        score += 1;
    }
    if password.chars().any(|c| SYMBOLS.contains(c)) {
        score += 1;
    }
    let distinct = password
        .chars()
        .collect::<std::collections::HashSet<_>>()
        .len();
    if distinct <= (length / 4).max(2) {
        score -= 2;
    }
    let score = score.clamp(0, 8) as u8;
    let label = match score {
        0..=2 => "Faible",
        3..=5 => "Moyen",
        6..=7 => "Fort",
        _ => "Très fort",
    };
    PasswordStrength {
        score,
        label,
        percent: (score as u16 * 100 / 8) as u8,
    }
}

/// Generates a 200-bit recovery key formatted as 8 groups of 5 characters.
pub fn generate_recovery_key() -> Result<String, VaultError> {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bytes = zeroize::Zeroizing::new(crypto::random::<25>()?);
    let mut groups = Vec::new();
    let mut current = String::new();
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    for byte in bytes.iter() {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = ((buffer >> bits) & 31) as usize;
            current.push(ALPHABET[index] as char);
            if current.len() == 5 {
                groups.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    Ok(groups.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_strength_matches_the_expected_scale() {
        assert_eq!(password_strength("").label, "Vide");
        assert_eq!(password_strength("abc").label, "Faible");
        assert_eq!(password_strength("motdepasse").label, "Faible");
        let strong = password_strength("Correct-Horse-9!Battery");
        assert!(strong.score >= 6, "{strong:?}");
        assert!(strong.percent >= 75);
    }

    #[test]
    fn recovery_key_has_eight_groups_of_five_characters() {
        let key = generate_recovery_key().unwrap();
        let groups: Vec<&str> = key.split('-').collect();
        assert_eq!(groups.len(), 8);
        assert!(groups.iter().all(|group| group.len() == 5));
        assert!(
            key.chars()
                .filter(|c| *c != '-')
                .all(|c| "ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(c))
        );
        assert_ne!(key, generate_recovery_key().unwrap());
    }
}
