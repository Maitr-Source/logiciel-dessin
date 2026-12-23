# Architecture d'Atelier Dessin Rust

Proposition pour le code au commit `56262ae`. Les chemins sous `src/` dans l'arbre cible décrivent les destinations futures. Les comportements et contraintes sont définis dans les [spécifications](specs.md). Les déplacements et leur ordre figurent dans le [guide de migration](migration-architecture.md).

## Architecture au moment de l'audit

Au commit `56262ae`, le crate tenait en quelques fichiers à la racine de `src/`. Les chemins de ce tableau désignent cet état et se consultent dans l'historique Git.

| Point d'entrée | Responsabilités observées | Problème de frontière |
| --- | --- | --- |
| `src/main.rs` | Événements winit, surface wgpu, intégration egui, soumission et présentation des trames. | Lit les champs de `DrawingApp` et de `Canvas`, soumet les dabs et avance l'autosauvegarde depuis le rendu. |
| `src/app.rs` | État des outils, interactions, rendu des widgets, projet courant, sauvegarde, récents et mesures de performance. | Le même type reçoit les entrées, affiche les dialogues, décide des mutations et déclenche les écritures. |
| `src/canvas.rs` | Calques, ressources GPU, composition, édition, historique, transfert pixels, AGD et PNG. | Certaines commandes de calques et d'historique sont assemblées à l'extérieur. Le moteur connaît les formats, les chemins et les icônes de l'interface. |
| `src/project.rs`, `src/ui_layout.rs`, `src/dock.rs` | Codec et fichiers AGD, autosauvegarde et récents. Modèle de layout, persistance et événements de glisser. | Le codec peut déjà fonctionner sur CPU. Le modèle et le rendu d'ancrage sont déjà distincts, tandis que leur accès aux fichiers reste lié au profil par défaut. |

## État après la migration

Relu à l'étape 5 du [plan](../PLAN.md). Le [moteur](../src/engine/mod.rs) répartit le canevas entre calques, composition, tracés, sélection, transformation, transferts GPU et historique. La [couche de dessin CPU](../src/drawing/mod.rs) contient la géométrie, les outils, les modes de fusion et les données de document. Le [stockage](../src/storage/mod.rs) regroupe le codec AGD, le PNG, le remplacement de fichiers, les récents et les chemins de profil. Le [démarrage Windows](../src/desktop/mod.rs) possède la fenêtre, la trame et le routage des entrées. Le code de la bibliothèque importe ces chemins directement. Les [réexports](../src/lib.rs) maintiennent les chemins historiques utilisés par les tests et le benchmark.

L'interface s'appuie sur trois modules dédiés à la refonte visuelle : [ui/theme.rs](../src/ui/theme.rs) porte la palette graphite inspirée de macOS, l'accent bleu `#0A84FF`, les cartes et contrôles arrondis ainsi que la police système (Segoe UI, SF Pro ou équivalent, avec repli sur les polices egui) ; [ui/tool_dock.rs](../src/ui/tool_dock.rs) dessine le Dock d'outils flottant, attachable aux quatre bords de la zone de toile (`DockEdge`, persisté par la clé `tool_dock=` de `layout.txt`) avec déformation élastique de la capsule au survol, poignée de déplacement, bande d'aimantation et animation d'accrochage ; [ui/hud.rs](../src/ui/hud.rs) regroupe le HUD compact, le popover de performance et les notifications toast. Le Dock d'outils est un `egui::Area` flottant, distinct des zones de `DockLayout` : il n'occupe aucune largeur latérale et le viewport central lui réserve une bande de 96 px du côté de son bord d'attache (`DOCK_CLEARANCE`). Les panneaux Couleur, Réglages, Calques et Pinceau restent pilotés par `DockLayout` et rendus par `DockRenderer` ; les panneaux attachés reposent sur une carte de zone peinte par `render_panels`, et le HUD de statut (outil, coordonnées ou dimensions, zoom) est rendu par `hud.rs` en pied du panneau Réglages, sans pastille flottante sur la toile.

| Écart avec l'organisation cible | Situation actuelle |
| --- | --- |
| `src/application/` n'est pas un module autonome | `DrawingApp` reste défini dans [app.rs](../src/app.rs). Les fichiers `application/{session,autosave,commands,view}.rs` et `ui/{menus,panels,dialogs,canvas_overlay}.rs` y sont inclus par `#[path]` comme sous-modules, avec accès aux champs privés. Leur séparation demande une API de commandes et de projections. |
| Modules encore à la racine | [shortcuts.rs](../src/shortcuts.rs), [file_browser.rs](../src/file_browser.rs), [icons.rs](../src/icons.rs), [logo.rs](../src/logo.rs) et [error_log.rs](../src/error_log.rs) n'ont pas rejoint `ui/` ou `desktop/`. Leurs chemins publics sont utilisés par les tests. |
| Le moteur lit et écrit des fichiers | `Canvas::save_agd`, `Canvas::load_agd` et `Canvas::export_png` de [readback.rs](../src/engine/readback.rs) appellent `storage`. L'enregistrement de la session lit les pixels avec `read_project`, puis écrit par `storage`. L'ouverture d'un projet passe encore par `Canvas::load_agd`. L'export PNG de l'application écrit aussi par `storage`. |
| Types egui hors de `ui` | `Canvas` convertit une position en `egui::Pos2` pour la loupe. `application` et `ui` manipulent des ressources wgpu pour les lectures et les vignettes. |
| Préférences | Les chemins par défaut du layout et des raccourcis sont définis dans `ui/dock/layout.rs` et `shortcuts.rs`, puis rassemblés par [paths.rs](../src/storage/paths.rs). L'écriture du layout passe par le remplacement du stockage. |

