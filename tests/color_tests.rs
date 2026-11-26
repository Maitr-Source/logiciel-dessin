//! Unit and Integration Tests for Milestone 5:
//! HSV Color Tools, Alt Pipette Loupe & Tab Fullscreen Mode (R5, R6)
//! Command: cargo test --test color_tests

#![allow(dead_code, unused_imports)]

use logiciel_dessin::{
    app, blend, brush, canvas, color, layer, logo, project, selection, transform,
};

mod common;

use app::{ActiveTool, DrawingApp};
use canvas::Canvas;
use color::*;

// =========================================================================
// 1. Tests HSV <-> RGB Math, Primaries, Secondaries, Achromatic & Boundaries
// =========================================================================

#[test]
fn test_hsv_to_rgb_primary_colors() {
    let eps = 1e-4;

    // Pure Red: 0 deg and 360 deg
    let red0 = hsv_to_rgb(0.0, 1.0, 1.0);
    assert!((red0[0] - 1.0).abs() < eps && red0[1].abs() < eps && red0[2].abs() < eps);

    let red360 = hsv_to_rgb(360.0, 1.0, 1.0);
    assert!((red360[0] - 1.0).abs() < eps && red360[1].abs() < eps && red360[2].abs() < eps);

    // Pure Green: 120 deg
    let green = hsv_to_rgb(120.0, 1.0, 1.0);
    assert!(green[0].abs() < eps && (green[1] - 1.0).abs() < eps && green[2].abs() < eps);

    // Pure Blue: 240 deg
    let blue = hsv_to_rgb(240.0, 1.0, 1.0);
    assert!(blue[0].abs() < eps && blue[1].abs() < eps && (blue[2] - 1.0).abs() < eps);
}

#[test]
fn test_hsv_to_rgb_secondary_colors() {
    let eps = 1e-4;

    // Yellow: 60 deg
    let yellow = hsv_to_rgb(60.0, 1.0, 1.0);
    assert!(
        (yellow[0] - 1.0).abs() < eps && (yellow[1] - 1.0).abs() < eps && yellow[2].abs() < eps
    );

    // Cyan: 180 deg
    let cyan = hsv_to_rgb(180.0, 1.0, 1.0);
    assert!(cyan[0].abs() < eps && (cyan[1] - 1.0).abs() < eps && (cyan[2] - 1.0).abs() < eps);

    // Magenta: 300 deg
    let magenta = hsv_to_rgb(300.0, 1.0, 1.0);
    assert!(
        (magenta[0] - 1.0).abs() < eps && magenta[1].abs() < eps && (magenta[2] - 1.0).abs() < eps
    );
}

#[test]
fn test_hsv_achromatic_and_extremes() {
    let eps = 1e-4;

    // Pure Black (V = 0.0, any H and S)
    for hue in [0.0, 45.0, 90.0, 180.0, 270.0, 359.0] {
        let black = hsv_to_rgb(hue, 0.8, 0.0);
        assert!(black[0].abs() < eps && black[1].abs() < eps && black[2].abs() < eps);
    }

    // Pure White (S = 0.0, V = 1.0)
    for hue in [0.0, 60.0, 120.0, 240.0] {
        let white = hsv_to_rgb(hue, 0.0, 1.0);
        assert!(
            (white[0] - 1.0).abs() < eps
                && (white[1] - 1.0).abs() < eps
                && (white[2] - 1.0).abs() < eps
        );
    }

    // Grayscale values (S = 0.0)
    for v in [0.25, 0.50, 0.75] {
        let gray = hsv_to_rgb(150.0, 0.0, v);
        assert!(
            (gray[0] - v).abs() < eps && (gray[1] - v).abs() < eps && (gray[2] - v).abs() < eps
        );
    }

    // Negative Hue wrap-around
    let neg_hue = hsv_to_rgb(-60.0, 1.0, 1.0);
    let pos_hue = hsv_to_rgb(300.0, 1.0, 1.0);
    assert!((neg_hue[0] - pos_hue[0]).abs() < eps);
    assert!((neg_hue[1] - pos_hue[1]).abs() < eps);
    assert!((neg_hue[2] - pos_hue[2]).abs() < eps);

    // Hue > 360 deg wrap-around
    let wrap_hue = hsv_to_rgb(720.0 + 120.0, 1.0, 1.0);
    let direct_green = hsv_to_rgb(120.0, 1.0, 1.0);
    assert!((wrap_hue[0] - direct_green[0]).abs() < eps);
    assert!((wrap_hue[1] - direct_green[1]).abs() < eps);
    assert!((wrap_hue[2] - direct_green[2]).abs() < eps);
}

