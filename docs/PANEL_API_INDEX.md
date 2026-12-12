# HébergTonServ Desktop — Index des API de panels

Mise à jour : 2026-11-03. Cet index distingue **la version du logiciel Panel** de **la version du contrat HTTP/API**. Il ne prétend pas que tous les endpoints répertoriés sont implémentés.

## Contrats et en-têtes utilisés

| Fournisseur | Sélection dans l'app | `Accept` | Niveau de preuve |
| --- | --- | --- | --- |
| WISP | Détection automatique; v1 documentée par défaut | `application/vnd.wisp.v1+json` | Documenté dans WISP Client API |
| WISP | v2 expérimentale, jamais choisie automatiquement | `application/vnd.wisp.v2+json` | **Contrat non confirmé par la documentation fournie** |
| Pterodactyl | Détection automatique par essai v1, puis JSON/v2 si nécessaire | `application/vnd.pterodactyl.v1+json` puis `application/json` | Compatibilité v1 historique et contrat v2 documenté |

Les requêtes Client API utilisent `Authorization: Bearer <jeton>`, `User-Agent: HebergTonServ-Desktop/<version>`, `Content-Type: application/json` et le `Accept` détecté. La documentation WISP autorise aussi le cookie `wisp_session`, mais son endpoint API Login montre lui-même un en-tête `Authorization: Bearer APITOKEN`; il ne s'agit donc pas d'un bootstrap documenté par e-mail/mot de passe seul. L'application ne lit aucun cookie du navigateur et ne prétend pas créer une clé sans accès Client API préalable.

La présence de **WISP Panel v2.10.x** dans un changelog ne prouve **pas** qu'un contrat `vnd.wisp.v2+json` existe. Ne pas activer cette option automatiquement. Elle doit être testée sur une instance dont la compatibilité est confirmée, sans exposer de jetons ni de cookies. Pterodactyl API 2.0 conserve le préfixe `/api/client` : **v2 n'est pas un segment de route**.

## Couverture actuelle dans le code

