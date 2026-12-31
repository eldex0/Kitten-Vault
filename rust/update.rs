//! Official GitHub release checks and deferred Windows installer updates.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use ring::digest::{Context, SHA256};
use serde::Deserialize;
use tempfile::TempPath;

const UPDATE_HOST: &str = "api.github.com";
const RELEASE_PATH: &str = "/repos/eldex0/Kitten-Vault/releases/latest";
const DOWNLOAD_BASE: &str = "https://github.com/eldex0/Kitten-Vault/releases/download";
const MAX_METADATA: u64 = 1024 * 1024;
const MAX_INSTALLER: u64 = 128 * 1024 * 1024;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Compares dotted versions, with `-alpha`/`-beta` older than the plain version.
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn split(version: &str) -> (Vec<u64>, Option<&str>) {
        let trimmed = version.trim().trim_start_matches(['v', 'V']);
        let (numbers, suffix) = match trimmed.split_once('-') {
            Some((left, right)) => (left, Some(right)),
            None => (trimmed, None),
        };
        let parts = numbers
            .split('.')
            .map(|part| part.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>();
        (parts, suffix)
    }
    let (left, left_suffix) = split(latest);
    let (right, right_suffix) = split(current);
    for index in 0..left.len().max(right.len()) {
        let l = left.get(index).copied().unwrap_or(0);
        let r = right.get(index).copied().unwrap_or(0);
        if l != r {
            return l > r;
        }
    }
    match (left_suffix, right_suffix) {
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(l), Some(r)) => suffix_newer(l, r),
        (None, None) => false,
    }
}

/// Compares dotted pre-release identifiers (`alpha.10` is newer than `alpha.2`).
fn suffix_newer(latest: &str, current: &str) -> bool {
    let mut left = latest.split('.');
    let mut right = current.split('.');
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) => {
                if l == r {
                    continue;
                }
                let left_number = l.parse::<u64>();
                let right_number = r.parse::<u64>();
                return match (left_number, right_number) {
                    (Ok(left), Ok(right)) => left > right,
                    (Ok(_), Err(_)) => false,
                    (Err(_), Ok(_)) => true,
                    (Err(_), Err(_)) => l > r,
                };
            }
            (Some(_), None) => return true,
            (None, Some(_)) | (None, None) => return false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    User,
    Machine,
}

#[derive(Clone)]
pub struct InstallTarget {
    directory: PathBuf,
    scope: Scope,
}

impl InstallTarget {
    pub fn current() -> Option<Self> {
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        Self::at(exe.parent()?)
    }

    fn at(directory: &Path) -> Option<Self> {
        if !directory.join("installed.mode").is_file() {
            return None;
        }
        let mode = std::fs::read_to_string(directory.join("installed.scope")).ok()?;
        let scope = match mode.trim() {
            "user" => Scope::User,
            "machine" => Scope::Machine,
            _ => return None,
        };
        Some(Self {
            directory: directory.to_owned(),
            scope,
        })
    }

