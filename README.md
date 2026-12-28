# Portique

Application de bureau Windows qui lance tes projets avec tout ce dont ils ont besoin, et montre qui occupe chaque port.

```
npm install
npm run app          # développement
npm run app:build    # installateur, dans src-tauri/target/release/bundle/nsis
npm run test:core    # tests du cœur Rust
npm run dev          # interface seule, avec des données de démonstration
```

Prérequis : Node.js et Rust, avec MinGW-w64 (chaîne GNU) ou les Build Tools C++ de Microsoft.

- [Décisions de la V1](docs/decisions-v1.md)
- [Charte graphique](docs/charte-graphique.md)
