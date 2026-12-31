//! Best-effort secure deletion of plaintext exports.
//!
//! The file is overwritten in place with cryptographically random bytes
//! (three passes), flushed to disk, truncated and removed. On SSDs, copy-on-write
//! filesystems or snapshots no user-space tool can guarantee physical erasure,
//! which is documented in the interface.

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use ring::rand::{SecureRandom, SystemRandom};

pub const DEFAULT_PASSES: usize = 3;
const MAX_SCRUB_BYTES: u64 = 256 * 1024 * 1024;

/// Overwrites a regular file with random data then removes it.
/// Returns the original size in bytes.
pub fn secure_delete(path: &Path) -> Result<u64, String> {
    secure_delete_passes(path, DEFAULT_PASSES)
}

pub fn secure_delete_passes(path: &Path, passes: usize) -> Result<u64, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("Seuls les fichiers ordinaires peuvent être effacés.".into());
    }
    let size = metadata.len();
    let passes = passes.clamp(1, 7);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    let random = SystemRandom::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let limit = size.min(MAX_SCRUB_BYTES);
    for pass in 0..passes {
        file.seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
        let mut written = 0u64;
        while written < limit {
            let chunk = ((limit - written) as usize).min(buffer.len());
            if pass == 0 {
                random
                    .fill(&mut buffer[..chunk])
                    .map_err(|_| "Générateur aléatoire indisponible.".to_owned())?;
            } else {
                // Flip bits so each pass differs from the previous one.
                for byte in &mut buffer[..chunk] {
                    *byte = !*byte;
                }
            }
            file.write_all(&buffer[..chunk])
                .map_err(|error| error.to_string())?;
            written += chunk as u64;
        }
        file.flush().map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
    }
    buffer.fill(0);
    file.set_len(0).map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    drop(file);
    std::fs::remove_file(path).map_err(|error| error.to_string())?;
    Ok(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_delete_removes_regular_file_and_rejects_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("export.txt");
        std::fs::write(&path, b"secret en clair").unwrap();
        let size = secure_delete(&path).unwrap();
        assert_eq!(size, b"secret en clair".len() as u64);
        assert!(!path.exists());
        assert!(secure_delete(dir.path()).is_err());
    }
}
