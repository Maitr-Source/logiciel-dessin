//! PHASE 3 : symétrie de tracé, masques de formes et raccourcis.

use logiciel_dessin::brush::{
    BrushType, DabInstance, SymmetryMode, expand_symmetry, transform_dab,
};
use logiciel_dessin::shape::{
    LineCap, LineJoin, ShapeKind, ShapeModifiers, ShapeSettings, constrain_shape_endpoints,
    dabs_from_mask, rasterize_polyline, rasterize_shape,
};
use logiciel_dessin::shortcuts::{Shortcut, ShortcutAction, ShortcutKey, ShortcutTable};

fn dab(x: f32, y: f32, angle: f32, tilt: [f32; 2]) -> DabInstance {
    DabInstance {
        position: [x, y],
        radius: 4.0,
        hardness: 1.0,
        color: [1.0, 0.0, 0.0, 1.0],
        angle,
        brush_type: BrushType::Standard as u32,
        tilt,
        erase: 0,
        _pad: [0; 3],
    }
}

#[test]
fn symmetry_center_is_invariant_for_every_mode() {
    for mode in SymmetryMode::ALL {
        for index in 0..mode.count() {
            let result = transform_dab(dab(50.0, 100.0, 0.3, [0.2, -0.1]), mode, index, 100, 200);
            assert!(
                (result.position[0] - 50.0).abs() < 1e-4,
                "{mode:?} index {index} x"
            );
            assert!(
                (result.position[1] - 100.0).abs() < 1e-4,
                "{mode:?} index {index} y"
            );
        }
    }
}

#[test]
fn symmetry_axis_mirrors_position_angle_and_tilt() {
    let horizontal = transform_dab(
        dab(10.0, 20.0, 0.5, [0.2, -0.3]),
        SymmetryMode::Horizontal,
        1,
        100,
        200,
    );
    assert_eq!(horizontal.position, [10.0, 180.0]);
    assert!((horizontal.angle + 0.5).abs() < 1e-6);
    assert_eq!(horizontal.tilt, [0.2, 0.3]);

    let vertical = transform_dab(
        dab(10.0, 20.0, 0.5, [0.2, -0.3]),
        SymmetryMode::Vertical,
        1,
        100,
        200,
    );
    assert_eq!(vertical.position, [90.0, 20.0]);
    assert!((vertical.angle - (std::f32::consts::PI - 0.5)).abs() < 1e-6);
    assert_eq!(vertical.tilt, [-0.2, -0.3]);
}

#[test]
fn symmetry_quad_and_radial8_cover_all_expected_variants() {
    let quad = expand_symmetry(
        &[dab(10.0, 20.0, 0.0, [0.0, 0.0])],
        SymmetryMode::Quad,
        100,
        200,
    );
    assert_eq!(quad.len(), 4);
    let positions: Vec<[f32; 2]> = quad.iter().map(|d| d.position).collect();
    assert!(positions.contains(&[10.0, 20.0]));
    assert!(positions.contains(&[90.0, 20.0]));
    assert!(positions.contains(&[10.0, 180.0]));
    assert!(positions.contains(&[90.0, 180.0]));

    let source = dab(80.0, 100.0, 0.0, [1.0, 0.0]);
    let radial = expand_symmetry(&[source], SymmetryMode::Radial8, 100, 200);
    assert_eq!(radial.len(), 8);
    assert_eq!(radial[0].position, [80.0, 100.0]);
    assert!((radial[2].position[0] - 50.0).abs() < 1e-4);
    assert!((radial[2].position[1] - 70.0).abs() < 1e-4);
    assert!((radial[4].position[0] - 20.0).abs() < 1e-4);
    assert!((radial[4].position[1] - 100.0).abs() < 1e-4);
    assert!((radial[1].angle - (-std::f32::consts::FRAC_PI_4)).abs() < 1e-4);
    let unique: std::collections::HashSet<[u32; 2]> = radial
        .iter()
        .map(|d| [d.position[0].round() as u32, d.position[1].round() as u32])
        .collect();
    assert!(unique.len() >= 4);
}