#[test]
fn test_rgb_to_hsv_and_roundtrip() {
    let eps = 1e-3;

    let test_colors = [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 1.0, 0.0],
        [0.0, 1.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 1.0, 1.0],
        [0.0, 0.0, 0.0],
        [0.85, 0.20, 0.35],
        [0.10, 0.80, 0.60],
        [0.45, 0.15, 0.90],
        [0.95, 0.85, 0.10],
        [0.33, 0.66, 0.99],
    ];

    for orig_rgb in test_colors {
        let hsv = rgb_to_hsv(orig_rgb[0], orig_rgb[1], orig_rgb[2]);
        assert!(
            hsv[0] >= 0.0 && hsv[0] < 360.0,
            "Hue must be in [0, 360), got {}",
            hsv[0]
        );
        assert!(
            hsv[1] >= 0.0 && hsv[1] <= 1.0,
            "Saturation must be in [0, 1], got {}",
            hsv[1]
        );
        assert!(
            hsv[2] >= 0.0 && hsv[2] <= 1.0,
            "Value must be in [0, 1], got {}",
            hsv[2]
        );

        let recovered_rgb = hsv_to_rgb(hsv[0], hsv[1], hsv[2]);
        let d_e = delta_e_cie76(orig_rgb, recovered_rgb);
        assert!(
            d_e < eps,
            "Roundtrip Delta-E ({}) trop élevé pour {:?} -> HSV {:?} -> {:?}",
            d_e,
            orig_rgb,
            hsv,
            recovered_rgb
        );
    }
}

// =========================================================================
// 2. Tests Delta-E Metric
// =========================================================================

#[test]
fn test_delta_e_cie76_distance() {
    let c1 = [0.2, 0.4, 0.6];
    let c2 = [0.2, 0.4, 0.6];
    assert_eq!(delta_e_cie76(c1, c2), 0.0);

    let red = [1.0, 0.0, 0.0];
    let black = [0.0, 0.0, 0.0];
    // CIE76 : Lab(rouge) ~= (53.24, 80.09, 67.20), donc dE ~= 117.33
    // (et non plus la distance RGB 1.0).
    assert!((delta_e_cie76(red, black) - 117.3271).abs() < 0.01);

    // Symétrie : d(A, B) == d(B, A)
    let c_a = [0.1, 0.8, 0.3];
    let c_b = [0.7, 0.2, 0.9];
    assert!((delta_e_cie76(c_a, c_b) - delta_e_cie76(c_b, c_a)).abs() < 1e-6);

    // L'ancien alias conserve exactement la nouvelle métrique perceptuelle.
    #[allow(deprecated)]
    {
        assert!((delta_e_rgb(c_a, c_b) - delta_e_cie76(c_a, c_b)).abs() < 1e-6);
    }
}

#[test]
fn test_delta_e_cie76_black_white_and_primaries() {
    let black = [0.0, 0.0, 0.0];
    let white = [1.0, 1.0, 1.0];
    assert!((delta_e_cie76(black, white) - 100.0).abs() < 0.01);

    let red = [1.0, 0.0, 0.0];
    assert_eq!(delta_e_cie76(red, red), 0.0);

    let blue = [0.0, 0.0, 1.0];
    let yellow = [1.0, 1.0, 0.0];
    let light_green = [0.5, 1.0, 0.5];
    assert!(
        delta_e_cie76(blue, yellow) > delta_e_cie76(red, light_green),
        "bleu/jaune doit être plus éloigné que rouge/vert clair"
    );
}

// =========================================================================
// 3. Tests DynamicPalette (Capacity 16, LRU Promotion, Delta-E Deduplication)
// =========================================================================

#[test]
fn test_dynamic_palette_default_initialization() {
    let palette = DynamicPalette::new_default();
    assert_eq!(palette.len(), 16);
    assert_eq!(palette.capacity, 16);
    assert!(!palette.is_empty());

    // Verify all 16 colors are distinct
    for i in 0..palette.len() {
        for j in (i + 1)..palette.len() {
            let dist = delta_e_cie76(palette.colors[i], palette.colors[j]);
            assert!(
                dist > 0.05,
                "Default palette contains duplicates: index {} and {}",
                i,
                j
            );
        }
    }
}

#[test]
fn test_dynamic_palette_capacity_bounding() {
    let mut palette = DynamicPalette::new(16);

    for i in 0..25 {
        let v = i as f32 / 30.0;
        let col = [v, 1.0 - v, (v * 2.0) % 1.0];
        palette.insert(col);
        assert!(
            palette.len() <= 16,
            "Capacity exceeded: len={}",
            palette.len()
        );
    }

    assert_eq!(palette.len(), 16);
}

