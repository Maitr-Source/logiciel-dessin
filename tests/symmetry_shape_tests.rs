//! Tests géométriques de la symétrie des formes, sans aucune dépendance GPU.
//!
//! La convention vérifiée est celle de `transform_point` : le masque d'index
//! `k` doit couvrir exactement l'image de la forme d'origine par cette
//! transformation. Les assertions de bord tolèrent 2 pixels afin de ne pas
//! dépendre du sur-échantillonnage 4x4.

use logiciel_dessin::brush::{DabInstance, SymmetryMode, transform_dab, transform_point};
use logiciel_dessin::shape::{
    LineCap, LineJoin, ShapeKind, ShapeMask, ShapeModifiers, ShapeSettings,
    constrain_shape_endpoints, rasterize_polyline, rasterize_polyline_rotated,
    rasterize_polyline_symmetry, rasterize_shape, rasterize_shape_rotated,
    rasterize_shape_symmetry,
};

const W: u32 = 400;
const H: u32 = 300;

fn filled_settings() -> ShapeSettings {
    ShapeSettings {
        filled: true,
        stroke_width: 2.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
    }
}

fn outline_settings(stroke_width: f32) -> ShapeSettings {
    ShapeSettings {
        filled: false,
        stroke_width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
    }
}

fn max_coverage_near(mask: &ShapeMask, point: [f32; 2], radius: i32) -> u8 {
    let cx = point[0].round() as i32;
    let cy = point[1].round() as i32;
    let mut best = 0;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let x = cx + dx;
            let y = cy + dy;
            if x >= 0 && y >= 0 {
                best = best.max(mask.coverage_at(x as u32, y as u32));
            }
        }
    }
    best
}

fn coverage_at_point(mask: &ShapeMask, point: [f32; 2]) -> u8 {
    if point[0] < 0.0 || point[1] < 0.0 {
        return 0;
    }
    mask.coverage_at(point[0].round() as u32, point[1].round() as u32)
}

#[track_caller]
fn assert_covered(
    mask: &ShapeMask,
    point: [f32; 2],
    mode: SymmetryMode,
    index: usize,
    label: &str,
) {
    let coverage = max_coverage_near(mask, point, 2);
    assert!(
        coverage > 0,
        "{label}: point transformé {point:?} non couvert pour {} index {index} (couverture max {coverage})",
        mode.name()
    );
}

#[track_caller]
fn assert_clear(mask: &ShapeMask, point: [f32; 2], mode: SymmetryMode, index: usize, label: &str) {
    let coverage = max_coverage_near(mask, point, 1);
    assert_eq!(
        coverage,
        0,
        "{label}: couverture parasite {coverage} en {point:?} pour {} index {index}",
        mode.name()
    );
}

#[test]
fn transform_point_reproduit_la_position_de_transform_dab() {
    let dab = DabInstance {
        position: [123.0, 77.0],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 0.5, 0.25, 1.0],
        angle: 0.35,
        brush_type: 0,
        tilt: [0.2, -0.1],
        erase: 0,
        _pad: [0; 3],
    };

    for mode in SymmetryMode::ALL {
        for index in 0..mode.count() {
            let expected = transform_point(dab.position, mode, index, W, H);
            let transformed = transform_dab(dab, mode, index, W, H);
            assert_eq!(
                transformed.position,
                expected,
                "{} index {index}: transform_dab doit utiliser transform_point",
                mode.name()
            );
        }
    }

    assert_eq!(
        transform_point([42.0, 17.0], SymmetryMode::None, 3, W, H),
        [42.0, 17.0]
    );
    assert_eq!(
        transform_point([42.0, 17.0], SymmetryMode::Radial8, 0, W, H),
        [42.0, 17.0]
    );
    assert_eq!(
        transform_point([42.0, 17.0], SymmetryMode::Horizontal, 1, W, H),
        [42.0, H as f32 - 17.0]
    );
    assert_eq!(
        transform_point([42.0, 17.0], SymmetryMode::Vertical, 1, W, H),
        [W as f32 - 42.0, 17.0]
    );
    assert_eq!(
        transform_point([42.0, 17.0], SymmetryMode::Quad, 3, W, H),
        [W as f32 - 42.0, H as f32 - 17.0]
    );
}

