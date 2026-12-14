# Tests réels des contrats Client API — #199

Les tests normaux restent hors réseau. Le test Rust live est ignoré et interdit en CI, sans commande Tauri ni changement de dépendance. `.env.example` documente les paramètres non secrets ; le lanceur ne charge aucun fichier dotenv. Ne jamais stocker de clé réelle dans Git, Vite, les variables Windows permanentes ou les secrets du runner.

## Exécution manuelle sur Windows

Utiliser un compte Windows de test séparé, un checkout propre et relu, une clé Client dédiée d'un sous-utilisateur autorisé sur un serveur de test. Arrêter le runner local avant l'essai et ne pas le relancer avant la fin. Le script refuse les processus Runner.Listener/Worker détectables et les environnements CI, mais ces contrôles ne constituent pas une isolation OS. Le lanceur compile d'abord avec Cargo, puis demande la clé via une invite masquée PowerShell 7. La clé transite par stdin du binaire de test, jamais dans les arguments ou l'environnement. Les copies temporaires en mémoire ne sont pas une garantie d'effacement intégral.

```powershell
pwsh -NoProfile -File ./scripts/test-panel-live.ps1 -Provider wisp -ApiVersion v1 -BaseUrl 'https://panel.example.test' -ServerIdentifier 'test-server'
```

Remplacer les exemples par le panel et le serveur autorisés. Pour Pterodactyl, choisir `-Provider pterodactyl -ApiVersion v1` (identifiant court) ou `v2` (UUID complet). WISP v2 n'est pas activé. Ne jamais coller la clé dans une conversation, un terminal distant piloté ou un rapport. Révoquer la clé de test après la session.

## Périmètre et rapport

Le module réutilise la validation HTTPS/DNS, la résolution épinglée, les limites de réponse, les en-têtes et le client sans proxy/redirection de `providers/http.rs`. Une liste fermée de GET couvre compte, première page serveurs, ressources, sous-utilisateurs et bases ; Pterodactyl ajoute sauvegardes et allocations. Les routes WISP proviennent du code existant et doivent être confirmées sur l'instance ; aucune supposition sur les sauvegardes, allocations ou schedules WISP. Aucune lecture de contenu de fichier, aucun WebSocket, aucune mutation. Les requêtes s'arrêtent sur 401/403/429, échec des deux contrôles de base ou erreur réseau.

La sortie JSON locale contient uniquement le nom générique de l'endpoint, statut HTTP, durée, type MIME JSON oui/non et structure à profondeur limitée. Les noms de champs proviennent d'une liste statique, les valeurs ne sont jamais affichées. Les réponses d'erreur ne sont pas enregistrées. Une réponse 200 ne valide pas toute la sémantique du contrat ; une 404 ne prouve pas l'absence de capacité. Une structure ne conserve que le premier élément de tableau. Créer ensuite des fixtures entièrement synthétiques, sans recopier de réponse réelle.

## Tests et limites

Deux tests unitaires vérifient la projection et la liste fermée des routes. La CI ordinaire ne doit pas passer `--ignored`. L'exécution réelle nécessite l'opérateur et son instance autorisée ; aucune clé n'est requise pour compiler ou exécuter les tests ordinaires. Les mutations, routes WISP non vérifiées, WebSocket et preuve de compatibilité complète restent hors périmètre.
