//! Offline helpers: generator options, fictional identities, similarity,
//! CSV export, report text, note templates and local spell checking.

use std::borrow::Cow;
use std::collections::HashSet;

use unicode_casefold::UnicodeCaseFold;

use crate::{Document, Kind, VaultError, Wordlist};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordOptions {
    pub length: usize,
    pub digits: bool,
    pub symbols: bool,
}

impl Default for PasswordOptions {
    fn default() -> Self {
        Self {
            length: 24,
            digits: true,
            symbols: true,
        }
    }
}

/// Generates a password with adjustable length, digits and symbols. Each enabled
/// class is guaranteed to appear at least once.
pub fn generate_password_with(options: &PasswordOptions) -> Result<String, VaultError> {
    const DIGITS: &[u8] = b"0123456789";
    const SYMBOLS: &[u8] = b"-!_@#$%*?";
    let length = options.length.clamp(16, 128);
    let mut alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ".to_vec();
    if options.digits {
        alphabet.extend_from_slice(DIGITS);
    }
    if options.symbols {
        alphabet.extend_from_slice(SYMBOLS);
    }
    let mut chars: Vec<char> = Vec::with_capacity(length);
    for _ in 0..length {
        let index = crate::crypto::uniform_below(alphabet.len() as u32)? as usize;
        chars.push(alphabet[index] as char);
    }
    let mut placed: Vec<usize> = Vec::new();
    for class in [
        options.digits.then_some(DIGITS),
        options.symbols.then_some(SYMBOLS),
    ]
    .into_iter()
    .flatten()
    {
        let mut position = crate::crypto::uniform_below(length as u32)? as usize;
        while placed.contains(&position) {
            position = crate::crypto::uniform_below(length as u32)? as usize;
        }
        placed.push(position);
        let index = crate::crypto::uniform_below(class.len() as u32)? as usize;
        chars[position] = class[index] as char;
    }
    Ok(chars.into_iter().collect())
}

const FIRST_NAMES: [&str; 24] = [
    "camille", "alex", "julie", "noah", "lina", "hugo", "emma", "lucas", "chloe", "adam", "sarah",
    "yanis", "mila", "tom", "nora", "louis", "ines", "paul", "zoe", "leo", "eva", "mathis", "jade",
    "nina",
];
const LAST_NAMES: [&str; 24] = [
    "renard", "martin", "bernard", "dubois", "thomas", "robert", "richard", "petit", "durand",
    "leroy", "moreau", "simon", "laurent", "lefebvre", "michel", "garcia", "david", "bertrand",
    "roux", "vincent", "fournier", "morel", "girard", "andre",
];

/// Generates a fictional username and email address, fully offline.
pub fn generate_identity() -> Result<(String, String), VaultError> {
    let first = FIRST_NAMES[crate::crypto::uniform_below(FIRST_NAMES.len() as u32)? as usize];
    let last = LAST_NAMES[crate::crypto::uniform_below(LAST_NAMES.len() as u32)? as usize];
    let number = 10 + crate::crypto::uniform_below(90)?;
    let username = format!("{first}.{last}{number}");
    let email = format!("{username}@example.test");
    Ok((username, email))
}

