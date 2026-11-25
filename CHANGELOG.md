# Changelog

## 2026-11-25

### Corrigé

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
