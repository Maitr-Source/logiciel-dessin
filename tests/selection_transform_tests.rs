//! Integration and Unit Tests for Selection and Transformation Systems
//! Covers Rectangle & Lasso selection rasterization, Boolean operations, Bounds, Inversion, and Transform Gizmo Math
//! Command: cargo test --test selection_transform_tests

#![allow(dead_code, unused_imports)]

use logiciel_dessin::{app, brush, canvas, color, layer, logo, project, selection, transform};

mod common;

use canvas::Canvas;
use selection::*;
use transform::*;

#[test]
fn test_rasterize_rectangle_replace_mode() {
    let w = 100;
    let h = 100;
    let mut mask = vec![0u8; w * h];

    let has_sel = rasterize_rectangle(
        w as u32,
        h as u32,
        [10.0, 10.0, 20.0, 20.0],
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(has_sel);

    // Pixel (15, 15) must be 255
    assert_eq!(mask[15 * w + 15], 255);
    // Pixel (5, 5) must be 0
    assert_eq!(mask[5 * w + 5], 0);
    // Pixel (50, 50) must be 0
    assert_eq!(mask[50 * w + 50], 0);

    let bounds = compute_selection_bounds(&mask, w as u32, h as u32);
    assert_eq!(bounds, Some([10, 10, 20, 20]));
}

#[test]
fn test_rasterize_rectangle_boolean_modes() {
    let w = 100;
    let h = 100;
    let mut mask = vec![0u8; w * h];

    // 1. Initial rect: [10, 10, 20, 20] -> covers x in [10..30], y in [10..30]
    rasterize_rectangle(
        w as u32,
        h as u32,
        [10.0, 10.0, 20.0, 20.0],
        SelectionMode::Replace,
        &mut mask,
    );

    // 2. Add rect: [20, 10, 20, 20] -> covers x in [20..40], y in [10..30]
    rasterize_rectangle(
        w as u32,
        h as u32,
        [20.0, 10.0, 20.0, 20.0],
        SelectionMode::Add,
        &mut mask,
    );

    let bounds = compute_selection_bounds(&mask, w as u32, h as u32);
    assert_eq!(bounds, Some([10, 10, 30, 20]));
    assert_eq!(mask[15 * w + 15], 255);
    assert_eq!(mask[15 * w + 35], 255);

    // 3. Subtract rect: [10, 10, 10, 20] -> removes x in [10..20]
    rasterize_rectangle(
        w as u32,
        h as u32,
        [10.0, 10.0, 10.0, 20.0],
        SelectionMode::Subtract,
        &mut mask,
    );
    let bounds_after = compute_selection_bounds(&mask, w as u32, h as u32);
    assert_eq!(bounds_after, Some([20, 10, 20, 20]));
    assert_eq!(mask[15 * w + 15], 0);
    assert_eq!(mask[15 * w + 25], 255);
}

#[test]
fn test_rasterize_lasso_triangle() {
    let w = 100;
    let h = 100;
    let mut mask = vec![0u8; w * h];

    // Triangle: (20, 20), (80, 20), (50, 80)
    let pts = vec![[20.0, 20.0], [80.0, 20.0], [50.0, 80.0]];
    let has_sel = rasterize_lasso(w as u32, h as u32, &pts, SelectionMode::Replace, &mut mask);
    assert!(has_sel);

    // Centroid approx (50, 40) must be inside
    assert_eq!(mask[40 * w + 50], 255);
    // (10, 10) must be outside
    assert_eq!(mask[10 * w + 10], 0);
    // (50, 90) must be outside
    assert_eq!(mask[90 * w + 50], 0);

    let bounds = compute_selection_bounds(&mask, w as u32, h as u32).expect("Triangle bounds");
    assert!(bounds[0] >= 20 && bounds[0] <= 21);
    assert!(bounds[1] >= 20 && bounds[1] <= 21);
}

#[test]
fn test_invert_selection_mask() {
    let w = 10;
    let h = 10;
    let mut mask = vec![0u8; w * h];
    mask[0] = 255;

    let has_sel = invert_selection_mask(&mut mask);
    assert!(has_sel);
    assert_eq!(mask[0], 0);
    assert_eq!(mask[1], 255);
    assert_eq!(mask[99], 255);

    // Invert back
    invert_selection_mask(&mut mask);
    assert_eq!(mask[0], 255);
    assert_eq!(mask[1], 0);
}

#[test]
fn test_transform_session_corners_and_hit_test() {
    let mut session = TransformSession::new();
    session.is_active = true;
    session.center = [100.0, 100.0];
    session.size = [60.0, 40.0];
    session.angle = 0.0;

    // Test corners (hw=30, hh=20)
    let corners = session.get_corners();
    assert_eq!(corners[0], [70.0, 80.0]); // Top-Left
    assert_eq!(corners[1], [130.0, 80.0]); // Top-Right
    assert_eq!(corners[2], [130.0, 120.0]); // Bottom-Right
    assert_eq!(corners[3], [70.0, 120.0]); // Bottom-Left

    // Hit test inside -> Translate
    assert_eq!(
        session.hit_test([100.0, 100.0], 8.0),
        GizmoHandle::Translate
    );

    // Hit test top-left corner
    assert_eq!(session.hit_test([71.0, 81.0], 8.0), GizmoHandle::TopLeft);

    // Hit test top-right corner
    assert_eq!(session.hit_test([130.0, 80.0], 8.0), GizmoHandle::TopRight);

    // Hit test rotate lollipop
    let rot_pos = session.get_rotate_handle_pos();
    assert_eq!(session.hit_test(rot_pos, 8.0), GizmoHandle::Rotate);

    // Outside
    assert_eq!(session.hit_test([300.0, 300.0], 8.0), GizmoHandle::None);
}

#[test]
fn test_transform_uniform_pod_zeroable() {
    let u = TransformUniform {
        canvas_size: [1920.0, 1080.0],
        dest_pos: [100.0, 100.0],
        dest_size: [200.0, 150.0],
        src_size: [100.0, 100.0],
        angle: 0.5,
        flip_h: 1,
        flip_v: 0,
        opacity: 0.8,
    };
    let bytes = bytemuck::bytes_of(&u);
    assert_eq!(bytes.len(), std::mem::size_of::<TransformUniform>());
}

#[test]
fn test_lasso_degenerate_point_counts() {
    let w = 50;
    let h = 50;
    let mut mask = vec![255u8; w * h];

    // 0 points: should return false and clear mask in Replace mode
    let res0 = rasterize_lasso(w as u32, h as u32, &[], SelectionMode::Replace, &mut mask);
    assert!(!res0, "0 points should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "0 points in Replace mode must clear mask"
    );

    // 1 point: should return false and clear mask in Replace mode
    mask.fill(255);
    let res1 = rasterize_lasso(
        w as u32,
        h as u32,
        &[[25.0, 25.0]],
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res1, "1 point should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "1 point in Replace mode must clear mask"
    );

    // 2 points: should return false and clear mask in Replace mode
    mask.fill(255);
    let res2 = rasterize_lasso(
        w as u32,
        h as u32,
        &[[10.0, 10.0], [40.0, 40.0]],
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res2, "2 points should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "2 points in Replace mode must clear mask"
    );

    // In Add mode with existing mask: degenerate input returns false and does not clear mask
    mask.fill(128);
    let res_add = rasterize_lasso(
        w as u32,
        h as u32,
        &[[10.0, 10.0]],
        SelectionMode::Add,
        &mut mask,
    );
    assert!(!res_add);
    assert_eq!(mask[0], 128);
}

#[test]
fn test_lasso_collinear_zero_area() {
    let w = 100;
    let h = 100;
    let mut mask = vec![255u8; w * h];

    // Horizontal line (0-height / 0-area)
    let h_pts = vec![[10.0, 30.0], [50.0, 30.0], [90.0, 30.0]];
    let res_h = rasterize_lasso(
        w as u32,
        h as u32,
        &h_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res_h, "Horizontal collinear points should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "Mask must be cleared on horizontal collinear polygon"
    );

    // Vertical line (0-width / 0-area)
    mask.fill(255);
    let v_pts = vec![[40.0, 10.0], [40.0, 50.0], [40.0, 90.0]];
    let res_v = rasterize_lasso(
        w as u32,
        h as u32,
        &v_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res_v, "Vertical collinear points should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "Mask must be cleared on vertical collinear polygon"
    );

    // Diagonal line (0-area)
    mask.fill(255);
    let d_pts = vec![[10.0, 10.0], [30.0, 30.0], [70.0, 70.0]];
    let res_d = rasterize_lasso(
        w as u32,
        h as u32,
        &d_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res_d, "Diagonal collinear points should return false");
    assert!(
        mask.iter().all(|&b| b == 0),
        "Mask must be cleared on diagonal collinear polygon"
    );
}

#[test]
fn test_lasso_extreme_out_of_bounds() {
    let w = 100;
    let h = 100;
    let mut mask = vec![255u8; w * h];

    // 1. Completely negative coords (above & left of canvas)
    let neg_pts = vec![[-500.0, -500.0], [-100.0, -500.0], [-300.0, -100.0]];
    let res_neg = rasterize_lasso(
        w as u32,
        h as u32,
        &neg_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(
        !res_neg,
        "Completely negative coordinates should return false"
    );
    assert!(mask.iter().all(|&b| b == 0));

    // 2. Far beyond canvas (> 10000)
    mask.fill(255);
    let far_pts = vec![[12000.0, 15000.0], [16000.0, 15000.0], [14000.0, 19000.0]];
    let res_far = rasterize_lasso(
        w as u32,
        h as u32,
        &far_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res_far, "Coordinates > 10000 should return false");
    assert!(mask.iter().all(|&b| b == 0));

    // 3. Partially out-of-bounds polygon (crossing top-left into canvas)
    mask.fill(0);
    let overlap_pts = vec![[-50.0, -50.0], [50.0, -50.0], [50.0, 50.0], [-50.0, 50.0]];
    let res_overlap = rasterize_lasso(
        w as u32,
        h as u32,
        &overlap_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(
        res_overlap,
        "Partially overlapping polygon should select pixels"
    );
    // Pixel (25, 25) is inside the intersection [0..50, 0..50]
    assert_eq!(mask[25 * w + 25], 255);
    // Pixel (75, 75) is outside
    assert_eq!(mask[75 * w + 75], 0);

    // 4. Giant polygon enclosing entire canvas (from -10000 to +10000)
    mask.fill(0);
    let giant_pts = vec![
        [-10000.0, -10000.0],
        [20000.0, -10000.0],
        [20000.0, 20000.0],
        [-10000.0, 20000.0],
    ];
    let res_giant = rasterize_lasso(
        w as u32,
        h as u32,
        &giant_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(res_giant, "Giant enclosing polygon should succeed");
    // All canvas pixels should be selected
    assert!(mask.iter().all(|&b| b == 255));
}

#[test]
fn test_lasso_non_finite_inputs() {
    let w = 80;
    let h = 80;
    let mut mask = vec![255u8; w * h];

    // Polygon containing NaN coords reducing finite points < 3
    let nan_pts = vec![[f32::NAN, 10.0], [40.0, 10.0], [f32::NAN, 40.0]];
    let res_nan = rasterize_lasso(
        w as u32,
        h as u32,
        &nan_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(!res_nan, "Polygon with < 3 finite points must return false");
    assert!(mask.iter().all(|&b| b == 0));

    // Polygon containing Infinity coords reducing finite points < 3
    mask.fill(255);
    let inf_pts = vec![
        [f32::INFINITY, 10.0],
        [40.0, f32::NEG_INFINITY],
        [20.0, 30.0],
    ];
    let res_inf = rasterize_lasso(
        w as u32,
        h as u32,
        &inf_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(
        !res_inf,
        "Polygon with Infinity must return false when < 3 finite points remain"
    );
    assert!(mask.iter().all(|&b| b == 0));

    // Polygon with 4 points where 1 is NaN, leaving 3 valid triangle points
    mask.fill(0);
    let mixed_pts = vec![[10.0, 10.0], [f32::NAN, 99.0], [70.0, 10.0], [40.0, 70.0]];
    let res_mixed = rasterize_lasso(
        w as u32,
        h as u32,
        &mixed_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(
        res_mixed,
        "Polygon with 3 remaining finite points should rasterize"
    );
    // Centroid of (10,10), (70,10), (40,70) is (40, 30)
    assert_eq!(mask[30 * w + 40], 255);
}

#[test]
fn test_lasso_self_intersecting_bowtie() {
    let w = 100;
    let h = 100;
    let mut mask = vec![0u8; w * h];

    // Bowtie (hourglass): vertices (10, 10), (90, 90), (10, 90), (90, 10)
    let bowtie_pts = vec![[10.0, 10.0], [90.0, 90.0], [10.0, 90.0], [90.0, 10.0]];
    let res = rasterize_lasso(
        w as u32,
        h as u32,
        &bowtie_pts,
        SelectionMode::Replace,
        &mut mask,
    );
    assert!(
        res,
        "Bowtie self-intersecting polygon should rasterize without panicking"
    );

    // In a bowtie polygon, top and bottom lobes are filled
    // Top lobe point (50, 20) should be inside
    assert_eq!(mask[20 * w + 50], 255);
    // Bottom lobe point (50, 80) should be inside
    assert_eq!(mask[80 * w + 50], 255);
    // Left/right outside areas (15, 50) and (85, 50) should be 0
    assert_eq!(mask[50 * w + 15], 0);
    assert_eq!(mask[50 * w + 85], 0);
}

#[test]
fn test_buffer_length_mismatch_protection() {
    let pts = vec![[10.0, 10.0], [50.0, 10.0], [30.0, 50.0]];

    // 1. Buffer too small
    let mut small_mask = vec![0u8; 100];
    let res1 = rasterize_lasso(100, 100, &pts, SelectionMode::Replace, &mut small_mask);
    assert!(!res1, "Undersized buffer must safely return false");

    // 2. Buffer too large
    let mut large_mask = vec![0u8; 50000];
    let res2 = rasterize_lasso(100, 100, &pts, SelectionMode::Replace, &mut large_mask);
    assert!(!res2, "Oversized buffer must safely return false");

    // 3. Zero dimensions
    let mut normal_mask = vec![0u8; 1000];
    assert!(!rasterize_lasso(
        0,
        100,
        &pts,
        SelectionMode::Replace,
        &mut normal_mask
    ));
    assert!(!rasterize_lasso(
        100,
        0,
        &pts,
        SelectionMode::Replace,
        &mut normal_mask
    ));
    assert!(!rasterize_lasso(
        0,
        0,
        &pts,
        SelectionMode::Replace,
        &mut normal_mask
    ));

    // 4. Rectangle rasterization buffer length protection
    assert!(!rasterize_rectangle(
        100,
        100,
        [10.0, 10.0, 20.0, 20.0],
        SelectionMode::Replace,
        &mut small_mask
    ));
    assert!(!rasterize_rectangle(
        100,
        100,
        [10.0, 10.0, 20.0, 20.0],
        SelectionMode::Replace,
        &mut large_mask
    ));
    assert!(!rasterize_rectangle(
        0,
        100,
        [10.0, 10.0, 20.0, 20.0],
        SelectionMode::Replace,
        &mut normal_mask
    ));

    // 5. compute_selection_bounds buffer length protection
    assert_eq!(compute_selection_bounds(&small_mask, 100, 100), None);
    assert_eq!(compute_selection_bounds(&large_mask, 100, 100), None);
    assert_eq!(compute_selection_bounds(&normal_mask, 0, 100), None);
}

#[test]
fn test_gpu_lasso_transform_masked_cutout() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] test_gpu_lasso_transform_masked_cutout: No headless WGPU context.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 100, 100);

    // Dessiner un trait sur le calque actif
    let dab = brush::DabInstance {
        position: [50.0, 50.0],
        radius: 30.0,
        hardness: 1.0,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0; 3],
    };
    canvas.draw_dabs(queue, device, &[dab], false);
    canvas.commit_stroke(queue, device);

    // Sélectionner au lasso une zone triangulaire (de x:30..70, y:30..70)
    let triangle_pts = vec![[30.0, 30.0], [70.0, 30.0], [50.0, 70.0]];
    canvas.apply_lasso_selection(queue, &triangle_pts, SelectionMode::Replace);
    assert!(canvas.has_selection, "Lasso selection must be active");
    assert!(canvas.has_selection);

    // Démarrer la transformation
    let started = canvas.start_transform(device, queue);
    assert!(
        started,
        "start_transform must succeed with active lasso selection"
    );
    assert!(canvas.transform_session.is_active);
    assert!(canvas.transform_session.floating_texture.is_some());

    // Déplacer et pivoter
    canvas.transform_session.center[0] += 15.0;
    canvas.transform_session.angle = 0.5;

    // Valider la transformation
    canvas.commit_transform(device, queue);
    assert!(!canvas.transform_session.is_active);
    assert!(!canvas.has_selection);
}