Ces écarts n'affectent ni les formats ni les parcours vérifiés. Ils sont à traiter par de petites extractions, chacune comparée aux suites existantes.

## Organisation cible

Garder **un crate Cargo**, la bibliothèque `logiciel_dessin`, le binaire Windows et le benchmark. Organiser le code en modules internes. Le moteur garde les pixels de travail sur GPU. Le document CPU représente les données échangées au chargement ou à la sauvegarde, avec lecture différée lorsque nécessaire.

```text
src/
  main.rs          point d'entrée du binaire
  lib.rs           modules et réexports de compatibilité
  desktop/         fenêtre winit, surface, boucle de trame, intégration egui
  ui/              menus, panneaux, modales, raccourcis, icônes
  application/     session d'édition, commandes, gestes, référence enregistrée,
                   coordination des documents et de l'autosauvegarde
  engine/          canevas GPU, calques, historique des mutations, pipelines,
                   lectures GPU et shaders
  drawing/         géométrie, outils CPU, couleurs, composition de référence,
                   données de document sans GPU
  storage/         AGD, PNG, fichiers de secours, profil et récents
```

Le contrôleur d'édition coordonne l'accès à l'historique depuis l'interface. Les piles et les snapshots appartiennent au moteur.

### Dépendances autorisées

```text
main        -> desktop
desktop     -> ui, application, engine, storage
ui          -> application, drawing
application -> drawing, engine, storage
engine      -> drawing
storage     -> drawing
drawing     -> bibliothèque standard et utilitaires CPU
```

- **`drawing`.** Algorithmes sur des coordonnées, octets et valeurs typées. Y placer la géométrie, les dabs, l'interpolation, la rastérisation, la composition CPU et la représentation de document partagée. Ces types sont indépendants d'egui, de winit, de wgpu et du système de fichiers.
- **`engine`.** Unique propriétaire des dimensions et de l'ordre des calques en édition, de leurs métadonnées et ressources GPU, de la sélection de pixels et de l'historique des mutations. Produit des vues de lecture pour la présentation, des résumés pour l'application et des pixels CPU sur demande. Les mutations passent par ses opérations, qui actualisent le cache de composition et l'historique dans la même transition.
- **`application`.** Route les intentions de l'interface et les gestes vers le moteur. Possède le document courant au sens de la session, son identité, son chemin, la référence d'état enregistré, les tâches d'autosauvegarde, le presse-papiers interne et les réglages d'outil. Expose des commandes et un état de lecture pour l'interface, sans types egui, winit ou wgpu. Les commandes restent des appels Rust locaux. Le contexte GPU utilisé par le moteur est injecté au démarrage.
- **`storage`.** Valide et convertit les données CPU, encode AGD et PNG, lit et écrit les fichiers, résout les chemins de données et gère les récents et sauvegardes de secours. Reçoit ses chemins par injection. Les textes de disposition et de raccourcis sont lus et écrits ici. Leur interprétation appartient à l'interface.
- **`ui`.** Dessine les composants à partir de l'état exposé. Produit les intentions d'édition et gère ses propres états visuels, comme le focus, la saisie, le glisser des panneaux et les textures egui. `theme.rs` centralise le thème " Atelier " (palette graphite, cartes arrondies, contrôles et police système), `tool_dock.rs` le Dock d'outils flottant en bas et `hud.rs` le HUD compact, le popover de performance et les toasts. `DockLayout` reste la référence pour la disposition des panneaux ; le Dock d'outils n'est pas une zone de `DockLayout`. `DockRenderer` émet les événements, puis l'interface les applique au modèle. La navigation de fichiers reçoit des entrées de répertoire fournies par l'adaptateur de stockage.
- **`desktop`.** Assemble l'éditeur et ses dépendances. Traduit les événements winit, écarte les gestes consommés par l'interface, transmet les commandes et planifie le prochain réveil. Possède l'instance et la surface wgpu, ainsi que l'intégration egui. Présente le canevas à partir d'un accès GPU en lecture fourni par le moteur. Transmet les demandes de listing et de préférence entre l'interface et le stockage.

Les modules de bibliothèque existants servent de façades pendant la migration. Par exemple, `canvas::Canvas` peut réexporter le type déplacé et `project::load_agd` peut déléguer au codec. Réduire la visibilité des champs du moteur une fois les appelants identifiés et migrés. Garder une façade pour tout chemin public encore requis.

## État et contrats internes

