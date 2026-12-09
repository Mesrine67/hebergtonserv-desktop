# HébergTonServ Desktop v0.5.0

## Sécurité et stabilité

- Permissions Tauri séparées par fenêtre et ACL explicite des commandes IPC ; console détachée dédiée (#177).
- Transactions JSON sérialisées, fichiers temporaires uniques, sauvegardes et compensation des écritures Credential Manager (#178, #183). Rejet des formats inconnus ou absents et protection des sauvegardes orphelines.
- Client HTTP commun avec validation TLS/DNS préservée et limite de 16 opérations simultanées (#179).
- Console Wings : sortie traitée par lots, mémoire bornée, isolation par route et nettoyage des connexions (#180, #183).

## Toolchain et distribution

- Vérification Bun des versions, intégrités et patch Monaco installé (#181). pnpm reste la toolchain de production.
- Sidecar Bun expérimental : framing UTF-8 borné, tests de binaire Windows/Linux (#182). Non embarqué dans l'application.
- Vérification des URLs de téléchargement direct, correspondance des signatures d'updater, des SHA-256 et des fichiers téléversés avant publication (#154). La validation cryptographique des signatures reste celle de Tauri ; ces contrôles n'équivalent pas à une signature Authenticode.

## Limites et suite

- Les tests sur installation/mise à jour Windows, la récupération après arrêt brutal, l'isolation native d'une console à un seul serveur, le transport Wings natif, les benchmarks Bun et la supervision du sidecar restent suivis dans #150–154, #170 et #171. L'assistant IA #138 demeure exclu.
