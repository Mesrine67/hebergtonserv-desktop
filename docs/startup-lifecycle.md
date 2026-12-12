# Démarrage Tauri : comparaison des architectures (#210)

## Première étape dans cette PR
Le point d'entrée ne charge plus App, TaskManager ni les workers Monaco de façon statique. Le splash est rendu avant le déclenchement du chargement asynchrone; Suspense suit le chargement effectif des modules, sans délai fixe de 500 ms. Cela ne garantit pas un premier paint ni une réduction de durée mesurée. La frontière d'erreur affiche un message générique et permet un rechargement. Le signal natif show_ready_main_window et l'introduction de marque restent inchangés. Le gestionnaire de tâches conserve son routage séparé.

## Références et prototype à comparer (non livré)
- [OpenCode config](https://github.com/anomalyco/opencode/blob/799b2623cbb1c0f19e045d87c2c8593e83678bc0/packages/desktop/src-tauri/tauri.conf.json), [initialisation](https://github.com/anomalyco/opencode/blob/799b2623cbb1c0f19e045d87c2c8593e83678bc0/packages/desktop/src-tauri/src/lib.rs) : création explicite, attente bornée et splash conditionnel.
- [OpenChamber historique](https://github.com/openchamber/openchamber/blob/996ffb08ee71689ab4b2b53b5d24412dd55d6e3a/packages/desktop/src-tauri/src/main.rs#L3457-L3640) : une fenêtre réutilisée, état de démarrage, géométrie.
- [Benchmark startup](https://github.com/openchamber/openchamber/blob/1232eeb7bb6fdd94586e4e48bf7f669e33e10e0e/scripts/profile-startup.mjs) : distinguer paint, splash, interface utilisable.

Prototyper séparément main create:false et splash statique sans IPC ni scripts tiers, uniquement pour lancement normal. Créer main explicitement en Rust; état prêt confirmé par main, fermeture du splash, timeout et récupération mono-fenêtre si le second WebView échoue. Ne pas importer les CSP permissifs, scripts injectés ni versions de plugins des références. TAURI.md documente HRESULT 0x8007139F : reproduire sur profil Windows jetable. Ne pas déployer le prototype avant preuve native; envisager le splash mono-fenêtre si plus fiable. Pas de connexion WISP, SSH, Bun sidecar ou réseau nécessaire au démarrage. Respecter #150, #154, #170, #171. Tauri 2 et pnpm production restent inchangés.

## Vérification
- Typecheck, lint, Vitest et build pnpm; lane Bun existante, Node pour Vitest. Vérifier manifest Vite et absence de dépendance lourde du point d'entrée; comparer taille des chunks.
- Profil Windows jetable : démarrage normal, autostart masqué, tray, seconde instance, Snap Layout, intro, task manager, échec import, rechargement et fermeture.
- A/B alterné, mêmes WebView2 et paramètres; mesurer spawn, premier paint, interface utilisable et mémoire. Pas de gain revendiqué.
- Ne pas utiliser de profil quotidien, de clés panel ou d'accès SSH; aucune publication avant tests. 
