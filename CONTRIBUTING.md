# Contribuer à Kitten Vault

La cible testée est Windows 10/11 x64 avec Rust 1.89 ou plus récent.

```powershell
cargo test --locked --release
cargo build --locked --release
```

Installateur Windows (Inno Setup 6 ou 7 requis) :

```powershell
powershell -ExecutionPolicy Bypass -File .\installer\build-rust-installer.ps1
powershell -ExecutionPolicy Bypass -File .\installer\verify-rust-installer.ps1
```

Utilisez uniquement des dossiers temporaires et des données fictives dans les tests. Ne lancez jamais de contrôle automatisé sur un dossier `data/` personnel.

Le format du coffre (**8**) est indépendant de la version de l’application (**1.0.0**). Toute modification du stockage doit tester la réouverture, le mode lecture seule, les écritures échouées, l’historique, la restauration, le changement de mot de passe et les conflits. Ne renommez pas les constantes cryptographiques héritées.

`rust/lib.rs` contient la bibliothèque (coffre, chiffrement, export, outils, réglages) ; `rust/main.rs` démarre l'interface egui répartie dans `rust/desktop/` (`mod.rs` et sous-modules). Les tests Rust sont dans `tests/` et `test/fixtures/`. Les ressources publiques sont dans `assets/` et les guides dans `docs/guide/`.

Le code d’origine est sous licence MIT. Les contributions doivent être compatibles avec cette licence et conserver les attributions tierces. Les secrets de test doivent être clairement fictifs.
