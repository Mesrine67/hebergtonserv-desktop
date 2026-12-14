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

## Préparer une comparaison native sans installer sur l’hôte

Utiliser deux `hebergtonserv-desktop.exe` de builds Windows x64 **Release**
dont le commit et le SHA-256 sont connus, idéalement avec la même version
applicative et exactement le même mode de compilation. Passer les chemins
absolus, les deux SHA-256 et les commits complets à
`scripts/prepare-startup-smoke.ps1` :

```powershell
./scripts/prepare-startup-smoke.ps1 -BaselineExecutable $baselineExe -BaselineSha256 $baselineDigest -BaselineSourceCommit $baselineCommit -CandidateExecutable $candidateExe -CandidateSha256 $candidateDigest -CandidateSourceCommit $candidateCommit
```

Le script ne compile, n’installe et ne lance rien. Dans le dossier retourné,
ouvrir manuellement les quatre `.wsb` dans l’ordre `01-baseline`,
`02-candidate`, `03-candidate`, `04-baseline`. Fermer chaque Sandbox avant
d’ouvrir le suivant. L’invité démarre sans réseau ni profil réutilisé. Il ne voit
que l’exécutable vérifié, son reçu, le script d’essai, et son propre dossier de
résultat. Le SHA-256 garantit les octets utilisés, pas le lien du binaire à un
commit déclaré. Employer uniquement des exécutables issus de builds de confiance.

Comparer les quatre `startup.json` uniquement s’ils indiquent `success`,
avec la même version Windows et une version WebView2 enregistrée unique et
identique. Un WebView2 manquant est un échec du prérequis, pas une mesure de
performance ; consulter la
[détection officielle WebView2](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution#detect-if-a-webview2-runtime-is-already-installed).
`nativeWindowMs` mesure la fenêtre native répondante. `welcomeButtonReadyMs`
mesure la première observation via accessibilité du bouton « Démarrer
HébergTonServ » visible et activé, sans cliquer dessus. Ce n’est ni le premier
paint du splash ni la validation de toutes les routes IPC. Les octets privés,
working set et temps CPU à ce point concernent le processus de l’application,
pas l’ensemble de WebView2. Un rapport absent, en cours ou en échec ne vaut
jamais réussite ; fermé ou bloqué, le Sandbox peut être relancé avec une
nouvelle préparation sans écraser un reçu précédent.

Ces essais ne testent ni autostart masqué, ni échec d’import forcé, ni
installateur/updater. Pour les installateurs publiés, conserver le
[smoke MSI/NSIS existant](windows-installer-smoke.md). Le harnais se vérifie
sans lancer de Sandbox avec
`pwsh -NoLogo -NoProfile -File scripts/__tests__/startup-smoke-staging.test.ps1`.

La CI Windows exécute également ce test de préparation sur des fichiers
synthétiques non exécutables. Cette vérification protège l’ordre A/B+B/A,
les empreintes, les montages isolés et le refus d’exécution sur l’hôte ; elle
ne constitue pas un résultat de démarrage réel ni un benchmark.
