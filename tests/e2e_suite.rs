//! Master E2E Test Suite for Logiciel Dessin Rust (Architecture V2)
//! Covers Tiers 1-4 across Requirements R1 to R6 (>= 71 Tests)
//! Command: cargo test --test e2e_suite

#![allow(dead_code, unused_imports)]

mod common;

use logiciel_dessin::{app, blend, brush, canvas, color, layer, project};

use app::DrawingApp;
use blend::{BlendMode, LayerStack, blend_channel, composite_straight};
use brush::{
    BRUSH_ATLAS_HEIGHT, BRUSH_ATLAS_LAYERS, BRUSH_ATLAS_WIDTH, BrushSettings, BrushType,
    DabInstance, StrokeInterpolator, catmull_rom, catmull_rom_derivative, compute_tangent_angle,
    evaluate_radial_hardness, generate_brush_mask_layer, rotate_2d, tilt_modulation_factor,
};
use canvas::{Canvas, DirtyRect, UndoAction};
use color::{DynamicPalette, delta_e_cie76, hsv_to_rgb, rgb_to_hsv, sample_pixel};
use layer::BlendMode as LayerBlendMode;
use project::{AgdLayer, AgdProject, load_agd, save_agd};

// =========================================================================
// TIER 1: FEATURE COVERAGE (30 tests: 5 tests each for R1, R2, R3, R4, R5, R6)
// =========================================================================

// --- R1: Tracé & Lissage Géométrique ---

#[test]
fn tier1_r1_catmull_rom_endpoint_interpolation() {
    let p0 = [10.0, 20.0];
    let p1 = [30.0, 50.0];
    let p2 = [70.0, 90.0];
    let p3 = [100.0, 120.0];

    // Spline must pass strictly through P1 at t=0.0 and P2 at t=1.0
    let start = catmull_rom(p0, p1, p2, p3, 0.0);
    let end = catmull_rom(p0, p1, p2, p3, 1.0);

    assert!(
        (start[0] - p1[0]).abs() < 1e-5 && (start[1] - p1[1]).abs() < 1e-5,
        "C(0.0) ({:?}) doit valoir P1 ({:?})",
        start,
        p1
    );
    assert!(
        (end[0] - p2[0]).abs() < 1e-5 && (end[1] - p2[1]).abs() < 1e-5,
        "C(1.0) ({:?}) doit valoir P2 ({:?})",
        end,
        p2
    );

    // Intermediate point at t=0.5 must be smooth and bounded between min and max
    let mid = catmull_rom(p0, p1, p2, p3, 0.5);
    assert!(mid[0] > p1[0] && mid[0] < p2[0]);
    assert!(mid[1] > p1[1] && mid[1] < p2[1]);
}

#[test]
fn tier1_r1_catmull_rom_c1_continuity() {
    // 5 consecutive points forming two adjacent spline segments
    let p0 = [0.0, 0.0];
    let p1 = [20.0, 40.0];
    let p2 = [60.0, 80.0];
    let p3 = [110.0, 70.0];
    let p4 = [150.0, 30.0];

    // Segment 1 (P0, P1, P2, P3) evaluated at t = 1.0 (approaching P2)
    let deriv_seg1_end = catmull_rom_derivative(p0, p1, p2, p3, 1.0);

    // Segment 2 (P1, P2, P3, P4) evaluated at t = 0.0 (leaving P2)
    let deriv_seg2_start = catmull_rom_derivative(p1, p2, p3, p4, 0.0);

    assert!(
        (deriv_seg1_end[0] - deriv_seg2_start[0]).abs() < 1e-5,
        "C1 continutity en X violée: {:?} vs {:?}",
        deriv_seg1_end[0],
        deriv_seg2_start[0]
    );
    assert!(
        (deriv_seg1_end[1] - deriv_seg2_start[1]).abs() < 1e-5,
        "C1 continutity en Y violée: {:?} vs {:?}",
        deriv_seg1_end[1],
        deriv_seg2_start[1]
    );
}

#[test]
fn tier1_r1_tangent_theta_calculation() {
    use std::f32::consts::PI;

    let headings = [
        ([1.0, 0.0], 0.0),               // East (+X)
        ([1.0, 1.0], PI / 4.0),          // North-East
        ([0.0, 1.0], PI / 2.0),          // North (+Y)
        ([-1.0, 1.0], 3.0 * PI / 4.0),   // North-West
        ([-1.0, 0.0], PI),               // West (-X)
        ([-1.0, -1.0], -3.0 * PI / 4.0), // South-West
        ([0.0, -1.0], -PI / 2.0),        // South (-Y)
        ([1.0, -1.0], -PI / 4.0),        // South-East
    ];

    for ([dx, dy], expected_theta) in headings {
        let theta = compute_tangent_angle(dx, dy, 0.0);
        assert!(
            (theta - expected_theta).abs() < 1e-5,
            "Heading ({}, {}) a produit theta={}, attendu={}",
            dx,
            dy,
            theta,
            expected_theta
        );
    }
}

#[test]
fn tier1_r1_stabilization_zero_percent() {
    let mut interp = StrokeInterpolator::new();
    let target = [123.45, 678.90];

    // At 0% stabilization (0.0), output tracks target position instantaneously (1:1)
    let filtered = interp.filter_position(target, 0.0);
    assert!(
        (filtered[0] - target[0]).abs() < 1e-5 && (filtered[1] - target[1]).abs() < 1e-5,
        "Stabilisation 0% doit donner réponse immédiate 1:1"
    );
}

#[test]
fn tier1_r1_stabilization_exponential_filter() {
    let mut interp = StrokeInterpolator::new();
    let initial = [0.0, 0.0];
    let target = [100.0, 100.0];

    // Initialize filter position
    let _ = interp.filter_position(initial, 0.0);

    // At 50% stabilization, alpha = 1.0 - 0.5 = 0.5
    // Step 1: 0 + (100 - 0) * 0.5 = 50.0
    let step1 = interp.filter_position(target, 0.5);
    assert!(
        (step1[0] - 50.0).abs() < 1e-4,
        "Step 1 attendu 50.0, obtenu {}",
        step1[0]
    );

    // Step 2: 50 + (100 - 50) * 0.5 = 75.0
    let step2 = interp.filter_position(target, 0.5);
    assert!(
        (step2[0] - 75.0).abs() < 1e-4,
        "Step 2 attendu 75.0, obtenu {}",
        step2[0]
    );

    // Step 3: 75 + (100 - 75) * 0.5 = 87.5
    let step3 = interp.filter_position(target, 0.5);
    assert!(
        (step3[0] - 87.5).abs() < 1e-4,
        "Step 3 attendu 87.5, obtenu {}",
        step3[0]
    );
}

// --- R2: Atlas de Textures & Brosses Réalistes ---

#[test]
fn tier1_r2_dab_instance_memory_layout() {
    assert_eq!(
        std::mem::size_of::<DabInstance>(),
        64,
        "DabInstance doit mesurer exactement 64 octets alignés pour WGSL/GPU"
    );
    assert_eq!(std::mem::align_of::<DabInstance>(), 4);

    let dab = DabInstance {
        position: [10.0, 20.0],
        radius: 8.0,
        hardness: 0.85,
        color: [1.0, 0.5, 0.2, 0.9],
        angle: 1.57,
        brush_type: 3,
        tilt: [0.2, -0.4],
        erase: 0,
        _pad: [0, 0, 0],
    };

    let bytes = bytemuck::bytes_of(&dab);
    assert_eq!(bytes.len(), 64);
}

#[test]
fn tier1_r2_five_brush_presets_attributes() {
    let presets = [
        BrushType::Standard,
        BrushType::Pencil,
        BrushType::InkPen,
        BrushType::Airbrush,
        BrushType::Marker,
    ];

    let mut configured = Vec::new();
    for preset in presets {
        let mut settings = BrushSettings::default();
        preset.apply_preset(&mut settings);
        assert!(!preset.name().is_empty());
        configured.push((
            preset,
            settings.hardness,
            settings.spacing,
            settings.opacity,
        ));
    }

    // Verify all 5 presets have distinct configurations
    for i in 0..configured.len() {
        for j in (i + 1)..configured.len() {
            let same_hardness = (configured[i].1 - configured[j].1).abs() < 1e-4;
            let same_spacing = (configured[i].2 - configured[j].2).abs() < 1e-4;
            let same_opacity = (configured[i].3 - configured[j].3).abs() < 1e-4;
            assert!(
                !(same_hardness && same_spacing && same_opacity),
                "Presets {:?} et {:?} ne doivent pas être identiques",
                configured[i].0,
                configured[j].0
            );
        }
    }
}

