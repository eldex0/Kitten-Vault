use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{SecondsFormat, Utc};
use data_encoding::BASE32_NOPAD;
use ring::hmac;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::{
    crypto::{self, Keys},
    storage::{self, Fingerprint},
};

const CURRENT_VERSION: u64 = 8;
const MAX_ATTACHMENT: usize = 10 * 1024 * 1024;
const MAX_BLOBS: usize = 50 * 1024 * 1024;
const MAX_VAULT_BYTES: usize = 512 * 1024 * 1024;
const DEFAULT_HISTORY_LIMIT: usize = 1000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LabelField {
    Category,
    Tag,
}

#[derive(thiserror::Error, Debug)]
pub enum VaultError {
    #[error("Impossible d’accéder au fichier ({0}).")]
    Io(#[from] io::Error),
    #[error("Ce fichier de coffre n’existe pas.")]
    Missing,
    #[error("Le format de coffre est incompatible.")]
    Unsupported,
    #[error("Ce fichier de coffre dépasse la taille maximale autorisée (512 Mio).")]
    FileTooLarge,
    #[error("Le coffre est invalide ou son intégrité n’a pas pu être vérifiée.")]
    Corrupt,
    #[error("Mot de passe incorrect.")]
    WrongPassword,
    #[error("L’opération cryptographique a échoué.")]
    Crypto,
    #[error("Profil introuvable.")]
    ProfileNotFound,
    #[error("Document introuvable.")]
    DocumentNotFound,
    #[error("Ce coffre est en lecture seule.")]
    ReadOnly,
    #[error("Le coffre est ouvert dans une autre instance. Fermez-la puis réessayez.")]
    Busy,
    #[error("Ce libellé existe déjà.")]
    LabelExists,
    #[error("Libellé invalide (1 à 100 caractères).")]
    InvalidLabel,
    #[error(
        "Le fichier a changé ou existe déjà. Rechargez le coffre ou choisissez un nouveau fichier."
    )]
    Conflict,
    #[error("Le nom du profil est requis et le mot de passe doit comporter au moins 8 caractères.")]
    InvalidCredentials,
    #[error("Un titre est requis. Vérifiez le type de document, ses étiquettes et sa clé TOTP.")]
    InvalidDocument,
    #[error("La pièce jointe dépasse les limites du coffre ou son nom est invalide.")]
    InvalidAttachment,
    #[error("Chaque profil V7 doit être authentifié pour convertir le coffre.")]
    MissingCredentials,
    #[error(
        "CSV invalide : vérifiez le format, les colonnes et la limite de 5 Mio et 10 000 lignes."
    )]
    InvalidCsv,
    #[error("Ce nom de profil est déjà utilisé.")]
    ProfileExists,
    #[error("Vérifiez les options du générateur ou l’intégrité du dictionnaire.")]
    InvalidGenerator,
    #[error("Conserver entre 1 et 100 sauvegardes.")]
    InvalidRetention,
    #[error(
        "Cette sauvegarde est invalide, endommagée ou utilise un autre format. Elle ne peut pas être restaurée ici."
    )]
    InvalidBackup,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupComparison {
    /// Documents present in the backup but not in the open vault.
    pub added: Vec<String>,
    /// Documents present in the open vault but not in the backup.
    pub removed: Vec<String>,
    /// Documents with the same id but different fields.
    pub changed: Vec<String>,
    pub unchanged: usize,
}

#[derive(Clone)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub name: String,
    pub label: String,
    pub size: u64,
    pub timestamp: i64,
    pub valid: bool,
    pub version: Option<u64>,
    pub profiles: Vec<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Account,
    Note,
}

#[derive(Clone, Deserialize, Serialize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Totp {
    pub secret: String,
    #[serde(default = "default_algorithm")]
    pub algorithm: String,
    #[serde(default = "default_digits")]
    pub digits: u32,
    #[serde(default = "default_period")]
    pub period: u64,
    #[serde(default)]
    pub label: String,
}

fn default_algorithm() -> String {
    "SHA1".into()
}
fn default_digits() -> u32 {
    6
}
fn default_period() -> u64 {
    30
}

impl Totp {
    pub fn from_secret(secret: String) -> Self {
        Self {
            secret,
            algorithm: default_algorithm(),
            digits: default_digits(),
            period: default_period(),
            label: String::new(),
        }
    }

    pub fn from_uri(input: &str) -> Result<Self, VaultError> {
        let uri = url::Url::parse(input.trim()).map_err(|_| VaultError::InvalidDocument)?;
        if uri.scheme() != "otpauth"
            || uri.host_str() != Some("totp")
            || uri.fragment().is_some()
            || !uri.username().is_empty()
            || uri.password().is_some()
            || uri.port().is_some()
        {
            return Err(VaultError::InvalidDocument);
        }
        let mut config = Self::from_secret(String::new());
        let mut seen = HashSet::new();
        for (name, value) in uri.query_pairs() {
            if !seen.insert(name.to_string()) {
                return Err(VaultError::InvalidDocument);
            }
            match name.as_ref() {
                "secret" => config.secret = value.into_owned(),
                "algorithm" => config.algorithm = value.to_ascii_uppercase(),
                "digits" => {
                    config.digits = value.parse().map_err(|_| VaultError::InvalidDocument)?
                }
                "period" => {
                    config.period = value.parse().map_err(|_| VaultError::InvalidDocument)?
                }
                "issuer" => {}
                _ => return Err(VaultError::InvalidDocument),
            }
        }
        config.label = percent_encoding::percent_decode_str(uri.path().trim_start_matches('/'))
            .decode_utf8_lossy()
            .into_owned();
        config.key()?;
        config.algorithm()?;
        Ok(config)
    }

    fn key(&self) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        if self.secret.chars().count() > 256
            || self.label.chars().count() > 256
            || !matches!(self.digits, 6 | 8)
            || !(15..=120).contains(&self.period)
        {
            return Err(VaultError::InvalidDocument);
        }
        let secret = Zeroizing::new(
            self.secret
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .flat_map(char::to_uppercase)
                .collect::<String>(),
        );
        let decoded = Zeroizing::new(
            BASE32_NOPAD
                .decode(secret.trim_end_matches('=').as_bytes())
                .map_err(|_| VaultError::InvalidDocument)?,
        );
        if decoded.len() < 10 {
            return Err(VaultError::InvalidDocument);
        }
        Ok(decoded)
    }

    fn algorithm(&self) -> Result<hmac::Algorithm, VaultError> {
        match self.algorithm.as_str() {
            "SHA1" => Ok(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY),
            "SHA256" => Ok(hmac::HMAC_SHA256),
            "SHA512" => Ok(hmac::HMAC_SHA512),
            _ => Err(VaultError::InvalidDocument),
        }
    }

    pub fn code(&self, timestamp: u64) -> Result<String, VaultError> {
        let key = self.key()?;
        let digest = hmac::sign(
            &hmac::Key::new(self.algorithm()?, &key),
            &(timestamp / self.period).to_be_bytes(),
        );
        let bytes = digest.as_ref();
        let offset = usize::from(bytes[bytes.len() - 1] & 15);
        let truncated = u32::from_be_bytes(
            bytes[offset..offset + 4]
                .try_into()
                .expect("HMAC output length"),
        );
        let code = (truncated & 0x7fff_ffff) % 10_u32.pow(self.digits);
        Ok(format!("{code:0width$}", width = self.digits as usize))
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Document {
    pub id: String,
    pub site: String,
    pub username: String,
    pub password: String,
    pub url: String,
    pub notes: String,
    pub category: String,
    pub favorite: bool,
    pub pinned: bool,
    pub created_at: String,
    pub modified_at: String,
    pub password_changed_at: String,
    #[serde(default)]
    pub kind: Kind,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub totp: Option<Totp>,
    #[serde(default)]
    attachments: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deleted_at: Option<String>,
    #[serde(flatten)]
    extensions: Map<String, Value>,
}

fn zeroize_value(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(items) => items.iter_mut().for_each(zeroize_value),
        Value::Object(map) => map.values_mut().for_each(zeroize_value),
        _ => {}
    }
}

