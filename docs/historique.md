# Historique du projet

Chronologie des travaux antérieurs à l'audit du 30 novembre 2026. Les notes destinées aux utilisateurs sont dans le [CHANGELOG](../CHANGELOG.md). L'architecture actuelle est décrite dans [architecture.md](architecture.md).

## Phases jusqu'au 26 novembre 2026

Bilan rédigé avec la version 2.0.1. Il décrit l'état de cette version. Les chemins `.autosave.agd`, les 25 états d'historique et le build hors ligne par `vendor/` ont été remplacés depuis.

- **Phase interface** : dock latéral en grille 1 colonne x n lignes (boutons icône uniquement, atlas procédural 8 x 6, infobulles, état actif) et HUD avec métriques de performance, bascule `F3`.
- **Phase composition** : 13 modes de fusion exposés (12 opérations W3C + `Addition` historique), format `.agd` v2 rétrocompatible v1 (signature `AGD1`) et écrêtage par l'alpha du calque inférieur direct.
- **Phase calques** : masques 8 bits éditables au pinceau/gomme, cumul avec l'écrêtage et historique d'annulation dédié.
- **Phase 3 (dessin)** : symétrie `None`/`Horizontal`/`Vertical`/`Quad`/`Radial2`/`Radial4`/`Radial8` via `S`, formes ligne/rectangle/ellipse avec contour ou remplissage, et raccourcis personnalisables (`shortcuts.txt`, modale `Ctrl + K`).
- **Phase 4 (persistance)** : autosave étalé `.autosave.agd` avec récupération au démarrage, panneau d'historique des 25 états avec saut d'état et libellés d'actions ; correction de l'élagage de la pile d'annulation.
- **Phase 0 (outillage)** : benchmark `examples/benchmark.rs` (`cargo run --release --example benchmark -j 1 -- --scenario ... --size ... --iterations ... --out ...`), 3 échauffements, médiane/p95/p99 et scénarios `flood`, `stroke`, `blend`, `composite`, `selection`, `loupe`, `agd`, `shape100`, `shape1000`, `invalid`.
- **Documentation et limites** : `README.md` et `LISEZMOI.txt` alignés sur ces fonctionnalités et sur les mêmes raccourcis, licence MIT seule, build hors ligne via `vendor/` et `-j 1`, absence de canevas tuilé et d'import/export OpenRaster.

## Passation du 27 novembre 2026

La passation de la branche `perf-fork` est conservée dans [archives/passation-2026-11-27.txt](archives/passation-2026-11-27.txt), dans sa révision du commit `9143cd6`. Ses informations encore valables sont reprises ici.

| Sujet de la passation | Référence actuelle |
| --- | --- |
| Environnement, Rust et mode hors ligne | [validation.md](validation.md) et [rust-toolchain.toml](../rust-toolchain.toml) |
| Commandes de validation et décompte des tests | [validation.md](validation.md#contrôles-à-consigner). Le décompte de 299 tests date de la passation. |
| Architecture des fenêtres ancrables | [src/ui/dock/layout.rs](../src/ui/dock/layout.rs), [src/ui/dock/renderer.rs](../src/ui/dock/renderer.rs) et [architecture.md](architecture.md) |
| Contrôles manuels | Recette de l'étape 4 dans [validation.md](validation.md#étape-4-en-fenêtre-windows-et-autosauvegarde) |
| Artefacts locaux | [livraison.md](livraison.md). Les binaires de `target/` ne servent plus de référence. |

La passation présentait `Tab` comme une bascule du HUD et indiquait Rust 1.85. Le code masque ou réaffiche l'interface avec `Tab` et bascule le HUD avec `F3`. La chaîne Rust requise est la 1.95.0.
