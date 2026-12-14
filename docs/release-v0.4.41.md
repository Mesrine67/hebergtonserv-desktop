# HébergTonServ Desktop v0.4.41

## Sécurité

- Cross-spawn 7.1.1 : correctifs des alertes #14, #17 et #18 (PR #174).
- Minimatch 11.0.10 : correctifs des alertes #16 et #19 (PR #174).
- Migration de ssh-key vers 0.7.0 et de RSA vers 0.10.0 : correction de l'alerte #13 (PR #175).
- Conservation du commentaire et de l'empreinte des clés publiques lors du chiffrement ; tests de génération, chiffrement et déchiffrement des clés Ed25519, ECDSA et RSA.

## Distribution et qualité

- Vérification automatique de la cohérence des versions package.json, Cargo.toml, Cargo.lock et Tauri dans la CI, la publication et la reprise de release (issue #154, première étape).
- Les installateurs MSI/NSIS, leurs signatures d'updater, le manifeste latest.json, les exécutables autonomes et les sommes SHA-256 suivent la procédure de publication existante.
- Aucun changement des formats de stockage ni des permissions Tauri dans cette version ; l'assistant IA expérimental reste hors de la version stable.
