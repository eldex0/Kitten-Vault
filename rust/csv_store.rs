//! Memorizes CSV column mappings per header signature in
//! `kitten-csv-mappings.json` next to the vault.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

fn store_path(vault_path: &Path) -> PathBuf {
    vault_path.with_file_name("kitten-csv-mappings.json")
}

pub(crate) fn load_for(vault_path: &Path, headers: &[String]) -> Option<[Option<usize>; 6]> {
    let raw = std::fs::read(store_path(vault_path)).ok()?;
    let value: Value = serde_json::from_slice(&raw).ok()?;
    let key = kitten_vault::tools::normalize_csv_headers(headers);
    let entries = value.as_array()?;
    let entry = entries
        .iter()
        .find(|entry| entry["signature"].as_str() == Some(key.as_str()))?;
    let items = entry["mapping"].as_array()?;
    if items.len() != 6 {
        return None;
    }
    let mut mapping = [None; 6];
    for (index, item) in items.iter().enumerate() {
        mapping[index] = item.as_u64().map(|value| value as usize);
    }
    Some(mapping)
}

pub(crate) fn save_for(
    vault_path: &Path,
    headers: &[String],
    mapping: &[Option<usize>; 6],
) -> Result<(), String> {
    let path = store_path(vault_path);
    let mut entries: Vec<Value> = std::fs::read(&path)
        .ok()
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let key = kitten_vault::tools::normalize_csv_headers(headers);
    let item = json!({
        "signature": key,
        "headers": headers,
        "mapping": mapping.iter().map(|value| value.map_or(Value::Null, |index| json!(index))).collect::<Vec<_>>(),
    });
    if let Some(existing) = entries
        .iter_mut()
        .find(|entry| entry["signature"].as_str() == Some(key.as_str()))
    {
        *existing = item;
    } else {
        entries.push(item);
    }
    if entries.len() > 50 {
        let remove = entries.len() - 50;
        entries.drain(..remove);
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let bytes =
        serde_json::to_vec_pretty(&Value::Array(entries)).map_err(|error| error.to_string())?;
    let mut staged = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    std::io::Write::write_all(&mut staged, &bytes).map_err(|error| error.to_string())?;
    staged
        .persist(&path)
        .map_err(|error| error.error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_mapping_by_headers() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("kitten.pmvault");
        let headers = vec!["Site".into(), "Login".into(), "Pwd".into()];
        let mapping = [Some(0), Some(1), Some(2), None, None, None];
        assert_eq!(load_for(&vault, &headers), None);
        save_for(&vault, &headers, &mapping).unwrap();
        assert_eq!(load_for(&vault, &headers), Some(mapping));
        let updated = [Some(0), None, Some(2), None, None, None];
        save_for(&vault, &headers, &updated).unwrap();
        assert_eq!(load_for(&vault, &headers), Some(updated));
        assert_eq!(load_for(&vault, &[String::from("Autre")]), None);
    }
}
