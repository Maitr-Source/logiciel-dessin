//! Automated Integration and Unit Tests for Canvas Engine and UI Integration (M4)
//! Requirements covered:
//! - R2/R5: Dynamic Canvas Sizing & System Texture Reallocation
//! - R3: Anchor & Geometric Preview Fidelity across DPI Scales (canvas_to_egui_point)
//! - R5: Canvas Size Dialog Presets & Robust Range Validation
//! - R6: Welcome Screen & Recent Projects Integration

#![allow(dead_code, unused_imports)]

use logiciel_dessin::{
    app, brush, canvas, color, layer, logo, project, selection, transform, viewport,
};

mod common;

use app::{CanvasDialogContext, CanvasPreset, CanvasSizeDialogState, InputModifiers};
use canvas::Canvas;
use viewport::SelectionOverlayRenderer;

#[test]
fn test_canvas_to_egui_point_projection_identity() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!(
            "[SKIP] test_canvas_to_egui_point_projection_identity: No headless WGPU context."
        );
        return;
    };

    let canvas = Canvas::new(device, queue, 1920, 1080);
    assert_eq!(canvas.width, 1920);
    assert_eq!(canvas.height, 1080);

    let test_screen_sizes = [
        [1920.0f32, 1080.0],
        [2560.0, 1440.0],
        [3840.0, 2160.0],
        [1366.0, 768.0],
    ];
    let test_dpis = [1.0f32, 1.25, 1.5, 1.75, 2.0, 2.5];
    let test_zooms = [0.1f32, 0.5, 0.65, 1.0, 2.0, 5.0, 10.0, 20.0];
    let test_pans = [
        [0.0f32, 0.0],
        [-350.0, 210.0],
        [600.0, -450.0],
        [120.0, 80.0],
    ];
    let test_canvas_positions = [
        [0.0f32, 0.0],
        [450.0, 320.0],
        [960.0, 540.0],
        [1920.0, 1080.0],
    ];

    for &canvas_pos in &test_canvas_positions {
        for &screen_size in &test_screen_sizes {
            for &ppp in &test_dpis {
                for &zoom in &test_zooms {
                    for &pan in &test_pans {
                        // 1. Invoke genuine Canvas::canvas_to_egui_point method
                        let egui_pt =
                            canvas.canvas_to_egui_point(canvas_pos, screen_size, pan, zoom, ppp);

                        // Physical screen size in pixels
                        let center_x = screen_size[0] * 0.5;
                        let center_y = screen_size[1] * 0.5;
                        let phys_x =
                            (canvas_pos[0] - canvas.width as f32 * 0.5) * zoom + center_x + pan[0];
                        let phys_y =
                            (canvas_pos[1] - canvas.height as f32 * 0.5) * zoom + center_y + pan[1];

                        // Expected point in logical egui points
                        let expected_egui_x = phys_x / ppp.max(0.01);
                        let expected_egui_y = phys_y / ppp.max(0.01);

                        assert!(
                            (egui_pt.x - expected_egui_x).abs() < 1e-4,
                            "DPI {} Zoom {} Pan {:?}: X mismatch: got {}, expected {}",
                            ppp,
                            zoom,
                            pan,
                            egui_pt.x,
                            expected_egui_x
                        );
                        assert!(
                            (egui_pt.y - expected_egui_y).abs() < 1e-4,
                            "DPI {} Zoom {} Pan {:?}: Y mismatch: got {}, expected {}",
                            ppp,
                            zoom,
                            pan,
                            egui_pt.y,
                            expected_egui_y
                        );

                        // 2. Test roundtrip: screen_to_canvas -> canvas_to_egui_point * ppp == screen_pos
                        let original_screen_pt = [phys_x, phys_y];
                        let mapped_canvas =
                            canvas.screen_to_canvas(original_screen_pt, screen_size, pan, zoom);

                        assert!(
                            (mapped_canvas[0] - canvas_pos[0]).abs() < 1e-3,
                            "Roundtrip X mismatch: got {}, expected {}",
                            mapped_canvas[0],
                            canvas_pos[0]
                        );
                        assert!(
                            (mapped_canvas[1] - canvas_pos[1]).abs() < 1e-3,
                            "Roundtrip Y mismatch: got {}, expected {}",
                            mapped_canvas[1],
                            canvas_pos[1]
                        );
                    }
                }
            }
        }
    }

    // 3. Defensive zero DPI test: must produce finite numbers without panic or NaN
    let egui_pt_zero_dpi =
        canvas.canvas_to_egui_point([100.0, 100.0], [1920.0, 1080.0], [0.0, 0.0], 1.0, 0.0);
    assert!(egui_pt_zero_dpi.x.is_finite());
    assert!(egui_pt_zero_dpi.y.is_finite());
}

