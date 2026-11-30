//! Selection multiple de calques, lots d'annulation et cache de composition.

mod common;

use std::collections::BTreeSet;

use logiciel_dessin::canvas::{Canvas, UndoAction};

/// IDs des calques aux indices donnes, dans l'ordre croissant des IDs.
fn layer_ids(canvas: &Canvas, indices: &[usize]) -> Vec<usize> {
    indices
        .iter()
        .map(|&index| canvas.layers[index].id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[test]
#[ignore = "GPU headless requis"]
fn select_layer_only_and_toggle_layer_selection() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());

    canvas.select_layer_only(lower);
    assert_eq!(canvas.selected_layer_indices(), vec![lower]);
    assert_eq!(canvas.selection_snapshot(), layer_ids(&canvas, &[lower]));
    assert!(canvas.is_layer_selected(lower));
    assert!(!canvas.is_layer_selected(upper));
    assert_eq!(canvas.active_layer, lower);

    // Un index hors bornes ne modifie ni la selection ni le calque actif.
    canvas.select_layer_only(usize::MAX);
    canvas.toggle_layer_selection(usize::MAX);
    assert_eq!(canvas.selected_layer_indices(), vec![lower]);
    assert_eq!(canvas.active_layer, lower);

    canvas.toggle_layer_selection(upper);
    assert_eq!(canvas.selected_layer_indices(), vec![lower, upper]);
    assert_eq!(
        canvas.selection_snapshot(),
        layer_ids(&canvas, &[lower, upper])
    );
    assert_eq!(canvas.active_layer, upper);

    // Retirer le calque actif transfere l'activite au premier calque selectionne.
    canvas.toggle_layer_selection(upper);
    assert_eq!(canvas.selected_layer_indices(), vec![lower]);
    assert_eq!(canvas.active_layer, lower);

    // Retirer le dernier calque selectionne le conserve.
    canvas.toggle_layer_selection(lower);
    assert_eq!(canvas.selected_layer_indices(), vec![lower]);
    assert_eq!(canvas.active_layer, lower);

    // Ajouter un calque le rend actif.
    canvas.toggle_layer_selection(upper);
    assert_eq!(canvas.selected_layer_indices(), vec![lower, upper]);
    assert_eq!(canvas.active_layer, upper);
}

#[test]
#[ignore = "GPU headless requis"]
fn reconcile_layer_selection_drops_ghost_ids_and_keeps_active() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());
    let ghosts = [9_000_001, 9_000_002];

    // Les IDs fantomes sont retires, le calque actif (non selectionne) est ajoute.
    canvas.selected_layer_ids.clear();
    canvas.selected_layer_ids.insert(ghosts[0]);
    canvas.selected_layer_ids.insert(ghosts[1]);
    canvas.selected_layer_ids.insert(canvas.layers[lower].id);
    canvas.active_layer = upper;
    canvas.reconcile_layer_selection();
    assert_eq!(
        canvas.selection_snapshot(),
        layer_ids(&canvas, &[lower, upper])
    );
    assert_eq!(canvas.selected_layer_indices(), vec![lower, upper]);
    assert!(canvas.is_layer_selected(upper));

    // Un index actif hors bornes est clampe et l'ensemble jamais vide.
    canvas.active_layer = usize::MAX;
    canvas.selected_layer_ids.clear();
    canvas.selected_layer_ids.insert(ghosts[0]);
    canvas.reconcile_layer_selection();
    assert_eq!(canvas.active_layer, canvas.layers.len() - 1);
    assert_eq!(
        canvas.selection_snapshot(),
        layer_ids(&canvas, &[canvas.layers.len() - 1])
    );

    // Sans ID valide, le calque actif dans les bornes devient la selection.
    canvas.active_layer = 0;
    canvas.selected_layer_ids.clear();
    canvas.selected_layer_ids.insert(ghosts[1]);
    canvas.reconcile_layer_selection();
    assert_eq!(canvas.selection_snapshot(), layer_ids(&canvas, &[0]));
}