#[test]
fn tier1_r2_tilt_modulation_vector() {
    let zero_tilt = tilt_modulation_factor([0.0, 0.0]);
    assert!(
        (zero_tilt - 1.0).abs() < 1e-5,
        "Zero tilt doit donner facteur 1.0"
    );

    let tilted = tilt_modulation_factor([0.6, 0.8]);
    // sqrt(1 + 0.36 + 0.64) = sqrt(2.0) approx 1.4142
    let expected = (2.0f32).sqrt();
    assert!((tilted - expected).abs() < 1e-4, "Facteur tilt incorrect");
}

#[test]
fn tier1_r2_brush_rotation_matrix() {
    use std::f32::consts::PI;

    // Rotate unit X vector [1.0, 0.0] by 90 degrees (PI/2) -> [0.0, 1.0]
    let r90 = rotate_2d([1.0, 0.0], PI / 2.0);
    assert!(r90[0].abs() < 1e-5 && (r90[1] - 1.0).abs() < 1e-5);

    // Rotate unit X vector by 180 degrees (PI) -> [-1.0, 0.0]
    let r180 = rotate_2d([1.0, 0.0], PI);
    assert!((r180[0] - -1.0).abs() < 1e-5 && r180[1].abs() < 1e-5);

    // Norm is strictly preserved
    let v = [3.0, 4.0];
    let rv = rotate_2d(v, 1.234);
    let original_len = (v[0] * v[0] + v[1] * v[1]).sqrt();
    let rotated_len = (rv[0] * rv[0] + rv[1] * rv[1]).sqrt();
    assert!((original_len - rotated_len).abs() < 1e-5);
}

#[test]
fn tier1_r2_texture_atlas_layer_selection() {
    assert_eq!(BRUSH_ATLAS_LAYERS, 5);
    assert_eq!(BRUSH_ATLAS_WIDTH, 256);
    assert_eq!(BRUSH_ATLAS_HEIGHT, 256);

    // Verify that each layer produces a valid, non-zero 256x256 texture mask
    let mut masks = Vec::new();
    for layer_id in 0..BRUSH_ATLAS_LAYERS as usize {
        let dab = DabInstance {
            position: [50.0, 50.0],
            radius: 10.0,
            hardness: 0.8,
            color: [1.0, 1.0, 1.0, 1.0],
            angle: 0.0,
            brush_type: layer_id as u32,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        };
        assert_eq!(dab.brush_type, layer_id as u32);

        let mask = generate_brush_mask_layer(layer_id);
        assert_eq!(
            mask.len(),
            (BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize
        );
        assert!(
            mask.iter().any(|&b| b > 0),
            "Mask layer {} ne doit pas être vide",
            layer_id
        );
        masks.push(mask);
    }

    // Verify that different brush types produce distinct mask signatures
    assert_ne!(
        masks[0], masks[1],
        "Pinceau rond et Crayon doivent avoir des masques distincts"
    );
    assert_ne!(
        masks[2], masks[3],
        "Plume et Aérographe doivent avoir des masques distincts"
    );
}

// --- R3: Undo/Redo Dirty-Rect Polymorphe ---

#[test]
fn tier1_r3_paint_stroke_dirty_rect_calculation() {
    let dabs = [
        DabInstance {
            position: [100.0, 100.0],
            radius: 10.0,
            hardness: 0.8,
            color: [1.0, 0.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 0,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
        DabInstance {
            position: [150.0, 120.0],
            radius: 15.0,
            hardness: 0.8,
            color: [1.0, 0.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 0,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
    ];

    let dirty = DirtyRect::from_dabs_exact(&dabs, 500, 500).expect("DirtyRect calculable");
    assert_eq!(dirty.x, 90);
    assert_eq!(dirty.y, 90);
    assert_eq!(dirty.width, 75); // 165 - 90
    assert_eq!(dirty.height, 45); // 135 - 90
}

#[test]
fn tier1_r3_paint_stroke_subtexture_restore() {
    let w = 100u32;
    let h = 100u32;
    let mut canvas = vec![255u8; (w * h * 4) as usize]; // Opaque white

    let dirty = DirtyRect::new(20, 20, 10, 10);
    let pre_stroke_sub = dirty.extract_subtexture(&canvas, w, h);
    assert_eq!(pre_stroke_sub.len(), 10 * 10 * 4);
    assert_eq!(pre_stroke_sub[0..4], [255, 255, 255, 255]);

    // Apply stroke: paint modified region with black
    for y in 20..30 {
        for x in 20..30 {
            let idx = ((y * w + x) * 4) as usize;
            canvas[idx..idx + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
    assert_eq!(
        &canvas[((20 * w + 20) * 4) as usize..((20 * w + 20) * 4 + 4) as usize],
        &[0, 0, 0, 255]
    );

    // Undo: restore sub-texture
    dirty.restore_subtexture(&mut canvas, w, h, &pre_stroke_sub);
    assert_eq!(
        &canvas[((20 * w + 20) * 4) as usize..((20 * w + 20) * 4 + 4) as usize],
        &[255, 255, 255, 255]
    );
}

#[test]
fn tier1_r3_layer_added_undo_redo() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier1_r3_layer_added_undo_redo: pas de contexte WGPU headless.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 32, 32);
    let initial_len = canvas.layers.len();
    let layer_idx = canvas.add_layer(device, queue, "Layer 3".to_string());
    assert_eq!(canvas.layers.len(), initial_len + 1);

    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx });
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), initial_len);

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), initial_len + 1);
    assert_eq!(canvas.layers[layer_idx].name, "Layer 3");
}

#[test]
fn tier1_r3_layer_opacity_undo_redo() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier1_r3_layer_opacity_undo_redo: pas de contexte WGPU headless.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 32, 32);
    let layer_idx = 1;
    let old_opacity = canvas.layers[layer_idx].opacity;
    let new_opacity = 0.45f32;

    canvas.layers[layer_idx].set_opacity(queue, new_opacity);
    canvas.push_undo_action(UndoAction::LayerOpacityChanged {
        layer_idx,
        old_opacity,
        new_opacity,
    });
    assert_eq!(canvas.layers[layer_idx].opacity, new_opacity);

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[layer_idx].opacity, old_opacity);

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers[layer_idx].opacity, new_opacity);
}

#[test]
fn tier1_r3_layer_order_undo_redo() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier1_r3_layer_order_undo_redo: pas de contexte WGPU headless.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 32, 32);
    let a_idx = canvas.add_layer(device, queue, "A".to_string());
    let _b_idx = canvas.add_layer(device, queue, "B".to_string());
    let c_idx = canvas.add_layer(device, queue, "C".to_string());

    canvas.layers.swap(a_idx, c_idx);
    canvas.push_undo_action(UndoAction::LayerOrderChanged {
        from_idx: a_idx,
        to_idx: c_idx,
    });
    assert_eq!(canvas.layers[a_idx].name, "C");
    assert_eq!(canvas.layers[c_idx].name, "A");

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[a_idx].name, "A");
    assert_eq!(canvas.layers[c_idx].name, "C");

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers[a_idx].name, "C");
    assert_eq!(canvas.layers[c_idx].name, "A");
}

// --- R4: Modes de Fusion GPU & Gestion de Pile ---

#[test]
fn tier1_r4_blend_mode_normal() {
    let res = blend_channel(BlendMode::Normal, 0.3, 0.8);
    assert!((res - 0.8).abs() < 1e-5);

    let comp = composite_straight(
        BlendMode::Normal,
        [0.2, 0.2, 0.2, 1.0],
        [0.8, 0.8, 0.8, 1.0],
        0.5,
    );
    // 0.8 * 0.5 + 0.2 * 0.5 = 0.5
    assert!((comp[0] - 0.5).abs() < 1e-5);
}

