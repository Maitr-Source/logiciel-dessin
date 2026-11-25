#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use logiciel_dessin::app::DrawingApp;
use logiciel_dessin::viewport::{SelectionOverlayRenderer, ViewportRenderer};

struct WgpuContext {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
}

struct App {
    wgpu_ctx: Option<WgpuContext>,
    app_state: Option<DrawingApp>,
    viewport_renderer: Option<ViewportRenderer>,
    selection_overlay_renderer: Option<SelectionOverlayRenderer>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    egui_renderer: Option<egui_wgpu::Renderer>,

    cursor_pos: [f32; 2],
    is_left_pressed: bool,
    current_pressure: f32,
    is_touch_active: bool,
    anim_time: f32,
    last_frame_instant: std::time::Instant,
    device_lost_reported: bool,
    device_lost_rx: Option<std::sync::mpsc::Receiver<(wgpu::DeviceLostReason, String)>>,
    last_animated_redraw: std::time::Instant,
}

impl App {
    pub fn new() -> Self {
        Self {
            wgpu_ctx: None,
            app_state: None,
            viewport_renderer: None,
            selection_overlay_renderer: None,
            egui_ctx: egui::Context::default(),
            egui_state: None,
            egui_renderer: None,
            cursor_pos: [0.0, 0.0],
            is_left_pressed: false,
            current_pressure: 1.0,
            is_touch_active: false,
            anim_time: 0.0,
            last_frame_instant: std::time::Instant::now(),
            device_lost_reported: false,
            device_lost_rx: None,
            last_animated_redraw: std::time::Instant::now(),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.wgpu_ctx.is_some() {
            return;
        }

        let logo_bytes = logiciel_dessin::logo::generate_app_logo(32);
        let window_icon = winit::window::Icon::from_rgba(logo_bytes, 32, 32).ok();

        let mut win_attr = Window::default_attributes()
            .with_title("Atelier Dessin Rust - Studio Réactif")
            .with_inner_size(PhysicalSize::new(1280, 800));

        if let Some(ref icon) = window_icon {
            win_attr = win_attr.with_window_icon(Some(icon.clone()));
        }

        let window = Arc::new(match event_loop.create_window(win_attr) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("Impossible de créer la fenêtre : {}", err);
                event_loop.exit();
                return;
            }
        });
        if let Some(ref icon) = window_icon {
            window.set_window_icon(Some(icon.clone()));
        }