#[test]
fn rectangles_et_ellipses_decallees_suivent_tous_les_modes() {
    let rectangle_start = [120.0, 90.0];
    let rectangle_end = [270.0, 170.0];
    let rectangle_probe = [150.0, 120.0];
    let rectangle_center = [195.0, 130.0];

    let ellipse_start = [110.0, 80.0];
    let ellipse_end = [260.0, 180.0];
    let ellipse_probe = [160.0, 115.0];
    let ellipse_center = [185.0, 130.0];

    let settings = filled_settings();

    for mode in SymmetryMode::ALL {
        for (kind, start, end, probe, center) in [
            (
                ShapeKind::Rectangle,
                rectangle_start,
                rectangle_end,
                rectangle_probe,
                rectangle_center,
            ),
            (
                ShapeKind::Ellipse,
                ellipse_start,
                ellipse_end,
                ellipse_probe,
                ellipse_center,
            ),
        ] {
            let masks = rasterize_shape_symmetry(kind, start, end, W, H, settings, mode);
            assert_eq!(
                masks.len(),
                mode.count(),
                "{}: nombre de masques inattendu",
                mode.name()
            );

            assert!(
                coverage_at_point(&masks[0], center) > 0,
                "{}: le centre de la forme d'origine ({center:?}) doit être couvert",
                mode.name()
            );

            for (index, mask) in masks.iter().enumerate() {
                let transformed = transform_point(probe, mode, index, W, H);
                assert_covered(mask, transformed, mode, index, "forme décalée");
            }
        }
    }
}

#[test]
fn radial4_rectangle_large_ne_produit_pas_de_barres_parasites() {
    // Rectangle large et fin, très décalé du centre de la toile (400 x 400).
    let canvas_w = 400;
    let canvas_h = 400;
    let start = [110.0, 190.0];
    let end = [290.0, 210.0];
    let probe = [150.0, 200.0];
    let settings = filled_settings();

    let masks = rasterize_shape_symmetry(
        ShapeKind::Rectangle,
        start,
        end,
        canvas_w,
        canvas_h,
        settings,
        SymmetryMode::Radial4,
    );
    assert_eq!(masks.len(), 4);

    for (index, mask) in masks.iter().enumerate() {
        let transformed = transform_point(probe, SymmetryMode::Radial4, index, canvas_w, canvas_h);
        assert_covered(
            mask,
            transformed,
            SymmetryMode::Radial4,
            index,
            "rectangle large",
        );
    }

    // Ce point est sous la forme d'origine, mais hors des copies à 90/180/270
    // degrés : il doit rester totalement vierge dans les quatre masques.
    for (index, mask) in masks.iter().enumerate() {
        assert_clear(
            mask,
            [150.0, 260.0],
            SymmetryMode::Radial4,
            index,
            "barre horizontale parasite",
        );
    }
}

#[test]
fn rectangle_plein_et_contour() {
    let start = [120.0, 100.0];
    let end = [280.0, 180.0];

    let filled = filled_settings();
    let masks = rasterize_shape_symmetry(
        ShapeKind::Rectangle,
        start,
        end,
        W,
        H,
        filled,
        SymmetryMode::Radial4,
    );
    assert!(coverage_at_point(&masks[0], [200.0, 140.0]) > 0);
    for (index, mask) in masks.iter().enumerate() {
        let probe = transform_point([200.0, 140.0], SymmetryMode::Radial4, index, W, H);
        assert_covered(mask, probe, SymmetryMode::Radial4, index, "rectangle plein");
    }

    let outline = outline_settings(6.0);
    for mode in SymmetryMode::ALL {
        let masks = rasterize_shape_symmetry(ShapeKind::Rectangle, start, end, W, H, outline, mode);
        assert_eq!(masks.len(), mode.count());
        for (index, mask) in masks.iter().enumerate() {
            // Milieu du bord supérieur : plein dans le trait, vide au centre.
            let edge = transform_point([200.0, 100.0], mode, index, W, H);
            assert_covered(mask, edge, mode, index, "contour de rectangle");
        }
        assert_eq!(
            coverage_at_point(&masks[0], [200.0, 140.0]),
            0,
            "{}: le contour ne doit pas remplir l'intérieur",
            mode.name()
        );
    }
}

#[test]
fn ellipse_pleine_et_contour() {
    let start = [110.0, 80.0];
    let end = [260.0, 180.0];

    let filled = filled_settings();
    for mode in SymmetryMode::ALL {
        let masks = rasterize_shape_symmetry(ShapeKind::Ellipse, start, end, W, H, filled, mode);
        assert_eq!(masks.len(), mode.count());
        for (index, mask) in masks.iter().enumerate() {
            let probe = transform_point([160.0, 115.0], mode, index, W, H);
            assert_covered(mask, probe, mode, index, "ellipse pleine");
        }
    }

    let outline = outline_settings(6.0);
    for mode in SymmetryMode::ALL {
        let masks = rasterize_shape_symmetry(ShapeKind::Ellipse, start, end, W, H, outline, mode);
        for (index, mask) in masks.iter().enumerate() {
            // Point le plus haut de l'ellipse : situé dans la bande du trait.
            let edge = transform_point([185.0, 80.0], mode, index, W, H);
            assert_covered(mask, edge, mode, index, "contour d'ellipse");
        }
    }
}

