# 🎨 Atelier Dessin Rust — Studio Réactif GPU

Application de dessin numérique professionnelle, fluide et réactive développée en **Rust**, propulsée par un moteur de rendu matériel **WebGPU (WGPU)** et une interface réactive **egui 0.37**.

Conçue pour offrir des performances maximales à faible latence (60-144+ FPS), une prise en charge des stylets sensibles à la pression (S-Pen / Wacom) et une architecture modulaire propre.

---

## 🚀 Fonctionnalités Principales

- **Moteur Graphique GPU Dédié (`WGPU`)** :
  - Pipeline de rendu accéléré par le matériel avec shaders **WGSL**.
  - Rendu par tampons d'instances (*dabs*) pour un tracé sans saccade.
  - Composition dynamique multi-calques avec modes de fusion matériels (Normal, Multiply, Screen, Overlay, etc.).
- **Outils de Dessin & Pinceaux Spécialisés** :
  - Modèles physiques de pinceaux : Crayon Graphite (avec bruit stochastique multi-octaves simulant le grain du papier), Encre / Plume, Aérographe, Feutre, Pinceau Standard et Gomme.
  - Interpolation sous-pixel Catmull-Rom pour des courbes parfaitement lissées.
  - Dynamique du stylet : modulation de la taille, de l'opacité et de la texture selon la pression et l'inclinaison (*tilt*).
- **Sélection Vectorielle & Découpe GPU** :
  - Outils Rectangle et Lasso polygonal.
  - Rasterisation CPU précise (algorithme de lancer de rayon / point-in-polygon) et masque GPU 1 canal `R8Unorm`.
  - Découpe et transformation matricielle affine (*cutout shader*, rotation, translation, mise à l'échelle, miroirs) isolée à la zone sélectionnée.
- **Gestionnaire de Calques & Historique Illimité** :
  - Calques indépendants avec opacité, visibilité et modes de fusion.
  - Pile Undo/Redo complète prenant en charge l'historique d'actions (tracés, calques, transformations, suppressions).
- **Interface & Expérience Utilisateur (egui)** :
  - Thème sombre personnalisé « Studio Réactif » avec micro-arrondis et contrastes calibrés.
  - Sélecteur de couleurs HSV, nuancier dynamique 16 teintes et loupe circulaire pipette temps réel (maintien de `Alt`).
  - Règles graduées en pixels auto-adaptatives au niveau de zoom avec empilement vertical anti-débordement.
  - Grille de pixels semi-transparente pour le travail de précision à fort grossissement, strictement confinée au canevas.
  - Pilule HUD flottante indiquant les coordonnées pixel, les dimensions, le niveau de zoom et la pression en temps réel.
- **Formats & Sauvegarde** :
  - Format natif de projet `.agd` (format binaire compressé avec métadonnées et prévisualisations).
  - Exportation PNG haute fidélité.
  - Dialogue de dimensions de canevas avec préréglages (1080p, 4K, Carré 1080, Carré 2K) et validation dynamique des bornes.

---

## 📁 Architecture du Code Source

```text
logiciel-dessin/
├── Cargo.toml                  # Définition du projet et dépendances
├── Cargo.lock                  # Verrouillage reproductible des versions
├── build.rs                    # Liaison Win32 PE des ressources d'icônes
├── app.ico / app.rc / app.res  # Ressources d'icône Windows multi-résolutions
├── src/
│   ├── main.rs                 # Point d'entrée de l'application, boucle winit et surface WGPU
│   ├── app.rs                  # État global de l'UI (egui), raccourcis, HUD, règles et quadrillage
│   ├── canvas.rs               # Orchestrateur central de la toile, calques, sessions de transformation
│   ├── brush.rs                # Moteur de pinceaux, interpolateur Catmull-Rom et paramètres de tracés
│   ├── layer.rs                # Structure des calques GPU, textures WGPU et modes de fusion
│   ├── color.rs                # Sélecteur de couleurs HSV, conversions d'espaces et nuancier dynamique
│   ├── selection.rs            # Rasterisation CPU/GPU des masques de sélection (Rectangle / Lasso)
│   ├── transform.rs            # Gizmo interactif et pipelines WGPU de transformation
│   ├── viewport.rs             # Rendu WGPU de la zone de visualisation et surcouche de sélection
│   ├── project.rs              # Sérialisation / Désérialisation du format .agd et projets récents
│   ├── logo.rs                 # Générateur procédural analytique du logo et de l'icône multi-résolution
│   └── shaders/
│       ├── brush.wgsl          # Shader de dessin GPU des dabs de pinceaux (texture graphite)
│       ├── composite.wgsl      # Shader de composition multi-calques
│       ├── layer_blit.wgsl     # Shader de copie et transfert de calques
│       ├── selection_overlay.wgsl # Shader d'affichage de la surcouche de sélection
│       ├── transform.wgsl      # Shader de prévisualisation de la transformation
│       └── transform_cutout.wgsl  # Shader d'extraction et découpe masquée par sélection
└── tests/
    ├── canvas_ui_tests.rs      # Tests d'intégration de l'interface et du canevas
    ├── color_tests.rs          # Validation des calculs colorimétriques et nuancier
    ├── brush_tests.rs          # Tests de lissage et génération des dabs de pinceau
    ├── selection_transform_tests.rs # Validation des découpes de sélection et transformations GPU
    ├── layer_undo_tests.rs     # Tests de robustesse de la pile Undo/Redo
    ├── project_agd_tests.rs    # Tests de persistance du format binaire .agd
    └── common/                 # Initialisation de contexte GPU virtuel pour tests headless
```

---

## 🛠️ Compilation & Exécution

### Prérequis
- [Rust](https://www.rust-lang.org/) (édition 2024 ou stable récente `cargo 1.85+`)
- GPU compatible DirectX 12, Vulkan ou Metal

### 1. Lancer l'application
```bash
cargo run --release
```

### 2. Exécuter l'ensemble des suites de tests
```bash
cargo test
```

### 3. Analyse statique du code (Clippy)
```bash
cargo clippy
```

---

## ⌨️ Raccourcis Clavier Essentiels

| Raccourci | Action |
| :--- | :--- |
| **B** | Outil Pinceau |
| **E** | Outil Gomme |
| **I** ou **Alt maintenu** | Pipette (avec loupe circulaire 9x9 en temps réel) |
| **H** | Outil Déplacement / Navigation |
| **M** | Outil Sélection Rectangle |
| **L** | Outil Sélection Lasso |
| **T** | Outil Transformation |
| **Ctrl + Z** | Annuler |
| **Ctrl + Y** ou **Ctrl + Shift + Z** | Rétablir |
| **Ctrl + S** | Enregistrer le projet (`.agd`) |
| **Ctrl + Shift + S** | Exporter en image PNG |
| **Ctrl + O** | Ouvrir un projet existant |
| **Ctrl + N** | Nouveau projet (dialogue de dimensions) |
| **Ctrl + D** | Désélectionner |
| **Ctrl + I** | Inverser la sélection active |
| **Ctrl + R** | Activer / Désactiver les règles |
| **Ctrl + G** | Activer / Désactiver la grille de pixels |
| **Ctrl + 0** | Réinitialiser la vue et centrer la toile |
| **Ctrl + 1** | Zoom 100% (taille réelle) |
| **Suppr** | Effacer les pixels dans la sélection active |
| **Entrée** | Valider la transformation en cours |
| **Échap** | Annuler la transformation ou désélectionner |
| **Tab** | Masquer / Afficher les panneaux d'interface (mode immersion) |
| **[ / ]** | Diminuer / Augmenter le diamètre du pinceau |
