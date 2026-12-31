//! Remembers the normal window size and position in `kitten-window.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl WindowState {
    pub fn valid(self) -> Option<Self> {
        let finite = self.x.is_finite() && self.y.is_finite();
        if finite
            && (360.0..=10_000.0).contains(&self.width)
            && (300.0..=10_000.0).contains(&self.height)
            && self.x.abs() < 100_000.0
            && self.y.abs() < 100_000.0
        {
            Some(self)
        } else {
            None
        }
    }
}

pub fn path_for(data_file: &Path) -> PathBuf {
    data_file
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("kitten-window.json")
}

pub fn load(path: &Path) -> Option<WindowState> {
    let raw = std::fs::read(path).ok()?;
    serde_json::from_slice::<WindowState>(&raw)
        .ok()
        .and_then(WindowState::valid)
}

pub fn save(path: &Path, state: WindowState) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    std::io::Write::write_all(&mut staged, &serde_json::to_vec_pretty(&state)?)?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_absurd_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("kitten-window.json");
        assert!(load(&path).is_none());
        let state = WindowState {
            x: 120.0,
            y: 80.0,
            width: 1120.0,
            height: 780.0,
        };
        save(&path, state).unwrap();
        assert_eq!(load(&path), Some(state));
        std::fs::write(&path, r#"{"x":0,"y":0,"width":2,"height":8000}"#).unwrap();
        assert!(load(&path).is_none());
    }
}