#[test]
fn test_dynamic_palette_lru_promotion() {
    let mut palette = DynamicPalette::new(16);

    // Insert 4 distinct colors
    let c0 = [0.1, 0.1, 0.1];
    let c1 = [0.2, 0.2, 0.2];
    let c2 = [0.3, 0.3, 0.3];
    let c3 = [0.4, 0.4, 0.4];

    palette.insert(c0);
    palette.insert(c1);
    palette.insert(c2);
    palette.insert(c3);

    assert_eq!(palette.colors[0], c3);
    assert_eq!(palette.colors[1], c2);
    assert_eq!(palette.colors[2], c1);
    assert_eq!(palette.colors[3], c0);

    // Re-insert c1: should be promoted to front (MRU), length unchanged
    let is_new = palette.insert(c1);
    assert!(!is_new, "Re-inserting existing color must return false");
    assert_eq!(palette.len(), 4);
    assert_eq!(palette.colors[0], c1, "c1 must be promoted to index 0");
    assert_eq!(palette.colors[1], c3);
    assert_eq!(palette.colors[2], c2);
    assert_eq!(palette.colors[3], c0);
}

#[test]
fn test_dynamic_palette_delta_e_deduplication() {
    let mut palette = DynamicPalette::new(16);

    // En Delta-E76 CIE Lab, 0.005 par canal donne ~0.4 : on resserre à 0.00005
    // pour rester sous le seuil 0.02 de la palette.
    let base_color = [0.50000, 0.50000, 0.50000];
    let close_color = [0.50005, 0.50005, 0.50005];

    let inserted_1 = palette.insert(base_color);
    assert!(inserted_1);
    assert_eq!(palette.len(), 1);

    // Insertion of close color (Delta-E < 0.02) must deduplicate and promote
    let inserted_2 = palette.insert(close_color);
    assert!(!inserted_2, "Proche Delta-E doit être dédupliquée");
    assert_eq!(palette.len(), 1, "La taille ne doit pas augmenter");
    assert_eq!(palette.colors[0], close_color);
}

#[test]
fn test_dynamic_palette_spam_protection() {
    let mut palette = DynamicPalette::new(16);
    let vibrant_red = [1.0, 0.0, 0.0];

    for _ in 0..50 {
        palette.insert(vibrant_red);
    }

    assert_eq!(
        palette.len(),
        1,
        "50 insertions identiques doivent résulter en 1 seule entrée"
    );
    assert_eq!(palette.colors[0], vibrant_red);
}

// =========================================================================
// 4. Tests Pixel Sampling & Canvas Patch Clamping
// =========================================================================

#[test]
fn test_sample_pixel_cpu() {
    let w = 4u32;
    let h = 4u32;
    let mut canvas_pixels = vec![0u8; (w * h * 4) as usize];

    // Write red pixel at (2, 1)
    let idx = ((w + 2) * 4) as usize;
    canvas_pixels[idx] = 255;
    canvas_pixels[idx + 1] = 0;
    canvas_pixels[idx + 2] = 0;
    canvas_pixels[idx + 3] = 255;

    let sampled = sample_pixel(&canvas_pixels, w, h, 2, 1);
    assert!((sampled[0] - 1.0).abs() < 1e-4);
    assert!(sampled[1].abs() < 1e-4);
    assert!(sampled[2].abs() < 1e-4);

    // Negative out of bounds clamps to (0, 0)
    let neg = sample_pixel(&canvas_pixels, w, h, -10, -20);
    assert_eq!(neg, [0.0, 0.0, 0.0]);

    // Positive out of bounds clamps to (w-1, h-1)
    let pos = sample_pixel(&canvas_pixels, w, h, 100, 200);
    assert_eq!(pos, [0.0, 0.0, 0.0]);
}

