# Décisions de la V1

Usage personnel, Windows 11. Ce document complète le cahier des charges 0.1 et l'emporte sur lui en cas d'écart.

## Périmètre
- **Gardé :** ports, services, projets Node et Docker Compose, journal.
- **Ajouté :** lancement en chaîne (services, conteneurs, script, navigateur), résolution des conflits de port, conteneurs (voir, démarrer, arrêter, journaux), recherche Ctrl+K, icône près de l'horloge.
- **Retiré :** pare-feu, winget. **Reporté :** GitHub, GitLab, Linux, nettoyage Docker, interface en anglais.
- F07 (journaux d'un service Windows) est reporté.

## Écarts d'architecture
| Prévu | Fait | Raison |
|---|---|---|
| Helper élevé séparé | Même exécutable, relancé en mode `--elevated-service` | Une seule action (démarrer ou arrêter), liste de services compilée, revérifiée côté élevé. L'installateur le place dans Program Files. |
| SQLite | JSON écrit d'un bloc, journal en JSONL | Quelques projets et 90 jours d'actions : une base n'apporte rien. |
| bollard | Client `docker` officiel, arguments fixes | Suit le contexte Docker actif et sert aussi à Compose. |
| Confirmation hors WebView et jeton | Confirmation dans l'interface, tout est revérifié par le cœur | L'UAC protège les actions élevées. Un PID est toujours vérifié avec sa date de démarrage. |
| Ports UDP | TCP seulement | Les serveurs de développement écoutent en TCP. |

## Garanties
- Chaque commande de l'interface est autorisée une par une dans `capabilities/main.json`. Pas de plugin shell.
- Un projet ne démarre que si l'empreinte de ses scripts et de son fichier Compose est celle que tu as approuvée.
- Un projet lancé et tous ses enfants sont dans un groupe Windows : ils s'arrêtent ensemble, y compris si Portique plante.
- Un port de Docker, de WSL ou de Windows n'est jamais libéré en tuant son processus.

## Limites connues
- L'approbation couvre les commandes, pas le code qu'elles appellent : un projet lancé a tes droits.
- Arrêter un projet est immédiat, sans signal de fin propre.
- L'exécutable n'est pas signé.