#[test]
fn tier1_r4_blend_mode_multiply() {
    let res = blend_channel(BlendMode::Multiply, 0.8, 0.5);
    assert!((res - 0.4).abs() < 1e-5);
}

#[test]
fn tier1_r4_blend_mode_screen() {
    // 1 - (1 - 0.5) * (1 - 0.5) = 1 - 0.25 = 0.75
    let res = blend_channel(BlendMode::Screen, 0.5, 0.5);
    assert!((res - 0.75).abs() < 1e-5);
}

#[test]
fn tier1_r4_blend_mode_overlay() {
    // Dst < 0.5: 2 * 0.25 * 0.8 = 0.4
    let res_dark = blend_channel(BlendMode::Overlay, 0.25, 0.8);
    assert!((res_dark - 0.4).abs() < 1e-5);

    // Dst >= 0.5: 1 - 2 * (1 - 0.75) * (1 - 0.8) = 1 - 2 * 0.25 * 0.2 = 0.9
    let res_bright = blend_channel(BlendMode::Overlay, 0.75, 0.8);
    assert!((res_bright - 0.9).abs() < 1e-5);
}

#[test]
fn tier1_r4_blend_mode_add() {
    let res = blend_channel(BlendMode::Add, 0.4, 0.3);
    assert!((res - 0.7).abs() < 1e-5);

    let res_sat = blend_channel(BlendMode::Add, 0.7, 0.6);
    assert_eq!(res_sat, 1.0);
}

// --- R5: Roue Chromatique HSV & Loupe Pipette ---

#[test]
fn tier1_r5_hsv_to_rgb_primary_hues() {
    let red = hsv_to_rgb(0.0, 1.0, 1.0);
    assert!((red[0] - 1.0).abs() < 1e-4 && red[1].abs() < 1e-4 && red[2].abs() < 1e-4);

    let green = hsv_to_rgb(120.0, 1.0, 1.0);
    assert!(green[0].abs() < 1e-4 && (green[1] - 1.0).abs() < 1e-4 && green[2].abs() < 1e-4);

    let blue = hsv_to_rgb(240.0, 1.0, 1.0);
    assert!(blue[0].abs() < 1e-4 && blue[1].abs() < 1e-4 && (blue[2] - 1.0).abs() < 1e-4);
}

#[test]
fn tier1_r5_rgb_to_hsv_roundtrip() {
    let test_colors = [
        [0.85, 0.20, 0.35],
        [0.10, 0.90, 0.40],
        [0.25, 0.50, 0.80],
        [0.70, 0.70, 0.15],
    ];

    for rgb in test_colors {
        let hsv = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        let recon = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
        assert!(
            (recon[0] - rgb[0]).abs() < 1e-3
                && (recon[1] - rgb[1]).abs() < 1e-3
                && (recon[2] - rgb[2]).abs() < 1e-3,
            "Roundtrip HSV échoué pour {:?}",
            rgb
        );
    }
}

#[test]
fn tier1_r5_palette_16_capacity() {
    let mut palette = DynamicPalette::new(16);
    for i in 0..16 {
        palette.insert([i as f32 / 20.0, 0.5, 0.5]);
    }
    assert_eq!(palette.len(), 16);
}

#[test]
fn tier1_r5_palette_lru_eviction() {
    let mut palette = DynamicPalette::new(16);
    for i in 0..16 {
        palette.insert([i as f32 / 20.0, 0.1, 0.1]);
    }
    let first_inserted = [0.0, 0.1, 0.1];
    assert!(delta_e_cie76(palette.colors[15], first_inserted) < 1e-4);

    // 17th color insertion
    let new_color = [0.99, 0.88, 0.77];
    palette.insert(new_color);

    assert_eq!(palette.len(), 16);
    assert_eq!(palette.colors[0], new_color); // Promoted to MRU
    assert!(
        palette
            .colors
            .iter()
            .all(|&c| delta_e_cie76(c, first_inserted) > 1e-3)
    ); // Evicted
}

#[test]
fn tier1_r5_loupe_pixel_sampling() {
    let w = 10u32;
    let h = 10u32;
    let mut canvas = vec![0u8; (w * h * 4) as usize];
    let target_idx = ((3 * w + 4) * 4) as usize;
    canvas[target_idx..target_idx + 4].copy_from_slice(&[200, 150, 100, 255]);

    let sampled = sample_pixel(&canvas, w, h, 4, 3);
    assert!((sampled[0] - 200.0 / 255.0).abs() < 1e-4);
    assert!((sampled[1] - 150.0 / 255.0).abs() < 1e-4);
    assert!((sampled[2] - 100.0 / 255.0).abs() < 1e-4);
}

// --- R6: Format .agd & Plein Écran Tab ---

#[test]
fn tier1_r6_agd_magic_header() {
    let project = AgdProject {
        width: 100,
        height: 100,
        layers: vec![AgdLayer {
            name: "Fond".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: vec![255; 100 * 100 * 4],
            mask: None,
        }],
    };

    let serialized = save_agd(&project).expect("Sérialisation AGD");
    assert_eq!(&serialized[0..4], b"AGD1");
    let version = u32::from_le_bytes(serialized[4..8].try_into().unwrap());
    assert_eq!(version, project::AGD_VERSION);
}

#[test]
fn tier1_r6_agd_zlib_compression() {
    let w = 200u32;
    let h = 200u32;
    let raw_pixels = vec![255u8; (w * h * 4) as usize]; // 160,000 octets
    let project = AgdProject {
        width: w,
        height: h,
        layers: vec![AgdLayer {
            name: "Calque Test".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: raw_pixels,
            mask: None,
        }],
    };

    let serialized = save_agd(&project).expect("Sérialisation AGD");
    assert!(
        serialized.len() < 2000,
        "La charge zlib ({}) doit être hautement comprimée par rapport aux 160KB bruts",
        serialized.len()
    );
}

#[test]
fn tier1_r6_agd_layer_metadata_preservation() {
    let project = AgdProject {
        width: 64,
        height: 64,
        layers: vec![
            AgdLayer {
                name: "Esquisse".to_string(),
                visible: true,
                opacity: 0.85,
                blend_mode: 1, // Multiply
                pixels: vec![128; 64 * 64 * 4],
                mask: None,
            },
            AgdLayer {
                name: "Couleurs".to_string(),
                visible: false,
                opacity: 0.60,
                blend_mode: 3, // Overlay
                pixels: vec![200; 64 * 64 * 4],
                mask: None,
            },
        ],
    };

    let bytes = save_agd(&project).expect("Sérialisation AGD");
    let loaded = load_agd(&bytes).expect("Désérialisation valide");

    assert_eq!(loaded.width, project.width);
    assert_eq!(loaded.height, project.height);
    assert_eq!(loaded.layers.len(), 2);

    assert_eq!(loaded.layers[0].name, "Esquisse");
    assert!(loaded.layers[0].visible);
    assert!((loaded.layers[0].opacity - 0.85).abs() < 1e-4);
    assert_eq!(loaded.layers[0].blend_mode, 1);
    assert_eq!(loaded.layers[0].pixels, project.layers[0].pixels);

    assert_eq!(loaded.layers[1].name, "Couleurs");
    assert!(!loaded.layers[1].visible);
    assert!((loaded.layers[1].opacity - 0.60).abs() < 1e-4);
    assert_eq!(loaded.layers[1].blend_mode, 3);
}

#[test]
fn tier1_r6_export_png_format() {
    let w = 16u32;
    let h = 16u32;
    let pixels = vec![128u8; (w * h * 4) as usize];
    let img = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w, h, pixels)
        .expect("Buffer RGBA compatible");
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("Encodage PNG valide");

    assert_eq!(
        &png_bytes[0..8],
        b"\x89PNG\r\n\x1a\n",
        "En-tête PNG standard"
    );
    let decoded = image::load_from_memory(&png_bytes).expect("Décodage PNG");
    assert_eq!(decoded.width(), w);
    assert_eq!(decoded.height(), h);
}

