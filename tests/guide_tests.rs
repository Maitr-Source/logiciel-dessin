//! Verification des guides de symetrie et de l'aimantation a la grille.

use logiciel_dessin::app::snap_to_grid;
use logiciel_dessin::brush::SymmetryMode;

#[test]
fn snap_to_grid_uses_nearest_multiple() {
    // A mi-chemin, `round` s'eloigne de zero : 4 devient 8, pas 0.
    assert_eq!(snap_to_grid([4.0, 11.0], 8), [8.0, 8.0]);
    assert_eq!(snap_to_grid([5.0, 13.0], 8), [8.0, 16.0]);
    assert_eq!(snap_to_grid([3.5, -3.5], 8), [0.0, 0.0]);
    assert_eq!(snap_to_grid([4.2, 9.7], 0), [4.2, 9.7]);
}

#[test]
fn symmetry_guides_match_mirror_axes() {
    assert!(SymmetryMode::None.guide_segments(512, 512).is_empty());
    assert_eq!(
        SymmetryMode::Horizontal.guide_segments(512, 256),
        vec![([0.0, 128.0], [512.0, 128.0])]
    );
    assert_eq!(
        SymmetryMode::Vertical.guide_segments(512, 256),
        vec![([256.0, 0.0], [256.0, 256.0])]
    );
    assert_eq!(SymmetryMode::Quad.guide_segments(512, 256).len(), 2);
    assert_eq!(SymmetryMode::Radial2.guide_segments(512, 256).len(), 1);
    assert_eq!(SymmetryMode::Radial4.guide_segments(512, 256).len(), 2);
    assert_eq!(SymmetryMode::Radial8.guide_segments(512, 256).len(), 4);
}
