//! Verification du cycle copier/coller avec undo.

mod common;

use logiciel_dessin::canvas::{Canvas, UndoAction};

#[test]
#[ignore = "GPU headless requis"]
fn copy_then_paste_creates_an_undoable_layer() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    canvas.select_all(queue);

    let clipboard = canvas
        .copy_selection(device, queue)
        .expect("une selection couvrant la toile doit etre copiable");
    assert_eq!((clipboard.width, clipboard.height), (32, 32));
    assert_eq!(clipboard.pixels.len(), 32 * 32 * 4);
    assert_eq!(clipboard.mask.len(), 32 * 32);
    assert!(clipboard.mask.iter().all(|value| *value == 255));

    let pasted = canvas
        .paste_clipboard(device, queue, &clipboard, [8, 8])
        .expect("le college doit reussir");
    assert_eq!(canvas.layers.len(), 3);
    assert_eq!(canvas.active_layer, pasted);

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), 2);
    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.layers.len(), 3);
}

#[test]
#[ignore = "GPU headless requis"]
fn canvas_resize_is_undoable_and_redoable() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 64, 48);
    let added = canvas.add_layer(device, queue, "Avant redimensionnement".to_string());
    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: added });
    let layers_before = canvas.layers.len();

    canvas.resize_canvas(device, queue, 96, 80);
    assert_eq!((canvas.width, canvas.height), (96, 80));
    assert_eq!(canvas.undo_stack.len(), 2);

    assert!(canvas.undo(device, queue));
    assert_eq!((canvas.width, canvas.height), (64, 48));
    assert_eq!(canvas.selection_cpu_mask.len(), 64 * 48);
    // L'historique anterieur au redimensionnement est toujours present.
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.layers.len(), layers_before - 1);

    assert!(canvas.redo(device, queue));
    assert!(canvas.redo(device, queue));
    assert_eq!((canvas.width, canvas.height), (96, 80));
    assert_eq!(canvas.selection_cpu_mask.len(), 96 * 80);
}
