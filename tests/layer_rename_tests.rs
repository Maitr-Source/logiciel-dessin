//! Verification de l'annulation d'un changement de nom de calque.

mod common;

use logiciel_dessin::canvas::{Canvas, UndoAction};

#[test]
#[ignore = "GPU headless requis"]
fn layer_rename_is_undoable_and_redoable() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 64, 64);
    let layer_idx = canvas.add_layer(device, queue, "Avant".to_string());

    canvas.layers[layer_idx].name = "Apres".to_string();
    canvas.push_undo_action(UndoAction::LayerRenamed {
        layer_idx,
        old_name: "Avant".to_string(),
        new_name: "Apres".to_string(),
    });

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers[layer_idx].name, "Avant");

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers[layer_idx].name, "Apres");
}

#[test]
#[ignore = "GPU headless requis"]
fn merge_down_is_undoable_and_redoable() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 64, 64);
    let upper_idx = canvas.add_layer(device, queue, "Haut".to_string());
    assert_eq!(canvas.layers.len(), 3);

    assert!(canvas.merge_layer_down(device, queue, upper_idx));
    assert_eq!(canvas.layers.len(), 2);
    assert_eq!(canvas.active_layer, upper_idx - 1);

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), 3);
    assert_eq!(canvas.layers[upper_idx].name, "Haut");
    assert_eq!(canvas.active_layer, upper_idx);

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), 2);
    assert_eq!(canvas.active_layer, upper_idx - 1);
}

#[test]
#[ignore = "GPU headless requis"]
fn alpha_lock_toggle_is_undoable() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let idx = canvas.add_layer(device, queue, "Test".to_string());

    assert!(canvas.set_layer_alpha_lock(idx, true));
    assert!(canvas.layers[idx].alpha_locked);
    assert!(canvas.undo(device, queue));
    assert!(!canvas.layers[idx].alpha_locked);
    assert!(canvas.redo(device, queue));
    assert!(canvas.layers[idx].alpha_locked);
}