#[test]
fn tier1_r6_tab_fullscreen_toggle() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier1_r6_tab_fullscreen_toggle: pas de contexte WGPU headless.");
        return;
    };

    let mut app = DrawingApp::new(device, queue, 16, 16);
    assert!(!app.is_fullscreen());

    app.toggle_fullscreen();
    assert!(app.is_fullscreen(), "Tab 1: UI masquée pour plein écran");

    app.toggle_fullscreen();
    assert!(!app.is_fullscreen(), "Tab 2: UI restaurée");
}

// =========================================================================
// TIER 2: BOUNDARY & CORNER CASES (30 tests: 5 tests each for R1..R6)
// =========================================================================

// --- R1: Tracé & Lissage Géométrique ---

#[test]
fn tier2_r1_catmull_rom_collinear_points() {
    let p0 = [0.0, 0.0];
    let p1 = [10.0, 0.0];
    let p2 = [20.0, 0.0];
    let p3 = [30.0, 0.0];

    for step in 0..=10 {
        let t = step as f32 / 10.0;
        let p = catmull_rom(p0, p1, p2, p3, t);
        assert!(
            p[1].abs() < 1e-5,
            "Déviation latérale non nulle: y={}",
            p[1]
        );
        assert!(
            (p[0] - (10.0 + 10.0 * t)).abs() < 1e-5,
            "Progression linéaire attendue: x={}",
            p[0]
        );
    }
}

#[test]
fn tier2_r1_catmull_rom_duplicate_points() {
    let p = [42.0, 84.0];
    for step in 0..=5 {
        let t = step as f32 / 5.0;
        let res = catmull_rom(p, p, p, p, t);
        assert!((res[0] - p[0]).abs() < 1e-5 && (res[1] - p[1]).abs() < 1e-5);
    }
}

#[test]
fn tier2_r1_tangent_theta_zero_delta() {
    let prev_angle = 1.2345f32;
    let angle = compute_tangent_angle(0.0, 0.0, prev_angle);
    assert_eq!(
        angle, prev_angle,
        "Delta zéro doit conserver l'angle précédent sans NaN"
    );
}

#[test]
fn tier2_r1_stabilization_100_percent() {
    let mut interp = StrokeInterpolator::new();
    let initial = [0.0, 0.0];
    let target = [100.0, 100.0];

    let _ = interp.filter_position(initial, 0.0);
    // At 100% stabilization, clamped smoothing prevents permanent freezing and maintains stability
    let filtered = interp.filter_position(target, 1.0);
    assert!(filtered[0].is_finite() && filtered[1].is_finite());
    assert!(filtered[0] > 0.0 && filtered[0] < target[0]);
}

#[test]
fn tier2_r1_catmull_rom_rapid_direction_reversal() {
    let p0 = [0.0, 0.0];
    let p1 = [100.0, 0.0];
    let p2 = [0.0, 0.0];
    let p3 = [-100.0, 0.0];

    for step in 0..=10 {
        let t = step as f32 / 10.0;
        let pt = catmull_rom(p0, p1, p2, p3, t);
        assert!(
            pt[0].is_finite() && pt[1].is_finite(),
            "Valeur infinie ou NaN"
        );
    }
}

// --- R2: Atlas de Textures & Brosses Réalistes ---

#[test]
fn tier2_r2_dab_instance_zero_radius() {
    let dab = DabInstance {
        position: [10.0, 10.0],
        radius: 0.0,
        hardness: 0.5,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    };
    let dirty = DirtyRect::from_dabs_exact(&[dab], 100, 100);
    assert!(dirty.is_some());
    let rect = dirty.unwrap();
    assert!(rect.width >= 1 && rect.height >= 1);
}

#[test]
fn tier2_r2_dab_instance_extreme_tilt() {
    // Extreme tilt values beyond [-1.0, 1.0]
    let factor = tilt_modulation_factor([5.0, -10.0]);
    assert!(factor.is_finite());
    // Should clamp to [-1, 1], sqrt(1 + 1 + 1) = sqrt(3) approx 1.732
    assert!((factor - (3.0f32).sqrt()).abs() < 1e-4);
}

#[test]
fn tier2_r2_brush_type_bounds() {
    let out_of_bounds_id = 99usize;
    let clamped_id = out_of_bounds_id.min((BRUSH_ATLAS_LAYERS - 1) as usize);
    assert_eq!(clamped_id, 4);

    // Verify that out-of-bounds layer generation does not panic
    let out_mask = generate_brush_mask_layer(out_of_bounds_id);
    assert_eq!(
        out_mask.len(),
        (BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize
    );

    // Valid mask layers (0..5) produce non-empty profiles
    let valid_mask = generate_brush_mask_layer(clamped_id);
    assert_eq!(
        valid_mask.len(),
        (BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize
    );
    assert!(valid_mask.iter().any(|&p| p > 0));
}

#[test]
fn tier2_r2_hardness_boundary_values() {
    // Hardness 0.0: diffuse falloff
    let h0_mid = evaluate_radial_hardness(0.5, 0.0);
    assert!((h0_mid - 0.5).abs() < 1e-4);

    // Hardness 1.0: binary step
    let h1_inside = evaluate_radial_hardness(0.99, 1.0);
    assert_eq!(h1_inside, 1.0);
}

#[test]
fn tier2_r2_rotation_angle_normalization() {
    use std::f32::consts::PI;
    let huge_angle = 17.0 * PI;
    let rotated = rotate_2d([1.0, 0.0], huge_angle);
    let norm = (rotated[0] * rotated[0] + rotated[1] * rotated[1]).sqrt();
    assert!((norm - 1.0).abs() < 1e-5);
}

// --- R3: Undo/Redo Dirty-Rect Polymorphe ---

#[test]
fn tier2_r3_dirty_rect_canvas_edge_clamping() {
    let dabs = [DabInstance {
        position: [-10.0, 50.0],
        radius: 20.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];

    let dirty = DirtyRect::from_dabs_exact(&dabs, 100, 100).expect("Clamping valide");
    assert_eq!(dirty.x, 0);
    assert!(dirty.width <= 10);
    assert!(dirty.y >= 30 && dirty.y + dirty.height <= 70);

    // Off-screen dab completely outside canvas must return None
    let offscreen_neg = [DabInstance {
        position: [-500.0, -500.0],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs_exact(&offscreen_neg, 100, 100).is_none());

    let offscreen_pos = [DabInstance {
        position: [5000.0, 5000.0],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs_exact(&offscreen_pos, 100, 100).is_none());

    // Non-finite coordinates (NaN or Infinity in X or Y) must return None
    let nan_y = [DabInstance {
        position: [50.0, f32::NAN],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs_exact(&nan_y, 100, 100).is_none());

    let inf_y = [DabInstance {
        position: [50.0, f32::INFINITY],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs_exact(&inf_y, 100, 100).is_none());
}

#[test]
fn tier2_r3_dirty_rect_empty_stroke() {
    let empty_dabs: [DabInstance; 0] = [];
    assert!(DirtyRect::from_dabs_exact(&empty_dabs, 100, 100).is_none());
}

#[test]
fn tier2_r3_undo_stack_exhaustion() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier2_r3_undo_stack_exhaustion: pas de contexte WGPU headless.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 8, 8);
    assert!(canvas.undo_stack.is_empty());
    assert!(canvas.redo_stack.is_empty());
    assert!(!canvas.undo(device, queue));
    assert!(!canvas.redo(device, queue));
}

#[test]
fn tier2_r3_redo_stack_invalidation() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier2_r3_redo_stack_invalidation: pas de contexte WGPU headless.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 16, 16);
    let idx1 = canvas.add_layer(device, queue, "L1".to_string());
    let idx2 = canvas.add_layer(device, queue, "L2".to_string());
    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: idx1 });
    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: idx2 });

    assert!(canvas.undo(device, queue));
    assert!(!canvas.redo_stack.is_empty());

    // Une nouvelle action invalide la pile de rétablissement.
    canvas.push_undo_action(UndoAction::LayerAdded {
        layer_idx: canvas.layers.len(),
    });
    assert!(canvas.redo_stack.is_empty());
}

