use super::*;
use winit::dpi::PhysicalSize;
#[cfg(windows)]
use winit::platform::windows::{WindowAttributesExtWindows, WindowExtWindows};

impl App {
    pub(super) fn create_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.wgpu_ctx.is_some() {
            return;
        }

        // Une seule image, une seule icone : la barre de titre (ICON_SMALL) et
        // la barre des taches Windows (ICON_BIG) doivent afficher exactement le
        // meme logo, sinon Windows peut retomber sur l'icone generique du
        // processus au moment du regroupement de la fenetre.
        let logo_bytes = logiciel_dessin::logo::generate_app_logo(64);
        let app_icon = winit::window::Icon::from_rgba(logo_bytes, 64, 64).ok();

        let mut win_attr = Window::default_attributes()
            .with_title("Atelier Dessin Rust - Studio Réactif")
            .with_inner_size(PhysicalSize::new(1280, 800));

        if let Some(ref icon) = app_icon {
            win_attr = win_attr.with_window_icon(Some(icon.clone()));
        }
        #[cfg(windows)]
        if let Some(ref icon) = app_icon {
            win_attr = win_attr.with_taskbar_icon(Some(icon.clone()));
        }

        let window = Arc::new(match event_loop.create_window(win_attr) {
            Ok(window) => window,
            Err(err) => {
                logiciel_dessin::error_log::log_error("Creation de la fenetre", &err);
                eprintln!("Impossible de créer la fenêtre : {}", err);
                event_loop.exit();
                return;
            }
        });
        if let Some(ref icon) = app_icon {
            window.set_window_icon(Some(icon.clone()));
        }
        #[cfg(windows)]
        if let Some(ref icon) = app_icon {
            window.set_taskbar_icon(Some(icon.clone()));
        }

        let instance = wgpu::Instance::default();
        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(err) => {
                logiciel_dessin::error_log::log_error("Creation de la surface GPU", &err);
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
                    logiciel_dessin::error_log::log_error("Adaptateur GPU", &err);
                    eprintln!(
                        "Impossible de trouver un adaptateur GPU compatible : {}",
                        err
                    );
                    event_loop.exit();
                    return;
                }
            };

        let adapter_info = adapter.get_info();
        logiciel_dessin::error_log::log(
            "INFO",
            &format!(
                "GPU : {} ({:?}, pilote {} {}). Mise à l'échelle : {:.0} %",
                adapter_info.name,
                adapter_info.backend,
                adapter_info.driver,
                adapter_info.driver_info,
                window.scale_factor() * 100.0,
            ),
        );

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
                    logiciel_dessin::error_log::log_error(
                        "Initialisation du peripherique GPU",
                        &err,
                    );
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
                logiciel_dessin::error_log::log(
                    "ERREUR",
                    "Configuration de la surface : aucun format disponible",
                );
                eprintln!("Impossible de configurer la surface : aucun format disponible");
                event_loop.exit();
                return;
            }
        };
        // `AutoVsync` choose Fifo/FifoRelaxed : `get_current_texture()` peut
        // attendre une place dans une file de 3 images, ce qui ajoute une
        // latence perceptible au tracé. Mailbox (DX12/Vulkan) garde une seule
        // image en attente, sans déchirure ni blocage ; on retombe sur le
        // mode auto si le pilote ne le propose pas.
        let present_modes = surface.get_capabilities(&adapter).present_modes;
        surface_config.present_mode = if present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::AutoVsync
        };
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
}