    fn install_arguments(&self, parent_pid: u32) -> Vec<std::ffi::OsString> {
        let scope = match self.scope {
            Scope::User => "/CURRENTUSER",
            Scope::Machine => "/ALLUSERS",
        };
        let mut directory = std::ffi::OsString::from("/DIR=");
        directory.push(&self.directory);
        vec![
            scope.into(),
            "/VERYSILENT".into(),
            "/SUPPRESSMSGBOXES".into(),
            "/NORESTART".into(),
            "/NOCLOSEAPPLICATIONS".into(),
            "/LOG".into(),
            format!("/UPDATEWAITPID={parent_pid}").into(),
            directory,
        ]
    }
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    state: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

#[derive(PartialEq, Eq, Debug)]
struct Installer {
    path: String,
    size: u64,
    sha256: [u8; 32],
}

fn stable_version(tag: &str) -> Option<&str> {
    let version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(tag);
    let components: Vec<_> = version.split('.').collect();
    (components.len() == 3
        && components.iter().all(|part| {
            part.parse::<u64>().is_ok()
                && !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && (part.len() == 1 || !part.starts_with('0'))
        }))
    .then_some(version)
}

fn release_metadata(
    bytes: &[u8],
    current: &str,
) -> Result<Option<(String, Option<Installer>)>, String> {
    let release: GitHubRelease =
        serde_json::from_slice(bytes).map_err(|_| "Réponse de mise à jour invalide.".to_owned())?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let version =
        stable_version(&release.tag_name).ok_or_else(|| "Version publiée invalide.".to_owned())?;
    if !is_newer(version, current) {
        return Ok(None);
    }

    let name = format!("KittenVault-{version}-setup-x64.exe");
    let path = format!(
        "/eldex0/Kitten-Vault/releases/download/{}/{name}",
        release.tag_name
    );
    let url = format!("{}/{}/{name}", DOWNLOAD_BASE, release.tag_name);
    let installer = release
        .assets
        .iter()
        .find(|asset| {
            asset.name == name
                && asset.state == "uploaded"
                && (1..=MAX_INSTALLER).contains(&asset.size)
                && asset.browser_download_url == url
        })
        .and_then(|asset| {
            let digest = asset.digest.as_deref()?.strip_prefix("sha256:")?;
            let sha256 = hex::decode(digest).ok()?.try_into().ok()?;
            Some(Installer {
                path,
                size: asset.size,
                sha256,
            })
        });
    Ok(Some((version.to_owned(), installer)))
}

pub enum Status {
    UpToDate,
    Available(String),
    Ready(PendingUpdate),
}

pub struct PendingUpdate {
    pub version: String,
    target: InstallTarget,
    installer: Installer,
    file: TempPath,
}

fn verify_stream(
    input: &mut impl Read,
    output: &mut impl Write,
    expected: &Installer,
) -> io::Result<()> {
    let mut digest = Context::new(&SHA256);
    let mut remaining = expected.size;
    let mut bytes = [0; 32 * 1024];
    while remaining > 0 {
        let capacity = remaining.min(bytes.len() as u64) as usize;
        let size = input.read(&mut bytes[..capacity])?;
        if size == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Téléchargement incomplet.",
            ));
        }
        output.write_all(&bytes[..size])?;
        digest.update(&bytes[..size]);
        remaining -= size as u64;
    }
    if input.read(&mut bytes[..1])? != 0 || digest.finish().as_ref() != expected.sha256 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Empreinte de mise à jour incorrecte.",
        ));
    }
    Ok(())
}

pub fn check(target: Option<InstallTarget>) -> Result<Status, String> {
    let mut response =
        request(UPDATE_HOST, RELEASE_PATH, false).map_err(|error| error.to_string())?;
    let mut body = Vec::new();
    (&mut response)
        .take(MAX_METADATA + 1)
        .read_to_end(&mut body)
        .map_err(|error| error.to_string())?;
    if body.len() as u64 > MAX_METADATA {
        return Err("Réponse de mise à jour trop volumineuse.".into());
    }
    let Some((version, installer)) = release_metadata(&body, CURRENT_VERSION)? else {
        return Ok(Status::UpToDate);
    };
    let (Some(target), Some(installer)) = (target, installer) else {
        return Ok(Status::Available(version));
    };

    let verified = (|| -> io::Result<TempPath> {
        let mut download = request("github.com", &installer.path, true)?;
        let directory =
            cache_directory().ok_or_else(|| io::Error::other("LOCALAPPDATA est absent."))?;
        std::fs::create_dir_all(&directory)?;
        let mut file = tempfile::Builder::new()
            .prefix("kitten-vault-update-")
            .suffix(".exe")
            .tempfile_in(directory)?;
        verify_stream(&mut download, &mut file, &installer)?;
        file.as_file().sync_all()?;
        Ok(file.into_temp_path())
    })()
    .map_err(|error| error.to_string())?;
    Ok(Status::Ready(PendingUpdate {
        version,
        target,
        installer,
        file: verified,
    }))
}

impl PendingUpdate {
    #[cfg(windows)]
    pub fn launch(self) -> io::Result<()> {
        use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt, process::Command};