| Fonction | WISP | Pterodactyl 1.x / 2.x | Code |
| --- | --- | --- | --- |
| Connexion avec e-mail/mot de passe | Le point de terminaison WISP Login est documenté avec un Bearer API existant; pas de bootstrap documenté sans jeton | L'API publique ne fournit pas d'échange identifiants → clé Client; connexion navigateur + clé Client API nécessaire (2FA/CAPTCHA inclus) | `commands/panels.rs`, `pages/WispLoginPage.tsx` |
| Détection du fournisseur et du contrat | Détection WISP puis repli Pterodactyl v1 / JSON v2 sur erreurs de route/format; jamais sur 401/403 | Version mémorisée après réponse compte valide | `providers/http.rs`, `commands/panels.rs` |
| Connexion par jeton, compte | Présent via `/api/client/auth/@me` | Présent via `/api/client/account` | `providers/http.rs`, `commands/panels.rs` |
| Liste des serveurs avec pagination | Présent | Présent | `providers/http.rs` |
| Statistiques des serveurs | Présent | Présent | `providers/http.rs` |
| Liste des clés API | Présent si endpoint exposé | Présent | `providers/wisp.rs`, `providers/pterodactyl.rs` |
| Créer / révoquer clé API | Non activé (contrat non vérifié) | Présent | `providers/*.rs` |
| Liste des clés SSH | Selon prise en charge du panel | Présent si endpoint exposé | `providers/*.rs` |
| Créer / supprimer clés SSH | Non activé (contrat non vérifié) | Présent si endpoint exposé | `providers/*.rs` |
| Console interactive, commandes, websocket | Implémentation initiale via API Client + WebSocket Wings, à vérifier selon le panel | Implémentation initiale via API Client + WebSocket Wings, à vérifier selon la version | `commands/panels.rs`, `pages/ServerConsolePage.tsx` (PR #79) |
| Liste des sous-utilisateurs d’un serveur | GET `/api/client/servers/{identifier}/subusers` observé sur le client web WISP v4.0.19 (Bearer API à confirmer; pagination `page`/`per_page`) | GET `/api/client/servers/{identifier}/users` (1.x, identifiant court) et GET `/api/client/servers/{server_uuid}/users` (2.x, UUID), lecture seule | `providers/wisp.rs`, `providers/pterodactyl.rs`, `commands/panels.rs`, `PanelServersPage.tsx` |
| Fichiers — lister un dossier et lire un fichier texte | Routes observées sur WISP Client (`/files/directory`, `/files/read`) | GET `/files/list` et `/files/contents` ; pagination/identifiant selon version | Lecture intégrée, sans écriture ni téléchargement binaire |
| Bases de données — lister les bases et afficher les champs disponibles | GET `/databases?include=host` observé sur WISP | GET `/databases`, `include=password` selon permissions | Lecture intégrée ; création, rotation et suppression désactivées |
| Sauvegardes et allocations réseau | Non pris en charge (contrat non vérifié) | Lecture seule, pagination des sauvegardes et allocations | `providers/inventory.rs`, `components/panel-server-inventory.tsx` |
| Tâches planifiées | Non implémenté | Non implémenté | À traiter par capacités incrémentales |
| Opérations Admin / Application | Non implémenté | Non implémenté | Ne pas mélanger les droits Client / Admin |

La console intégrée (#79) récupère à la demande des identifiants temporaires via `GET /api/client/servers/{identifier}/websocket`, puis établit une connexion WSS côté client Tauri. L'API Client ne fournit pas de droits administrateur ; l'accès dépend du panel et des permissions. Cette implémentation ne garantit pas encore une compatibilité exhaustive WISP/Pterodactyl ni un test sur toutes leurs versions. Aucun jeton éphémère ne doit être conservé dans les journaux.

Le journal API conserve maintenant, en mémoire volatile, la méthode HTTP, le statut, le type MIME, la durée et une vue JSON expurgée des réponses valides. Les clés de secret, identifiants, e-mails, noms, chemins, URLs et adresses sont masqués ; le JSON est limité à 12 Kio par événement. Les requêtes, en-têtes, cookies, corps non JSON et contenus de fichiers ne sont jamais enregistrés.

Les méthodes de test réseau appellent les endpoints réels **uniquement** quand l'utilisateur vérifie un panel configuré ; les tests unitaires utilisent des valeurs fictives et n'utilisent pas d'identifiants.

## Documentation WISP — index des domaines

Racine : [API Client WISP](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15). La documentation Client indique la pagination `page`, `per_page` (maximum annoncé : 25), le Bearer, les types JSON et le User-Agent.

| Domaine | Référence | Statut d'intégration |
| --- | --- | --- |
| Compte / clés API | [Account](https://gamepanel.notion.site/Account-79d8bd9c92884be4ab6faeff86660881) | Partiel |
| Liste serveurs / ressources / alimentation | [Servers](https://gamepanel.notion.site/Servers-2ec8bc84533d44db86d7cdae037c7d7a) | Liste et ressources |
| Monitoring / mise à jour / réinstallation | [Advanced](https://gamepanel.notion.site/Advanced-4db1ce99142e47b2bcafdaf19365c6f9) | À faire |
| Connexion | [Authentication](https://gamepanel.notion.site/Authentication-6a851a0788294a64b336164f3ac25054) | Login API documenté avec Bearer préexistant |
| Admin | [Admin API](https://gamepanel.notion.site/Admin-API-8485ff969253496592ee0f289e9f525c) | À faire ; la page publique est un stub |
| Allocations / Audit Logs | [WISP Client API](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15) | À faire |
| Backups / Databases / Database Host | [WISP Client API](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15) | À faire |
| FastDL / File manager | [WISP Client API](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15) | À faire |
| Modpacks / Mods | [WISP Client API](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15) | À faire |
| Schedules / Scheduled tasks / Startup | [WISP Client API](https://gamepanel.notion.site/Client-API-b76f787c2cbb4970b8dcca7f20104a15) | À faire |
| Sous-utilisateurs | Le client web WISP v4.0.19 utilise `GET /api/client/servers/{identifier}/subusers`. Route observée sur le panel de test (réponse paginée `data` + `meta`); prise en charge ajoutée. L’authentification Bearer par jeton API reste à confirmer sur cette instance. |
| Évolutions produit | [WISP Changelog](https://gamepanel.notion.site/WISP-Changelog-201ec094c23d8019a02bef6a5ba872a2) | Version du produit, pas version MIME |
| IP WISP / infra | [WISP IP's](https://gamepanel.notion.site/WISP-IP-s-0ad3628fb72d43029639d8caad7dea8d), [ips.txt](https://wisp.gg/ips.txt) | Référence réseau ; ne pas en déduire automatiquement une allowlist |

Ne pas réutiliser l'exemple `wisp_session` figurant dans certaines anciennes pages : il ne constitue pas un credential pour l'application.

## Documentation Pterodactyl — index

- [Version 2 / API Overview](https://docs.pterodactyl.io/v2/api), [liste Client API](https://docs.pterodactyl.io/v2/api/client-api/clientListClientServers), [compte](https://docs.pterodactyl.io/v2/api/client-api/clientGetAccount), [ressources](https://docs.pterodactyl.io/v2/api/client-api/clientGetServerResources), [websocket](https://docs.pterodactyl.io/v2/api/client-api/clientGetWebsocketCredentials).
- [API v1](https://docs.pterodactyl.io/v1/api) pour les panels 1.x et compatibilité historique.
- Sous-utilisateurs Client : [v1 — List Users](https://docs.pterodactyl.io/v1/api/client-server-users/get-list-users) avec l’identifiant court; [v2 — List server subusers](https://docs.pterodactyl.io/v2/api/client-api/clientListServerSubusers) avec UUID complet. La route HTTP est similaire mais le paramètre d’identification diffère.
- Permissions Client : [v1 — Show permissions](https://docs.pterodactyl.io/v1/api/client-general/get-show-permissions), [v2 — List server permissions](https://docs.pterodactyl.io/v2/api/client-api/clientListServerPermissions). Ce dernier renvoie la taxonomie des permissions disponibles, pas les permissions d’un sous-utilisateur.
- [Authentification v2](https://docs.pterodactyl.io/v2/api/authentication/authLogin) : flux de session **distinct** de la clé Bearer Client; le mot de passe n'est pas transformé par l'API publique en clé Client. L'application guide vers le navigateur et détecte le contrat après validation de la clé.
- [Clés API Client](https://docs.pterodactyl.io/v2/api/client-api/clientListAccountAPIKeys), [création](https://docs.pterodactyl.io/v2/api/client-api/clientCreateAccountAPIKey), [permissions](https://docs.pterodactyl.io/v2/api/client-api/clientListServerPermissions).
- [Source de la documentation](https://github.com/pterodactyl/documentation) et [LLMS](https://docs.pterodactyl.io/llms.txt), [LLMS complet](https://docs.pterodactyl.io/llms-full.txt).

Pterodactyl 2.x possède des API Client, Application et Admin avec **des permissions différentes**. La configuration actuelle n'emploie qu'un jeton **Client**. Ne pas tester des opérations administratives avec des secrets Client, ni réutiliser des cookies de session.

## Étapes d'implémentation suivantes

1. Établir un tableau **endpoint / méthode / schéma / permission / fournisseur / version** pour chaque domaine avant de coder (aucun copier-coller aveugle entre WISP et Pterodactyl).
2. Ajouter une détection **non destructive** des capacités après validation d'un jeton, sans tenter automatiquement de mutations ni rejouer les échecs 401/403.
3. Introduire des services spécialisés par domaine pour les fichiers, sauvegardes, bases, tâches et power, chacun avec tests de réponses HTTP v1/v2 fictives.
4. Vérifier l'interface WISP v2 sur une vraie instance autorisée **seulement après confirmation de son contrat officiel** ; conserver WISP API v1 par défaut.
5. Mettre à jour le répertoire de docs à chaque évolution, et conserver les secrets hors des logs, des rapports et des tests.

## Inventaire Pterodactyl — sauvegardes et réseau (#69)

| Contrat | Route Client GET | Identifiant | Permission de lecture |
| --- | --- | --- | --- |
| [1.x sauvegardes](https://docs.pterodactyl.io/v1/api/client-server-backups/get-list-backups) / [2.0](https://docs.pterodactyl.io/v2/api/client-api/clientListServerBackups) | `/api/client/servers/{server}/backups?page=N` | court en 1.x, UUID en 2.0 | `backup.read` |
| [1.x allocations](https://docs.pterodactyl.io/v1/api/client-server-network/get-list-allocations) / [2.0](https://docs.pterodactyl.io/v2/api/client-api/clientListServerAllocations) | `/api/client/servers/{server}/network/allocations` | court en 1.x, UUID en 2.0 | `allocation.read` |

Lecture seulement, sur ouverture explicite du panneau « Sauvegardes et réseau » dans la carte serveur. Sauvegardes paginées (100 pages max, 50 lignes par réponse max), allocations bornées à 512 lignes, erreurs 401/403/404/429 propagées sans fallback ni retry. Seuls les champs nécessaires à l'affichage sont projetés : pas de liens de téléchargement, chemins ignorés, notes ou jetons. WISP : capacité non vérifiée, aucun appel de ces routes. ACL main uniquement. Fixtures synthétiques 1.x/2.0 ; essais sur instance autorisée encore nécessaires. Pas de création/restauration/suppression de sauvegarde ni modification d'allocation.
n## Correctif du contrat console (10/12/2026)

Pterodactyl 2 documente l'UUID complet pour [ressources](https://docs.pterodactyl.io/v2/api/client-api/clientGetServerResources), [alimentation](https://docs.pterodactyl.io/v2/api/client-api/clientSendPowerAction), [fichiers](https://docs.pterodactyl.io/v2/api/client-api/clientListFiles) et [bases](https://docs.pterodactyl.io/v2/api/client-api/clientListServerDatabases). La console doit utiliser le même identifiant pour les ressources, l'alimentation et le WebSocket. WISP et Pterodactyl 1.x conservent l'identifiant court. Le contrôle IPC natif vérifie l'alias exact correspondant au panel et à sa version, sans fallback ni répétition de mutation. Tests synthétiques ; validation sur une instance autorisée encore nécessaire.

## Validation réelle des contrats (#199)

Voir [PANEL_LIVE_TESTS.md](PANEL_LIVE_TESTS.md) pour le lanceur manuel ignoré par la CI, les routes de lecture existantes, la saisie masquée du jeton et le rapport de structure sans valeurs. Aucun secret réel ni résultat de test live n'est inclus dans le dépôt.
