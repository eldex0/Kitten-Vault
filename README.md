<p align="center">
  <img src="assets/icon.png" width="140" alt="Kitten Vault logo">
</p>

<h1 align="center">Kitten Vault · Open Kitten</h1>

<p align="center">
  <strong>A private, offline password manager for Windows and Android, written in Rust.</strong><br>
  Local vaults, TOTP codes, encrypted backups and a security report.
  Made by <strong>KittenCode x eldex0</strong>.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-stable-orange?logo=rust" alt="Rust">
  <img src="https://img.shields.io/badge/Windows-10%2F11-blue?logo=windows" alt="Windows">
  <img src="https://img.shields.io/badge/Android-8.0%2B-green?logo=android&logoColor=white" alt="Android">
  <img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT">
  <img src="https://img.shields.io/badge/version-1.1.0-violet" alt="Version 1.1.0">
  <img src="https://img.shields.io/badge/vault%20format-8-informational" alt="Vault format 8">
  <img src="https://img.shields.io/badge/languages-29%20%2B%20installer-brightgreen" alt="Languages">
</p>

---

## ✨ At a glance

| Item | Detail |
| --- | --- |
| 🎯 Purpose | Local password manager with no telemetry, account or cloud sync |
| 🪟 Windows | Desktop app in Rust and egui, with a Windows installer and a portable edition |
| 🤖 Android | Touch app (`NativeActivity`), same Rust core, same `kitten.pmvault` files, same catalogs |
| 🔐 Vault | Format 8: AES-GCM contents, keys derived with Argon2id and HKDF |
| 🗂️ Data | Passwords, secure notes, tags, custom fields, attachments, version history, trash |
| 🔢 TOTP | Several codes per account, offline QR decoding from an image or the clipboard |
| 💾 Backups | Encrypted backups with schedule, retention, restore test, integrity check and USB or cloud-folder export |
| 🌍 Languages | 29 offline app languages plus installer messages (30 in total), 10 user guide languages |
| 🧪 Checks | Rust tests, `--self-test` mode, `cargo audit`, Android APK CI, installer CI |
| 📜 License | MIT |

> The only network traffic is the update check on GitHub. No telemetry, no account, no cloud sync.

---

## 🖼️ Screenshots

Real captures of the Windows and Android apps, with a fictitious vault.

| Windows | Android |
| --- | --- |
| ![Windows unlock screen](assets/screenshots/windows-unlock.png) | ![Android document list](assets/screenshots/android-documents.png) |
| ![Windows vault overview](assets/screenshots/windows-overview.png) | ![Android account detail](assets/screenshots/android-account-detail.png) |
| ![Windows compact document list](assets/screenshots/windows-documents.png) | ![Android tools and security report](assets/screenshots/android-tools.png) |
| ![Windows security report](assets/screenshots/windows-security-report.png) | ![Android settings](assets/screenshots/android-settings.png) |

---

## 🚀 Quick start