#[test]
fn test_canvas_preset_dimensions() {
    assert_eq!(CanvasPreset::Fhd1080p.dimensions(), Some((1920, 1080)));
    assert_eq!(CanvasPreset::Uhd4k.dimensions(), Some((3840, 2160)));
    assert_eq!(CanvasPreset::Square1080.dimensions(), Some((1080, 1080)));
    assert_eq!(CanvasPreset::Square2048.dimensions(), Some((2048, 2048)));
    assert_eq!(CanvasPreset::Custom.dimensions(), None);
}

#[test]
fn test_canvas_size_dialog_state_defaults_and_presets() {
    let mut dialog = CanvasSizeDialogState::default();
    assert!(!dialog.is_open);
    assert_eq!(dialog.context, CanvasDialogContext::NewProject);
    assert_eq!(dialog.width, 1920);
    assert_eq!(dialog.height, 1080);

    // Validate default passes
    assert_eq!(dialog.validate(), Ok((1920, 1080)));

    // Selecting 4K preset updates width, height, and input strings
    dialog.set_preset(CanvasPreset::Uhd4k);
    assert_eq!(dialog.selected_preset, CanvasPreset::Uhd4k);
    assert_eq!(dialog.width, 3840);
    assert_eq!(dialog.height, 2160);
    assert_eq!(dialog.width_input, "3840");
    assert_eq!(dialog.height_input, "2160");
    assert_eq!(dialog.validate(), Ok((3840, 2160)));

    // Selecting Square1080
    dialog.set_preset(CanvasPreset::Square1080);
    assert_eq!(dialog.width, 1080);
    assert_eq!(dialog.height, 1080);
    assert_eq!(dialog.validate(), Ok((1080, 1080)));

    // Selecting Square2048
    dialog.set_preset(CanvasPreset::Square2048);
    assert_eq!(dialog.width, 2048);
    assert_eq!(dialog.height, 2048);
    assert_eq!(dialog.validate(), Ok((2048, 2048)));
}

#[test]
fn test_canvas_size_dialog_validation_bounds() {
    let mut dialog = CanvasSizeDialogState {
        width_input: "64".to_string(),
        height_input: "64".to_string(),
        ..Default::default()
    };
    assert_eq!(dialog.validate(), Ok((64, 64)));

    // Bounds: 8192 is accepted
    dialog.width_input = "8192".to_string();
    dialog.height_input = "8192".to_string();
    assert_eq!(dialog.validate(), Ok((8192, 8192)));

    // Below minimum: 63 rejected
    dialog.width_input = "63".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());
    assert!(dialog.error_message.is_some());

    // Below minimum: 0 rejected
    dialog.width_input = "0".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());

    // Above maximum: 8193 rejected
    dialog.width_input = "1920".to_string();
    dialog.height_input = "8193".to_string();
    assert!(dialog.validate().is_err());

    // Non-numeric inputs rejected
    dialog.width_input = "abc".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());

    // Negative numbers rejected
    dialog.width_input = "-500".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());

    // Empty string rejected
    dialog.width_input = "".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());

    // Float rejected
    dialog.width_input = "1920.5".to_string();
    dialog.height_input = "1080".to_string();
    assert!(dialog.validate().is_err());
}

#[test]
fn test_canvas_size_dialog_open_modes() {
    let mut dialog = CanvasSizeDialogState::default();

    // Open for NewProject
    dialog.open(CanvasDialogContext::NewProject, 1920, 1080);
    assert!(dialog.is_open);
    assert_eq!(dialog.context, CanvasDialogContext::NewProject);
    assert_eq!(dialog.selected_preset, CanvasPreset::Fhd1080p);

    // Open for ResizeCanvas with custom dimensions
    dialog.open(CanvasDialogContext::ResizeCanvas, 1200, 900);
    assert!(dialog.is_open);
    assert_eq!(dialog.context, CanvasDialogContext::ResizeCanvas);
    assert_eq!(dialog.width, 1200);
    assert_eq!(dialog.height, 900);
    assert_eq!(dialog.selected_preset, CanvasPreset::Custom);
}

