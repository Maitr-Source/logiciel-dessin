# Consignes pour Atelier Dessin Rust

## S'orienter

- Lire [docs/specs.md](docs/specs.md) pour les comportements et formats, [docs/architecture.md](docs/architecture.md) pour les responsabilités, [docs/validation.md](docs/validation.md) pour les contrôles et leurs relevés, et [PLAN.md](PLAN.md) pour les corrections suivies.
- Avant une modification, inspecter l'état Git et les appels concernés. Préserver les changements présents et respecter le périmètre autorisé par la tâche. Ne pas committer ni pousser sans demande explicite.
- Rust 1.95.0 est fixé par [rust-toolchain.toml](rust-toolchain.toml), pour la cible `x86_64-pc-windows-msvc` avec MSVC x64 et le SDK Windows.

## Points d'entrée

| Parcours | Fichiers et suites |
| --- | --- |
| Démarrage et fenêtre | `src/main.rs` appelle `src/desktop/`, qui gère winit, la surface wgpu, egui, la trame (`frame.rs`) et le routage des entrées (`input.rs`). |
| Application | `DrawingApp` reste défini dans `src/app.rs`. Ce fichier inclut par `#[path]` les sous-modules `src/application/{session,autosave,commands,view}.rs` et `src/ui/{menus,panels,dialogs,canvas_overlay}.rs`, qui accèdent donc à ses champs privés. |
| Interface | `src/ui/theme.rs` porte le thème " Atelier " (palette graphite inspirée de macOS, cartes arrondies, contrôles, police système). `src/ui/dock/` regroupe le modèle `DockLayout` (`layout.rs`) et le rendu `DockRenderer` (`renderer.rs`). `src/ui/tool_dock.rs` (Dock d'outils flottant en bas, `egui::Area`, loupe au survol et infobulles) et `src/ui/hud.rs` (HUD compact, popover de performance, toasts) sont inclus par `#[path]` dans `src/app.rs`, comme `src/ui/menus.rs`, `src/ui/panels.rs`, `src/ui/dialogs.rs` et `src/ui/canvas_overlay.rs`. `src/ui/history.rs` et `src/ui/color_picker.rs` complètent l'interface. `src/shortcuts.rs`, `src/file_browser.rs` et `src/icons.rs` sont encore à la racine. Suites `ui_integration_tests`, `ui_interaction_tests`, `ui_layout_tests` et `canvas_ui_tests`. |
| Dessin et historique | `src/engine/` possède `Canvas`, les calques, l'historique, la composition, les lectures GPU et les shaders de `src/engine/shaders/`. `src/drawing/` contient la géométrie et les algorithmes CPU. Suites `layer_undo_tests`, `merge_fidelity_tests`, `symmetry_shape_tests` et `selection_transform_tests`. |
| Sauvegarde et récupération | `src/application/session.rs`, `src/application/autosave.rs` et `src/storage/` (codec AGD, fichiers, remplacement, récents et chemins de profil). Les données AGD sont dans `src/drawing/document.rs`. Suites `phase4_tests` et `project_agd_tests`. |
| Compatibilité | [src/lib.rs](src/lib.rs) réexporte les chemins historiques (`canvas`, `project`, `color`, `ui_layout`, `brush`...) pour les tests et le benchmark. Le code de la bibliothèque importe les chemins réels. |

## Invariants

- Garder les lectures AGD v1/v2, l'écriture v2, les identifiants des modes de fusion et la compatibilité du layout v1/v2. Un changement de format demande une décision explicite. Les formats gardent leur propre numérotation, indépendante de la version de l'application.
- Appliquer les mutations de calques par le moteur. Coupler les changements de structure à l'invalidation du cache de composition. Une action de groupe crée une seule entrée d'historique. Une nouvelle branche d'édition invalide le rétablissement précédent.
- Séparer l'identité de document, la révision persistée et les préférences de vue. Confirmer la réussite de l'écriture avant de modifier le chemin ou la référence enregistrée. Associer les lectures différées et l'autosauvegarde au document et à la révision demandée.
- Garder la logique de `src/drawing/` indépendante de wgpu, winit et egui. Respecter les conventions de coordonnées, d'alpha et d'ordre des passes.
- Écrire en UTF-8 avec l'ASCII et les accents français admis par [tests/text_sanity_tests.rs](tests/text_sanity_tests.rs), sans emoji ni glyphe décoratif, y compris dans les commentaires et la documentation.

## Vérifier une modification

- Utiliser `cargo check --locked` pour les vérifications courantes et lancer les commandes Cargo l'une après l'autre. Le [réglage Cargo du dépôt](.cargo/config.toml) limite la compilation à deux tâches et réduit les symboles de débogage. Sur un poste à court de RAM, passer `-j 1` à Cargo ou définir `CARGO_BUILD_JOBS=1` pour le script de tests.
- Utiliser [scripts/test-windows.ps1](scripts/test-windows.ps1) pour exécuter les tests avec un résumé court. Choisir `-Mode Cpu`, `-Mode Gpu` ou `-Mode All`. Ajouter `-Suite phase4_tests` pour cibler une suite ou `-Filter <nom>` pour cibler un scénario. Les modes GPU retournent une erreur si aucun test n'a signalé d'adaptateur. Lire le journal de `target/validation/` seulement si le résumé ne suffit pas.
- La base attendue, reprise par la [CI Windows](.github/workflows/rust.yml), est `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` et `cargo build --locked --release`. Pour un changement de pixels ou de shaders, vérifier l'exécution effective des scénarios GPU.
- Pour la recette en fenêtre, attendre la fin de `cargo build --locked --release`, puis lancer le binaire sur un profil jetable selon la [procédure de validation](docs/validation.md#fenêtre-windows-sur-un-profil-jetable). Vérifier dans la fenêtre un changement qui affecte les entrées, l'ancrage, les raccourcis ou la présentation. Le [guide de validation](docs/validation.md#mémoire-de-compilation) explique le diagnostic des compilations en arrière-plan et le nettoyage ciblé.
- Les tests créent un profil temporaire avec `DrawingApp::new_with_profile`. Ne jamais faire écrire un test dans le profil habituel.
- Utiliser [scripts/check-windows.ps1](scripts/check-windows.ps1) pour diagnostiquer les prérequis Rust, MSVC et SDK.
- Relire le diff, puis consigner les commandes exécutées, leurs résultats et les contrôles restants dans [docs/validation.md](docs/validation.md). Pour un résultat GPU ou de performance, indiquer backend, adaptateur et scénario.

## Version et notes de livraison

- La version applicative est celle de `Cargo.toml`. Un changement de version met aussi à jour l'entrée `logiciel-dessin` de `Cargo.lock`.
- Ajouter les changements visibles pour l'utilisateur dans la rubrique `Non publié` de [CHANGELOG.md](CHANGELOG.md). La procédure de livraison, le lien entre tag, SHA et binaire de la CI, la ressource d'icône et les chemins de données sont décrits dans [docs/livraison.md](docs/livraison.md).
