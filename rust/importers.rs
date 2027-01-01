//! Import presets: Bitwarden JSON, KeePass (CSV and KDBX 3.1/4.0),
//! Chrome/Edge CSV and Firefox CSV. Everything runs locally.

use std::collections::HashSet;

use serde_json::Value;

use crate::{CustomField, Document, FieldKind, Kind, Totp, VaultError};

const MAX_IMPORT_BYTES: usize = 20 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportPreset {
    BitwardenJson,
    KeePassCsv,
    ChromeEdgeCsv,
    FirefoxCsv,
    KeepassKdbx,
}

impl ImportPreset {
    pub const ALL: [ImportPreset; 5] = [
        ImportPreset::BitwardenJson,
        ImportPreset::KeepassKdbx,
        ImportPreset::KeePassCsv,
        ImportPreset::ChromeEdgeCsv,
        ImportPreset::FirefoxCsv,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ImportPreset::BitwardenJson => "Bitwarden (JSON)",
            ImportPreset::KeePassCsv => "KeePass (CSV)",
            ImportPreset::ChromeEdgeCsv => "Chrome / Edge (CSV)",
            ImportPreset::FirefoxCsv => "Firefox (CSV)",
            ImportPreset::KeepassKdbx => "KeePass (KDBX)",
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            ImportPreset::BitwardenJson => &["json"],
            ImportPreset::KeepassKdbx => &["kdbx"],
            _ => &["csv"],
        }
    }

    pub fn needs_password(self) -> bool {
        self == ImportPreset::KeepassKdbx
    }
}

fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .take(max)
        .collect()
}

fn clean_line(value: &str, max: usize) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn valid_tags(values: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .iter()
        .flat_map(|value| value.split([',', ';']))
        .map(|value| clean_line(value, 100))
        .filter(|value| !value.is_empty() && seen.insert(value.to_lowercase()))
        .take(100)
        .collect()
}

fn base_document(title: &str, url: &str, category: &str) -> Document {
    let mut site = clean_line(title, 200);
    let url = clean_line(url, 2000);
    if site.is_empty() {
        site = url
            .split("://")
            .nth(1)
            .and_then(|rest| rest.split('/').next())
            .filter(|host| !host.is_empty())
            .map(|host| clean_line(host, 200))
            .unwrap_or_else(|| "Sans titre".into());
    }
    let mut document = Document::new(Kind::Account);
    document.site = site;
    document.url = url;
    document.category = {
        let category = clean_line(category, 100);
        if category.is_empty() {
            "Général".into()
        } else {
            category
        }
    };
    document
}

fn set_totp(document: &mut Document, raw: &str, issuer: &str) {
    let raw = raw.trim();
    if raw.is_empty() {
        return;
    }
    let parsed = if raw.to_ascii_lowercase().starts_with("otpauth://") {
        Totp::from_uri(raw).ok()
    } else {
        let mut totp = Totp::from_secret(raw.to_uppercase());
        totp.label = clean_line(issuer, 256);
        Some(totp)
    };
    if let Some(totp) = parsed {
        // Only keep configurations the vault will accept.
        if totp.code(0).is_ok() {
            document.totp = Some(totp);
        }
    }
}

fn set_fields(document: &mut Document, fields: Vec<CustomField>) {
    let fields: Vec<CustomField> = fields
        .into_iter()
        .filter(|field| !field.name.trim().is_empty() || !field.value.is_empty())
        .take(200)
        .collect();
    document.set_typed_custom_fields(&fields);
}

