use super::*;
use logiciel_dessin::app::{
    InputModifiers, clear_keyboard_focus, should_activate_loupe, should_consume_tab,
};
use winit::event::{ElementState, MouseButton, TouchPhase};
use winit::keyboard::{Key, NamedKey};

impl App {
    pub(super) fn route_window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let (Some(wgpu_ctx), Some(app_state), Some(egui_state)) = (
            &mut self.wgpu_ctx,
            &mut self.app_state,
            &mut self.egui_state,
        ) else {
            return;
        };

        let ppp = self.egui_ctx.pixels_per_point();
        let shortcuts_blocked = app_state.are_shortcuts_blocked(&self.egui_ctx);
        let mut consumed_by_app = false;

        // Tab et Echap (volet pinceau) sont traites avant egui : sinon le
        // focus se promene dans le dock gauche et le Tab suivant selectionne
        // un outil au lieu de basculer l'interface.
        if let WindowEvent::KeyboardInput { event: key, .. } = &event {
            let pressed = key.state == ElementState::Pressed;
            if matches!(key.logical_key.as_ref(), Key::Named(NamedKey::Tab))
                && should_consume_tab(pressed, key.repeat, shortcuts_blocked)
            {
                app_state.toggle_fullscreen();
                clear_keyboard_focus(&self.egui_ctx);
                wgpu_ctx.window.request_redraw();
                consumed_by_app = true;
            } else if pressed
                && app_state.brush_popup_open
                && matches!(key.logical_key.as_ref(), Key::Named(NamedKey::Escape))
            {
                app_state.close_brush_popup();
                clear_keyboard_focus(&self.egui_ctx);
                wgpu_ctx.window.request_redraw();
                consumed_by_app = true;
            }
        }

        if !consumed_by_app {
            let egui_resp = egui_state.on_window_event(&wgpu_ctx.window, &event);
            if egui_resp.repaint {
                wgpu_ctx.window.request_redraw();
            }
        }

        let canvas_accepts_pointer = |position: [f32; 2]| {
            app_state.is_pointer_over_canvas(position, ppp)
                && !app_state.has_modal_dialog()
                && !self.egui_ctx.egui_is_using_pointer()
                && !self
                    .egui_ctx
                    .layer_id_at(egui::pos2(position[0] / ppp, position[1] / ppp))
                    .is_some_and(|layer| {
                        matches!(layer.order, egui::Order::Middle | egui::Order::Foreground)
                    })
        };
        let pointer_over_canvas = canvas_accepts_pointer(self.cursor_pos);
        let touch_over_canvas = if let WindowEvent::Touch(touch) = &event {
            canvas_accepts_pointer([touch.location.x as f32, touch.location.y as f32])
        } else {
            false
        };

        let screen_size = [
            wgpu_ctx.surface_config.width as f32,
            wgpu_ctx.surface_config.height as f32,
        ];