impl Drop for Document {
    fn drop(&mut self) {
        self.site.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.url.zeroize();
        self.notes.zeroize();
        self.category.zeroize();
        self.tags.zeroize();
        for value in self.extensions.values_mut() {
            zeroize_value(value);
        }
    }
}

impl Document {
    pub fn new(kind: Kind) -> Self {
        let now = timestamp();
        Self {
            id: new_id(),
            site: String::new(),
            username: String::new(),
            password: String::new(),
            url: String::new(),
            notes: String::new(),
            category: "Général".into(),
            favorite: false,
            pinned: false,
            created_at: now.clone(),
            modified_at: now.clone(),
            password_changed_at: now,
            kind,
            tags: Vec::new(),
            totp: None,
            attachments: Vec::new(),
            deleted_at: None,
            extensions: Map::new(),
        }
    }

    /// Unlimited custom fields stored in the preserved document extensions.
    pub fn custom_fields(&self) -> Vec<(String, String)> {
        self.extensions
            .get("custom_fields")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let object = item.as_object()?;
                        Some((
                            object.get("name")?.as_str()?.to_owned(),
                            object.get("value")?.as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn set_custom_fields(&mut self, fields: &[(String, String)]) {
        let items: Vec<Value> = fields
            .iter()
            .filter(|(name, value)| !name.trim().is_empty() || !value.is_empty())
            .map(|(name, value)| json!({"name": name.trim(), "value": value}))
            .collect();
        if items.is_empty() {
            self.extensions.remove("custom_fields");
        } else {
            self.extensions
                .insert("custom_fields".into(), Value::Array(items));
        }
    }

    pub fn deleted_at(&self) -> Option<&str> {
        self.deleted_at.as_deref()
    }

    /// Returns the primary TOTP code followed by additional codes stored in
    /// the preserved extensions (`extra_totp`).
    pub fn totp_list(&self) -> Vec<Totp> {
        let mut list = Vec::new();
        if let Some(primary) = &self.totp {
            list.push(primary.clone());
        }
        if let Some(extra) = self.extensions.get("extra_totp")
            && let Ok(items) = serde_json::from_value::<Vec<Totp>>(extra.clone())
        {
            for item in items {
                if item.secret.chars().count() <= 256 {
                    list.push(item);
                }
            }
        }
        list
    }

    /// Stores the first code in `totp` (legacy-compatible) and the others in
    /// the preserved extensions.
    pub fn set_totp_list(&mut self, list: &[Totp]) {
        self.totp = list.first().cloned();
        let extra: Vec<Totp> = list.iter().skip(1).cloned().collect();
        if extra.is_empty() {
            self.extensions.remove("extra_totp");
        } else {
            self.extensions.insert("extra_totp".into(), json!(extra));
        }
        let keep: HashSet<String> = list.iter().map(|item| item.secret.clone()).collect();
        if let Some(mut icons) = self
            .extensions
            .get("totp_icons")
            .and_then(Value::as_object)
            .cloned()
        {
            icons.retain(|secret, _| keep.contains(secret));
            if icons.is_empty() {
                self.extensions.remove("totp_icons");
            } else {
                self.extensions
                    .insert("totp_icons".into(), Value::Object(icons));
            }
        }
    }

    pub fn totp_icon(&self, secret: &str) -> String {
        self.extensions
            .get("totp_icons")
            .and_then(Value::as_object)
            .and_then(|icons| icons.get(secret))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }

    pub fn set_totp_icon(&mut self, secret: &str, icon: &str) {
        if secret.is_empty() {
            return;
        }
        let mut icons = self
            .extensions
            .get("totp_icons")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if icon.is_empty() {
            icons.remove(secret);
        } else {
            icons.insert(secret.to_owned(), Value::String(icon.to_owned()));
        }
        if icons.is_empty() {
            self.extensions.remove("totp_icons");
        } else {
            self.extensions
                .insert("totp_icons".into(), Value::Object(icons));
        }
    }

    fn validate(&self) -> Result<(), VaultError> {
        if self.id.is_empty()
            || self.site.trim().is_empty()
            || !valid_list(&self.tags)
            || !valid_list(&self.attachments)
            || (self.kind == Kind::Note && (!self.password.is_empty() || self.totp.is_some()))
        {
            return Err(VaultError::InvalidDocument);
        }
        if let Some(totp) = &self.totp {
            totp.key()?;
            totp.algorithm()?;
        }
        if let Some(extra) = self.extensions.get("extra_totp")
            && let Ok(items) = serde_json::from_value::<Vec<Totp>>(extra.clone())
        {
            for item in &items {
                if item.secret.chars().count() > 256 {
                    return Err(VaultError::InvalidDocument);
                }
                item.key()?;
                item.algorithm()?;
            }
        }
        Ok(())
    }
}

fn valid_list(values: &[String]) -> bool {
    values.len() <= 100
        && values
            .iter()
            .all(|value| !value.is_empty() && value.chars().count() <= 100)
        && values.iter().collect::<HashSet<_>>().len() == values.len()
}

#[derive(Clone, Deserialize, Serialize)]
pub struct HistoryItem {
    pub id: String,
    pub entry_id: String,
    pub action: String,
    pub timestamp: String,
    pub entry: Document,
    #[serde(flatten)]
    extensions: Map<String, Value>,
}

#[derive(Clone, Deserialize, Serialize, ZeroizeOnDrop)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub name: String,
    pub size: usize,
    data: String,
}

impl Attachment {
    pub fn bytes(&self) -> Result<Zeroizing<Vec<u8>>, VaultError> {
        if self.size > MAX_ATTACHMENT
            || self.name.is_empty()
            || self.name.chars().count() > 255
            || self.data.len() > MAX_ATTACHMENT.div_ceil(3) * 4
        {
            return Err(VaultError::Corrupt);
        }
        let bytes = Zeroizing::new(
            STANDARD
                .decode(&self.data)
                .map_err(|_| VaultError::Corrupt)?,
        );
        if bytes.len() != self.size {
            return Err(VaultError::Corrupt);
        }
        Ok(bytes)
    }

    pub fn export(&self, destination: &Path) -> Result<(), VaultError> {
        // A no-clobber write also prevents a plaintext export over a vault or backup.
        storage::atomic_write(destination, &self.bytes()?, None)?;
        Ok(())
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Extra {
    blobs: BTreeMap<String, Attachment>,
    categories: Vec<String>,
    tags: Vec<String>,
}

impl Default for Extra {
    fn default() -> Self {
        Self {
            blobs: BTreeMap::new(),
            categories: vec!["Général".into()],
            tags: Vec::new(),
        }
    }
}

#[derive(Clone, Default)]
struct Contents {
    entries: Vec<Document>,
    trash: Vec<Document>,
    history: Vec<HistoryItem>,
}

impl Contents {
    fn snapshot(&mut self, entry: &Document, action: &str) {
        self.history.push(HistoryItem {
            id: new_id(),
            entry_id: entry.id.clone(),
            action: action.into(),
            timestamp: timestamp(),
            entry: entry.clone(),
            extensions: Map::new(),
        });
    }

    /// Drops snapshots whose entry is no longer present or trashed.
    fn purge_history_without_entries(&mut self) {
        let active: HashSet<String> = self
            .entries
            .iter()
            .chain(&self.trash)
            .map(|document| document.id.clone())
            .collect();
        self.history.retain(|item| active.contains(&item.entry_id));
    }

    fn referenced_attachments(&self) -> HashSet<String> {
        self.entries
            .iter()
            .chain(&self.trash)
            .chain(self.history.iter().map(|item| &item.entry))
            .flat_map(|document| document.attachments.iter().cloned())
            .collect()
    }

    fn validate(&self, extra: &Extra) -> Result<(), VaultError> {
        let mut ids = HashSet::new();
        let mut history_ids = HashSet::new();
        for document in self.entries.iter().chain(&self.trash) {
            if !ids.insert(&document.id) {
                return Err(VaultError::Corrupt);
            }
        }
        for revision in &self.history {
            if revision.entry_id != revision.entry.id
                || revision.id.is_empty()
                || !history_ids.insert(&revision.id)
            {
                return Err(VaultError::Corrupt);
            }
        }
        for document in self
            .entries
            .iter()
            .chain(&self.trash)
            .chain(self.history.iter().map(|revision| &revision.entry))
        {
            document.validate().map_err(|_| VaultError::Corrupt)?;
            if document
                .attachments
                .iter()
                .any(|id| !extra.blobs.contains_key(id))
            {
                return Err(VaultError::Corrupt);
            }
        }
        Ok(())
    }
}

fn timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, false)
}

fn new_id() -> String {
    Uuid::new_v4().simple().to_string()
}

fn token<'a>(profile: &'a Map<String, Value>, key: &str) -> Result<&'a str, VaultError> {
    profile
        .get(key)
        .and_then(Value::as_str)
        .ok_or(VaultError::Corrupt)
}

