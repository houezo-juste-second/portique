# Charte graphique : la rade

**Concept.** Un port au crépuscule, bercé par une houle lente, derrière des panneaux translucides. Les projets et Claude tiennent sur le même écran. Le bureau de Windows n'est jamais visible.

| Rôle | Couleur |
|---|---|
| Ciel, du haut vers l'horizon (la barre de titre reprend la première) | `#12463d`, `#4f9384`, `#f6bd8d` |
| Panneaux | `#08201b`, opaque à 72 % par défaut |
| Fenêtres modales | `#12332b`, opaque |
| Encre, encre secondaire | `#edf5f0`, `#bcd1c8` |
| Jaune (action principale, vue active) | `#ffc933` |
| Marche | `#7fe0a6` |
| Alerte | `#ffab98` |

- **Palette unique :** plus de thème clair. Le décor fixe l'ambiance.
- **Voile :** réglable de 72 à 95 %. En dessous, le texte deviendrait difficile à lire sur l'horizon.
- **Polices :** Hanken Grotesk pour l'interface, Cascadia Mono pour le terminal et les sorties. Embarquées, aucun chargement distant.
- **Formes :** panneaux 16 px, éléments 12 px, boutons 9 px. Pas de contour sur les boutons, pas de flou.
- **Actions secondaires :** derrière « ⋯ ». Une seule exception : « Coller l'erreur » apparaît quand le projet est en erreur.
- **Partage de l'espace :** la largeur de la liste et la hauteur de la sortie se règlent en glissant, ou aux flèches. Double-clic pour revenir à l'origine.
- **États :** jamais la couleur seule. Le point est plein en marche, vide à l'arrêt, barré en erreur.
- **Terminal :** fond transparent, sur le même voile que le panneau.
- **Mouvement :** la houle du décor et le point en cours de démarrage, rien d'autre. La houle vient vers soi, à 20 images par seconde ; elle s'arrête hors de la fenêtre ou si la machine peine. Réglable : animé, très lent, fixe. Fixe par défaut si Windows demande moins d'animations.
- **Ton :** tutoiement, verbe d'action, conséquence annoncée avant d'agir.

## Logo : le P levé
La lettre P est un portique : un grand pied, une poutre, un petit pied, et le conteneur suspendu qui ferme la boucle. Dessin de référence : `src-tauri/icon.svg`. Les tailles 16, 20, 24 et 48 px sont redessinées sur la grille de pixels ; `scripts/icons.py` assemble le fichier `.ico`.
