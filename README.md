<img src="src-tauri/icon.svg" width="96" alt="">

# Portique

Application de bureau Windows qui lance tes projets avec tout ce dont ils ont besoin, et montre qui occupe chaque port.

Elle gère aussi les services de développement, Docker, les paquets npm et pnpm, et tes dépôts GitHub et GitLab.

Il clone un dépôt après l'avoir fait vérifier par [HoneyClone](https://github.com/houezo-juste-second/honeyclone), s'il est installé, lance les commandes de `package.json`, et enregistre ou envoie ton travail avec git.

Et tu peux y travailler avec Claude Code, dans un terminal intégré : reprendre une session, en commencer une, la transférer vers un autre dossier. Claude Code doit être installé et connecté.

```
npm install
npm run app          # développement
npm run app:build    # installateur, dans src-tauri/target/release/bundle/nsis
npm run test:core    # tests du cœur Rust
npm run audit        # failles connues des dépendances npm et Rust
npm run publier -- "Ce qui change"   # construit, signe et publie une version sur GitHub
npm run dev          # interface seule, avec des données de démonstration
```

Prérequis : Node.js et Rust, avec MinGW-w64 (chaîne GNU) ou les Build Tools C++ de Microsoft.

- [Décisions](docs/decisions.md)
- [Charte graphique](docs/charte-graphique.md)