        // Hold the verified bytes open without write or delete sharing during process creation.
        let mut guard = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&self.file)?;
        verify_stream(&mut guard, &mut io::sink(), &self.installer)?;
        // Setup uses the executable after this process exits.
        let file = self.file.keep().map_err(|failure| failure.error)?;
        let outcome = Command::new(&file)
            .current_dir(&self.target.directory)
            .args(self.target.install_arguments(std::process::id()))
            .spawn();
        drop(guard);
        if outcome.is_err() {
            let _ = std::fs::remove_file(file);
        }
        outcome.map(|_| ())
    }

    #[cfg(not(windows))]
    pub fn launch(self) -> io::Result<()> {
        Err(io::Error::other("Windows uniquement."))
    }
}

fn cache_directory() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| {
        PathBuf::from(root)
            .join("Open Kitten")
            .join("Kitten Vault")
            .join("updates")
    })
}

pub fn cleanup() {
    let Some(directory) = cache_directory() else {
        return;
    };
    let Ok(items) = std::fs::read_dir(directory) else {
        return;
    };
    for item in items.flatten() {
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("kitten-vault-update-")
            && name.ends_with(".exe")
            && item.file_type().is_ok_and(|kind| kind.is_file())
            && item
                .metadata()
                .ok()
                .and_then(|data| data.modified().ok())
                .and_then(|date| date.elapsed().ok())
                .is_some_and(|age| age.as_secs() > 7 * 24 * 3600)
        {
            let _ = std::fs::remove_file(item.path());
        }
    }
}

