//! Fidelite visuelle de la fusion et atomicite de l'aplatissement.

mod common;

use logiciel_dessin::canvas::Canvas;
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

#[test]
fn merge_preserves_composite_with_partial_opacity() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut canvas = Canvas::new(device, queue, 32, 32);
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

    assert!(canvas.merge_layer_down(device, queue, upper));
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
fn flatten_is_one_undo_step_and_preserves_composite() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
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
    let undo_depth = canvas.undo_stack.len();

    assert!(canvas.flatten_layers(device, queue));
    assert_eq!(canvas.layers.len(), 1);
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