pub struct VaultFile {
    path: PathBuf,
    envelope: Value,
    fingerprint: Fingerprint,
    version: u64,
}

impl VaultFile {
    pub fn read(path: impl Into<PathBuf>) -> Result<Self, VaultError> {
        let path = path.into();
        let path = path.canonicalize().map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                VaultError::Missing
            } else {
                error.into()
            }
        })?;
        let raw = storage::read_limited(&path, MAX_VAULT_BYTES)?.ok_or(VaultError::Missing)?;
        let fingerprint = storage::fingerprint(&raw);
        let envelope: Value = serde_json::from_slice(&raw).map_err(|_| VaultError::Corrupt)?;
        let version = match envelope.get("version").and_then(Value::as_u64) {
            Some(version @ (7 | CURRENT_VERSION)) => version,
            _ => return Err(VaultError::Unsupported),
        };
        let profiles = envelope
            .get("profiles")
            .and_then(Value::as_object)
            .ok_or(VaultError::Corrupt)?;
        if profiles.is_empty() {
            return Err(VaultError::Corrupt);
        }
        for (name, value) in profiles {
            let profile = value.as_object().ok_or(VaultError::Corrupt)?;
            if name.trim().is_empty() {
                return Err(VaultError::Corrupt);
            }
            for key in [
                "salt",
                "verifier",
                "entries",
                "trash",
                "history",
                "created_at",
                "updated_at",
                "integrity",
            ] {
                token(profile, key)?;
            }
        }
        Ok(Self {
            path,
            envelope,
            fingerprint,
            version,
        })
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn profiles(&self) -> impl Iterator<Item = &str> {
        self.envelope["profiles"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, _)| name.as_str())
    }

    fn authenticate(
        &self,
        name: &str,
        password: &str,
    ) -> Result<(Keys, Contents, Extra), VaultError> {
        let profile = self.envelope["profiles"]
            .get(name)
            .and_then(Value::as_object)
            .ok_or(VaultError::ProfileNotFound)?;
        let salt = crypto::decode(token(profile, "salt")?)?
            .try_into()
            .map_err(|_| VaultError::Corrupt)?;
        if password.is_empty() {
            return Err(VaultError::WrongPassword);
        }
        let keys = Keys::derive(password, &salt)?;
        keys.verify_password(token(profile, "verifier")?)?;
        keys.verify_integrity(profile)?;
        let contents = Contents {
            entries: keys.decrypt(token(profile, "entries")?)?,
            trash: keys.decrypt(token(profile, "trash")?)?,
            history: keys.decrypt(token(profile, "history")?)?,
        };
        let extra: Extra = match profile.get("extra") {
            Some(value) => keys.decrypt(value.as_str().ok_or(VaultError::Corrupt)?)?,
            None => Extra::default(),
        };
        for labels in [&extra.categories, &extra.tags] {
            if labels.len() > 1000
                || labels
                    .iter()
                    .any(|label| label.trim().is_empty() || label.chars().count() > 100)
            {
                return Err(VaultError::Corrupt);
            }
        }
        let mut size = 0;
        for attachment in extra.blobs.values() {
            size += attachment.bytes()?.len();
            if size > MAX_BLOBS {
                return Err(VaultError::Corrupt);
            }
        }
        contents.validate(&extra)?;
        Ok((keys, contents, extra))
    }

    pub fn unlock(
        self,
        profile: &str,
        password: &str,
        read_only: bool,
    ) -> Result<Vault, VaultError> {
        let (keys, contents, extra) = self.authenticate(profile, password)?;
        let read_only = read_only || self.version < CURRENT_VERSION;
        Ok(Vault {
            file: self,
            profile: profile.into(),
            read_only,
            keys,
            contents,
            extra,
            history_limit: DEFAULT_HISTORY_LIMIT,
            temporary_read_only: false,
        })
    }
}

pub struct Vault {
    file: VaultFile,
    profile: String,
    read_only: bool,
    keys: Keys,
    contents: Contents,
    extra: Extra,
    history_limit: usize,
    temporary_read_only: bool,
}

