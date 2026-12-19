use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
};

use ring::digest::{SHA256, digest};
use unicode_casefold::UnicodeCaseFold;
use zeroize::Zeroizing;

use crate::tools::{normalize_label, similar_text, url_host};
use crate::{Document, Kind, VaultError};

pub const CSV_FIELDS: [&str; 6] = [
    "Titre",
    "Identifiant",
    "Mot de passe",
    "Adresse web",
    "Notes",
    "Catégorie",
];
const MAX_BYTES: usize = 5 * 1024 * 1024;
const MAX_ROWS: usize = 10_000;
const MAX_NEAR_CANDIDATES: usize = 1024;
const MAX_NEAR_SITE_CHARS: usize = 256;

pub struct CsvImport {
    headers: Vec<String>,
    rows: Vec<Zeroizing<Vec<String>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvStatus {
    Ready,
    Duplicate,
    Similar,
    MissingTitle,
}

impl CsvStatus {
    /// Near-duplicates are flagged before import but stay importable.
    pub fn importable(self) -> bool {
        matches!(self, CsvStatus::Ready | CsvStatus::Similar)
    }
}

pub struct CsvPreview {
    pub document: Document,
    pub status: CsvStatus,
}

struct DuplicateKey(Zeroizing<String>, Zeroizing<String>, Zeroizing<String>);

impl PartialEq for DuplicateKey {
    fn eq(&self, other: &Self) -> bool {
        *self.0 == *other.0 && *self.1 == *other.1 && *self.2 == *other.2
    }
}
impl Eq for DuplicateKey {}
impl std::hash::Hash for DuplicateKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.as_str().hash(state);
        self.1.as_str().hash(state);
        self.2.as_str().hash(state);
    }
}

pub(crate) struct DuplicateAccounts(HashSet<DuplicateKey>);

impl DuplicateAccounts {
    pub(crate) fn new(entries: &[Document]) -> Self {
        let mut keys = Self(HashSet::new());
        for document in entries
            .iter()
            .filter(|document| document.kind == Kind::Account)
        {
            keys.insert(document);
        }
        keys
    }

    pub(crate) fn insert(&mut self, document: &Document) -> bool {
        self.0.insert(DuplicateKey(
            Zeroizing::new(document.site.trim().case_fold().collect()),
            Zeroizing::new(document.username.trim().to_owned()),
            Zeroizing::new(document.url.trim().to_owned()),
        ))
    }
}

struct SimilarityKey {
    site: String,
    username: String,
    host: String,
    password: Vec<u8>,
}

impl SimilarityKey {
    fn from_document(document: &Document) -> Self {
        Self {
            site: normalize_label(&document.site),
            username: document.username.trim().to_lowercase(),
            host: url_host(&document.url),
            password: if document.password.is_empty() {
                Vec::new()
            } else {
                digest(&SHA256, document.password.as_bytes())
                    .as_ref()
                    .to_vec()
            },
        }
    }
}

fn unique_bigrams(chars: &[char]) -> Vec<[char; 2]> {
    let mut bigrams: Vec<[char; 2]> = chars.windows(2).map(|pair| [pair[0], pair[1]]).collect();
    bigrams.sort_unstable();
    bigrams.dedup();
    bigrams
}

/// Indexes existing and previewed accounts so near-duplicate detection stays
/// proportional to the input instead of comparing every row with every other row.
struct SimilarityIndex {
    sites: Vec<String>,
    user_sites: HashMap<String, HashSet<String>>,
    user_hosts: HashMap<String, HashSet<String>>,
    user_bigrams: HashMap<String, HashMap<[char; 2], Vec<usize>>>,
    password_sites: HashMap<Vec<u8>, HashSet<String>>,
    password_bigrams: HashMap<Vec<u8>, HashMap<[char; 2], Vec<usize>>>,
}

