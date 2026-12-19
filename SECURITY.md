# Security

Kitten Vault 1.0.0 is a local password manager built with Rust and egui. It has no synchronization or telemetry. It has **not** received an independent cryptographic security audit.

Automatic update requests contact the official GitHub release endpoint over HTTPS. They carry no vault data. Kitten Vault checks the expected release file name, size and GitHub SHA-256 digest before running the installer. Update trust depends on the security of the upstream GitHub repository and the system TLS trust store.

## Reporting a vulnerability

Use GitHub's private **Security → Report a vulnerability** feature if enabled. Otherwise, request a private contact channel from the maintainer before sharing details. Do not attach a personal vault, TOTP key, password, real CSV export, or backup. Provide a minimal reproduction using fictitious data and identify the affected versions.

## Protection model

- Argon2id derives keys from the master password; HKDF separates their uses.
- AES-GCM protects contents and authenticates profile integrity.
- The application retains vault format 8 and its cryptographic constants. Rebranding or changing the application version must not change those constants.
- An interprocess lock and vault fingerprint detect conflicting writes between cooperating instances. Older applications and external editors can bypass the lock. Network and synchronized folders are not guaranteed.
- Backups remain encrypted with their original master passwords.

## Limits

Encryption cannot protect against malware active during an unlocked session. The application and the operating system cannot guarantee physical erasure of secrets from memory or disk. Other software can read or retain clipboard contents. Exported attachments are plaintext. Deleting a document does not remove its copies from older backups.

The password report uses local heuristics without a breached-password database. Keeping TOTP keys in the same vault is convenient but does not provide the separation of a dedicated authenticator device.

Windows binaries built without a configured Authenticode certificate are unsigned. SHA-256 checksums detect changed downloads, but do not authenticate the publisher.