#[test]
fn tier2_r3_single_pixel_dirty_rect() {
    let dabs = [DabInstance {
        position: [50.5, 50.5],
        radius: 0.1,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];

    let dirty = DirtyRect::from_dabs_exact(&dabs, 100, 100).expect("Minimal 1x1 rect");
    assert_eq!(dirty.width, 1);
    assert_eq!(dirty.height, 1);
}

// --- R4: Modes de Fusion GPU & Gestion de Pile ---

#[test]
fn tier2_r4_blend_extreme_black_white() {
    // Multiply with pure black = pure black
    assert_eq!(blend_channel(BlendMode::Multiply, 0.75, 0.0), 0.0);
    assert_eq!(blend_channel(BlendMode::Multiply, 0.0, 0.75), 0.0);

    // Multiply with pure white = identity
    assert_eq!(blend_channel(BlendMode::Multiply, 0.75, 1.0), 0.75);
}

#[test]
fn tier2_r4_blend_screen_extremes() {
    // Screen with pure white = pure white
    assert_eq!(blend_channel(BlendMode::Screen, 0.5, 1.0), 1.0);

    // Screen with pure black = identity
    assert_eq!(blend_channel(BlendMode::Screen, 0.5, 0.0), 0.5);
}

#[test]
fn tier2_r4_blend_add_clamping() {
    let res = blend_channel(BlendMode::Add, 0.9, 0.9);
    assert_eq!(res, 1.0);
}

#[test]
fn tier2_r4_layer_stack_reorder_limits() {
    let mut stack = LayerStack::new(50, 50);
    let _ = stack.add_layer("L1", BlendMode::Normal, 1.0);
    let _ = stack.add_layer("L2", BlendMode::Normal, 1.0);

    // Moving top layer up is a safe no-op
    assert!(!stack.move_up(1));

    // Moving bottom layer down is a safe no-op
    assert!(!stack.move_down(0));

    // Moving with usize::MAX is a safe no-op (no panic or overflow)
    assert!(!stack.move_up(usize::MAX));
    assert!(!stack.move_down(usize::MAX));
}

#[test]
fn tier2_r4_duplicate_bottom_or_top_layer() {
    let mut stack = LayerStack::new(10, 10);
    let _ = stack.add_layer("Fond", BlendMode::Normal, 1.0);
    let _ = stack.add_layer("Haut", BlendMode::Multiply, 0.8);

    assert_eq!(stack.duplicate(0), Some(1));
    assert_eq!(stack.layers.len(), 3);
    assert_eq!(stack.layers[1].name, "Fond (copie)");

    assert_eq!(stack.duplicate(2), Some(3));
    assert_eq!(stack.layers.len(), 4);
    assert_eq!(stack.layers[3].name, "Haut (copie)");
}

// --- R5: Roue Chromatique HSV & Loupe Pipette ---

#[test]
fn tier2_r5_hsv_achromatic_points() {
    // Pure black (V = 0)
    let black = hsv_to_rgb(180.0, 0.8, 0.0);
    assert_eq!(black, [0.0, 0.0, 0.0]);

    // Pure white (S = 0, V = 1)
    let white = hsv_to_rgb(75.0, 0.0, 1.0);
    assert_eq!(white, [1.0, 1.0, 1.0]);

    // Pure gray (S = 0, V = 0.5)
    let gray = hsv_to_rgb(220.0, 0.0, 0.5);
    assert_eq!(gray, [0.5, 0.5, 0.5]);
}

#[test]
fn tier2_r5_hue_wrap_around() {
    let rgb_0 = hsv_to_rgb(0.0, 1.0, 1.0);
    let rgb_360 = hsv_to_rgb(360.0, 1.0, 1.0);
    let rgb_720 = hsv_to_rgb(720.0, 1.0, 1.0);
    assert_eq!(rgb_0, rgb_360);
    assert_eq!(rgb_0, rgb_720);

    let rgb_neg = hsv_to_rgb(-60.0, 1.0, 1.0);
    let rgb_pos = hsv_to_rgb(300.0, 1.0, 1.0);
    assert_eq!(rgb_neg, rgb_pos);
}

#[test]
fn tier2_r5_palette_deduplication_delta_e() {
    let mut palette = DynamicPalette::new(16);
    // La bibliothèque mesure le Delta-E en CIE76 (perceptuel) : ces deux gris
    // sont distants d'environ 0.71, donc on élargit le seuil de déduplication.
    palette.delta_e_threshold = 1.0;
    let c1 = [0.500, 0.500, 0.500];
    let c2 = [0.505, 0.502, 0.498];

    assert!(palette.insert(c1)); // New
    assert!(!palette.insert(c2)); // Deduplicated
    assert_eq!(palette.len(), 1);
}

#[test]
fn tier2_r5_loupe_canvas_boundary_sampling() {
    let w = 10u32;
    let h = 10u32;
    let canvas = vec![255u8; (w * h * 4) as usize];

    // Out of bounds negative coordinates clamp safely
    let s_neg = sample_pixel(&canvas, w, h, -10, -50);
    assert_eq!(s_neg, [1.0, 1.0, 1.0]);

    // Out of bounds positive coordinates clamp safely
    let s_pos = sample_pixel(&canvas, w, h, 100, 200);
    assert_eq!(s_pos, [1.0, 1.0, 1.0]);
}

#[test]
fn tier2_r5_palette_identical_color_spam() {
    let mut palette = DynamicPalette::new(16);
    let red = [1.0, 0.0, 0.0];
    for _ in 0..20 {
        palette.insert(red);
    }
    assert_eq!(palette.len(), 1);
}

// --- R6: Format .agd & Plein Écran Tab ---

#[test]
fn tier2_r6_agd_corrupted_magic() {
    let mut corrupted = b"BAD1".to_vec();
    corrupted.extend_from_slice(&[0u8; 32]);
    let result = load_agd(&corrupted);
    assert!(result.is_err(), "Header corrompu doit renvoyer Err");
}

#[test]
fn tier2_r6_agd_truncated_stream() {
    let project = AgdProject {
        width: 10,
        height: 10,
        layers: vec![AgdLayer {
            name: "L".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: vec![128; 10 * 10 * 4],
            mask: None,
        }],
    };
    let mut bytes = save_agd(&project).expect("Sérialisation AGD");
    bytes.truncate(bytes.len() - 10); // Truncate zlib stream

    let result = load_agd(&bytes);
    assert!(result.is_err(), "Stream tronqué doit échouer gracieusement");

    // Adversarial: Untrusted huge layer_count must return Err instead of OOM abort
    let mut oom_bytes = Vec::new();
    oom_bytes.extend_from_slice(b"AGD1");
    oom_bytes.extend_from_slice(&1u32.to_le_bytes());
    oom_bytes.extend_from_slice(&100u32.to_le_bytes());
    oom_bytes.extend_from_slice(&100u32.to_le_bytes());
    oom_bytes.extend_from_slice(&u32::MAX.to_le_bytes()); // 4.29 billion layers
    assert!(
        load_agd(&oom_bytes).is_err(),
        "layer_count démesuré doit renvoyer Err"
    );

    // Adversarial: Extreme dimensions overflow must return Err without panicking
    let mut overflow_bytes = Vec::new();
    overflow_bytes.extend_from_slice(b"AGD1");
    overflow_bytes.extend_from_slice(&1u32.to_le_bytes());
    overflow_bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    overflow_bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    overflow_bytes.extend_from_slice(&0u32.to_le_bytes());
    // Les dimensions hors limite sont rejetées par project::load_agd (MAX_PROJECT_DIMENSION).
    assert!(load_agd(&overflow_bytes).is_err());
}

#[test]
fn tier2_r6_agd_empty_layers() {
    let project = AgdProject {
        width: 100,
        height: 100,
        layers: Vec::new(),
    };
    let bytes = save_agd(&project).expect("Sérialisation AGD");
    let loaded = load_agd(&bytes).expect("0 layers est valide");
    assert_eq!(loaded.layers.len(), 0);
}

#[test]
fn tier2_r6_agd_large_canvas_dimensions() {
    let project = AgdProject {
        width: 4096,
        height: 4096,
        layers: Vec::new(),
    };
    let bytes = save_agd(&project).expect("Sérialisation AGD");
    let loaded = load_agd(&bytes).expect("Dimensions 4096 valide");
    assert_eq!(loaded.width, 4096);
    assert_eq!(loaded.height, 4096);
}

#[test]
fn tier2_r6_tab_toggle_rapid_presses() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] tier2_r6_tab_toggle_rapid_presses: pas de contexte WGPU headless.");
        return;
    };

    let mut app = DrawingApp::new(device, queue, 16, 16);
    for _ in 0..10 {
        app.toggle_fullscreen();
    }
    assert!(!app.is_fullscreen(), "10 toggles retourne à l'état initial");

    app.toggle_fullscreen();
    assert!(app.is_fullscreen(), "11e toggle bascule en plein écran");
}

