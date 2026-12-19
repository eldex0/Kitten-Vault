# Kitten Vault · Open Kitten

## Portage Rust · 1.0.0

Application Windows compilée avec Rust et egui. Elle ouvre les coffres V8, propose un mode lecture seule et convertit les coffres V7 vers un nouveau fichier V8 après authentification de chaque profil.

```powershell
cargo build --locked --release
.\target\release\kitten-vault.exe
```

Le bouton **Ouvrir un fichier…** permet de choisir le coffre à utiliser. Le chemin d’un coffre peut aussi être passé directement à l’exécutable. `--data-dir DOSSIER` sélectionne le fichier `kitten.pmvault` dans le dossier indiqué. En mode portable, le dossier par défaut est `data` à côté de l’exécutable. Le marqueur `installed.mode` sélectionne le dossier utilisateur de l’édition installée.

La version Rust prend en charge les comptes, notes, favoris, étiquettes colorées et hiérarchiques, la recherche, le TOTP (plusieurs codes par compte avec étiquette et icône, barre de progression et alerte de décalage d’horloge), l’historique avec aperçu des versions sans secrets et limite réglable, la corbeille (restauration dans une catégorie choisie, tri par date de suppression, suppression définitive, vidage et rétention), les pièces jointes (type, icône, aperçu des images, import par lot ou glisser-déposer, nettoyage des pièces jointes inutilisées), les champs personnalisés illimités, la fusion de doublons, le renommage en masse des catégories et étiquettes, l’export JSON/Markdown sans secrets par défaut, le rapport de sécurité local avec liste hors ligne de sites connus pour fuites, filtre par motif ou par texte et export `.txt`, l’import CSV avec aperçu, mappage mémorisé par fichier, détection des doublons et quasi-doublons, l’export des comptes en CSV avec confirmation, les générateurs (longueur, chiffres, symboles, phrases avec entropie estimée et historique temporaire en mémoire), les identifiants et adresses fictifs, les modèles de notes avec compteur de caractères et vérification d’orthographe locale hors ligne, les profils, les copies de sauvegarde chiffrées (liste avec validité, format et profils, création, rétention en nombre et en jours avec journal `deleted-backups.log`, fichier témoin, test de restauration dans un dossier temporaire, restauration avec choix du profil, export vers un dossier ou une clé USB, synchronisation OneDrive/Nextcloud sans écrasement, sauvegardes automatiques quotidiennes ou hebdomadaires, copie avec mot de passe distinct et clé de récupération imprimable) et les 13 réglages avancés enregistrés dans `kitten-settings.json`. Les options Rust (`history_limit`, `hello_unlock`, `backup_schedule`, `backup_retention_days`) sont dans `kitten-options.json` et le journal local des actions sensibles dans `kitten-audit.log`. Les journaux de diagnostic sont dans `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs` avec rotation.

L’interface propose aussi des raccourcis clavier configurables (`kitten-shortcuts.json`), une palette de commandes (`Ctrl+K`), la mémorisation de la position et de la taille de la fenêtre (`kitten-window.json`), un panneau redimensionnable, des logos et icônes vectorielles, une animation d’ouverture du coffre, un mode compact, des filtres combinables, un tri par nom ou date, le surlignage de la recherche, une pagination de 40 documents par page, un aperçu au survol, des statistiques du coffre, le thème **Système** suivant Windows et neuf accents.

```powershell
cargo test --locked --release
```

L’installateur Windows reprend la palette sombre, les accents violet et menthe et l’identité de Kitten Vault. Sa compilation nécessite Inno Setup 6.7 ou 7.

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1
powershell -ExecutionPolicy Bypass -File .\installer\verify-rust-installer.ps1
```

L’installateur crée `release\KittenVault-1.0.0-setup-x64.exe`. Il s’installe par utilisateur par défaut ; un administrateur peut choisir une installation pour tous les utilisateurs (`/ALLUSERS`). Il associe les fichiers `.pmvault` (double-clic), met à jour une installation 1.0.0 existante et conserve les coffres dans `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` après la désinstallation. Le script accepte `-SignThumbprint` ou `KITTEN_SIGN_CERT` pour signer l’exécutable et l’installateur avec Authenticode (horodatage et vérification inclus) ; sans certificat, la signature est ignorée. `KITTEN_SIGN_REQUIRED=1` rend la signature obligatoire.

L’application et l’assistant d’installation proposent 30 langues hors ligne. L’application permet de changer de langue dans ses réglages. L’assistant suit la langue Windows ou accepte un code tel que `/LANG=de`.

Sous Windows, Kitten Vault recherche au démarrage puis toutes les 24 heures une version stable plus récente sur GitHub. Avec la version installée, il télécharge l’installateur officiel, vérifie son empreinte SHA-256 et l’exécute à la fermeture de l’application. Le mode d’installation est conservé. La version portable signale les nouvelles versions. Le réglage **Mises à jour automatiques** permet de choisir le contrôle manuel.

Le script de validation utilise une association de fichier réservée au test, une identité d’installation distincte et un dossier temporaire avec un coffre fictif. Il conserve les journaux d’installation, de réinstallation et de désinstallation. Pour tester le mode tous utilisateurs, exécutez le script avec `-AllUsers` depuis une session PowerShell administrateur.

Guides utilisateur illustrés : [français](docs/guide/fr.md) · [English](docs/guide/en.md) · [中文](docs/guide/zh.md) · [हिन्दी](docs/guide/hi.md) · [español](docs/guide/es.md) · [العربية](docs/guide/ar.md) · [বাংলা](docs/guide/bn.md) · [português](docs/guide/pt.md) · [Bahasa Indonesia](docs/guide/id.md) · [اردو](docs/guide/ur.md). Détails sur le verrouillage de session et la veille : [docs/rust-windows-session.md](docs/rust-windows-session.md).

## Vault compatibility

The vault format is **8**. The data directory contains `kitten.pmvault`, `kitten-settings.json`, and `kitten-backups/`. On first launch, the V7 conversion action lets you select an old vault. Every profile must be authenticated. Conversion creates and checks a new file, preserves the original V7 vault, and refuses to overwrite an existing vault. Later changes are not copied back to V7.

## Security and limits

Contents are encrypted with AES-GCM, with keys derived using Argon2id and HKDF. There has been **no independent security audit**. Read [SECURITY.md](SECURITY.md) for the threat model and private vulnerability reporting.

Attachments are limited to **10 MiB per file and 50 MiB per profile**, including history. Removed attachments remain in earlier versions. Exporting an attachment writes plaintext to the chosen destination. CSV import accepts up to 5 MiB and 10,000 rows; preview shows at most 200 rows. Search displays 40 results per page. CSV duplicates by site, username, and URL are skipped rather than merged. TOTP QR scanning is not supported. The security report uses local heuristics, without a breached-password database. Older backups keep their original master passwords. Do not write to the same vault with an older application or external editor.

The executable provides an isolated `--self-test PATH.json` mode. Tests use temporary vaults and fictitious secrets.

## Project information

- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [User guides (10 languages)](docs/guide/fr.md)
- [Windows session and sleep locking](docs/rust-windows-session.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)

Original code and logo are available under the [MIT License](LICENSE). The EFF wordlist and dependencies retain their own licenses. GitHub workflows validate sources and build Windows artifacts; they do not publish a release automatically.