#[test]
fn test_sample_pixel_adversarial_boundaries() {
    let dummy_pixels = vec![255, 128, 64, 255]; // 1 pixel: RGBA

    // 1. width > i32::MAX as u32 or height > i32::MAX as u32 must not panic or overflow
    let large_w = u32::MAX;
    let res_large_w = sample_pixel(&dummy_pixels, large_w, 100, 0, 0);
    assert_eq!(
        res_large_w,
        [0.0, 0.0, 0.0],
        "width > i32::MAX must return black gracefully"
    );

    let large_h = u32::MAX;
    let res_large_h = sample_pixel(&dummy_pixels, 100, large_h, 0, 0);
    assert_eq!(
        res_large_h,
        [0.0, 0.0, 0.0],
        "height > i32::MAX must return black gracefully"
    );

    let bound_w = (i32::MAX as u32) + 1;
    let res_bound_w = sample_pixel(&dummy_pixels, bound_w, 10, 0, 0);
    assert_eq!(
        res_bound_w,
        [0.0, 0.0, 0.0],
        "width = i32::MAX + 1 must return black gracefully"
    );

    // 2. width == 0 or height == 0
    let res_zero_w = sample_pixel(&dummy_pixels, 0, 100, 0, 0);
    assert_eq!(res_zero_w, [0.0, 0.0, 0.0]);
    let res_zero_h = sample_pixel(&dummy_pixels, 100, 0, 0, 0);
    assert_eq!(res_zero_h, [0.0, 0.0, 0.0]);

    // 3. High-resolution canvas (40,000 x 40,000) coordinates:
    // Index arithmetic (cy * width + cx) * 4 for (39999, 39999) = 6,399,999,996 (> u32::MAX = 4,294,967,295)
    // Must execute cleanly on 64-bit usize without 32-bit overflow or panic.
    let hi_w = 40_000u32;
    let hi_h = 40_000u32;

    // Origin sampling with dummy_pixels containing pixel (0,0)
    let res_origin = sample_pixel(&dummy_pixels, hi_w, hi_h, 0, 0);
    assert!((res_origin[0] - 1.0).abs() < 1e-4);
    assert!((res_origin[1] - 128.0 / 255.0).abs() < 1e-4);
    assert!((res_origin[2] - 64.0 / 255.0).abs() < 1e-4);

    // Far corner sampling: coordinates at (39999, 39999), (50000, 50000), i32::MAX
    let res_corner = sample_pixel(&dummy_pixels, hi_w, hi_h, 39_999, 39_999);
    assert_eq!(
        res_corner,
        [0.0, 0.0, 0.0],
        "Out-of-buffer large index returns black without panic"
    );

    let res_oob_pos = sample_pixel(&dummy_pixels, hi_w, hi_h, 100_000, 200_000);
    assert_eq!(res_oob_pos, [0.0, 0.0, 0.0]);

    let res_max_i32 = sample_pixel(&dummy_pixels, hi_w, hi_h, i32::MAX, i32::MAX);
    assert_eq!(res_max_i32, [0.0, 0.0, 0.0]);

    let res_min_i32 = sample_pixel(&dummy_pixels, hi_w, hi_h, i32::MIN, i32::MIN);
    // Clamped to (0, 0)
    assert!((res_min_i32[0] - 1.0).abs() < 1e-4);
}

#[test]
fn test_canvas_sample_patch_gpu_headless() {
    let (device, queue) = match common::get_headless_gpu() {
        Some((d, q)) => (d, q),
        None => {
            eprintln!(
                "Avertissement: Pas de GPU headless disponible pour test_canvas_sample_patch_gpu_headless, test ignoré."
            );
            return;
        }
    };

    let canvas = Canvas::new(device, queue, 64, 64);

    // Initial composite texture is white base layer
    let (center_rgb, patch) = canvas
        .sample_patch(device, queue, 32.0, 32.0, 9)
        .expect("sample_patch au centre doit réussir");

    assert_eq!(
        patch.len(),
        81,
        "Un patch 9x9 doit contenir exactement 81 pixels"
    );
    // Background layer in Canvas::new is initialized to white (1.0, 1.0, 1.0)
    assert!(center_rgb[0] > 0.9 && center_rgb[1] > 0.9 && center_rgb[2] > 0.9);

    // Test edge clamping: coordinates outside canvas
    let (edge_rgb, edge_patch) = canvas
        .sample_patch(device, queue, -10.0, -10.0, 9)
        .expect("sample_patch avec coordonnées négatives doit être clampé et réussir");
    assert_eq!(edge_patch.len(), 81);
    assert!(edge_rgb[0] > 0.9);

    let (max_rgb, max_patch) = canvas
        .sample_patch(device, queue, 100.0, 100.0, 9)
        .expect("sample_patch avec coordonnées supérieures doit être clampé et réussir");
    assert_eq!(max_patch.len(), 81);
    assert!(max_rgb[0] > 0.9);

    // Degenerate size 0 returns None
    assert!(canvas.sample_patch(device, queue, 32.0, 32.0, 0).is_none());

    // Size 1 returns 1 pixel
    let (p1_rgb, p1_patch) = canvas.sample_patch(device, queue, 10.0, 10.0, 1).unwrap();
    assert_eq!(p1_patch.len(), 1);
    assert_eq!(
        p1_rgb,
        [
            p1_patch[0][0] as f32 / 255.0,
            p1_patch[0][1] as f32 / 255.0,
            p1_patch[0][2] as f32 / 255.0
        ]
    );
}

// =========================================================================
// 5. Tests Tab Fullscreen Toggle & Alt Pipette Transitions
// =========================================================================

