# Atelier Dessin Rust

Application de dessin numérique écrite en **Rust**, avec une interface **egui 0.37**, un rendu **wgpu 30** et une fenêtre **winit 0.30**. L'exécutable release cible Windows (sans console) ; la bibliothèque `logiciel_dessin` peut être compilée sur d'autres plateformes prises en charge par wgpu/winit.

---

## Fonctionnalités

- **Rendu GPU** : shaders WGSL, tracé par instanciation de *dabs*, composition multi-calques avec opacité et visibilité. La présentation utilise le mode **Mailbox** quand le pilote le prend en charge (une seule image en attente, sans déchirure), avec repli sur `AutoVsync` ; cela évite la file de trois images qui bloquait `get_current_texture()` et ajoutait une latence au tracé. L'interface expose **13 modes de fusion séparables** : les 12 modes de W3C *Compositing and Blending Level 1* (Normal, Produit, Écran, Incrustation, Assombrir, Éclaircir, Dodge de couleur, Brûler la couleur, Lumière dure, Lumière douce, Différence, Exclusion) et le mode historique **Addition**. La référence CPU `src/blend.rs` et le shader `layer_blit.wgsl` appliquent la même numérotation sur des couleurs non prémultipliées. Le cache des bind groups de composition est invalidé à chaque mutation structurelle (ajout, suppression, ordre, fusion, aplatissement, redimensionnement) via `composition_generation`, pour ne jamais réutiliser une vue de calque périmée.
- **Écrêtage, masques et verrouillage alpha** : l'option " Écrêter " multiplie l'alpha source par l'alpha du **calque immédiatement inférieur**, sans test de visibilité. Une compensation `1 - (1 - c)^2` est appliquée à cet alpha pour éviter la double atténuation des bords anti-aliasés et la frange sombre. Chaque calque peut porter un masque 8 bits (1 octet par pixel, 255 = neutre), édité au pinceau ou à la gomme ; opacité, masque et écrêtage sont cumulés (`opacité x masque x écrêtage`). Les traits de masque ont une action d'annulation dédiée (`UndoAction::MaskStroke`). Le **verrouillage alpha** parc calque empêche la peinture d'étendre ou de réduire l'alpha existant : le trait est masqué par l'alpha d'origine et la fusion conserve le canal alpha de destination (shader `fs_alpha_lock`) ; sa bascule est annulable.
- **Interface** : barre de menu à catégories non défilantes (**Fichier**, **Édition**, **Affichage**) regroupant les actions projet et les utilitaires, et dock latéral en grille **1 colonne x n lignes** réservé aux outils de dessin et à la symétrie, avec boutons **icône uniquement** issus d'un atlas procédural 8 x 6 (aucun emoji ni glyphe texte), infobulle et état actif coloré. Le logo procédural est identique dans l'application, la barre de titre et la barre des tâches Windows. Le volet Taille/Type de pinceau reste masqué et s'ouvre par un **clic droit sur le canevas** : il s'ancre au point du clic, ne suit plus la souris et se referme au choix d'un preset, avec `Échap` ou par un clic à l'extérieur (un clic sur le canevas ne trace pas dans ce cas). Le logo procedural genere est applique identiquement a la fenetre et a la barre des taches Windows. `Tab` est intercepté avant egui et vide le focus clavier : deux pressions successives ne sélectionnent plus d'outil dans le dock. HUD en bas du canevas : outil, coordonnées ou dimensions, zoom, pression si elle est fournie, calque en édition de masque, message de statut, et métriques de performance (temps de frame médian et p95, p95 par phase dabs/autosave/composite/ui/rendu/present/poll, dabs/frame, profondeurs undo/redo). La touche **`F3`** bascule l'affichage du HUD.
- **Symétrie et formes** : sept modes de tracé - Aucune, Horizontal, Vertical, Quadruple, Radial 2, Radial 4, Radial 8 - sélectionnables dans une liste déroulante ou parcourus avec la touche **`S`** ; la symétrie s'applique au pinceau, à la gomme, à l'édition de masque et aux formes. Outils Ligne (`U`), Rectangle (`R`) et Ellipse (`O`) en clic-glisser, avec contour réglable (0,5 à 64 px) ou remplissage ; `Maj` impose un carré/cercle, `Alt` trace depuis le point de départ devenu centre, et `Maj+Alt` combine les deux. Les formes et polylignes suivent désormais les sept modes avec la même transformation des points que les dabs (`transform_point`) : miroirs pour Horizontal / Vertical / Quadruple, rotations autour du centre pour Radial 2 / 4 / 8. L'outil Ligne accepte aussi la **polyligne** : chaque clic ajoute un sommet, un glisser trace le premier segment, un double-clic ou `Entrée` valide et `Échap` annule. Les extrémités sont Plat / Rond / Carré et les jonctions Onglet / Rond / Biseau (avec repli sur Biseau au-delà de la limite d'onglet) ; les réglages par défaut Rond/Rond conservent le rendu du segment unique. Le masque de couverture 8 bits est antialiased par sur-échantillonnage 4 x 4 puis converti en dabs ; les longues plages de couverture restent continues quelle que soit la taille de la figure.
- **Raccourcis personnalisables** : 36 actions chargeables depuis un fichier texte (`%APPDATA%\logiciel-dessin\shortcuts.txt` sous Windows, `$HOME/.logiciel-dessin/shortcuts.txt` ailleurs) et réassignables via une modale (`Ctrl + K`) avec détection de conflits, réinitialisation et sauvegarde. `Tab` et `Alt` restent réservés au niveau fenêtre.
- **Couleur** : roue HUE/HSV toujours visible dans le panneau gauche, quel que soit l'outil actif, saisie textuelle **HEX** (`#RGB` / `#RRGGBB`), **RGB** (`r, g, b` ou pourcentages) et **HSV** (`h, s, v` ou pourcentages), nuancier LRU dédupliqué par distance perceptuelle **CIE76 (Lab D65)** et échantillonnage GPU asynchrone de la loupe. Le nuancier n'enregistre une couleur que lorsqu'elle est réellement utilisée (validation textuelle, pipette, pot ou tracé) : la simple navigation dans la roue ne le pollue pas.
- **Pinceaux** : crayon graphite, encre/plume, aérographe, feutre, pinceau standard et gomme ; interpolation Catmull-Rom des tracés. Les réglages de dynamique de pression existent dans le moteur de pinceaux, mais leur alimentation dépend de l'événement reçu (voir * Limitations *).
- **Remplissage** : outil " Remplir " (`F`), flood fill par balayage de lignes avec tolérance, adoucissement des bords, expansion et prise en compte du masque de sélection.
- **Sélection et transformation** : sélections rectangle et lasso (masque CPU), découpe et transformation affine de la zone sélectionnée.
- **Calques et edition** : panneau droit compact facon Procreate/Photoshop avec vignettes 48 x 48 mises en cache de maniere asynchrone (une lecture GPU par intervalle), icônes d'action, badges d'état (`A` alpha, `C` ecritage, `M` masque) et réglages du calque actif (fusion, opacité, visibilité, verrouillage alpha, ecritage, masque). Les zones de défilement des calques et de l'historique ont des identifiants distincts et ne couplent plus leurs molettes. Double-clic sur un nom de calque pour le renommer (annulable). La fusion cuit opacité, masque, ecritage et mode de fusion dans le calque inférieur avec le shader d'affichage : le rendu reste identique au composite précédent, même à opacité inférieure à 100 %, et le calque résultant est normalisé (100 %, mode Normal, sans masque ni ecritage) ; `Ctrl+Z` restaure les réglages d'origine des deux calques. L'aplatissement crée une seule entrée d'historique : un seul `Ctrl+Z` restaure toute la pile de calques et l'index actif, un seul `Ctrl+Y` le réapplique. `Alt` + clic gauche sur une ligne bascule l'ecretrate du calque visé, sans changer le calque actif ni activer la loupe. La **sélection multiple** est disponible avec `Maj` + clic dans la liste : un clic simple isole un calque, `Maj` + clic ajoute ou retire un calque de la sélection, et l'ensemble ne reste jamais vide. Le calque actif reste unique pour la peinture. Les réglages et actions pris en charge (visibilité, opacité, ecritage, verrouillage alpha, mode de fusion, ordre et suppression) s'appliquent à tous les calques sélectionnés et forment une seule entrée d'historique (`UndoAction::Batch`) ; les changements de sélection sont annulables (`UndoAction::SelectionChanged`). Redimensionnement du canevas annulable qui conserve l'historique antérieur et l'alpha du calque ; le presse-papiers interne copie/coupe/colle la sélection dans un nouveau calque annulable (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`).
- **Historique** : annuler/rétablir les tracés, les traits de masque, les redimensionnements, le verrouillage alpha et les opérations sur les calques, avec une pile **limitée à 100 actions** et un budget mémoire estimé de **512 MiB** (voir * Limitations *). Le panneau " Historique " liste les 100 derniers états dans une zone défilante qui occupe la hauteur disponible, avec icône et libellé ; un clic annule ou rétablit jusqu'à l'état choisi.
- **Projets** : format natif `.agd` binaire compressé (zlib) en **version 2**, rétrocompatible avec la **version 1** ; la v2 ajoute l'écrêtage et les masques 8 bits compressés, sous la signature `AGD1` inchangée. Projets récents (15 maximum), ouverture par glisser-déposer d'un `.agd`, dialogue de fichiers intégré à egui (sans `rfd`) et export PNG vers le chemin choisi avec confirmation d'écrasement.
- **Autosave** : toutes les 2 secondes, un `.autosave.agd` est écrit à côté du projet courant, une couche lue par frame puis écriture atomique ; aucune trame n'est bloquée. Si le document change pendant la sauvegarde, la session est annulée. Au démarrage, un autosave valide plus récent que le projet est proposé à la récupération via une modale.
- **Canevas et vue** : préréglages 1080p, 4K, carré 1080 et carré 2K ; dimensions comprises entre 64 et 8192 pixels par côté. L'action **Ajuster a la fenetre** du menu Affichage cadre la totalité de la toile dans la fenêtre. L'aimantation à la grille (pas réglable, dans la barre latérale et le menu Affichage) arrondit les points canvas au multiple le plus proche ; les guides de symétrie tracent les axes horizontaux, verticaux et radiaux correspondant au mode actif.

---

## Panneaux ancrables et Réglages du pinceau

Quatre panneaux de contenu - **Couleur**, **Réglages**, **Calques** et **Pinceau** - sont des fenêtres indépendantes. Chacune peut être ancrée à **gauche**, à **droite**, en **bas** ou rester **flottante**. Déplacez une fenêtre par sa **barre de titre** : les bandes gauche, droite et basse acceptent le dépôt, le centre du canevas laisse la fenêtre flottante à l'endroit du relâchement. Le contenu n'est pas une zone de déplacement, donc les boutons et curseurs répondent normalement. Les zones ancrées se redimensionnent par leurs séparateurs (largeur 160 à 520 px sur les côtés, hauteur 100 à 520 px en bas) et les fenêtres flottantes par leur poignée en bas à droite. La disposition par défaut place Couleur et Réglages à gauche, Calques à droite et Pinceau en fenêtre flottante.

La disposition - zones, ordre des panneaux, largeurs, hauteur, position et taille des fenêtres flottantes - est sauvegardée automatiquement dans `%APPDATA%/logiciel-dessin/layout.txt` sous Windows (`$HOME/.config/logiciel-dessin/layout.txt` ailleurs), au format `version=2`. Un fichier `version=1` reste lisible. Un fichier absent ou illisible laisse la disposition par défaut ; un fichier partiellement invalide est lu ligne par ligne en ignorant les entrées inconnues.

La fenêtre **Réglages du pinceau** est toujours accessible, quel que soit l'outil actif, via le panneau Pinceau : type et taille du pinceau, opacité, dureté du contour, stabilisation et dynamique de pression. Le popup par **clic droit sur le canevas** reste disponible pour un réglage rapide du type et de la taille, ancré au point du clic et refermé au choix d'un preset, avec `Échap` ou par un clic à l'extérieur.

---

## Arborescence

```text
logiciel-dessin/
+-- Cargo.toml                  # Métadonnées, dépendances et profil release
+-- Cargo.lock                  # Versions verrouillées
+-- build.rs                    # Liaison de la ressource Windows app.res
+-- app.ico / app.rc / app.res  # Ressources d'icône Windows
+-- .cargo/config.toml          # Redirection locale vers vendor/ (non versionné)
+-- vendor/                     # Dépendances vendories (non versionnées)
+-- src/
|   +-- main.rs                 # Fenêtre winit, événements et boucle de rendu
|   +-- lib.rs                  # Bibliothèque logiciel_dessin
|   +-- app.rs                  # État de l'interface egui, panneaux, HUD et raccourcis
|   +-- dock.rs                 # Rendu ancrable, session de glisser et événements
|   +-- ui_layout.rs            # Panneaux ancrables et persistance de layout.txt
|   +-- canvas.rs               # Canevas, calques, masques, historique et export
|   +-- brush.rs                # Pinceaux, dabs, symétrie et interpolation Catmull-Rom
|   +-- blend.rs                # Fusion W3C (référence CPU du shader)
|   +-- icons.rs                # Atlas d'icônes procédural (8 x 6, aucun emoji)
|   +-- shape.rs                # Formes ligne/rectangle/ellipse en masque 8 bits
|   +-- shortcuts.rs            # Table de raccourcis texte et modale de réassignation
|   +-- flood_fill.rs           # Remplissage par balayage et tests unitaires
|   +-- file_browser.rs         # Dialogue de fichiers egui (.agd / .png)
|   +-- layer.rs                # Calques et modes de fusion
|   +-- color.rs                # Couleurs HSV, Lab D65 et nuancier
|   +-- selection.rs            # Masques de sélection rectangle / lasso
|   +-- transform.rs            # Gizmo et transformations GPU
|   +-- viewport.rs             # Affichage du canevas et surcouches
|   +-- project.rs              # Format .agd v1/v2 et projets récents
|   +-- error_log.rs            # Journal d'erreurs horodaté sur disque
|   +-- logo.rs                 # Logo procédural
|   +-- shaders/*.wgsl          # Shaders WGSL (pinceaux, composition, sélection, transformation)
+-- examples/
|   +-- benchmark.rs            # Harnais de mesure headless
+-- tests/
    +-- common/                  # Aides partagées, dont le contexte GPU headless
    +-- e2e_suite.rs             # Suite de bout en bout
    +-- canvas_ui_tests.rs
    +-- color_tests.rs
    +-- brush_tests.rs
    +-- selection_transform_tests.rs
    +-- layer_undo_tests.rs
    +-- phase3_tests.rs          # Symétrie, formes, caps/jonctions et raccourcis
    +-- phase4_tests.rs          # Autosave, libellés et historique
    +-- layer_rename_tests.rs    # Renommage, fusion et verrouillage alpha (undo)
    +-- guide_tests.rs           # Guides de symétrie et aimantation grille
    +-- clipboard_tests.rs       # Copier/coller et redimensionnement annulable
    +-- alpha_lock_tests.rs      # Peinture sous verrouillage alpha (GPU)
    +-- layer_multiselect_tests.rs # Selection multiple, lots undo et generation (GPU)
    +-- symmetry_shape_tests.rs  # Formes et symetrie (tous les modes)
    +-- ui_layout_tests.rs       # Disposition des panneaux et persistance
    +-- project_agd_tests.rs
    +-- text_sanity_tests.rs     # Garde-fou ASCII + accents francais
```

---

## Compilation et exécution

Prérequis : Rust stable avec l'édition 2024 (1.85 ou plus récent) et un adaptateur graphique compatible DirectX 12, Vulkan ou Metal.

Dans cette copie de travail, `.cargo/config.toml` remplace `crates-io` par le dossier `vendor/`. Ces deux éléments sont ignorés par Git : conservez-les ensemble pour travailler **hors ligne**. Sans eux, Cargo résout les dépendances depuis crates.io. N'ajoutez pas de dépendance absente de `vendor/` si le build doit rester hors ligne. Les commandes Cargo ci-dessous utilisent `-j 1` pour rester compatibles avec cet environnement.

```bash
cargo fmt --check
cargo clippy -j 1 --all-targets -- -D warnings
cargo test -j 1
cargo build --release -j 1
cargo run --release -j 1
cargo run --release --example benchmark -j 1 -- --scenario flood --size 512 --iterations 3 --out bench.csv
cargo run --release --example benchmark -j 1 -- --scenario composite74 --size 512 --iterations 3 --out bench74.csv
```

En release, `src/main.rs` applique `windows_subsystem = "windows"` : la fenêtre Windows n'ouvre pas de console. Les builds de debug conservent la console. Depuis cette version, `src/error_log.rs` installe un journal sur disque `atelier-dessin.log` à côté de l'exécutable : démarrage, arrêt, perte de périphérique GPU, erreurs d'autosave, d'export PNG, de sauvegarde/chargement `.agd` et paniques y sont horodatés.

---

## Raccourcis clavier

| Raccourci | Action |
| :--- | :--- |
| `B` | Pinceau |
| `E` | Gomme |
| `F` | Remplissage (pot de peinture) |
| `I` | Pipette |
| `Alt` maintenu sur le canevas | Loupe pipette temporaire, limitée au rectangle de la toile (sauf avec un outil de forme, où `Alt` centre le tracé) |
| `Alt` + clic gauche sur un calque | Bascule l'ecretrate du calque visé dans le panneau Calques, sans loupe ni changement de sélection |
| `Maj` + clic sur un calque | Ajoute ou retire le calque de la sélection multiple ; un clic simple ne garde que le calque visé |
| Clic droit sur le canevas | Ouvre le popup Taille/Type au point du clic, en plus de la fenêtre Réglages du pinceau ; un second clic droit le referme (ne cloture pas un tracé) |
| `H` | Déplacement de la vue |
| `M` / `L` | Sélection rectangle / lasso |
| `T` | Transformation |
| `U` / `R` / `O` | Outils ligne / rectangle / ellipse |
| `S` | Faire défiler les modes de symétrie (également en liste déroulante) |
| `Ctrl + A` / `Ctrl + D` | Tout sélectionner / désélectionner |
| `Ctrl + I` | Inverser la sélection |
| `Ctrl + C` / `Ctrl + X` / `Ctrl + V` | Copier / couper la sélection dans le presse-papiers interne / coller dans un nouveau calque |
| `Suppr` | Effacer les pixels dans la sélection |
| `Entrée` / `Échap` | Valider / annuler la transformation ou la polyligne (Échap ferme aussi le volet pinceau et désélectionne) |
| `Ctrl + Z` / `Ctrl + Y` ou `Ctrl + Shift + Z` | Annuler / rétablir |
| `Ctrl + N` | Nouveau projet |
| `Ctrl + O` / `Ctrl + S` | Ouvrir / enregistrer un `.agd` |
| `Ctrl + Shift + S` | Exporter en PNG au chemin choisi |
| `Ctrl + R` / `Ctrl + G` | Règles / grille de pixels |
| `Ctrl + Num0` / `Ctrl + Num1` | Vue recentrée à 65 % / zoom 100 % (pavé numérique) |
| `[` / `]` | Diamètre du pinceau x 0,8 / x 1,25 (1 à 150) |
| `F3` | Afficher / masquer le HUD |
| `Ctrl + K` | Ouvrir la modale de réassignation des raccourcis |
| Molette | Zoom autour du curseur |
| `Ctrl` + molette | Déplacement de la vue sans changement de zoom |
| Clic molette | Déplacement de la vue |
| `Tab` | Plein écran ; consommé avant egui, sans déplacement du focus des outils |

Les raccourcis sont ignorés pendant la saisie de texte et lorsqu'une modale a le focus. `Tab` et `Alt` sont réservés au niveau fenêtre et ne sont pas réassignables ; la loupe liée à `Alt` ne s'active que lorsque le pointeur est sur le canevas et qu'aucun widget egui n'est survolé, tandis que `Alt` + clic reste disponible dans le panneau Calques. La table complète est éditable depuis la modale et sérialisée dans `shortcuts.txt` sous forme `Action=Combinaison` (par exemple `Save=Ctrl+S`).

---

## Benchmark

`examples/benchmark.rs` mesure un scénario par invocation et ajoute une ligne à un fichier CSV (en-tête `scenario,size,iterations,median_ms,p95_ms,p99_ms,notes`).

```bash
cargo run --release --example benchmark -j 1 -- --scenario <frame|flood|stroke|blend|composite|composite74|selection|loupe|agd|shape100|shape1000|invalid> --size <N> --iterations <N> --out <CSV>
```

Scénarios disponibles : `frame` (`draw_dabs` + `composite` d'une frame de tracé), `flood` (remplissage), `stroke` (tracé, avec `--variant erase` pour la gomme), `blend` (13 modes), `composite` (composition GPU avec `--layers 1..128`), `composite74` (composition GPU avec exactement 74 calques), `selection`, `loupe`, `agd` (sérialisation, avec `--variant` pour une corruption), `shape100` et `shape1000` (formes), `invalid` (entrées invalides). Options complémentaires : `--variant`, `--symmetry`, `--expansion`, `--tolerance`, `--selection`, `--layers` et `--hovers`.

Chaque mesure effectue **3 échauffements** puis rapporte la **médiane**, le **p95** et le **p99** en millisecondes. Sans adaptateur wgpu headless, la ligne est marquée `SKIP`.

---

## Corrections récentes

- **Symétrie des formes** : les formes ligne, rectangle, ellipse et les polylignes utilisaient une géométrie propre qui ne suivait pas les miroirs et rotations des dabs. Elles passent désormais par la même transformation des points (`transform_point`) dans les sept modes ; les formes décalées et les modes Radial 2 / 4 / 8 ne produisent plus de barres ou de coins parasites. La rastérisation sans symétrie reste identique au pixel près.
- **Cache de composition** : les bind groups pré-alloués pouvaient rester liés aux vues d'avant une mutation structurelle. `Canvas::composition_generation` est incrémenté lors de toute opération changeant calques, ordre ou textures système, ce qui force leur reconstruction avant la composition suivante.
- **Sélection multiple** : les IDs de calques sélectionnés sont stables et réconciliés après chaque opération ; les IDs fantômes sont retirés et le calque actif reste toujours sélectionné. Le détail est dans `CHANGELOG.md`.

---

## Limitations connues

- **Pression et inclinaison du stylet** : winit 0.30 n'expose ni la pression ni l'inclinaison d'un stylet sous Windows. Pour la souris et le stylet Windows, la pression utilisée reste `1.0` et l'inclinaison `[0, 0]` ; les réglages " Pression -> Taille / Opacité " et l'affichage HUD `Pen` ne reflètent donc pas une vraie dynamique de stylet. Une valeur de pression n'est exploitée que depuis les événements tactiles qui fournissent `touch.force`.
- **Canevas** : 64 à 8192 pixels par côté ; le canevas n'est **pas tuilé** (une texture par calque) et les dimensions supérieures sont refusées à l'ouverture et à la création.
- **Historique** : 100 actions maximum par pile, avec élagage dès que le budget estimé de 512 MiB de snapshots est dépassé. Ce n'est pas un historique illimité.
- **Fichiers** : aucun import ni export **OpenRaster** (`.ora`) ; les entrées/sorties prises en charge sont le `.agd` et le PNG. La liste des projets récents stocke des métadonnées (dimensions, date, taille), pas d'aperçu image ; le dialogue de fichiers intégré limite l'affichage à 400 entrées par répertoire.
- **Typographie** : les fichiers sources et documentaires n'utilisent que l'ASCII et les accents français ; le test `tests/text_sanity_tests.rs` interdit tout autre caractère, emoji ou glyphe décoratif (y compris dans les commentaires).
- Le build release Windows est sans console : les erreurs d'exécution ne sont pas affichées dans un terminal. Elles sont écrites dans `atelier-dessin.log` à côté de l'exécutable ; un fichier illisible (permissions, dossier en lecture seule) rend le journal silencieux sans affecter l'application.

---

## Tests

`cargo test -j 1` exécute les tests unitaires de `src/flood_fill.rs`, `src/icons.rs` et `src/app.rs`, les suites d'intégration de `tests/` (notamment `tests/e2e_suite.rs`, `tests/phase3_tests.rs`, `tests/symmetry_shape_tests.rs`, `tests/ui_layout_tests.rs`, `tests/layer_multiselect_tests.rs` et `tests/text_sanity_tests.rs`). Certains tests utilisent un contexte wgpu headless et dépendent d'un adaptateur disponible ; ils se terminent proprement s'il n'y en a aucun. Le harnais `examples/benchmark.rs` est décrit dans la section * Benchmark *.

---

## Licence

Distribué sous licence **MIT** uniquement. Voir `LICENSE`. Copyright (c) 2026 logiciel-dessin contributors.
