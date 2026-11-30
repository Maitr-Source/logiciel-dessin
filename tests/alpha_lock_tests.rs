//! Verification GPU du verrouillage alpha : la peinture ne doit pas etendre
//! la zone opaque d'un calque.

mod common;

use std::time::Duration;

use logiciel_dessin::brush::DabInstance;
use logiciel_dessin::canvas::{Canvas, LayerReadStatus};

fn read_layer(device: &wgpu::Device, queue: &wgpu::Queue, canvas: &Canvas, idx: usize) -> Vec<u8> {
    let mut read = canvas
        .begin_autosave_layer_read(device, queue, idx)
        .expect("lecture du calque");
    for _ in 0..200 {
        match read.poll(device) {
            LayerReadStatus::Ready(layer) => return layer.pixels,
            LayerReadStatus::Failed(err) => panic!("lecture GPU echouee : {err}"),
            LayerReadStatus::Pending => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    panic!("lecture GPU trop lente");
}

fn dab(x: f32, y: f32, color: [f32; 4]) -> DabInstance {
    DabInstance {
        position: [x, y],
        radius: 4.0,
        hardness: 1.0,
        color,
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }
}

#[test]
#[ignore = "GPU headless requis"]
fn alpha_lock_keeps_transparent_pixels_transparent() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 64, 64);
    let idx = canvas.active_layer;

    canvas.draw_dabs(
        queue,
        device,
        &[dab(16.0, 16.0, [1.0, 0.0, 0.0, 1.0])],
        false,
    );
    canvas.commit_stroke(queue, device);
    let baseline = read_layer(device, queue, &canvas, idx);
    let alpha_at = |pixels: &[u8], x: usize, y: usize| pixels[(y * 64 + x) * 4 + 3];
    assert!(alpha_at(&baseline, 16, 16) > 0);
    assert_eq!(alpha_at(&baseline, 48, 48), 0);

    assert!(canvas.set_layer_alpha_lock(idx, true));
    canvas.draw_dabs(
        queue,
        device,
        &[dab(48.0, 48.0, [0.0, 0.0, 1.0, 1.0])],
        false,
    );
    canvas.commit_stroke(queue, device);
    let locked = read_layer(device, queue, &canvas, idx);
    assert_eq!(alpha_at(&locked, 48, 48), 0);
    assert_eq!(alpha_at(&locked, 16, 16), alpha_at(&baseline, 16, 16));

    // Une peinture sur une zone deja opaque modifie la couleur, pas l'alpha.
    canvas.draw_dabs(
        queue,
        device,
        &[dab(16.0, 16.0, [0.0, 1.0, 0.0, 1.0])],
        false,
    );
    canvas.commit_stroke(queue, device);
    let repainted = read_layer(device, queue, &canvas, idx);
    assert_eq!(alpha_at(&repainted, 16, 16), alpha_at(&baseline, 16, 16));
    assert_ne!(repainted[(16 * 64 + 16) * 4], baseline[(16 * 64 + 16) * 4]);
}