#[test]
fn test_tab_fullscreen_toggle_state() {
    let (device, queue) = match common::get_headless_gpu() {
        Some((d, q)) => (d, q),
        None => return,
    };

    let mut app = DrawingApp::new(device, queue, 200, 200);

    // Default: ui_visible is true, is_fullscreen is false
    assert!(app.ui_visible);
    assert!(!app.is_fullscreen());

    // First Tab press: UI is hidden, full canvas drawing
    app.toggle_fullscreen();
    assert!(!app.ui_visible);
    assert!(app.is_fullscreen());

    // Second Tab press: UI is restored
    app.toggle_fullscreen();
    assert!(app.ui_visible);
    assert!(!app.is_fullscreen());

    // Rapid successive Tab presses
    for i in 0..10 {
        app.toggle_fullscreen();
        assert_eq!(app.is_fullscreen(), i % 2 == 0);
    }
}

#[test]
fn test_alt_pipette_state_workflow() {
    let (device, queue) = match common::get_headless_gpu() {
        Some((d, q)) => (d, q),
        None => return,
    };

    let mut app = DrawingApp::new(device, queue, 100, 100);
    app.brush_settings.color = [0.1, 0.2, 0.3, 1.0];
    assert!(!app.is_alt_pressed);

    // 1. User presses Alt
    app.set_alt_pressed(true, device, queue);
    assert!(app.is_alt_pressed);

    // 2. Cursor hovers over white canvas at (50, 50)
    app.update_cursor_hover([50.0, 50.0], [100.0, 100.0], device, queue);
    app.wait_for_loupe_result(device);
    assert!(
        app.loupe_data.is_some(),
        "La loupe doit contenir les données échantillonnées"
    );

    let (sampled_rgb, patch) = app.loupe_data.as_ref().unwrap();
    assert_eq!(patch.len(), 81);
    assert!(sampled_rgb[0] > 0.9 && sampled_rgb[1] > 0.9 && sampled_rgb[2] > 0.9);

    // 3. User releases Alt: color is assigned to brush, pushed to palette, active tool stays Brush
    app.set_alt_pressed(false, device, queue);
    assert!(!app.is_alt_pressed);
    assert_eq!(app.active_tool, ActiveTool::Brush);

    // Brush color is now the sampled white color
    assert!(app.brush_settings.color[0] > 0.9);
    assert!(app.brush_settings.color[1] > 0.9);
    assert!(app.brush_settings.color[2] > 0.9);

    // Color was inserted at front of dynamic palette
    assert!(app.dynamic_palette.colors[0][0] > 0.9);
}

#[test]
fn test_color_wheel_preview_does_not_touch_recent_colors() {
    let (device, queue) = match common::get_headless_gpu() {
        Some((d, q)) => (d, q),
        None => return,
    };

    let mut app = DrawingApp::new(device, queue, 64, 64);
    let before = app.dynamic_palette.colors.clone();

    // Parcours de la roue : la couleur courante suit le curseur, le nuancier
    // dynamique reste intact.
    for hue in [10.0, 90.0, 200.0, 310.0] {
        app.current_hsv = [hue, 1.0, 1.0];
        app.preview_color_from_hsv();
        assert_eq!(app.dynamic_palette.colors, before);
    }
    assert!((app.brush_settings.color[0] - 1.0).abs() < 1e-4);

    // Usage effectif : la couleur utilisée est bien enregistrée.
    let used = app.brush_settings.color;
    let mut palette = DynamicPalette::new(16);
    palette.insert([used[0], used[1], used[2]]);
    assert_eq!(palette.colors[0], [used[0], used[1], used[2]]);
}

// =========================================================================
// 6. Tests W3C Compositing & Blending Level 1 (référence CPU du shader GPU)
// =========================================================================

fn assert_close(actual: [f32; 4], expected: [f32; 4], label: &str) {
    for i in 0..4 {
        assert!(
            (actual[i] - expected[i]).abs() < 1e-5,
            "{} : composante {} attendue {}, obtenue {}",
            label,
            i,
            expected[i],
            actual[i]
        );
    }
}

