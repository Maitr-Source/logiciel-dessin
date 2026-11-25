use crate::brush::{
    BrushMode, BrushSettings, BrushType, DabInstance, StrokeInterpolator, StrokePoint,
};
use crate::canvas::Canvas;
use crate::color::{DynamicPalette, hsv_color_picker, hsv_to_rgb, rgb_to_hsv};
use crate::file_browser::{FileDialogAction, FileDialogKind, FileDialogState};
use crate::layer::BlendMode;
use std::sync::mpsc;
use std::time::Instant;

/// Échantillon de loupe : couleur centrale et patch RGBA 9x9.
type LoupeSample = ([f32; 3], Vec<[u8; 4]>);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActiveTool {
    Brush,
    Eraser,
    BucketFill,
    Pan,
    Pipette,
    RectSelection,
    LassoSelection,
    Transform,
}

/// Actions qui détruisent le document courant et nécessitent une confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    NewProject,
    OpenProject,
    ResizeCanvas,
    Quit,
}

#[derive(Clone, PartialEq)]
struct DocumentState {
    undo_len: usize,
    redo_len: usize,
    width: u32,
    height: u32,
    layers: Vec<(String, bool, u32, u32)>,
    active_layer: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPreset {
    Fhd1080p,
    Uhd4k,
    Square1080,
    Square2048,
    Custom,
}

impl CanvasPreset {
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        match self {
            Self::Fhd1080p => Some((1920, 1080)),
            Self::Uhd4k => Some((3840, 2160)),
            Self::Square1080 => Some((1080, 1080)),
            Self::Square2048 => Some((2048, 2048)),
            Self::Custom => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasDialogContext {
    NewProject,
    ResizeCanvas,
}

#[derive(Debug, Clone)]
pub struct CanvasSizeDialogState {
    pub is_open: bool,
    pub context: CanvasDialogContext,
    pub width: u32,
    pub height: u32,
    pub width_input: String,
    pub height_input: String,
    pub selected_preset: CanvasPreset,
    pub error_message: Option<String>,
}

impl Default for CanvasSizeDialogState {
    fn default() -> Self {
        Self {
            is_open: false,
            context: CanvasDialogContext::NewProject,
            width: 1920,
            height: 1080,
            width_input: "1920".to_string(),
            height_input: "1080".to_string(),
            selected_preset: CanvasPreset::Fhd1080p,
            error_message: None,
        }
    }
}

impl CanvasSizeDialogState {
    pub fn open(&mut self, context: CanvasDialogContext, current_w: u32, current_h: u32) {
        self.is_open = true;
        self.context = context;
        self.width = current_w;
        self.height = current_h;
        self.width_input = current_w.to_string();
        self.height_input = current_h.to_string();
        self.error_message = None;

        self.selected_preset = match (current_w, current_h) {
            (1920, 1080) => CanvasPreset::Fhd1080p,
            (3840, 2160) => CanvasPreset::Uhd4k,
            (1080, 1080) => CanvasPreset::Square1080,
            (2048, 2048) => CanvasPreset::Square2048,
            _ => CanvasPreset::Custom,
        };
    }

    pub fn set_preset(&mut self, preset: CanvasPreset) {
        self.selected_preset = preset;
        if let Some((w, h)) = preset.dimensions() {
            self.width = w;
            self.height = h;
            self.width_input = w.to_string();
            self.height_input = h.to_string();
            self.error_message = None;
        }
    }

    pub fn validate(&mut self) -> Result<(u32, u32), String> {
        let w = match self.width_input.trim().parse::<u32>() {
            Ok(v) => v,
            Err(_) => {
                let err = "La largeur doit être un entier valide.".to_string();
                self.error_message = Some(err.clone());
                return Err(err);
            }
        };

        let h = match self.height_input.trim().parse::<u32>() {
            Ok(v) => v,
            Err(_) => {
                let err = "La hauteur doit être un entier valide.".to_string();
                self.error_message = Some(err.clone());
                return Err(err);
            }
        };

        if !(64..=8192).contains(&w) || !(64..=8192).contains(&h) {
            let err = "Les dimensions doivent être comprises entre 64 et 8192 pixels.".to_string();
            self.error_message = Some(err.clone());
            return Err(err);
        }

        self.width = w;
        self.height = h;
        self.error_message = None;
        Ok((w, h))
    }
}

pub struct DrawingApp {
    pub canvas: Canvas,
    pub brush_settings: BrushSettings,
    pub interpolator: StrokeInterpolator,
    pub active_tool: ActiveTool,

    // File d'attente des dabs pour soumission GPU ultra fluide (60/120/144 FPS)
    pub pending_dabs: Vec<DabInstance>,
    pub pending_erase: bool,

    // Navigation de la vue
    pub pan: [f32; 2],
    pub zoom: f32,
    pub is_panning: bool,
    pub last_mouse_pos: [f32; 2],

    // État du trait en cours
    pub is_drawing: bool,
    pub last_pressure: f32,
    pub last_canvas_pos: Option<[f32; 2]>,

    // Nuancier de couleurs rapides (compatibilité)
    #[allow(dead_code)]
    pub quick_palette: Vec<[f32; 3]>,

    // Nuancier dynamique 16 couleurs LRU
    pub dynamic_palette: DynamicPalette,

    // Teinte, Saturation, Valeur actuelles pour le sélecteur HSV
    pub current_hsv: [f32; 3],

    // Affichage des panneaux d'interface (mode plein écran basculé par Tab)
    pub ui_visible: bool,

    // Maintien de la touche Alt pour la loupe pipette en temps réel
    pub is_alt_pressed: bool,
    pub tool_before_alt: Option<ActiveTool>,
    pub cursor_screen_pos: [f32; 2],
    pub physical_screen_size: [f32; 2],
    pub loupe_data: Option<LoupeSample>,
    pub last_loupe_canvas_coord: Option<[i32; 2]>,
    pub loupe_result_rx: Option<mpsc::Receiver<LoupeSample>>,
    pub loupe_pending_coord: Option<[i32; 2]>,

    // Inclinaison du stylet S-Pen (tiltX, tiltY dans [-1.0, 1.0])
    pub current_tilt: [f32; 2],

    // Messages de notification temporaires (export PNG, pipette, etc.)
    pub status_message: Option<(String, Instant)>,

    // Mémorisation de l'opacité initiale avant glissement du slider
    pub slider_initial_opacity: Option<(usize, f32)>,

    // Outils de Sélection & Transformation
    pub selection_mode: crate::selection::SelectionMode,
    pub lasso_points: Vec<[f32; 2]>,
    pub rect_select_start: Option<[f32; 2]>,
    pub rect_select_current: Option<[f32; 2]>,
    pub active_gizmo_handle: crate::transform::GizmoHandle,
    pub gizmo_drag_start_canvas: [f32; 2],
    pub gizmo_initial_center: [f32; 2],
    pub gizmo_initial_size: [f32; 2],
    pub gizmo_initial_angle: f32,

    // Dialogue modal de taille de toile (R5)
    pub canvas_dialog: CanvasSizeDialogState,

    // Gestionnaire de projets récents et écran d'accueil (R6)
    pub recent_store: crate::project::RecentProjectsStore,
    pub show_welcome_screen: bool,

    // Règles et grille de pixels (Affichage / View)
    pub show_rulers: bool,
    pub show_pixel_grid: bool,

    // Texture du logo de l'application
    pub logo_texture: Option<egui::TextureHandle>,

    // Paramètres de l'outil pot de peinture (Flood Fill)
    pub flood_fill_settings: crate::flood_fill::FloodFillSettings,

    // Thème visuel personnalisé initialisé
    pub visuals_configured: bool,

    // Navigateur de fichiers intégré et protections du document
    pub file_dialog: FileDialogState,
    pub dirty_confirm_open: bool,
    pub pending_action: Option<PendingAction>,
    pub pending_path: Option<std::path::PathBuf>,
    pub save_follow_up: Option<PendingAction>,
    pub quit_confirmed: bool,
    pub current_project_path: Option<std::path::PathBuf>,
    saved_state: DocumentState,
}

impl DrawingApp {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) -> Self {
        let canvas = Canvas::new(device, queue, width, height);
        let document_state = Self::capture_document_state(&canvas);
        let brush_settings = BrushSettings::default();
        let interpolator = StrokeInterpolator::new();
        let dynamic_palette = DynamicPalette::new_default();
        let current_hsv = rgb_to_hsv(
            brush_settings.color[0],
            brush_settings.color[1],
            brush_settings.color[2],
        );

        let mut recent_store = crate::project::RecentProjectsStore::new_default();
        let _ = recent_store.load();

        let quick_palette = vec![
            [0.05, 0.05, 0.05], // Noir
            [0.98, 0.98, 0.98], // Blanc
            [0.90, 0.15, 0.15], // Rouge
            [0.95, 0.50, 0.10], // Orange
            [0.95, 0.85, 0.10], // Jaune
            [0.15, 0.75, 0.30], // Vert
            [0.05, 0.45, 0.95], // Bleu
            [0.55, 0.25, 0.85], // Violet
            [0.90, 0.35, 0.65], // Rose
            [0.50, 0.30, 0.20], // Marron
        ];

        Self {
            canvas,
            brush_settings,
            interpolator,
            active_tool: ActiveTool::Brush,
            pending_dabs: Vec::with_capacity(1024),
            pending_erase: false,
            pan: [0.0, 0.0],
            zoom: 0.65,
            is_panning: false,
            last_mouse_pos: [0.0, 0.0],
            is_drawing: false,
            last_pressure: 0.0,
            last_canvas_pos: None,
            quick_palette,
            dynamic_palette,
            current_hsv,
            ui_visible: true,
            is_alt_pressed: false,
            tool_before_alt: None,
            cursor_screen_pos: [0.0, 0.0],
            physical_screen_size: [1920.0, 1080.0],
            loupe_data: None,
            last_loupe_canvas_coord: None,
            loupe_result_rx: None,
            loupe_pending_coord: None,
            current_tilt: [0.0, 0.0],
            status_message: None,
            slider_initial_opacity: None,
            selection_mode: crate::selection::SelectionMode::Replace,
            lasso_points: Vec::new(),
            rect_select_start: None,
            rect_select_current: None,
            active_gizmo_handle: crate::transform::GizmoHandle::None,
            gizmo_drag_start_canvas: [0.0, 0.0],
            gizmo_initial_center: [0.0, 0.0],
            gizmo_initial_size: [0.0, 0.0],
            gizmo_initial_angle: 0.0,
            canvas_dialog: CanvasSizeDialogState::default(),
            recent_store,
            show_welcome_screen: true,
            show_rulers: true,
            show_pixel_grid: true,
            logo_texture: None,
            flood_fill_settings: crate::flood_fill::FloodFillSettings::default(),
            visuals_configured: false,
            file_dialog: FileDialogState::default(),
            dirty_confirm_open: false,
            pending_action: None,
            pending_path: None,
            save_follow_up: None,
            quit_confirmed: false,
            current_project_path: None,
            saved_state: document_state,
        }
    }

    fn capture_document_state(canvas: &Canvas) -> DocumentState {
        DocumentState {
            undo_len: canvas.undo_stack.len(),
            redo_len: canvas.redo_stack.len(),
            width: canvas.width,
            height: canvas.height,
            layers: canvas
                .layers
                .iter()
                .map(|l| {
                    (
                        l.name.clone(),
                        l.visible,
                        l.opacity.to_bits(),
                        l.blend_mode as u32,
                    )
                })
                .collect(),
            active_layer: canvas.active_layer,
        }
    }

    /// L'état courant diffère-t-il du dernier enregistrement ?
    pub fn is_dirty(&self) -> bool {
        Self::capture_document_state(&self.canvas) != self.saved_state
    }

    fn mark_saved(&mut self) {
        self.saved_state = Self::capture_document_state(&self.canvas);
    }

    /// Vrai lorsqu'une modale ou un champ de saisie interdit les raccourcis.
    pub fn are_shortcuts_blocked(&self, ctx: &egui::Context) -> bool {
        self.canvas_dialog.is_open
            || self.show_welcome_screen
            || self.dirty_confirm_open
            || self.file_dialog.open
            || ctx.egui_wants_keyboard_input()
    }

    pub fn report_device_lost(&mut self, reason: wgpu::DeviceLostReason) {
        self.status_message = Some((
            format!(
                "Périphérique GPU perdu ({:?}). Redémarrez l'application.",
                reason
            ),
            Instant::now(),
        ));
    }

    pub fn undo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.canvas.undo(device, queue) {
            self.status_message = Some(("Action annulée (Ctrl+Z)".to_string(), Instant::now()));
        }
    }

