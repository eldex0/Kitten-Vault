# Verrouillage de session et veille (Windows)

Kitten Vault se verrouille dans trois cas liés à Windows :

1. **Verrouillage de session** — toutes les secondes, `session::locked()` interroge
   `WTSQuerySessionInformationW(WTSSessionInfoEx)` pour la session courante. Tout état
   autre que « actif » (`WTSActive`) ou « déverrouillé » (`WTS_SESSIONSTATE_UNLOCK`)
   déclenche le verrouillage du coffre. La règle est isolée dans
   `session::is_locked_state(state, flags)` pour être testée hors Windows.
2. **Mise en veille ou hibernation** — au réveil, l’écart entre deux images de
   l’interface dépasse 15 secondes ; `Workspace::should_lock` verrouille alors le coffre
   même si la session Windows n’a pas changé. La règle est dans
   `session::pause_requires_lock(gap_secs)`.
3. **Inactivité** — le délai réglé dans les réglages (`auto_lock_minutes`) s’applique
   depuis la dernière interaction ou l’ouverture du coffre.

## Tests automatiques

Le test unitaire `session::tests::session_lock_and_sleep_pause_rules` vérifie les
combinaisons d’état de session et de drapeaux ainsi que le seuil de pause (14,9 s ne
verrouille pas, 15 s et plus verrouillent, horloge inversée verrouille).

## Limites

Le comportement réel de `WTSQuerySessionInformationW` sur une session verrouillée,
déverrouillée puis mise en veille n’a pas été observé dans une session Windows
interactive pendant le développement. À refaire manuellement : verrouiller la session
(Win+L), attendre, déverrouiller et constater l’écran de connexion au coffre ; mettre
l’ordinateur en veille, le réveiller et constater le verrouillage.