#[test]
fn test_w3c_blend_channel_formulas() {
    use blend::BlendMode as Mode;

    let cb = 0.2;
    let cs = 0.7;
    let cases = [
        (blend::BlendMode::Normal, 0.7),
        (Mode::Multiply, 0.14),
        (Mode::Screen, 0.76),
        (Mode::Overlay, 0.28),
        (Mode::Add, 0.9),
        (Mode::Darken, 0.2),
        (Mode::Lighten, 0.7),
        (Mode::ColorDodge, 2.0 / 3.0),
        (Mode::ColorBurn, 0.0),
        (Mode::HardLight, 0.52),
        (Mode::SoftLight, 0.2992),
        (Mode::Difference, 0.5),
        (Mode::Exclusion, 0.62),
    ];
    for (mode, expected) in cases {
        let got = blend::blend_channel(mode, cb, cs);
        assert!(
            (got - expected).abs() < 1e-5,
            "{:?} : attendu {}, obtenu {}",
            mode,
            expected,
            got
        );
    }

    // Cas limites des divisions et de l'Overlay sur fond clair.
    assert_eq!(blend::blend_channel(Mode::ColorDodge, 0.0, 0.5), 0.0);
    assert_eq!(blend::blend_channel(Mode::ColorDodge, 0.3, 1.0), 1.0);
    assert_eq!(blend::blend_channel(Mode::ColorBurn, 1.0, 0.5), 1.0);
    assert_eq!(blend::blend_channel(Mode::ColorBurn, 0.3, 0.0), 0.0);
    assert!((blend::blend_channel(Mode::SoftLight, 0.5, 0.5) - 0.5).abs() < 1e-6);
    assert!((blend::blend_channel(Mode::Overlay, 0.8, 0.3) - 0.72).abs() < 1e-6);
    assert_eq!(blend::blend_channel(Mode::from_u32(99), cb, cs), cs);
}

#[test]
fn test_w3c_composite_straight_simple_cases() {
    use blend::BlendMode as Mode;

    let blue = [0.0, 0.0, 1.0, 1.0];
    let red = [1.0, 0.0, 0.0, 1.0];
    let black = [0.0, 0.0, 0.0, 1.0];
    let white = [1.0, 1.0, 1.0, 1.0];

    assert_close(
        blend::composite_straight(blend::BlendMode::Normal, blue, red, 1.0),
        [1.0, 0.0, 0.0, 1.0],
        "normal rouge sur bleu",
    );
    assert_close(
        blend::composite_straight(Mode::Multiply, blue, red, 1.0),
        black,
        "multiply rouge sur bleu",
    );
    assert_close(
        blend::composite_straight(Mode::Screen, black, white, 1.0),
        white,
        "screen blanc sur noir",
    );
    assert_close(
        blend::composite_straight(Mode::Screen, blue, red, 1.0),
        [1.0, 0.0, 1.0, 1.0],
        "screen rouge sur bleu",
    );
    assert_close(
        blend::composite_straight(Mode::Difference, blue, red, 1.0),
        [1.0, 0.0, 1.0, 1.0],
        "difference rouge sur bleu",
    );
    assert_close(
        blend::composite_straight(blend::BlendMode::Normal, blue, red, 0.5),
        [0.5, 0.0, 0.5, 1.0],
        "opacité 0.5",
    );

    // As = 0 : la destination est rendue telle quelle.
    assert_close(
        blend::composite_straight(Mode::Multiply, blue, [1.0, 1.0, 1.0, 0.0], 1.0),
        blue,
        "source alpha 0",
    );

    // Ab = 0 : source-over simple, Ao = As.
    let transparent = [0.0, 0.0, 0.0, 0.0];
    assert_close(
        blend::composite_straight(
            blend::BlendMode::Normal,
            transparent,
            [1.0, 0.0, 0.0, 0.5],
            1.0,
        ),
        [1.0, 0.0, 0.0, 0.5],
        "fond transparent",
    );

    // As = Ab = 0.5 : Ao = 0.75. Le rouge contribue seul (source + B) pour
    // 0.5 prémultiplié, le bleu pour 0.25 -> straight [2/3, 0, 1/3].
    let half_blue = [0.0, 0.0, 1.0, 0.5];
    let half_red = [1.0, 0.0, 0.0, 0.5];
    assert_close(
        blend::composite_straight(blend::BlendMode::Normal, half_blue, half_red, 1.0),
        [2.0 / 3.0, 0.0, 1.0 / 3.0, 0.75],
        "alpha partiel des deux côtés",
    );
}