#[test]
fn shape_masks_handle_fill_outline_and_degenerate_cases() {
    let filled = ShapeSettings {
        filled: true,
        ..ShapeSettings::default()
    };
    let mask = rasterize_shape(
        ShapeKind::Rectangle,
        [10.0, 10.0],
        [30.0, 30.0],
        64,
        64,
        filled,
    );
    assert_eq!(mask.coverage_at(20, 20), 255);
    assert_eq!(mask.coverage_at(0, 0), 0);
    assert_eq!(mask.coverage_at(63, 63), 0);

    let degenerate = rasterize_shape(
        ShapeKind::Ellipse,
        [20.0, 20.0],
        [20.0, 40.0],
        64,
        64,
        filled,
    );
    assert!(degenerate.coverage.iter().all(|v| *v == 0));

    let dot = rasterize_shape(
        ShapeKind::Line,
        [20.0, 20.0],
        [20.0, 20.0],
        64,
        64,
        ShapeSettings {
            filled: false,
            ..ShapeSettings::default()
        },
    );
    assert!(dot.coverage_at(20, 20) > 0);

    let clipped = rasterize_shape(
        ShapeKind::Rectangle,
        [-30.0, -30.0],
        [5.0, 5.0],
        64,
        64,
        filled,
    );
    assert_eq!(clipped.x, 0);
    assert_eq!(clipped.y, 0);
    assert!(clipped.width <= 8 && clipped.height <= 8);
    assert!(clipped.coverage_at(0, 0) > 0);

    let outside = rasterize_shape(
        ShapeKind::Line,
        [1000.0, 1000.0],
        [2000.0, 2000.0],
        64,
        64,
        ShapeSettings::default(),
    );
    assert!(outside.is_empty());
}