    pub fn redo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.canvas.redo(device, queue) {
            self.status_message = Some(("Action rétablie (Ctrl+Y)".to_string(), Instant::now()));
        }
    }

    pub fn export_png(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: &std::path::Path,
    ) {
        match self.canvas.export_png(device, queue, path) {
            Ok(filename) => {
                self.status_message = Some((
                    format!("Image enregistrée avec succès : {}", filename),
                    Instant::now(),
                ));
            }
            Err(e) => {
                self.status_message = Some((
                    format!("Erreur lors de l'exportation : {}", e),
                    Instant::now(),
                ));
            }
        }
    }

    pub fn open_new_project_dialog(&mut self) {
        self.canvas_dialog
            .open(CanvasDialogContext::NewProject, 1920, 1080);
    }

    pub fn open_resize_canvas_dialog(&mut self) {
        self.canvas_dialog.open(
            CanvasDialogContext::ResizeCanvas,
            self.canvas.width,
            self.canvas.height,
        );
    }

    pub fn new_project(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) {
        self.canvas.new_project(device, queue, width, height);
        self.pan = [0.0, 0.0];
        self.zoom = 0.65;
        self.show_welcome_screen = false;
        self.status_message = Some((
            format!("Nouveau projet créé ({} × {} px)", width, height),
            Instant::now(),
        ));
    }

