# Changelog

Les changements visibles pour l'utilisateur sont regroupés par version. Le format suit [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) et la version applicative celle de `Cargo.toml`. Les formats AGD et `layout.txt` ont leur propre numérotation. Les règles de version et la procédure de livraison sont décrites dans [docs/livraison.md](docs/livraison.md).

## [Non publié]

Version de travail `2.1.0-dev`, après la fusion `56262ae` du 30 novembre 2026. Le détail des vérifications est dans [docs/validation.md](docs/validation.md).

### Ajouté

- Sauvegardes de secours distinctes par projet, dans `.agd-autosaves/<nom du projet>/recovery.agd` à côté du projet, et par brouillon dans `.agd-drafts` du profil. Un ancien `.autosave.agd` partagé se récupère comme brouillon.
- La fusion vers le bas accepte les masques et l'écrêtage au sein de la paire et refuse, avec un message, les cas qu'un seul calque Normal ne peut pas représenter. Voir la [règle de fusion](docs/validation.md#historique-et-fusion).
- Le journal indique la version et le commit compilés à chaque démarrage. Si le dossier de l'exécutable est en lecture seule, il est écrit dans `%APPDATA%\logiciel-dessin`.
- La CI Windows publie le binaire release avec son empreinte SHA-256 et un fichier `build-info.txt` qui le relie à son commit.

#### Refonte UI Atelier (thème macOS)

- Thème sombre " Atelier " inspiré de macOS : palette graphite, accent bleu `#0A84FF`, cartes et panneaux arrondis (rayon 14) avec ombre douce, contrôles arrondis (pilules, segments, interrupteurs, bouton de fermeture circulaire) et police système Segoe UI / SF Pro chargée si disponible, avec repli sur les polices egui.
- Dock d'outils flottant en forme de capsule de verre : 12 entrées en 4 groupes (Pinceau B, Gomme E, Remplir F, Pipette I | Sélection rectangle M, Lasso L, Transformation T | Ligne U, Rectangle R, Ellipse O | Déplacement H, Symétrie S). Il s'attache au bord de son choix (haut, bas, gauche, droite) en glissant sa poignée : bande lumineuse sur le bord visé, aimantation élastique avec brève lueur d'accrochage, bord mémorisé (`tool_dock=` dans `layout.txt`) et bande de 96 px réservée du côté actif. Au survol, effet de loupe (l'icône pointée grossit jusqu'à x1,55, ses voisines décroissent selon la distance) et la silhouette de la barre elle-même se déforme : une bosse unique (enveloppe lisse de cercles tangents à la capsule) suit le pointeur le long du grand axe et s'estompe quand la souris la quitte, sans ovale rapporté ni cadre carré autour des icônes ; infobulle dans un calque dédié avec nom et raccourci et petit point bleu sous l'outil actif. L'ancien dock latéral gauche de 52 px est supprimé.
- HUD de statut compact (outil, coordonnées ou dimensions, zoom, pression, calque en édition de masque) intégré en pied du panneau Réglages, sous la forme d'une ligne qui se replie dans la largeur du panneau : il ne flotte plus au-dessus de la toile. Le bouton `Perf` de la barre supérieure ouvre un popover de performance détaillé ancré sous celle-ci (frame médiane et p95, poll GPU, dabs/frame, profondeurs annuler/rétablir, p95 des phases). Les messages de statut s'affichent en notifications toast en bas de la zone de toile, au-dessus du Dock. `F3` bascule le HUD et `Tab` masque toute l'interface, Dock et HUD compris.

### Modifié

- La compression et l'écriture de l'autosauvegarde se font hors du fil de la fenêtre. Au repos, l'application attend l'échéance de deux secondes sans redessiner en continu.
- L'écriture des projets et de `layout.txt` remplace la cible en une seule opération après synchronisation du fichier temporaire. Un échec laisse la version précédente en place.
- Rust 1.95.0 est fixé par `rust-toolchain.toml` et les commandes de référence utilisent `--locked`. Les scénarios GPU sont exécutés séparément et échouent si aucun adaptateur ne démarre.
- Le code est réparti entre `src/desktop`, `src/application`, `src/ui`, `src/engine`, `src/drawing` et `src/storage`. Les chemins de la bibliothèque utilisés par les tests restent disponibles.

#### Refonte UI Atelier (interface)

- Barre supérieure unifiée de 36 px : logo, menus discrets Fichier, Édition et Affichage, titre du document centré lorsque la fenêtre est assez large, puces d'information à droite (outil actif, dimensions de la toile, zoom, bouton `Perf`). La barre contextuelle Sélection / Transformation devient une rangée de pilules.
- Panneaux ancrables en cartes arrondies (rayon 14) avec ombre douce, en-tête unique, bouton de fermeture circulaire façon macOS, marge intérieure de 12 px et poignée de redimensionnement flottante discrète (deux traits de coin accentués au survol). Les poignées de redimensionnement des zones deviennent des pilules fines accentuées au survol, sans barres bleues permanentes.
- Contenu des panneaux repris pour ne plus déborder : roue chromatique centrée, champs HEX/RGB/HSV sur toute la largeur, sections en petits titres, interrupteurs, contrôles segments Contour/Plein et mode de sélection, listes Historique et Calques en lignes arrondies tronquées proprement, sans titres dupliqués " Couleur " ou " Calques ". Le popup Pinceau du clic droit est une carte arrondie. Les barres de défilement fines restent visibles dès que le contenu dépasse.
- Les panneaux attachés (gauche, droite, bas) reposent sur une carte de zone arrondie peinte derrière eux ; les fenêtres flottantes gardent leur propre carte avec ombre.
- Le pied de statut du panneau Réglages remplace l'ancienne pastille HUD flottante sur la toile ; le panneau Pinceau flottant reste ouvert par défaut.
- La loupe pipette (Alt maintenu) est centrée sur le curseur : le pixel sous le pointeur est la cellule centrale encadrée et sa couleur s'affiche en HEX, sans décalage trompeur.
- Disposition par défaut : largeur gauche 264 px (Couleur et Réglages) et largeur droite 272 px (Calques), Pinceau en fenêtre flottante 372 x 500 px. `layout.txt` reste en `version=2` (lecture v1 conservée, aucune migration requise, clé optionnelle `tool_dock=` pour le bord du Dock) et les largeurs demeurent réglables de 160 à 520 px.

### Corrigé

- Nouveau projet réinitialise le chemin et l'état enregistré. Enregistrer sous ne change le chemin qu'après une écriture réussie.
- Une récupération impossible affiche son erreur et conserve le document ouvert. La sauvegarde de secours n'est plus ajoutée aux projets récents.
- Les modifications sont détectées par une révision du document, même lorsque l'historique a atteint sa limite. Le retour à l'état enregistré par annulation est reconnu.
- Fusionner et aplatir abandonnent la branche de rétablissement. Le budget d'historique compte l'action entrante et toutes les textures conservées.
- Les tests n'écrivent plus dans le profil habituel.
- Un glisser rapide des titres de panneaux et des séparateurs est pris en compte. Les clics sur la toile lui parviennent quand les panneaux sont affichés.
- Les rectangles tracés en symétrie radiale apparaissaient sous forme de traits.

#### Ajouté (refonte du rendu des panneaux, commit `9143cd6`)

- Rendu des panneaux ancrables sans `egui::Window`. Une seule session de glisser (`DockRenderer`), des événements explicites (`Dropped`, `FloatingResized`, `OpenChanged`) et une barre de titre maison remplacent la resynchronisation avec l'état interne d'egui. Le rectangle fourni par `DockLayout` est la seule source de vérité, y compris pendant le glisser.
- Persistance : `layout.txt` est écrit en `version=2` ; les fichiers `version=1` restent lus sans conversion.

#### Corrigé (refonte du rendu des panneaux, commit `9143cd6`)

- Fenêtres ancrables : suppression des contournements liés à `WindowDrag::Anywhere`, à `current_pos`, à `fixed_size` ignoré par egui 0.37 et au retard d'une image. Le décalage de prise vient maintenant de l'image du bouton enfoncé, les panneaux ancrés remplissent exactement leur zone et l'aperçu de dépôt utilise les rectangles de l'image courante. Le corps d'un panneau n'est plus une zone de déplacement : les widgets du contenu restent cliquables. Les fenêtres flottantes se redimensionnent par une poignée en bas à droite.
- Tests : les trois tests de fenêtre du rendu des panneaux couvrent l'événement de dépôt unique, le suivi sans accélération d'une fenêtre flottante et l'absence d'interception des clics du contenu. Les tests de bout en bout de `tests/ui_integration_tests.rs` et les tests de modèle restent verts.

## [2.0.2] - 2026-11-27

Commit `655ece4` ("v2.0.2 refonte du systeme de fenetre"), fusionné par `5c2c481`. Aucun tag ni binaire publié n'est associé.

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

## [2.0.1] - 2026-11-26

Commit `816ac72` ("v2.0.1"). Cette section regroupe aussi les changements du commit `c346325` ("V2") du même jour, que le journal d'origine ne distinguait pas. Aucun tag ni binaire publié n'est associé.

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

## Historique sans version - 2026-11-25

Commit `c324d20` ("Corrections B0-B7"). La publication initiale `03dd671` du 24 novembre 2026 n'a pas de notes.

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
