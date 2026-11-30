# Changelog

## 2026-11-30

### Ajouté

- `src/dock.rs` : rendu des panneaux ancrables sans `egui::Window`. Une seule session de glisser (`DockRenderer`), des événements explicites (`Dropped`, `FloatingResized`, `OpenChanged`) et une barre de titre maison remplacent la resynchronisation avec l'état interne d'egui. Le rectangle fourni par `DockLayout` est la seule source de vérité, y compris pendant le glisser.
- Persistance : `layout.txt` est écrit en `version=2` ; les fichiers `version=1` restent lus sans conversion.

### Corrigé

- Fenêtres ancrables : suppression des contournements liés à `WindowDrag::Anywhere`, à `current_pos`, à `fixed_size` ignoré par egui 0.37 et au retard d'une image. Le décalage de prise vient maintenant de l'image du bouton enfoncé, les panneaux ancrés remplissent exactement leur zone et l'aperçu de dépôt utilise les rectangles de l'image courante. Le corps d'un panneau n'est plus une zone de déplacement : les widgets du contenu restent cliquables. Les fenêtres flottantes se redimensionnent par une poignée en bas à droite.
- Tests : les trois tests de fenêtre déplacés dans `src/dock.rs` couvrent l'événement de dépôt unique, le suivi sans accélération d'une fenêtre flottante et l'absence d'interception des clics du contenu. Les tests de bout en bout de `tests/ui_integration_tests.rs` et les tests de modèle restent verts.

## 2026-11-27

### Ajouté

- Interface : quatre panneaux de contenu - Couleur, Reglages, Calques et Pinceau - sont des fenetres ancrables a gauche, a droite, en bas ou flottantes. Deplacement par la barre de titre, depot dans une bande d'accroche pour changer de zone, redimensionnement par les separateurs des zones laterales / basse ou par les bords d'une fenetre flottante. La disposition (zones, ordre, largeurs, hauteur, position et taille des fenetres) est ecrite de maniere atomique dans `%APPDATA%/logiciel-dessin/layout.txt` sous Windows (`$HOME/.config/logiciel-dessin/layout.txt` ailleurs) et relue au demarrage ; une ligne invalide est ignoree sans perdre le reste. Valeurs par defaut : Couleur et Reglages a gauche, Calques a droite, Pinceau flottant.
- Pinceau : la fenetre "Reglages du pinceau" est toujours accessible via le panneau Pinceau, quel que soit l'outil actif (type, taille, opacite, durete, stabilisation, dynamique de pression). Le popup Taille/Type du clic droit sur le canevas reste disponible en plus, avec son ancrage au point du clic et sa fermeture par preset, `Echap` ou clic exterieur.
- Calques : selection multiple avec `Maj` + clic dans le panneau Calques. Un clic simple isole un calque, `Maj` + clic ajoute ou retire un calque, l'ensemble ne reste jamais vide et le calque actif demeure unique pour la peinture. `Canvas::selected_layer_ids` stocke des IDs stables (et non des indices), avec `select_layer_only`, `toggle_layer_selection`, `is_layer_selected`, `selected_layer_indices`, `selection_snapshot` et `reconcile_layer_selection`. Les IDs fantomes sont elimines a chaque reconciliation et le calque actif est toujours reintegre.
- Historique : `UndoAction::Batch { actions }` regroupe plusieurs actions en une seule entree (`Canvas::push_batch`), avec undo en ordre inverse et redo en ordre direct ; `UndoAction::SelectionChanged { prev_ids, next_ids }` rend la selection annulable via `Canvas::push_layer_selection_change`. Les reglages pris en charge (visibilite, opacite, ecritage, verrouillage alpha, mode de fusion, ordre, suppression) s'appliquent a la selection et forment un seul lot d'historique.
- Tests : `tests/layer_multiselect_tests.rs` couvre la selection simple et multiple, la reconciliation avec IDs fantomes, l'undo/redo de selection en une entree, un lot de deux changements de visibilite en une entree, et l'increment de `composition_generation` apres deplacement de calque et redimensionnement. Les tests GPU retournent proprement si aucun adaptateur n'est disponible.