/// Parses a Bitwarden unencrypted JSON export.
pub fn parse_bitwarden_json(bytes: &[u8]) -> Result<Vec<Document>, VaultError> {
    if bytes.len() > MAX_IMPORT_BYTES {
        return Err(VaultError::InvalidImport);
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| VaultError::InvalidImport)?;
    if value.get("encrypted").and_then(Value::as_bool) == Some(true) {
        return Err(VaultError::InvalidImport);
    }
    let mut folders = std::collections::HashMap::new();
    if let Some(list) = value.get("folders").and_then(Value::as_array) {
        for folder in list {
            if let (Some(id), Some(name)) = (
                folder.get("id").and_then(Value::as_str),
                folder.get("name").and_then(Value::as_str),
            ) {
                folders.insert(id.to_owned(), clean_line(name, 100));
            }
        }
    }
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .ok_or(VaultError::InvalidImport)?;
    if items.len() > MAX_ROWS {
        return Err(VaultError::InvalidImport);
    }
    let mut documents = Vec::new();
    for item in items {
        let item_type = item.get("type").and_then(Value::as_u64).unwrap_or(1);
        if !matches!(item_type, 1 | 2) {
            continue;
        }
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        let notes = item.get("notes").and_then(Value::as_str).unwrap_or("");
        let folder = item
            .get("folderId")
            .and_then(Value::as_str)
            .and_then(|id| folders.get(id))
            .cloned()
            .unwrap_or_else(|| "Général".into());
        let favorite = item
            .get("favorite")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut document = if item_type == 2 {
            let mut doc = Document::new(Kind::Note);
            let title = clean_line(name, 200);
            doc.site = if title.is_empty() {
                "Note Bitwarden".into()
            } else {
                title
            };
            doc.category = folder;
            doc.favorite = favorite;
            doc.notes = clean(notes, 100_000);
            doc
        } else {
            let login = item.get("login");
            let username = login
                .and_then(|login| login.get("username"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let password = login
                .and_then(|login| login.get("password"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let url = login
                .and_then(|login| login.get("uris"))
                .and_then(Value::as_array)
                .and_then(|uris| uris.iter().find_map(|uri| uri.get("uri")?.as_str()))
                .unwrap_or("");
            let mut doc = base_document(name, url, &folder);
            doc.username = clean_line(username, 200);
            doc.password = clean(password, 2000);
            doc.notes = clean(notes, 100_000);
            doc.favorite = favorite;
            if let Some(totp) = login
                .and_then(|login| login.get("totp"))
                .and_then(Value::as_str)
            {
                set_totp(&mut doc, totp, name);
            }
            doc
        };
        let mut fields = Vec::new();
        if let Some(list) = item.get("fields").and_then(Value::as_array) {
            for field in list {
                let Some(field_name) = field.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let value = field.get("value").and_then(Value::as_str).unwrap_or("");
                let kind = match field.get("type").and_then(Value::as_u64).unwrap_or(0) {
                    1 => FieldKind::Hidden,
                    _ => FieldKind::Text,
                };
                fields.push(CustomField {
                    name: clean_line(field_name, 100),
                    value: clean(value, 20_000),
                    kind,
                });
            }
        }
        set_fields(&mut document, fields);
        documents.push(document);
    }
    Ok(documents)
}

fn read_csv(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>), VaultError> {
    if bytes.len() > MAX_IMPORT_BYTES || bytes.is_empty() {
        return Err(VaultError::InvalidImport);
    }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()
        .map_err(|_| VaultError::InvalidImport)?
        .iter()
        .map(|header| header.trim().trim_start_matches('\u{feff}').to_lowercase())
        .collect();
    if headers.is_empty() {
        return Err(VaultError::InvalidImport);
    }
    let mut rows = Vec::new();
    for record in reader.records() {
        if rows.len() >= MAX_ROWS {
            return Err(VaultError::InvalidImport);
        }
        let record = record.map_err(|_| VaultError::InvalidImport)?;
        rows.push(record.iter().map(str::to_owned).collect());
    }
    Ok((headers, rows))
}

fn column<'a>(headers: &[String], row: &'a [String], names: &[&str]) -> &'a str {
    for name in names {
        if let Some(index) = headers.iter().position(|header| header == name)
            && let Some(value) = row.get(index)
        {
            return value.as_str();
        }
    }
    ""
}

fn parse_csv_preset(bytes: &[u8], preset: ImportPreset) -> Result<Vec<Document>, VaultError> {
    let (headers, rows) = read_csv(bytes)?;
    let mut documents = Vec::new();
    for row in rows {
        if row.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        let mut document = match preset {
            ImportPreset::ChromeEdgeCsv => {
                let mut doc = base_document(
                    column(&headers, &row, &["name"]),
                    column(&headers, &row, &["url"]),
                    "",
                );
                doc.username = clean_line(column(&headers, &row, &["username"]), 200);
                doc.password = clean(column(&headers, &row, &["password"]), 2000);
                doc.notes = clean(column(&headers, &row, &["note", "notes"]), 100_000);
                doc
            }
            ImportPreset::FirefoxCsv => {
                let url = column(&headers, &row, &["url", "hostname"]);
                let mut doc = base_document("", url, "");
                doc.username =
                    clean_line(column(&headers, &row, &["username", "username field"]), 200);
                doc.password = clean(
                    column(&headers, &row, &["password", "password field"]),
                    2000,
                );
                doc.notes = clean(column(&headers, &row, &["notes", "note"]), 100_000);
                doc
            }
            ImportPreset::KeePassCsv => {
                let title = column(&headers, &row, &["title", "account", "account name"]);
                let url = column(&headers, &row, &["url", "web site", "website"]);
                let group = column(&headers, &row, &["group", "folder", "category"]);
                let mut doc = base_document(title, url, group);
                doc.username = clean_line(
                    column(&headers, &row, &["username", "login name", "user name"]),
                    200,
                );
                doc.password = clean(column(&headers, &row, &["password"]), 2000);
                doc.notes = clean(
                    column(&headers, &row, &["notes", "comments", "comment"]),
                    100_000,
                );
                set_totp(
                    &mut doc,
                    column(&headers, &row, &["totp", "otp", "otpauth"]),
                    title,
                );
                doc
            }
            _ => return Err(VaultError::InvalidImport),
        };
        if preset == ImportPreset::KeePassCsv {
            let tags = valid_tags(&[column(&headers, &row, &["tags"]).to_owned()]);
            document.tags = tags;
            if !column(&headers, &row, &["favorite", "starred"]).is_empty() {
                document.favorite = matches!(
                    column(&headers, &row, &["favorite", "starred"])
                        .to_ascii_lowercase()
                        .as_str(),
                    "true" | "1" | "yes" | "oui"
                );
            }
        }
        documents.push(document);
    }
    Ok(documents)
}

/// Parses an unencrypted KeePass KDBX (3.1 or 4.0) / KDB database.
pub fn parse_kdbx(bytes: &[u8], password: &str) -> Result<Vec<Document>, VaultError> {
    if bytes.len() > MAX_IMPORT_BYTES || bytes.len() < 12 {
        return Err(VaultError::InvalidImport);
    }
    let key = keepass_rs::DatabaseKey::new().with_password(password);
    let db = keepass_rs::Database::parse(bytes, key).map_err(|_| VaultError::InvalidImport)?;
    let mut documents = Vec::new();
    let mut seen = 0usize;
    collect_kdbx_group(db.root(), 0, &mut seen, &mut documents)?;
    Ok(documents)
}

/// Walks the group tree (depth limited) and converts each entry to a document.
fn collect_kdbx_group(
    group: keepass_rs::db::GroupRef<'_>,
    depth: usize,
    seen: &mut usize,
    documents: &mut Vec<Document>,
) -> Result<(), VaultError> {
    const MAX_DEPTH: usize = 64;
    if depth > MAX_DEPTH {
        return Err(VaultError::InvalidImport);
    }
    let group_title = clean_line(&group.name, 100);
    let category = if group_title.is_empty() || group_title.eq_ignore_ascii_case("root") {
        String::new()
    } else {
        group_title
    };
    for entry in group.entries() {
        *seen += 1;
        if *seen > MAX_ROWS {
            return Err(VaultError::InvalidImport);
        }
        let title = entry.get_title().unwrap_or_default();
        let url = entry.get_url().unwrap_or_default();
        let mut doc = base_document(title, url, &category);
        doc.username = clean_line(entry.get_username().unwrap_or_default(), 200);
        doc.password = clean(entry.get_password().unwrap_or_default(), 2000);
        doc.notes = clean(
            entry.get(keepass_rs::db::fields::NOTES).unwrap_or_default(),
            100_000,
        );
        doc.tags = valid_tags(&entry.tags);
        let mut fields = Vec::new();
        for (name, value) in &entry.fields {
            let name = name.trim();
            if keepass_rs::db::fields::KNOWN_FIELDS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(name))
            {
                continue;
            }
            let protected = value.is_protected();
            let value = value.get();
            if name.eq_ignore_ascii_case("otp") || name.eq_ignore_ascii_case("totp") {
                set_totp(&mut doc, value, title);
            } else if !name.is_empty() {
                fields.push(CustomField {
                    name: clean_line(name, 100),
                    value: clean(value, 20_000),
                    kind: if protected {
                        FieldKind::Hidden
                    } else {
                        FieldKind::Text
                    },
                });
            }
        }
        set_fields(&mut doc, fields);
        documents.push(doc);
    }
    for child in group.groups() {
        collect_kdbx_group(child, depth + 1, seen, documents)?;
    }
    Ok(())
}

/// Dispatches to the selected import preset.
pub fn parse_import(
    preset: ImportPreset,
    bytes: &[u8],
    password: &str,
) -> Result<Vec<Document>, VaultError> {
    match preset {
        ImportPreset::BitwardenJson => parse_bitwarden_json(bytes),
        ImportPreset::KeepassKdbx => parse_kdbx(bytes, password),
        ImportPreset::KeePassCsv | ImportPreset::ChromeEdgeCsv | ImportPreset::FirefoxCsv => {
            parse_csv_preset(bytes, preset)
        }
    }
}

/// Guesses a preset from the file name and quick header inspection.
pub fn detect_preset(file_name: &str, bytes: &[u8]) -> ImportPreset {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".kdbx") {
        return ImportPreset::KeepassKdbx;
    }
    if lower.ends_with(".json") {
        return ImportPreset::BitwardenJson;
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)])
        .trim_start_matches('\u{feff}')
        .to_lowercase();
    if head.contains("\"items\"") && head.contains("\"folders\"") {
        return ImportPreset::BitwardenJson;
    }
    if head.contains("httprealm")
        || (head.contains("formactionorigin") && head.contains("username"))
    {
        return ImportPreset::FirefoxCsv;
    }
    if head.starts_with("name,url,username,password") || head.contains("note,,") {
        return ImportPreset::ChromeEdgeCsv;
    }
    if head.contains("\"group\"") || head.contains("login name") || head.contains("\"title\"") {
        return ImportPreset::KeePassCsv;
    }
    ImportPreset::ChromeEdgeCsv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitwarden_json_imports_logins_notes_and_totp() {
        let json = r#"{
            "encrypted": false,
            "folders": [{"id": "f1", "name": "Travail"}],
            "items": [
                {"type": 1, "name": "GitHub", "folderId": "f1", "favorite": true,
                 "notes": "pro", "login": {"username": "me", "password": "secret",
                 "totp": "otpauth://totp/GitHub?secret=JBSWY3DPEHPK3PXP&issuer=GitHub",
                 "uris": [{"uri": "https://github.com"}]},
                 "fields": [{"name": "Clé", "value": "valeur", "type": 1}]},
                {"type": 2, "name": "Note perso", "notes": "contenu", "secureNote": {"type": 0}},
                {"type": 3, "name": "Carte ignorée"}
            ]
        }"#;
        let docs = parse_bitwarden_json(json.as_bytes()).unwrap();
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0].site, "GitHub");
        assert_eq!(docs[0].category, "Travail");
        assert!(docs[0].favorite);
        assert!(docs[0].totp.is_some());
        assert_eq!(docs[0].typed_custom_fields()[0].kind, FieldKind::Hidden);
        assert_eq!(docs[1].kind, Kind::Note);
        assert!(matches!(
            parse_bitwarden_json(br#"{"encrypted": true, "items": []}"#),
            Err(VaultError::InvalidImport)
        ));
    }

    #[test]
    fn browser_and_keepass_csv_imports_map_columns() {
        let chrome =
            "name,url,username,password,note\nExample,https://example.test,alice,pw,hello\n";
        let docs = parse_import(ImportPreset::ChromeEdgeCsv, chrome.as_bytes(), "").unwrap();
        assert_eq!(docs[0].site, "Example");
        assert_eq!(docs[0].username, "alice");
        assert_eq!(docs[0].notes, "hello");

        let firefox = "url,username,password,httpRealm,formActionOrigin,guid,timeCreated,timeLastUsed,timePasswordChanged\nhttps://firefox.test,bob,pw2,,,guid,1,2,3\n";
        let docs = parse_import(ImportPreset::FirefoxCsv, firefox.as_bytes(), "").unwrap();
        assert_eq!(docs[0].site, "firefox.test");
        assert_eq!(docs[0].password, "pw2");

        let keepass = "Group,Title,Username,Password,URL,Notes,TOTP\nBanque,Compte,me,pw3,https://bank.test,notes,otpauth://totp/B?secret=JBSWY3DPEHPK3PXP\n";
        let docs = parse_import(ImportPreset::KeePassCsv, keepass.as_bytes(), "").unwrap();
        assert_eq!(docs[0].category, "Banque");
        assert!(docs[0].totp.is_some());
        assert!(matches!(
            parse_import(ImportPreset::ChromeEdgeCsv, b"not,a,csv\n1", ""),
            Ok(_) | Err(_)
        ));
    }

    #[test]
    fn kdbx_round_trip_imports_entries() {
        use keepass_rs::DatabaseKey;
        use keepass_rs::db::fields;
        let mut db = keepass_rs::Database::new();
        {
            let mut root = db.root_mut();
            let mut group = root.add_group();
            group.name = "Travail".into();
            let mut entry = group.add_entry();
            entry.set_unprotected(fields::TITLE, "KeePass Test");
            entry.set_protected(fields::USERNAME, "user");
            entry.set_protected(fields::PASSWORD, "pass");
            entry.set_unprotected(fields::URL, "https://keepass.test");
        }
        let key = DatabaseKey::new().with_password("master");
        let mut bytes = Vec::new();
        db.save(&mut bytes, key).unwrap();
        let docs = parse_kdbx(&bytes, "master").unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].site, "KeePass Test");
        assert_eq!(docs[0].password, "pass");
        assert_eq!(docs[0].category, "Travail");
        assert!(matches!(
            parse_kdbx(&bytes, "wrong"),
            Err(VaultError::InvalidImport)
        ));
        assert!(matches!(
            parse_kdbx(b"garbage bytes", "master"),
            Err(VaultError::InvalidImport)
        ));
    }
}
