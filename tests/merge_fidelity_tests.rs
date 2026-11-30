//! Fidelite visuelle de la fusion et atomicite de l'aplatissement.

mod common;

use logiciel_dessin::canvas::{Canvas, UndoAction};
use logiciel_dessin::layer::BlendMode;

fn sample(canvas: &Canvas, device: &wgpu::Device, queue: &wgpu::Queue) -> [u8; 4] {
    let (_, patch) = canvas
        .sample_patch(device, queue, 16.0, 16.0, 1)
        .expect("sample composite");
    [patch[0][0], patch[0][1], patch[0][2], patch[0][3]]
}

fn close(a: [u8; 4], b: [u8; 4], tolerance: i32) -> bool {
    a.iter()
        .zip(b.iter())
        .all(|(left, right)| (i32::from(*left) - i32::from(*right)).abs() <= tolerance)
}

fn branch_from_undone_rename(canvas: &mut Canvas, device: &wgpu::Device, queue: &wgpu::Queue) {
    let old_name = std::mem::replace(&mut canvas.layers[0].name, "Branche".into());
    canvas.push_undo_action(UndoAction::LayerRenamed {
        layer_idx: 0,
        old_name,
        new_name: "Branche".into(),
    });
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.redo_stack.len(), 1);
}

#[test]
#[ignore = "GPU headless requis"]
fn merge_preserves_composite_with_partial_opacity() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    for layer in &mut canvas.layers {
        layer.visible = false;
    }
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());

    canvas.layers[lower].clear(
        queue,
        device,
        wgpu::Color {
            r: 0.8,
            g: 0.2,
            b: 0.1,
            a: 1.0,
        },
    );
    canvas.layers[lower].set_opacity(queue, 0.5);
    canvas.layers[lower].set_blend_mode(queue, BlendMode::Normal);
    canvas.layers[upper].clear(
        queue,
        device,
        wgpu::Color {
            r: 0.1,
            g: 0.3,
            b: 0.9,
            a: 1.0,
        },
    );
    canvas.layers[upper].set_opacity(queue, 0.6);
    canvas.layers[upper].set_blend_mode(queue, BlendMode::Multiply);

    canvas.composite(queue, device);
    let before = sample(&canvas, device, queue);

    branch_from_undone_rename(&mut canvas, device, queue);
    let undo_depth = canvas.undo_stack.len();
    assert!(canvas.merge_layer_down(device, queue, upper));
    assert_eq!(canvas.undo_stack.len(), undo_depth + 1);
    assert!(!canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), 3);
    assert!((canvas.layers[lower].opacity - 1.0).abs() < f32::EPSILON);
    assert_eq!(canvas.layers[lower].blend_mode, BlendMode::Normal);
    assert!(canvas.layers[lower].mask_cpu.is_none());

    canvas.composite(queue, device);
    let after = sample(&canvas, device, queue);
    assert!(
        close(before, after, 2),
        "fusion modifie le composite : {before:?} -> {after:?}"
    );

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), 4);
    assert!((canvas.layers[lower].opacity - 0.5).abs() < 1e-5);
    assert_eq!(canvas.layers[lower].blend_mode, BlendMode::Normal);
    assert!((canvas.layers[upper].opacity - 0.6).abs() < 1e-5);
    assert_eq!(canvas.layers[upper].blend_mode, BlendMode::Multiply);
    canvas.composite(queue, device);
    assert!(close(before, sample(&canvas, device, queue), 2));

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), 3);
    canvas.composite(queue, device);
    assert!(close(after, sample(&canvas, device, queue), 2));
}

#[test]
#[ignore = "GPU headless requis"]
fn flatten_is_one_undo_step_and_preserves_composite() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    for index in 0..3 {
        let layer = canvas.add_layer(device, queue, format!("Calque {index}"));
        canvas.layers[layer].clear(
            queue,
            device,
            wgpu::Color {
                r: 0.2 * (index as f64 + 1.0),
                g: 0.7,
                b: 0.4,
                a: 1.0,
            },
        );
        canvas.layers[layer].set_opacity(queue, 0.4 + 0.15 * index as f32);
    }

    canvas.composite(queue, device);
    let before = sample(&canvas, device, queue);
    branch_from_undone_rename(&mut canvas, device, queue);
    let undo_depth = canvas.undo_stack.len();

    assert!(canvas.flatten_layers(device, queue));
    assert_eq!(canvas.layers.len(), 1);
    assert!(!canvas.redo(device, queue));
    assert_eq!(canvas.undo_stack.len(), undo_depth + 1);
    canvas.composite(queue, device);
    let after = sample(&canvas, device, queue);
    assert!(close(before, after, 2));

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), 5);
    canvas.composite(queue, device);
    assert!(close(before, sample(&canvas, device, queue), 2));

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), 1);
    canvas.composite(queue, device);
    assert!(close(after, sample(&canvas, device, queue), 2));
}