#[test]
#[ignore = "GPU headless requis"]
fn layer_selection_change_is_one_undo_step() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());
    canvas.select_layer_only(lower);

    let prev_ids = canvas.selection_snapshot();
    let depth = canvas.undo_stack.len();
    let next_ids = vec![9_000_003, canvas.layers[upper].id, canvas.layers[lower].id];
    canvas.push_layer_selection_change(prev_ids.clone(), next_ids);

    // L'ID fantome est ignore et l'ordre des IDs appliques reste trie.
    let applied_ids = layer_ids(&canvas, &[lower, upper]);
    assert_eq!(canvas.selection_snapshot(), applied_ids);
    assert_eq!(canvas.active_layer, upper);
    assert_eq!(canvas.undo_stack.len(), depth + 1);
    assert!(canvas.redo_stack.is_empty());
    assert!(matches!(
        &canvas.undo_stack[depth],
        UndoAction::SelectionChanged { .. }
    ));

    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.selection_snapshot(), prev_ids);
    assert_eq!(canvas.undo_stack.len(), depth);
    assert_eq!(canvas.redo_stack.len(), 1);

    assert!(canvas.redo(device, queue));
    assert_eq!(canvas.selection_snapshot(), applied_ids);
    assert!(canvas.is_layer_selected(canvas.active_layer));
    assert_eq!(canvas.undo_stack.len(), depth + 1);
    assert!(canvas.redo_stack.is_empty());
}

#[test]
#[ignore = "GPU headless requis"]
fn batch_of_visibility_changes_is_one_undo_step() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());

    // Etat deja applique : le lot ne fait que l'enregistrer dans l'historique.
    canvas.layers[lower].visible = true;
    canvas.layers[upper].visible = false;
    let depth = canvas.undo_stack.len();
    canvas.push_batch(Vec::new());
    assert_eq!(canvas.undo_stack.len(), depth);

    canvas.push_batch(vec![
        UndoAction::LayerVisibilityChanged {
            layer_idx: lower,
            old_visible: false,
            new_visible: true,
        },
        UndoAction::LayerVisibilityChanged {
            layer_idx: upper,
            old_visible: true,
            new_visible: false,
        },
    ]);
    assert_eq!(canvas.undo_stack.len(), depth + 1);
    assert!(canvas.redo_stack.is_empty());
    assert!(matches!(
        &canvas.undo_stack[depth],
        UndoAction::Batch { actions } if actions.len() == 2
    ));

    assert!(canvas.undo(device, queue));
    assert!(!canvas.layers[lower].visible);
    assert!(canvas.layers[upper].visible);
    assert_eq!(canvas.undo_stack.len(), depth);
    assert_eq!(canvas.redo_stack.len(), 1);
    assert!(matches!(
        &canvas.redo_stack[0],
        UndoAction::Batch { actions } if actions.len() == 2
    ));

    assert!(canvas.redo(device, queue));
    assert!(canvas.layers[lower].visible);
    assert!(!canvas.layers[upper].visible);
    assert_eq!(canvas.undo_stack.len(), depth + 1);
    assert!(canvas.redo_stack.is_empty());
}

#[test]
#[ignore = "GPU headless requis"]
fn composition_generation_tracks_structural_mutations() {
    let (device, queue) = common::require_headless_gpu();
    let mut canvas = Canvas::new(device, queue, 32, 32);
    let lower = canvas.add_layer(device, queue, "Bas".to_string());
    let upper = canvas.add_layer(device, queue, "Haut".to_string());
    let layer_count = canvas.layers.len();
    let names_before = canvas
        .layers
        .iter()
        .map(|layer| layer.name.clone())
        .collect::<Vec<_>>();

    let base = canvas.composition_generation;
    assert!(canvas.move_layer_up(lower));
    assert_eq!(canvas.layers.len(), layer_count);
    assert_eq!(canvas.layers[lower].name, names_before[upper]);
    assert_eq!(canvas.composition_generation, base + 1);

    // Un deplacement refuse ne doit pas invalider le cache.
    assert!(!canvas.move_layer_up(0));
    assert_eq!(canvas.composition_generation, base + 1);

    let before_resize = canvas.composition_generation;
    canvas.resize_canvas(device, queue, 48, 40);
    assert_eq!((canvas.width, canvas.height), (48, 40));
    assert_eq!(canvas.layers.len(), layer_count);
    // Les textures systeme et la pile de calques sont toutes deux remplacees :
    // le cache doit etre invalide au moins une fois.
    assert!(
        canvas.composition_generation > before_resize,
        "generation apres redimensionnement : {} <= {}",
        canvas.composition_generation,
        before_resize
    );
}