// =========================================================================
// TIER 3: CROSS-FEATURE COMBINATIONS (Pairwise Coverage >= 6 tests)
// =========================================================================

#[test]
fn tier3_pairwise_r1_r2_stroke_spline_with_textured_brush() {
    let mut settings = BrushSettings::default();
    BrushType::Pencil.apply_preset(&mut settings);
    assert_eq!(settings.brush_type, BrushType::Pencil);
    assert_eq!(settings.hardness, 0.95);

    let p0 = [0.0, 0.0];
    let p1 = [10.0, 10.0];
    let p2 = [50.0, 80.0];
    let p3 = [100.0, 120.0];

    // Spline interpolation generating oriented dabs
    let t = 0.5f32;
    let pos = catmull_rom(p0, p1, p2, p3, t);
    let deriv = catmull_rom_derivative(p0, p1, p2, p3, t);
    let theta = compute_tangent_angle(deriv[0], deriv[1], 0.0);

    let dab = DabInstance {
        position: pos,
        radius: settings.size * 0.5,
        hardness: settings.hardness,
        color: settings.color,
        angle: theta,
        brush_type: settings.brush_type as u32,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    };

    assert_eq!(dab.brush_type, 1); // Pencil
    assert!(dab.angle.is_finite());
}

#[test]
fn tier3_pairwise_r1_r3_stabilized_stroke_dirty_rect_undo() {
    let mut interp = StrokeInterpolator::new();
    let w = 200u32;
    let h = 200u32;
    let mut canvas = vec![255u8; (w * h * 4) as usize];

    // Stabilized input points
    let p1 = interp.filter_position([50.0, 50.0], 0.5);
    let p2 = interp.filter_position([80.0, 80.0], 0.5);

    let dabs = [
        DabInstance {
            position: p1,
            radius: 10.0,
            hardness: 0.8,
            color: [0.0, 0.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 0,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
        DabInstance {
            position: p2,
            radius: 10.0,
            hardness: 0.8,
            color: [0.0, 0.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 0,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
    ];

    let dirty = DirtyRect::from_dabs_exact(&dabs, w, h).expect("DirtyRect calculé");
    let pre_sub = dirty.extract_subtexture(&canvas, w, h);

    // Modify canvas
    for y in dirty.y..(dirty.y + dirty.height) {
        for x in dirty.x..(dirty.x + dirty.width) {
            let idx = ((y * w + x) * 4) as usize;
            canvas[idx..idx + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }

    // Undo restaure l'instantané RGBA8 de la zone sale.
    dirty.restore_subtexture(&mut canvas, w, h, &pre_sub);
    assert_eq!(canvas, vec![255u8; (w * h * 4) as usize]);
}

#[test]
fn tier3_pairwise_r2_r4_textured_dab_blend_mode_compositing() {
    let mut settings = BrushSettings::default();
    BrushType::Airbrush.apply_preset(&mut settings);
    assert_eq!(settings.hardness, 0.0);
    assert_eq!(settings.opacity, 0.30);

    let base_layer = [1.0f32, 0.5, 0.5, 1.0];
    let brush_color = [0.0f32, 0.5, 1.0, 1.0];

    // Multiply blend mode with Airbrush opacity
    let comp = composite_straight(
        BlendMode::Multiply,
        base_layer,
        brush_color,
        settings.opacity,
    );
    assert!(comp[0] < base_layer[0]); // Shading effect
}

#[test]
fn tier3_pairwise_r3_r4_layer_reorder_with_blend_mode_undo() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!(
            "[SKIP] tier3_pairwise_r3_r4_layer_reorder_with_blend_mode_undo: pas de contexte WGPU headless."
        );
        return;
    };

    let mut canvas = Canvas::new(device, queue, 20, 20);
    canvas.layers[0].name = "L0".to_string();
    let layer_idx = canvas.add_layer(device, queue, "L1".to_string());
    let old_mode = canvas.layers[layer_idx].blend_mode;
    let new_mode = LayerBlendMode::Multiply;

    // Change blend mode
    canvas.layers[layer_idx].set_blend_mode(queue, new_mode);
    canvas.push_undo_action(UndoAction::LayerBlendModeChanged {
        layer_idx,
        old_mode,
        new_mode,
    });

    // Reorder layers
    canvas.layers.swap(0, layer_idx);
    canvas.push_undo_action(UndoAction::LayerOrderChanged {
        from_idx: 0,
        to_idx: layer_idx,
    });

    assert_eq!(canvas.layers[0].name, "L1");
    assert_eq!(canvas.layers[0].blend_mode, new_mode);

    // Undo 1: Reorder
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[0].name, "L0");

    // Undo 2: Blend mode
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[layer_idx].blend_mode, old_mode);

    // Redo both actions
    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers[layer_idx].blend_mode, new_mode);
    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers[0].name, "L1");
}

#[test]
fn tier3_pairwise_r4_r6_multi_layer_blend_modes_agd_roundtrip() {
    let project = AgdProject {
        width: 32,
        height: 32,
        layers: vec![
            AgdLayer {
                name: "Base".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: BlendMode::Normal.as_u32(),
                pixels: vec![255; 32 * 32 * 4],
                mask: None,
            },
            AgdLayer {
                name: "Ombres".to_string(),
                visible: true,
                opacity: 0.75,
                blend_mode: BlendMode::Multiply.as_u32(),
                pixels: vec![100; 32 * 32 * 4],
                mask: None,
            },
            AgdLayer {
                name: "Lumières".to_string(),
                visible: true,
                opacity: 0.50,
                blend_mode: BlendMode::Screen.as_u32(),
                pixels: vec![180; 32 * 32 * 4],
                mask: None,
            },
            AgdLayer {
                name: "Contraste".to_string(),
                visible: true,
                opacity: 0.90,
                blend_mode: BlendMode::Overlay.as_u32(),
                pixels: vec![140; 32 * 32 * 4],
                mask: None,
            },
        ],
    };

    let bytes = save_agd(&project).expect("Sérialisation AGD");
    let loaded = load_agd(&bytes).expect("Projet AGD chargé avec succès");
    assert_eq!(loaded.layers.len(), 4);
    assert_eq!(loaded.layers[0].blend_mode, BlendMode::Normal.as_u32());
    assert_eq!(loaded.layers[1].blend_mode, BlendMode::Multiply.as_u32());
    assert_eq!(loaded.layers[2].blend_mode, BlendMode::Screen.as_u32());
    assert_eq!(loaded.layers[3].blend_mode, BlendMode::Overlay.as_u32());
}

#[test]
fn tier3_pairwise_r5_r1_hsv_picked_color_applied_to_brush_stroke() {
    // Pick color from HSV wheel
    let hsv = [210.0f32, 0.85, 0.90];
    let rgb = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);

    let settings = BrushSettings {
        color: [rgb[0], rgb[1], rgb[2], 1.0],
        ..Default::default()
    };

    // Generate spline stroke
    let p0 = [10.0, 10.0];
    let p1 = [20.0, 30.0];
    let p2 = [60.0, 70.0];
    let p3 = [80.0, 90.0];

    let dab_pos = catmull_rom(p0, p1, p2, p3, 0.5);
    let dab = DabInstance {
        position: dab_pos,
        radius: settings.size * 0.5,
        hardness: settings.hardness,
        color: settings.color,
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    };

    assert_eq!(dab.color[0], rgb[0]);
    assert_eq!(dab.color[1], rgb[1]);
    assert_eq!(dab.color[2], rgb[2]);
}

