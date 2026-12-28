# Décisions

Usage personnel, Windows 11. Ce document complète le cahier des charges 0.1 et l'emporte sur lui en cas d'écart.

## Périmètre
- **Gardé :** ports, services, projets Node et Docker Compose, journal.
- **Ajouté :** lancement en chaîne (services, conteneurs, script, navigateur), résolution des conflits de port, conteneurs (voir, démarrer, arrêter, journaux), recherche Ctrl+K, icône près de l'horloge.
- **Ajouté ensuite :** journaux de services, images, volumes et nettoyage Docker, paquets npm et pnpm, GitHub et GitLab.
- **Retiré :** pare-feu, winget. **Reporté :** Linux, interface en anglais.

## Écarts d'architecture
| Prévu | Fait | Raison |
|---|---|---|
| Helper élevé séparé | Même exécutable, relancé en mode `--elevated-service` | Une seule action (démarrer ou arrêter), liste de services compilée, revérifiée côté élevé. L'installateur le place dans Program Files. |
| SQLite | JSON écrit d'un bloc, journal en JSONL | Quelques projets et 90 jours d'actions : une base n'apporte rien. |
| bollard | Client `docker` officiel, arguments fixes | Suit le contexte Docker actif et sert aussi à Compose. |
| Confirmation hors WebView et jeton | Confirmation dans l'interface, tout est revérifié par le cœur | L'UAC protège les actions élevées. Un PID est toujours vérifié avec sa date de démarrage. |
| Ports UDP | TCP seulement | Les serveurs de développement écoutent en TCP. |

## Modules ajoutés
- **Docker :** pas de `prune`. Seuls les éléments cochés partent, sans `--force`. Les volumes ne sont jamais cochés d'avance.
- **Paquets :** scripts d'installation jamais exécutés, éditeur et version affichés avant, projet approuvé exigé. yarn n'est pas pris en charge.
- **Dépôts :** connexion par code d'appareil, en lecture seule. Chaque utilisateur crée sa propre application : aucun secret n'est livré avec Portique. Les jetons sont dans le Gestionnaire d'identification de Windows. Pour cloner, le jeton passe à git par l'environnement et n'est proposé qu'au serveur de la forge.
- **Journaux de services :** MongoDB, PostgreSQL, Redis, Memurai et Valkey. Windows peut réserver ceux de PostgreSQL aux administrateurs.

- **Audit :** `npm run app:build` contrôle d'abord les dépendances npm et les crates Rust compilées pour Windows, auprès du registre npm et d'OSV.dev, qui reprend la base RustSec. Une faille connue, ou l'absence de réseau, arrête la construction. Une crate seulement signalée comme non maintenue ne l'arrête pas.

## Garanties
- Chaque commande de l'interface est autorisée une par une dans `capabilities/main.json`. Pas de plugin shell.
- Un projet ne démarre que si l'empreinte de ses scripts et de son fichier Compose est celle que tu as approuvée.
- Un projet lancé et tous ses enfants sont dans un groupe Windows : ils s'arrêtent ensemble, y compris si Portique plante.
- Un port de Docker, de WSL ou de Windows n'est jamais libéré en tuant son processus.
- Un appel à Docker est abandonné s'il ne répond pas : 15 s pour lire, 90 s pour agir.
- Les ports standards de bases et de files ne sont jamais interrogés en HTTP.
- Si le moteur d'affichage plante, la fenêtre se recharge et les projets continuent.

## Limites connues
- L'approbation couvre les commandes, pas le code qu'elles appellent : un projet lancé a tes droits.
- Arrêter un projet est immédiat, sans signal de fin propre.
- L'exécutable n'est pas signé.