    pub fn resize_canvas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) {
        self.canvas.resize_canvas(device, queue, width, height);
        self.status_message = Some((
            format!("Toile redimensionnée à {} × {} px", width, height),
            Instant::now(),
        ));
    }

    pub fn confirm_canvas_dialog(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        match self.canvas_dialog.validate() {
            Ok((w, h)) => {
                self.canvas_dialog.is_open = false;
                match self.canvas_dialog.context {
                    CanvasDialogContext::NewProject => {
                        self.new_project(device, queue, w, h);
                    }
                    CanvasDialogContext::ResizeCanvas => {
                        self.resize_canvas(device, queue, w, h);
                    }
                }
                true
            }
            Err(_) => false,
        }
    }

    pub fn save_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) {
        let p_ref = path.as_ref();
        let p_display = p_ref.display().to_string();
        match self.canvas.save_agd(device, queue, p_ref) {
            Ok(()) => {
                self.recent_store.add(p_ref);
                let _ = self.recent_store.save();
                self.current_project_path = Some(p_ref.to_path_buf());
                self.mark_saved();
                self.status_message = Some((
                    format!("Projet enregistré avec succès : {}", p_display),
                    Instant::now(),
                ));
                if let Some(action) = self.save_follow_up.take() {
                    self.execute_pending_action(action, device, queue);
                }
            }
            Err(e) => {
                self.status_message = Some((
                    format!("Erreur lors de l'enregistrement .agd : {}", e),
                    Instant::now(),
                ));
            }
        }
    }

    pub fn load_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) {
        let p_ref = path.as_ref();
        let p_display = p_ref.display().to_string();
        match self.canvas.load_agd(device, queue, p_ref) {
            Ok(()) => {
                self.recent_store.add(p_ref);
                let _ = self.recent_store.save();
                self.show_welcome_screen = false;
                self.current_project_path = Some(p_ref.to_path_buf());
                self.mark_saved();
                self.status_message = Some((
                    format!("Projet chargé avec succès : {}", p_display),
                    Instant::now(),
                ));
            }
            Err(e) => {
                self.status_message = Some((
                    format!("Erreur lors du chargement .agd : {}", e),
                    Instant::now(),
                ));
            }
        }
    }

    pub fn request_new_project(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::NewProject, device, queue);
    }

    pub fn request_open_project(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::OpenProject, device, queue);
    }

    pub fn request_resize_canvas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.request_action(PendingAction::ResizeCanvas, device, queue);
    }

    pub fn request_quit(&mut self) {
        if self.is_dirty() {
            self.pending_action = Some(PendingAction::Quit);
            self.dirty_confirm_open = true;
        } else {
            self.quit_confirmed = true;
        }
    }

    fn request_action(
        &mut self,
        action: PendingAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if self.is_dirty() {
            self.pending_action = Some(action);
            self.dirty_confirm_open = true;
        } else {
            self.execute_pending_action(action, device, queue);
        }
    }

    fn execute_pending_action(
        &mut self,
        action: PendingAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        match action {
            PendingAction::NewProject => self.open_new_project_dialog(),
            PendingAction::OpenProject => {
                if let Some(path) = self.pending_path.take() {
                    self.load_agd(device, queue, path);
                } else {
                    self.file_dialog.open(
                        FileDialogKind::OpenAgd,
                        self.current_project_path.as_deref(),
                    );
                }
            }
            PendingAction::ResizeCanvas => self.open_resize_canvas_dialog(),
            PendingAction::Quit => self.quit_confirmed = true,
        }
    }

    pub fn handle_pointer_down(
        &mut self,
        screen_pos: [f32; 2],
        screen_size: [f32; 2],
        pressure: f32,
        is_middle_click: bool,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        if is_middle_click || self.active_tool == ActiveTool::Pan {
            self.is_panning = true;
            self.last_mouse_pos = screen_pos;
            return;
        }

        self.cursor_screen_pos = screen_pos;
        self.physical_screen_size = screen_size;

        let canvas_pos = self
            .canvas
            .screen_to_canvas(screen_pos, screen_size, self.pan, self.zoom);

        // Outil Pipette : prélèvement immédiat de la couleur sous le pointeur
        if self.active_tool == ActiveTool::Pipette {
            if let Some(col) =
                self.canvas
                    .sample_composite_pixel(device, queue, canvas_pos[0], canvas_pos[1])
            {
                self.brush_settings.color = [col[0], col[1], col[2], 1.0];
                self.current_hsv = rgb_to_hsv(col[0], col[1], col[2]);
                self.dynamic_palette.insert(col);
                self.status_message = Some((
                    format!(
                        "Couleur prélevée : R:{:.0} V:{:.0} B:{:.0}",
                        col[0] * 255.0,
                        col[1] * 255.0,
                        col[2] * 255.0
                    ),
                    Instant::now(),
                ));
                self.active_tool = ActiveTool::Brush;
            }
            return;
        }

        // Outil Pot de peinture (Flood Fill)
        if self.active_tool == ActiveTool::BucketFill {
            let fill_color = [
                self.brush_settings.color[0],
                self.brush_settings.color[1],
                self.brush_settings.color[2],
                self.brush_settings.color[3] * self.flood_fill_settings.opacity,
            ];
            let filled = self.canvas.flood_fill(
                device,
                queue,
                canvas_pos[0],
                canvas_pos[1],
                fill_color,
                &self.flood_fill_settings,
            );
            if filled {
                self.status_message = Some(("Remplissage appliqué".to_string(), Instant::now()));
            }
            return;
        }

        // Outil Rectangle de sélection
        if self.active_tool == ActiveTool::RectSelection {
            self.rect_select_start = Some(canvas_pos);
            self.rect_select_current = Some(canvas_pos);
            return;
        }

        // Outil Lasso de sélection
        if self.active_tool == ActiveTool::LassoSelection {
            self.lasso_points.clear();
            self.lasso_points.push(canvas_pos);
            return;
        }

        // Outil Transformation
        if self.active_tool == ActiveTool::Transform {
            if !self.canvas.transform_session.is_active {
                self.canvas.start_transform(device, queue);
            }
            if self.canvas.transform_session.is_active {
                let hit_radius = 16.0 / self.zoom;
                let handle = self
                    .canvas
                    .transform_session
                    .hit_test(canvas_pos, hit_radius);
                if handle != crate::transform::GizmoHandle::None {
                    self.active_gizmo_handle = handle;
                    self.gizmo_drag_start_canvas = canvas_pos;
                    self.gizmo_initial_center = self.canvas.transform_session.center;
                    self.gizmo_initial_size = self.canvas.transform_session.size;
                    self.gizmo_initial_angle = self.canvas.transform_session.angle;
                }
            }
            return;
        }

        self.is_drawing = true;
        let eff_pressure = if pressure > 0.0 { pressure } else { 1.0 };
        self.last_pressure = eff_pressure;
        self.last_canvas_pos = Some(canvas_pos);

        let pt = StrokePoint {
            x: canvas_pos[0],
            y: canvas_pos[1],
            pressure: eff_pressure,
            tilt: self.current_tilt,
        };

        let mut settings = self.brush_settings.clone();
        self.pending_erase = self.active_tool == ActiveTool::Eraser;
        if self.pending_erase {
            settings.mode = BrushMode::Erase;
            settings.opacity = 1.0;
            settings.pressure_opacity = false;
        }

        let dabs = self.interpolator.start(pt, &settings);
        if !dabs.is_empty() {
            self.pending_dabs.extend(dabs);
        }
    }

    pub fn handle_pointer_move(
        &mut self,
        screen_pos: [f32; 2],
        screen_size: [f32; 2],
        pressure: f32,
    ) {
        if self.is_panning {
            let dx = screen_pos[0] - self.last_mouse_pos[0];
            let dy = screen_pos[1] - self.last_mouse_pos[1];
            self.pan[0] += dx;
            self.pan[1] += dy;
            self.last_mouse_pos = screen_pos;
            return;
        }

        self.cursor_screen_pos = screen_pos;
        self.physical_screen_size = screen_size;

        let canvas_pos = self
            .canvas
            .screen_to_canvas(screen_pos, screen_size, self.pan, self.zoom);

        if self.active_tool == ActiveTool::RectSelection {
            if self.rect_select_start.is_some() {
                self.rect_select_current = Some(canvas_pos);
            }
            return;
        }

        if self.active_tool == ActiveTool::LassoSelection {
            if !self.lasso_points.is_empty()
                && let Some(last) = self.lasso_points.last()
            {
                let dx = canvas_pos[0] - last[0];
                let dy = canvas_pos[1] - last[1];
                let min_canvas_dist = 2.5 / self.zoom.max(0.01);
                if dx * dx + dy * dy >= min_canvas_dist * min_canvas_dist {
                    self.lasso_points.push(canvas_pos);
                }
            }
            return;
        }

        if self.active_tool == ActiveTool::Transform && self.canvas.transform_session.is_active {
            if self.active_gizmo_handle != crate::transform::GizmoHandle::None {
                let delta = [
                    canvas_pos[0] - self.gizmo_drag_start_canvas[0],
                    canvas_pos[1] - self.gizmo_drag_start_canvas[1],
                ];

                match self.active_gizmo_handle {
                    crate::transform::GizmoHandle::Translate => {
                        self.canvas.transform_session.center = [
                            self.gizmo_initial_center[0] + delta[0],
                            self.gizmo_initial_center[1] + delta[1],
                        ];
                        self.canvas.needs_composite = true;
                    }
                    crate::transform::GizmoHandle::Rotate => {
                        let center = self.canvas.transform_session.center;
                        let angle_now =
                            (canvas_pos[1] - center[1]).atan2(canvas_pos[0] - center[0]);
                        let angle_start = (self.gizmo_drag_start_canvas[1] - center[1])
                            .atan2(self.gizmo_drag_start_canvas[0] - center[0]);
                        self.canvas.transform_session.angle =
                            self.gizmo_initial_angle + (angle_now - angle_start);
                        self.canvas.needs_composite = true;
                    }
                    _ => {
                        let center = self.canvas.transform_session.center;
                        let s_dx = self.gizmo_drag_start_canvas[0] - center[0];
                        let s_dy = self.gizmo_drag_start_canvas[1] - center[1];
                        let d_start = (s_dx * s_dx + s_dy * s_dy).sqrt();

                        let c_dx = canvas_pos[0] - center[0];
                        let c_dy = canvas_pos[1] - center[1];
                        let d_curr = (c_dx * c_dx + c_dy * c_dy).sqrt();

                        if d_start > 1.0 {
                            let factor = (d_curr / d_start).max(0.05);
                            self.canvas.transform_session.size = [
                                (self.gizmo_initial_size[0] * factor).max(4.0),
                                (self.gizmo_initial_size[1] * factor).max(4.0),
                            ];
                            self.canvas.needs_composite = true;
                        }
                    }
                }
            }
            return;
        }

        if self.is_drawing {
            let eff_pressure = if pressure > 0.0 { pressure } else { 1.0 };
            self.last_pressure = eff_pressure;
            self.last_canvas_pos = Some(canvas_pos);

            let pt = StrokePoint {
                x: canvas_pos[0],
                y: canvas_pos[1],
                pressure: eff_pressure,
                tilt: self.current_tilt,
            };

            let mut settings = self.brush_settings.clone();
            self.pending_erase = self.active_tool == ActiveTool::Eraser;
            if self.pending_erase {
                settings.mode = BrushMode::Erase;
                settings.opacity = 1.0;
                settings.pressure_opacity = false;
            }

            let dabs = self.interpolator.push_point(pt, &settings);
            if !dabs.is_empty() {
                self.pending_dabs.extend(dabs);
            }
        }
    }

    pub fn handle_pointer_up(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) {
        // Un panoramique peut être actif avec n'importe quel outil : il doit
        // toujours se terminer avant les traitements spécifiques à l'outil.
        if self.is_panning {
            self.is_panning = false;
            self.is_drawing = false;
            return;
        }

        if self.active_tool == ActiveTool::RectSelection {
            if let (Some(start), Some(curr)) = (
                self.rect_select_start.take(),
                self.rect_select_current.take(),
            ) {
                let min_x = start[0].min(curr[0]).max(0.0).floor() as u32;
                let min_y = start[1].min(curr[1]).max(0.0).floor() as u32;
                let max_x = start[0].max(curr[0]).min(self.canvas.width as f32).ceil() as u32;
                let max_y = start[1].max(curr[1]).min(self.canvas.height as f32).ceil() as u32;
                let w = max_x.saturating_sub(min_x);
                let h = max_y.saturating_sub(min_y);
                if w >= 2 && h >= 2 {
                    self.canvas.apply_rect_selection(
                        queue,
                        [min_x as f32, min_y as f32, w as f32, h as f32],
                        self.selection_mode,
                    );
                }
            }
            return;
        }

        if self.active_tool == ActiveTool::LassoSelection {
            let canvas_pos = self.canvas.screen_to_canvas(
                self.cursor_screen_pos,
                self.physical_screen_size,
                self.pan,
                self.zoom,
            );
            if let Some(last) = self.lasso_points.last() {
                let dx = canvas_pos[0] - last[0];
                let dy = canvas_pos[1] - last[1];
                if dx * dx + dy * dy > 0.01 {
                    self.lasso_points.push(canvas_pos);
                }
            }
            if self.lasso_points.len() >= 3 {
                self.canvas
                    .apply_lasso_selection(queue, &self.lasso_points, self.selection_mode);
            }
            self.lasso_points.clear();
            return;
        }

        if self.active_tool == ActiveTool::Transform {
            self.active_gizmo_handle = crate::transform::GizmoHandle::None;
            return;
        }

        if self.is_drawing {
            self.is_drawing = false;
            self.interpolator.end();
            if !self.pending_dabs.is_empty() {
                let is_erase = self.pending_erase;
                self.canvas
                    .draw_dabs(queue, device, &self.pending_dabs, is_erase);
                self.pending_dabs.clear();
            }
            self.canvas.commit_stroke(queue, device);

            // Ajout automatique de la couleur utilisée au nuancier dynamique
            if self.active_tool == ActiveTool::Brush {
                let col = [
                    self.brush_settings.color[0],
                    self.brush_settings.color[1],
                    self.brush_settings.color[2],
                ];
                self.dynamic_palette.insert(col);
            }
        }
        self.is_panning = false;
    }

    /// Bascule l'affichage plein écran (masque / affiche tous les panneaux d'interface)
    pub fn toggle_fullscreen(&mut self) {
        self.ui_visible = !self.ui_visible;
    }

    /// Indique si l'interface est en mode plein écran
    #[allow(dead_code)]
    pub fn is_fullscreen(&self) -> bool {
        !self.ui_visible
    }

    /// Met à jour l'état de la touche Alt (loupe pipette)
    pub fn set_alt_pressed(&mut self, pressed: bool, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.is_alt_pressed == pressed {
            return;
        }
        self.is_alt_pressed = pressed;
        if pressed {
            self.tool_before_alt = Some(self.active_tool);
            self.update_loupe_sample(device, queue);
        } else {
            // Attente courte et bornée pour finaliser l'échantillon en cours.
            self.wait_for_loupe_result(device);
            // Relâchement d'Alt : la couleur est appliquée et l'outil d'origine est restauré.
            if let Some((color, _)) = self.loupe_data.take() {
                self.brush_settings.color = [color[0], color[1], color[2], 1.0];
                self.current_hsv = rgb_to_hsv(color[0], color[1], color[2]);
                self.dynamic_palette.insert(color);
                self.active_tool = self.tool_before_alt.unwrap_or(ActiveTool::Brush);
                self.status_message = Some((
                    format!(
                        "Couleur prélevée (Loupe) : #{:02X}{:02X}{:02X}",
                        (color[0] * 255.0).round() as u8,
                        (color[1] * 255.0).round() as u8,
                        (color[2] * 255.0).round() as u8
                    ),
                    Instant::now(),
                ));
            }
            self.tool_before_alt = None;
            self.last_loupe_canvas_coord = None;
        }
    }

    /// Traite sans blocage les résultats GPU déjà disponibles.
    pub fn poll_loupe_result(&mut self, device: &wgpu::Device) {
        let _ = device.poll(wgpu::PollType::Poll);
        self.take_loupe_result();
    }

    /// Attend au plus 500 ms le résultat GPU (utilisé au relâchement d'Alt).
    pub fn wait_for_loupe_result(&mut self, device: &wgpu::Device) {
        let start = Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(500) {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_millis(25)),
            });
            self.take_loupe_result();
            if self.loupe_data.is_some() {
                return;
            }
        }
    }

    fn take_loupe_result(&mut self) {
        if let Some(rx) = &self.loupe_result_rx
            && let Ok(data) = rx.try_recv()
        {
            self.loupe_data = Some(data);
            self.loupe_pending_coord = None;
            self.loupe_result_rx = None;
        }
    }

    /// Lance un échantillonnage asynchrone de la loupe pour une coordonnée donnée.
    fn request_loupe_sample(
        &mut self,
        canvas_pos: [f32; 2],
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let coord = [canvas_pos[0].round() as i32, canvas_pos[1].round() as i32];
        if self.loupe_pending_coord == Some(coord)
            || (self.last_loupe_canvas_coord == Some(coord) && self.loupe_data.is_some())
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        if self.canvas.sample_patch_async(
            device,
            queue,
            canvas_pos[0],
            canvas_pos[1],
            9,
            move |data| {
                let _ = tx.send(data);
            },
        ) {
            self.loupe_result_rx = Some(rx);
            self.loupe_pending_coord = Some(coord);
        }
    }

    /// Met à jour la position du curseur et rafraîchit l'échantillon de la loupe si Alt est pressé
    pub fn update_cursor_hover(
        &mut self,
        screen_pos: [f32; 2],
        screen_size: [f32; 2],
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        self.cursor_screen_pos = screen_pos;
        self.physical_screen_size = screen_size;
        if self.is_alt_pressed {
            let canvas_pos =
                self.canvas
                    .screen_to_canvas(screen_pos, screen_size, self.pan, self.zoom);
            self.request_loupe_sample(canvas_pos, device, queue);
        }
    }

    /// Échantillonne le patch sous la dernière position connue du pointeur
    pub fn update_loupe_sample(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if let Some(pos) = self.last_canvas_pos {
            self.request_loupe_sample(pos, device, queue);
        }
    }

    pub fn handle_zoom(&mut self, delta: f32, cursor: [f32; 2], screen_size: [f32; 2]) {
        let zoom_factor = if delta > 0.0 { 1.12 } else { 0.89 };
        let new_zoom = (self.zoom * zoom_factor).clamp(0.05, 20.0);

        let center_x = screen_size[0] * 0.5;
        let center_y = screen_size[1] * 0.5;

        let canvas_pt_x = (cursor[0] - center_x - self.pan[0]) / self.zoom;
        let canvas_pt_y = (cursor[1] - center_y - self.pan[1]) / self.zoom;

        self.zoom = new_zoom;
        self.pan[0] = cursor[0] - center_x - canvas_pt_x * new_zoom;
        self.pan[1] = cursor[1] - center_y - canvas_pt_y * new_zoom;
    }

    pub fn render_ui(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Traite les callbacks GPU déjà prêts sans jamais bloquer la trame.
        self.poll_loupe_result(device);

        // Initialisation du thème sombre moderne et raffiné (Studio Réactif)
        if !self.visuals_configured {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = egui::Color32::from_rgb(22, 24, 28);
            visuals.window_fill = egui::Color32::from_rgb(26, 28, 34);
            visuals.window_stroke = egui::Stroke::new(1.0, egui::Color32::from_rgb(50, 54, 64));
            visuals.window_corner_radius = egui::CornerRadius::same(8);
            visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(30, 32, 38);
            visuals.widgets.noninteractive.bg_stroke =
                egui::Stroke::new(1.0, egui::Color32::from_rgb(46, 50, 60));
            visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);
            visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(34, 37, 45);
            visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);
            visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(46, 52, 66);
            visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);
            visuals.widgets.active.bg_fill = egui::Color32::from_rgb(54, 64, 84);
            visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);
            visuals.selection.bg_fill = egui::Color32::from_rgb(45, 115, 235);
            root_ui.ctx().set_visuals(visuals);
            self.visuals_configured = true;
        }

        // Initialisation de la texture du logo lors de la première trame
        if self.logo_texture.is_none() {
            let logo_bytes = crate::logo::generate_app_logo(64);
            let color_image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &logo_bytes);
            self.logo_texture = Some(root_ui.ctx().load_texture(
                "app_logo",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }

        // Les raccourcis ne doivent pas agir sur la toile pendant une saisie
        // ou lorsqu'une modale a le focus (technique standard des éditeurs).
        if !self.are_shortcuts_blocked(root_ui.ctx()) {
            let (ctrl, shift) =
                root_ui.input(|i| (i.modifiers.command || i.modifiers.ctrl, i.modifiers.shift));

            if ctrl {
                let n_pressed = root_ui.input(|i| i.key_pressed(egui::Key::N));
                let z_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Z));
                let y_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Y));
                let s_pressed = root_ui.input(|i| i.key_pressed(egui::Key::S));
                let o_pressed = root_ui.input(|i| i.key_pressed(egui::Key::O));
                let a_pressed = root_ui.input(|i| i.key_pressed(egui::Key::A));
                let d_pressed = root_ui.input(|i| i.key_pressed(egui::Key::D));
                let i_pressed = root_ui.input(|i| i.key_pressed(egui::Key::I));
                let r_pressed = root_ui.input(|i| i.key_pressed(egui::Key::R));
                let g_pressed = root_ui.input(|i| i.key_pressed(egui::Key::G));
                let num0_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Num0));
                let num1_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Num1));

                if n_pressed {
                    self.request_new_project(device, queue);
                } else if z_pressed {
                    if shift {
                        self.redo(device, queue);
                    } else {
                        self.undo(device, queue);
                    }
                } else if y_pressed {
                    self.redo(device, queue);
                } else if s_pressed {
                    if shift {
                        self.file_dialog.open(
                            FileDialogKind::ExportPng,
                            self.current_project_path.as_deref(),
                        );
                    } else {
                        self.file_dialog.open(
                            FileDialogKind::SaveAgd,
                            self.current_project_path.as_deref(),
                        );
                    }
                } else if o_pressed {
                    self.request_open_project(device, queue);
                } else if a_pressed {
                    self.canvas.select_all(queue);
                } else if d_pressed {
                    self.canvas.clear_selection(queue);
                } else if i_pressed {
                    self.canvas.invert_selection(queue);
                } else if r_pressed {
                    self.show_rulers = !self.show_rulers;
                } else if g_pressed {
                    self.show_pixel_grid = !self.show_pixel_grid;
                } else if num0_pressed {
                    self.pan = [0.0, 0.0];
                    self.zoom = 0.65;
                } else if num1_pressed {
                    self.zoom = 1.0;
                }
            } else {
                let b_pressed = root_ui.input(|i| i.key_pressed(egui::Key::B));
                let e_pressed = root_ui.input(|i| i.key_pressed(egui::Key::E));
                let f_pressed = root_ui.input(|i| i.key_pressed(egui::Key::F));
                let h_pressed = root_ui.input(|i| i.key_pressed(egui::Key::H));
                let i_pressed = root_ui.input(|i| i.key_pressed(egui::Key::I));
                let m_pressed = root_ui.input(|i| i.key_pressed(egui::Key::M));
                let l_pressed = root_ui.input(|i| i.key_pressed(egui::Key::L));
                let t_pressed = root_ui.input(|i| i.key_pressed(egui::Key::T));
                let del_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Delete));
                let esc_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Escape));
                let enter_pressed = root_ui.input(|i| i.key_pressed(egui::Key::Enter));
                let bracket_open = root_ui.input(|i| i.key_pressed(egui::Key::OpenBracket));
                let bracket_close = root_ui.input(|i| i.key_pressed(egui::Key::CloseBracket));

                if b_pressed {
                    self.active_tool = ActiveTool::Brush;
                } else if e_pressed {
                    self.active_tool = ActiveTool::Eraser;
                } else if f_pressed {
                    self.active_tool = ActiveTool::BucketFill;
                } else if h_pressed {
                    self.active_tool = ActiveTool::Pan;
                } else if i_pressed {
                    self.active_tool = ActiveTool::Pipette;
                } else if m_pressed {
                    self.active_tool = ActiveTool::RectSelection;
                } else if l_pressed {
                    self.active_tool = ActiveTool::LassoSelection;
                } else if t_pressed {
                    self.active_tool = ActiveTool::Transform;
                    if !self.canvas.transform_session.is_active {
                        self.canvas.start_transform(device, queue);
                    }
                } else if del_pressed {
                    self.canvas.delete_selected_pixels(queue, device);
                } else if esc_pressed {
                    if self.canvas.transform_session.is_active {
                        self.canvas.cancel_transform(device, queue);
                    } else {
                        self.canvas.clear_selection(queue);
                    }
                } else if enter_pressed && self.canvas.transform_session.is_active {
                    self.canvas.commit_transform(device, queue);
                }

                if bracket_open {
                    self.brush_settings.size = (self.brush_settings.size * 0.8).max(1.0);
                }
                if bracket_close {
                    self.brush_settings.size = (self.brush_settings.size * 1.25).min(150.0);
                }
            }
        }

        if self.ui_visible {
            // Barre supérieure avec outils, historique, export et navigation
            egui::containers::Panel::top("top_panel").show(root_ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    if let Some(logo) = &self.logo_texture {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(22.0, 22.0)));
                    }
                    ui.strong("Atelier Dessin");
                    ui.separator();

                    // Boutons d'outils bien visibles et accessibles
                    let is_brush = self.active_tool == ActiveTool::Brush;
                    let is_eraser = self.active_tool == ActiveTool::Eraser;
                    let is_fill = self.active_tool == ActiveTool::BucketFill;
                    let is_pipette = self.active_tool == ActiveTool::Pipette;
                    let is_pan = self.active_tool == ActiveTool::Pan;
                    let is_rect = self.active_tool == ActiveTool::RectSelection;
                    let is_lasso = self.active_tool == ActiveTool::LassoSelection;
                    let is_tf = self.active_tool == ActiveTool::Transform;

                    if ui.selectable_label(is_brush, "Pinceau (B)").clicked() {
                        self.active_tool = ActiveTool::Brush;
                    }
                    if ui.selectable_label(is_eraser, "Gomme (E)").clicked() {
                        self.active_tool = ActiveTool::Eraser;
                    }
                    if ui.selectable_label(is_fill, "Remplir (F)").clicked() {
                        self.active_tool = ActiveTool::BucketFill;
                    }
                    if ui.selectable_label(is_pipette, "Pipette (I)").clicked() {
                        self.active_tool = ActiveTool::Pipette;
                    }
                    if ui.selectable_label(is_pan, "Déplacement (H)").clicked() {
                        self.active_tool = ActiveTool::Pan;
                    }
                    if ui.selectable_label(is_rect, "Rectangle (M)").clicked() {
                        self.active_tool = ActiveTool::RectSelection;
                    }
                    if ui.selectable_label(is_lasso, "Lasso (L)").clicked() {
                        self.active_tool = ActiveTool::LassoSelection;
                    }
                    if ui.selectable_label(is_tf, "Transformer (T)").clicked() {
                        self.active_tool = ActiveTool::Transform;
                        if !self.canvas.transform_session.is_active {
                            self.canvas.start_transform(device, queue);
                        }
                    }

                    ui.separator();

                    // Actions Annuler / Rétablir
                    let has_undo = !self.canvas.undo_stack.is_empty();
                    let has_redo = !self.canvas.redo_stack.is_empty();

                    if ui
                        .add_enabled(has_undo, egui::Button::new("Annuler (Ctrl+Z)"))
                        .clicked()
                    {
                        self.undo(device, queue);
                    }
                    if ui
                        .add_enabled(has_redo, egui::Button::new("Rétablir (Ctrl+Y)"))
                        .clicked()
                    {
                        self.redo(device, queue);
                    }

                    ui.separator();

                    // Actions Fichier & Projet
                    ui.menu_button("Fichier", |ui| {
                        if ui.button("Accueil").clicked() {
                            self.show_welcome_screen = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Nouveau projet... (Ctrl+N)").clicked() {
                            self.request_new_project(device, queue);
                            ui.close();
                        }
                        if ui.button("Ouvrir (.agd)... (Ctrl+O)").clicked() {
                            self.request_open_project(device, queue);
                            ui.close();
                        }
                        ui.menu_button("Récents", |ui| {
                            let recent_list = self.recent_store.get_metadata_list();
                            if recent_list.is_empty() {
                                ui.label("Aucun projet récent");
                            } else {
                                for meta in recent_list {
                                    let filename = meta
                                        .path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| meta.path.display().to_string());
                                    let btn_label =
                                        format!("{} ({} x {})", filename, meta.width, meta.height);
                                    if ui.button(btn_label).clicked() && meta.path.exists() {
                                        self.pending_path = Some(meta.path.clone());
                                        self.request_open_project(device, queue);
                                        ui.close();
                                    }
                                }
                            }
                        });
                        ui.separator();
                        if ui.button("Enregistrer (.agd) (Ctrl+S)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::SaveAgd,
                                self.current_project_path.as_deref(),
                            );
                            ui.close();
                        }
                        if ui.button("Enregistrer sous...").clicked() {
                            self.current_project_path = None;
                            self.file_dialog.open(FileDialogKind::SaveAgd, None);
                            ui.close();
                        }
                        if ui.button("Redimensionner la toile...").clicked() {
                            self.request_resize_canvas(device, queue);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Exporter PNG (Ctrl+Shift+S)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::ExportPng,
                                self.current_project_path.as_deref(),
                            );
                            ui.close();
                        }
                    });

                    // Menu Affichage (View)
                    ui.menu_button("Affichage", |ui| {
                        if ui
                            .checkbox(&mut self.show_rulers, "Règles (Ctrl+R)")
                            .clicked()
                        {
                            ui.close();
                        }
                        if ui
                            .checkbox(&mut self.show_pixel_grid, "Grille de pixels (Ctrl+G)")
                            .clicked()
                        {
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Recentrer la vue (Ctrl+0)").clicked() {
                            self.pan = [0.0, 0.0];
                            self.zoom = 0.65;
                            ui.close();
                        }
                        if ui.button("Taille réelle 100% (Ctrl+1)").clicked() {
                            self.zoom = 1.0;
                            ui.close();
                        }
                        if ui.button("Zoom 200%").clicked() {
                            self.zoom = 2.0;
                            ui.close();
                        }
                        if ui.button("Zoom 400% (Mode pixel)").clicked() {
                            self.zoom = 4.0;
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .checkbox(&mut self.ui_visible, "Panneaux d'interface (Tab)")
                            .clicked()
                        {
                            ui.close();
                        }
                    });

                    ui.separator();

                    if ui
                        .button(format!(
                            "Toile : {} x {} px",
                            self.canvas.width, self.canvas.height
                        ))
                        .clicked()
                    {
                        self.open_resize_canvas_dialog();
                    }
                    ui.separator();

                    if ui.button("Recentrer").clicked() {
                        self.pan = [0.0, 0.0];
                        self.zoom = 0.65;
                    }

                    ui.label(format!("Zoom : {:.0} %", self.zoom * 100.0));
                    ui.separator();

                    ui.label("S-Pen :");
                    let progress = self.last_pressure.clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(progress).desired_width(80.0));

                    if let Some((msg, time)) = &self.status_message
                        && time.elapsed().as_secs() < 4
                    {
                        ui.separator();
                        ui.colored_label(egui::Color32::from_rgb(80, 200, 120), msg);
                    }
                });
            });

            // Barre contextuelle Sélection / Transformation
            if self.ui_visible
                && (self.canvas.has_selection
                    || self.canvas.transform_session.is_active
                    || self.active_tool == ActiveTool::RectSelection
                    || self.active_tool == ActiveTool::LassoSelection
                    || self.active_tool == ActiveTool::Transform)
            {
                egui::containers::Panel::top("selection_context_panel").show(root_ui, |ui| {
                    ui.horizontal(|ui| {
                        if self.canvas.transform_session.is_active {
                            ui.strong("Transformation :");
                            if ui.button("Valider (Entrée)").clicked() {
                                self.canvas.commit_transform(device, queue);
                            }
                            if ui.button("Annuler (Échap)").clicked() {
                                self.canvas.cancel_transform(device, queue);
                            }
                            ui.separator();
                            if ui.button("Miroir H").clicked() {
                                self.canvas.transform_session.flip_h =
                                    !self.canvas.transform_session.flip_h;
                                self.canvas.needs_composite = true;
                            }
                            if ui.button("Miroir V").clicked() {
                                self.canvas.transform_session.flip_v =
                                    !self.canvas.transform_session.flip_v;
                                self.canvas.needs_composite = true;
                            }
                            if ui.button("-90°").clicked() {
                                self.canvas.transform_session.angle -= std::f32::consts::FRAC_PI_2;
                                self.canvas.needs_composite = true;
                            }
                            if ui.button("+90°").clicked() {
                                self.canvas.transform_session.angle += std::f32::consts::FRAC_PI_2;
                                self.canvas.needs_composite = true;
                            }
                        } else {
                            ui.strong("Sélection :");
                            ui.label("Mode :");
                            let is_replace =
                                self.selection_mode == crate::selection::SelectionMode::Replace;
                            let is_add =
                                self.selection_mode == crate::selection::SelectionMode::Add;
                            let is_sub =
                                self.selection_mode == crate::selection::SelectionMode::Subtract;
                            if ui.selectable_label(is_replace, "Remplacer").clicked() {
                                self.selection_mode = crate::selection::SelectionMode::Replace;
                            }
                            if ui.selectable_label(is_add, "+ Ajouter").clicked() {
                                self.selection_mode = crate::selection::SelectionMode::Add;
                            }
                            if ui.selectable_label(is_sub, "- Soustraire").clicked() {
                                self.selection_mode = crate::selection::SelectionMode::Subtract;
                            }
                            ui.separator();
                            if ui.button("Tout désélectionner (Ctrl+D)").clicked() {
                                self.canvas.clear_selection(queue);
                            }
                            if ui.button("Inverser (Ctrl+I)").clicked() {
                                self.canvas.invert_selection(queue);
                            }
                            if ui.button("Supprimer pixels (Suppr)").clicked() {
                                self.canvas.delete_selected_pixels(queue, device);
                            }
                            if ui.button("Transformer (T)").clicked() {
                                self.active_tool = ActiveTool::Transform;
                                self.canvas.start_transform(device, queue);
                            }
                        }
                    });
                });
            }

            // Panneau gauche : Réglages contextuels adaptés à l'outil actif
            egui::containers::Panel::left("tools_panel")
            .resizable(false)
            .default_size(240.0)
            .show(root_ui, |ui| {
                ui.add_space(8.0);

                match self.active_tool {
                    ActiveTool::Brush => {
                        ui.heading("Réglages du pinceau");
                        ui.separator();

                        ui.label("Types de pinceaux :");
                        ui.horizontal_wrapped(|ui| {
                            let presets = [
                                BrushType::Standard,
                                BrushType::Pencil,
                                BrushType::InkPen,
                                BrushType::Airbrush,
                                BrushType::Marker,
                            ];
                            for p in presets {
                                let is_selected = self.brush_settings.brush_type == p;
                                if ui.selectable_label(is_selected, p.name()).clicked() {
                                    p.apply_preset(&mut self.brush_settings);
                                    self.status_message = Some((
                                        format!("Pinceau sélectionné : {}", p.name()),
                                        Instant::now(),
                                    ));
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.separator();

                        ui.label("Taille (diamètre) :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                                .logarithmic(true)
                                .suffix(" px"),
                        );

                        ui.label("Opacité :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.opacity, 0.01..=1.0)
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                        );

                        ui.label("Dureté du contour :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                        );

                        ui.label("Stabilisation du tracé :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.stabilization, 0.0..=1.0)
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                        );

                        ui.add_space(8.0);
                        ui.label("Dynamique stylet S-Pen :");
                        ui.checkbox(&mut self.brush_settings.pressure_size, "Pression -> Taille");
                        ui.checkbox(&mut self.brush_settings.pressure_opacity, "Pression -> Opacité");

                        ui.collapsing("Inclinaison Stylet (Tilt S-Pen)", |ui| {
                            ui.horizontal(|ui| {
                                ui.label("Tilt X :");
                                ui.add(egui::Slider::new(&mut self.current_tilt[0], -1.0..=1.0));
                            });
                            ui.horizontal(|ui| {
                                ui.label("Tilt Y :");
                                ui.add(egui::Slider::new(&mut self.current_tilt[1], -1.0..=1.0));
                            });
                        });

                        ui.add_space(14.0);
                        ui.heading("Couleur du pinceau");
                        ui.separator();

                        let hsv_resp = hsv_color_picker(ui, &mut self.current_hsv, 180.0);
                        if hsv_resp.changed() {
                            let rgb = hsv_to_rgb(self.current_hsv[0], self.current_hsv[1], self.current_hsv[2]);
                            self.brush_settings.color[0] = rgb[0];
                            self.brush_settings.color[1] = rgb[1];
                            self.brush_settings.color[2] = rgb[2];
                        }

                        ui.add_space(8.0);
                        ui.label("Nuancier dynamique (16 couleurs) :");
                        ui.horizontal_wrapped(|ui| {
                            let mut clicked_color = None;
                            for col in &self.dynamic_palette.colors {
                                let c32 = egui::Color32::from_rgb(
                                    (col[0] * 255.0).round() as u8,
                                    (col[1] * 255.0).round() as u8,
                                    (col[2] * 255.0).round() as u8,
                                );
                                let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                                ui.painter().rect_filled(rect, 4.0, c32);
                                ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0, egui::Color32::from_gray(80)), egui::StrokeKind::Inside);
                                if resp.clicked() {
                                    clicked_color = Some(*col);
                                }
                            }
                            if let Some(col) = clicked_color {
                                self.brush_settings.color[0] = col[0];
                                self.brush_settings.color[1] = col[1];
                                self.brush_settings.color[2] = col[2];
                                self.current_hsv = rgb_to_hsv(col[0], col[1], col[2]);
                                self.dynamic_palette.insert(col);
                            }
                        });
                    }
                    ActiveTool::Eraser => {
                        ui.heading("Réglages de la gomme");
                        ui.separator();

                        ui.label("Taille (diamètre) :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                                .logarithmic(true)
                                .suffix(" px"),
                        );

                        ui.label("Dureté du contour :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                        );

                        ui.add_space(8.0);
                        ui.label("Dynamique stylet S-Pen :");
                        ui.checkbox(&mut self.brush_settings.pressure_size, "Pression -> Taille");

                        ui.add_space(14.0);
                        ui.separator();
                        ui.label("La gomme efface directement la matière du calque actif sans altérer le fond.");
                    }
                    ActiveTool::Pan => {
                        ui.heading("Mode Déplacement");
                        ui.separator();

                        ui.label("Navigation active sur la toile.");
                        ui.add_space(8.0);
                        ui.label("• Cliquez et glissez sur la toile pour déplacer la vue.");
                        ui.label("• Utilisez la molette pour zoomer.");
                        ui.label("• Le clic molette permet aussi de naviguer à tout moment.");
                        ui.add_space(14.0);
                        if ui.button("Recentrer la vue").clicked() {
                            self.pan = [0.0, 0.0];
                            self.zoom = 0.65;
                        }
                    }
                    ActiveTool::Pipette => {
                        ui.heading("Outil Pipette");
                        ui.separator();

                        ui.label("Échantillonnage de couleur.");
                        ui.add_space(8.0);
                        ui.label("• Cliquez sur n'importe quelle zone de la toile pour prélever sa couleur exacte.");
                        ui.label("• Après prélèvement, le pinceau est automatiquement réactivé.");
                    }
                    ActiveTool::BucketFill => {
                        ui.heading("🪣 Pot de peinture");
                        ui.separator();

                        ui.label("Tolérance de couleur :");
                        let mut tol_pct = self.flood_fill_settings.tolerance * 100.0;
                        if ui.add(egui::Slider::new(&mut tol_pct, 0.0..=100.0).suffix("%")).changed() {
                            self.flood_fill_settings.tolerance = tol_pct / 100.0;
                        }

                        ui.add_space(8.0);
                        ui.label("Adoucissement des bords (Feather) :");
                        let mut feat_pct = self.flood_fill_settings.feather * 100.0;
                        if ui.add(egui::Slider::new(&mut feat_pct, 0.0..=20.0).suffix("%")).changed() {
                            self.flood_fill_settings.feather = feat_pct / 100.0;
                        }

                        ui.add_space(8.0);
                        ui.label("Dilatation sous le trait (Expansion) :");
                        ui.add(egui::Slider::new(&mut self.flood_fill_settings.expansion, 0..=5).suffix(" px"));

                        ui.add_space(8.0);
                        ui.label("Opacité du remplissage :");
                        let mut opac_pct = self.flood_fill_settings.opacity * 100.0;
                        if ui.add(egui::Slider::new(&mut opac_pct, 1.0..=100.0).suffix("%")).changed() {
                            self.flood_fill_settings.opacity = opac_pct / 100.0;
                        }

                        ui.add_space(8.0);
                        ui.checkbox(&mut self.flood_fill_settings.sample_all_layers, "Échantillonner tous les calques");

                        ui.add_space(14.0);
                        ui.separator();
                        ui.label("💡 Astuces :");
                        ui.label("• L'expansion (1-2 px) évite les contours blancs autour du trait.");
                        ui.label("• L'adoucissement fusionne avec l'anti-aliasing.");
                        ui.label("• Si une sélection est active, le remplissage reste confiné à celle-ci.");
                    }
                    ActiveTool::RectSelection | ActiveTool::LassoSelection => {
                        let title = if self.active_tool == ActiveTool::RectSelection {
                            "Sélection Rectangle"
                        } else {
                            "Sélection Lasso"
                        };
                        ui.heading(title);
                        ui.separator();

                        ui.label("Mode d'opération booléenne :");
                        let is_replace = self.selection_mode == crate::selection::SelectionMode::Replace;
                        let is_add = self.selection_mode == crate::selection::SelectionMode::Add;
                        let is_sub = self.selection_mode == crate::selection::SelectionMode::Subtract;

                        if ui.selectable_label(is_replace, "Remplacer (Nouveau)").clicked() {
                            self.selection_mode = crate::selection::SelectionMode::Replace;
                        }
                        if ui.selectable_label(is_add, "+ Ajouter (Union)").clicked() {
                            self.selection_mode = crate::selection::SelectionMode::Add;
                        }
                        if ui.selectable_label(is_sub, "- Soustraire (Différence)").clicked() {
                            self.selection_mode = crate::selection::SelectionMode::Subtract;
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.heading("Actions rapides");

                        if ui.button("Tout sélectionner (Ctrl+A)").clicked() {
                            self.canvas.select_all(queue);
                        }
                        if ui.button("Tout désélectionner (Ctrl+D)").clicked() {
                            self.canvas.clear_selection(queue);
                        }
                        if ui.button("Inverser la sélection (Ctrl+I)").clicked() {
                            self.canvas.invert_selection(queue);
                        }
                        if ui.button("Supprimer pixels (Suppr)").clicked() {
                            self.canvas.delete_selected_pixels(queue, device);
                        }

                        ui.add_space(8.0);
                        if ui.button("Transformer la sélection (T)").clicked() {
                            self.active_tool = ActiveTool::Transform;
                            self.canvas.start_transform(device, queue);
                        }
                    }
                    ActiveTool::Transform => {
                        ui.heading("Transformation libre");
                        ui.separator();

                        if self.canvas.transform_session.is_active {
                            ui.label("Contrôles :");
                            if ui.button("Valider la transformation (Entrée)").clicked() {
                                self.canvas.commit_transform(device, queue);
                            }
                            if ui.button("Annuler la transformation (Échap)").clicked() {
                                self.canvas.cancel_transform(device, queue);
                            }

                            ui.add_space(10.0);
                            ui.separator();
                            ui.label("Symétries & Orientations :");
                            ui.horizontal(|ui| {
                                if ui.button("Miroir H").clicked() {
                                    self.canvas.transform_session.flip_h = !self.canvas.transform_session.flip_h;
                                    self.canvas.needs_composite = true;
                                }
                                if ui.button("Miroir V").clicked() {
                                    self.canvas.transform_session.flip_v = !self.canvas.transform_session.flip_v;
                                    self.canvas.needs_composite = true;
                                }
                            });
                            ui.horizontal(|ui| {
                                if ui.button("-90°").clicked() {
                                    self.canvas.transform_session.angle -= std::f32::consts::FRAC_PI_2;
                                    self.canvas.needs_composite = true;
                                }
                                if ui.button("+90°").clicked() {
                                    self.canvas.transform_session.angle += std::f32::consts::FRAC_PI_2;
                                    self.canvas.needs_composite = true;
                                }
                            });

                            ui.add_space(8.0);
                            let mut deg = self.canvas.transform_session.angle.to_degrees();
                            ui.label("Angle précis :");
                            if ui.add(egui::Slider::new(&mut deg, -180.0..=180.0).suffix("°")).changed() {
                                self.canvas.transform_session.angle = deg.to_radians();
                                self.canvas.needs_composite = true;
                            }
                        } else {
                            ui.label("Aucune transformation en cours.");
                            ui.add_space(8.0);
                            if ui.button("Commencer la transformation").clicked() {
                                self.canvas.start_transform(device, queue);
                            }
                        }
                    }
                }
            });

            // Panneau droit : Calques
            egui::containers::Panel::right("layers_panel")
                .resizable(false)
                .default_size(240.0)
                .show(root_ui, |ui| {
                    ui.add_space(8.0);
                    ui.heading("Calques");
                    ui.separator();

                    ui.horizontal(|ui| {
                        if ui.button("+ Nouveau calque").clicked() {
                            let count = self.canvas.layers.len();
                            let new_idx =
                                self.canvas
                                    .add_layer(device, queue, format!("Calque {}", count));
                            self.canvas
                                .push_undo_action(crate::canvas::UndoAction::LayerAdded {
                                    layer_idx: new_idx,
                                });
                        }
                        let can_delete =
                            self.canvas.layers.len() > 1 && self.canvas.active_layer > 0;
                        if ui
                            .add_enabled(can_delete, egui::Button::new("Supprimer"))
                            .clicked()
                        {
                            let del_idx = self.canvas.active_layer;
                            if let Some(saved) = self.canvas.delete_layer_saved(del_idx) {
                                self.canvas.push_undo_action(
                                    crate::canvas::UndoAction::LayerRemoved {
                                        layer_idx: del_idx,
                                        saved_layer: saved,
                                    },
                                );
                            }
                        }
                        if ui.button("Dupliquer").clicked()
                            && let Some(new_idx) =
                                self.canvas
                                    .duplicate_layer(device, queue, self.canvas.active_layer)
                        {
                            self.canvas
                                .push_undo_action(crate::canvas::UndoAction::LayerAdded {
                                    layer_idx: new_idx,
                                });
                        }
                    });

                    ui.add_space(8.0);
                    ui.separator();

                    let active = self.canvas.active_layer;
                    let num_layers = self.canvas.layers.len();
                    let mut move_up_idx = None;
                    let mut move_down_idx = None;
                    let mut blend_mode_change = None;
                    let mut opacity_change = None;
                    let mut visibility_change = None;

                    egui::ScrollArea::vertical()
                        .max_height(420.0)
                        .show(ui, |ui| {
                            for idx in (0..num_layers).rev() {
                                let is_active = idx == active;
                                let is_background = idx == 0;
                                let layer = &mut self.canvas.layers[idx];

                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        let mut vis = layer.visible;
                                        let label_vis = if vis { "Visible" } else { "Masqué" };
                                        if ui.button(label_vis).clicked() {
                                            let old_visible = vis;
                                            vis = !vis;
                                            self.canvas.needs_composite = true;
                                            visibility_change = Some((idx, old_visible, vis));
                                        }
                                        layer.visible = vis;

                                        let display_title = if is_background {
                                            format!("{} (Fond)", layer.name)
                                        } else {
                                            layer.name.clone()
                                        };

                                        if ui.selectable_label(is_active, display_title).clicked() {
                                            self.canvas.active_layer = idx;
                                        }

                                        if !is_background {
                                            let can_up = idx + 1 < num_layers;
                                            let can_down = idx > 1;

                                            if ui
                                                .add_enabled(can_up, egui::Button::new("⬆"))
                                                .on_hover_text("Monter le calque")
                                                .clicked()
                                            {
                                                move_up_idx = Some(idx);
                                            }
                                            if ui
                                                .add_enabled(can_down, egui::Button::new("⬇"))
                                                .on_hover_text("Descendre le calque")
                                                .clicked()
                                            {
                                                move_down_idx = Some(idx);
                                            }
                                        }
                                    });

                                    if !is_background {
                                        ui.horizontal(|ui| {
                                            ui.label("Mode :");
                                            let mut current_mode = layer.blend_mode;
                                            egui::ComboBox::from_id_salt(format!(
                                                "blend_mode_{}",
                                                layer.id
                                            ))
                                            .selected_text(current_mode.as_str())
                                            .show_ui(
                                                ui,
                                                |ui| {
                                                    for mode in BlendMode::ALL {
                                                        if ui
                                                            .selectable_value(
                                                                &mut current_mode,
                                                                mode,
                                                                mode.as_str(),
                                                            )
                                                            .changed()
                                                        {
                                                            blend_mode_change = Some((
                                                                idx,
                                                                layer.blend_mode,
                                                                current_mode,
                                                            ));
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                    }

                                    ui.horizontal(|ui| {
                                        ui.label("Opacité :");
                                        let mut op = layer.opacity;
                                        let slider_resp = ui.add(
                                            egui::Slider::new(&mut op, 0.0..=1.0).custom_formatter(
                                                |n, _| format!("{:.0} %", n * 100.0),
                                            ),
                                        );
                                        if slider_resp.drag_started() {
                                            self.slider_initial_opacity =
                                                Some((idx, layer.opacity));
                                        }
                                        if slider_resp.changed() {
                                            let old_op = self
                                                .slider_initial_opacity
                                                .filter(|(start_idx, _)| *start_idx == idx)
                                                .map(|(_, value)| value)
                                                .unwrap_or(layer.opacity);
                                            self.slider_initial_opacity = Some((idx, old_op));
                                            layer.set_opacity(queue, op);
                                            self.canvas.needs_composite = true;
                                        }
                                        let opacity_committed = slider_resp.drag_stopped()
                                            || (slider_resp.changed() && !slider_resp.dragged());
                                        if opacity_committed
                                            && let Some((start_idx, old_op)) =
                                                self.slider_initial_opacity.take()
                                            && start_idx == idx
                                            && (old_op - op).abs() > 1e-4
                                        {
                                            opacity_change = Some((idx, old_op, op));
                                        }
                                    });
                                });
                            }
                        });

                    if let Some(idx) = move_up_idx
                        && self.canvas.move_layer_up(idx)
                    {
                        self.canvas.push_undo_action(
                            crate::canvas::UndoAction::LayerOrderChanged {
                                from_idx: idx,
                                to_idx: idx + 1,
                            },
                        );
                    }
                    if let Some(idx) = move_down_idx
                        && self.canvas.move_layer_down(idx)
                    {
                        self.canvas.push_undo_action(
                            crate::canvas::UndoAction::LayerOrderChanged {
                                from_idx: idx,
                                to_idx: idx - 1,
                            },
                        );
                    }
                    if let Some((idx, old_mode, new_mode)) = blend_mode_change {
                        self.canvas.layers[idx].set_blend_mode(queue, new_mode);
                        self.canvas.needs_composite = true;
                        self.canvas.push_undo_action(
                            crate::canvas::UndoAction::LayerBlendModeChanged {
                                layer_idx: idx,
                                old_mode,
                                new_mode,
                            },
                        );
                    }
                    if let Some((idx, old_op, new_op)) = opacity_change {
                        self.canvas.push_undo_action(
                            crate::canvas::UndoAction::LayerOpacityChanged {
                                layer_idx: idx,
                                old_opacity: old_op,
                                new_opacity: new_op,
                            },
                        );
                    }
                    if let Some((idx, old_visible, new_visible)) = visibility_change {
                        self.canvas.push_undo_action(
                            crate::canvas::UndoAction::LayerVisibilityChanged {
                                layer_idx: idx,
                                old_visible,
                                new_visible,
                            },
                        );
                    }

                    ui.add_space(14.0);
                    ui.separator();
                    if ui.button("Effacer le calque actif").clicked()
                        && self.canvas.active_layer < self.canvas.layers.len()
                    {
                        let idx = self.canvas.active_layer;
                        self.canvas.clear_layer_with_undo(device, queue, idx);
                    }
                });
        }

        // Rendu de la loupe circulaire Pipette lors du maintien d'Alt
        let ppp = root_ui.ctx().pixels_per_point();
        let screen_rect = root_ui
            .ctx()
            .input(|i| i.raw.screen_rect)
            .unwrap_or(root_ui.clip_rect());
        let physical_screen_size = [screen_rect.width() * ppp, screen_rect.height() * ppp];
        self.physical_screen_size = physical_screen_size;

        // Calcul précis du viewport central délimité par les panneaux d'outils et de calques
        let viewport_rect = if self.ui_visible {
            let avail = root_ui.available_rect_before_wrap();
            if avail.is_positive() && avail.width() > 50.0 && avail.height() > 50.0 {
                avail
            } else {
                let mut vr = screen_rect;
                vr.min.y += 36.0;
                if self.canvas.has_selection
                    || self.canvas.transform_session.is_active
                    || self.active_tool == ActiveTool::RectSelection
                    || self.active_tool == ActiveTool::LassoSelection
                    || self.active_tool == ActiveTool::Transform
                {
                    vr.min.y += 32.0;
                }
                vr.min.x += 240.0;
                vr.max.x -= 240.0;
                vr
            }
        } else {
            screen_rect
        };

        const RULER_THICKNESS: f32 = 20.0;
        let canvas_content_rect = if self.show_rulers {
            egui::Rect::from_min_max(
                egui::pos2(
                    viewport_rect.left() + RULER_THICKNESS,
                    viewport_rect.top() + RULER_THICKNESS,
                ),
                viewport_rect.max,
            )
        } else {
            viewport_rect
        };

        if self.is_alt_pressed {
            let canvas_pos = self.canvas.screen_to_canvas(
                self.cursor_screen_pos,
                physical_screen_size,
                self.pan,
                self.zoom,
            );
            let cx = canvas_pos[0].round() as i32;
            let cy = canvas_pos[1].round() as i32;

            if (self.last_loupe_canvas_coord != Some([cx, cy]) || self.loupe_data.is_none())
                && let Some(data) =
                    self.canvas
                        .sample_patch(device, queue, canvas_pos[0], canvas_pos[1], 9)
            {
                self.loupe_data = Some(data);
                self.last_loupe_canvas_coord = Some([cx, cy]);
            }

            if let Some((center_rgb, patch)) = &self.loupe_data {
                render_circular_loupe(
                    root_ui,
                    [
                        self.cursor_screen_pos[0] / ppp,
                        self.cursor_screen_pos[1] / ppp,
                    ],
                    *center_rgb,
                    patch,
                );
            }
        }

        // Rendu interactif du Gizmo de transformation et des tracés de sélection en cours (R3)
        let painter = root_ui.painter();

        // 0. Quadrillage mi-transparent lorsque le zoom s'approche des pixels (>= 3.0x)
        // Strictement clippé et borné à la zone centrale visible de la toile
        if self.show_pixel_grid {
            render_pixel_grid(
                painter,
                canvas_content_rect,
                &self.canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
        }

        let content_painter = painter.with_clip_rect(canvas_content_rect);

        // 1. Prévisualisation rectangle de sélection en cours
        if let (Some(start), Some(curr)) = (self.rect_select_start, self.rect_select_current) {
            let sc_start = self.canvas.canvas_to_egui_point(
                start,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let sc_curr = self.canvas.canvas_to_egui_point(
                curr,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
            content_painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                egui::StrokeKind::Inside,
            );
        }

        // 2. Prévisualisation lasso de sélection en cours
        if !self.lasso_points.is_empty() {
            let s_pts: Vec<egui::Pos2> = self
                .lasso_points
                .iter()
                .map(|p| {
                    self.canvas.canvas_to_egui_point(
                        *p,
                        physical_screen_size,
                        self.pan,
                        self.zoom,
                        ppp,
                    )
                })
                .collect();
            for i in 0..s_pts.len() - 1 {
                content_painter.line_segment(
                    [s_pts[i], s_pts[i + 1]],
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                );
            }
            // Ligne dynamique reliant le dernier point au curseur souris actuel pour éliminer tout retard perçu
            if let Some(last_egui_pos) = s_pts.last() {
                let cursor_egui_pos = root_ui
                    .ctx()
                    .input(|i| i.pointer.latest_pos())
                    .unwrap_or_else(|| {
                        egui::pos2(
                            self.cursor_screen_pos[0] / ppp,
                            self.cursor_screen_pos[1] / ppp,
                        )
                    });
                content_painter.line_segment(
                    [*last_egui_pos, cursor_egui_pos],
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                );
            }
        }

        // 3. Rendu du Gizmo de transformation si active
        if self.canvas.transform_session.is_active {
            let corners = self.canvas.transform_session.get_corners();
            let s_corners: Vec<egui::Pos2> = corners
                .iter()
                .map(|c| {
                    self.canvas.canvas_to_egui_point(
                        *c,
                        physical_screen_size,
                        self.pan,
                        self.zoom,
                        ppp,
                    )
                })
                .collect();

            // Bordures orientées du rectangle
            content_painter.line_segment(
                [s_corners[0], s_corners[1]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[1], s_corners[2]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[2], s_corners[3]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[3], s_corners[0]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );

            // Poignées de coin (carrés blancs bordés de bleu)
            for sc in &s_corners {
                let r = egui::Rect::from_center_size(*sc, egui::vec2(10.0, 10.0));
                content_painter.rect_filled(r, 2.0, egui::Color32::WHITE);
                content_painter.rect_stroke(
                    r,
                    2.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
                    egui::StrokeKind::Inside,
                );
            }

            // Poignée de rotation (ligne + cercle au sommet)
            let rot_canvas = self.canvas.transform_session.get_rotate_handle_pos();
            let rot_pos = self.canvas.canvas_to_egui_point(
                rot_canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let top_center = egui::pos2(
                (s_corners[0].x + s_corners[1].x) * 0.5,
                (s_corners[0].y + s_corners[1].y) * 0.5,
            );
            content_painter.line_segment(
                [top_center, rot_pos],
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.circle_filled(rot_pos, 6.0, egui::Color32::WHITE);
            content_painter.circle_stroke(
                rot_pos,
                6.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
            );
        }

        // 4. Règles graduées sur les bords de la zone de dessin (Affichage)
        if self.show_rulers && viewport_rect.width() > 60.0 && viewport_rect.height() > 60.0 {
            render_rulers(
                painter,
                viewport_rect,
                &self.canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
                self.cursor_screen_pos,
            );
        }

        // 5. Pilule HUD d'informations et de statut en bas du canevas
        if self.ui_visible && canvas_content_rect.width() > 320.0 {
            render_canvas_hud_pill(
                root_ui,
                canvas_content_rect,
                self.active_tool,
                self.cursor_screen_pos,
                physical_screen_size,
                self.pan,
                self.zoom,
                self.canvas.width,
                self.canvas.height,
                self.last_pressure,
                &self.canvas,
            );
        }

        // Modal de configuration de la taille de la toile (R5)
        if self.canvas_dialog.is_open {
            let mut close_dialog = false;
            let mut confirm_dialog = false;
            let title = match self.canvas_dialog.context {
                CanvasDialogContext::NewProject => "Nouveau projet - Dimensions de la toile",
                CanvasDialogContext::ResizeCanvas => "Redimensionner la toile",
            };

            let modal_response =
                egui::Modal::new(egui::Id::unique("canvas_size_modal")).show(root_ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    ui.heading(title);
                    ui.add_space(8.0);

                    ui.label("Préconfigurations :");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Fhd1080p,
                                "1080p (1920x1080)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Fhd1080p);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Uhd4k,
                                "4K (3840x2160)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Uhd4k);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Square1080,
                                "Carré (1080x1080)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Square1080);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Square2048,
                                "Carré 2K (2048x2048)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Square2048);
                        }
                    });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("Largeur :");
                        let w_resp = ui.text_edit_singleline(&mut self.canvas_dialog.width_input);
                        if w_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label("px");
                    });

                    ui.horizontal(|ui| {
                        ui.label("Hauteur :");
                        let h_resp = ui.text_edit_singleline(&mut self.canvas_dialog.height_input);
                        if h_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label("px");
                    });

                    if let Some(err) = &self.canvas_dialog.error_message {
                        ui.add_space(4.0);
                        ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                    }

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(egui::RichText::new("Confirmer").strong())
                            .clicked()
                        {
                            confirm_dialog = true;
                        }
                        if ui.button("Annuler").clicked() {
                            close_dialog = true;
                        }
                    });
                });
            if modal_response.should_close() {
                close_dialog = true;
            }

            if confirm_dialog {
                let _ = self.confirm_canvas_dialog(device, queue);
            }
            if close_dialog {
                self.canvas_dialog.is_open = false;
            }
        }

        // Écran d'accueil et historique des projets récents (R6)
        if self.show_welcome_screen {
            let mut close_welcome = false;
            let mut open_new = false;
            let mut load_path: Option<std::path::PathBuf> = None;

            let welcome_response = egui::Modal::new(egui::Id::unique("welcome_screen_modal")).show(
                root_ui.ctx(),
                |ui| {
                    ui.set_width(540.0);

                    ui.horizontal(|ui| {
                        if let Some(logo) = &self.logo_texture {
                            ui.add(
                                egui::Image::new(logo).fit_to_exact_size(egui::vec2(52.0, 52.0)),
                            );
                            ui.add_space(8.0);
                        }
                        ui.vertical(|ui| {
                            ui.heading("Logiciel de Dessin");
                            ui.label(
                                egui::RichText::new(
                                    "Atelier de création numérique professionnel en Rust",
                                )
                                .weak(),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if ui
                            .button(egui::RichText::new("Nouveau projet...").strong())
                            .clicked()
                        {
                            open_new = true;
                        }
                        if ui.button("Ouvrir un projet (.agd)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::OpenAgd,
                                self.current_project_path.as_deref(),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Continuer vers la toile").clicked() {
                                close_welcome = true;
                            }
                        });
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    ui.heading("Projets récents");
                    ui.add_space(4.0);

                    let recent_list = self.recent_store.get_metadata_list();
                    if recent_list.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("Aucun projet récent enregistré.")
                                .italics()
                                .weak(),
                        );
                        ui.add_space(10.0);
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for meta in recent_list {
                                    ui.group(|ui| {
                                        ui.horizontal(|ui| {
                                            let filename = meta
                                                .path
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| meta.path.display().to_string());

                                            if ui.button(&filename).clicked() {
                                                load_path = Some(meta.path.clone());
                                            }

                                            ui.label(format!(
                                                "{} x {} px",
                                                meta.width, meta.height
                                            ));
                                            ui.label(format_file_size(meta.file_size_bytes));
                                            ui.label(format_modified(meta.modified));
                                        });
                                        ui.label(
                                            egui::RichText::new(meta.path.display().to_string())
                                                .small()
                                                .weak(),
                                        );
                                    });
                                }
                            });
                    }
                },
            );

            if welcome_response.should_close() {
                close_welcome = true;
            }

            if open_new {
                self.open_new_project_dialog();
            }
            if let Some(p) = load_path {
                self.pending_path = Some(p);
                if !self.is_dirty() {
                    self.show_welcome_screen = false;
                }
                self.request_open_project(device, queue);
            }
            if close_welcome {
                self.show_welcome_screen = false;
            }
        }

        if self.dirty_confirm_open {
            let mut discard = false;
            let mut save = false;
            let mut cancel = false;
            let response = egui::Modal::new(egui::Id::NULL.with("dirty_document_confirmation"))
                .show(root_ui.ctx(), |ui| {
                    ui.heading("Modifications non enregistrées");
                    ui.add_space(6.0);
                    ui.label("Le document courant contient des modifications. Que faire ?");
                    ui.add_space(10.0);
                    if ui.button("Enregistrer puis continuer").clicked() {
                        save = true;
                    }
                    if ui.button("Ignorer les modifications").clicked() {
                        discard = true;
                    }
                    if ui.button("Annuler").clicked() {
                        cancel = true;
                    }
                });
            if response.should_close() {
                cancel = true;
            }
            if cancel {
                self.dirty_confirm_open = false;
                self.pending_action = None;
                self.pending_path = None;
                self.save_follow_up = None;
            } else if save {
                self.dirty_confirm_open = false;
                self.save_follow_up = self.pending_action.take();
                self.file_dialog.open(
                    FileDialogKind::SaveAgd,
                    self.current_project_path.as_deref(),
                );
            } else if discard {
                self.dirty_confirm_open = false;
                if let Some(action) = self.pending_action.take() {
                    self.execute_pending_action(action, device, queue);
                }
            }
        }

        match self.file_dialog.show(root_ui.ctx()) {
            FileDialogAction::Open(path) => self.load_agd(device, queue, &path),
            FileDialogAction::Save(path) => self.save_agd(device, queue, &path),
            FileDialogAction::Export(path) => self.export_png(device, queue, &path),
            FileDialogAction::Cancel => {
                self.save_follow_up = None;
                self.pending_path = None;
            }
            FileDialogAction::None => {}
        }
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} o", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} Ko", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} Mo", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_modified(time: std::time::SystemTime) -> String {
    match time.elapsed() {
        Ok(d) => {
            let secs = d.as_secs();
            if secs < 60 {
                "à l'instant".to_string()
            } else if secs < 3600 {
                format!("il y a {} min", secs / 60)
            } else if secs < 86400 {
                format!("il y a {} h", secs / 3600)
            } else {
                format!("il y a {} j", secs / 86400)
            }
        }
        Err(_) => "récemment".to_string(),
    }
}

