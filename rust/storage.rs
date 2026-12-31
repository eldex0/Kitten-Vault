use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

use ring::digest::{Context, SHA256, digest};

use crate::VaultError;

pub(crate) type Fingerprint = [u8; 32];

pub(crate) fn fingerprint(bytes: &[u8]) -> Fingerprint {
    digest(&SHA256, bytes)
        .as_ref()
        .try_into()
        .expect("SHA-256 length")
}

/// Hashes a file without loading it entirely into memory.
pub(crate) fn fingerprint_file(path: &Path) -> Result<Option<Fingerprint>, VaultError> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut context = Context::new(&SHA256);
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        context.update(&buffer[..count]);
    }
    let value = context
        .finish()
        .as_ref()
        .try_into()
        .expect("SHA-256 length");
    Ok(Some(value))
}

/// Reads a vault file only when its size stays within the allowed limit.
pub(crate) fn read_limited(path: &Path, max_bytes: usize) -> Result<Option<Vec<u8>>, VaultError> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let metadata = file.metadata()?;
    if metadata.len() > max_bytes as u64 {
        return Err(VaultError::FileTooLarge);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(max_bytes as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max_bytes {
        return Err(VaultError::FileTooLarge);
    }
    Ok(Some(bytes))
}

pub(crate) fn lock(path: &Path) -> Result<File, VaultError> {
    let mut lock_name = path.as_os_str().to_os_string();
    lock_name.push(".lock");
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(lock_name)?;
    if file.metadata()?.len() == 0 {
        file.write_all(&[0])?;
    }
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => VaultError::Busy,
        std::fs::TryLockError::Error(error) => error.into(),
    })?;
    // Keep the sidecar on disk so all instances lock the same file.
    Ok(file)
}

pub(crate) fn atomic_write(
    path: &Path,
    bytes: &[u8],
    expected: Option<Fingerprint>,
) -> Result<Fingerprint, VaultError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let _lock = lock(path)?;
    if fingerprint_file(path)? != expected {
        return Err(VaultError::Conflict);
    }
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    let result = if expected.is_some() {
        staged.persist(path)
    } else {
        staged.persist_noclobber(path)
    };
    result.map_err(|error| error.error)?;
    Ok(fingerprint(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limited_read_rejects_files_above_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("limited.bin");
        std::fs::write(&path, b"1234567890").unwrap();
        assert_eq!(
            read_limited(&path, 10).unwrap().unwrap(),
            b"1234567890".to_vec()
        );
        assert!(matches!(
            read_limited(&path, 5),
            Err(VaultError::FileTooLarge)
        ));
        assert!(
            read_limited(&dir.path().join("missing.bin"), 10)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            fingerprint_file(&path).unwrap(),
            Some(fingerprint(b"1234567890"))
        );
        assert!(
            fingerprint_file(&dir.path().join("missing.bin"))
                .unwrap()
                .is_none()
        );
    }
}