#[test]
fn test_w3c_composite_premultiplied_matches_reference() {
    // Référence CPU sans matériel GPU : `composite_premultiplied` reproduit le
    // shader (textures prémultipliées) et doit coïncider avec la formule W3C.
    use blend::BlendMode as Mode;

    let modes = [
        blend::BlendMode::Normal,
        Mode::Multiply,
        Mode::Screen,
        Mode::Overlay,
        Mode::Add,
        Mode::Darken,
        Mode::Lighten,
        Mode::ColorDodge,
        Mode::ColorBurn,
        Mode::HardLight,
        Mode::SoftLight,
        Mode::Difference,
        Mode::Exclusion,
    ];
    let dst = [0.2, 0.4, 0.8, 0.6];
    let src = [0.7, 0.1, 0.3, 0.5];
    let opacity = 0.8;
    let dst_pm = [dst[0] * dst[3], dst[1] * dst[3], dst[2] * dst[3], dst[3]];
    let src_pm = [src[0] * src[3], src[1] * src[3], src[2] * src[3], src[3]];

    for mode in modes {
        let straight = blend::composite_straight(mode, dst, src, opacity);
        let premultiplied = blend::composite_premultiplied(mode, dst_pm, src_pm, opacity);
        for i in 0..3 {
            assert!(
                (straight[i] * straight[3] - premultiplied[i]).abs() < 1e-5,
                "{:?} : divergence RGB en {:?}",
                mode,
                i
            );
        }
        assert!(
            (straight[3] - premultiplied[3]).abs() < 1e-6,
            "{:?} : divergence d'alpha",
            mode
        );
    }
}

#[test]
fn test_w3c_composite_clipping_cpu_reference() {
    // Équivalent CPU du shader avec `_pad0 = 1.0` : clip_alpha multiplie As,
    // la couleur source non prémultipliée restant inchangée.
    use blend::BlendMode as Mode;

    let backdrop = [0.2, 0.4, 0.8, 0.6];
    let source = [0.7, 0.1, 0.3, 0.5];
    let opacity = 0.8;
    let clip_alpha = 0.25;

    for mode in [
        blend::BlendMode::Normal,
        Mode::Multiply,
        Mode::Darken,
        Mode::ColorDodge,
        Mode::HardLight,
        Mode::SoftLight,
        Mode::Difference,
        Mode::Exclusion,
    ] {
        let clipped =
            blend::composite_straight_clipped(mode, backdrop, source, opacity, clip_alpha);
        // Même résultat en réduisant l'alpha source de clip_alpha avant la
        // composition standard : clip_alpha multiplie bien As et non Cs.
        let manual = blend::composite_straight(
            mode,
            backdrop,
            [source[0], source[1], source[2], source[3] * clip_alpha],
            opacity,
        );
        for i in 0..4 {
            assert!(
                (clipped[i] - manual[i]).abs() < 1e-6,
                "{:?} : divergence du canal {} ({} vs {})",
                mode,
                i,
                clipped[i],
                manual[i]
            );
        }

        let backdrop_pm = [
            backdrop[0] * backdrop[3],
            backdrop[1] * backdrop[3],
            backdrop[2] * backdrop[3],
            backdrop[3],
        ];
        let source_pm = [
            source[0] * source[3],
            source[1] * source[3],
            source[2] * source[3],
            source[3],
        ];
        let clipped_pm = blend::composite_premultiplied_clipped(
            mode,
            backdrop_pm,
            source_pm,
            opacity,
            clip_alpha,
        );
        assert!(
            (clipped_pm[3] - clipped[3]).abs() < 1e-6,
            "{:?} : divergence alpha prémultiplié",
            mode
        );
    }

    // clip_alpha = 0 => le calque n'a aucun effet.
    let unchanged = blend::composite_straight_clipped(Mode::Screen, backdrop, source, opacity, 0.0);
    assert_eq!(unchanged, backdrop);
}

#[test]
fn test_layer_stack_clipping_uses_immediate_lower_layer_alpha() {
    use blend::BlendMode as Mode;

    let mut stack = blend::LayerStack::new(1, 1);
    let bg = stack.add_layer("Fond", blend::BlendMode::Normal, 1.0);
    let mask = stack.add_layer("Masque", blend::BlendMode::Normal, 1.0);
    let top = stack.add_layer("Haut", Mode::Multiply, 1.0);
    stack.layers[bg]
        .pixels
        .copy_from_slice(&[255, 255, 255, 255]);
    // Alpha du calque du dessous = 128/255, sans rapport avec sa visibilité.
    stack.layers[mask]
        .pixels
        .copy_from_slice(&[255, 255, 255, 128]);
    stack.layers[top]
        .pixels
        .copy_from_slice(&[200, 100, 50, 255]);
    stack.layers[top].clipping = true;

    let pixels = stack.composite();
    let unclipped = blend::composite_straight(
        Mode::Multiply,
        [1.0, 1.0, 1.0, 1.0],
        [200.0 / 255.0, 100.0 / 255.0, 50.0 / 255.0, 1.0],
        1.0,
    );
    assert_eq!(pixels[3], 255);
    let clip = blend::clip_edge_coverage(128.0 / 255.0);
    let expected_r = (unclipped[0] * clip + 1.0 * (1.0 - clip)) * 255.0;
    assert!(
        ((pixels[0] as f32) - expected_r).abs() <= 1.0,
        "Rouge écrêté : {} vs {}",
        pixels[0],
        expected_r
    );
}

