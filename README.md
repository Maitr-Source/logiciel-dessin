# Atelier Dessin Rust

Application de dessin numérique écrite en **Rust**, avec une interface **egui 0.37**, un rendu **wgpu 30** et une fenêtre **winit 0.30**. L'exécutable release cible Windows (sans console) ; la bibliothèque `logiciel_dessin` peut être compilée sur d'autres plateformes prises en charge par wgpu/winit. La version de travail est `2.1.0-dev` ; les notes de version sont dans [CHANGELOG.md](CHANGELOG.md).

| Document | Contenu |
| :--- | :--- |
| [AGENTS.md](AGENTS.md) | Consignes de contribution pour les personnes et les agents |
| [docs/specs.md](docs/specs.md) | Comportements attendus et formats |
| [docs/architecture.md](docs/architecture.md) | Modules et responsabilités |
| [docs/validation.md](docs/validation.md) | Contrôles, recette Windows et relevés |
| [docs/livraison.md](docs/livraison.md) | Version, livraison, icône et données locales |
| [docs/historique.md](docs/historique.md) | Phases antérieures et passation archivée |

---

## Fonctionnalités

- **Rendu GPU** : shaders WGSL, tracé par instanciation de *dabs*, composition multi-calques avec opacité et visibilité. La présentation utilise le mode **Mailbox** quand le pilote le prend en charge (une seule image en attente, sans déchirure), avec repli sur `AutoVsync` ; cela évite la file de trois images qui bloquait `get_current_texture()` et ajoutait une latence au tracé. L'interface expose **13 modes de fusion séparables** : les 12 modes de W3C *Compositing and Blending Level 1* (Normal, Produit, Écran, Incrustation, Assombrir, Éclaircir, Dodge de couleur, Brûler la couleur, Lumière dure, Lumière douce, Différence, Exclusion) et le mode historique **Addition**. La référence CPU `src/drawing/blend.rs` et le shader `layer_blit.wgsl` appliquent la même numérotation sur des couleurs non prémultipliées. Le cache des bind groups de composition est invalidé à chaque mutation structurelle (ajout, suppression, ordre, fusion, aplatissement, redimensionnement) via `composition_generation`, pour ne jamais réutiliser une vue de calque périmée.
- **Écrêtage, masques et verrouillage alpha** : l'option " Écrêter " multiplie l'alpha source par l'alpha du **calque immédiatement inférieur**, sans test de visibilité. Une compensation `1 - (1 - c)^2` est appliquée à cet alpha pour éviter la double atténuation des bords anti-aliasés et la frange sombre. Chaque calque peut porter un masque 8 bits (1 octet par pixel, 255 = neutre), édité au pinceau ou à la gomme ; opacité, masque et écrêtage sont cumulés (`opacité x masque x écrêtage`). Les traits de masque ont une action d'annulation dédiée (`UndoAction::MaskStroke`). Le **verrouillage alpha** par calque empêche la peinture d'étendre ou de réduire l'alpha existant : le trait est masqué par l'alpha d'origine et la fusion conserve le canal alpha de destination (shader `fs_alpha_lock`) ; sa bascule est annulable.
- **Interface** : thème sombre " Atelier " inspiré de macOS (palette graphite, accent bleu `#0A84FF`, cartes et panneaux arrondis au rayon 14, contrôles arrondis et police système Segoe UI / SF Pro chargée si elle est disponible, avec repli sur les polices egui). La **barre supérieure unifiée de 36 px** regroupe le logo, les menus discrets (**Fichier**, **Édition**, **Affichage**) et, à droite, des puces d'information compactes : outil actif, dimensions de la toile, zoom et bouton `Perf` ; le titre du document s'affiche au centre lorsque la fenêtre est assez large. Le **Dock d'outils flottant** est une capsule de verre que l'on attache au bord de son choix (**haut**, **bas**, **gauche**, **droite**) en glissant sa poignée de déplacement : pendant le glisser, une bande lumineuse indique le bord visé (le plus proche), puis une animation élastique et une brève lueur d'accrochage accompagnent l'aimantation. Le bord choisi est mémorisé (`tool_dock=` dans `layout.txt`) et la zone de toile réserve une bande de 96 px de ce côté. Le Dock contient **12 entrées en 4 groupes** (Pinceau `B`, Gomme `E`, Remplir `F`, Pipette `I` | Sélection rectangle `M`, Lasso `L`, Transformation `T` | Ligne `U`, Rectangle `R`, Ellipse `O` | Déplacement `H`, Symétrie `S`), avec icônes de l'atlas procédural 8 x 6 (aucun emoji ni glyphe texte), **effet de loupe au survol** : l'icône pointée grossit jusqu'à x1,55, ses voisines décroissent selon la distance et **la barre elle-même se déforme** : une **bosse unique** suit le pointeur le long de la capsule et s'estompe quand la souris la quitte, sans cadre carré autour de l'icône ; infobulle dans un calque dédié avec nom et raccourci, et petit point bleu sous l'outil actif. L'ancien dock latéral gauche de 52 px est supprimé. La barre contextuelle **Sélection / Transformation** est une rangée de pilules. Le logo procédural est identique dans l'application, la barre de titre et la barre des tâches Windows. Le volet Taille/Type de pinceau reste masqué et s'ouvre par un **clic droit sur le canevas** dans une carte arrondie : il s'ancre au point du clic, ne suit plus la souris et se referme au choix d'un preset, avec `Échap` ou par un clic à l'extérieur (un clic sur le canevas ne trace pas dans ce cas). `Tab` masque ou réaffiche toute l'interface, Dock, HUD et panneaux compris, pour ne garder que la toile ; la touche est interceptée avant egui et vide le focus clavier. Le **HUD de statut** (outil, coordonnées ou dimensions, zoom, pression si elle est fournie, calque en édition de masque) n'est plus une pastille flottant sur la toile : il est intégré en **pied du panneau Réglages**, sous forme d'une ligne compacte qui se replie dans la largeur du panneau. Le bouton `Perf` de la barre supérieure ouvre un **popover de performance** ancré sous celle-ci (frame médiane et p95, poll GPU, dabs/frame, profondeurs annuler/rétablir et p95 des phases dabs/autosave/composite/ui/rendu/present/poll). Les messages de statut apparaissent en notifications **toast** en bas de la zone de toile, au-dessus du Dock. La touche **`F3`** bascule l'affichage du HUD.
- **Symétrie et formes** : sept modes de tracé - Aucune, Horizontal, Vertical, Quadruple, Radial 2, Radial 4, Radial 8 - sélectionnables dans une liste déroulante ou parcourus avec la touche **`S`** ; la symétrie s'applique au pinceau, à la gomme, à l'édition de masque et aux formes. Outils Ligne (`U`), Rectangle (`R`) et Ellipse (`O`) en clic-glisser, avec contour réglable (0,5 à 64 px) ou remplissage ; `Maj` impose un carré/cercle, `Alt` trace depuis le point de départ devenu centre, et `Maj+Alt` combine les deux. Les formes et polylignes suivent désormais les sept modes avec la même transformation des points que les dabs (`transform_point`) : miroirs pour Horizontal / Vertical / Quadruple, rotations autour du centre pour Radial 2 / 4 / 8. L'outil Ligne accepte aussi la **polyligne** : chaque clic ajoute un sommet, un glisser trace le premier segment, un double-clic ou `Entrée` valide et `Échap` annule. Les extrémités sont Plat / Rond / Carré et les jonctions Onglet / Rond / Biseau (avec repli sur Biseau au-delà de la limite d'onglet) ; les réglages par défaut Rond/Rond conservent le rendu du segment unique. Le masque de couverture 8 bits est antialiased par sur-échantillonnage 4 x 4 puis converti en dabs ; les longues plages de couverture restent continues quelle que soit la taille de la figure.
- **Raccourcis personnalisables** : 36 actions chargeables depuis un fichier texte (`%APPDATA%\logiciel-dessin\shortcuts.txt` sous Windows, `$HOME/.logiciel-dessin/shortcuts.txt` ailleurs) et réassignables via une modale (`Ctrl + K`) avec détection de conflits, réinitialisation et sauvegarde. `Tab` et `Alt` restent réservés au niveau fenêtre.
- **Couleur** : roue HUE/HSV toujours visible dans le panneau gauche, quel que soit l'outil actif, saisie textuelle **HEX** (`#RGB` / `#RRGGBB`), **RGB** (`r, g, b` ou pourcentages) et **HSV** (`h, s, v` ou pourcentages), nuancier LRU dédupliqué par distance perceptuelle **CIE76 (Lab D65)** et échantillonnage GPU asynchrone de la loupe. Le nuancier n'enregistre une couleur que lorsqu'elle est réellement utilisée (validation textuelle, pipette, pot ou tracé) : la simple navigation dans la roue ne le pollue pas.
- **Pinceaux** : crayon graphite, encre/plume, aérographe, feutre, pinceau standard et gomme ; interpolation Catmull-Rom des tracés. Les réglages de dynamique de pression existent dans le moteur de pinceaux, mais leur alimentation dépend de l'événement reçu (voir * Limitations *).
- **Remplissage** : outil " Remplir " (`F`), flood fill par balayage de lignes avec tolérance, adoucissement des bords, expansion et prise en compte du masque de sélection.
- **Sélection et transformation** : sélections rectangle et lasso (masque CPU), découpe et transformation affine de la zone sélectionnée.
- **Calques et édition** : panneau droit compact façon Procreate/Photoshop avec vignettes 48 x 48 mises en cache de manière asynchrone (une lecture GPU par intervalle), icônes d'action, badges d'état (`A` alpha, `C` écrêtage, `M` masque) et réglages du calque actif (fusion, opacité, visibilité, verrouillage alpha, écrêtage, masque). Les zones de défilement des calques et de l'historique ont des identifiants distincts et ne couplent plus leurs molettes. Double-clic sur un nom de calque pour le renommer (annulable). La fusion vers le bas produit un calque Normal à 100 %, sans masque ni écrêtage. Elle accepte les masques et l'écrêtage au sein de la paire, et signale les dépendances bloquantes aux calques voisins. `Ctrl+Z` restaure les réglages d'origine des deux calques. Voir la [règle de fusion](docs/validation.md#historique-et-fusion). L'aplatissement crée une seule entrée d'historique : un seul `Ctrl+Z` restaure toute la pile de calques et l'index actif, un seul `Ctrl+Y` le réapplique. `Alt` + clic gauche sur une ligne bascule l'écrêtage du calque visé, sans changer le calque actif ni activer la loupe. La **sélection multiple** est disponible avec `Maj` + clic dans la liste : un clic simple isole un calque, `Maj` + clic ajoute ou retire un calque de la sélection, et l'ensemble ne reste jamais vide. Le calque actif reste unique pour la peinture. Les réglages et actions pris en charge (visibilité, opacité, écrêtage, verrouillage alpha, mode de fusion, ordre et suppression) s'appliquent à tous les calques sélectionnés et forment une seule entrée d'historique (`UndoAction::Batch`) ; les changements de sélection sont annulables (`UndoAction::SelectionChanged`). Redimensionnement du canevas annulable qui conserve l'historique antérieur et l'alpha du calque ; le presse-papiers interne copie/coupe/colle la sélection dans un nouveau calque annulable (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`).
- **Historique** : annuler/rétablir les tracés, les traits de masque, les redimensionnements, le verrouillage alpha et les opérations sur les calques, avec une pile **limitée à 100 actions** et un budget mémoire estimé de **512 MiB** (voir * Limitations *). Le panneau " Historique " liste les 100 derniers états dans une zone défilante qui occupe la hauteur disponible, avec icône et libellé ; un clic annule ou rétablit jusqu'à l'état choisi.
- **Projets** : format natif `.agd` binaire compressé (zlib) en **version 2**, rétrocompatible avec la **version 1** ; la v2 ajoute l'écrêtage et les masques 8 bits compressés, sous la signature `AGD1` inchangée. Projets récents (15 maximum), ouverture par glisser-déposer d'un `.agd`, dialogue de fichiers intégré à egui (sans `rfd`) et export PNG vers le chemin choisi avec confirmation d'écrasement.
- **Autosauvegarde.** Les projets modifiés ont chacun un fichier de secours dans `.agd-autosaves/<nom du projet>/recovery.agd`, à côté du projet. Les brouillons ont chacun un fichier dans `.agd-drafts` dans le profil. Au démarrage, l'application propose la sauvegarde valide la plus récente. Les anciens `.autosave.agd` partagés s'ouvrent comme brouillons. La lecture GPU se fait par calque et l'écriture publie le fichier complet en une seule opération.
- **Canevas et vue** : préréglages 1080p, 4K, carré 1080 et carré 2K ; dimensions comprises entre 64 et 8192 pixels par côté. L'action **Ajuster a la fenetre** du menu Affichage cadre la totalité de la toile dans la fenêtre. L'aimantation à la grille (pas réglable, dans le panneau Réglages et le menu Affichage) arrondit les points canvas au multiple le plus proche ; les guides de symétrie tracent les axes horizontaux, verticaux et radiaux correspondant au mode actif.

---

## Panneaux ancrables et Réglages du pinceau

Quatre panneaux de contenu - **Couleur**, **Réglages**, **Calques** et **Pinceau** - sont des fenêtres indépendantes rendues en cartes arrondies (rayon 14) avec ombre douce, en-tête unique et bouton de fermeture circulaire façon macOS, marge intérieure de 12 px. Chacune peut être ancrée à **gauche**, à **droite**, en **bas** ou rester **flottante**. Déplacez une fenêtre par sa **barre de titre** : les bandes gauche, droite et basse acceptent le dépôt, le centre du canevas laisse la fenêtre flottante à l'endroit du relâchement. Le contenu n'est pas une zone de déplacement, donc les boutons et curseurs répondent normalement. Les zones ancrées se redimensionnent par leurs poignées flottantes et discrètes (pilule fine accentuée au survol ; largeur 160 à 520 px sur les côtés, hauteur 100 à 520 px en bas) et les fenêtres flottantes par leur poignée de coin en bas à droite (deux traits discrets accentués au survol). Les panneaux attachés (gauche, droite, bas) reposent sur une **carte de zone** arrondie peinte derrière eux ; les fenêtres flottantes gardent leur propre carte avec ombre. La disposition par défaut place Couleur et Réglages à gauche (largeur 264 px), Calques à droite (largeur 272 px) et Pinceau en fenêtre flottante (372 x 500 px). Le pied du panneau Réglages affiche le HUD de statut (outil, coordonnées ou dimensions, zoom).

La disposition - zones, ordre des panneaux, largeurs, hauteur, position et taille des fenêtres flottantes et bord d'attache du Dock (`tool_dock=Top|Right|Bottom|Left`) - est sauvegardée automatiquement dans `%APPDATA%/logiciel-dessin/layout.txt` sous Windows (`$HOME/.config/logiciel-dessin/layout.txt` ailleurs), au format `version=2`. Un ancien fichier sans clé `tool_dock` reste lu avec le Dock en bas. Un fichier `version=1` reste lisible. Un fichier absent ou illisible laisse la disposition par défaut ; un fichier partiellement invalide est lu ligne par ligne en ignorant les entrées inconnues.

La fenêtre **Réglages du pinceau** est toujours accessible, quel que soit l'outil actif, via le panneau Pinceau (flottant par défaut) : type et taille du pinceau, opacité, dureté du contour, stabilisation et dynamique de pression. Le popup par **clic droit sur le canevas** reste disponible pour un réglage rapide du type et de la taille, ancré au point du clic et refermé au choix d'un preset, avec `Échap` ou par un clic à l'extérieur.

---

## Arborescence

```text
logiciel-dessin/
+-- Cargo.toml / Cargo.lock     # Version, dépendances et verrou
+-- rust-toolchain.toml         # Rust 1.95.0, rustfmt et clippy
+-- .cargo/config.toml          # Deux tâches de compilation, symboles réduits
+-- build.rs                    # Ressource Windows app.res et SHA de la CI
+-- app.ico / app.rc / app.res  # Icône de l'exécutable (voir docs/livraison.md)
+-- AGENTS.md                   # Consignes de contribution
+-- docs/                       # Spécifications, architecture, validation, livraison
+-- scripts/                    # check-windows.ps1 et test-windows.ps1
+-- src/
|   +-- main.rs                 # Point d'entrée du binaire
|   +-- lib.rs                  # Bibliothèque logiciel_dessin et réexports historiques
|   +-- desktop/                # Fenêtre winit, surface wgpu, trame et entrées
|   +-- app.rs                  # DrawingApp ; inclut application/ et une partie de ui/
|   +-- application/            # Session, autosauvegarde, commandes et vue
|   +-- ui/                     # Menus, panneaux, dialogues, surcouches, thème
|   |   +-- theme.rs            # Thème Atelier macOS : palette, cartes, contrôles, police
|   |   +-- tool_dock.rs        # Dock d'outils flottant en bas, loupe au survol
|   |   +-- hud.rs              # HUD compact, popover de performance, toasts
|   |   +-- dock/               # DockLayout (modèle) et DockRenderer (rendu des panneaux)
|   +-- engine/                 # Canevas GPU, calques, historique, composition, shaders/
|   +-- drawing/                # Géométrie, pinceaux, formes, couleurs, fusion, document
|   +-- storage/                # Codec AGD, PNG, remplacement, récents, profil
|   +-- project.rs              # Réexports historiques de la persistance
|   +-- shortcuts.rs            # Table de raccourcis et analyse du fichier
|   +-- file_browser.rs         # Dialogue de fichiers egui (.agd / .png)
|   +-- icons.rs / logo.rs      # Atlas d'icônes et logo procéduraux
|   +-- error_log.rs            # Journal horodaté
|   +-- build_info.rs           # Version et commit compilés
+-- examples/
|   +-- benchmark.rs            # Harnais de mesure headless
+-- tests/
    +-- common/                 # Contexte GPU headless et profils temporaires
    +-- phase4_tests.rs         # Autosauvegarde, session, récupération et historique
    +-- project_agd_tests.rs    # Format AGD v1/v2 et récents
    +-- merge_fidelity_tests.rs # Règle de fusion et budget d'historique (GPU)
    +-- ui_*_tests.rs           # Disposition, routage et interactions egui
    +-- text_sanity_tests.rs    # Garde-fou ASCII + accents français
    +-- ...                     # Calques, sélection, symétrie, couleur, pot
```

---

## Compilation et exécution

Sur Windows x64, installez rustup, les outils de build Visual Studio avec le compilateur MSVC x64 et le SDK Windows. Le fichier `rust-toolchain.toml` fixe Rust 1.95.0 et les composants rustfmt et clippy. Pour lancer l'application, il faut un adaptateur graphique compatible avec wgpu.

Pour vérifier une modification, utilisez `cargo check --locked`. Pour ouvrir l'application, compilez puis lancez l'exécutable depuis la racine du dépôt. Cargo limite la compilation à deux tâches en parallèle. Le [guide de validation](docs/validation.md#mémoire-de-compilation) décrit les réglages de mémoire et le nettoyage du cache.

```powershell
cargo build --locked --release
if ($LASTEXITCODE -eq 0) { & .\target\release\logiciel-dessin.exe }
```

Dans un clone Windows standard, Cargo utilise crates.io et le verrou versionné. Exécutez les mêmes contrôles que la CI depuis la racine du dépôt.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
cargo test --locked -- --ignored --show-output
cargo run --release --example benchmark -j 1 -- --scenario flood --size 512 --iterations 3 --out bench.csv
cargo run --release --example benchmark -j 1 -- --scenario composite74 --size 512 --iterations 3 --out bench74.csv
```

En release, `src/main.rs` applique `windows_subsystem = "windows"` : la fenêtre Windows n'ouvre pas de console. Les builds de debug conservent la console. `src/error_log.rs` écrit le journal `atelier-dessin.log` à côté de l'exécutable, ou dans `%APPDATA%\logiciel-dessin` si ce dossier est en lecture seule. Le démarrage, avec la version et le commit, l'arrêt, la perte de périphérique GPU, les erreurs d'autosauvegarde, d'export PNG, de sauvegarde ou de chargement `.agd` et les paniques y sont horodatés.

Les préférences, les projets récents et les sauvegardes de secours des brouillons sont dans `%APPDATA%\logiciel-dessin`. La liste complète des fichiers, la procédure de livraison et la régénération de l'icône sont dans [docs/livraison.md](docs/livraison.md).

---

## Raccourcis clavier

| Raccourci | Action |
| :--- | :--- |
| `B` | Pinceau |
| `E` | Gomme |
| `F` | Remplissage (pot de peinture) |
| `I` | Pipette |
| `Alt` maintenu sur le canevas | Loupe pipette temporaire centrée sur le curseur : le pixel sous le pointeur est la cellule centrale encadrée et sa couleur s'affiche en HEX ; limitée au rectangle de la toile (sauf avec un outil de forme, où `Alt` centre le tracé) |
| `Alt` + clic gauche sur un calque | Bascule l'écrêtage du calque visé dans le panneau Calques, sans loupe ni changement de sélection |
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
| `Tab` | Masquer ou réafficher l'interface (toile seule) ; consommé avant egui, sans déplacement du focus des outils |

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

## Limitations connues

- **Pression et inclinaison du stylet** : winit 0.30 n'expose ni la pression ni l'inclinaison d'un stylet sous Windows. Pour la souris et le stylet Windows, la pression utilisée reste `1.0` et l'inclinaison `[0, 0]` ; les réglages " Pression -> Taille / Opacité " et l'affichage HUD `Pen` ne reflètent donc pas une vraie dynamique de stylet. Une valeur de pression n'est exploitée que depuis les événements tactiles qui fournissent `touch.force`.
- **Canevas** : 64 à 8192 pixels par côté ; le canevas n'est **pas tuilé** (une texture par calque) et les dimensions supérieures sont refusées à l'ouverture et à la création.
- **Historique** : 100 actions maximum par pile, avec élagage dès que le budget estimé de 512 MiB de snapshots est dépassé. Ce n'est pas un historique illimité.
- **Fichiers** : aucun import ni export **OpenRaster** (`.ora`) ; les entrées/sorties prises en charge sont le `.agd` et le PNG. La liste des projets récents stocke des métadonnées (dimensions, date, taille), pas d'aperçu image ; le dialogue de fichiers intégré limite l'affichage à 400 entrées par répertoire.
- **Typographie** : les fichiers sources et documentaires n'utilisent que l'ASCII et les accents français ; le test `tests/text_sanity_tests.rs` interdit tout autre caractère, emoji ou glyphe décoratif (y compris dans les commentaires).
- Le build release Windows est sans console : les erreurs d'exécution ne sont pas affichées dans un terminal. Elles sont écrites dans `atelier-dessin.log`, à côté de l'exécutable ou à défaut dans le profil. Si aucun des deux emplacements n'est accessible, le journal reste silencieux sans affecter l'application.

---

## Tests

`cargo test --locked` exécute les contrôles CPU et indique les scénarios GPU ignorés. `cargo test --locked -- --ignored --show-output` exécute les scénarios GPU headless, affiche l'adaptateur et échoue si aucun périphérique ne démarre. [scripts/test-windows.ps1](scripts/test-windows.ps1) résume ces exécutions, par exemple `.\scripts\test-windows.ps1 -Mode All -Suite phase4_tests`. Les scénarios egui instancient un profil temporaire par test. La recette de fenêtre Windows et le parcours hors ligne sont décrits dans [docs/validation.md](docs/validation.md). Pour la recette visuelle hors écran, [examples/ui_capture.rs](examples/ui_capture.rs) rend l'interface complète (toile, panneaux, Dock, HUD) dans un PNG : `cargo run --locked --example ui_capture -- target/ui_preview.png default` (scénarios `default`, `select`, `perf`, `popup`, `welcome`, `plain`, `loupe`, `dock_top`, `dock_left`, `dock_right`, `dock_end`).

---

## Licence

Distribué sous licence **MIT** uniquement. Voir `LICENSE`. Copyright (c) 2026 logiciel-dessin contributors.
