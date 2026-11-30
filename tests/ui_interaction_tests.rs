//! Non-regressions du volet Taille/Type de pinceau, de Tab et des zones egui.

mod common;

use logiciel_dessin::app::{clear_keyboard_focus, should_activate_loupe, should_consume_tab};

#[test]
fn tab_is_consumed_only_on_a_fresh_press_outside_text_input() {
    assert!(should_consume_tab(true, false, false));
    assert!(!should_consume_tab(false, false, false));
    assert!(!should_consume_tab(true, true, false));
    assert!(!should_consume_tab(true, false, true));
}

#[test]
fn alt_loupe_is_limited_to_the_canvas() {
    assert!(should_activate_loupe(true, true, false, false));
    assert!(!should_activate_loupe(true, false, false, false));
    assert!(!should_activate_loupe(true, true, true, false));
    assert!(!should_activate_loupe(true, true, false, true));
    assert!(!should_activate_loupe(false, true, false, false));
}

#[test]
fn clearing_keyboard_focus_prevents_tool_selection_after_tab() {
    let ctx = egui::Context::default();
    let tool = egui::Id::unique("left_dock_tool_brush");
    ctx.memory_mut(|memory| memory.request_focus(tool));
    assert_eq!(ctx.memory(|memory| memory.focused()), Some(tool));

    clear_keyboard_focus(&ctx);

    assert_eq!(ctx.memory(|memory| memory.focused()), None);
}

#[test]
#[ignore = "GPU headless requis"]
fn brush_popup_anchor_is_fixed_once_opened() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);

    app.open_brush_popup_at([240.0, 160.0], 2.0);
    assert!(app.brush_popup_open);
    assert_eq!(app.brush_popup_anchor, Some(egui::pos2(120.0, 80.0)));

    app.brush_popup_rect = Some(egui::Rect::from_min_size(
        egui::pos2(130.0, 90.0),
        egui::vec2(200.0, 180.0),
    ));
    assert!(app.is_brush_popup_hit([300.0, 200.0], 2.0));
    assert!(!app.is_brush_popup_hit([100.0, 100.0], 2.0));

    app.close_brush_popup();
    assert!(!app.brush_popup_open);
    assert!(app.brush_popup_anchor.is_none());
    assert!(app.brush_popup_rect.is_none());
}

#[test]
#[ignore = "GPU headless requis"]
fn right_click_toggle_reanchors_the_popup_only_on_opening() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);

    app.toggle_brush_popup_at([100.0, 100.0], 1.0);
    assert!(app.brush_popup_open);
    assert_eq!(app.brush_popup_anchor, Some(egui::pos2(100.0, 100.0)));

    app.toggle_brush_popup_at([400.0, 400.0], 1.0);
    assert!(!app.brush_popup_open);
    assert!(app.brush_popup_anchor.is_none());

    app.toggle_brush_popup_at([400.0, 400.0], 1.0);
    assert_eq!(app.brush_popup_anchor, Some(egui::pos2(400.0, 400.0)));
}

#[test]
#[ignore = "GPU headless requis"]
fn canvas_hit_test_uses_the_cached_content_rect() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 64, 64);

    assert!(!app.is_pointer_over_canvas([120.0, 120.0], 1.0));
    app.canvas_content_rect = Some(egui::Rect::from_min_size(
        egui::pos2(20.0, 20.0),
        egui::vec2(600.0, 400.0),
    ));
    assert!(app.is_pointer_over_canvas([120.0, 120.0], 1.0));
    assert!(!app.is_pointer_over_canvas([10.0, 10.0], 1.0));
}