pub(crate) fn normalize_label(value: &str) -> String {
    value
        .case_fold()
        .collect::<String>()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        current[0] = i + 1;
        for (j, right) in b.iter().enumerate() {
            let cost = usize::from(left != right);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

pub(crate) fn similar_text(left: &str, right: &str) -> bool {
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left == right {
        return true;
    }
    if left.chars().count().abs_diff(right.chars().count()) > 2 {
        return false;
    }
    let left_chars: Vec<char> = left.chars().collect();
    let right_chars: Vec<char> = right.chars().collect();
    if left_chars.len().min(right_chars.len()) >= 4 && levenshtein(&left_chars, &right_chars) <= 1 {
        return true;
    }
    let (shorter, longer) = if left_chars.len() <= right_chars.len() {
        (&left_chars, &right_chars)
    } else {
        (&right_chars, &left_chars)
    };
    shorter.len() >= 4
        && longer.len().saturating_sub(shorter.len()) <= 2
        && longer
            .windows(shorter.len())
            .any(|window| window == shorter.as_slice())
}

pub(crate) fn url_host(url: &str) -> String {
    let trimmed = url.trim();
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    url::Url::parse(&with_scheme)
        .ok()
        .and_then(|parsed| {
            parsed
                .host_str()
                .map(|host| host.trim_start_matches("www.").to_lowercase())
        })
        .unwrap_or_default()
}

/// Detects probable near-duplicates (spelling variants, same domain or same
/// login on a similar site).
pub fn similar_documents(left: &Document, right: &Document) -> bool {
    let left_site = normalize_label(&left.site);
    let right_site = normalize_label(&right.site);
    let same_user = left.username.trim().to_lowercase() == right.username.trim().to_lowercase()
        && !left.username.trim().is_empty();
    if similar_text(&left_site, &right_site) && same_user {
        return true;
    }
    let left_host = url_host(&left.url);
    let right_host = url_host(&right.url);
    if !left_host.is_empty() && left_host == right_host && same_user {
        return true;
    }
    !left.password.is_empty()
        && left.password == right.password
        && similar_text(&left_site, &right_site)
}

/// Stable signature for a CSV header row, used to remember column mappings.
pub fn normalize_csv_headers(headers: &[String]) -> String {
    headers
        .iter()
        .map(|header| header.trim().to_lowercase())
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

/// Neutralizes spreadsheet formulas while keeping the exported cell value readable.
/// Cells that start with a formula trigger (or whitespace followed by one) get a leading apostrophe.
fn csv_formula_safe(value: &str) -> Cow<'_, str> {
    let leading = value
        .trim_start_matches([' ', '\t', '\r', '\n'])
        .chars()
        .next();
    let dangerous = matches!(
        value.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r')
    ) || matches!(leading, Some('=' | '+' | '-' | '@'));
    if dangerous {
        Cow::Owned(format!("'{value}"))
    } else {
        Cow::Borrowed(value)
    }
}

/// Exports accounts to CSV text, including secrets (the caller must confirm).
/// Metadata cells that could run as spreadsheet formulas are prefixed with an apostrophe.
/// Password and TOTP columns stay exact so exports remain usable.
pub fn export_accounts_csv(entries: &[Document]) -> Result<String, VaultError> {
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer
        .write_record([
            "site",
            "username",
            "password",
            "url",
            "notes",
            "category",
            "tags",
            "totp_secret",
        ])
        .map_err(|_| VaultError::InvalidCsv)?;
    for document in entries.iter().filter(|item| item.kind == Kind::Account) {
        let site = csv_formula_safe(&document.site);
        let username = csv_formula_safe(&document.username);
        let url = csv_formula_safe(&document.url);
        let notes = csv_formula_safe(&document.notes);
        let category = csv_formula_safe(&document.category);
        let tags_text = document.tags.join(";");
        let tags = csv_formula_safe(&tags_text);
        let totp_secret = document
            .totp
            .as_ref()
            .map_or("", |totp| totp.secret.as_str());
        writer
            .write_record([
                site.as_ref(),
                username.as_ref(),
                document.password.as_str(),
                url.as_ref(),
                notes.as_ref(),
                category.as_ref(),
                tags.as_ref(),
                totp_secret,
            ])
            .map_err(|_| VaultError::InvalidCsv)?;
    }
    let bytes = writer.into_inner().map_err(|_| VaultError::InvalidCsv)?;
    String::from_utf8(bytes).map_err(|_| VaultError::InvalidCsv)
}

/// Plain-text security report.
/// Exports accounts as a Bitwarden-compatible JSON document without encryption.
pub fn export_bitwarden_json(entries: &[crate::Document]) -> Result<String, crate::VaultError> {
    let items: Vec<serde_json::Value> = entries
        .iter()
        .filter(|document| document.kind == crate::Kind::Account)
        .map(|document| {
            serde_json::json!({
                "type": 1,
                "name": document.site,
                "notes": document.notes,
                "favorite": document.favorite,
                "login": {
                    "username": document.username,
                    "password": document.password,
                    "uris": if document.url.is_empty() {
                        Vec::new()
                    } else {
                        vec![serde_json::json!({"uri": document.url})]
                    },
                },
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({"encrypted": false, "items": items}))
        .map_err(|_| crate::VaultError::Crypto)
}

/// Exports accounts as a KeePass CSV file with plain-text secrets.
pub fn export_keepass_csv(entries: &[crate::Document]) -> Result<String, crate::VaultError> {
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer
        .write_record(["Group", "Title", "Username", "Password", "URL", "Notes"])
        .map_err(|_| crate::VaultError::Crypto)?;
    for document in entries
        .iter()
        .filter(|document| document.kind == crate::Kind::Account)
    {
        // Metadata cells are neutralized against spreadsheet formulas; the
        // password column stays exact.
        writer
            .write_record([
                csv_formula_safe(&document.category).as_ref(),
                csv_formula_safe(&document.site).as_ref(),
                csv_formula_safe(&document.username).as_ref(),
                document.password.as_str(),
                csv_formula_safe(&document.url).as_ref(),
                csv_formula_safe(&document.notes).as_ref(),
            ])
            .map_err(|_| crate::VaultError::Crypto)?;
    }
    let bytes = writer.into_inner().map_err(|_| crate::VaultError::Crypto)?;
    String::from_utf8(bytes).map_err(|_| crate::VaultError::Crypto)
}

pub fn report_as_text(rows: &[(String, Vec<String>)], breaches: &[(String, String)]) -> String {
    let mut out = String::from("Kitten Vault — Rapport de sécurité\n\n");
    if rows.is_empty() {
        out.push_str("Aucun mot de passe vide, faible, réutilisé ou ancien détecté.\n");
    }
    for (site, reasons) in rows {
        out.push_str(&format!("- {site} : {}\n", reasons.join(", ")));
    }
    out.push_str("\nSites connus pour des fuites (liste hors ligne)\n");
    if breaches.is_empty() {
        out.push_str("Aucun site de la liste locale détecté.\n");
    }
    for (site, domain) in breaches {
        out.push_str(&format!("- {site} : {domain}\n"));
    }
    out
}

/// Built-in note templates: (name, title, notes, category).
pub fn note_templates() -> [(&'static str, &'static str, &'static str, &'static str); 4] {
    [
        (
            "Accès Wi-Fi",
            "Wi-Fi",
            "Nom du réseau :\nMot de passe :\nFréquence :\n",
            "Réseau",
        ),
        (
            "Serveur",
            "Serveur",
            "Hôte :\nAdresse IP :\nPort :\nCompte :\n",
            "Travail",
        ),
        (
            "Carte bancaire",
            "Carte bancaire",
            "Banque :\nPlafond :\nDate d’expiration :\n",
            "Finance",
        ),
        (
            "Réunion",
            "Réunion",
            "Date :\nParticipants :\nDécisions :\nActions :\n",
            "Travail",
        ),
    ]
}

/// Offline spelling check against the embedded wordlists. Returns unknown
/// words in order of appearance, without duplicates.
pub fn spellcheck(text: &str, language: Wordlist) -> Vec<String> {
    let mut known: HashSet<String> = crate::generator::wordlist_words(language)
        .unwrap_or(&[])
        .iter()
        .map(|word| word.to_lowercase())
        .collect();
    for common in [
        "le", "la", "les", "un", "une", "des", "de", "du", "et", "est", "pour", "dans", "avec",
        "sur", "pas", "que", "qui", "au", "aux", "en", "se", "ce", "cette", "sont", "mais", "ou",
        "où", "je", "tu", "il", "elle", "nous", "vous", "ils", "elles", "mon", "ma", "mes", "ton",
        "ta", "tes", "son", "sa", "ses", "notre", "nos", "votre", "vos", "leur", "leurs", "the",
        "and", "for", "with", "this", "that", "from", "are", "was", "were", "have", "has", "had",
        "not", "you", "your", "its", "can", "will", "all",
    ] {
        known.insert(common.to_owned());
    }
    let mut unknown = Vec::new();
    for raw in text.split(|c: char| !c.is_alphabetic()) {
        let word = raw.trim();
        if word.chars().count() < 3 || word.len() > 60 {
            continue;
        }
        let lower = word.to_lowercase();
        if !known.contains(&lower) && !unknown.contains(&lower) {
            unknown.push(lower);
        }
    }
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_options_identity_similarity_and_csv() {
        let options = PasswordOptions {
            length: 20,
            digits: true,
            symbols: false,
        };
        let password = generate_password_with(&options).unwrap();
        assert_eq!(password.chars().count(), 20);
        assert!(!password.contains('!') && !password.contains('-'));
        assert!(password.chars().any(|c| c.is_ascii_digit()));
        let strong = generate_password_with(&PasswordOptions::default()).unwrap();
        assert!(strong.chars().any(|c| c.is_ascii_digit()));
        assert!(strong.chars().any(|c| "-!_@#$%*?".contains(c)));
        let short = generate_password_with(&PasswordOptions {
            length: 1,
            digits: false,
            symbols: false,
        })
        .unwrap();
        assert_eq!(short.chars().count(), 16);
        assert!(short.chars().all(|c| c.is_ascii_alphabetic()));

        let (username, email) = generate_identity().unwrap();
        assert!(
            username.contains('.')
                && username
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.')
        );
        assert!(email.ends_with("@example.test"));

        let mut left = Document::new(Kind::Account);
        left.site = "Ma Banque".into();
        left.username = "Alice".into();
        let mut right = Document::new(Kind::Account);
        right.site = "ma banque".into();
        right.username = "alice".into();
        assert!(similar_documents(&left, &right));
        right.site = "Autre chose".into();
        right.username = "bob".into();
        assert!(!similar_documents(&left, &right));

        left.password = "secret-fixture-123".into();
        left.notes = "ligne, avec \"guillemets\"".into();
        let csv = export_accounts_csv(&[left]).unwrap();
        assert!(csv.starts_with("site,username,password,url,notes,category,tags,totp_secret"));
        assert!(csv.contains("secret-fixture-123"));
        assert!(csv.contains("\"ligne, avec \"\"guillemets\"\"\""));

        let report = report_as_text(
            &[("Site".into(), vec!["Mot de passe faible".into()])],
            &[("Site".into(), "site.test".into())],
        );
        assert!(report.contains("Site : Mot de passe faible"));
        assert!(report.contains("- Site : site.test"));

        assert_eq!(note_templates().len(), 4);
        let unknown = spellcheck("le xyzzyq", Wordlist::French);
        assert!(unknown.contains(&"xyzzyq".to_owned()));
        assert!(!unknown.contains(&"le".to_owned()));
        assert!(spellcheck("", Wordlist::English).is_empty());
    }

    #[test]
    fn csv_export_neutralizes_formula_cells() {
        let mut account = Document::new(Kind::Account);
        account.site = "=HYPERLINK(\"https://example.test\")".into();
        account.username = "+cmd".into();
        account.password = "@pass".into();
        account.url = "-https".into();
        account.notes = "  =1+1".into();
        account.category = "@cat".into();
        account.tags = vec!["=tag".into(), "ok".into()];
        let csv = export_accounts_csv(&[account]).unwrap();
        let mut reader = csv::Reader::from_reader(csv.as_bytes());
        let headers = reader.headers().unwrap().clone();
        let row = reader.records().next().unwrap().unwrap();
        let cell = |name: &str| {
            let index = headers.iter().position(|header| header == name).unwrap();
            row.get(index).unwrap()
        };
        assert_eq!(cell("site"), "'=HYPERLINK(\"https://example.test\")");
        assert_eq!(cell("username"), "'+cmd");
        // Secret columns stay exact so exported passwords are not corrupted.
        assert_eq!(cell("password"), "@pass");
        assert_eq!(cell("url"), "'-https");
        assert_eq!(cell("notes"), "'  =1+1");
        assert_eq!(cell("category"), "'@cat");
        assert_eq!(cell("tags"), "'=tag;ok");
    }
}