impl Vault {
    pub fn create(path: &Path, profile: &str, password: &str) -> Result<Self, VaultError> {
        let profile = profile.trim();
        if profile.is_empty() || password.chars().count() < 8 {
            return Err(VaultError::InvalidCredentials);
        }
        if path.exists() {
            return Err(VaultError::Conflict);
        }
        let contents = Contents::default();
        let extra = Extra::default();
        let now = timestamp();
        let (keys, record) = new_profile(password, &now, &now, &contents, &extra)?;
        let envelope = json!({"version": CURRENT_VERSION, "created_at": now, "updated_at": now, "profiles": { (profile): record }});
        let raw = serde_json::to_vec_pretty(&envelope).map_err(|_| VaultError::Corrupt)?;
        let fingerprint = storage::atomic_write(path, &raw, None)?;
        let path = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let file = VaultFile {
            path,
            envelope,
            fingerprint,
            version: CURRENT_VERSION,
        };
        Ok(Self {
            file,
            profile: profile.into(),
            read_only: false,
            keys,
            contents,
            extra,
            history_limit: DEFAULT_HISTORY_LIMIT,
            temporary_read_only: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }
    pub fn entries(&self) -> &[Document] {
        &self.contents.entries
    }
    pub fn trash(&self) -> &[Document] {
        &self.contents.trash
    }
    pub fn history(&self) -> &[HistoryItem] {
        &self.contents.history
    }

    pub fn create_profile(&mut self, profile: &str, password: &str) -> Result<(), VaultError> {
        self.require_writable()?;
        let profile = profile.trim();
        if profile.is_empty() || password.chars().count() < 8 {
            return Err(VaultError::InvalidCredentials);
        }
        if self.file.envelope["profiles"].get(profile).is_some() {
            return Err(VaultError::ProfileExists);
        }
        let now = timestamp();
        let (_, new_record) = new_profile(
            password,
            &now,
            &now,
            &Contents::default(),
            &Extra::default(),
        )?;
        let mut envelope = self.file.envelope.clone();
        envelope["profiles"][profile] = Value::Object(new_record);
        self.commit_envelope(envelope, &now)
    }

    pub fn rename_profile(&mut self, name: &str) -> Result<(), VaultError> {
        self.require_writable()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(VaultError::InvalidCredentials);
        }
        if name == self.profile {
            return Ok(());
        }
        let mut envelope = self.file.envelope.clone();
        let profiles = envelope["profiles"]
            .as_object_mut()
            .ok_or(VaultError::Corrupt)?;
        if profiles.contains_key(name) {
            return Err(VaultError::ProfileExists);
        }
        let record = profiles
            .remove(&self.profile)
            .ok_or(VaultError::ProfileNotFound)?;
        profiles.insert(name.into(), record);
        self.commit_envelope(envelope, &timestamp())?;
        self.profile = name.to_owned();
        Ok(())
    }

    pub fn change_password(&mut self, previous: &str, password: &str) -> Result<(), VaultError> {
        self.require_writable()?;
        if password.chars().count() < 8 {
            return Err(VaultError::InvalidCredentials);
        }
        let record = self.file.envelope["profiles"][&self.profile]
            .as_object()
            .ok_or(VaultError::Corrupt)?;
        let salt = crypto::decode(token(record, "salt")?)?
            .try_into()
            .map_err(|_| VaultError::Corrupt)?;
        Keys::derive(previous, &salt)?.verify_password(token(record, "verifier")?)?;
        let now = timestamp();
        let (keys, changes) = new_profile(
            password,
            token(record, "created_at")?,
            &now,
            &self.contents,
            &self.extra,
        )?;
        let mut updated = record.clone();
        updated.extend(changes);
        keys.sign_profile(&mut updated)?;
        self.backup_before("password")?;
        let mut envelope = self.file.envelope.clone();
        envelope["profiles"][&self.profile] = Value::Object(updated);
        self.commit_envelope(envelope, &now)?;
        self.keys = keys;
        Ok(())
    }

    pub fn security_report(&self) -> Vec<(&str, Vec<&'static str>)> {
        let accounts: Vec<_> = self
            .entries()
            .iter()
            .filter(|item| item.kind == Kind::Account)
            .collect();
        let mut counts = BTreeMap::new();
        for item in &accounts {
            *counts.entry(item.password.as_str()).or_insert(0_u32) += 1;
        }
        accounts
            .into_iter()
            .filter_map(|item| {
                let mut reasons = Vec::new();
                if item.password.is_empty() {
                    reasons.push("Mot de passe vide");
                } else {
                    let distinct = item.password.chars().collect::<HashSet<_>>().len();
                    if item.password.chars().count() < 12 || distinct < 6 {
                        reasons.push("Mot de passe faible (estimation)");
                    }
                    if counts[item.password.as_str()] > 1 {
                        reasons.push("Mot de passe réutilisé");
                    }
                }
                if password_age_days(&item.password_changed_at).is_some_and(|age| age >= 180) {
                    reasons.push("Mot de passe ancien (180 jours ou plus)");
                }
                (!reasons.is_empty()).then_some((item.site.as_str(), reasons))
            })
            .collect()
    }

    pub fn attachments<'a>(
        &'a self,
        document: &'a Document,
    ) -> impl Iterator<Item = &'a Attachment> {
        document
            .attachments
            .iter()
            .filter_map(|id| self.extra.blobs.get(id))
    }

    pub fn save_document(&mut self, mut document: Document) -> Result<(), VaultError> {
        document.site = document.site.trim().to_owned();
        document.validate()?;
        let mut candidate = self.contents.clone();
        if let Some(index) = candidate
            .entries
            .iter()
            .position(|item| item.id == document.id)
        {
            let before = candidate.entries[index].clone();
            document.modified_at = timestamp();
            document.password_changed_at = if before.password == document.password {
                before.password_changed_at.clone()
            } else {
                document.modified_at.clone()
            };
            candidate.snapshot(&before, "before_update");
            candidate.snapshot(&document, "updated");
            candidate.entries[index] = document;
        } else {
            candidate.snapshot(&document, "created");
            candidate.entries.push(document);
        }
        self.commit(candidate, None)
    }

    pub fn move_to_trash(&mut self, id: &str) -> Result<(), VaultError> {
        let mut candidate = self.contents.clone();
        let index = candidate
            .entries
            .iter()
            .position(|item| item.id == id)
            .ok_or(VaultError::DocumentNotFound)?;
        let mut document = candidate.entries.remove(index);
        candidate.snapshot(&document, "moved_to_trash");
        document.deleted_at = Some(timestamp());
        candidate.trash.push(document);
        self.commit(candidate, None)
    }

    pub fn restore(&mut self, id: &str) -> Result<(), VaultError> {
        self.restore_to(id, None)
    }

    /// Restores a trashed entry into a chosen category.
    pub fn restore_to(&mut self, id: &str, category: Option<&str>) -> Result<(), VaultError> {
        let mut candidate = self.contents.clone();
        let index = candidate
            .trash
            .iter()
            .position(|item| item.id == id)
            .ok_or(VaultError::DocumentNotFound)?;
        let mut document = candidate.trash.remove(index);
        document.deleted_at = None;
        if let Some(category) = category.map(str::trim).filter(|value| !value.is_empty()) {
            document.category = category.chars().take(100).collect();
        }
        document.modified_at = timestamp();
        candidate.snapshot(&document, "restored_from_trash");
        candidate.entries.push(document);
        self.commit(candidate, None)
    }

    /// Renames a category or a tag across entries, trash and stored labels.
    pub fn rename_label(
        &mut self,
        field: LabelField,
        old: &str,
        new: &str,
    ) -> Result<usize, VaultError> {
        self.require_writable()?;
        let new = new.trim();
        if new.is_empty() || new.chars().count() > 100 {
            return Err(VaultError::InvalidLabel);
        }
        if old == new {
            return Ok(0);
        }
        let exists = match field {
            LabelField::Category => {
                self.extra.categories.iter().any(|label| label == new)
                    || self
                        .contents
                        .entries
                        .iter()
                        .chain(&self.contents.trash)
                        .any(|document| document.category == new)
            }
            LabelField::Tag => {
                self.extra.tags.iter().any(|label| label == new)
                    || self
                        .contents
                        .entries
                        .iter()
                        .chain(&self.contents.trash)
                        .any(|document| document.tags.iter().any(|tag| tag == new))
            }
        };
        if exists {
            return Err(VaultError::LabelExists);
        }
        let mut extra = self.extra.clone();
        let list = match field {
            LabelField::Category => &mut extra.categories,
            LabelField::Tag => &mut extra.tags,
        };
        let mut labels: std::collections::BTreeSet<String> = list.iter().cloned().collect();
        labels.remove(old);
        labels.insert(new.to_owned());
        *list = labels.into_iter().collect();
        let mut candidate = self.contents.clone();
        let mut changed = 0usize;
        for index in 0..candidate.entries.len() {
            let before = candidate.entries[index].clone();
            if rename_in_document(&mut candidate.entries[index], field, old, new) {
                candidate.snapshot(&before, "before_label_rename");
                candidate.entries[index].modified_at = timestamp();
                changed += 1;
            }
        }
        for index in 0..candidate.trash.len() {
            let before = candidate.trash[index].clone();
            if rename_in_document(&mut candidate.trash[index], field, old, new) {
                candidate.snapshot(&before, "before_label_rename");
                candidate.trash[index].modified_at = timestamp();
                changed += 1;
            }
        }
        self.commit(candidate, Some(extra))?;
        Ok(changed)
    }

    /// Merges two entries: empty fields of the primary are completed from the
    /// other entry and the other entry is moved to the trash.
    pub fn merge_documents(&mut self, primary_id: &str, other_id: &str) -> Result<(), VaultError> {
        self.require_writable()?;
        if primary_id == other_id {
            return Err(VaultError::InvalidDocument);
        }
        let mut candidate = self.contents.clone();
        candidate
            .entries
            .iter()
            .position(|document| document.id == primary_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let other_index = candidate
            .entries
            .iter()
            .position(|document| document.id == other_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let primary_pos = candidate
            .entries
            .iter()
            .position(|document| document.id == primary_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let before = candidate.entries[primary_pos].clone();
        let other = candidate.entries.remove(other_index);
        let primary_pos = candidate
            .entries
            .iter()
            .position(|document| document.id == primary_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let mut primary = candidate.entries[primary_pos].clone();
        if primary.username.is_empty() {
            primary.username = other.username.clone();
        }
        if primary.kind == Kind::Account {
            if primary.password.is_empty() && !other.password.is_empty() {
                primary.password = other.password.clone();
            }
            if primary.totp.is_none() {
                primary.totp = other.totp.clone();
            }
        }
        if primary.url.is_empty() {
            primary.url = other.url.clone();
        }
        if primary.notes.is_empty() {
            primary.notes = other.notes.clone();
        } else if !other.notes.is_empty() && !primary.notes.contains(&other.notes) {
            primary.notes.push_str("\n\n");
            primary.notes.push_str(&other.notes);
        }
        if (primary.category.trim().is_empty() || primary.category == "Général")
            && !other.category.trim().is_empty()
            && other.category != "Général"
        {
            primary.category = other.category.clone();
        }
        for tag in &other.tags {
            if !primary.tags.contains(tag) && primary.tags.len() < 100 {
                primary.tags.push(tag.clone());
            }
        }
        for attachment in &other.attachments {
            if !primary.attachments.contains(attachment) && primary.attachments.len() < 100 {
                primary.attachments.push(attachment.clone());
            }
        }
        primary.favorite |= other.favorite;
        primary.pinned |= other.pinned;
        let mut custom = primary.custom_fields();
        for field in other.custom_fields() {
            if !custom.iter().any(|(name, _)| *name == field.0) {
                custom.push(field);
            }
        }
        primary.set_custom_fields(&custom);
        primary.modified_at = timestamp();
        if primary.password != before.password {
            primary.password_changed_at = primary.modified_at.clone();
        }
        primary.validate()?;
        candidate.snapshot(&before, "before_update");
        candidate.snapshot(&primary, "updated");
        candidate.entries[primary_pos] = primary;
        let mut trashed = other;
        trashed.deleted_at = Some(timestamp());
        candidate.snapshot(&trashed, "moved_to_trash");
        candidate.trash.push(trashed);
        self.commit(candidate, None)
    }

    /// Removes attachment blobs that no current, trashed or historical entry uses.
    pub fn cleanup_orphan_attachments(&mut self) -> Result<usize, VaultError> {
        self.require_writable()?;
        let referenced = self.contents.referenced_attachments();
        let mut extra = self.extra.clone();
        let before = extra.blobs.len();
        extra.blobs.retain(|id, _| referenced.contains(id));
        let removed = before - extra.blobs.len();
        if removed == 0 {
            return Ok(0);
        }
        self.commit(self.contents.clone(), Some(extra))?;
        Ok(removed)
    }

    pub fn set_history_limit(&mut self, limit: usize) {
        self.history_limit = limit.clamp(10, 100_000);
    }

    pub fn history_limit(&self) -> usize {
        self.history_limit
    }

    pub fn file_changed(&self) -> bool {
        storage::fingerprint_file(&self.file.path).ok().flatten() != Some(self.file.fingerprint)
    }

    /// Reloads the encrypted contents from disk using the in-memory keys.
    pub fn reload(&mut self) -> Result<(), VaultError> {
        let file = VaultFile::read(self.file.path.clone())?;
        let profile = file.envelope["profiles"]
            .get(&self.profile)
            .and_then(Value::as_object)
            .ok_or(VaultError::ProfileNotFound)?;
        self.keys
            .verify_integrity(profile)
            .map_err(|_| VaultError::Crypto)?;
        let contents = Contents {
            entries: self.keys.decrypt(token(profile, "entries")?)?,
            trash: self.keys.decrypt(token(profile, "trash")?)?,
            history: self.keys.decrypt(token(profile, "history")?)?,
        };
        let extra: Extra = match profile.get("extra") {
            Some(value) => self
                .keys
                .decrypt(value.as_str().ok_or(VaultError::Corrupt)?)?,
            None => Extra::default(),
        };
        for labels in [&extra.categories, &extra.tags] {
            if labels.len() > 1000
                || labels
                    .iter()
                    .any(|label| label.trim().is_empty() || label.chars().count() > 100)
            {
                return Err(VaultError::Corrupt);
            }
        }
        contents.validate(&extra)?;
        self.file = file;
        self.contents = contents;
        self.extra = extra;
        Ok(())
    }

    pub fn is_temporary_read_only(&self) -> bool {
        self.temporary_read_only
    }

    /// Toggles a temporary read-only state from the interface.
    pub fn toggle_temporary_read_only(&mut self) -> Result<bool, VaultError> {
        if self.read_only {
            if !self.temporary_read_only {
                return Err(VaultError::ReadOnly);
            }
            if self.file_changed() {
                return Err(VaultError::Conflict);
            }
            self.read_only = false;
            self.temporary_read_only = false;
            Ok(false)
        } else {
            self.read_only = true;
            self.temporary_read_only = true;
            Ok(true)
        }
    }

    /// Writes a new encrypted vault copy protected by a distinct password.
    pub fn export_copy(
        &self,
        destination: &Path,
        profile: &str,
        password: &str,
    ) -> Result<(), VaultError> {
        let profile = profile.trim();
        if profile.is_empty() || password.chars().count() < 8 {
            return Err(VaultError::InvalidCredentials);
        }
        if destination.exists() {
            return Err(VaultError::Conflict);
        }
        let now = timestamp();
        let (_, record) = new_profile(password, &now, &now, &self.contents, &self.extra)?;
        let envelope = json!({
            "version": CURRENT_VERSION,
            "created_at": now,
            "updated_at": now,
            "profiles": { (profile): record },
        });
        let raw = serde_json::to_vec_pretty(&envelope).map_err(|_| VaultError::Corrupt)?;
        storage::atomic_write(destination, &raw, None)?;
        Ok(())
    }

    fn extra_without_orphans(&self, contents: &Contents) -> Extra {
        let referenced = contents.referenced_attachments();
        let mut extra = self.extra.clone();
        extra.blobs.retain(|id, _| referenced.contains(id));
        extra
    }

    pub fn permanently_delete(&mut self, id: &str) -> Result<(), VaultError> {
        self.require_writable()?;
        let mut candidate = self.contents.clone();
        let index = candidate
            .trash
            .iter()
            .position(|item| item.id == id)
            .ok_or(VaultError::DocumentNotFound)?;
        candidate.trash.remove(index);
        candidate.purge_history_without_entries();
        let extra = self.extra_without_orphans(&candidate);
        self.commit(candidate, Some(extra))
    }

    pub fn empty_trash(&mut self) -> Result<(), VaultError> {
        self.require_writable()?;
        let mut candidate = self.contents.clone();
        candidate.trash.clear();
        candidate.purge_history_without_entries();
        let extra = self.extra_without_orphans(&candidate);
        self.commit(candidate, Some(extra))
    }

    /// Removes trashed entries that stayed longer than `days`.
    pub fn purge_trash(&mut self, days: u64) -> Result<usize, VaultError> {
        if self.read_only || self.contents.trash.is_empty() {
            return Ok(0);
        }
        let now = Utc::now();
        let mut candidate = self.contents.clone();
        let before = candidate.trash.len();
        candidate.trash.retain(|document| {
            let Some(deleted_at) = document.deleted_at.as_deref() else {
                return true;
            };
            match chrono::DateTime::parse_from_rfc3339(deleted_at) {
                Ok(date) => (now - date.with_timezone(&Utc)).num_days() < days as i64,
                Err(_) => true,
            }
        });
        let removed = before - candidate.trash.len();
        if removed > 0 {
            candidate.purge_history_without_entries();
            let extra = self.extra_without_orphans(&candidate);
            self.commit(candidate, Some(extra))?;
        }
        Ok(removed)
    }

    pub fn restore_revision(&mut self, revision_id: &str) -> Result<(), VaultError> {
        let revision = self
            .contents
            .history
            .iter()
            .find(|item| item.id == revision_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let mut candidate = self.contents.clone();
        let index = candidate
            .entries
            .iter()
            .position(|entry| entry.id == revision.entry_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let before = candidate.entries[index].clone();
        candidate.snapshot(&before, "before_history_restore");
        let mut restored = revision.entry.clone();
        restored.modified_at = timestamp();
        restored.deleted_at = None;
        candidate.entries[index] = restored;
        self.commit(candidate, None)
    }

    pub fn add_attachment(&mut self, document_id: &str, source: &Path) -> Result<(), VaultError> {
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        let mut candidate = self.contents.clone();
        let index = candidate
            .entries
            .iter()
            .position(|item| item.id == document_id)
            .ok_or(VaultError::DocumentNotFound)?;
        let name = source
            .file_name()
            .and_then(|value| value.to_str())
            .filter(|value| value.chars().count() <= 255)
            .ok_or(VaultError::InvalidAttachment)?;
        let file = File::open(source)?;
        if !file.metadata()?.is_file() {
            return Err(VaultError::InvalidAttachment);
        }
        let mut bytes = Zeroizing::new(Vec::new());
        file.take(MAX_ATTACHMENT as u64 + 1)
            .read_to_end(&mut bytes)?;
        let used: usize = self.extra.blobs.values().map(|item| item.size).sum();
        if bytes.len() > MAX_ATTACHMENT || used + bytes.len() > MAX_BLOBS {
            return Err(VaultError::InvalidAttachment);
        }
        let mut document = candidate.entries[index].clone();
        candidate.snapshot(&document, "before_update");
        let mut extra = self.extra.clone();
        let id = new_id();
        extra.blobs.insert(
            id.clone(),
            Attachment {
                name: name.into(),
                size: bytes.len(),
                data: STANDARD.encode(&bytes),
            },
        );
        document.attachments.push(id);
        document.modified_at = timestamp();
        document.validate()?;
        candidate.snapshot(&document, "updated");
        candidate.entries[index] = document;
        self.commit(candidate, Some(extra))
    }

    pub fn remove_attachment(
        &mut self,
        document_id: &str,
        attachment_index: usize,
    ) -> Result<(), VaultError> {
        let mut document = self
            .entries()
            .iter()
            .find(|item| item.id == document_id)
            .cloned()
            .ok_or(VaultError::DocumentNotFound)?;
        if attachment_index >= document.attachments.len() {
            return Err(VaultError::InvalidAttachment);
        }
        document.attachments.remove(attachment_index);
        self.save_document(document)
    }

    pub fn backup(&self, destination: &Path) -> Result<(), VaultError> {
        let raw =
            storage::read_limited(&self.file.path, MAX_VAULT_BYTES)?.ok_or(VaultError::Missing)?;
        if storage::fingerprint(&raw) != self.file.fingerprint {
            return Err(VaultError::Conflict);
        }
        storage::atomic_write(destination, &raw, None)?;
        Ok(())
    }

    pub fn backup_directory(&self) -> PathBuf {
        self.file
            .path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("kitten-backups")
    }

    /// Creates a timestamped encrypted copy in `kitten-backups`.
    pub fn create_backup(&self, label: &str) -> Result<Option<PathBuf>, VaultError> {
        if self.read_only {
            return Ok(None);
        }
        let directory = self.backup_directory();
        ensure_backup_directory(&directory)?;
        let destination = directory.join(format!(
            "vault_{}_{}_{}.pmvault",
            sanitize_label(label),
            Utc::now().format("%Y%m%d_%H%M%S_%6f"),
            &new_id()[..8]
        ));
        self.backup(&destination)?;
        Ok(Some(destination))
    }

    /// Writes a fresh encrypted backup into any chosen folder (USB drive, network share, sync folder).
    pub fn create_backup_in(&self, directory: &Path, label: &str) -> Result<PathBuf, VaultError> {
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        std::fs::create_dir_all(directory)?;
        let destination = directory.join(format!(
            "vault_{}_{}_{}.pmvault",
            sanitize_label(label),
            Utc::now().format("%Y%m%d_%H%M%S_%6f"),
            &new_id()[..8]
        ));
        self.backup(&destination)?;
        Ok(destination)
    }

    pub fn list_backups(&self) -> Vec<BackupInfo> {
        let directory = self.backup_directory();
        let Ok(entries) = std::fs::read_dir(&directory) else {
            return Vec::new();
        };
        let mut backups: Vec<BackupInfo> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?.to_owned();
                if !name.ends_with(".pmvault") || name.starts_with('.') {
                    return None;
                }
                let metadata = entry.metadata().ok()?;
                let modified = metadata
                    .modified()
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |duration| duration.as_micros() as i64);
                let (valid, version, profiles) = match VaultFile::read(&path) {
                    Ok(file) => (
                        true,
                        Some(file.version()),
                        file.profiles().map(str::to_owned).collect(),
                    ),
                    Err(_) => {
                        let parsed = storage::read_limited(&path, MAX_VAULT_BYTES)
                            .ok()
                            .flatten()
                            .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
                        let version = parsed.as_ref().and_then(|value| value["version"].as_u64());
                        let profiles = parsed
                            .as_ref()
                            .and_then(|value| value["profiles"].as_object())
                            .map(|map| map.keys().cloned().collect())
                            .unwrap_or_default();
                        (false, version, profiles)
                    }
                };
                Some(BackupInfo {
                    label: backup_label(&name),
                    timestamp: backup_timestamp(&name).unwrap_or(modified),
                    size: metadata.len(),
                    name,
                    path,
                    valid,
                    version,
                    profiles,
                })
            })
            .collect();
        backups.sort_by(|left, right| {
            right
                .timestamp
                .cmp(&left.timestamp)
                .then_with(|| right.name.cmp(&left.name))
        });
        backups
    }

    /// Keeps the newest `retention` regular backups and always the latest
    /// safety copy made before a restoration.
    pub fn cleanup_backups(&self, retention: usize) -> Result<(), VaultError> {
        self.cleanup_backups_with_days(retention, 0)
    }

    /// Keeps the newest `retention` regular backups; when `days` is above 0,
    /// also removes regular backups older than that many days. Deleted names
    /// are logged in `deleted-backups.log` inside the backup folder.
    pub fn cleanup_backups_with_days(&self, retention: usize, days: u64) -> Result<(), VaultError> {
        if self.read_only {
            return Ok(());
        }
        if !(1..=100).contains(&retention) || days > 3650 {
            return Err(VaultError::InvalidRetention);
        }
        let directory = self.backup_directory();
        check_backup_marker(&directory)?;
        let backups = self.list_backups();
        let safety = backups
            .iter()
            .find(|backup| backup.name.starts_with("vault_before_restore_"))
            .map(|backup| backup.path.clone());
        let regular: Vec<&BackupInfo> = backups
            .iter()
            .filter(|backup| Some(&backup.path) != safety.as_ref())
            .collect();
        let cutoff = if days > 0 {
            Utc::now().timestamp_micros() - (days as i64) * 86_400_000_000
        } else {
            i64::MIN
        };
        let _lock = storage::lock(&self.file.path)?;
        let mut deleted = Vec::new();
        for (index, backup) in regular.iter().enumerate() {
            let old = days > 0 && backup.timestamp < cutoff;
            let excess = index >= retention;
            if old || excess {
                secure_remove(&backup.path)?;
                deleted.push((backup.name.clone(), if old { "jours" } else { "nombre" }));
            }
        }
        if !deleted.is_empty() {
            use std::io::Write;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(directory.join("deleted-backups.log"))
            {
                for (name, reason) in deleted {
                    let _ = writeln!(
                        log,
                        "{}\t{}\t{}",
                        Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
                        name,
                        reason
                    );
                }
            }
        }
        Ok(())
    }

    /// Restores an encrypted backup after validation. A safety copy is created
    /// first and the vault becomes read-only: reopen it with the backup password.
    pub fn restore_backup(&mut self, source: &Path) -> Result<(), VaultError> {
        self.restore_backup_as(source, None)
    }

    /// Restores a backup and checks that the chosen profile exists in it.
    pub fn restore_backup_as(
        &mut self,
        source: &Path,
        profile: Option<&str>,
    ) -> Result<(), VaultError> {
        self.require_writable()?;
        let source = source
            .canonicalize()
            .map_err(|_| VaultError::InvalidBackup)?;
        if source == self.file.path {
            return Err(VaultError::InvalidBackup);
        }
        let raw = storage::read_limited(&source, MAX_VAULT_BYTES)
            .map_err(|_| VaultError::InvalidBackup)?
            .ok_or(VaultError::InvalidBackup)?;
        let candidate =
            serde_json::from_slice::<Value>(&raw).map_err(|_| VaultError::InvalidBackup)?;
        let version = candidate["version"]
            .as_u64()
            .ok_or(VaultError::InvalidBackup)?;
        let profiles = candidate["profiles"]
            .as_object()
            .ok_or(VaultError::InvalidBackup)?;
        if version != CURRENT_VERSION || profiles.is_empty() {
            return Err(VaultError::InvalidBackup);
        }
        if let Some(profile) = profile.filter(|name| !name.trim().is_empty())
            && !profiles.contains_key(profile)
        {
            return Err(VaultError::ProfileNotFound);
        }
        VaultFile::read(&source).map_err(|_| VaultError::InvalidBackup)?;
        self.create_backup("before_restore")?;
        storage::atomic_write(&self.file.path, &raw, Some(self.file.fingerprint))?;
        self.read_only = true;
        Ok(())
    }

    /// Compares current documents with the backup's chosen profile (titles and
    /// field changes only, never secret values). Requires the backup profile to
    /// use the same key as the open vault (same master password).
    pub fn compare_backup(
        &self,
        source: &Path,
        profile: Option<&str>,
    ) -> Result<BackupComparison, VaultError> {
        let file = VaultFile::read(source).map_err(|_| VaultError::InvalidBackup)?;
        if file.version() != CURRENT_VERSION {
            return Err(VaultError::InvalidBackup);
        }
        let name = profile
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&self.profile);
        let record = file.envelope["profiles"]
            .get(name)
            .and_then(Value::as_object)
            .ok_or(VaultError::InvalidBackup)?;
        self.keys
            .verify_integrity(record)
            .map_err(|_| VaultError::InvalidBackup)?;
        let backup: Vec<Document> = self
            .keys
            .decrypt(token(record, "entries")?)
            .map_err(|_| VaultError::InvalidBackup)?;
        let mut comparison = BackupComparison::default();
        for current in &self.contents.entries {
            match backup.iter().find(|item| item.id == current.id) {
                None => comparison.removed.push(current.site.clone()),
                Some(future) => {
                    if changed_fields(current, future).is_empty() {
                        comparison.unchanged += 1;
                    } else {
                        comparison.changed.push(future.site.clone());
                    }
                }
            }
        }
        for future in &backup {
            if !self
                .contents
                .entries
                .iter()
                .any(|item| item.id == future.id)
            {
                comparison.added.push(future.site.clone());
            }
        }
        Ok(comparison)
    }

    /// Copies a backup to a temporary folder and tests a restoration without
    /// touching the current vault. The profile password must pass the password
    /// verifier, profile integrity check and full decryption and validation.
    pub fn test_backup_restore(
        &self,
        source: &Path,
        profile: &str,
        password: &str,
    ) -> Result<(), VaultError> {
        let raw = storage::read_limited(source, MAX_VAULT_BYTES)
            .map_err(|_| VaultError::InvalidBackup)?
            .ok_or(VaultError::InvalidBackup)?;
        let directory = tempfile::tempdir().map_err(|_| VaultError::InvalidBackup)?;
        let staged = directory.path().join("restore-test.pmvault");
        std::fs::write(&staged, raw)?;
        let file = VaultFile::read(&staged).map_err(|_| VaultError::InvalidBackup)?;
        if file.version() != CURRENT_VERSION {
            return Err(VaultError::InvalidBackup);
        }
        file.unlock(profile, password, true)?;
        Ok(())
    }

    /// Copies backups to a chosen folder (USB, network share or sync folder).
    /// Existing files are never overwritten; identical files are skipped.
    pub fn export_backups_to(&self, directory: &Path) -> Result<(usize, usize), VaultError> {
        std::fs::create_dir_all(directory)?;
        let backups = self.list_backups();
        let mut copied = 0usize;
        let mut skipped = 0usize;
        for backup in backups {
            let destination = directory.join(&backup.name);
            if destination.exists() {
                skipped += 1;
                continue;
            }
            if std::fs::copy(&backup.path, &destination).is_ok() {
                copied += 1;
            } else {
                skipped += 1;
            }
        }
        Ok((copied, skipped))
    }

    /// Creates a new encrypted copy in a sync folder (OneDrive, Nextcloud…)
    /// with a unique name, then copies backups without overwriting.
    pub fn sync_to_folder(&self, directory: &Path) -> Result<(usize, usize), VaultError> {
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        self.create_backup_in(directory, "sync")?;
        let (copied, skipped) = self.export_backups_to(directory)?;
        Ok((copied + 1, skipped))
    }

    pub fn import_accounts(
        &mut self,
        documents: impl IntoIterator<Item = Document>,
    ) -> Result<usize, VaultError> {
        if self.read_only {
            return Err(VaultError::ReadOnly);
        }
        let mut candidate = self.contents.clone();
        let mut existing = crate::csv_import::DuplicateAccounts::new(&candidate.entries);
        let mut added = 0;
        for document in documents {
            if document.kind != Kind::Account || !document.attachments.is_empty() {
                return Err(VaultError::InvalidCsv);
            }
            document.validate()?;
            if existing.insert(&document) {
                candidate.snapshot(&document, "csv_import");
                candidate.entries.push(document);
                added += 1;
            }
        }
        if added > 0 {
            self.backup_before("csv")?;
            self.commit(candidate, None)?;
        }
        Ok(added)
    }

    fn commit(&mut self, mut candidate: Contents, extra: Option<Extra>) -> Result<(), VaultError> {
        self.require_writable()?;
        if self.history_limit > 0 && candidate.history.len() > self.history_limit {
            let excess = candidate.history.len() - self.history_limit;
            candidate.history.drain(..excess);
        }
        let metadata = extra.as_ref().unwrap_or(&self.extra);
        candidate.validate(metadata)?;
        let mut envelope = self.file.envelope.clone();
        let now = timestamp();
        let record = envelope["profiles"][&self.profile]
            .as_object_mut()
            .ok_or(VaultError::Corrupt)?;
        write_profile(record, &self.keys, &candidate, metadata, &now)?;
        self.commit_envelope(envelope, &now)?;
        self.contents = candidate;
        if let Some(metadata) = extra {
            self.extra = metadata;
        }
        Ok(())
    }

    fn require_writable(&self) -> Result<(), VaultError> {
        if self.read_only {
            Err(VaultError::ReadOnly)
        } else {
            Ok(())
        }
    }

    fn commit_envelope(&mut self, mut envelope: Value, now: &str) -> Result<(), VaultError> {
        envelope["updated_at"] = json!(now);
        let raw = serde_json::to_vec_pretty(&envelope).map_err(|_| VaultError::Corrupt)?;
        let fingerprint =
            storage::atomic_write(&self.file.path, &raw, Some(self.file.fingerprint))?;
        self.file.envelope = envelope;
        self.file.fingerprint = fingerprint;
        Ok(())
    }

    fn backup_before(&self, label: &str) -> Result<(), VaultError> {
        self.create_backup(label).map(|_| ())
    }
}

fn rename_in_document(document: &mut Document, field: LabelField, old: &str, new: &str) -> bool {
    match field {
        LabelField::Category if document.category == old => {
            document.category = new.to_owned();
            true
        }
        LabelField::Tag if document.tags.iter().any(|tag| tag == old) => {
            let mut seen = HashSet::new();
            document.tags = document
                .tags
                .iter()
                .map(|tag| {
                    if tag == old {
                        new.to_owned()
                    } else {
                        tag.clone()
                    }
                })
                .filter(|tag| seen.insert(tag.clone()))
                .collect();
            true
        }
        _ => false,
    }
}

/// Sentinel file protecting the backup folder from foreign directories.
fn ensure_backup_directory(directory: &Path) -> Result<(), VaultError> {
    std::fs::create_dir_all(directory)?;
    let marker = directory.join(".kitten-backups");
    if !marker.is_file() {
        std::fs::write(&marker, "kitten-vault-backups-v1\n")?;
    }
    Ok(())
}

fn check_backup_marker(directory: &Path) -> Result<(), VaultError> {
    if !directory.exists() {
        return Ok(());
    }
    let marker = directory.join(".kitten-backups");
    let valid = std::fs::read_to_string(&marker)
        .is_ok_and(|text| text.starts_with("kitten-vault-backups-v1"));
    let non_empty = std::fs::read_dir(directory)
        .map(|mut entries| entries.next().is_some())
        .unwrap_or(false);
    if !valid && non_empty {
        return Err(VaultError::InvalidBackup);
    }
    Ok(())
}

/// Overwrites a file with zeros before removing it.
fn secure_remove(path: &Path) -> Result<(), VaultError> {
    use std::io::{Seek, SeekFrom, Write};
    let mut file = match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    let length = file.metadata()?.len();
    let zeros = [0u8; 65_536];
    let mut remaining = length;
    file.seek(SeekFrom::Start(0))?;
    while remaining > 0 {
        let chunk = remaining.min(zeros.len() as u64) as usize;
        file.write_all(&zeros[..chunk])?;
        remaining -= chunk as u64;
    }
    let _ = file.sync_all();
    drop(file);
    std::fs::remove_file(path)?;
    Ok(())
}

/// Age in whole days since an RFC 3339 timestamp.
pub fn password_age_days(date_string: &str) -> Option<i64> {
    if date_string.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(date_string)
        .ok()
        .map(|date| (Utc::now() - date.with_timezone(&Utc)).num_days().max(0))
}

/// Names of fields that differ between two versions, without any value.
pub fn changed_fields(before: &Document, after: &Document) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.site != after.site {
        changed.push("Titre");
    }
    if before.username != after.username {
        changed.push("Identifiant");
    }
    if before.url != after.url {
        changed.push("Adresse web");
    }
    if before.password != after.password {
        changed.push("Mot de passe");
    }
    if before.notes != after.notes {
        changed.push("Notes");
    }
    if before.category != after.category {
        changed.push("Catégorie");
    }
    if before.tags != after.tags {
        changed.push("Étiquettes");
    }
    let totp_changed = match (&before.totp, &after.totp) {
        (None, None) => false,
        (Some(left), Some(right)) => {
            left.secret != right.secret
                || left.algorithm != right.algorithm
                || left.digits != right.digits
                || left.period != right.period
                || left.label != right.label
        }
        _ => true,
    };
    if totp_changed {
        changed.push("Configuration TOTP");
    }
    if before.attachments != after.attachments {
        changed.push("Pièces jointes");
    }
    if before.favorite != after.favorite {
        changed.push("Favori");
    }
    if before.pinned != after.pinned {
        changed.push("Épinglé");
    }
    if before.kind != after.kind {
        changed.push("Type");
    }
    if before.custom_fields() != after.custom_fields() {
        changed.push("Champs personnalisés");
    }
    changed
}