For regular Windows use, download the [installer or the portable
executable](https://github.com/eldex0/Kitten-Vault/releases/latest).

- **Installer** `KittenVault-1.1.0-setup-x64.exe`: per-user install by default, or all users with
  `/ALLUSERS` (administrator). It opens `.pmvault` files on double-click, updates an existing
  install and keeps vaults in `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` after uninstall. It
  follows the Windows language or accepts a code such as `/LANG=de`.
- **Portable** `kitten-vault.exe`: the `data` folder sits next to the executable.

The local installer is not signed (no Authenticode certificate). To sign the executable and the
installer, use `-SignThumbprint` or `KITTEN_SIGN_CERT`; `KITTEN_SIGN_REQUIRED=1` makes signing
mandatory.

Build and run on Windows (Rust 1.89 or newer):

```powershell
cargo build --locked --release
.\target\release\kitten-vault.exe
```

Headless check and installer:

```powershell
.\target\release\kitten-vault.exe --self-test report.json   # exit 0 on success
powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1
powershell -ExecutionPolicy Bypass -File .\installer\verify-rust-installer.ps1
```

The build script needs Inno Setup 6.7 or 7 and writes
`release\KittenVault-1.1.0-setup-x64.exe`. The verify script runs an install, a reinstall and an
uninstall with a test file association, a separate identity and a temporary folder with a fictitious
vault. Run it with `-AllUsers` from an administrator PowerShell to test all-users mode.

The Android app has its own build, [below](#-android-app).

---

## 🧭 Feature catalog

| Group | Feature | What it does |
| --- | --- | --- |
| 🔐 Vaults | Profiles | Create, open and edit V8 vaults; several profiles per vault with avatar and colour |
| 🔐 Vaults | Master password | Strength meter at creation and change; re-encrypts note templates |
| 🔐 Vaults | Conversion | Opens V7 vaults, authenticates every profile, writes a new V8 file and keeps the old one |
| 🔐 Vaults | Recent vaults | Start screen lists the last vaults from `kitten-profiles.json` |
| 🗂️ Documents | Types | Accounts and secure notes, favourites, custom fields, coloured and hierarchical tags |
| 🗂️ Documents | List tools | Combined filters, sort by name or date, search highlight, hover preview, 40-document pages |
| 🗂️ Documents | Bulk tools | Tag click to filter, duplicate merge, bulk rename of categories and tags |
| 📎 Attachments | Files | Type and icon detection, image preview, batch import, drag-and-drop, unused cleanup |
| 🕘 History | Versions | Version history with secret-free diffs and an adjustable limit; restore a version |
| 🗑️ Trash | Deletion | Trash sorted by delete date, restore into a chosen category, permanent delete, empty, retention |
| 🔢 TOTP | Codes | Several codes per account with label and icon, progress bar, clock drift warning, offline QR decode |
| 🔑 Generator | Passwords | Adjustable length, digits and symbols; uniform draw without modulo bias |
| 🔑 Generator | Passphrases | 3 to 12 words in French or English, entropy estimate, in-memory history only |
| 📥 Import | Formats | Bitwarden (JSON), KeePass (CSV and KDBX), Chrome, Edge, Firefox, generic CSV |
| 📥 Import | CSV preview | Column mapping remembered per file, duplicates and near-duplicates, backup before each import |
| 📤 Export | Formats | JSON, Markdown, CSV, Bitwarden JSON and KeePass CSV; no secrets by default; formula-injection guard |
| 🛡️ Report | Security report | Local rules, offline list of known breach sites, filter by reason or text, `.txt` export |
| 💾 Backups | Creation | Manual or daily or weekly schedule, retention in count and days, `deleted-backups.log`, witness file |
| 💾 Backups | Checks | Validity, format and profile checks, restore test in a temporary folder, on-demand integrity check |
| 💾 Backups | Restore | Choose the profile to reopen, search inside a backup before selective restore, before/after compare |
| 💾 Backups | Copies | Encrypted copy with a separate password, printable recovery key, export to a folder or USB drive |
| 💾 Backups | Sync | OneDrive or Nextcloud folder without overwriting, clear message for an invalid or foreign backup |
| 🧰 Tools | Notes | Note templates, character counter, offline spell checking, fake identity and address generation |
| ⚙️ Settings | Files | 13 settings in `kitten-settings.json`; Rust options in `kitten-options.json`; audit log `kitten-audit.log` |
| ⌨️ Interface | Comfort | Command palette (`Ctrl+K`), configurable shortcuts, remembered window and sidebar, compact mode |
| 🎨 Interface | Themes | Light, dark and System theme; nine accents; offline service logos and vector icons |
| 🗣️ Languages | 29 languages | 567 strings in the catalogs under `assets/locales/`, Windows language detection |
| 📝 Script | Arabic and Urdu | Right-to-left shaping with contextual forms, lam-alef ligatures, mirrored layout (`rust/rtl.rs`) |
| 🛡️ Security | Unlock | 30-second lockout after 5 failures, 5-minute lockout after 10 failures, counted across restarts |
| 🛡️ Security | Session | Inactivity lock, global `Ctrl+Alt+L` hotkey, session and sleep lock, optional Windows Hello |
| 🛡️ Security | Secrets | Zeroing in memory, masking when the window loses focus, clipboard clearing on close |
| 🛡️ Security | Writes | Secure overwrite of deleted backups, reload after external changes, clear message when another instance holds the vault |
| 🛡️ Security | Window | Optional protection of the window against screen captures, temporary read-only mode |
| 🔄 Updates | GitHub | Startup and 24-hour check, SHA-256 check, install at close; manual check in settings |
| 🤖 Android | Mobile app | Same core, same catalogs, same vault format; see the section below |

---

## ⚙️ Windows controls

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Open the command palette |
| `Ctrl+Alt+L` | Lock the vault from any window (global hotkey) |
| `Ctrl+Shift+C` | Copy the password of the selected document |
| `Ctrl+Shift+U` | Copy the user name of the selected document |
| `Escape` | Close the current dialog (it does not lock the vault during a dialog or the editor) |

Shortcuts are stored in `kitten-shortcuts.json`.

| Command or file | Use |
| --- | --- |
| `kitten-vault.exe [vault path]` | Open a vault directly (any folder when omitted) |
| `kitten-vault.exe --data-dir FOLDER` | Use `kitten.pmvault` inside the given folder |
| `kitten-vault.exe --self-test [report.json]` | Isolated self-test with a temporary vault, exit 0 on success |
| Folder `data` | Portable data folder; `installed.mode` selects the user data folder for the installed edition |
| `kitten.pmvault` | Encrypted vault, format 8 |
| `kitten-settings.json` | 13 interface and security settings; an invalid file is kept as `.invalid` |
| `kitten-options.json` | Rust options: `history_limit`, `hello_unlock`, `backup_schedule`, `backup_retention_days` |
| `kitten-audit.log` | Local log of sensitive actions, without secrets |
| `kitten-backups/` | Encrypted backups and `.kitten-backups` witness file |
| `deleted-backups.log` | List of removed backups |

Sample vault files for tests live in `test/fixtures/`.

---

## 🤖 Android app

The Android version is a touch-first `NativeActivity` (`rust/mobile/mod.rs`, feature `mobile`). It
shares the portable Rust core, the 29 language catalogs, the theme and the `kitten.pmvault` format.
The vault stays in the app-private folder (`AndroidApp::internal_data_path()`), so Android sandboxing
and full-disk encryption protect it.

Download the signed APK (Android 8.0 or newer): [Kitten Vault Android
1.0.0](https://github.com/eldex0/Kitten-Vault/releases/tag/android-v1.0.0). The mobile source lives
in the `mobile` branch.

| Feature | What it does |
| --- | --- |
| Unlock | Same escalating lockout as Windows: 30 s after 5 failures, 300 s after 10 |
| Documents | List, search and filter (all, favourites, trash), detail, create, edit, favourite, delete, restore |
| Fields | View and copy fields, reveal or hide passwords; copy goes through JNI to the Android clipboard |
| Clipboard | Cleared after the configured delay, or with an empty clip on lock |
| TOTP | Show and copy codes; add, edit and remove TOTP entries (Base32 key or `otpauth://` link, algorithm, digits, period) |
| History | View the history of a document and restore an older version |
| Templates | Note templates stored encrypted inside the vault profile |
| Tools | Security report with filter, password and passphrase generator, backups (create, list, restore, verify integrity) |
| Trash | Purged on unlock; permanent delete and empty with confirmation |
| Lock | Creates a backup and purges old ones; the lock file is written atomically |
| Settings | Language, theme, accent, auto-lock delay, screenshot protection (`FLAG_SECURE`) |
| Updates | **Vérifier les mises à jour** opens the latest GitHub release page |

Not ported yet: CSV and KDBX import and export dialogs, attachments, QR scanning, Windows Hello,
global hotkey and in-app update download.

### Build the Android app

Needs the Android SDK, NDK 27 (`27.0.12077973`), JDK 17, Gradle 8.9 and `cargo-ndk`:

```bash
rustup target add aarch64-linux-android
cargo install cargo-ndk
export ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/27.0.12077973"
cargo ndk -t arm64-v8a --platform 26 -o android/app/src/main/jniLibs build --release --lib --features mobile
gradle -p android assembleDebug
```

The APK is written to `android/app/build/outputs/apk/debug/app-debug.apk`. For the emulator, add
`rustup target add x86_64-linux-android` and `-t x86_64`.

### Sign the release APK

Create `android/keystore.properties` (ignored by git, like the `android/keystore/` folder):

```properties
storeFile=keystore/kitten-release.jks
storePassword=...
keyAlias=kitten
keyPassword=...
```

Put the keystore under `android/keystore/`, then run `gradle -p android assembleRelease`. The signed
APK is written to `android/app/build/outputs/apk/release/app-release.apk`. Without the properties
file, `assembleRelease` produces an unsigned APK and `assembleDebug` is unchanged. Keep the keystore
and its passwords: Android needs the same key for every update of an installed app.

### Android notes

- Tested on an Android 15 (API 35) `x86_64` emulator: vault creation, unlock, persistence, documents,
  TOTP, trash, history, templates, report, generator, backups, settings, lockout across restarts and
  rotation.
- The top and bottom bars reserve fixed insets (44 dp and 28 dp) because egui-winit does not report
  the Android safe area.
- `third_party/winit-0.30.13-patched` is a local winit copy with one change: the event loop exits
  when Android destroys the Activity, so the app no longer hangs when the system relaunches it.

---

## 🔐 Security, privacy and limits

- 🚫 No telemetry, no online account, no cloud sync. Only the update check contacts GitHub, over HTTPS.
- 🔑 AES-GCM encrypts contents; Argon2id derives keys from the master password; HKDF separates their uses.
- 🧾 The vault format stays 8. Rebranding or version changes must not change the cryptographic constants.
- 🔁 Automatic updates check the release file name, size and GitHub SHA-256 digest before running the installer.
- 🔒 An interprocess lock and the vault fingerprint detect conflicting writes. Older apps and external editors can bypass the lock.
- 📦 Attachments: 10 MiB per file and 50 MiB per profile, history included. Deleting an attachment keeps it in older versions.
- 📊 CSV import: up to 5 MiB and 10,000 rows; the preview shows at most 200 rows. Duplicates by site, user name and URL are skipped, not merged.
- 🧠 The security report uses local rules and an offline list of known breach sites, without a breached-password database.
- 💾 Backups keep their original master passwords. Removing a document does not remove it from older backups.
- 📤 Exports write plaintext: JSON, Markdown, CSV and attachment exports go to the chosen destination.
- 🖥️ Windows binaries without an Authenticode certificate are unsigned. SHA-256 checksums detect changed downloads but do not authenticate the publisher.
- ⚠️ There has been **no independent security audit**. Report a vulnerability with [SECURITY.md](SECURITY.md).

---

## ⚠️ Known limitations

- Android has no CSV or KDBX import and export, no attachments, no QR scanner, no Windows Hello,
  no global hotkey and no in-app update download.
- The Android release APK is signed with a local development keystore, not with a Play Store key.
- Windows Hello, the global hotkey and the session and sleep lock need an interactive Windows session
  and are not fully exercised in automated checks.
- The Windows installer is not signed unless a certificate is given.
- CSV import keeps 5 MiB and 10,000 rows at most; search shows 40 results per page.
- Leftover `cargo audit` notices are informational "unmaintained" advisories (`chrono`, `ttf-parser`,
  `zvariant`, `zvariant_derive`, `zbus_names`); there are 0 known vulnerabilities.

---

## 📁 Project structure

```text
Kitten-Vault/
├── rust/
│   ├── lib.rs              # Library: vault, crypto, export, tools, settings
│   ├── main.rs             # egui entry point
│   ├── desktop/            # Desktop UI modules (render, dialogs, editor, settings, backups, ...)
│   ├── mobile/             # Touch UI (mod.rs, android.rs with the JNI clipboard bridge)
│   ├── vault.rs            # Vault format 8: save, load, profiles, history, backups
│   ├── crypto.rs           # Argon2id, HKDF, AES-GCM
│   ├── storage.rs          # Atomic writes, lock, bounded reads
│   ├── importers.rs        # CSV, Bitwarden, KeePass CSV and KDBX, browser CSV
│   ├── templates.rs        # Note templates stored encrypted in the vault profile
│   ├── i18n.rs, rtl.rs     # 29-language helpers and Arabic/Urdu shaping
│   └── ...                 # audit, breach, export, generator, profiles, qr, search, update, ...
├── android/                # Gradle project (NativeActivity), release signing config
├── installer/              # Inno Setup script, build and verify scripts, branding, locales
├── assets/                 # Locales (29 JSON catalogs), fonts, breach list, EFF and French word lists
├── docs/guide/             # illustrated user guide in 10 languages
├── docs/rust-windows-session.md
├── test/fixtures/          # V7 and V8 sample vaults
├── tests/                  # Rust integration tests
├── third_party/winit-0.30.13-patched/
├── .github/workflows/      # rust-ci.yml, android.yml, release.yml
├── CHANGELOG.md
├── SECURITY.md
├── THIRD_PARTY_NOTICES.md
├── LICENSE
└── README.md
```

---

## 🧪 Development

```powershell
cargo test --locked --release
cargo fmt --check
cargo check --locked --features mobile --lib
.\target\release\kitten-vault.exe --self-test report.json
```

Tests use temporary vaults and fictitious secrets. Never run automated checks on a personal `data/`
folder. The i18n test checks that every literal passed to the translation helpers exists in all 29
catalogs.

GitHub Actions workflows:

| Workflow | What it runs |
| --- | --- |
| `Rust CI` | `cargo fmt --check`, tests, release build, executable self-test, `cargo audit` |
| `Rust CI` (installer job) | Inno Setup build, install and uninstall cycle, installer artifact upload |
| `Android APK` | Native libraries for `arm64-v8a` and `x86_64`, Gradle setup, debug APK build and artifact upload |
| `Release` | On a `v*` tag: tests, installer build, GitHub release with `kitten-vault.exe` and `KittenVault-*-setup-x64.exe` |

---

## 📚 Documentation

- [User guide (10 languages)](docs/guide/en.md)
- [Windows session and sleep locking](docs/rust-windows-session.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

---

## 📜 License

Kitten Vault source is distributed under the MIT License (see `LICENSE`). Original code and logo
stay under MIT. The EFF word list, fonts and dependencies keep their own licenses; see
`THIRD_PARTY_NOTICES.md`.

---
Made with 🐱 by **KittenCode x eldex0**.
