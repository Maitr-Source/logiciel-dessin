//! Intégration de la disposition ancrable, des formes symétriques et de la
//! sélection multiple de calques dans `DrawingApp::render_ui`.
//! Commande : cargo test --test ui_integration_tests

mod common;

use egui::{Event, PointerButton, Rect};
use logiciel_dessin::app::{ActiveTool, InputModifiers};
use logiciel_dessin::brush::SymmetryMode;
use logiciel_dessin::canvas::UndoAction;
use logiciel_dessin::ui_layout::{DockLayout, DockZone, PanelId};

fn screen() -> Rect {
    Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))
}

#[test]
fn layout_model_supports_docking_resizing_and_floating() {
    let mut layout = DockLayout::default();
    assert_eq!(layout.panels.len(), PanelId::ALL.len());
    assert_eq!(
        layout.panel(PanelId::Color).map(|p| p.zone),
        Some(DockZone::Left)
    );
    assert_eq!(
        layout.panel(PanelId::Layers).map(|p| p.zone),
        Some(DockZone::Right)
    );
    assert_eq!(
        layout.panel(PanelId::Brush).map(|p| p.zone),
        Some(DockZone::Floating)
    );

    layout.move_or_swap(PanelId::Color, DockZone::Bottom, Some(0));
    assert_eq!(
        layout.panel(PanelId::Color).map(|p| p.zone),
        Some(DockZone::Bottom)
    );
    assert_eq!(
        layout.panels_in_zone(DockZone::Bottom),
        vec![PanelId::Color]
    );

    layout.resize_zone(DockZone::Bottom, 10_000.0);
    assert!(layout.bottom_height > 0.0);
    layout.resize_zone(DockZone::Floating, 123.0);

    let [left, right, bottom] = layout.zone_rects(screen(), 36.0, 52.0, egui::vec2(320.0, 240.0));
    assert!(left.right() < right.left());
    assert!(bottom.top() > left.top());
    assert!(layout.floating_rect(PanelId::Brush, screen()).is_some());
}

#[test]
#[ignore = "GPU headless requis"]
fn app_initializes_with_usable_dock_layout() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, app) = common::app_with_temp_profile(device, queue, 64, 64);

    let total: usize = DockZone::ALL
        .iter()
        .map(|zone| app.ui_layout.panels_in_zone(*zone).len())
        .sum();
    assert_eq!(total, PanelId::ALL.len());
    for id in PanelId::ALL {
        assert!(app.ui_layout.panel(id).is_some());
    }
}

#[test]
#[ignore = "GPU headless requis"]
fn render_ui_places_canvas_between_docked_zones() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.ui_layout = DockLayout::default();
    if let Some(panel) = app.ui_layout.panel_mut(PanelId::Brush) {
        panel.open = false;
    }
    let screen = screen();

    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(screen),
        ..egui::RawInput::default()
    };
    let mut output = ctx.run_ui(input, |ui| app.render_ui(ui, device, queue));
    output.textures_delta.clear();

    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let content = app.canvas_content_rect.expect("rectangle de toile calculé");
    assert!(content.min.x >= zones[0].right() - 1.0);
    assert!(content.max.x <= zones[1].left() + 1.0);
    assert!(content.min.y >= 36.0 - 1.0);
    assert!(content.width() > 100.0 && content.height() > 100.0);
}

fn frame(screen: Rect, events: Vec<Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(screen),
        events,
        ..Default::default()
    }
}

