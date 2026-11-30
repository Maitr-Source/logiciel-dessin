mod frame;
mod input;
mod window;

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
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
    modifiers: winit::keyboard::ModifiersState,
    is_left_pressed: bool,
    current_pressure: f32,
    is_touch_active: bool,
    anim_time: f32,
    last_frame_instant: std::time::Instant,
    next_autosave_poll: std::time::Instant,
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
            modifiers: winit::keyboard::ModifiersState::empty(),
            is_left_pressed: false,
            current_pressure: 1.0,
            is_touch_active: false,
            anim_time: 0.0,
            last_frame_instant: std::time::Instant::now(),
            next_autosave_poll: std::time::Instant::now(),
            device_lost_reported: false,
            device_lost_rx: None,
            last_animated_redraw: std::time::Instant::now(),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.create_window(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        self.route_window_event(event_loop, window_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Pendant un trait ou un panoramique, ne jamais bloquer l'event loop :
        // ControlFlow::Poll genere des RedrawRequests immediats pour que le
        // tracé suive la souris a la milliseconde pres.
        let should_poll = self.is_left_pressed
            || self
                .app_state
                .as_ref()
                .is_some_and(|app| app.is_drawing || app.is_panning);
        let autosave_deadline = if self.device_lost_reported {
            None
        } else {
            self.app_state.as_ref().and_then(|app| {
                if app.autosave_in_progress() {
                    Some(self.next_autosave_poll)
                } else {
                    app.autosave_due_at()
                }
            })
        };
        if let Some(deadline) = autosave_deadline
            && deadline <= std::time::Instant::now()
            && let Some(context) = &self.wgpu_ctx
        {
            context.window.request_redraw();
        }
        event_loop.set_control_flow(if should_poll {
            ControlFlow::Poll
        } else {
            autosave_deadline.map_or(ControlFlow::Wait, |deadline| {
                let now = std::time::Instant::now();
                ControlFlow::WaitUntil(if deadline <= now {
                    now + std::time::Duration::from_millis(16)
                } else {
                    deadline
                })
            })
        });
    }
}

pub fn run() {
    logiciel_dessin::error_log::install();
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            logiciel_dessin::error_log::log_error("Creation de l'EventLoop", &err);
            eprintln!("Échec de création de l'EventLoop : {}", err);
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = App::new();
    if let Err(err) = event_loop.run_app(&mut app) {
        logiciel_dessin::error_log::log_error("Boucle principale", &err);
        eprintln!("Erreur dans la boucle principale : {}", err);
    }
    logiciel_dessin::error_log::log("INFO", "arret normal");
}