#[test]
fn test_masked_composite_multiplies_opacity_mask_and_clipping() {
    let backdrop = [0.20, 0.30, 0.40, 0.60];
    let source = [0.90, 0.10, 0.50, 0.80];
    let opacity = 0.50;
    let mask = 128.0 / 255.0;
    let clip = 0.75;

    let masked = blend::composite_premultiplied_masked(
        blend::BlendMode::Normal,
        backdrop,
        source,
        opacity,
        mask,
        clip,
    );
    let expected = blend::composite_premultiplied_clipped(
        blend::BlendMode::Normal,
        backdrop,
        source,
        opacity * mask,
        clip,
    );
    for channel in 0..4 {
        assert!(
            (masked[channel] - expected[channel]).abs() < 1e-5,
            "Canal {channel} : {} vs {}",
            masked[channel],
            expected[channel]
        );
    }

    let invisible = blend::composite_premultiplied_masked(
        blend::BlendMode::Normal,
        backdrop,
        source,
        opacity,
        0.0,
        clip,
    );
    assert_eq!(invisible, backdrop);
}

#[test]
fn test_layer_stack_uses_cpu_mask_data() {
    let mut stack = blend::LayerStack::new(2, 2);
    let bottom = stack.add_layer("Fond", blend::BlendMode::Normal, 1.0);
    let top = stack.add_layer("Haut", blend::BlendMode::Normal, 1.0);
    stack.layers[bottom].pixels.copy_from_slice(&[255u8; 16]);
    stack.layers[top].pixels.copy_from_slice(&[
        255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ]);
    stack.layers[top].mask = Some(vec![0u8; 4]);

    let pixels = stack.composite();
    assert_eq!(
        pixels,
        vec![
            255u8, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255
        ]
    );
}

#[test]
fn clip_edge_coverage_lifts_partial_edges_without_leaking() {
    assert_eq!(blend::clip_edge_coverage(0.0), 0.0);
    assert_eq!(blend::clip_edge_coverage(1.0), 1.0);
    assert!(blend::clip_edge_coverage(0.5) > 0.5);
    assert!(blend::clip_edge_coverage(0.25) > 0.25);
    assert!(blend::clip_edge_coverage(0.75) < 1.0);
    // La compensation ne doit jamais rendre un bord plus occlus que le source.
    for i in 0..=100 {
        let c = i as f32 / 100.0;
        let lifted = blend::clip_edge_coverage(c);
        assert!((c..=1.0).contains(&lifted));
    }
    assert_eq!(blend::clip_edge_coverage(f32::NAN), 0.0);
}

#[test]
fn color_text_parsers_accept_expected_formats() {
    let hex = color::parse_hex_color("#F08").unwrap();
    assert!((hex[0] - 1.0).abs() < 1e-6);
    assert!((hex[1] - 0.0).abs() < 1e-6);
    assert!((hex[2] - 0.533).abs() < 0.01);

    let rgb = color::parse_rgb_color("rgb(255, 0, 128)").unwrap();
    assert!((rgb[0] - 1.0).abs() < 1e-6);
    assert!(rgb[1].abs() < 1e-6);
    assert!((rgb[2] - 128.0 / 255.0).abs() < 1e-6);

    let rgb_percent = color::parse_rgb_color("rgb(100%, 0%, 50%)").unwrap();
    assert!((rgb_percent[0] - 1.0).abs() < 1e-6);
    assert!(rgb_percent[1].abs() < 1e-6);
    assert!((rgb_percent[2] - 0.5).abs() < 1e-6);

    let hsv = color::parse_hsv_color("hsv(0, 100%, 100%)").unwrap();
    assert!((hsv[0] - 1.0).abs() < 1e-5);
    assert!(hsv[1].abs() < 1e-5);
    assert!(hsv[2].abs() < 1e-5);

    assert_eq!(color::format_hex_color([1.0, 0.0, 0.5]), "#FF0080");
}

#[test]
fn color_text_parsers_reject_invalid_values() {
    assert!(color::parse_hex_color("#GG0000").is_err());
    assert!(color::parse_hex_color("#12").is_err());
    assert!(color::parse_rgb_color("300, 0, 0").is_err());
    assert!(color::parse_rgb_color("1, 2").is_err());
    assert!(color::parse_hsv_color("0, 2, 1").is_err());
    assert!(color::parse_hsv_color("0, -0.1, 1").is_err());
    assert!(color::parse_hsv_color("0, 101%, 1").is_err());
    assert!(color::parse_hsv_color("NaN, 1, 1").is_err());
}