impl SimilarityIndex {
    fn from_entries(entries: &[Document]) -> Self {
        let mut index = Self {
            sites: Vec::new(),
            user_sites: HashMap::new(),
            user_hosts: HashMap::new(),
            user_bigrams: HashMap::new(),
            password_sites: HashMap::new(),
            password_bigrams: HashMap::new(),
        };
        for document in entries
            .iter()
            .filter(|document| document.kind == Kind::Account)
        {
            index.add(SimilarityKey::from_document(document));
        }
        index
    }

    fn is_similar(&self, key: &SimilarityKey) -> bool {
        let has_site = !key.site.is_empty();
        let has_user = !key.username.is_empty();
        let has_password = !key.password.is_empty();
        if has_site
            && has_user
            && self
                .user_sites
                .get(&key.username)
                .is_some_and(|sites| sites.contains(&key.site))
        {
            return true;
        }
        if has_user
            && !key.host.is_empty()
            && self
                .user_hosts
                .get(&key.username)
                .is_some_and(|hosts| hosts.contains(&key.host))
        {
            return true;
        }
        if has_site
            && has_password
            && self
                .password_sites
                .get(&key.password)
                .is_some_and(|sites| sites.contains(&key.site))
        {
            return true;
        }
        if !has_site {
            return false;
        }
        let site_chars: Vec<char> = key.site.chars().collect();
        if !(4..=MAX_NEAR_SITE_CHARS).contains(&site_chars.len()) {
            return false;
        }
        let bigrams = unique_bigrams(&site_chars);
        let mut checked = HashSet::new();
        let mut budget = MAX_NEAR_CANDIDATES;
        if has_user && let Some(index) = self.user_bigrams.get(&key.username) {
            for bigram in &bigrams {
                let Some(candidates) = index.get(bigram) else {
                    continue;
                };
                for &candidate in candidates {
                    if !checked.insert(candidate) {
                        continue;
                    }
                    if budget == 0 {
                        return false;
                    }
                    budget -= 1;
                    if similar_text(&key.site, &self.sites[candidate]) {
                        return true;
                    }
                }
            }
        }
        if has_password && let Some(index) = self.password_bigrams.get(&key.password) {
            for bigram in &bigrams {
                let Some(candidates) = index.get(bigram) else {
                    continue;
                };
                for &candidate in candidates {
                    if !checked.insert(candidate) {
                        continue;
                    }
                    if budget == 0 {
                        return false;
                    }
                    budget -= 1;
                    if similar_text(&key.site, &self.sites[candidate]) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn add(&mut self, key: SimilarityKey) {
        let position = self.sites.len();
        if !key.username.is_empty() {
            if !key.site.is_empty() {
                self.user_sites
                    .entry(key.username.clone())
                    .or_default()
                    .insert(key.site.clone());
            }
            if !key.host.is_empty() {
                self.user_hosts
                    .entry(key.username.clone())
                    .or_default()
                    .insert(key.host.clone());
            }
        }
        if !key.password.is_empty() && !key.site.is_empty() {
            self.password_sites
                .entry(key.password.clone())
                .or_default()
                .insert(key.site.clone());
        }
        let site_chars: Vec<char> = key.site.chars().collect();
        if (4..=MAX_NEAR_SITE_CHARS).contains(&site_chars.len()) {
            for bigram in unique_bigrams(&site_chars) {
                if !key.username.is_empty() {
                    self.user_bigrams
                        .entry(key.username.clone())
                        .or_default()
                        .entry(bigram)
                        .or_default()
                        .push(position);
                }
                if !key.password.is_empty() {
                    self.password_bigrams
                        .entry(key.password.clone())
                        .or_default()
                        .entry(bigram)
                        .or_default()
                        .push(position);
                }
            }
        }
        self.sites.push(key.site);
    }
}

impl CsvImport {
    pub fn read(path: &Path) -> Result<Self, VaultError> {
        let file = File::open(path)?;
        let mut raw = Zeroizing::new(Vec::new());
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut raw)?;
        if raw.len() > MAX_BYTES || raw.contains(&0) {
            return Err(VaultError::InvalidCsv);
        }
        let text = Zeroizing::new(match std::str::from_utf8(&raw) {
            Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
            Err(_) => encoding_rs::WINDOWS_1252.decode(&raw).0.into_owned(),
        });
        let delimiter = (*b",;\t")
            .into_iter()
            .max_by_key(|delimiter| {
                let mut reader = csv::ReaderBuilder::new()
                    .delimiter(*delimiter)
                    .from_reader(text.as_bytes());
                reader.headers().map_or((0, false, false), |headers| {
                    let recognized = headers
                        .iter()
                        .filter(|header| field_index(header).is_some())
                        .count();
                    (recognized, headers.len() > 1, *delimiter == b',')
                })
            })
            .unwrap_or(b',');
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .from_reader(text.as_bytes());
        let headers: Vec<_> = reader
            .headers()
            .map_err(|_| VaultError::InvalidCsv)?
            .iter()
            .map(str::to_owned)
            .collect();
        if headers.is_empty()
            || headers.len() > 100
            || headers.iter().collect::<HashSet<_>>().len() != headers.len()
        {
            return Err(VaultError::InvalidCsv);
        }
        let mut rows = Vec::new();
        for row in reader.records() {
            if rows.len() == MAX_ROWS {
                return Err(VaultError::InvalidCsv);
            }
            let row = row.map_err(|_| VaultError::InvalidCsv)?;
            rows.push(Zeroizing::new(row.iter().map(str::to_owned).collect()));
        }
        Ok(Self { headers, rows })
    }

    pub fn headers(&self) -> &[String] {
        &self.headers
    }

    pub fn default_mapping(&self) -> [Option<usize>; 6] {
        let mut mapping = [None; 6];
        for (index, header) in self.headers.iter().enumerate() {
            if let Some(field) = field_index(header) {
                mapping[field].get_or_insert(index);
            }
        }
        mapping
    }

    pub fn preview(
        &self,
        mapping: &[Option<usize>; 6],
        entries: &[Document],
    ) -> Result<Vec<CsvPreview>, VaultError> {
        let indices: Vec<_> = mapping.iter().flatten().collect();
        if mapping[0].is_none()
            || indices.iter().any(|&&index| index >= self.headers.len())
            || indices.iter().collect::<HashSet<_>>().len() != indices.len()
        {
            return Err(VaultError::InvalidCsv);
        }
        let mut known = DuplicateAccounts::new(entries);
        let mut similar = SimilarityIndex::from_entries(entries);
        Ok(self
            .rows
            .iter()
            .map(|row| {
                let column = |field: usize| mapping[field].map_or("", |index| row[index].as_str());
                let mut document = Document::new(Kind::Account);
                document.site = column(0).trim().to_owned();
                document.username = column(1).to_owned();
                document.password = column(2).to_owned();
                document.url = column(3).to_owned();
                document.notes = column(4).to_owned();
                if !column(5).is_empty() {
                    document.category = column(5).to_owned();
                }
                let mut key = None;
                let status = if document.site.is_empty() {
                    CsvStatus::MissingTitle
                } else if known.insert(&document) {
                    let candidate = SimilarityKey::from_document(&document);
                    let status = if similar.is_similar(&candidate) {
                        CsvStatus::Similar
                    } else {
                        CsvStatus::Ready
                    };
                    key = Some(candidate);
                    status
                } else {
                    CsvStatus::Duplicate
                };
                if let Some(key) = key {
                    similar.add(key);
                }
                CsvPreview { document, status }
            })
            .collect())
    }
}

fn field_index(name: &str) -> Option<usize> {
    match name.trim().to_lowercase().as_str() {
        "site" | "name" | "title" | "nom" | "titre" => Some(0),
        "username" | "login" | "identifiant" => Some(1),
        "password" | "mot de passe" => Some(2),
        "url" | "website" | "adresse web" => Some(3),
        "notes" | "note" => Some(4),
        "category" | "catégorie" => Some(5),
        _ => None,
    }
}
