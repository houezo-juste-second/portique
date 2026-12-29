# Décisions

Usage personnel, Windows 11. Ce document complète le cahier des charges 0.1 et l'emporte sur lui en cas d'écart.

## Périmètre
- **Gardé :** ports, services, projets Node et Docker Compose, journal.
- **Ajouté :** lancement en chaîne (services, conteneurs, script, navigateur), résolution des conflits de port, conteneurs (voir, démarrer, arrêter, journaux), recherche Ctrl+K, icône près de l'horloge.
- **Ajouté ensuite :** journaux de services, images, volumes et nettoyage Docker, paquets npm et pnpm, GitHub et GitLab, sessions Claude Code.
- **Retiré :** pare-feu, winget. **Reporté :** Linux, interface en anglais.

## Écarts d'architecture
| Prévu | Fait | Raison |
|---|---|---|
| Helper élevé séparé | Même exécutable, relancé en mode `--elevated-service` | Une seule action (démarrer ou arrêter), liste de services compilée, revérifiée côté élevé. L'installateur le place dans Program Files. |
| SQLite | JSON écrit d'un bloc, journal en JSONL | Quelques projets et 90 jours d'actions : une base n'apporte rien. |
| bollard | Client `docker` officiel, arguments fixes | Suit le contexte Docker actif et sert aussi à Compose. |
| Confirmation hors WebView et jeton | Confirmation dans l'interface, tout est revérifié par le cœur | L'UAC protège les actions élevées. Un PID est toujours vérifié avec sa date de démarrage. |
| Terminal libre exclu | Terminal intégré réservé à Claude Code | Le cœur choisit le programme et ses arguments : l'interface ne peut pas en lancer un autre. Elle peut en revanche écrire dans une session ouverte, donc demander à Claude d'exécuter une commande, avec les autorisations réglées dans Claude Code. |
| Ports UDP | TCP seulement | Les serveurs de développement écoutent en TCP. |

## Modules ajoutés
- **Docker :** pas de `prune`. Seuls les éléments cochés partent, sans `--force`. Les volumes ne sont jamais cochés d'avance.
- **Paquets :** scripts d'installation jamais exécutés, éditeur et version affichés avant, projet approuvé exigé. yarn n'est pas pris en charge.
- **Dépôts :** connexion par code d'appareil, en lecture seule. Chaque utilisateur crée sa propre application : aucun secret n'est livré avec Portique. Les jetons sont dans le Gestionnaire d'identification de Windows. Pour cloner, le jeton passe à git par l'environnement et n'est proposé qu'au serveur de la forge.
- **Journaux de services :** MongoDB, PostgreSQL, Redis, Memurai et Valkey. Windows peut réserver ceux de PostgreSQL aux administrateurs.
- **Claude :** Portique lance le programme officiel installé, sans le modifier. Il ne gère pas la connexion et ne lit pas les jetons.
  - La liste vient de `~/.claude/projects`, lu en lecture seule : titre, dossier et date. Ce format est interne à Claude Code et peut changer ; un fichier incompris est ignoré.
  - Le transfert passe par la commande officielle `/cd`. Portique ne déplace jamais un fichier de session lui-même.
  - Une session ouverte ailleurs ne peut être continuée que dans une copie : deux fenêtres sur la même session perdraient des messages.
  - « Coller la sortie du projet » colle les 60 dernières lignes, sans leurs caractères de commande et sans les envoyer : l'utilisateur relit d'abord.
  - L'utilisation et le contexte viennent de la ligne d'état de Claude Code, réglée pour les seules sessions lancées par Portique. Elle ne se met donc à jour que si une session est ouverte dans Portique.
- **Audit :** `npm run app:build` contrôle d'abord les dépendances npm et les crates Rust compilées pour Windows, auprès du registre npm et d'OSV.dev, qui reprend la base RustSec. Une faille connue, ou l'absence de réseau, arrête la construction. Une crate seulement signalée comme non maintenue ne l'arrête pas.

- **Ouvrir un lien (1.5) :** navigateur par défaut, Chrome, Edge, Firefox, émulateur ou téléphone Android. Le dernier choix est retenu par projet. Le cœur n'accepte que les adresses http, https et exp, et choisit lui-même le programme. Pour Android, `adb reverse` relie le port local de l'appareil à celui de cette machine. Dans le terminal de Claude, un clic montre la vraie adresse avant d'ouvrir.

- **Clonage vérifié (1.5) :** le dépôt attend dans un dossier `.portique-clone-…` à côté de sa destination. HoneyClone le lit toujours, sans question. Rien de suspect : il est gardé. Danger prouvé : il est effacé. Doute ou contrôle impossible : tu décides. L'essai dans la machine isolée (WSL) est à la demande. La version gardée est exactement celle qui a été lue.
- **Paquets npm :** nom et version comparés aux malwares connus d'OSV.dev, par HoneyClone, avant l'installation. Sans réseau ou sans HoneyClone, l'installation continue.
- **Commandes :** l'interface renvoie le texte qu'elle a montré ; s'il a changé, rien n'est lancé.
- **Git :** jamais d'envoi forcé, récupération seulement sans fusion. Un fichier qui ressemble à un secret n'est jamais coché d'avance.
- **Signaux de Claude :** hooks `Stop` et `Notification` ajoutés aux seules sessions lancées par Portique. Notification Windows, toujours par défaut (1.6.1).
- **Reprise :** les sessions ouvertes sont notées dans `sessions-ouvertes.json`. Celles fermées par toi, ou par `/exit`, n'y restent pas. Au démarrage, Portique les cherche pendant deux minutes : l'ancien Claude peut finir de se fermer après l'ouverture du nouveau Portique.

- **Mises à jour :** lues sur la page GitHub du projet, installées seulement après un clic. Le fichier est refusé si sa signature ne correspond pas à la clé publique de `tauri.conf.json`. La clé privée vit dans `%USERPROFILE%\.portique-cle`, hors du dépôt ; `npm run publier` l'utilise sans l'afficher. Si elle est perdue, les Portique installés n'accepteront plus de mise à jour.

- **Paramètres (1.6) :** affichage retenu par l'interface ; HoneyClone, notifications, fermeture et site par défaut dans `reglages.json`, relus par le cœur. HoneyClone a trois niveaux par action : automatique (par défaut), demander, désactivé. Pas de couleurs libres : le texte doit rester lisible sur le décor.

## Garanties
- Chaque commande de l'interface est autorisée une par une dans `capabilities/main.json`. Pas de plugin shell.
- Un projet ne démarre que si l'empreinte de ses scripts et de son fichier Compose est celle que tu as approuvée.
- Un projet lancé et tous ses enfants sont dans un groupe Windows : ils s'arrêtent ensemble, y compris si Portique plante.
- Un port de Docker, de WSL ou de Windows n'est jamais libéré en tuant son processus.
- Un appel à Docker est abandonné s'il ne répond pas : 15 s pour lire, 90 s pour agir.
- Les ports standards de bases et de files ne sont jamais interrogés en HTTP.
- Si le moteur d'affichage plante, la fenêtre se recharge et les projets continuent.
- **Houle (1.7) :** dessinée par la carte graphique (WebGL) dans une image de 1180 pixels de large au plus. Chaque point ne calcule que les vagues qui peuvent le toucher. Sans WebGL, l'eau est dessinée et immobile.

## Limites connues
- L'approbation couvre les commandes, pas le code qu'elles appellent : un projet lancé a tes droits.
- Arrêter un projet est immédiat, sans signal de fin propre.
- L'exécutable n'est pas signé.
