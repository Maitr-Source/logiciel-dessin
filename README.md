# Atelier Dessin Rust

Application de dessin numérique écrite en **Rust**, avec une interface **egui 0.37**, un rendu **wgpu 30** et une fenêtre **winit 0.30**. L'exécutable release cible Windows (sans console) ; la bibliothèque `logiciel_dessin` peut être compilée sur d'autres plateformes prises en charge par wgpu/winit.

---

## Fonctionnalités

- **Rendu GPU** : shaders WGSL, tracé par instanciation de *dabs*, composition multi-calques avec opacité, visibilité et modes de fusion **Normal, Produit, Écran, Incrustation, Addition**. La référence CPU `blend` et le shader de composition appliquent la spécification W3C *Compositing and Blending Level 1* (13 modes séparables) sur des couleurs non prémultipliées ; l'interface expose les cinq modes historiques.
- **Couleur** : sélecteur HSV, nuancier LRU dédupliqué par distance perceptuelle **CIE76 (Lab D65)** et échantillonnage GPU asynchrone de la loupe.
- **Pinceaux** : crayon graphite, encre/plume, aérographe, feutre, pinceau standard et gomme ; interpolation Catmull-Rom des tracés. Les réglages de dynamique de pression existent dans le moteur de pinceaux, mais leur alimentation dépend de l'événement reçu (voir * Limitations *).
- **Remplissage** : outil « Remplir » (`F`), flood fill par balayage de lignes avec tolérance, adoucissement des bords, expansion et prise en compte du masque de sélection.
- **Sélection et transformation** : sélections rectangle et lasso (masque CPU), découpe et transformation affine de la zone sélectionnée.
- **Historique** : annuler/rétablir les tracés et les opérations sur les calques, avec une pile **limitée à 25 actions** et un budget mémoire estimé de **512 MiB** (voir * Limitations *).
- **Interface** : thème sombre, sélecteur HSV et nuancier, loupe pipette circulaire 9×9 pendant le maintien de `Alt`, règles, grille de pixels et HUD (outil, coordonnées, dimensions, zoom et valeur de pression lorsqu'une valeur est fournie).
- **Projets** : format natif `.agd` binaire compressé (zlib), projets récents (15 maximum), ouverture par glisser-déposer d'un `.agd`, dialogue de fichiers intégré à egui (sans `rfd`) et export PNG vers le chemin choisi avec confirmation d'écrasement.
- **Canevas** : préréglages 1080p, 4K, carré 1080 et carré 2K ; dimensions comprises entre 64 et 8192 pixels par côté.

---

## Arborescence

```text
logiciel-dessin/
├── Cargo.toml                  # Métadonnées, dépendances et profil release
├── Cargo.lock                  # Versions verrouillées
├── build.rs                    # Liaison de la ressource Windows app.res
├── app.ico / app.rc / app.res  # Ressources d'icône Windows
├── .cargo/config.toml          # Redirection locale vers vendor/ (non versionné)
├── vendor/                     # Dépendances vendories (non versionnées)
├── src/
│   ├── main.rs                 # Fenêtre winit, événements et boucle de rendu
│   ├── lib.rs                  # Bibliothèque logiciel_dessin
│   ├── app.rs                  # État de l'interface egui, raccourcis et HUD
│   ├── canvas.rs               # Canevas, calques, historique et export
│   ├── brush.rs                # Pinceaux, dabs et interpolation Catmull-Rom
│   ├── flood_fill.rs           # Remplissage par balayage et tests unitaires
│   ├── file_browser.rs         # Dialogue de fichiers egui (.agd / .png)
│   ├── layer.rs                # Calques et modes de fusion
│   ├── color.rs                # Couleurs HSV, Lab D65 et nuancier
│   ├── blend.rs                # Fusion W3C (référence CPU du shader)
│   ├── selection.rs            # Masques de sélection rectangle / lasso
│   ├── transform.rs            # Gizmo et transformations GPU
│   ├── viewport.rs             # Affichage du canevas et surcouches
│   ├── project.rs              # Format .agd et projets récents
│   ├── logo.rs                 # Logo procédural
│   └── shaders/*.wgsl          # Shaders WGSL (pinceaux, composition, sélection, transformation)
└── tests/
    ├── common/                  # Aides partagées, dont le contexte GPU headless
    ├── e2e_suite.rs             # Suite de bout en bout
    ├── canvas_ui_tests.rs
    ├── color_tests.rs
    ├── brush_tests.rs
    ├── selection_transform_tests.rs
    ├── layer_undo_tests.rs
    └── project_agd_tests.rs
```

---

## Compilation et exécution

Prérequis : Rust stable avec l'édition 2024 (1.85 ou plus récent) et un adaptateur graphique compatible DirectX 12, Vulkan ou Metal.

Dans cette copie de travail, `.cargo/config.toml` remplace `crates-io` par le dossier `vendor/`. Ces deux éléments sont ignorés par Git : conservez-les ensemble pour travailler **hors ligne**. Sans eux, Cargo résout les dépendances depuis crates.io. N'ajoutez pas de dépendance absente de `vendor/` si le build doit rester hors ligne.

```bash
cargo fmt --check
cargo clippy -j 1 --all-targets -- -D warnings
cargo test -j 1
cargo build --release
cargo run --release
```

En release, `src/main.rs` applique `windows_subsystem = "windows"` : la fenêtre Windows n'ouvre pas de console. Les builds de debug conservent la console.

---

## Raccourcis clavier

| Raccourci | Action |
| :--- | :--- |
| `B` | Pinceau |
| `E` | Gomme |
| `F` | Remplissage (pot de peinture) |
| `I` | Pipette |
| `Alt` maintenu | Loupe pipette temporaire, couleur appliquée au relâchement |
| `H` | Déplacement de la vue |
| `M` / `L` | Sélection rectangle / lasso |
| `T` | Transformation |
| `Ctrl + A` / `Ctrl + D` | Tout sélectionner / désélectionner |
| `Ctrl + I` | Inverser la sélection |
| `Suppr` | Effacer les pixels dans la sélection |
| `Entrée` / `Échap` | Valider / annuler la transformation (Échap désélectionne aussi) |
| `Ctrl + Z` / `Ctrl + Y` ou `Ctrl + Shift + Z` | Annuler / rétablir |
| `Ctrl + N` | Nouveau projet |
| `Ctrl + O` / `Ctrl + S` | Ouvrir / enregistrer un `.agd` |
| `Ctrl + Shift + S` | Exporter en PNG au chemin choisi |
| `Ctrl + R` / `Ctrl + G` | Règles / grille de pixels |
| `Ctrl + 0` / `Ctrl + 1` | Vue recentrée à 65 % / zoom 100 % |
| `[` / `]` | Diamètre du pinceau × 0,8 / × 1,25 (1 à 150) |
| Molette | Zoom autour du curseur |
| Clic molette | Déplacement de la vue |
| `Tab` | Plein écran |

Les raccourcis sont ignorés pendant la saisie de texte et lorsqu'une modale a le focus.

---

## Limitations connues

- **Pression et inclinaison du stylet** : winit 0.30 n'expose ni la pression ni l'inclinaison d'un stylet sous Windows. Pour la souris et le stylet Windows, la pression utilisée reste `1.0` et l'inclinaison `[0, 0]` ; les réglages « Pression → Taille / Opacité » et l'affichage HUD `Pen` ne reflètent donc pas une vraie dynamique de stylet. Une valeur de pression n'est exploitée que depuis les événements tactiles qui fournissent `touch.force`.
- **Canevas** : 64 à 8192 pixels par côté ; les dimensions supérieures sont refusées à l'ouverture et à la création.
- **Historique** : 25 actions maximum par pile, avec élagage dès que le budget estimé de 512 MiB de snapshots est dépassé. Ce n'est pas un historique illimité.
- **Projet `.agd`** : la liste des projets récents stocke des métadonnées (dimensions, date, taille), pas d'aperçu image ; le dialogue de fichiers intégré limite l'affichage à 400 entrées par répertoire.
- Le build release Windows est sans console : les erreurs d'exécution ne sont pas affichées dans un terminal.

---

## Tests

`cargo test -j 1` exécute les tests unitaires de `src/flood_fill.rs` et les suites d'intégration de `tests/`, notamment `tests/e2e_suite.rs`. Certains tests utilisent un contexte wgpu headless et dépendent d'un adaptateur disponible.

---

## Licence

Distribué sous licence **MIT** uniquement. Voir `LICENSE`. Copyright (c) 2026 logiciel-dessin contributors.