fn sanitize_label(label: &str) -> String {
    let safe: String = label
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .collect();
    if safe.is_empty() {
        "manual".into()
    } else {
        safe
    }
}

/// Reads `vault_{label}_{YYYYmmdd_HHMMSS_ffffff}_{id}.pmvault`.
fn backup_label(name: &str) -> String {
    let parts: Vec<&str> = name.trim_end_matches(".pmvault").split('_').collect();
    for index in 1..parts.len().saturating_sub(3) {
        if is_digits(parts[index], 8)
            && is_digits(parts[index + 1], 6)
            && is_digits(parts[index + 2], 6)
        {
            return parts[1..index].join("_");
        }
    }
    "manual".into()
}

fn backup_timestamp(name: &str) -> Option<i64> {
    let parts: Vec<&str> = name.trim_end_matches(".pmvault").split('_').collect();
    for index in 1..parts.len().saturating_sub(3) {
        if is_digits(parts[index], 8)
            && is_digits(parts[index + 1], 6)
            && is_digits(parts[index + 2], 6)
        {
            let text = format!("{}_{}_{}", parts[index], parts[index + 1], parts[index + 2]);
            if let Ok(date) = chrono::NaiveDateTime::parse_from_str(&text, "%Y%m%d_%H%M%S_%6f") {
                return Some(date.and_utc().timestamp_micros());
            }
        }
    }
    None
}