        let instance = wgpu::Instance::default();
        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(err) => {
                eprintln!("Impossible de créer la surface GPU : {}", err);
                event_loop.exit();
                return;
            }
        };

        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })) {
                Ok(adapter) => adapter,
                Err(err) => {
                    eprintln!(
                        "Impossible de trouver un adaptateur GPU compatible : {}",
                        err
                    );
                    event_loop.exit();
                    return;
                }
            };

        let (device, queue) =
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("Primary GPU Device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: Default::default(),
                experimental_features: Default::default(),
            })) {
                Ok(device) => device,
                Err(err) => {
                    eprintln!("Échec d'initialisation du périphérique GPU : {}", err);
                    event_loop.exit();
                    return;
                }
            };

        let (lost_tx, lost_rx) = std::sync::mpsc::channel();
        device.set_device_lost_callback(move |reason, message| {
            let _ = lost_tx.send((reason, message));
        });
        self.device_lost_rx = Some(lost_rx);

        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let mut surface_config = match surface.get_default_config(&adapter, width, height) {
            Some(config) => config,
            None => {
                eprintln!("Impossible de configurer la surface : aucun format disponible");
                event_loop.exit();
                return;
            }
        };
        surface_config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &surface_config);

        let viewport_renderer = ViewportRenderer::new(&device, surface_config.format);
        let selection_overlay_renderer =
            SelectionOverlayRenderer::new(&device, surface_config.format);
        let app_state = DrawingApp::new(&device, &queue, 1920, 1080);

        let egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );

        let egui_renderer = egui_wgpu::Renderer::new(
            &device,
            surface_config.format,
            egui_wgpu::RendererOptions::default(),
        );

        self.wgpu_ctx = Some(WgpuContext {
            window: window.clone(),
            device,
            queue,
            surface,
            surface_config,
        });
        self.viewport_renderer = Some(viewport_renderer);
        self.selection_overlay_renderer = Some(selection_overlay_renderer);
        self.app_state = Some(app_state);
        self.egui_state = Some(egui_state);
        self.egui_renderer = Some(egui_renderer);

        window.request_redraw();
    }

    fn window_event(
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

        let egui_resp = egui_state.on_window_event(&wgpu_ctx.window, &event);
        if egui_resp.repaint {
            wgpu_ctx.window.request_redraw();
        }

        let is_over_egui =
            self.egui_ctx.is_pointer_over_egui() || self.egui_ctx.egui_wants_pointer_input();

        let screen_size = [
            wgpu_ctx.surface_config.width as f32,
            wgpu_ctx.surface_config.height as f32,
        ];

        match event {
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

                if app_state.is_alt_pressed {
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
            WindowEvent::KeyboardInput { event, .. }
                if !app_state.are_shortcuts_blocked(&self.egui_ctx) =>
            {
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Alt) => {
                        let pressed = event.state == ElementState::Pressed;
                        if app_state.is_alt_pressed != pressed {
                            app_state.set_alt_pressed(pressed, &wgpu_ctx.device, &wgpu_ctx.queue);
                            wgpu_ctx.window.request_redraw();
                        }
                    }
                    Key::Named(NamedKey::Tab)
                        if event.state == ElementState::Pressed && !event.repeat =>
                    {
                        app_state.toggle_fullscreen();
                        wgpu_ctx.window.request_redraw();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if self.is_touch_active {
                    return;
                }

                match state {
                    ElementState::Pressed => {
                        if !is_over_egui {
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
                            }
                        }
                    }
                    ElementState::Released => {
                        if button == MouseButton::Left {
                            self.is_left_pressed = false;
                        }
                        app_state.handle_pointer_up(&wgpu_ctx.queue, &wgpu_ctx.device);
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
                        if !is_over_egui {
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
                    TouchPhase::Moved => {
                        self.is_touch_active = true;
                        if self.is_left_pressed {
                            app_state.handle_pointer_move(pos, screen_size, pressure);
                            wgpu_ctx.window.request_redraw();
                        }
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        self.is_touch_active = false;
                        self.is_left_pressed = false;
                        app_state.handle_pointer_up(&wgpu_ctx.queue, &wgpu_ctx.device);
                        wgpu_ctx.window.request_redraw();
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } if !is_over_egui => {
                let y_delta = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => (p.y as f32) / 40.0,
                };
                app_state.handle_zoom(y_delta, self.cursor_pos, screen_size);
                wgpu_ctx.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if !self.device_lost_reported
                    && let Some(Ok((reason, _message))) =
                        self.device_lost_rx.as_ref().map(|rx| rx.try_recv())
                {
                    app_state.report_device_lost(reason);
                    self.device_lost_reported = true;
                    wgpu_ctx.window.request_redraw();
                    return;
                }
                if self.device_lost_reported {
                    return;
                }

                // 1. Soumettre tous les dabs accumulés en une SEULE passe GPU fluide
                if !app_state.pending_dabs.is_empty() {
                    let is_erase = app_state.pending_erase;
                    app_state.canvas.draw_dabs(
                        &wgpu_ctx.queue,
                        &wgpu_ctx.device,
                        &app_state.pending_dabs,
                        is_erase,
                    );
                    app_state.pending_dabs.clear();
                }

                // 2. Composition unique par trame
                if app_state.canvas.needs_composite {
                    app_state
                        .canvas
                        .composite(&wgpu_ctx.queue, &wgpu_ctx.device);
                }

                let surface_texture = match wgpu_ctx.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(tex)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        wgpu_ctx
                            .surface
                            .configure(&wgpu_ctx.device, &wgpu_ctx.surface_config);
                        return;
                    }
                    _ => return,
                };

                let surface_view = surface_texture
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());

                let now = std::time::Instant::now();
                let dt = now.duration_since(self.last_frame_instant).as_secs_f32();
                self.last_frame_instant = now;
                self.anim_time += dt;

                let mut encoder =
                    wgpu_ctx
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("Main Render Encoder"),
                        });

                // 3. Rendu du Canvas
                if let Some(viewport) = &self.viewport_renderer {
                    viewport.render(
                        &mut encoder,
                        &surface_view,
                        &app_state.canvas.composite_view,
                        &wgpu_ctx.device,
                        &wgpu_ctx.queue,
                        screen_size,
                        [
                            app_state.canvas.width as f32,
                            app_state.canvas.height as f32,
                        ],
                        app_state.pan,
                        app_state.zoom,
                    );
                }

                // 3.5 Incrustation de la sélection animée (marching ants)
                if app_state.canvas.has_selection {
                    if let Some(overlay) = &self.selection_overlay_renderer {
                        overlay.render(
                            &mut encoder,
                            &surface_view,
                            &app_state.canvas.selection_mask_view,
                            &wgpu_ctx.device,
                            &wgpu_ctx.queue,
                            screen_size,
                            [
                                app_state.canvas.width as f32,
                                app_state.canvas.height as f32,
                            ],
                            app_state.pan,
                            app_state.zoom,
                            self.anim_time,
                            app_state.canvas.has_selection,
                        );
                    }
                    if self.last_animated_redraw.elapsed() >= std::time::Duration::from_millis(33) {
                        self.last_animated_redraw = std::time::Instant::now();
                        wgpu_ctx.window.request_redraw();
                    }
                }

                // 4. Rendu de l'UI egui
                let raw_input = egui_state.take_egui_input(&wgpu_ctx.window);
                let mut egui_output = self.egui_ctx.run_ui(raw_input, |ui| {
                    app_state.render_ui(ui, &wgpu_ctx.device, &wgpu_ctx.queue);
                });

                egui_state.handle_platform_output(&wgpu_ctx.window, egui_output.platform_output);

                let tris = self
                    .egui_ctx
                    .tessellate(egui_output.shapes, egui_output.pixels_per_point);

                if let Some(egui_renderer) = &mut self.egui_renderer {
                    for (id, deltas) in &egui_output.textures_delta.set {
                        for delta in deltas {
                            egui_renderer.update_texture(
                                &wgpu_ctx.device,
                                &wgpu_ctx.queue,
                                *id,
                                delta,
                            );
                        }
                    }

                    let screen_desc = egui_wgpu::ScreenDescriptor {
                        size_in_pixels: [
                            wgpu_ctx.surface_config.width,
                            wgpu_ctx.surface_config.height,
                        ],
                        pixels_per_point: egui_output.pixels_per_point,
                    };

                    egui_renderer.update_buffers(
                        &wgpu_ctx.device,
                        &wgpu_ctx.queue,
                        &mut encoder,
                        &tris,
                        &screen_desc,
                    );

                    {
                        let mut pass = encoder
                            .begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("egui Render Pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &surface_view,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Load,
                                        store: wgpu::StoreOp::Store,
                                    },
                                    depth_slice: None,
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                                multiview_mask: None,
                            })
                            .forget_lifetime();

                        egui_renderer.render(&mut pass, &tris, &screen_desc);
                    }

                    for id in &egui_output.textures_delta.free {
                        egui_renderer.free_texture(id);
                    }
                }
                egui_output.textures_delta.clear();

                wgpu_ctx.queue.submit(std::iter::once(encoder.finish()));
                wgpu_ctx.queue.present(surface_texture);

                if app_state.loupe_pending_coord.is_some()
                    && self.last_animated_redraw.elapsed() >= std::time::Duration::from_millis(33)
                {
                    self.last_animated_redraw = std::time::Instant::now();
                    wgpu_ctx.window.request_redraw();
                }
            }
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

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {}
}

fn main() {
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            eprintln!("Échec de création de l'EventLoop : {}", err);
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = App::new();
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("Erreur dans la boucle principale : {}", err);
    }
}
