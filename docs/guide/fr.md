# Guide utilisateur — Kitten Vault (Rust, 1.0.0)

![Kitten Vault](guide.svg)

Kitten Vault garde vos comptes, notes et codes TOTP dans un coffre local chiffré. Les vérifications de mise à jour ne transmettent aucune donnée du coffre.

## Installer et ouvrir

Lancez l’installateur `KittenVault-…-setup-x64.exe`. Par défaut l’installation est par utilisateur ; un administrateur peut choisir « Tous les utilisateurs » ou `/ALLUSERS`. Les coffres restent dans `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` après la désinstallation. Un fichier `.pmvault` peut être ouvert par double-clic ou passé à l’exécutable. `--data-dir DOSSIER` choisit le dossier des données.

## Déverrouiller et gérer les profils

Choisissez le profil, saisissez le mot de passe maître puis déverrouillez. Le menu Profils permet de créer un profil, renommer le profil actif ou changer le mot de passe maître. La lecture seule temporaire protège contre les modifications accidentelles.

## Comptes, notes et recherche

Créez un compte ou une note avec « Nouveau ». Recherchez, filtrez par catégorie, étiquette ou type, triez, épinglez et marquez en favori. La fiche affiche un compte, un générateur de mot de passe, un identifiant fictif, jusqu’à plusieurs codes TOTP avec étiquette et icône, des modèles de notes, un compteur de caractères et une vérification d’orthographe locale hors ligne.

## Générateur et import CSV

Le générateur règle la longueur, les chiffres, les symboles et les phrases (3 à 12 mots, français ou anglais) avec l’entropie estimée. Son historique reste en mémoire et disparaît au verrouillage. L’import CSV associe les colonnes, mémorise le mappage par fichier, signale les doublons et quasi-doublons, puis applique la rétention des sauvegardes. « Exporter en CSV… » demande confirmation car le fichier contient les mots de passe en clair.

## Sauvegardes

Les sauvegardes chiffrées sont dans `kitten-backups`, protégées par un fichier témoin. Créez-en une, testez sa restauration dans un dossier temporaire, restaurez en choisissant le profil à rouvrir, ou triez la liste. Vous pouvez aussi sauvegarder, exporter ou synchroniser vers un dossier OneDrive, Nextcloud, clé USB ou réseau sans écraser de fichier. La rétention se règle en nombre de copies et en jours ; les suppressions sont inscrites dans `deleted-backups.log`. Les sauvegardes automatiques peuvent être désactivées, quotidiennes ou hebdomadaires.

## Rapport de sécurité

Le rapport local signale les mots de passe vides, faibles, réutilisés ou anciens et les sites de la liste hors ligne connus pour des fuites. Filtrez par motif ou par texte et exportez le rapport en `.txt`.

## Réglages et entretien

Les réglages couvrent le thème, la langue (30 langues), le verrouillage automatique, le presse-papiers, les sauvegardes, la corbeille, les animations et le mode compact. L’option **Mises à jour automatiques** vérifie les versions stables sur GitHub. Si Kitten Vault est installé, une mise à jour téléchargée et vérifiée s’applique à la fermeture. Désactivez l’option pour utiliser le bouton de vérification manuelle.

## Sécurité et limites

Le coffre utilise AES-GCM, Argon2id et HKDF. Le verrouillage suit l’inactivité, le verrouillage de session Windows et la sortie de veille. La signature Authenticode de l’exécutable et de l’installateur nécessite un certificat non fourni. Le journal de diagnostic est dans `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`. Test automatique : `kitten-vault.exe --self-test rapport.json`. Limitations connues : pas de revue de sécurité indépendante, QR TOTP non scanné, anciennes sauvegardes liées à leur ancien mot de passe.
