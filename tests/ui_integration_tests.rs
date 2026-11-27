//! Intégration de la disposition ancrable, des formes symétriques et de la
//! sélection multiple de calques dans `DrawingApp::render_ui`.
//! Commande : cargo test --test ui_integration_tests

mod common;

use egui::{Event, PointerButton, Rect};
use logiciel_dessin::app::{ActiveTool, DrawingApp};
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
fn app_initializes_with_usable_dock_layout() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let app = DrawingApp::new(device, queue, 64, 64);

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
fn render_ui_places_canvas_between_docked_zones() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
        .zone_rects(screen, 36.0, 52.0, egui::vec2(320.0, 240.0));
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
fn dragging_a_panel_title_bar_docks_it_in_another_zone() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
        .zone_rects(screen, 36.0, 52.0, egui::vec2(320.0, 240.0));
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
}

/// La poignée entre zone latérale et canevas doit redimensionner la zone.
#[test]
fn dragging_zone_handle_resizes_the_dock() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
        .zone_rects(screen, 36.0, 52.0, egui::vec2(320.0, 240.0));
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

#[test]
fn shape_commit_uses_symmetry_masks() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
fn multi_layer_edits_are_grouped_in_one_undo_entry() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
fn layer_selection_changes_are_undoable() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        return;
    };
    let mut app = DrawingApp::new(device, queue, 64, 64);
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