// =========================================================================
// TIER 4: REAL-WORLD APPLICATION SCENARIOS (>= 5 multi-feature workflows)
// =========================================================================

#[test]
fn tier4_scenario_digital_inking_workflow() {
    // 1. Artist selects deep black ink via HSV
    let ink_rgb = hsv_to_rgb(0.0, 0.0, 0.05);

    // 2. Selects InkPen brush preset
    let mut brush = BrushSettings::default();
    BrushType::InkPen.apply_preset(&mut brush);
    brush.color = [ink_rgb[0], ink_rgb[1], ink_rgb[2], 1.0];
    brush.stabilization = 0.80; // 80% calligraphic stabilization

    // 3. Simulates inking stroke
    let mut interp = StrokeInterpolator::new();
    let w = 400u32;
    let h = 400u32;
    let mut canvas = vec![255u8; (w * h * 4) as usize];

    let _p0 = interp.filter_position([100.0, 100.0], brush.stabilization);
    let p1 = interp.filter_position([150.0, 200.0], brush.stabilization);
    let p2 = interp.filter_position([250.0, 250.0], brush.stabilization);
    let _p3 = interp.filter_position([300.0, 200.0], brush.stabilization);

    let dabs = [
        DabInstance {
            position: p1,
            radius: 4.0,
            hardness: brush.hardness,
            color: brush.color,
            angle: 0.5,
            brush_type: brush.brush_type as u32,
            tilt: [0.1, -0.2],
            erase: 0,
            _pad: [0, 0, 0],
        },
        DabInstance {
            position: p2,
            radius: 5.0,
            hardness: brush.hardness,
            color: brush.color,
            angle: 0.6,
            brush_type: brush.brush_type as u32,
            tilt: [0.1, -0.2],
            erase: 0,
            _pad: [0, 0, 0],
        },
    ];

    let dirty = DirtyRect::from_dabs_exact(&dabs, w, h).expect("DirtyRect");
    let pre_sub = dirty.extract_subtexture(&canvas, w, h);
    assert!(!pre_sub.is_empty(), "Instantané undo non vide");

    // 4. Mistake made, trigger undo via the library snapshot helper.
    dirty.restore_subtexture(&mut canvas, w, h, &pre_sub);
    assert_eq!(canvas, vec![255u8; (w * h * 4) as usize]);
}

#[test]
fn tier4_scenario_watercolor_shading_compositing() {
    let mut stack = LayerStack::new(100, 100);

    // Layer 0: Base wash layer with Standard brush
    let l0_idx = stack.add_layer("Wash Layer", BlendMode::Normal, 1.0);
    // Fill with pale peach wash
    for i in 0..(100 * 100) {
        let base = i * 4;
        stack.layers[l0_idx].pixels[base..base + 4].copy_from_slice(&[255, 220, 200, 255]);
    }

    // Layer 1: Duplicate layer for Multiply shading
    let l1_idx = stack.duplicate(l0_idx).expect("Duplication réussie");
    stack.layers[l1_idx].name = "Shading (Multiply)".to_string();
    stack.layers[l1_idx].blend_mode = BlendMode::Multiply;
    stack.layers[l1_idx].opacity = 0.5;

    // Apply shading with Airbrush at 30% opacity
    for i in 0..(100 * 100) {
        let base = i * 4;
        stack.layers[l1_idx].pixels[base..base + 4].copy_from_slice(&[100, 150, 200, 255]);
    }

    // Composite stack
    let final_comp = stack.composite();

    // Sample overlapping color with Loupe (pipette)
    let sampled = sample_pixel(&final_comp, 100, 100, 50, 50);
    assert!(sampled[0] < 255.0 / 255.0); // Shaded darker via Multiply
    assert!(sampled[0] > 0.0);
}

#[test]
fn tier4_scenario_multi_layer_project_lifecycle() {
    let w = 64u32;
    let h = 64u32;
    let mut stack = LayerStack::new(w, h);

    // 1. Create 3 layers
    let _ = stack.add_layer("Sketch", BlendMode::Normal, 0.7);
    let _ = stack.add_layer("Lineart", BlendMode::Multiply, 1.0);
    let _ = stack.add_layer("Colors", BlendMode::Screen, 0.8);
    assert_eq!(stack.layers.len(), 3);

    // Fill some pixels
    stack.layers[1].pixels[0..4].copy_from_slice(&[50, 50, 50, 255]);

    // 2. Reorder layers
    stack.move_down(2); // Colors moves below Lineart

    // 3. Save to .agd
    let agd_proj = AgdProject {
        width: w,
        height: h,
        layers: stack
            .layers
            .iter()
            .map(|l| AgdLayer {
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                blend_mode: l.blend_mode.as_u32(),
                pixels: l.pixels.clone(),
                mask: None,
            })
            .collect(),
    };
    let agd_bytes = save_agd(&agd_proj).expect("Sérialisation AGD");

    // 4. Export PNG
    let comp = stack.composite();
    let img = image::ImageBuffer::<image::Rgba<u8>, Vec<u8>>::from_raw(w, h, comp)
        .expect("Buffer RGBA compatible");
    let mut png_bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut png_bytes),
        image::ImageFormat::Png,
    )
    .expect("Export PNG réussi");
    assert_eq!(&png_bytes[0..8], b"\x89PNG\r\n\x1a\n");

    // 5. Reload .agd and verify byte parity
    let reloaded = load_agd(&agd_bytes).expect("Rechargement .agd");
    assert_eq!(reloaded.layers.len(), 3);
    assert_eq!(reloaded.layers[1].name, "Colors");
    assert_eq!(reloaded.layers[2].name, "Lineart");
    assert_eq!(reloaded.layers[2].pixels[0..4], [50, 50, 50, 255]);
}

#[test]
fn tier4_scenario_palette_curation_and_sketching() {
    // 1. Curate palette from reference colors
    let mut palette = DynamicPalette::new(16);
    let ref_hues = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0];
    for &h in &ref_hues {
        palette.insert(hsv_to_rgb(h, 0.8, 0.9));
    }
    assert_eq!(palette.len(), 8);

    // Try adding near-duplicate color -> deduplicated (Delta-E CIE76 ~= 0.45)
    palette.delta_e_threshold = 0.5;
    let near_dup = hsv_to_rgb(0.5, 0.8, 0.9);
    assert!(!palette.insert(near_dup));
    assert_eq!(palette.len(), 8);

    // 2. Select Pencil brush
    let mut brush = BrushSettings::default();
    BrushType::Pencil.apply_preset(&mut brush);

    // 3. Toggle fullscreen for distraction-free sketching
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!(
            "[SKIP] tier4_scenario_palette_curation_and_sketching: pas de contexte WGPU headless."
        );
        return;
    };
    let mut app = DrawingApp::new(device, queue, 16, 16);
    app.toggle_fullscreen();
    assert!(app.is_fullscreen());

    // 4. Sketch with Catmull-Rom smoothing
    let stroke_pt = catmull_rom([0.0, 0.0], [10.0, 20.0], [40.0, 50.0], [80.0, 60.0], 0.5);
    assert!(stroke_pt[0] > 10.0 && stroke_pt[0] < 40.0);

    // 5. Restore UI
    app.toggle_fullscreen();
    assert!(!app.is_fullscreen());
}

