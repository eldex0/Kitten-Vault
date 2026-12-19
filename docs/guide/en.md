# User guide — Kitten Vault (Rust, 1.0.0)

![Kitten Vault](guide.svg)

Kitten Vault keeps your accounts, notes and TOTP codes in an encrypted local vault. Update checks do not send vault data.

## Install and open

Run `KittenVault-…-setup-x64.exe`. Installation is per-user by default; an administrator can choose all users or `/ALLUSERS`. Vaults stay in `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` after uninstalling. A `.pmvault` file opens by double-click or as an argument. `--data-dir FOLDER` selects the data folder.

## Unlock and profiles

Choose the profile, enter the master password and unlock. The Profiles menu creates a profile, renames the active one or changes the master password. Temporary read-only mode guards against accidental changes.

## Accounts, notes and search

Create an account or note with "New". Search, filter by category, tag or type, sort, pin and favourite. The detail pane shows an account, a password generator, a fictional username, several TOTP codes with label and icon, note templates, a character counter and a local offline spell check.

## Generator and CSV import

The generator sets length, digits, symbols and passphrases (3 to 12 words, French or English) with estimated entropy. Its history stays in memory and disappears on lock. CSV import maps columns, remembers the mapping per file, flags duplicates and near-duplicates and applies backup retention. "Export to CSV…" asks for confirmation because the file holds plaintext passwords.

## Backups

Encrypted backups live in `kitten-backups` with a sentinel file. Create one, test its restore in a temporary folder, restore with a chosen profile, or sort the list. You can also save, export or sync to a OneDrive, Nextcloud, USB or network folder without overwriting files. Retention uses a copy count and days; deletions are logged in `deleted-backups.log`. Automatic backups can be off, daily or weekly.

## Security report

The local report lists empty, weak, reused or old passwords and sites from the offline known-breach list. Filter by reason or text and export the report as `.txt`.

## Settings and maintenance

Settings cover theme, language (30 languages), auto-lock, clipboard, backups, trash, animations and compact mode. Automatic updates check GitHub for newer stable releases. The installed edition applies a verified update when you close Kitten Vault.

## Security and limits

The vault uses AES-GCM, Argon2id and HKDF. Locking follows idle time, Windows session lock and wake from sleep. Authenticode signing of the executable and installer needs a certificate that is not provided. Diagnostic logs are in `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`. Self-test: `kitten-vault.exe --self-test report.json`. Known limits: no independent security audit, no TOTP QR scanning, old backups keep their old master password.
