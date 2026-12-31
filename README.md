# Kitten Vault · Open Kitten

## Rust port · 1.0.0

Windows desktop application built with Rust and egui. It opens V8 vaults, supports a read-only mode, and converts V7 vaults to a new V8 file after every profile is authenticated.

```powershell
cargo build --locked --release
.\target\release\kitten-vault.exe
```

Use **Open file…** to pick a vault. You can also pass a vault path directly to the executable. `--data-dir FOLDER` selects `kitten.pmvault` inside the given folder. In portable mode, the default folder is `data` next to the executable. The `installed.mode` marker selects the user data folder for the installed edition.

## Features

- **Vaults and profiles** — Create, open, and edit V8 vaults. Create and rename profiles, give each profile an avatar and a color, change the master password with a strength meter, and keep encrypted backups. The start screen lists the recent vaults.
- **Documents** — Accounts, secure notes, favorites, colored and hierarchical tags, search with an in-memory history of the last five searches (never written to disk), click a tag to filter on it, open a document URL in the browser, custom fields, duplicate merge, bulk renaming of categories and tags, and 40-document pagination.
- **Attachments** — Type and icon detection, image previews, batch import or drag-and-drop, and cleanup of unused attachments.
- **TOTP** — Multiple codes per account with label and icon, progress bar, and clock drift warning.
- **History and trash** — Version history with secret-free diffs and adjustable limit. Trash with restore into a chosen category, deletion date sorting, permanent delete, empty action, and retention policy.
- **Export** — JSON or Markdown export without secrets by default, CSV export of accounts with confirmation, and plain-text bulk export to Bitwarden (JSON) or KeePass (CSV).
- **Security report** — Local heuristic report with an offline list of known breach sites, filter by reason or text, and plain-text export.
- **CSV import** — Preview, per-file column mapping memory, duplicate and near-duplicate detection, and explicit import of near-duplicates. Import from Bitwarden (JSON), KeePass (CSV and KDBX), Chrome, Edge and Firefox. A backup is created before every import.
- **Generators** — Passwords with adjustable length, digits, and symbols; passphrases from 3 to 12 words in French or English with entropy estimate and temporary in-memory history.
- **Notes and tools** — Note templates, character counter, offline spell checking, and fake identity and address generation.
- **Backups** — Encrypted backups with validity, format, and profile checks; manual creation; retention in count and days with `deleted-backups.log`; witness file; restore test in a temporary folder; restore with profile selection; search inside a backup before selective restore; on-demand integrity check of the vault from the backups screen; export to a folder or USB drive; OneDrive/Nextcloud sync without overwriting; daily or weekly schedule; encrypted copy with a separate password; printable recovery key.
- **Settings** — 13 settings stored in `kitten-settings.json`. Rust options (`history_limit`, `hello_unlock`, `backup_schedule`, `backup_retention_days`) are in `kitten-options.json`. Sensitive actions are logged locally in `kitten-audit.log`.
- **Interface** — Keyboard shortcuts in `kitten-shortcuts.json` including copy of the selected password or user name, command palette (`Ctrl+K`), window position and size memory in `kitten-window.json`, resizable sidebar, vector icons and service logos, vault-opening animation, compact mode, combined filters, name/date sorting, search highlighting, hover preview, vault statistics, **System** theme that follows Windows, and nine accent colors.
- **Languages** — 29 offline application languages (566 translated strings in the 29 catalogs under `assets/locales/`) plus the installer messages, so 30 languages in total for the application and installer. Windows language detection in Automatic mode.
- **Arabic and Urdu** — Right-to-left text shaping with contextual forms, lam-alef ligatures, and mirrored navigation and panels in `rust/rtl.rs`.
- **Security** — Local integrity report at startup, failure counter with 30-second lockout after 5 failures and 5-minute lockout after 10 failures, secret zeroing in memory, reload after external changes, inactivity lock measured from unlock, global `Ctrl+Alt+L` hotkey, clipboard clearing on close, optional protection of the window against screen captures, secret masking when the window loses focus, optional Windows Hello unlock, offline breach-site list, temporary read-only mode, clear message when another instance holds the vault, and secure overwrite of deleted backups.

## Tests

```powershell
cargo test --locked --release
```

The executable also provides an isolated `--self-test PATH.json` mode. Tests use temporary vaults and fictitious secrets. CI runs formatting, tests, the release build and self-test, `cargo audit`, and the Windows installer build and verification.

## Windows installer

The installer uses the Kitten Vault dark palette, violet and mint accents, and original branding. Building it requires Inno Setup 6.7 or 7.

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1
powershell -ExecutionPolicy Bypass -File .\installer\verify-rust-installer.ps1
```

The build script creates `release\KittenVault-1.0.0-setup-x64.exe`. The installer defaults to a per-user install; an administrator can request an all-users install with `/ALLUSERS`. It associates `.pmvault` files with double-click opening, updates an existing 1.0.0 installation, and keeps vaults in `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` after uninstall. Use `-SignThumbprint` or `KITTEN_SIGN_CERT` to sign the executable and installer with Authenticode, including timestamping and verification. Without a certificate, signing is skipped. `KITTEN_SIGN_REQUIRED=1` makes signing mandatory.

The verify script uses a test-only file association, a separate installation identity, and a temporary folder with a fictitious vault. It keeps install, reinstall, and uninstall logs. Run it with `-AllUsers` from an administrator PowerShell session to test all-users mode.

The installer follows the Windows language or accepts a code such as `/LANG=de`.

## Automatic updates

On Windows, Kitten Vault checks GitHub at startup and every 24 hours for a newer stable release. The installed edition downloads the official installer, verifies its SHA-256 digest, and runs it when the application closes. The installation mode is preserved. The portable edition reports new versions. The **Automatic updates** setting can be switched to manual checks.

## Vault compatibility

The vault format is **8**. The data directory contains `kitten.pmvault`, `kitten-settings.json`, and `kitten-backups/`. On first launch, the V7 conversion action lets you select an old vault. Every profile must be authenticated. Conversion creates and checks a new file, preserves the original V7 vault, and refuses to overwrite an existing vault. Later changes are not copied back to V7.

## Security and limits

Contents are encrypted with AES-GCM, with keys derived using Argon2id and HKDF. There has been **no independent security audit**. Read [SECURITY.md](SECURITY.md) for the threat model and private vulnerability reporting.

Attachments are limited to **10 MiB per file and 50 MiB per profile**, including history. Removed attachments remain in earlier versions. Exporting an attachment writes plaintext to the chosen destination. CSV import accepts up to 5 MiB and 10,000 rows; preview shows at most 200 rows. Search displays 40 results per page. CSV duplicates by site, username, and URL are skipped rather than merged. TOTP QR codes are decoded offline from an image or the clipboard. The security report uses local heuristics, without a breached-password database. Older backups keep their original master passwords. Do not write to the same vault with an older application or external editor.

## Documentation

- [User guides (10 languages)](docs/guide/en.md)
- [Windows session and sleep locking](docs/rust-windows-session.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

Original code and logo are available under the [MIT License](LICENSE). The EFF wordlist and dependencies retain their own licenses. GitHub workflows validate sources and build Windows artifacts. A push of a `v*` tag builds the installer and publishes a GitHub release.