/// La barre de titre d'une fenetre doit declencher le changement de zone :
/// c'est le defaut non detecte par les tests purement modeles.
#[test]
#[ignore = "GPU headless requis"]
fn dragging_a_panel_title_bar_docks_it_in_another_zone() {
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.ui_layout = DockLayout::default();
    app.show_welcome_screen = false;
    app.recovery_candidate = None;
    if let Some(panel) = app.ui_layout.panel_mut(PanelId::Brush) {
        panel.open = false;
    }
    let screen = screen();
    let ctx = egui::Context::default();

    // Deux images d'attente : la premiere fenetre est une passe de dimensionnement.
    for _ in 0..2 {
        let mut output = ctx.run_ui(frame(screen, Vec::new()), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }

    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let left = zones[0];
    let title = egui::pos2(
        left.left() + 6.0 + (left.width() - 12.0) * 0.5,
        left.top() + 6.0 + 12.0,
    );
    let target = egui::pos2(zones[1].center().x, zones[1].center().y);

    let mut steps = vec![
        vec![Event::PointerMoved(title)],
        vec![Event::PointerMoved(title)],
    ];
    steps.push(vec![Event::PointerButton {
        pos: title,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        steps.push(vec![Event::PointerMoved(egui::pos2(
            title.x + (target.x - title.x) * t,
            title.y + (target.y - title.y) * t,
        ))]);
    }
    steps.push(vec![Event::PointerButton {
        pos: target,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);

    for events in steps {
        let mut output = ctx.run_ui(frame(screen, events), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }

    assert_eq!(
        app.ui_layout.panel(PanelId::Color).map(|panel| panel.zone),
        Some(DockZone::Right),
        "un panneau glisse sur la zone droite doit y etre ancre"
    );

    let saved_path = profile.path().join("layout.txt");
    assert!(saved_path.is_file());
    let saved_layout = DockLayout::load_from_path(&saved_path);
    assert_eq!(
        saved_layout.panel(PanelId::Color).map(|panel| panel.zone),
        Some(DockZone::Right)
    );
}

/// La poignée entre zone latérale et canevas doit redimensionner la zone.
#[test]
#[ignore = "GPU headless requis"]
fn dragging_zone_handle_resizes_the_dock() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.ui_layout = DockLayout::default();
    app.show_welcome_screen = false;
    app.recovery_candidate = None;
    if let Some(panel) = app.ui_layout.panel_mut(PanelId::Brush) {
        panel.open = false;
    }
    let screen = screen();
    let ctx = egui::Context::default();

    for _ in 0..2 {
        let mut output = ctx.run_ui(frame(screen, Vec::new()), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }

    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let handle = egui::pos2(zones[0].right(), zones[0].center().y);
    let initial = app.ui_layout.left_width;

    let mut steps = vec![
        vec![Event::PointerMoved(handle)],
        vec![Event::PointerMoved(handle)],
    ];
    steps.push(vec![Event::PointerButton {
        pos: handle,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    }]);
    for step in 1..=4 {
        steps.push(vec![Event::PointerMoved(
            handle + egui::vec2(15.0 * step as f32, 0.0),
        )]);
    }
    steps.push(vec![Event::PointerButton {
        pos: handle + egui::vec2(60.0, 0.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    }]);

    for events in steps {
        let mut output = ctx.run_ui(frame(screen, events), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }

    assert!(
        app.ui_layout.left_width > initial + 30.0,
        "la zone gauche doit s'elargir quand sa poignee est glissee"
    );
}

/// Le Dock d'outils flottant en bas doit etre cliquable (choix de l'outil) et
/// la bande libre sous la toile doit rester reservee au Dock.
fn dock_pointer(screen: Rect, zones: [Rect; 3], item_center_offset: f32) -> egui::Pos2 {
    // Dock horizontal : 618 px de long (poignee comprise), centre dans la zone
    // de toile entre les panneaux lateraux, capsule a 12 px du bord bas.
    let center_x = (zones[0].right() + zones[1].left()) * 0.5;
    egui::pos2(
        center_x - 309.0 + item_center_offset,
        screen.bottom() - 42.0,
    )
}

#[test]
#[ignore = "GPU headless requis"]
fn bottom_dock_selects_tool_and_keeps_canvas_clearance() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.ui_layout = DockLayout::default();
    app.show_welcome_screen = false;
    app.recovery_candidate = None;
    app.status_message = None;
    if let Some(panel) = app.ui_layout.panel_mut(PanelId::Brush) {
        panel.open = false;
    }
    let screen = screen();
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let mut output = ctx.run_ui(frame(screen, Vec::new()), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }
    let content = app.canvas_content_rect.expect("rectangle de toile calculé");
    assert!(
        content.max.y <= screen.bottom() - 96.0 + 1.0,
        "la toile doit laisser la bande du Dock libre : {:?}",
        content
    );

    // Index 1 du Dock (Gomme) : 16 px de poignee puis 76 px jusqu'au centre.
    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let eraser = dock_pointer(screen, zones, 92.0);
    let undo_before = app.canvas.undo_stack.len();
    let steps = vec![
        vec![Event::PointerMoved(eraser)],
        vec![Event::PointerButton {
            pos: eraser,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }],
        vec![Event::PointerButton {
            pos: eraser,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }],
    ];
    for events in steps {
        let mut output = ctx.run_ui(frame(screen, events), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }
    assert_eq!(app.active_tool, ActiveTool::Eraser);
    assert_eq!(app.canvas.undo_stack.len(), undo_before);
    assert!(app.pending_dabs.is_empty());
}

/// Glisser la poignee du Dock vers le haut doit l'attacher au bord superieur
/// et enregistrer ce bord dans layout.txt.
#[test]
#[ignore = "GPU headless requis"]
fn dragging_dock_grip_to_top_edge_docks_and_persists() {
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.ui_layout = DockLayout::default();
    app.show_welcome_screen = false;
    app.recovery_candidate = None;
    app.status_message = None;
    let screen = screen();
    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let center_x = (zones[0].right() + zones[1].left()) * 0.5;
    // Poignee : debut de capsule + 9 px de marge + 6 px (moitie de la poignee).
    let grip = egui::pos2(center_x - 309.0 + 15.0, screen.bottom() - 42.0);
    let target = egui::pos2(center_x, screen.top() + 40.0);
    let ctx = egui::Context::default();
    for _ in 0..2 {
        let mut output = ctx.run_ui(frame(screen, Vec::new()), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }
    let press = |pos: egui::Pos2| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    };
    let release = |pos: egui::Pos2| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    };
    let mut steps: Vec<Vec<Event>> = vec![
        vec![Event::PointerMoved(grip)],
        vec![Event::PointerMoved(grip)],
        vec![press(grip)],
    ];
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        steps.push(vec![Event::PointerMoved(egui::pos2(
            grip.x + (target.x - grip.x) * t,
            grip.y + (target.y - grip.y) * t,
        ))]);
    }
    steps.push(vec![Event::PointerMoved(target)]);
    steps.push(vec![release(target)]);
    for events in steps {
        let mut output = ctx.run_ui(frame(screen, events), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }
    // Quelques images pour l'animation d'aimantation.
    for _ in 0..4 {
        let mut output = ctx.run_ui(frame(screen, Vec::new()), |ui| {
            app.render_ui(ui, device, queue);
        });
        output.textures_delta.clear();
    }
    assert_eq!(
        app.ui_layout.tool_dock_edge,
        logiciel_dessin::ui_layout::DockEdge::Top,
        "le Dock glisse vers le haut doit s'attacher au bord superieur"
    );
    let saved =
        logiciel_dessin::ui_layout::DockLayout::load_from_path(&profile.path().join("layout.txt"));
    assert_eq!(
        saved.tool_dock_edge,
        logiciel_dessin::ui_layout::DockEdge::Top
    );
    // Le bord superieur reserve la bande de 96 px : la toile commence plus bas.
    let content = app.canvas_content_rect.expect("rectangle de toile calculé");
    assert!(
        content.min.y >= 36.0 + 96.0 - 1.0,
        "la bande du Dock en haut doit etre libre : {:?}",
        content
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn shape_commit_uses_symmetry_masks() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.active_tool = ActiveTool::Rectangle;
    app.shape_start = Some([12.0, 12.0]);
    app.shape_current = Some([24.0, 24.0]);
    app.symmetry_settings.mode = SymmetryMode::Horizontal;

    app.commit_shape(queue, device);

    let message = app.status_message.expect("message de tracé").0;
    assert!(message.contains("symétrie"), "{message}");
    assert!(app.shape_start.is_none() && app.shape_current.is_none());
}

#[test]
#[ignore = "GPU headless requis"]
fn radial4_rectangle_drag_preserves_filled_and_outlined_squares() {
    let (device, queue) = common::require_headless_gpu();
    let size = 128;
    let screen_size = [size as f32; 2];
    let start = [28.0, 22.0];
    let end = [40.0, 27.0];

    for filled in [false, true] {
        for centered_square in [false, true] {
            let (_profile, mut app) = common::app_with_temp_profile(device, queue, size, size);
            app.canvas.add_layer(device, queue, "Formes".to_string());
            app.active_tool = ActiveTool::Rectangle;
            app.shape_settings.filled = filled;
            app.shape_settings.stroke_width = 4.0;
            app.brush_settings.opacity = 1.0;
            app.symmetry_settings.mode = SymmetryMode::Radial4;
            app.zoom = 1.0;
            app.pan = [0.0; 2];
            app.set_modifiers(InputModifiers::new(centered_square, centered_square, false));

            app.handle_pointer_down(start, screen_size, 1.0, false, device, queue);
            app.handle_pointer_move(end, screen_size, 1.0);
            app.handle_pointer_up(queue, device);

            let pixels = app
                .canvas
                .read_texture_pixels(
                    device,
                    queue,
                    &app.canvas.layers[app.canvas.active_layer].texture,
                )
                .expect("lecture du calque des formes");
            let (left, top, right, bottom) = if centered_square {
                (16, 10, 40, 34)
            } else {
                (28, 22, 40, 27)
            };
            for y in 0..size {
                for x in 0..size {
                    // Ramène les centres des pixels des quatre quarts vers l'original.
                    let expected = [
                        (x, y),
                        (y, size - 1 - x),
                        (size - 1 - x, size - 1 - y),
                        (size - 1 - y, x),
                    ]
                    .into_iter()
                    .any(|(u, v)| {
                        let inside = (left..right).contains(&u) && (top..bottom).contains(&v);
                        let interior = (left + 2..right - 2).contains(&u)
                            && (top + 2..bottom - 2).contains(&v);
                        inside && (filled || !interior)
                    });
                    let alpha = pixels[((y * size + x) * 4 + 3) as usize];
                    assert_eq!(
                        alpha,
                        if expected { 255 } else { 0 },
                        "pixel ({x}, {y}), plein={filled}, Maj+Alt={centered_square}",
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "GPU headless requis"]
fn multi_layer_edits_are_grouped_in_one_undo_entry() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.canvas.add_layer(device, queue, "A".to_string());
    app.canvas.add_layer(device, queue, "B".to_string());
    app.canvas.select_layer_only(1);
    app.canvas.toggle_layer_selection(2);
    assert_eq!(app.canvas.selected_layer_indices(), vec![1, 2]);

    let before = app.canvas.undo_stack.len();
    app.clear_selected_layers(device, queue);
    assert_eq!(app.canvas.undo_stack.len(), before + 1);
    let cleared = match app.canvas.undo_stack.last() {
        Some(UndoAction::Batch { actions }) => actions
            .iter()
            .filter(|action| matches!(action, UndoAction::LayerCleared { .. }))
            .count(),
        _ => panic!("lot d'annulation attendu"),
    };
    assert_eq!(cleared, 2);

    app.move_selected_layers(true);
    assert_eq!(app.canvas.undo_stack.len(), before + 2);
    assert!(matches!(
        app.canvas.undo_stack.last(),
        Some(UndoAction::Batch { .. })
    ));
}

#[test]
#[ignore = "GPU headless requis"]
fn layer_selection_changes_are_undoable() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);
    app.canvas.add_layer(device, queue, "A".to_string());
    app.canvas.add_layer(device, queue, "B".to_string());

    let initial = app.canvas.selection_snapshot();
    app.canvas.select_layer_only(1);
    app.canvas.toggle_layer_selection(2);
    let selected = app.canvas.selection_snapshot();
    assert_eq!(selected.len(), 2);
    app.canvas
        .push_layer_selection_change(initial.clone(), selected.clone());

    assert!(app.canvas.undo(device, queue));
    assert_eq!(app.canvas.selection_snapshot(), initial);
    assert!(app.canvas.redo(device, queue));
    assert_eq!(app.canvas.selection_snapshot(), selected);
}