/// Rendu de la loupe circulaire grossissante avec grille de pixels 9x9, réticule et badge hexadécimal
fn render_circular_loupe(
    ui: &mut egui::Ui,
    cursor_pos: [f32; 2],
    center_rgb: [f32; 3],
    patch: &[[u8; 4]],
) {
    let screen_rect = ui
        .ctx()
        .input(|i| i.raw.screen_rect)
        .unwrap_or(ui.clip_rect());
    let r_lens = 46.0;

    // Décalage de la loupe par rapport au curseur pour ne pas masquer la zone sous la pointe
    let mut loupe_center = egui::pos2(cursor_pos[0] + 55.0, cursor_pos[1] - 55.0);

    // Maintien dans les limites de l'écran
    if loupe_center.x + r_lens + 10.0 > screen_rect.max.x {
        loupe_center.x = cursor_pos[0] - 55.0;
    }
    if loupe_center.y - r_lens - 10.0 < screen_rect.min.y {
        loupe_center.y = cursor_pos[1] + 55.0;
    }
    if loupe_center.y + r_lens + 40.0 > screen_rect.max.y {
        loupe_center.y = cursor_pos[1] - 55.0;
    }

    let painter = ui.painter();

    // 1. Ombre circulaire
    painter.circle_stroke(
        loupe_center,
        r_lens + 2.0,
        egui::Stroke::new(6.0, egui::Color32::from_black_alpha(100)),
    );

    // 2. Grille de pixels grossis (9x9)
    let cell_size = 10.0;
    let grid_half = 45.0;

    if patch.len() >= 81 {
        for row in 0..9 {
            for col in 0..9 {
                let idx = row * 9 + col;
                let p_min = egui::pos2(
                    loupe_center.x - grid_half + col as f32 * cell_size,
                    loupe_center.y - grid_half + row as f32 * cell_size,
                );
                let cell_rect = egui::Rect::from_min_size(p_min, egui::vec2(cell_size, cell_size));
                let cell_center = cell_rect.center();

                // N'affiche que les cellules dont le centre se situe dans le disque de la lentille
                if (cell_center - loupe_center).length() <= r_lens + 2.0 {
                    let rgba = patch[idx];
                    let col32 =
                        egui::Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
                    painter.rect_filled(cell_rect, 0.0, col32);
                    painter.rect_stroke(
                        cell_rect,
                        0.0,
                        egui::Stroke::new(0.5, egui::Color32::from_black_alpha(40)),
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
    }

    // 3. Réticule central à fort contraste autour du pixel central (row=4, col=4)
    let center_min = egui::pos2(loupe_center.x - 5.0, loupe_center.y - 5.0);
    let center_rect = egui::Rect::from_min_size(center_min, egui::vec2(cell_size, cell_size));
    painter.rect_stroke(
        center_rect,
        0.0,
        egui::Stroke::new(2.0, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        center_rect.expand(1.0),
        0.0,
        egui::Stroke::new(1.0, egui::Color32::BLACK),
        egui::StrokeKind::Outside,
    );

    // Repères en croix
    let tick_stroke_white = egui::Stroke::new(1.5, egui::Color32::WHITE);
    let tick_stroke_black = egui::Stroke::new(1.5, egui::Color32::BLACK);
    painter.line_segment(
        [
            egui::pos2(loupe_center.x - 16.0, loupe_center.y),
            egui::pos2(loupe_center.x - 6.0, loupe_center.y),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x - 15.0, loupe_center.y),
            egui::pos2(loupe_center.x - 6.0, loupe_center.y),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x + 6.0, loupe_center.y),
            egui::pos2(loupe_center.x + 16.0, loupe_center.y),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x + 6.0, loupe_center.y),
            egui::pos2(loupe_center.x + 15.0, loupe_center.y),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y - 16.0),
            egui::pos2(loupe_center.x, loupe_center.y - 6.0),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y - 15.0),
            egui::pos2(loupe_center.x, loupe_center.y - 6.0),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y + 6.0),
            egui::pos2(loupe_center.x, loupe_center.y + 16.0),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y + 6.0),
            egui::pos2(loupe_center.x, loupe_center.y + 15.0),
        ],
        tick_stroke_white,
    );

    // 4. Monture circulaire de la lentille (multi-anneaux blanc/gris)
    painter.circle_stroke(
        loupe_center,
        r_lens,
        egui::Stroke::new(3.0, egui::Color32::WHITE),
    );
    painter.circle_stroke(
        loupe_center,
        r_lens - 1.5,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
    );
    painter.circle_stroke(
        loupe_center,
        r_lens + 1.5,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
    );

    // 5. Badge sous la lentille affichant le code hexadécimal et l'échantillon de couleur
    let badge_rect = egui::Rect::from_center_size(
        egui::pos2(loupe_center.x, loupe_center.y + r_lens + 18.0),
        egui::vec2(110.0, 24.0),
    );
    painter.rect_filled(badge_rect, 6.0, egui::Color32::from_black_alpha(225));
    painter.rect_stroke(
        badge_rect,
        6.0,
        egui::Stroke::new(1.0, egui::Color32::from_gray(120)),
        egui::StrokeKind::Inside,
    );

    let r_u8 = (center_rgb[0] * 255.0).round().clamp(0.0, 255.0) as u8;
    let g_u8 = (center_rgb[1] * 255.0).round().clamp(0.0, 255.0) as u8;
    let b_u8 = (center_rgb[2] * 255.0).round().clamp(0.0, 255.0) as u8;

    let swatch_rect = egui::Rect::from_center_size(
        egui::pos2(badge_rect.min.x + 14.0, badge_rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    let center_color32 = egui::Color32::from_rgb(r_u8, g_u8, b_u8);
    painter.rect_filled(swatch_rect, 3.0, center_color32);
    painter.rect_stroke(
        swatch_rect,
        3.0,
        egui::Stroke::new(1.0, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );

    let hex_text = format!("#{:02X}{:02X}{:02X}", r_u8, g_u8, b_u8);
    painter.text(
        egui::pos2(badge_rect.min.x + 28.0, badge_rect.center().y),
        egui::Align2::LEFT_CENTER,
        hex_text,
        egui::FontId::monospace(13.0),
        egui::Color32::WHITE,
    );
}

const RULER_THICKNESS: f32 = 20.0;

/// Rendu des règles de mesure graduées en pixels sur les bords supérieur et gauche
fn render_rulers(
    painter: &egui::Painter,
    viewport_rect: egui::Rect,
    canvas: &Canvas,
    physical_screen_size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    ppp: f32,
    cursor_screen_pos: [f32; 2],
) {
    let top_ruler_rect = egui::Rect::from_min_max(
        egui::pos2(viewport_rect.left() + RULER_THICKNESS, viewport_rect.top()),
        egui::pos2(viewport_rect.right(), viewport_rect.top() + RULER_THICKNESS),
    );
    let left_ruler_rect = egui::Rect::from_min_max(
        egui::pos2(viewport_rect.left(), viewport_rect.top() + RULER_THICKNESS),
        egui::pos2(
            viewport_rect.left() + RULER_THICKNESS,
            viewport_rect.bottom(),
        ),
    );
    let corner_rect = egui::Rect::from_min_max(
        viewport_rect.min,
        egui::pos2(
            viewport_rect.left() + RULER_THICKNESS,
            viewport_rect.top() + RULER_THICKNESS,
        ),
    );

    let top_painter = painter.with_clip_rect(top_ruler_rect);
    let left_painter = painter.with_clip_rect(left_ruler_rect);
    let corner_painter = painter.with_clip_rect(corner_rect);

    let ruler_bg = egui::Color32::from_rgb(24, 25, 29);
    let ruler_border = egui::Stroke::new(1.0, egui::Color32::from_rgb(46, 49, 57));
    let tick_major = egui::Stroke::new(1.0, egui::Color32::from_rgb(130, 135, 150));
    let tick_minor = egui::Stroke::new(1.0, egui::Color32::from_rgb(70, 75, 88));
    let text_color = egui::Color32::from_rgb(160, 165, 178);
    let font_id_h = egui::FontId::monospace(8.0);
    let font_id_v = egui::FontId::monospace(7.5);

    // Dessin des fonds des règles avec bordures discrètes
    top_painter.rect_filled(top_ruler_rect, 0.0, ruler_bg);
    top_painter.line_segment(
        [top_ruler_rect.left_bottom(), top_ruler_rect.right_bottom()],
        ruler_border,
    );

    left_painter.rect_filled(left_ruler_rect, 0.0, ruler_bg);
    left_painter.line_segment(
        [left_ruler_rect.right_top(), left_ruler_rect.right_bottom()],
        ruler_border,
    );

    corner_painter.rect_filled(corner_rect, 0.0, egui::Color32::from_rgb(28, 30, 35));
    corner_painter.rect_stroke(corner_rect, 0.0, ruler_border, egui::StrokeKind::Inside);
    corner_painter.text(
        corner_rect.center(),
        egui::Align2::CENTER_CENTER,
        "px",
        font_id_h.clone(),
        egui::Color32::from_rgb(130, 135, 145),
    );

    // Détermination de l'intervalle de graduation selon le zoom
    let (major_step, minor_step) = if zoom >= 8.0 {
        (10, 2)
    } else if zoom >= 4.0 {
        (25, 5)
    } else if zoom >= 1.5 {
        (50, 10)
    } else if zoom >= 0.7 {
        (100, 20)
    } else if zoom >= 0.3 {
        (250, 50)
    } else if zoom >= 0.15 {
        (500, 100)
    } else {
        (1000, 200)
    };

    // Coordonnées visibles de la toile sur l'écran
    let visible_canvas_min = canvas.screen_to_canvas(
        [viewport_rect.left() * ppp, viewport_rect.top() * ppp],
        physical_screen_size,
        pan,
        zoom,
    );
    let visible_canvas_max = canvas.screen_to_canvas(
        [viewport_rect.right() * ppp, viewport_rect.bottom() * ppp],
        physical_screen_size,
        pan,
        zoom,
    );

    let start_x = ((visible_canvas_min[0] / minor_step as f32).floor() as i32) * minor_step;
    let end_x = ((visible_canvas_max[0] / minor_step as f32).ceil() as i32) * minor_step;

    // Règle horizontale (Haut)
    for cx in (start_x..=end_x).step_by(minor_step as usize) {
        let sc_pt =
            canvas.canvas_to_egui_point([cx as f32, 0.0], physical_screen_size, pan, zoom, ppp);
        let screen_x = sc_pt.x;
        if screen_x < top_ruler_rect.left() || screen_x > top_ruler_rect.right() {
            continue;
        }

        let is_major = cx % major_step == 0;
        let tick_len = if is_major { 6.5 } else { 3.5 };
        let stroke = if is_major { tick_major } else { tick_minor };

        top_painter.line_segment(
            [
                egui::pos2(screen_x, top_ruler_rect.bottom() - tick_len),
                egui::pos2(screen_x, top_ruler_rect.bottom()),
            ],
            stroke,
        );

        if is_major {
            top_painter.text(
                egui::pos2(screen_x + 3.0, top_ruler_rect.top() + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{}", cx),
                font_id_h.clone(),
                text_color,
            );
        }
    }

    let start_y = ((visible_canvas_min[1] / minor_step as f32).floor() as i32) * minor_step;
    let end_y = ((visible_canvas_max[1] / minor_step as f32).ceil() as i32) * minor_step;

    // Règle verticale (Gauche) - Affichage vertical empilé pour éliminer tout débordement
    for cy in (start_y..=end_y).step_by(minor_step as usize) {
        let sc_pt =
            canvas.canvas_to_egui_point([0.0, cy as f32], physical_screen_size, pan, zoom, ppp);
        let screen_y = sc_pt.y;
        if screen_y < left_ruler_rect.top() || screen_y > left_ruler_rect.bottom() {
            continue;
        }

        let is_major = cy % major_step == 0;
        let tick_len = if is_major { 6.0 } else { 3.5 };
        let stroke = if is_major { tick_major } else { tick_minor };

        left_painter.line_segment(
            [
                egui::pos2(left_ruler_rect.right() - tick_len, screen_y),
                egui::pos2(left_ruler_rect.right(), screen_y),
            ],
            stroke,
        );

        if is_major {
            let s = format!("{}", cy);
            let char_h = 7.5;
            let total_h = s.len() as f32 * char_h;
            let start_ty = screen_y - total_h * 0.5;
            for (ci, ch) in s.chars().enumerate() {
                let ty = start_ty + ci as f32 * char_h;
                if ty >= left_ruler_rect.top() && ty <= left_ruler_rect.bottom() - char_h {
                    left_painter.text(
                        egui::pos2(left_ruler_rect.left() + 5.5, ty),
                        egui::Align2::CENTER_TOP,
                        ch.to_string(),
                        font_id_v.clone(),
                        text_color,
                    );
                }
            }
        }
    }

    // Repères dynamiques du pointeur courant sur les règles
    let cursor_canvas = canvas.screen_to_canvas(cursor_screen_pos, physical_screen_size, pan, zoom);
    let cur_egui_pt =
        canvas.canvas_to_egui_point(cursor_canvas, physical_screen_size, pan, zoom, ppp);

    let indicator_color = egui::Color32::from_rgb(0, 180, 255);
    let ind_stroke = egui::Stroke::new(1.5, indicator_color);

    if cur_egui_pt.x >= top_ruler_rect.left() && cur_egui_pt.x <= top_ruler_rect.right() {
        top_painter.line_segment(
            [
                egui::pos2(cur_egui_pt.x, top_ruler_rect.top()),
                egui::pos2(cur_egui_pt.x, top_ruler_rect.bottom()),
            ],
            ind_stroke,
        );
    }

    if cur_egui_pt.y >= left_ruler_rect.top() && cur_egui_pt.y <= left_ruler_rect.bottom() {
        left_painter.line_segment(
            [
                egui::pos2(left_ruler_rect.left(), cur_egui_pt.y),
                egui::pos2(left_ruler_rect.right(), cur_egui_pt.y),
            ],
            ind_stroke,
        );
    }
}

/// Rendu du quadrillage mi-transparent lorsque le zoom s'approche des pixels individuels (>= 3.0x)
/// Strictement clippé et borné à la zone centrale visible de la toile
fn render_pixel_grid(
    painter: &egui::Painter,
    canvas_content_rect: egui::Rect,
    canvas: &Canvas,
    physical_screen_size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    ppp: f32,
) {
    if zoom < 3.0 {
        return;
    }

    let grid_painter = painter.with_clip_rect(canvas_content_rect);

    let phys_min = [
        canvas_content_rect.min.x * ppp,
        canvas_content_rect.min.y * ppp,
    ];
    let phys_max = [
        canvas_content_rect.max.x * ppp,
        canvas_content_rect.max.y * ppp,
    ];

    let top_left = canvas.screen_to_canvas(phys_min, physical_screen_size, pan, zoom);
    let bottom_right = canvas.screen_to_canvas(phys_max, physical_screen_size, pan, zoom);

    let min_x = (top_left[0].floor() as i32).clamp(0, canvas.width as i32);
    let max_x = (bottom_right[0].ceil() as i32).clamp(0, canvas.width as i32);
    let min_y = (top_left[1].floor() as i32).clamp(0, canvas.height as i32);
    let max_y = (bottom_right[1].ceil() as i32).clamp(0, canvas.height as i32);

    let count_x = max_x - min_x;
    let count_y = max_y - min_y;

    // Ne dessine la grille que si le nombre de lignes à l'écran reste borné pour des performances optimales
    if count_x > 0 && count_y > 0 && count_x <= 400 && count_y <= 400 {
        // Fondu progressif entre 3.0x et 6.0x (semi-transparent)
        let alpha_factor = ((zoom - 3.0) / 3.0).clamp(0.0, 1.0);
        let alpha_u8 = (alpha_factor * 60.0) as u8;
        let grid_stroke = egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(200, 205, 220, alpha_u8),
        );

        for x in min_x..=max_x {
            let p_top = canvas.canvas_to_egui_point(
                [x as f32, min_y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            let p_bot = canvas.canvas_to_egui_point(
                [x as f32, max_y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            grid_painter.line_segment([p_top, p_bot], grid_stroke);
        }

        for y in min_y..=max_y {
            let p_left = canvas.canvas_to_egui_point(
                [min_x as f32, y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            let p_right = canvas.canvas_to_egui_point(
                [max_x as f32, y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            grid_painter.line_segment([p_left, p_right], grid_stroke);
        }
    }
}

/// Rendu d'une pilule HUD moderne et semi-transparente en bas du canevas
fn render_canvas_hud_pill(
    root_ui: &mut egui::Ui,
    canvas_content_rect: egui::Rect,
    active_tool: ActiveTool,
    cursor_screen_pos: [f32; 2],
    physical_screen_size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    canvas_w: u32,
    canvas_h: u32,
    pressure: f32,
    canvas: &Canvas,
) {
    let cur_canvas = canvas.screen_to_canvas(cursor_screen_pos, physical_screen_size, pan, zoom);
    let is_inside_canvas = cur_canvas[0] >= 0.0
        && cur_canvas[0] < canvas_w as f32
        && cur_canvas[1] >= 0.0
        && cur_canvas[1] < canvas_h as f32;

    let tool_name = match active_tool {
        ActiveTool::Brush => "🖌️ Pinceau",
        ActiveTool::Eraser => "🧹 Gomme",
        ActiveTool::BucketFill => "🪣 Remplir",
        ActiveTool::Pipette => "💧 Pipette",
        ActiveTool::Pan => "✋ Vue",
        ActiveTool::RectSelection => "🔲 Rectangle",
        ActiveTool::LassoSelection => "➰ Lasso",
        ActiveTool::Transform => "🔄 Transf.",
    };

    let hud_pos = egui::pos2(
        canvas_content_rect.center().x,
        canvas_content_rect.bottom() - 16.0,
    );

    let hud_frame = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(22, 24, 29, 215))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(75, 80, 95, 170),
        ))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 4));

    egui::Area::new(egui::Id::unique("canvas_hud_pill"))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(hud_pos)
        .show(root_ui.ctx(), |ui| {
            hud_frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 0.0);

                    // Outil actif
                    ui.colored_label(egui::Color32::from_rgb(95, 175, 255), tool_name);
                    ui.colored_label(egui::Color32::from_rgb(60, 65, 75), "|");

                    // Coordonnées du curseur ou taille de la toile
                    if is_inside_canvas {
                        ui.monospace(format!("X:{:<4.0} Y:{:<4.0}", cur_canvas[0], cur_canvas[1]));
                    } else {
                        ui.label(format!("{} × {} px", canvas_w, canvas_h));
                    }
                    ui.colored_label(egui::Color32::from_rgb(60, 65, 75), "|");

                    // Zoom
                    ui.monospace(format!("{:.0}%", zoom * 100.0));

                    // Pression S-Pen si active
                    if pressure > 0.01 {
                        ui.colored_label(egui::Color32::from_rgb(60, 65, 75), "|");
                        ui.monospace(format!("Pen: {:.0}%", pressure * 100.0));
                    }
                });
            });
        });
}