#[test]
fn tier4_scenario_full_production_resilience_test() {
    // End-to-end stress test combining all 6 features:
    // 1. Five brush presets & S-Pen tilt modulation
    for preset in [
        BrushType::Standard,
        BrushType::Pencil,
        BrushType::InkPen,
        BrushType::Airbrush,
        BrushType::Marker,
    ] {
        let mut settings = BrushSettings::default();
        preset.apply_preset(&mut settings);
        let tilt_factor = tilt_modulation_factor([0.5, -0.7]);
        assert!(tilt_factor >= 1.0);
    }

    // 2. Catmull-Rom spline and angular tangent
    let p0 = [10.0, 10.0];
    let p1 = [20.0, 30.0];
    let p2 = [70.0, 80.0];
    let p3 = [120.0, 130.0];
    let pt = catmull_rom(p0, p1, p2, p3, 0.75);
    let deriv = catmull_rom_derivative(p0, p1, p2, p3, 0.75);
    let theta = compute_tangent_angle(deriv[0], deriv[1], 0.0);
    assert!(theta.is_finite());

    // 3. Layer stack and 5 blend modes
    let mut stack = LayerStack::new(64, 64);
    stack.add_layer("L_Normal", BlendMode::Normal, 1.0);
    stack.add_layer("L_Multiply", BlendMode::Multiply, 0.8);
    stack.add_layer("L_Screen", BlendMode::Screen, 0.6);
    stack.add_layer("L_Overlay", BlendMode::Overlay, 0.7);
    stack.add_layer("L_Add", BlendMode::Add, 0.5);
    assert_eq!(stack.layers.len(), 5);

    // 4. Dirty-rect Undo/Redo
    let dabs = [DabInstance {
        position: pt,
        radius: 8.0,
        hardness: 0.8,
        color: [0.5, 0.5, 0.5, 1.0],
        angle: theta,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    let dirty = DirtyRect::from_dabs_exact(&dabs, 64, 64).expect("DirtyRect");
    let pre_sub = dirty.extract_subtexture(&stack.layers[0].pixels, 64, 64);
    assert!(!pre_sub.is_empty(), "Instantané undo disponible");

    // 5. Dynamic palette and loupe
    let mut palette = DynamicPalette::new(16);
    for h in (0..360).step_by(20) {
        palette.insert(hsv_to_rgb(h as f32, 0.9, 0.9));
    }
    assert_eq!(palette.len(), 16);

    // 6. Corrupted AGD recovery & valid AGD roundtrip
    let bad_data = b"NOT_AN_AGD_FILE".to_vec();
    assert!(load_agd(&bad_data).is_err());

    let valid_proj = AgdProject {
        width: 64,
        height: 64,
        layers: stack
            .layers
            .iter()
            .map(|l| AgdLayer {
                name: l.name.clone(),
                visible: l.visible,
                opacity: l.opacity,
                blend_mode: l.blend_mode.as_u32(),
                pixels: l.pixels.clone(),
                mask: None,
            })
            .collect(),
    };
    let saved = save_agd(&valid_proj).expect("Sérialisation AGD");
    let loaded = load_agd(&saved).expect("Chargement réussi");
    assert_eq!(loaded.layers.len(), 5);
}

// --- Phase 2a : cohérence CPU / GPU du fusion + écrêtage ---

#[test]
fn tier2_r4_phase2a_gpu_cpu_blend_and_clipping_match() {
    let (device, queue) = match pollster::block_on(async {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .ok()?;
        adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()
    }) {
        Some(pair) => pair,
        None => {
            eprintln!("[SKIP] pas de contexte WGPU headless pour la cohérence CPU/GPU");
            return;
        }
    };

    const W: u32 = 64; // 64 * 4 = 256 : alignement write_texture
    const H: u32 = 8;

    let mut canvas = canvas::Canvas::new(&device, &queue, W, H);
    canvas.add_layer(&device, &queue, "Masque".to_string());

    let mut background = vec![255u8; (W * H * 4) as usize];
    let mut mask = vec![0u8; (W * H * 4) as usize];
    let mut top = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let at = ((y * W + x) * 4) as usize;
            mask[at..at + 4].copy_from_slice(&[255, 255, 255, if x < W / 2 { 255 } else { 0 }]);
            top[at..at + 4].copy_from_slice(&[220, 40, 30, 255]);
        }
    }

    let upload = |layer: &layer::Layer, pixels: &[u8], queue: &wgpu::Queue| {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(W * 4),
                rows_per_image: Some(H),
            },
            wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
        );
    };
    upload(&canvas.layers[0], &background, &queue);
    upload(&canvas.layers[1], &mask, &queue);
    upload(&canvas.layers[2], &top, &queue);
    background.fill(0);
    mask.fill(0);
    top.fill(0);

    for mode_id in 0..=12u32 {
        let mode = BlendMode::from_u32(mode_id);
        canvas.layers[2].set_blend_mode(&queue, LayerBlendMode::from_u32(mode_id));
        canvas.layers[2].set_clipping(&queue, true);
        canvas.composite(&queue, &device);
        let gpu = canvas
            .read_texture_pixels(&device, &queue, &canvas.composite_texture)
            .expect("lecture du composite GPU");

        let mut stack = LayerStack::new(W, H);
        stack.add_layer("Fond", BlendMode::Normal, 1.0);
        stack.add_layer("Masque", BlendMode::Normal, 1.0);
        stack.add_layer("Haut", mode, 1.0);
        stack.layers[0].pixels = vec![255u8; (W * H * 4) as usize];
        for y in 0..H {
            for x in 0..W {
                let at = ((y * W + x) * 4) as usize;
                stack.layers[1].pixels[at..at + 4].copy_from_slice(&[
                    255,
                    255,
                    255,
                    if x < W / 2 { 255 } else { 0 },
                ]);
                stack.layers[2].pixels[at..at + 4].copy_from_slice(&[220, 40, 30, 255]);
            }
        }
        stack.layers[2].clipping = true;
        let cpu = stack.composite();

        for (i, (g, c)) in gpu.iter().zip(cpu.iter()).enumerate() {
            assert!(
                i % 4 == 3 || (i32::from(*g) - i32::from(*c)).abs() <= 3,
                "mode {:?}, canal {} : GPU {} vs CPU {}",
                mode,
                i,
                g,
                c
            );
        }
    }
}

#[test]
fn clipped_antialiased_edge_stays_bright_and_matches_cpu() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] pas de contexte WGPU headless pour le bord écrêté");
        return;
    };

    const W: u32 = 64;
    const H: u32 = 8;
    let mut canvas = Canvas::new(device, queue, W, H);
    canvas.add_layer(device, queue, "Bord antialiased".to_string());

    let mut lower = vec![0u8; (W * H * 4) as usize];
    let mut top = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        for x in 0..W {
            let at = ((y * W + x) * 4) as usize;
            lower[at..at + 4].copy_from_slice(&[255, 255, 255, 128]);
            top[at..at + 4].copy_from_slice(&[220, 40, 30, 255]);
        }
    }

    let upload = |layer: &layer::Layer, pixels: &[u8]| {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(W * 4),
                rows_per_image: Some(H),
            },
            wgpu::Extent3d {
                width: W,
                height: H,
                depth_or_array_layers: 1,
            },
        );
    };
    upload(&canvas.layers[1], &lower);
    upload(&canvas.layers[2], &top);
    canvas.layers[2].set_clipping(queue, true);
    canvas.composite(queue, device);

    let gpu = canvas
        .read_texture_pixels(device, queue, &canvas.composite_texture)
        .expect("lecture du composite GPU");

    let mut stack = LayerStack::new(W, H);
    stack.add_layer("Fond", BlendMode::Normal, 1.0);
    stack.add_layer("Bord antialiased", BlendMode::Normal, 1.0);
    stack.add_layer("Haut", BlendMode::Normal, 1.0);
    stack.layers[0].pixels.fill(255);
    stack.layers[1].pixels = lower;
    stack.layers[2].pixels = top;
    stack.layers[2].clipping = true;
    let cpu = stack.composite();

    // Sans compensation, le vert du bord montait à ~147 et le Rouge restait
    // dilué par le fond blanc. Avec la courbe, le bord reste bien rouge (~93).
    const EXPECTED_GREEN: u8 = 93;
    for i in 0..(W * H) as usize {
        let at = i * 4;
        assert!(
            (i32::from(gpu[at + 1]) - i32::from(EXPECTED_GREEN)).abs() <= 4,
            "bord GPU mal compensé : vert {} au lieu de {}",
            gpu[at + 1],
            EXPECTED_GREEN
        );
        for channel in 0..3 {
            assert!(
                (i32::from(gpu[at + channel]) - i32::from(cpu[at + channel])).abs() <= 3,
                "pixel {}, canal {} : GPU {} vs CPU {}",
                i,
                channel,
                gpu[at + channel],
                cpu[at + channel]
            );
        }
    }
}
