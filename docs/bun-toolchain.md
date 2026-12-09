# Bun : intégration progressive

Suivi : #170 (toolchain), #171 (sidecar), #154 (release).

Bun 1.4.5 est épinglé dans .bun-version. Le Runner Manager existant est compilé avec Bun via scripts/build-runner.ps1. Les workflows de release normal et de récupération utilisent setup-bun épinglé. Le cache des paquets Bun est isolé sous E:\DevCaches\hebergtonserv-desktop\bun-cache sur le runner Windows.

## Migration expérimentale

La source de vérité reste pnpm-lock.yaml jusqu'à validation. Ne pas committer un lock généré sans revue. Dans un checkout jetable :

```sh
bun pm migrate
bun scripts/check-bun-migration.mjs
bun install --frozen-lockfile --ignore-scripts
bun scripts/check-bun-migration.mjs --installed
bun run check:bun
bun run test:runner
bun scripts/check-bun-runner.mjs
bun run test:sidecar
```

La CI Bun teste Windows et Linux sur des runners GitHub hébergés, sans secrets de publication. Elle valide le patch Monaco, les overrides de sécurité, le frontend et le CLI. Node est conserve pour Vitest et les tests CLI existants : Vitest 5.1.1 utilise child.channel.unref(), non implemente par Bun 1.4.5. Le typecheck, lint, build et les tests du sidecar restent executes avec Bun. La CI pnpm et les commandes Tauri de production restent en place. Ne pas fusionner si les checks échouent. Avant bascule définitive : comparer les résolutions et la taille/temps froid-chaud, tester l'installation MSI/NSIS, l'updater et la récupération signée. Ne pas affaiblir les politiques de scripts ou d'ancienneté pour faire passer la CI.

## Sidecar (prototype non embarqué)

Les exemples niraj-khatiwada/tauri-bun (kkrpc) et lott-ai/tauribun (oRPC sur stdio) illustrent le découplage. On conserve Rust pour SSH, Credential Manager, authentification, stockage, contrôle d'accès et réseau sensible. Aucun plugin tiers ni permission shell ajoutés.

Le prototype scripts/sidecar/main.ts est un processus stdio avec une seule méthode de diagnostic, sans accès réseau ou fichiers. Lancer `bun scripts/sidecar/main.ts` puis saisir `{"id":"demo","version":1,"method":"diagnostic.version"}`. Compiler manuellement sur Windows avec `bun build scripts/sidecar/main.ts --compile --target bun-windows-x64 --outfile dist-runner/hts-sidecar-prototype.exe`. Aucun intégration runtime ou publication par défaut. Avant intégration : plafonner les buffers avant lecture, validation de framing, timeouts, supervision Rust, arrêt, contrôle d'intégrité et ACL restreinte. Ne pas ajouter de serveur HTTP local ni transférer de secrets.

Sources : https://bun.com/docs/pm/cli/install ; https://v2.tauri.app/develop/sidecar/ ; https://github.com/niraj-khatiwada/tauri-bun ; https://github.com/lott-ai/tauribun .

## Vérification des résolutions de sécurité (#170)

Le contrôle examine les entrées réellement résolues dans bun.lock, compare leur version et leur intégrité SHA-512 à pnpm-lock.yaml, puis vérifie le fichier Monaco installé et la version de DOMPurify que Monaco résout. Il ne valide pas encore la parité complète du graphe ni les performances. Les exemptions d'ancienneté restent épinglées à une version précise, conformément à la documentation Bun. La production reste sur pnpm ; les installateurs et mises à jour devront être testés avant un changement de gestionnaire.