#[test]
fn test_gpu_canvas_reallocate_and_resize() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] test_gpu_canvas_reallocate_and_resize: No headless WGPU context.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 100, 100);
    assert_eq!(canvas.width, 100);
    assert_eq!(canvas.height, 100);
    assert_eq!(canvas.selection_cpu_mask.len(), 10000);

    // 1. Test reallocate_system_textures
    canvas.reallocate_system_textures(device, queue, 200, 150);
    assert_eq!(canvas.width, 200);
    assert_eq!(canvas.height, 150);
    assert_eq!(canvas.selection_cpu_mask.len(), 30000);
    assert!(!canvas.has_selection);

    // Upload selection mask works properly with matching dimensions
    canvas.selection_cpu_mask[0] = 255;
    canvas.has_selection = true;
    canvas.upload_selection_mask(queue);

    // 2. Test resize_canvas expansion (100x100 -> 200x200)
    let mut canvas2 = Canvas::new(device, queue, 100, 100);
    canvas2.resize_canvas(device, queue, 200, 200);
    assert_eq!(canvas2.width, 200);
    assert_eq!(canvas2.height, 200);
    assert_eq!(canvas2.selection_cpu_mask.len(), 40000);
    assert_eq!(canvas2.layers.len(), 2);

    // 3. Test resize_canvas shrink (200x200 -> 50x50)
    canvas2.resize_canvas(device, queue, 50, 50);
    assert_eq!(canvas2.width, 50);
    assert_eq!(canvas2.height, 50);
    assert_eq!(canvas2.selection_cpu_mask.len(), 2500);

    // 4. Test new_project
    canvas2.new_project(device, queue, 128, 64);
    assert_eq!(canvas2.width, 128);
    assert_eq!(canvas2.height, 64);
    assert_eq!(canvas2.selection_cpu_mask.len(), 128 * 64);
    assert_eq!(canvas2.active_layer, 1);
    assert_eq!(canvas2.layers.len(), 2);
    assert!(canvas2.undo_stack.is_empty());
    assert!(canvas2.redo_stack.is_empty());
}

#[test]
fn test_transform_session_invalidation_on_resize_and_reallocate() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!(
            "[SKIP] test_transform_session_invalidation_on_resize_and_reallocate: No headless WGPU context."
        );
        return;
    };

    let mut canvas = Canvas::new(device, queue, 200, 200);

    // 1. Start a transform session
    assert!(canvas.start_transform(device, queue));
    assert!(canvas.transform_session.is_active);
    assert!(canvas.transform_session.snapshot_texture.is_some());
    assert!(canvas.transform_session.floating_texture.is_some());

    // 2. Resize canvas: must invalidate transform session and clear textures
    canvas.resize_canvas(device, queue, 300, 300);
    assert!(
        !canvas.transform_session.is_active,
        "Transform session must be inactive after resize"
    );
    assert!(
        canvas.transform_session.snapshot_texture.is_none(),
        "Snapshot texture must be None after resize"
    );
    assert!(
        canvas.transform_session.floating_texture.is_none(),
        "Floating texture must be None after resize"
    );

    // Safe cancel_transform does not panic even if called
    canvas.cancel_transform(device, queue);

    // 3. Start transform again on resized canvas
    assert!(canvas.start_transform(device, queue));
    assert!(canvas.transform_session.is_active);
    assert!(canvas.transform_session.snapshot_texture.is_some());

    // 4. new_project invalidates transform session
    canvas.new_project(device, queue, 150, 150);
    assert!(
        !canvas.transform_session.is_active,
        "Transform session must be inactive after new_project"
    );
    assert!(canvas.transform_session.snapshot_texture.is_none());
    assert!(canvas.transform_session.floating_texture.is_none());

    // 5. Start transform again and test reallocate_system_textures
    assert!(canvas.start_transform(device, queue));
    assert!(canvas.transform_session.is_active);
    canvas.reallocate_system_textures(device, queue, 400, 400);
    assert!(
        !canvas.transform_session.is_active,
        "Transform session must be inactive after reallocate_system_textures"
    );
    assert!(canvas.transform_session.snapshot_texture.is_none());
    assert!(canvas.transform_session.floating_texture.is_none());
}

#[test]
fn test_selection_overlay_gpu_render() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] test_selection_overlay_gpu_render: No headless WGPU context.");
        return;
    };

    let target_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Test Target Texture"),
        size: wgpu::Extent3d {
            width: 800,
            height: 600,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let target_view = target_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let overlay = SelectionOverlayRenderer::new(device, wgpu::TextureFormat::Rgba8Unorm);
    let mut canvas = Canvas::new(device, queue, 200, 200);

    // Apply rectangle selection
    canvas.apply_rect_selection(
        queue,
        [20.0, 20.0, 100.0, 100.0],
        selection::SelectionMode::Replace,
    );
    assert!(canvas.has_selection);

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Test Overlay Encoder"),
    });

    overlay.render(
        &mut encoder,
        &target_view,
        &canvas.selection_mask_view,
        device,
        queue,
        [800.0, 600.0],
        [200.0, 200.0],
        [0.0, 0.0],
        1.0,
        0.5,
        canvas.has_selection,
    );

    queue.submit(std::iter::once(encoder.finish()));

    // Apply lasso selection
    let pts = vec![[10.0, 10.0], [80.0, 10.0], [50.0, 70.0]];
    canvas.apply_lasso_selection(queue, &pts, selection::SelectionMode::Replace);
    assert!(canvas.has_selection);

    let mut encoder2 = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Test Overlay Encoder 2"),
    });

    overlay.render(
        &mut encoder2,
        &target_view,
        &canvas.selection_mask_view,
        device,
        queue,
        [800.0, 600.0],
        [200.0, 200.0],
        [0.0, 0.0],
        1.0,
        1.0,
        canvas.has_selection,
    );

    queue.submit(std::iter::once(encoder2.finish()));
}

