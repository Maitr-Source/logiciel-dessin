mod common;

use logiciel_dessin::app::{ActiveTool, DrawingApp};
use logiciel_dessin::flood_fill::{FloodFillSettings, execute_flood_fill};
use logiciel_dessin::selection::SelectionMode;

fn click_bucket(
    app: &mut DrawingApp,
    x: f32,
    y: f32,
    size: u32,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) {
    app.active_tool = ActiveTool::BucketFill;
    app.handle_pointer_down(
        [x, y],
        [size as f32, size as f32],
        1.0,
        false,
        device,
        queue,
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_default_sample_all_layers_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 256;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    assert!(app.flood_fill_settings.sample_all_layers);
    click_bucket(&mut app, 128.0, 128.0, size, device, queue);
    assert!(app.canvas.needs_composite);
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_after_stroke_with_composite_sample_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 256;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    app.canvas
        .apply_rect_selection(queue, [32.0, 32.0, 96.0, 96.0], SelectionMode::Replace);
    click_bucket(&mut app, 64.0, 64.0, size, device, queue);
    click_bucket(&mut app, 4.0, 4.0, size, device, queue);
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_corners_with_expansion_and_feather_do_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    app.flood_fill_settings.expansion = 5;
    app.flood_fill_settings.feather = 0.5;
    app.flood_fill_settings.tolerance = 1.0;
    click_bucket(&mut app, 0.0, 0.0, size, device, queue);
    click_bucket(
        &mut app,
        (size - 1) as f32,
        (size - 1) as f32,
        size,
        device,
        queue,
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_with_mask_editing_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    assert!(app.canvas.set_mask_editing(device, queue, 1, true));
    click_bucket(&mut app, 64.0, 64.0, size, device, queue);
    assert!(app.canvas.is_mask_editing());
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_sample_layer_only_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    app.flood_fill_settings = FloodFillSettings {
        sample_all_layers: false,
        ..Default::default()
    };
    click_bucket(&mut app, 10.0, 10.0, size, device, queue);
    click_bucket(&mut app, -1.0, 10.0, size, device, queue);
    click_bucket(&mut app, size as f32 + 1.0, 10.0, size, device, queue);
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_then_undo_redo_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    click_bucket(&mut app, 64.0, 64.0, size, device, queue);
    assert!(app.canvas.undo(device, queue));
    assert!(app.canvas.redo(device, queue));
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_then_history_jump_does_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    click_bucket(&mut app, 32.0, 32.0, size, device, queue);
    click_bucket(&mut app, 96.0, 96.0, size, device, queue);
    assert!(app.canvas.jump_to_history_state(device, queue, 0));
    assert!(app.canvas.jump_to_history_state(device, queue, 2));
}

#[test]
#[ignore = "GPU headless requis"]
fn bucket_then_autosave_ticks_do_not_crash() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    click_bucket(&mut app, 64.0, 64.0, size, device, queue);
    for _ in 0..12 {
        app.tick_autosave(device, queue);
    }
    assert!(app.autosave_session.is_none() || app.autosaved_fingerprint.is_some());
}

#[test]
fn stale_selection_mask_ignored_without_out_of_bounds() {
    let (w, h) = (16u32, 16u32);
    let source = vec![0u8; (w * h * 4) as usize];
    let mut active = source.clone();
    let short_mask = vec![255u8; 4];
    let settings = FloodFillSettings::default();
    let result = execute_flood_fill(
        w,
        h,
        8,
        8,
        &source,
        &mut active,
        [1.0, 0.0, 0.0, 1.0],
        &settings,
        Some(&short_mask),
    );
    assert!(result.is_some());
}

#[test]
fn non_finite_settings_are_rejected() {
    let (w, h) = (8u32, 8u32);
    let source = vec![0u8; (w * h * 4) as usize];
    let mut active = source.clone();
    let bad = FloodFillSettings {
        tolerance: f32::NAN,
        ..Default::default()
    };
    assert!(
        execute_flood_fill(
            w,
            h,
            4,
            4,
            &source,
            &mut active,
            [1.0, 0.0, 0.0, 1.0],
            &bad,
            None,
        )
        .is_none()
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn opacity_is_applied_once() {
    let (device, queue) = common::require_headless_gpu();
    let size = 64;
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
    app.flood_fill_settings.opacity = 0.5;
    click_bucket(&mut app, 32.0, 32.0, size, device, queue);
    let pixels = app
        .canvas
        .read_texture_pixels(device, queue, &app.canvas.layers[1].texture)
        .expect("lecture du calque actif");
    let idx = ((32usize * size as usize) + 32) * 4;
    assert!((pixels[idx + 3] as i32 - 128).abs() <= 2);
}

fn shape_source(width: u32, height: u32, inside: impl Fn(u32, u32) -> bool) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            let is_inside = inside(x, y);
            pixels[i] = u8::from(is_inside) * 255;
            pixels[i + 1] = 0;
            pixels[i + 2] = u8::from(!is_inside) * 255;
            pixels[i + 3] = 255;
        }
    }
    pixels
}

fn strict_settings() -> FloodFillSettings {
    FloodFillSettings {
        tolerance: 0.0,
        feather: 0.0,
        expansion: 0,
        opacity: 1.0,
        sample_all_layers: false,
    }
}

fn count_green(pixels: &[u8]) -> usize {
    pixels.chunks_exact(4).filter(|p| p[1] > 200).count()
}

#[test]
fn bucket_fills_a_whole_diamond_not_only_two_rows() {
    let (w, h) = (21u32, 21u32);
    let source = shape_source(w, h, |x, y| {
        (x as i32 - 10).abs() + (y as i32 - 10).abs() <= 8
    });
    let mut active = vec![0u8; source.len()];

    let dirty = execute_flood_fill(
        w,
        h,
        10,
        10,
        &source,
        &mut active,
        [0.0, 1.0, 0.0, 1.0],
        &strict_settings(),
        None,
    )
    .expect("remplissage du diamant");

    assert_eq!(count_green(&active), 145);
    assert_eq!(
        (dirty.x, dirty.y, dirty.width, dirty.height),
        (2, 2, 17, 17)
    );
}

#[test]
fn bucket_fills_every_run_of_a_u_shape() {
    let (w, h) = (15u32, 15u32);
    let source = shape_source(w, h, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let arms = (2..=12).contains(&y) && ((2..=3).contains(&x) || (11..=12).contains(&x));
        let bottom = y == 12 && (2..=12).contains(&x);
        arms || bottom
    });
    let mut active = vec![0u8; source.len()];

    let dirty = execute_flood_fill(
        w,
        h,
        2,
        2,
        &source,
        &mut active,
        [0.0, 1.0, 0.0, 1.0],
        &strict_settings(),
        None,
    )
    .expect("remplissage du U");

    assert_eq!(count_green(&active), 51);
    assert_eq!(
        (dirty.x, dirty.y, dirty.width, dirty.height),
        (2, 2, 11, 11)
    );
}