        match event {
            WindowEvent::Focused(false) => {
                if self.is_left_pressed || app_state.is_panning {
                    app_state.handle_pointer_up(&wgpu_ctx.queue, &wgpu_ctx.device);
                }
                self.is_left_pressed = false;
                self.is_touch_active = false;
                self.current_pressure = 1.0;
                self.modifiers = winit::keyboard::ModifiersState::empty();
                app_state.set_modifiers(InputModifiers::new(false, false, false));
                app_state.set_alt_pressed(false, &wgpu_ctx.device, &wgpu_ctx.queue);
                app_state.cancel_dock_drag();
                self.egui_ctx.stop_dragging();
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::CloseRequested => {
                app_state.request_quit();
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::DroppedFile(path)
                if path.extension().and_then(|e| e.to_str()) == Some("agd") =>
            {
                app_state.pending_path = Some(path.clone());
                app_state.request_open_project(&wgpu_ctx.device, &wgpu_ctx.queue);
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::Resized(new_size) if new_size.width > 0 && new_size.height > 0 => {
                wgpu_ctx.surface_config.width = new_size.width;
                wgpu_ctx.surface_config.height = new_size.height;
                wgpu_ctx
                    .surface
                    .configure(&wgpu_ctx.device, &wgpu_ctx.surface_config);
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_pos = [position.x as f32, position.y as f32];

                if self.is_touch_active {
                    return;
                }

                if app_state.is_alt_pressed
                    && app_state.is_pointer_over_canvas(self.cursor_pos, ppp)
                {
                    app_state.update_cursor_hover(
                        self.cursor_pos,
                        screen_size,
                        &wgpu_ctx.device,
                        &wgpu_ctx.queue,
                    );
                    wgpu_ctx.window.request_redraw();
                }

                if self.is_left_pressed || app_state.is_panning {
                    app_state.handle_pointer_move(
                        self.cursor_pos,
                        screen_size,
                        self.current_pressure,
                    );
                    wgpu_ctx.window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                app_state.set_modifiers(InputModifiers::new(
                    self.modifiers.shift_key(),
                    self.modifiers.alt_key(),
                    self.modifiers.control_key(),
                ));
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let Key::Named(NamedKey::Alt) = event.logical_key.as_ref() {
                    let pressed = event.state == ElementState::Pressed;
                    let activate = should_activate_loupe(
                        pressed,
                        pointer_over_canvas,
                        !pointer_over_canvas,
                        shortcuts_blocked,
                    );
                    if activate || (!pressed && app_state.is_alt_pressed) {
                        app_state.set_alt_pressed(pressed, &wgpu_ctx.device, &wgpu_ctx.queue);
                        wgpu_ctx.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.is_touch_active {
                    return;
                }

                match state {
                    ElementState::Pressed => {
                        // Un clic hors du volet le ferme sans tracer ni
                        // redemarrer un trait : il ne sert qu'a le dismiss.
                        if app_state.brush_popup_open
                            && !app_state.is_brush_popup_hit(self.cursor_pos, ppp)
                        {
                            app_state.close_brush_popup();
                            wgpu_ctx.window.request_redraw();
                            return;
                        }
                        if pointer_over_canvas
                            && !app_state.is_brush_popup_hit(self.cursor_pos, ppp)
                        {
                            if button == MouseButton::Left {
                                self.is_left_pressed = true;
                                app_state.handle_pointer_down(
                                    self.cursor_pos,
                                    screen_size,
                                    self.current_pressure,
                                    false,
                                    &wgpu_ctx.device,
                                    &wgpu_ctx.queue,
                                );
                                wgpu_ctx.window.request_redraw();
                            } else if button == MouseButton::Middle {
                                app_state.handle_pointer_down(
                                    self.cursor_pos,
                                    screen_size,
                                    self.current_pressure,
                                    true,
                                    &wgpu_ctx.device,
                                    &wgpu_ctx.queue,
                                );
                                wgpu_ctx.window.request_redraw();
                            } else if button == MouseButton::Right
                                && app_state.is_pointer_over_canvas(self.cursor_pos, ppp)
                            {
                                // Clic droit sur le canevas : bascule du volet
                                // Taille/Type, ancre a l'endroit du pointeur.
                                app_state.toggle_brush_popup_at(self.cursor_pos, ppp);
                                wgpu_ctx.window.request_redraw();
                            }
                        }
                    }
                    ElementState::Released => {
                        // Le relâchement droit ne cloture jamais un tracé et ne ferme
                        // pas le volet : la bascule se fait au prochain clic droit.
                        if (button == MouseButton::Left && self.is_left_pressed)
                            || (button == MouseButton::Middle && app_state.is_panning)
                        {
                            if button == MouseButton::Left {
                                self.is_left_pressed = false;
                            }
                            app_state.handle_pointer_up(&wgpu_ctx.queue, &wgpu_ctx.device);
                        }
                        wgpu_ctx.window.request_redraw();
                    }
                }
            }
            WindowEvent::Touch(touch) => {
                let pos = [touch.location.x as f32, touch.location.y as f32];
                let pressure = match touch.force {
                    Some(winit::event::Force::Normalized(f)) => f as f32,
                    Some(winit::event::Force::Calibrated {
                        force,
                        max_possible_force,
                        ..
                    }) => (force / max_possible_force).clamp(0.0, 1.0) as f32,
                    None => 1.0,
                };
                self.cursor_pos = pos;
                self.current_pressure = pressure;

                match touch.phase {
                    TouchPhase::Started => {
                        self.is_touch_active = true;
                        if touch_over_canvas {
                            self.is_left_pressed = true;
                            app_state.handle_pointer_down(
                                pos,
                                screen_size,
                                pressure,
                                false,
                                &wgpu_ctx.device,
                                &wgpu_ctx.queue,
                            );
                            wgpu_ctx.window.request_redraw();
                        }
                    }
                    TouchPhase::Moved if self.is_touch_active && self.is_left_pressed => {
                        app_state.handle_pointer_move(pos, screen_size, pressure);
                        wgpu_ctx.window.request_redraw();
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if self.is_touch_active => {
                        self.is_touch_active = false;
                        self.is_left_pressed = false;
                        app_state.handle_pointer_up(&wgpu_ctx.queue, &wgpu_ctx.device);
                        wgpu_ctx.window.request_redraw();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } if pointer_over_canvas => {
                let (dx, dy) = match delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => (x, y),
                    winit::event::MouseScrollDelta::PixelDelta(p) => {
                        (p.x as f32 / 40.0, p.y as f32 / 40.0)
                    }
                };
                if self.modifiers.control_key() {
                    app_state.handle_pan(dx, dy);
                } else {
                    app_state.handle_zoom(dy, self.cursor_pos, screen_size);
                }
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::RedrawRequested => self.draw_frame(),
            _ => {}
        }

        if self
            .app_state
            .as_ref()
            .is_some_and(|app| app.quit_confirmed)
        {
            event_loop.exit();
        }
    }
}