| État ou interface proposée | Propriétaire | Contrat |
| --- | --- | --- |
| Session du document | `application/session.rs` | Identité propre à chaque document ouvert ou créé, chemin facultatif, dernière révision enregistrée et opération en attente. Nouveau, Ouvrir, Récupérer et Enregistrer sous publient leur nouvel état après succès. |
| Révision du contenu et historique | `engine/history.rs` | Chaque état de contenu reçoit une identité dans la session. Undo/redo retrouve l'identité de l'état correspondant. Une nouvelle branche reçoit une identité distincte, même à longueur de pile identique. Une opération uniquement visuelle ou de sélection ne change pas la révision persistée. La génération du cache de composition reste distincte de cette révision. |
| Données de document et pixels | `drawing/document.rs`, utilisés par `engine` et `storage` | Une représentation CPU des champs persistés est partagée, avec dimensions, calques ordonnés, paramètres, pixels RGBA et masques. Le moteur effectue les transferts GPU et le codec adapte au format AGD. Les identifiants de calque utilisés pendant l'édition ne deviennent pas des champs du format. |
| Commandes et projections | `application` expose, `ui` consomme | Les commandes décrivent une intention, par exemple sélectionner un calque, renommer, débuter un geste, enregistrer ou annuler. Les projections exposent dimensions, éléments de calque, état d'historique et messages. Un libellé ou une icône d'historique se déduit d'un type d'opération dans `ui`. |
| Trame et lectures GPU | `desktop` cadence, `engine` fournit | Un accès de lecture expose le composite et le masque pour présentation. Une lecture de pixels se suit jusqu'au succès ou à l'erreur. Pour la loupe, les vignettes et l'autosauvegarde, associer la requête au document, à la cible et à la révision requise. Les résultats périmés sont écartés. |
| Préférences et chemins | `ui` interprète, `storage` écrit | Les états de layout et de raccourcis appartiennent à l'interface. `desktop` injecte des emplacements configurés au démarrage. Les tests fournissent des emplacements temporaires. Les chemins de projet choisis par l'utilisateur restent distincts des chemins de profil. |

## Parcours structurants

### Du geste au rendu

1. `desktop` collecte une position et ses modificateurs. L'interface indique les zones qu'elle utilise. La conversion entre pixels physiques, points egui et pixels du dessin a une convention explicite et des tests sur un même viewport.
2. `application` maintient l'état du geste et sollicite les algorithmes CPU. Le moteur soumet les lots de dabs, applique l'opération et enregistre une entrée d'historique au point de validation. Un tracé, une action de groupe ou une transformation validée produit l'unité d'annulation décrite dans les spécifications.
3. Le moteur invalide les ressources de composition concernées et expose la vue du composite. `desktop` présente canevas, sélection et interface dans l'ordre actuel. Pendant les déplacements de code, conserver l'ordre des soumissions, la cadence de polling et le chemin de rendu. Tout changement de cadence ou de cache est mesuré à part.

### De l'ouverture à l'enregistrement

1. Ouvrir sépare lecture et validation AGD, préparation des ressources GPU, puis remplacement de la session active. Un échec de l'une des étapes retourne un résultat à la commande et conserve le dessin ouvert.
2. Enregistrer fixe l'identité, la destination et la révision demandée. Le moteur fournit un instantané cohérent. Le stockage encode et remplace le fichier. L'application n'annonce le succès et n'ajuste le chemin qu'après confirmation de l'écriture. Une édition intervenue pendant l'opération demeure à enregistrer si elle est plus récente que l'instantané.
3. Pour l'autosauvegarde, `application` choisit l'échéance et `desktop` programme le réveil. Le moteur fournit les pixels au fil des lectures. Avant installation finale d'un fichier, contrôler que la demande est encore valable et sérialiser les remplacements pour une même destination. L'autosauvegarde ne valide ni le chemin ni la révision enregistrée manuellement. En reprise, une sauvegarde ancienne dont l'origine est ambiguë s'ouvre comme brouillon. [S11 et S12](specs.md#corrections-attendues)

## Décisions à confirmer pendant la migration

| Sujet | Décision restante |
| --- | --- |
| Compatibilité de la bibliothèque | Repérer les appelants au-delà des tests et du benchmark, puis décider quels chemins historiques doivent rester des réexports. |
| Fusion de calques | Fixer le comportement pour les cas dépendants de l'arrière-plan et le message présenté à l'utilisateur après tests sur GPU. |
| Sauvegarde Windows | Choisir le mécanisme de remplacement et de reprise, la clé de destination des sauvegardes de secours et le traitement des anciens fichiers partagés. |
| Performances | Établir une référence mesurée pour le tracé, la composition et l'autosauvegarde. Déterminer le besoin d'un travailleur d'encodage à partir de ces mesures. |

Les lots restent assez petits pour vérifier leurs effets. Le premier introduit une base stable et des tests isolés. Les suivants déplacent d'abord les frontières nécessaires à la sauvegarde, puis l'historique, le moteur et l'interface. [Ordre des lots](migration-architecture.md#ordre-de-migration)