fn is_digits(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn new_profile(
    password: &str,
    created: &str,
    now: &str,
    contents: &Contents,
    extra: &Extra,
) -> Result<(Keys, Map<String, Value>), VaultError> {
    let salt = crypto::random::<16>()?;
    let keys = Keys::derive(password, &salt)?;
    let mut record = Map::from_iter([
        ("salt".into(), json!(crypto::encode(&salt))),
        ("verifier".into(), json!(keys.create_verifier()?)),
        ("created_at".into(), json!(created)),
    ]);
    write_profile(&mut record, &keys, contents, extra, now)?;
    Ok((keys, record))
}

fn write_profile(
    record: &mut Map<String, Value>,
    keys: &Keys,
    content: &Contents,
    extra: &Extra,
    now: &str,
) -> Result<(), VaultError> {
    record.insert("entries".into(), keys.encrypt(&content.entries)?);
    record.insert("trash".into(), keys.encrypt(&content.trash)?);
    record.insert("history".into(), keys.encrypt(&content.history)?);
    record.insert("extra".into(), keys.encrypt(extra)?);
    record.insert("updated_at".into(), json!(now));
    keys.sign_profile(record)
}

pub fn migrate_v7(
    source: VaultFile,
    destination: &Path,
    passwords: &BTreeMap<String, Zeroizing<String>>,
) -> Result<(), VaultError> {
    if source.version != 7 {
        return Err(VaultError::Unsupported);
    }
    if destination.exists() {
        return Err(VaultError::Conflict);
    }
    if source.profiles().count() != passwords.len() {
        return Err(VaultError::MissingCredentials);
    }
    let mut envelope = source.envelope.clone();
    for name in source.profiles() {
        let password = passwords.get(name).ok_or(VaultError::MissingCredentials)?;
        let (keys, _, extra) = source.authenticate(name, password)?;
        let record = envelope["profiles"][name]
            .as_object_mut()
            .ok_or(VaultError::Corrupt)?;
        record.insert("extra".into(), keys.encrypt(&extra)?);
        keys.sign_profile(record)?;
        keys.verify_integrity(record)?;
        let _: Extra = keys.decrypt(token(record, "extra")?)?;
    }
    envelope["version"] = json!(CURRENT_VERSION);
    if storage::fingerprint_file(&source.path)? != Some(source.fingerprint) {
        return Err(VaultError::Conflict);
    }
    let raw = serde_json::to_vec_pretty(&envelope).map_err(|_| VaultError::Corrupt)?;
    storage::atomic_write(destination, &raw, None)?;
    Ok(())
}