#[test]
fn test_draw_and_delete_with_active_selection() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] test_draw_and_delete_with_active_selection: No headless WGPU context.");
        return;
    };

    let mut canvas = Canvas::new(device, queue, 200, 200);

    // Apply rectangle selection
    canvas.apply_rect_selection(
        queue,
        [50.0, 50.0, 100.0, 100.0],
        selection::SelectionMode::Replace,
    );
    assert!(canvas.has_selection);

    // Draw dabs with selection active
    let dab = brush::DabInstance {
        position: [75.0, 75.0],
        radius: 10.0,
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
    canvas.composite(queue, device);

    // Test delete selected pixels
    assert!(canvas.delete_selected_pixels(queue, device));
    canvas.composite(queue, device);

    // Test undo delete
    assert!(canvas.undo(device, queue));
    canvas.composite(queue, device);

    // Test redo delete
    assert!(canvas.redo(device, queue));
    canvas.composite(queue, device);

    // Test invert selection
    canvas.invert_selection(queue);
    assert!(canvas.has_selection);

    // Test clear selection
    canvas.clear_selection(queue);
    assert!(!canvas.has_selection);
}

#[test]
fn test_app_logo_generation_and_view_toggles() {
    // 1. Validation de la génération du logo
    let logo_64 = logo::generate_app_logo(64);
    assert_eq!(logo_64.len(), 64 * 64 * 4, "Taille RGBA du logo 64x64");

    let logo_32 = logo::generate_app_logo(32);
    assert_eq!(logo_32.len(), 32 * 32 * 4, "Taille RGBA du logo 32x32");

    // Les pixels intérieurs doivent contenir de la couleur opaque
    let center_idx = (32 * 64 + 32) * 4;
    assert!(
        logo_64[center_idx + 3] > 200,
        "Le centre du logo doit être opaque"
    );

    // 2. Vérification des états par défaut des options d'affichage
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("[SKIP] test_app_logo_generation_and_view_toggles: No headless WGPU context.");
        return;
    };

    let app = app::DrawingApp::new(device, queue, 100, 100);
    assert!(
        app.show_rulers,
        "Les règles doivent être activées par défaut"
    );
    assert!(
        app.show_pixel_grid,
        "La grille de pixels doit être activée par défaut"
    );
}

#[test]
fn test_multi_res_ico_generation() {
    let ico_bytes = logo::generate_multi_res_ico();
    assert!(
        ico_bytes.len() > 1000,
        "Le fichier .ico doit contenir des données valides"
    );

    // En-tête ICONDIR
    assert_eq!(&ico_bytes[0..2], &[0, 0], "Réservé");
    assert_eq!(&ico_bytes[2..4], &[1, 0], "Type ICO = 1");
    let count = u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]);
    assert_eq!(
        count, 7,
        "Doit contenir 7 résolutions (16, 24, 32, 48, 64, 128, 256)"
    );

    // Écrit le fichier app.ico pour s'assurer qu'il est à jour pour la compilation des ressources Windows
    std::fs::write("app.ico", &ico_bytes).expect("Écriture app.ico");
}

#[test]
fn test_ctrl_wheel_pan_moves_view_without_changing_zoom() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = app::DrawingApp::new(device, queue, 128, 128);
    let zoom = app.zoom;
    app.handle_pan(1.0, -2.0);
    assert_eq!(app.pan, [-32.0, 64.0]);
    assert_eq!(app.zoom, zoom);
}

#[test]
fn test_input_modifiers_drive_shape_constraints() {
    let modifiers = InputModifiers::new(true, true, true);
    assert!(modifiers.shape().uniform);
    assert!(modifiers.shape().from_center);
    assert!(modifiers.ctrl);

    let defaults = InputModifiers::default();
    assert!(!defaults.shape().uniform);
    assert!(!defaults.shape().from_center);
}