#[test]
#[ignore = "GPU headless requis"]
fn normal_merge_preserves_mask_and_internal_clipping_over_colored_background() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Base".into());
    let upper = canvas.add_layer(device, queue, "Écrêtage".into());
    let upper_id = canvas.layers[upper].id;
    let background = wgpu::Color {
        r: 0.1,
        g: 0.4,
        b: 0.2,
        a: 1.0,
    };
    canvas.layers[0].clear(queue, device, background);
    canvas.layers[lower].clear(
        queue,
        device,
        wgpu::Color {
            r: 0.3,
            g: 0.1,
            b: 0.0,
            a: 0.5,
        },
    );
    canvas.layers[upper].clear(
        queue,
        device,
        wgpu::Color {
            r: 0.0,
            g: 0.2,
            b: 0.7,
            a: 1.0,
        },
    );
    canvas.layers[lower].set_opacity(queue, 0.6);
    canvas.layers[upper].set_opacity(queue, 0.8);
    canvas.layers[upper].set_clipping(queue, true);
    let mask = vec![128; 32 * 32];
    assert!(
        canvas
            .set_layer_mask(device, queue, upper, mask.clone())
            .is_ok()
    );

    canvas.composite(queue, device);
    let before = sample(&canvas, device, queue);
    assert!(canvas.merge_layer_down(device, queue, upper));
    canvas.composite(queue, device);
    let after = sample(&canvas, device, queue);
    assert!(close(before, after, 2), "{before:?} -> {after:?}");

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[upper].id, upper_id);
    assert!(canvas.layers[upper].clipping);
    assert_eq!(canvas.layer_mask(upper), Some(mask.as_slice()));
    assert_eq!(canvas.layers[lower].opacity, 0.6);
    assert_eq!(canvas.layers[upper].opacity, 0.8);
    assert_eq!(before, sample(&canvas, device, queue));

    assert!(canvas.redo(device, queue));
    assert!(!canvas.layers[lower].clipping);
    assert!(canvas.layer_mask(lower).is_none());
    assert_eq!(after, sample(&canvas, device, queue));
}

#[test]
#[ignore = "GPU headless requis"]
fn merge_refuses_external_blend_and_clipping_dependencies() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Base".into());
    let upper = canvas.add_layer(device, queue, "Fusion".into());
    let above = canvas.add_layer(device, queue, "Au-dessus".into());
    let color = wgpu::Color {
        r: 0.25,
        g: 0.1,
        b: 0.4,
        a: 0.5,
    };
    canvas.layers[0].clear(queue, device, wgpu::Color::BLUE);
    for index in [lower, upper, above] {
        canvas.layers[index].clear(queue, device, color);
    }
    branch_from_undone_rename(&mut canvas, device, queue);
    let undo_depth = canvas.undo_stack.len();

    canvas.layers[upper].set_blend_mode(queue, BlendMode::Multiply);
    canvas.composite(queue, device);
    let before = sample(&canvas, device, queue);
    assert!(!canvas.merge_layer_down(device, queue, upper));
    canvas.composite(queue, device);
    assert_eq!(before, sample(&canvas, device, queue));

    canvas.layers[upper].set_blend_mode(queue, BlendMode::Normal);
    canvas.layers[lower].set_clipping(queue, true);
    assert!(!canvas.merge_layer_down(device, queue, upper));

    canvas.layers[lower].set_clipping(queue, false);
    canvas.layers[above].set_clipping(queue, true);
    canvas.composite(queue, device);
    let before = sample(&canvas, device, queue);
    assert!(!canvas.merge_layer_down(device, queue, upper));
    canvas.composite(queue, device);
    assert_eq!(before, sample(&canvas, device, queue));

    assert_eq!(canvas.layers.len(), above + 1);
    assert_eq!(canvas.undo_stack.len(), undo_depth);
    assert!(canvas.redo(device, queue));
}