#[cfg(windows)]
fn request(host: &str, path: &str, download: bool) -> io::Result<impl Read> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Handle {
        fn checked(raw: *mut c_void) -> io::Result<Self> {
            if raw.is_null() {
                Err(io::Error::last_os_error())
            } else {
                Ok(Self(raw))
            }
        }
    }
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    struct Response {
        request: Handle,
        _connection: Handle,
        _session: Handle,
    }
    impl Read for Response {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut size = 0;
            let cap = buffer.len().min(u32::MAX as usize) as u32;
            let result = unsafe {
                WinHttpReadData(self.request.0, buffer.as_mut_ptr().cast(), cap, &mut size)
            };
            if result == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(size as usize)
            }
        }
    }
    fn checked(result: i32) -> io::Result<()> {
        if result == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    unsafe {
        let session = Handle::checked(WinHttpOpen(
            wide("KittenVault-Updater/1").as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        ))?;
        checked(WinHttpSetTimeouts(session.0, 5_000, 5_000, 8_000, 15_000))?;
        let connection = Handle::checked(WinHttpConnect(session.0, wide(host).as_ptr(), 443, 0))?;
        let request = Handle::checked(WinHttpOpenRequest(
            connection.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = if download {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        checked(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            size_of::<u32>() as u32,
        ))?;
        let headers = if download {
            wide("Accept: application/octet-stream\r\n")
        } else {
            wide("Accept: application/vnd.github+json\r\n")
        };
        checked(WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            null_mut(),
            0,
            0,
            0,
        ))?;
        checked(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        checked(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            null_mut(),
        ))?;
        if status != 200 {
            return Err(io::Error::other(format!("GitHub HTTP {status}")));
        }
        Ok(Response {
            request,
            _connection: connection,
            _session: session,
        })
    }
}

#[cfg(not(windows))]
fn request(_: &str, _: &str, _: bool) -> io::Result<impl Read> {
    Err::<io::Empty, _>(io::Error::other("Windows uniquement."))
}

/// Keeps the application mutex alive until its process exits.
#[cfg(windows)]
pub fn register_running_app() {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name: Vec<_> = "OpenKitten.KittenVault".encode_utf16().chain([0]).collect();
    // An open handle keeps the named object present. Windows releases it on exit.
    unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
}

#[cfg(not(windows))]
pub fn register_running_app() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_handles_alpha_and_numbers() {
        assert!(is_newer("v1.2.0", "1.1.0-alpha.1"));
        assert!(is_newer("1.1.0", "1.1.0-alpha.1"));
        assert!(is_newer("1.1.0-alpha.2", "1.1.0-alpha.1"));
        assert!(is_newer("1.1.0-alpha.10", "1.1.0-alpha.2"));
        assert!(!is_newer("1.1.0-alpha.2", "1.1.0-alpha.2"));
        assert!(!is_newer("1.0.0", "1.1.0-alpha.1"));
        assert!(!is_newer("1.1.0-alpha.1", "1.1.0-alpha.1"));
        assert!(!is_newer("1.1.0-alpha.1", "1.1.0"));
        assert!(is_newer("2.0", "1.9.9"));
    }

    fn release(url: &str, digest: Option<String>) -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "tag_name": "v1.2.0", "draft": false, "prerelease": false,
            "assets": [{
                "name": "KittenVault-1.2.0-setup-x64.exe", "state": "uploaded",
                "size": 3, "browser_download_url": url, "digest": digest
            }]
        }))
        .unwrap()
    }

    #[test]
    fn accepts_only_a_newer_official_installer_with_a_sha256_digest() {
        let url = "https://github.com/eldex0/Kitten-Vault/releases/download/v1.2.0/KittenVault-1.2.0-setup-x64.exe";
        let signature = format!("sha256:{}", "ab".repeat(32));
        let metadata = release(url, Some(signature.clone()));
        assert!(release_metadata(&metadata, "1.2.0").unwrap().is_none());
        let (version, installer) = release_metadata(&metadata, "1.0.0").unwrap().unwrap();
        assert_eq!(version, "1.2.0");
        assert_eq!(installer.unwrap().sha256, [0xab; 32]);
        for invalid in [
            release(url, None),
            release(url, Some("sha256:1234".into())),
            release(
                "https://example.test/KittenVault-1.2.0-setup-x64.exe",
                Some(signature),
            ),
        ] {
            assert!(
                release_metadata(&invalid, "1.0.0")
                    .unwrap()
                    .unwrap()
                    .1
                    .is_none()
            );
        }
        assert!(stable_version("v1.2.0-beta.1").is_none());
        assert!(stable_version("v01.2.0").is_none());
    }

    #[test]
    fn rejects_truncated_oversized_and_modified_downloads() {
        let installer = Installer {
            path: String::new(),
            size: 3,
            sha256: ring::digest::digest(&SHA256, b"abc")
                .as_ref()
                .try_into()
                .unwrap(),
        };
        let mut output = Vec::new();
        verify_stream(&mut b"abc".as_slice(), &mut output, &installer).unwrap();
        assert_eq!(output, b"abc");
        for mut input in [b"ab".as_slice(), b"abcd".as_slice(), b"xyz".as_slice()] {
            assert!(verify_stream(&mut input, &mut io::sink(), &installer).is_err());
        }
    }

    #[test]
    fn installation_scope_is_preserved_and_portable_mode_is_not_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        assert!(InstallTarget::at(path).is_none());
        std::fs::write(path.join("installed.mode"), "installed").unwrap();
        assert!(InstallTarget::at(path).is_none());
        for (marker, flag) in [("user", "/CURRENTUSER"), ("machine", "/ALLUSERS")] {
            std::fs::write(path.join("installed.scope"), marker).unwrap();
            let args = InstallTarget::at(path).unwrap().install_arguments(123);
            assert_eq!(args[0], flag);
            assert!(args.contains(&"/UPDATEWAITPID=123".into()));
        }
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "downloads the public GitHub package without running it"]
    fn public_github_package_matches_its_published_digest() {
        let response = request(UPDATE_HOST, RELEASE_PATH, false).unwrap();
        let mut metadata = Vec::new();
        response
            .take(MAX_METADATA)
            .read_to_end(&mut metadata)
            .unwrap();
        let (_, installer) = release_metadata(&metadata, "0.0.0").unwrap().unwrap();
        let installer = installer.unwrap();
        let mut response = request("github.com", &installer.path, true).unwrap();
        verify_stream(&mut response, &mut io::sink(), &installer).unwrap();
    }
}