#[test]
fn shape_modifiers_constrain_uniform_and_center_scaling() {
    let start = [10.0, 10.0];
    let end = [30.0, 20.0];

    let (a, b) = constrain_shape_endpoints(start, end, ShapeModifiers::default());
    assert_eq!((a, b), (start, end));

    let (a, b) = constrain_shape_endpoints(start, end, ShapeModifiers::new(true, false));
    assert_eq!(a, start);
    assert_eq!(b, [30.0, 30.0]);

    let (a, b) = constrain_shape_endpoints(start, end, ShapeModifiers::new(false, true));
    assert_eq!(a, [-10.0, 0.0]);
    assert_eq!(b, end);
    assert_eq!((a[0] + b[0]) * 0.5, start[0]);
    assert_eq!((a[1] + b[1]) * 0.5, start[1]);

    let (a, b) = constrain_shape_endpoints(start, end, ShapeModifiers::new(true, true));
    assert_eq!(a, [-10.0, -10.0]);
    assert_eq!(b, [30.0, 30.0]);
    assert_eq!((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
}

#[test]
fn shape_modifiers_keep_zero_deltas_and_reject_non_finite() {
    let start = [10.0, 10.0];
    let horizontal = [40.0, 10.0];
    let (a, b) = constrain_shape_endpoints(start, horizontal, ShapeModifiers::new(true, false));
    assert_eq!(a, start);
    assert_eq!(b, [40.0, 40.0]);

    let bad = [f32::NAN, 20.0];
    let (a, b) = constrain_shape_endpoints(start, bad, ShapeModifiers::new(true, true));
    assert_eq!(a, start);
    assert!(b[0].is_nan());
    assert_eq!(b[1], 20.0);
}

#[test]
fn shape_mask_converts_to_dabs_with_coverage_alpha() {
    let mask = rasterize_shape(
        ShapeKind::Rectangle,
        [10.0, 10.0],
        [12.0, 12.0],
        32,
        32,
        ShapeSettings {
            filled: true,
            stroke_width: 2.0,
            ..ShapeSettings::default()
        },
    );
    let dabs = dabs_from_mask(&mask, [0.2, 0.4, 0.6, 0.5]);
    assert!(!dabs.is_empty());
    assert!(dabs.iter().all(|d| d.color[3] > 0.0 && d.color[3] <= 0.5));
    assert!(
        dabs.iter()
            .all(|d| d.brush_type == BrushType::Standard as u32)
    );
}

#[test]
fn large_rectangle_outline_dabs_cover_every_covered_pixel() {
    // Un coté de plus de 477 px dépassait l'ancienne borne de tilt (512) :
    // le dab étiré s'arrêtait avant le coin et laissait un vide visible.
    let settings = ShapeSettings {
        filled: false,
        stroke_width: 4.0,
        ..ShapeSettings::default()
    };
    let mask = rasterize_shape(
        ShapeKind::Rectangle,
        [12.0, 12.0],
        [620.0, 420.0],
        800,
        600,
        settings,
    );
    let dabs = dabs_from_mask(&mask, [0.1, 0.2, 0.3, 1.0]);

    let covers = |x: f32, y: f32| {
        dabs.iter().any(|d| {
            let half_x = d.radius * (1.0 + d.tilt[0].abs() * 0.75);
            let half_y = d.radius * (1.0 + d.tilt[1].abs() * 0.75);
            if half_x <= 0.0 || half_y <= 0.0 {
                return false;
            }
            let nx = (x - d.position[0]) / half_x;
            let ny = (y - d.position[1]) / half_y;
            nx * nx + ny * ny <= 1.0 + 1e-4
        })
    };

    let mut checked = 0usize;
    for row in 0..mask.height {
        for col in 0..mask.width {
            if mask.coverage[(row * mask.width + col) as usize] == 0 {
                continue;
            }
            let x = mask.x as f32 + col as f32 + 0.5;
            let y = mask.y as f32 + row as f32 + 0.5;
            assert!(
                covers(x, y),
                "trou à ({x:.1}, {y:.1}) sur un rectangle de {} x {} px",
                mask.width,
                mask.height
            );
            checked += 1;
        }
    }
    assert!(checked > 4000, "masque de rectangle inattendument vide");
}

#[test]
fn line_caps_change_extremity_coverage() {
    let segment = [[20.0, 20.0], [60.0, 20.0]];
    let mask = |cap| {
        rasterize_polyline(
            &segment,
            80,
            80,
            ShapeSettings {
                stroke_width: 8.0,
                line_cap: cap,
                ..ShapeSettings::default()
            },
        )
    };

    let butt = mask(LineCap::Butt);
    assert_eq!(butt.coverage_at(17, 20), 0);
    assert!(butt.coverage_at(21, 20) > 0);
    assert_eq!(butt.coverage_at(63, 20), 0);

    let round = mask(LineCap::Round);
    assert!(round.coverage_at(18, 20) > 0);
    assert_eq!(round.coverage_at(15, 20), 0);

    let square = mask(LineCap::Square);
    assert!(square.coverage_at(18, 20) > 0);
    assert_eq!(square.coverage_at(15, 20), 0);
}

#[test]
fn line_joins_fill_only_their_own_wedge() {
    let points = [[20.0, 50.0], [50.0, 50.0], [50.0, 20.0]];
    let mask = |join| {
        rasterize_polyline(
            &points,
            80,
            80,
            ShapeSettings {
                stroke_width: 8.0,
                line_join: join,
                ..ShapeSettings::default()
            },
        )
    };

    // Onglet : l'intersection des bords extérieurs couvre le coin (53, 53).
    assert!(mask(LineJoin::Miter).coverage_at(53, 53) > 0);
    // Biseau : la même zone reste vide.
    assert_eq!(mask(LineJoin::Bevel).coverage_at(53, 53), 0);
    // Rond : le disque centré sur le sommet couvre (52, 52).
    assert!(mask(LineJoin::Round).coverage_at(52, 52) > 0);
}

#[test]
fn single_segment_shape_and_polyline_agree_with_default_styles() {
    let settings = ShapeSettings {
        stroke_width: 6.0,
        ..ShapeSettings::default()
    };
    let a = rasterize_shape(
        ShapeKind::Line,
        [10.0, 10.0],
        [40.0, 30.0],
        64,
        64,
        settings,
    );
    let b = rasterize_polyline(&[[10.0, 10.0], [40.0, 30.0]], 64, 64, settings);
    assert_eq!(a, b);
}

#[test]
fn shortcut_defaults_round_trip_and_detect_conflicts() {
    let table = ShortcutTable::default();
    assert_eq!(
        table.shortcut(ShortcutAction::Save).unwrap().serialize(),
        "Ctrl+S"
    );
    assert_eq!(
        table
            .shortcut(ShortcutAction::ExportPng)
            .unwrap()
            .serialize(),
        "Ctrl+Shift+S"
    );
    assert_eq!(
        table.shortcut(ShortcutAction::Brush).unwrap().serialize(),
        "B"
    );
    assert_eq!(table.bindings().count(), ShortcutAction::ALL.len());

    let serialized = table.serialize();
    assert_eq!(ShortcutTable::parse(&serialized).unwrap(), table);
    assert!(serialized.lines().any(|line| line == "Save=Ctrl+S"));

    assert_eq!(
        Shortcut::parse("Ctrl+Shift+Z"),
        Some(Shortcut::new(
            ShortcutKey::from_name("Z"),
            true,
            true,
            false
        ))
    );
    assert!(Shortcut::parse("Ctrl++").is_none());
    assert!(Shortcut::parse("NotAKey").is_none());

    let mut edited = table.clone();
    assert_eq!(
        edited.set(ShortcutAction::Line, Shortcut::plain("B")),
        Err(ShortcutAction::Brush)
    );
    assert!(
        edited
            .set(ShortcutAction::Line, Shortcut::plain("K"))
            .is_ok()
    );
    assert_eq!(
        edited.shortcut(ShortcutAction::Line).unwrap().serialize(),
        "K"
    );
    assert!(
        edited.conflict_with(ShortcutAction::Ellipse, &Shortcut::plain("K"))
            == Some(ShortcutAction::Line)
    );
    assert!(Shortcut::plain("Tab").is_reserved());
}
