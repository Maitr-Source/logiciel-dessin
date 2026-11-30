# Migration de l'arborescence

Correspondances et ordre d'exécution proposés pour la migration décrite dans [architecture.md](architecture.md). Les lots se rattachent au [PLAN.md](../PLAN.md) et aux [spécifications](specs.md). La première extraction place la session et la collecte incrémentale dans `src/application/`, les données AGD dans `src/drawing/document.rs` et le codec, les fichiers et les chemins de profil dans `src/storage/`. Les réexports des modules `app` et `project` conservent les imports existants.

Les lots 1 à 5 ont été appliqués le 30 novembre 2026. Les fichiers sources de la colonne de gauche ont été supprimés ou réduits à des réexports. Les déplacements restants, comme l'autonomie du module `application` et le transfert de `shortcuts.rs`, `file_browser.rs`, `icons.rs`, `logo.rs` et `error_log.rs`, sont listés dans les [écarts de l'architecture](architecture.md#état-après-la-migration). Les consignes de `AGENTS.temp.md` ont été vérifiées et intégrées à [AGENTS.md](../AGENTS.md).

## Correspondance des fichiers

Les chemins sont relatifs à la racine du dépôt. Une extraction répartit le contenu d'un fichier entre plusieurs modules. Les chemins de compatibilité existants peuvent rester sous forme de réexports pendant la migration.

| Source actuelle | Destination proposée | Travail associé |
| --- | --- | --- |
| `src/main.rs` | `src/main.rs`, `src/desktop/{mod,window,input,frame}.rs` | Garder le démarrage du binaire et l'attribut de sous-système Windows en place. Déplacer l'état winit et wgpu dans `window`, le routage winit dans `input`, la cadence et les passes dans `frame`. |
| `src/app.rs` | `src/application/{mod,session,autosave,commands,tools,view}.rs` | Extraire les transitions de document et d'enregistrement, les tâches d'autosauvegarde, les commandes et l'état des gestes. `view` fournit cadrage, projection explicite et résumés de lecture. Les paramètres d'outil restent côté application. |
| `src/app.rs`, interface et instrumentation | `src/ui/{mod,menus,panels,dialogs,canvas_overlay}.rs`, `src/desktop/metrics.rs` | Extraire `render_ui` par section, avec ses états de saisie, polices, thème, popup, textures et modales. Donner à `ui` les résumés de calques et les résultats de la loupe et des vignettes. Mesurer les phases côté boucle de trame et exposer un résumé au HUD. |
| `src/canvas.rs` | `src/engine/{mod,canvas,history,composition,strokes,selection,readback}.rs` | Garder `Canvas` comme point d'entrée du moteur. Extraire historique, cache de composition, lots de dabs, édition de sélection et transferts GPU. Déplacer `DirtyRect` vers `src/drawing/geometry.rs`. Représenter le type d'action d'historique côté moteur et ses libellés et icônes côté interface. |
| `src/layer.rs`, `src/blend.rs` | `src/engine/layer.rs`, `src/drawing/blend.rs` | Placer textures, masques et uniformes côté moteur. Rapprocher les deux définitions de `BlendMode` dans le module CPU en préservant les conversions et API requises. Vérifier le lien entre discriminants, octets AGD et paramètres WGSL. |
| `src/brush.rs`, `src/shape.rs`, `src/flood_fill.rs`, `src/selection.rs` | `src/drawing/{brush,shape,flood_fill,selection}.rs` | Déplacer les algorithmes CPU. Faire dépendre le remplissage de la géométrie CPU. Les passes GPU de remplissage et l'édition de sélection restent dans le moteur. |
| `src/color.rs` | `src/drawing/color.rs`, `src/ui/color_picker.rs` | Garder conversions, analyse de saisie et nuancier dans le module CPU. Déplacer le widget `hsv_color_picker` côté egui. |
| `src/transform.rs` | `src/drawing/transform.rs`, `src/engine/transform.rs` | Isoler la géométrie, les poignées et les calculs de position côté CPU. Garder pipelines, textures et cycle de validation ou d'annulation dans le moteur. L'interface dessine un aperçu à partir des coordonnées exposées. |
| `src/viewport.rs`, `src/shaders/*.wgsl` | `src/engine/viewport.rs`, `src/engine/shaders/` | Déplacer les passes de présentation du composite et de la sélection avec les shaders. Corriger les chemins `include_str!` qui dépendent du nouveau dossier. Comparer les images et la compilation des pipelines. |
| `src/project.rs`, sections fichiers de `src/canvas.rs` | `src/drawing/document.rs`, `src/storage/{mod,agd,autosave,recent_projects,png,paths,replace}.rs` | Séparer modèle CPU, codec, fichiers de secours, récents, encodage PNG et accès aux chemins. Placer la lecture et le téléversement GPU dans le moteur. Déplacer la gestion des destinations et du résultat vers l'application. |
| `src/dock.rs`, `src/ui_layout.rs` | `src/ui/dock/{mod,layout,renderer}.rs`, `src/storage/preferences.rs` | Réunir modèle et rendu d'ancrage dans le même sous-module. Préserver disposition et format v1/v2. Déplacer l'accès aux fichiers vers `preferences` et conserver l'analyse du texte dans `layout`. |
| `src/shortcuts.rs`, `src/file_browser.rs` | `src/ui/{shortcuts,file_browser}.rs`, `src/storage/{preferences,directory}.rs` | Garder la traduction des touches, l'analyse des raccourcis et le dialogue chez egui. Faire fournir les entrées de répertoire et les textes du profil par le stockage. Le contrôleur reste responsable des décisions d'ouverture ou d'enregistrement. |
| `src/icons.rs`, `src/logo.rs`, `src/error_log.rs` | `src/ui/icons.rs`, `src/ui/logo.rs`, `src/desktop/logging.rs` | Garder une génération d'image de logo accessible au démarrage et à l'interface. L'adaptateur Windows l'utilise pour la fenêtre et la barre des tâches. Placer l'installation du journal avec le démarrage. Conserver temporairement les fonctions publiques utilisées. |
| `src/lib.rs`, `tests/`, `examples/benchmark.rs` | Mêmes chemins | Déclarer les nouveaux modules au fil des lots et garder les réexports nécessaires. Garder les cibles de test Cargo existantes pendant les extractions. Une fois stabilisées, répartir au besoin `phase3_tests.rs` et `phase4_tests.rs` dans les suites déjà dédiées aux outils, préférences, documents ou historique. |
| `build.rs`, `app.rc`, `app.ico`, `app.res`, `Cargo.toml`, `Cargo.lock`, `.github/workflows/rust.yml` | Mêmes chemins | Conserver les points d'entrée de compilation et la chaîne d'icône pendant le déplacement des sources. Les corrections de version Rust et de CI suivent le premier lot du plan. |

Les noms entre accolades désignent les fichiers de destination dans le répertoire indiqué. Les divisions de `app.rs` et `canvas.rs` se font par responsabilité, avec de petits déplacements vérifiables. Les [modules publics actuels](../src/lib.rs) sont utilisés directement par les [tests d'intégration](../tests/e2e_suite.rs) et le [benchmark](../examples/benchmark.rs).

## Ordre de migration

### 1. Stabiliser la base et isoler les données

- Suivre le lot 1 du plan. Distinguer les tests CPU, GPU headless et la recette native Windows. Relever le comportement de référence et les échecs connus sur un clone propre avec les dépendances verrouillées.
- Injecter les chemins de test et isoler profil, récents et autosauvegardes. Relever les chemins publics réellement utilisés, les références `include_str!` des shaders et les invocations ciblées de `cargo test --test` avant tout déplacement.
- **Passage au lot suivant.** Les résultats de référence identifient les scénarios exécutés et le backend. L'exécution de tests et de la recette est isolée des dessins et réglages personnels.

### 2. Extraire la persistance et corriger la session

- Séparer codec AGD et données CPU, puis réexporter les types et fonctions historiques. Faire circuler les données entre stockage et moteur. Le décodage AGD peut être vérifié indépendamment de toute initialisation GPU.
- Extraire `session` et `autosave` de `DrawingApp` avec un adaptateur pour les événements existants. Isoler le remplacement de fichiers. Établir la frontière de lecture GPU avec la sauvegarde et l'export. Corriger ensuite l'identité du document, la révision, les transitions et la récupération, dans les changements fonctionnels du lot 2 du plan. Introduire le suivi de révision auprès de l'historique existant dès ce lot. L'extraction complète de l'historique vient au lot 3.
- **Passage au lot suivant.** Les jeux AGD v1/v2 gardent leur sens. Les parcours S10 à S12 vérifient la compatibilité, le succès et l'échec des opérations. L'interface suit le résultat des commandes.

### 3. Organiser le moteur et l'historique

- Extraire géométrie et outils CPU, puis organiser les fichiers de `Canvas` autour des calques, de la composition et des mutations. Migrer `UndoAction` et les informations d'historique en gardant les usages publics requis. Préserver l'ordre de la pile et les conventions de pixels. Mettre à jour les inclusions de shaders dans le même changement que leur déplacement.
- Rassembler les mutations de calques et leurs entrées d'historique derrière les opérations du moteur. Traiter le rétablissement, le budget et la fidélité dans le lot 3 du plan.
- **Passage au lot suivant.** Les suites de dessin, sélection et calques vérifient S01 à S07 et S13 avec un contexte GPU effectif quand requis. L'annulation et le rétablissement, les masques et la lecture AGD se vérifient sur les chemins existants.

### 4. Découpler l'interface et le démarrage Windows

- Extraire les menus, dialogues et panneaux un par un. Pour chaque action migrée, remplacer les accès directs au canevas par une commande et une projection de lecture. Rassembler l'ancrage sous `ui/dock`, puis isoler entrée, surface et trame dans `desktop`.
- Conserver les tests du routage, de la disposition et des raccourcis. Exécuter la recette du lot 4, notamment zoom, focus, redimensionnement, flottants, perte de focus et redémarrage. Vérifier la progression de l'autosauvegarde sans interaction sur ce chemin complet.
- **Passage au lot suivant.** Les tests S08 et S09 couvrent le glisser synthétique et la fenêtre Windows. Les passes produisent un résultat comparable au point de référence. Les commandes utilisateurs restent accessibles avec les raccourcis et gestes existants.

### 5. Mettre à jour les points d'entrée et activer les consignes

- Adapter les liens du README, les imports documentés et les chemins de tests. Garder les réexports utiles et retirer les façades de migration dont les usages ont été vérifiés. Comparer les listes de tests avant et après un éventuel renommage de suite.
- Vérifier que les chemins et responsabilités cités dans `AGENTS.temp.md` correspondent au dépôt migré. Renommer ce fichier en `AGENTS.md` à la racine après validation de l'architecture et des contrôles du lot 5. Vérifier la découverte des consignes dans une nouvelle session.
- **Acceptation finale.** Le dépôt garde un seul crate et ses points d'entrée, ses dessins AGD restent lisibles et les chemins usuels sont validés depuis le binaire. Les consignes pointent vers les modules réellement en place. Le relevé de fin indique les commandes effectuées, leurs résultats et les validations restantes.