#[test]
fn modificateur_maj_forme_uniforme() {
    let (start, end) = constrain_shape_endpoints(
        [120.0, 90.0],
        [280.0, 150.0],
        ShapeModifiers::new(true, false),
    );
    assert!((end[0] - start[0]).abs() == (end[1] - start[1]).abs());
    let center = [(start[0] + end[0]) * 0.5, (start[1] + end[1]) * 0.5];

    let settings = filled_settings();
    for mode in SymmetryMode::ALL {
        let masks =
            rasterize_shape_symmetry(ShapeKind::Rectangle, start, end, W, H, settings, mode);
        assert!(
            coverage_at_point(&masks[0], center) > 0,
            "{}: centre du carré non couvert",
            mode.name()
        );
        for (index, mask) in masks.iter().enumerate() {
            let probe = transform_point(center, mode, index, W, H);
            assert_covered(mask, probe, mode, index, "carré Maj");
        }
    }
}

#[test]
fn modificateur_alt_forme_centree() {
    let (start, end) = constrain_shape_endpoints(
        [170.0, 120.0],
        [230.0, 170.0],
        ShapeModifiers::new(false, true),
    );
    assert_eq!(start, [110.0, 70.0]);
    assert_eq!(end, [230.0, 170.0]);
    // Avec Alt, le point de départ utilisateur est le centre de la forme.
    let center = [170.0, 120.0];

    let settings = filled_settings();
    for mode in SymmetryMode::ALL {
        let masks =
            rasterize_shape_symmetry(ShapeKind::Rectangle, start, end, W, H, settings, mode);
        assert!(
            coverage_at_point(&masks[0], center) > 0,
            "{}: centre Alt non couvert",
            mode.name()
        );
        for (index, mask) in masks.iter().enumerate() {
            let probe = transform_point(center, mode, index, W, H);
            assert_covered(mask, probe, mode, index, "rectangle Alt");
        }
    }
}

#[test]
fn polyligne_suit_tous_les_modes() {
    let points = [
        [120.0, 120.0],
        [220.0, 120.0],
        [220.0, 200.0],
        [300.0, 200.0],
    ];
    let settings = ShapeSettings {
        filled: false,
        stroke_width: 8.0,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
    };

    for mode in SymmetryMode::ALL {
        let masks = rasterize_polyline_symmetry(&points, W, H, settings, mode);
        assert_eq!(
            masks.len(),
            mode.count(),
            "{}: nombre de masques de polyligne inattendu",
            mode.name()
        );
        for (index, mask) in masks.iter().enumerate() {
            for vertex in points {
                let transformed = transform_point(vertex, mode, index, W, H);
                assert_covered(mask, transformed, mode, index, "polyligne");
            }
        }
    }
}

#[test]
fn rotation_nulle_conserve_le_masque_historique() {
    let rectangle_start = [117.3, 91.7];
    let rectangle_end = [263.9, 174.2];
    let ellipse_start = [105.5, 76.25];
    let ellipse_end = [258.75, 182.5];
    let points = [[120.0, 121.0], [219.5, 120.25], [221.0, 199.0]];

    for settings in [
        filled_settings(),
        outline_settings(5.0),
        outline_settings(0.5),
    ] {
        for (kind, start, end) in [
            (ShapeKind::Rectangle, rectangle_start, rectangle_end),
            (ShapeKind::Ellipse, ellipse_start, ellipse_end),
            (ShapeKind::Line, [120.0, 120.0], [280.0, 200.0]),
        ] {
            let old = rasterize_shape(kind, start, end, W, H, settings);
            let new = rasterize_shape_rotated(kind, start, end, W, H, settings, 0.0);
            assert_eq!(
                new, old,
                "rotation 0 doit reproduire exactement l'ancien masque ({kind:?})"
            );
        }

        let old = rasterize_polyline(&points, W, H, settings);
        let new = rasterize_polyline_rotated(&points, W, H, settings, 0.0);
        assert_eq!(
            new, old,
            "rotation 0 doit reproduire exactement l'ancien masque de polyligne"
        );
    }
}

#[test]
fn mode_none_renvoie_un_seul_masque_identique() {
    let settings = filled_settings();
    let start = [120.0, 100.0];
    let end = [280.0, 180.0];

    let masks = rasterize_shape_symmetry(
        ShapeKind::Ellipse,
        start,
        end,
        W,
        H,
        settings,
        SymmetryMode::None,
    );
    assert_eq!(masks.len(), 1);
    assert_eq!(
        masks[0],
        rasterize_shape(ShapeKind::Ellipse, start, end, W, H, settings)
    );

    let points = [[120.0, 120.0], [200.0, 180.0], [280.0, 140.0]];
    let masks = rasterize_polyline_symmetry(&points, W, H, settings, SymmetryMode::None);
    assert_eq!(masks.len(), 1);
    assert_eq!(masks[0], rasterize_polyline(&points, W, H, settings));
}