### Corrigé

- Symetrie des formes : `transform_point` (dans `src/brush.rs`) centralise la transformation des points exactement comme `transform_dab`, et `src/shape.rs` rastérise la geometrie tournee dans sa boite englobante reel au lieu de ne pas transformer les formes. Ligne, rectangle, ellipse et polyligne suivent maintenant les sept modes (Aucune, Horizontal, Vertical, Quad, Radial 2/4/8), avec les memes miroirs et rotations que le pinceau ; les figures decalees et les modes radiaux ne produisent plus de barres ou de coins parasites. `rasterize_shape` sans rotation reste identique au pixel pres.
- Cache de composition : `Canvas::composition_generation` est incremente par toute mutation structurelle (ajout, suppression, deplacement, fusion, aplatissement, redimensionnement) et `needs_composite` est positionne en consequence. Le cache de bind groups n'est plus reutilise apres le remplacement des vues de calques, ce qui supprime les affichages figes ou incoherents apres une telle operation.
- Fenetres ancrables : le glisser-déposer fonctionne reellement. egui 0.37 deplace une fenetre en mode `TitleBar` via le widget interne `__title_click`, donc `inner.response.dragged()` restait faux et le code d'ancrage ne recevait jamais le geste. `show_dock_panel` utilise desormais `WindowDrag::Anywhere` ; `DrawingApp.dragging_panel` suspend `current_pos` pendant le glisser et sur l'image du relachement pour eviter le retour en arriere, et `record_dock_panel` ne reinjecte plus la position observee pendant le drag (sinon la fenetre s'enfuit). Les panneaux ancres remplissent exactement leur zone grace a l'espace alloue dans le contenu (egui 0.37 ignore `fixed_size` sur une fenetre non redimensionnable). Le depot en flottant conserve la position visuelle du relachement au lieu de placer le coin superieur sous le pointeur. Les widgets interactifs du contenu restent cliquables et les poignees de redimensionnement des zones fonctionnent.
- Tests : `src/app.rs` ajoute trois tests de fenetre (signalement du drag, suivi sans acceleration d'une fenetre flottante, clic d'un bouton du contenu) et `tests/ui_integration_tests.rs` ajoute deux tests de bout en bout (depot d'un panneau de gauche vers la droite via `render_ui`, redimensionnement d'une zone par sa poignee).
- Documentation : `README.md`, `LISEZMOI.txt` et `CHANGELOG.md` decrivent les panneaux ancrables, la persistance de `layout.txt`, la fenetre de reglages du pinceau, la selection multiple et les corrections ci-dessus.

## 2026-11-26

### Corrigé

- Aplatissement : `Canvas::flatten_layers` remplace la pile entière en une seule opération et pousse un unique `UndoAction::LayersFlattened`. Un seul `Ctrl+Z` restaure tous les calques et l'index actif, un seul `Ctrl+Y` réapplique l'aplatissement ; l'historique affiche " Aplatir - N calques ".
- Fusion à opacité réduite : `merge_layer_down` composait des pixels prémultipliés avec `composite_straight_masked` comme s'ils étaient non prémultipliés, puis laissait l'opacité et le masque du calque inférieur s'appliquer une seconde fois à l'affichage. La fusion utilise désormais le shader `layer_blit.wgsl` sur un fond transparent et normalise le calque résultant (opacité 100 %, mode Normal, masque et écrêtage cuits puis retirés). Le composite avant/après fusion est identique à 2 unités 8 bits près ; l'undo restaure les réglages d'origine des deux calques et le redo les réapplique.
- Alt hors canevas : la loupe pipette ne s'active plus quand le pointeur est sur le panneau droit ou un widget egui ; `should_activate_loupe` filtre l'appui dans `main.rs`, le survol et le rendu sont également limités au rectangle de la toile. Le relâchement d'Alt reste global. `Alt` + clic gauche sur une ligne du panneau Calques bascule désormais l'écrêtage du calque visé via `toggle_layer_clipping`, sans activer la loupe ni changer le calque actif.
- Volet Taille/Type de pinceau : il ne suit plus la souris. Il s'ouvre uniquement sur un clic droit dans le rectangle du canevas, fige son ancrage au point du clic et se ferme au choix d'un preset, avec `Échap` ou sur un clic à l'extérieur ; un clic gauche sur le canevas ne démarre alors aucun trait. Le relâchement droit reste sans effet.
- `Tab` : la bascule d'interface est interceptée avant la livraison à egui et vide le focus clavier. Deux pressions successives ne déplacent plus le focus dans le dock gauche ni ne sélectionnent d'outil ; `Tab` continue de naviguer dans les champs de texte et les modales.
- Icône Windows : une seule image 64 x 64 est désormais appliquée à `ICON_SMALL` et à `ICON_BIG`, avant et après la création de la fenêtre. Les deux canaux ne peuvent plus afficher des logos différents. Une icône déjà épinglée peut rester en cache dans Explorer jusqu'à un détache/réépinglage.
- Calques/historique : les deux zones de défilement portent des identifiants distincts, la liste des calques a une hauteur bornée et la molette n'agit sur la vue que si le pointeur est dans le rectangle du canevas. Un scroll dans les calques ne défile plus l'historique.
- Latence de tracé : `AutoVsync` utilisait une file de présentation de trois images et pouvait bloquer `get_current_texture()`. Le mode `Mailbox` est désormais sélectionné quand le pilote le prend en charge (DX12/Vulkan), avec repli sur `AutoVsync` : une seule image en attente, sans déchirure ni attente superflue.
- Grandes formes : l'étirement synthétique des dabs de masque était plafonné à `tilt = 512`, soit environ 477 px. Au-delà, les cotés d'un rectangle s'arrêtaient avant les coins ; le facteur d'étirement n'est plus borné artificiellement.
- Chemin chaud du tracé : suppression de copies inutiles des dabs et des réglages de pinceau à chaque événement de souris, réutilisation du vecteur de calques visibles et des libellés de passes pendant la composition.
- Autosave : le calcul de la signature du document (clonage du nom de chaque calque et du chemin du projet) est désormais ignoré quand l'intervalle de 2 s n'est pas écoulé ; auparavant il s'exécutait à chaque frame.
- Interpolation : le nombre d'évaluations Catmull-Rom par événement pointeur est maintenant proportionnel à la distance / à l'espacement des dabs (minimum 4 au lieu de 32), ce qui réduit le coût CPU des micro-mouvements.
- GPU : suppression d'un `device.poll(PollType::Poll)` redondant à chaque frame (la boucle principale poll déjà le périphérique après la présentation).
- Benchmark : nouveau scénario `frame` mesurant le couple `draw_dabs` + `composite` représentatif d'une frame de tracé réelle.

### Ajouté

- Interface : barre de menu à catégories non défilantes (Fichier, Édition, Affichage) regroupant les actions projet et utilitaires ; le dock latéral ne garde que les outils de dessin et la symétrie. Le panneau Calques adopte une liste compacte façon Procreate/Photoshop : vignettes 48 x 48 issues d'un cache GPU asynchrone (au plus une lecture par intervalle, fond damier pour la transparence), icônes d'action, badges d'état et réglages du calque actif (fusion, opacité, visibilité, alpha, écrêtage, masque).
- Couleur : le nuancier n'enregistre plus les couleurs pendant la navigation dans la roue ; une couleur n'entre dans le LRU que lorsqu'elle est réellement utilisée (validation HEX/RGB/HSV, pipette, loupe, pot ou tracé), avec déduplication Delta-E.
- Outil Ligne : polyligne par clics successifs, validation par double-clic ou Entrée, annulation par Échap ; extrémités Plat/Rond/Carré et jonctions Onglet/Rond/Biseau, avec repli sur Biseau au-delà de la limite d'onglet. Les réglages par défaut Rond/Rond conservent le rendu historique du segment unique.
- Historique : 100 entrées affichées dans une zone défilante occupant toute la hauteur disponible du panneau, avec saut direct à un état ; le budget mémoire de 512 MiB reste inchangé.
- Pinceau : le volet Taille/Type s'ouvre et se ferme par un simple clic droit (bascule), suit le curseur et annule l'échantillonnage de loupe en cours ; le relâchement droit ne cloture aucun tracé. Alt retrouve son rôle unique de loupe et de modificateur géométrique des formes.
- Typographie : suppression de tous les symboles décoratifs et emojis des fichiers du projet (ASCII + accents français uniquement) et ajout du test de garde `tests/text_sanity_tests.rs`.
- Performance : le HUD affiche désormais le p95 par phase (dabs, autosave, composite, egui, rendu, present, poll) pour distinguer une composition coûteuse d'un pic périodique ; le benchmark accepte `--layers` jusqu'à 128 et propose le scénario `composite74` (74 calques exactement).
- Calques : double-clic sur le nom d'un calque pour le renommer, fusion vers le calque inférieur et aplatissement, chacun avec une action d'annulation dédiée qui restaure textures, masque, opacité, fusion, visibilité et écrêtage.
- Vue : action " Ajuster a la fenetre " (menu Affichage) qui cadre la totalité de la toile dans la fenêtre.
- Symétrie : guides des axes de symétrie (horizontaux, verticaux, radiaux) affichés sur le canevas ; aimantation à une grille de pas réglable, avec arrondi au multiple le plus proche (à mi-chemin, `round` s'éloigne de zéro).
- Presse-papiers interne : `Ctrl+C` / `Ctrl+X` / `Ctrl+V` copient, coupent et collent la sélection ; le collage crée un nouveau calque annulable. La table de raccourcis passe à 36 actions.
- Redimensionnement : `UndoAction::CanvasResized` restaure dimensions, calques, sélection et textures système ; les actions antérieures au redimensionnement restent dans l'historique.
- Verrouillage alpha : bascule annulable par calque. Le shader `fs_alpha_lock` masque le trait par l'alpha d'origine et conserve le canal alpha de destination, sans étendre la zone opaque.
- Robustesse : `src/error_log.rs` écrit dans `atelier-dessin.log` (à côté de l'exécutable) le démarrage, l'arrêt, les pertes de périphérique GPU, les erreurs d'autosave, d'export PNG, de sauvegarde/chargement `.agd`, de projets récents et les paniques, avec horodatage ISO.

### Corrigé (ajouts)

- Composition ping-pong : la cible initiale est choisie selon la parité du nombre de calques visibles pour éviter une copie finale systématique ; la copie de garde n'est conservée que comme filet de sécurité. Mesure `composite74` à 512 px, 20 itérations : médiane 5,22 ms / p95 6,13 ms contre 5,48 ms / 6,28 ms avec la copie finale, soit environ 5 % de gain.
- L'historique d'un redimensionnement n'est plus vidé : les actions avant et après l'opération restent accessibles dans l'ordre chronologique, et l'undo/redo restaure la sélection CPU et ses textures GPU.

## 2026-11-25

### Corrigé

- Icône Windows : la barre des tâches affichait l'icône générique du processus car winit ne positionne que `ICON_SMALL`. La même image est désormais appliquée à `ICON_BIG` via `with_taskbar_icon` / `set_taskbar_icon`, pour correspondre au logo affiché dans l'application.
- Écrêtage : l'alpha anti-aliasé du calque inférieur était appliqué deux fois et assombrissait les bords du calque supérieur ; la courbe `1 - (1 - c)^2` compense cette double atténuation, côté CPU comme dans `layer_blit.wgsl`.
- Pot de peinture : la propagation scanline revenait à la ligne d'origine et ne remplissait que deux lignes horizontales ; elle explore désormais toutes les plages contiguës des lignes voisines, y compris les formes en U et les anneaux.
- Documentation : retrait des affirmations sur la pression/inclinaison du stylet sous Windows avec winit 0.30, l'historique illimité, les aperçus `.agd`, les objectifs de FPS et le raccourci `Tab` présenté comme un masquage des panneaux.
- Documentation : arborescence réelle, raccourci `F` (remplissage), limites de 8192 px, 25 actions d'historique et budget mémoire estimé à 512 MiB, licence MIT et consignes de build hors ligne.
- `LISEZMOI.txt` remplacé par un résumé français court et cohérent avec le `README.md`.

### Ajouté

- `LICENSE` avec le texte MIT complet (titulaire : logiciel-dessin contributors).
- Métadonnées et profil release dans `Cargo.toml`, sans modification des dépendances.
- Workflow GitHub Actions exécutant `cargo fmt --check`, `cargo clippy -j 1 --all-targets -- -D warnings`, `cargo test -j 1` et `cargo build --release`.
- Fusion W3C *Compositing and Blending Level 1* : référence CPU dans `src/blend.rs`, shader `layer_blit.wgsl` mis en correspondance et tests dédiés.
- Distance perceptuelle CIE76 (Lab D65) pour le nuancier, avec conservation d'un alias déprécié de l'ancienne métrique RGB.
- Migration complète de `tests/e2e_suite.rs` vers la bibliothèque ; `tests/common/` ne conserve que le contexte GPU headless.
- Formes rectangle/ellipse/ligne : `Maj` impose un carré/cercle, `Alt` centre le tracé sur le point de départ, `Maj+Alt` combine les deux ; l'aperçu et la validation utilisent la même contrainte.
- Navigation : `Ctrl` + molette déplace la vue sans modifier le zoom, en complément de la molette et du clic molette.
- Symétrie : les sept modes sont sélectionnables depuis une liste déroulante commune à tous les outils ; la touche `S` continue de faire défiler les modes.
- Couleur : la roue HUE/HSV et le nuancier restent visibles pour tous les outils ; saisie validée HEX (`#RGB`/`#RRGGBB`), RGB (0..255 ou %) et HSV (0..1 ou %), avec messages d'erreur.

### Documentation finale (par phase)

- **Phase interface** : dock latéral en grille 1 colonne x n lignes (boutons icône uniquement, atlas procédural 8 x 6, infobulles, état actif) et HUD avec métriques de performance, bascule `F3`.
- **Phase composition** : 13 modes de fusion exposés (12 opérations W3C + `Addition` historique), format `.agd` v2 rétrocompatible v1 (signature `AGD1`) et écrêtage par l'alpha du calque inférieur direct.
- **Phase calques** : masques 8 bits éditables au pinceau/gomme, cumul avec l'écrêtage et historique d'annulation dédié.
- **Phase 3 (dessin)** : symétrie `None`/`Horizontal`/`Vertical`/`Quad`/`Radial2`/`Radial4`/`Radial8` via `S`, formes ligne/rectangle/ellipse avec contour ou remplissage, et raccourcis personnalisables (`shortcuts.txt`, modale `Ctrl + K`).
- **Phase 4 (persistance)** : autosave étalé `.autosave.agd` avec récupération au démarrage, panneau d'historique des 25 états avec saut d'état et libellés d'actions ; correction de l'élagage de la pile d'annulation.
- **Phase 0 (outillage)** : benchmark `examples/benchmark.rs` (`cargo run --release --example benchmark -j 1 -- --scenario ... --size ... --iterations ... --out ...`), 3 échauffements, médiane/p95/p99 et scénarios `flood`, `stroke`, `blend`, `composite`, `selection`, `loupe`, `agd`, `shape100`, `shape1000`, `invalid`.
- **Documentation et limites** : `README.md` et `LISEZMOI.txt` alignés sur ces fonctionnalités et sur les mêmes raccourcis, licence MIT seule, build hors ligne via `vendor/` et `-j 1`, absence de canevas tuilé et d'import/export OpenRaster.
