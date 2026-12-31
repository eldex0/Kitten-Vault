//! Security dashboard metrics and local trend history (`kitten-trends.json`).
//! Only aggregate counters are stored, never document names or secrets.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Document, Kind, password_age_days};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecurityMetrics {
    pub accounts: u32,
    pub empty: u32,
    pub weak: u32,
    pub reused: u32,
    pub old: u32,
    pub breached: u32,
    pub score: u8,
}

impl SecurityMetrics {
    pub fn compute(documents: &[Document], breached: u32) -> Self {
        let accounts: Vec<&Document> = documents
            .iter()
            .filter(|document| document.kind == Kind::Account)
            .collect();
        let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
        for account in &accounts {
            if !account.password.is_empty() {
                *counts.entry(account.password.as_str()).or_insert(0) += 1;
            }
        }
        let mut empty: u32 = 0;
        let mut weak: u32 = 0;
        let mut old: u32 = 0;
        let mut reused: u32 = 0;
        for account in &accounts {
            if account.password.is_empty() {
                empty += 1;
                continue;
            }
            let distinct = account.password.chars().collect::<HashSet<_>>().len();
            if account.password.chars().count() < 12 || distinct < 6 {
                weak += 1;
            }
            if counts.get(account.password.as_str()).copied().unwrap_or(0) > 1 {
                reused += 1;
            }
            if password_age_days(&account.password_changed_at).is_some_and(|age| age >= 180) {
                old += 1;
            }
        }
        let accounts = accounts.len() as u32;
        let breached = breached.min(accounts.max(1));
        let penalty = empty
            .saturating_mul(25)
            .saturating_add(weak.saturating_mul(20))
            .saturating_add(reused.saturating_mul(15))
            .saturating_add(old.saturating_mul(10))
            .saturating_add(breached.saturating_mul(25));
        let score = if accounts == 0 {
            100
        } else {
            (100 - penalty.min(100)) as u8
        };
        Self {
            accounts,
            empty,
            weak,
            reused,
            old,
            breached,
            score,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrendSample {
    pub timestamp: String,
    pub metrics: SecurityMetrics,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrendStore {
    pub samples: Vec<TrendSample>,
}

impl TrendStore {
    pub fn path_for(vault_path: &Path) -> PathBuf {
        vault_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("kitten-trends.json")
    }

    pub fn load(path: &Path) -> Self {
        let Ok(raw) = std::fs::read(path) else {
            return Self::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(&raw) else {
            return Self::default();
        };
        let mut store = Self::default();
        for item in map
            .get("samples")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(timestamp) = item.get("timestamp").and_then(Value::as_str) else {
                continue;
            };
            let field = |name: &str| {
                item.get(name)
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
                    .min(u64::from(u32::MAX)) as u32
            };
            store.samples.push(TrendSample {
                timestamp: timestamp.chars().take(40).collect(),
                metrics: SecurityMetrics {
                    accounts: field("accounts"),
                    empty: field("empty"),
                    weak: field("weak"),
                    reused: field("reused"),
                    old: field("old"),
                    breached: field("breached"),
                    score: field("score").min(100) as u8,
                },
            });
        }
        store.samples.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));
        store.samples.truncate(180);
        store
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let items: Vec<Value> = self
            .samples
            .iter()
            .map(|sample| {
                json!({
                    "timestamp": sample.timestamp,
                    "accounts": sample.metrics.accounts,
                    "empty": sample.metrics.empty,
                    "weak": sample.metrics.weak,
                    "reused": sample.metrics.reused,
                    "old": sample.metrics.old,
                    "breached": sample.metrics.breached,
                    "score": sample.metrics.score,
                })
            })
            .collect();
        let bytes = serde_json::to_vec_pretty(&json!({"samples": items}))
            .map_err(|error| error.to_string())?;
        let mut staged =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
        staged
            .persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }

    /// Records a sample, replacing a sample from the same day.
    pub fn record(&mut self, metrics: SecurityMetrics, timestamp: &str) {
        let day = &timestamp[..timestamp.len().min(10)];
        self.samples
            .retain(|sample| !sample.timestamp.starts_with(day));
        self.samples.push(TrendSample {
            timestamp: timestamp.to_owned(),
            metrics,
        });
        self.samples.sort_by(|a, b| a.timestamp.cmp(&b.timestamp));
        if self.samples.len() > 180 {
            let excess = self.samples.len() - 180;
            self.samples.drain(..excess);
        }
    }

    /// Latest sample at least `days` old, if any (for trend comparisons).
    pub fn previous_before(&self, latest_timestamp: &str, days: i64) -> Option<&TrendSample> {
        let Some(now) = crate::time_util::days_since_rfc3339(latest_timestamp) else {
            return self.samples.last();
        };
        self.samples
            .iter()
            .rev()
            .find(|sample| {
                crate::time_util::days_since_rfc3339(&sample.timestamp)
                    .is_some_and(|age| age - now >= days)
            })
            .or_else(|| self.samples.first())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_and_trends_track_progress() {
        let mut docs = Vec::new();
        for (index, password) in ["short", "short", "Correct-Horse-9!Battery"]
            .iter()
            .enumerate()
        {
            let mut doc = Document::new(Kind::Account);
            doc.site = format!("Site {index}");
            doc.password = (*password).into();
            docs.push(doc);
        }
        let metrics = SecurityMetrics::compute(&docs, 1);
        assert_eq!(metrics.accounts, 3);
        assert_eq!(metrics.weak, 2);
        assert_eq!(metrics.reused, 2);
        assert_eq!(metrics.breached, 1);
        assert!(metrics.score < 100);
        assert_eq!(SecurityMetrics::compute(&[], 0).score, 100);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-trends.json");
        let mut store = TrendStore::default();
        store.record(metrics.clone(), "2026-01-01T10:00:00Z");
        store.record(metrics.clone(), "2026-01-01T12:00:00Z");
        store.record(SecurityMetrics::compute(&[], 0), "2026-06-01T10:00:00Z");
        assert_eq!(store.samples.len(), 2);
        store.save(&path).unwrap();
        let loaded = TrendStore::load(&path);
        assert_eq!(loaded, store);
        assert!(loaded.previous_before("2026-06-01T10:00:00Z", 30).is_some());
    }
}
