#[path = "ui/canvas_overlay.rs"]
mod canvas_overlay;
#[path = "application/commands.rs"]
mod commands;
#[path = "ui/dialogs.rs"]
mod dialogs;
#[path = "ui/hud.rs"]
mod hud;
#[path = "ui/menus.rs"]
mod menus;
#[path = "ui/panels.rs"]
mod panels;
#[path = "ui/tool_dock.rs"]
mod tool_dock;
#[path = "application/view.rs"]
mod view;

use crate::drawing::brush::{
    BrushMode, BrushSettings, BrushType, DabInstance, StrokeInterpolator, StrokePoint,
    SymmetryMode, SymmetrySettings, expand_symmetry,
};
use crate::drawing::color::{
    DynamicPalette, format_hex_color, hsv_to_rgb, parse_hex_color, parse_hsv_color,
    parse_rgb_color, rgb_to_hsv,
};
use crate::drawing::shape::{
    LineCap, LineJoin, ShapeKind, ShapeMask, ShapeModifiers, ShapeSettings,
    constrain_shape_endpoints, dabs_from_mask, rasterize_polyline_symmetry,
    rasterize_shape_symmetry,
};
use crate::engine::layer::BlendMode;
use crate::engine::{Canvas, Clipboard, LayerReadStatus};
use crate::file_browser::{FileDialogAction, FileDialogKind, FileDialogState};
use crate::icons::Icon;
use crate::shortcuts::{ShortcutAction, ShortcutKey, ShortcutTable};
use crate::ui::color_picker::hsv_color_picker;
use crate::ui::dock::layout::{DockLayout, DockZone, MIN_BOTTOM_HEIGHT, PanelId};
use crate::ui::dock::renderer::{DockEvent, DockPanelSpec, DockRenderer};
use crate::ui::theme;
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Instant;

/// Le Dock d'outils flotte en bas de la fenetre : aucune largeur laterale
/// n'est reservee a gauche du canevas.
const TOOL_DOCK_WIDTH: f32 = 0.0;

/// Échantillon de loupe : couleur centrale et patch RGBA 9x9.
type LoupeSample = ([f32; 3], Vec<[u8; 4]>);

const THUMBNAIL_SIZE: usize = 48;
const THUMBNAIL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(90);

/// Plafond de dabs en attente avant commit : evite une croissance
/// illimitee de la RAM pendant un long trait (notamment en symetrie Radial8).
const PENDING_DABS_CAP: usize = 65_536;

/// Lecture GPU en cours pour la vignette d'un calque.
struct ThumbnailRead {
    layer_id: usize,
    width: u32,
    height: u32,
    read: crate::engine::LayerReadback,
}

/// Cache de vignettes 48 x 48, rafraichi au plus une couche par intervalle.
#[derive(Default)]
struct ThumbnailCache {
    textures: HashMap<usize, egui::TextureHandle>,
    pending: Option<ThumbnailRead>,
    next_idx: usize,
    last_request: Option<Instant>,
}

/// Revient une image RGBA a une vignette carree par moyennage par blocs.
fn downsample_thumbnail(
    pixels: &[u8],
    width: usize,
    height: usize,
    size: usize,
) -> egui::ColorImage {
    let mut image = egui::ColorImage::new(
        [size, size],
        vec![egui::Color32::TRANSPARENT; size.saturating_mul(size)],
    );
    if width == 0 || height == 0 || pixels.len() < width.saturating_mul(height).saturating_mul(4) {
        return image;
    }

    for y in 0..size {
        let y0 = y * height / size;
        let y1 = ((y + 1) * height / size).max(y0 + 1);
        for x in 0..size {
            let x0 = x * width / size;
            let x1 = ((x + 1) * width / size).max(x0 + 1);
            let mut sum = [0u64; 4];
            for py in y0..y1 {
                for px in x0..x1 {
                    let index = (py * width + px) * 4;
                    for channel in 0..4 {
                        sum[channel] += u64::from(pixels[index + channel]);
                    }
                }
            }
            let count = ((y1 - y0) * (x1 - x0)) as u64;
            image.pixels[y * size + x] = egui::Color32::from_rgba_unmultiplied(
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                (sum[3] / count) as u8,
            );
        }
    }
    image
}

/// Une saisie textuelle n'est considérée comme une utilisation qu'après
/// validation explicite (Entrée), pas à chaque frappe.
fn is_committed(resp: &egui::Response, ui: &egui::Ui) -> bool {
    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Dessine une vignette arrondie sur un damier de transparence.
fn paint_thumbnail_sized(ui: &mut egui::Ui, texture: Option<&egui::TextureHandle>, side: f32) {
    let size = egui::vec2(side, side);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let rounding = egui::CornerRadius::same(7);
    let painter = ui.painter();
    painter.rect_filled(rect, rounding, egui::Color32::from_rgb(40, 43, 50));
    let light = egui::Color32::from_rgb(58, 62, 72);
    let dark = egui::Color32::from_rgb(40, 43, 50);
    let cell = 6.0_f32;
    let mut row = 0u32;
    let mut y = rect.top();
    while y < rect.bottom() {
        let height = cell.min(rect.bottom() - y);
        let mut column = 0u32;
        let mut x = rect.left();
        while x < rect.right() {
            let width = cell.min(rect.right() - x);
            let color = if (row + column).is_multiple_of(2) {
                light
            } else {
                dark
            };
            painter.rect_filled(
                egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, height)),
                0.0,
                color,
            );
            x += cell;
            column += 1;
        }
        y += cell;
        row += 1;
    }
    if let Some(texture) = texture {
        let inner = rect.shrink(1.0);
        egui::Image::new(texture)
            .fit_to_exact_size(inner.size())
            .corner_radius(egui::CornerRadius::same(6))
            .paint_at(ui, inner);
    }
    ui.painter().rect_stroke(
        rect,
        rounding,
        egui::Stroke::new(1.0, theme::white_alpha(28)),
        egui::StrokeKind::Inside,
    );
}

/// Tab est réservé au niveau fenêtre : il ne doit jamais atteindre egui quand
/// aucun champ de texte ni modale ne le réclame.
pub const fn should_consume_tab(pressed: bool, repeat: bool, shortcuts_blocked: bool) -> bool {
    pressed && !repeat && !shortcuts_blocked
}

/// La loupe pipette n'est active que sur le canevas. Les raccourcis Alt+clic
/// du panneau Calques restent disponibles hors de cette zone.
pub const fn should_activate_loupe(
    pressed: bool,
    pointer_over_canvas: bool,
    over_egui: bool,
    shortcuts_blocked: bool,
) -> bool {
    pressed && pointer_over_canvas && !over_egui && !shortcuts_blocked
}

/// Retire le focus clavier egui pour qu'un Tab suivant ne sélectionne pas un
/// bouton du dock latéral.
pub fn clear_keyboard_focus(ctx: &egui::Context) {
    ctx.memory_mut(|memory| memory.stop_text_input());
}

/// Arrondit un point canvas au multiple de pas le plus proche.
/// Un pas nul ou un point hors limites est laisse tel quel par l'appelant.
pub fn snap_to_grid(point: [f32; 2], step: u32) -> [f32; 2] {
    if step == 0 {
        return point;
    }
    let step = step as f32;
    [
        (point[0] / step).round() * step,
        (point[1] / step).round() * step,
    ]
}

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
    Line,
    Rectangle,
    Ellipse,
}

/// État brut des modificateurs clavier, mis à jour par winit et utilisé pour
/// les gestures (formes, navigation) sans dépendre du frame egui courant.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputModifiers {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl InputModifiers {
    pub fn new(shift: bool, alt: bool, ctrl: bool) -> Self {
        Self { shift, alt, ctrl }
    }

    pub fn shape(&self) -> ShapeModifiers {
        ShapeModifiers::new(self.shift, self.alt)
    }
}

#[path = "application/autosave.rs"]
mod autosave;
#[path = "application/session.rs"]
mod session;

use crate::storage::paths::ProfilePaths;
pub use autosave::{
    AutosaveCandidate, AutosaveFingerprint, AutosavePhase, AutosaveSession, AutosaveState,
};
use session::DocumentState;
pub use session::PendingAction;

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

/// État de la modale de réassignation des raccourcis.
#[derive(Debug, Default)]
pub struct ShortcutDialogState {
    pub open: bool,
    pub capturing: Option<ShortcutAction>,
    pub message: Option<String>,
}

/// Nombre maximum d'échantillons conservés par les statistiques de performance.
pub const PERF_SAMPLE_COUNT: usize = 120;

/// Temps CPU mesurés pour les phases d'une frame, en millisecondes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct PerfPhases {
    pub dabs_ms: f32,
    pub autosave_ms: f32,
    pub composite_ms: f32,
    pub ui_ms: f32,
    pub render_ms: f32,
    pub present_ms: f32,
    pub poll_ms: f32,
}

/// Statistiques de rendu sans allocation par frame : ring buffer de taille fixe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PerfStats {
    frame_ms: [f32; PERF_SAMPLE_COUNT],
    gpu_poll_ms: [f32; PERF_SAMPLE_COUNT],
    phase_dabs_ms: [f32; PERF_SAMPLE_COUNT],
    phase_autosave_ms: [f32; PERF_SAMPLE_COUNT],
    phase_composite_ms: [f32; PERF_SAMPLE_COUNT],
    phase_ui_ms: [f32; PERF_SAMPLE_COUNT],
    phase_render_ms: [f32; PERF_SAMPLE_COUNT],
    phase_present_ms: [f32; PERF_SAMPLE_COUNT],
    phase_poll_ms: [f32; PERF_SAMPLE_COUNT],
    len: usize,
    cursor: usize,
    dabs_last_frame: usize,
}

impl Default for PerfStats {
    fn default() -> Self {
        Self {
            frame_ms: [0.0; PERF_SAMPLE_COUNT],
            gpu_poll_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_dabs_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_autosave_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_composite_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_ui_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_render_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_present_ms: [0.0; PERF_SAMPLE_COUNT],
            phase_poll_ms: [0.0; PERF_SAMPLE_COUNT],
            len: 0,
            cursor: 0,
            dabs_last_frame: 0,
        }
    }
}

impl PerfStats {
    /// Enregistre une frame. Opération O(1), sans allocation.
    pub fn record_frame(&mut self, frame_ms: f32, gpu_poll_ms: f32, dabs: usize) {
        self.record_frame_with_phases(frame_ms, gpu_poll_ms, dabs, PerfPhases::default());
    }

    /// Enregistre une frame avec le détail des phases pour le HUD.
    pub fn record_frame_with_phases(
        &mut self,
        frame_ms: f32,
        gpu_poll_ms: f32,
        dabs: usize,
        phases: PerfPhases,
    ) {
        let index = self.cursor;
        self.frame_ms[index] = frame_ms;
        self.gpu_poll_ms[index] = gpu_poll_ms;
        self.phase_dabs_ms[index] = phases.dabs_ms;
        self.phase_autosave_ms[index] = phases.autosave_ms;
        self.phase_composite_ms[index] = phases.composite_ms;
        self.phase_ui_ms[index] = phases.ui_ms;
        self.phase_render_ms[index] = phases.render_ms;
        self.phase_present_ms[index] = phases.present_ms;
        self.phase_poll_ms[index] = phases.poll_ms;
        self.cursor = (index + 1) % PERF_SAMPLE_COUNT;
        self.len = self.len.saturating_add(1).min(PERF_SAMPLE_COUNT);
        self.dabs_last_frame = dabs;
    }

    pub fn sample_count(&self) -> usize {
        self.len
    }

    /// Temps de frame médian, en millisecondes.
    pub fn median_ms(&self) -> f32 {
        self.percentile(&self.frame_ms, 0.5)
    }

    /// 95e percentile du temps de frame, en millisecondes.
    pub fn p95_ms(&self) -> f32 {
        self.percentile(&self.frame_ms, 0.95)
    }

    /// 95e percentile du temps passé à soumettre les dabs.
    pub fn dabs_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_dabs_ms, 0.95)
    }

    /// 95e percentile du temps consacré à l'autosave.
    pub fn autosave_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_autosave_ms, 0.95)
    }

    /// 95e percentile du temps de composition des calques.
    pub fn composite_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_composite_ms, 0.95)
    }

    /// 95e percentile du temps passé dans l'interface egui.
    pub fn ui_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_ui_ms, 0.95)
    }

    /// 95e percentile de l'encodage du rendu GPU.
    pub fn render_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_render_ms, 0.95)
    }

    /// 95e percentile de la soumission et de la présentation.
    pub fn present_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_present_ms, 0.95)
    }

    /// 95e percentile du poll GPU non bloquant.
    pub fn poll_p95_ms(&self) -> f32 {
        self.percentile(&self.phase_poll_ms, 0.95)
    }

    /// Durée du dernier poll GPU non bloquant, en millisecondes.
    pub fn gpu_poll_ms(&self) -> f32 {
        if self.len == 0 {
            0.0
        } else {
            let index = (self.cursor + PERF_SAMPLE_COUNT - 1) % PERF_SAMPLE_COUNT;
            self.gpu_poll_ms[index]
        }
    }

    pub fn dabs_last_frame(&self) -> usize {
        self.dabs_last_frame
    }

    fn percentile(&self, samples: &[f32; PERF_SAMPLE_COUNT], fraction: f32) -> f32 {
        if self.len == 0 {
            return 0.0;
        }
        let mut scratch = [0.0f32; PERF_SAMPLE_COUNT];
        scratch[..self.len].copy_from_slice(&samples[..self.len]);
        scratch[..self.len].sort_by(|a, b| a.total_cmp(b));
        let index = (((self.len - 1) as f32) * fraction).round() as usize;
        scratch[index.min(self.len - 1)]
    }
}

pub struct DrawingApp {
    profile: ProfilePaths,
    pub canvas: Canvas,
    pub brush_settings: BrushSettings,
    pub interpolator: StrokeInterpolator,
    pub active_tool: ActiveTool,

    // Symétrie de tracé (pinceau, gomme, édition de masque et formes)
    pub symmetry_settings: SymmetrySettings,

    // Outils de forme géométrique : aperçu pendant le clic-glisser
    pub shape_settings: ShapeSettings,
    pub shape_start: Option<[f32; 2]>,
    pub shape_current: Option<[f32; 2]>,
    /// Points d'une polyligne en cours (outil Ligne). Entrée ou double-clic
    /// valide, Échap annule.
    pub polyline_points: Vec<[f32; 2]>,
    pub last_polyline_click: Option<(Instant, [f32; 2])>,
    pub input_modifiers: InputModifiers,

    // Raccourcis personnalisables et modale de réassignation
    pub shortcuts: ShortcutTable,
    pub shortcut_dialog: ShortcutDialogState,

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

    // Saisie textuelle de la couleur courante (HEX, RGB, HSV)
    pub color_hex_input: String,
    pub color_rgb_input: String,
    pub color_hsv_input: String,
    pub color_input_error: Option<String>,

    // Affichage des panneaux d'interface (mode plein écran basculé par Tab)
    pub ui_visible: bool,

    // Disposition ancrable des panneaux (persistée sur disque)
    pub ui_layout: DockLayout,
    /// Derniers rectangles connus des fenêtres, pour calculer les index de dépôt.
    panel_rects: HashMap<PanelId, egui::Rect>,
    /// Session de glisser et événements du système de fenêtres ancrables.
    dock_renderer: DockRenderer,

    // Edition en place du nom du calque actif (double-clic dans le panneau)
    pub renaming_layer: Option<(usize, String)>,

    // Presse-papiers interne pour copier/couper/coller une selection.
    pub clipboard: Option<Clipboard>,

    // Maintien de la touche Alt pour la loupe pipette en temps réel
    pub is_alt_pressed: bool,
    pub tool_before_alt: Option<ActiveTool>,

    // Volet flottant de réglages rapides, basculé par un clic droit
    pub brush_popup_open: bool,
    pub brush_popup_anchor: Option<egui::Pos2>,
    pub brush_popup_rect: Option<egui::Rect>,
    pub canvas_content_rect: Option<egui::Rect>,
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
    pub selection_mode: crate::drawing::selection::SelectionMode,
    pub lasso_points: Vec<[f32; 2]>,
    pub rect_select_start: Option<[f32; 2]>,
    pub rect_select_current: Option<[f32; 2]>,
    pub active_gizmo_handle: crate::engine::transform::GizmoHandle,
    pub gizmo_drag_start_canvas: [f32; 2],
    pub gizmo_initial_center: [f32; 2],
    pub gizmo_initial_size: [f32; 2],
    pub gizmo_initial_angle: f32,

    // Dialogue modal de taille de toile (R5)
    pub canvas_dialog: CanvasSizeDialogState,

    // Gestionnaire de projets récents et écran d'accueil (R6)
    pub recent_store: crate::storage::recent_projects::RecentProjectsStore,
    pub show_welcome_screen: bool,

    // Règles, grille de pixels et aides a la symetrie (Affichage / View)
    pub show_rulers: bool,
    pub show_pixel_grid: bool,
    pub show_symmetry_guides: bool,
    pub grid_snap_enabled: bool,
    pub grid_snap_size: u32,

    // Textures procédurales mises en cache (logo + atlas d'icônes)
    pub logo_texture: Option<egui::TextureHandle>,
    pub icon_texture: Option<egui::TextureHandle>,
    thumbnails: ThumbnailCache,

    // HUD et métriques de rendu
    pub hud_visible: bool,
    pub perf: PerfStats,

    // Paramètres de l'outil pot de peinture (Flood Fill)
    pub flood_fill_settings: crate::drawing::flood_fill::FloodFillSettings,

    // Thème visuel personnalisé initialisé
    pub visuals_configured: bool,
    // Animation du Dock d'outils inférieur et popover de performance
    pub tool_dock_anim: tool_dock::DockAnimation,
    pub perf_popover_open: bool,

    // Navigateur de fichiers intégré et protections du document
    pub file_dialog: FileDialogState,
    pub dirty_confirm_open: bool,
    pub pending_action: Option<PendingAction>,
    pub pending_path: Option<std::path::PathBuf>,
    pub save_follow_up: Option<PendingAction>,
    pub quit_confirmed: bool,
    pub current_project_path: Option<std::path::PathBuf>,
    saved_state: Option<DocumentState>,
    draft_autosave_path: std::path::PathBuf,

    // Autosave incrémental : une couche par frame, écriture atomique à la fin.
    pub autosave_interval: std::time::Duration,
    pub last_autosave: Instant,
    pub autosaved_fingerprint: Option<AutosaveFingerprint>,
    pub autosave_session: Option<AutosaveSession>,
    autosave_write: Option<autosave::AutosaveWrite>,
    pub autosave_error: Option<String>,
    pub recovery_candidate: Option<AutosaveCandidate>,
    recovery_error: Option<String>,
}

impl DrawingApp {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) -> Self {
        Self::with_profile(device, queue, width, height, ProfilePaths::default())
    }

    /// Construit une application dont les fichiers de profil sont isolés dans ce dossier.
    pub fn new_with_profile(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        directory: &std::path::Path,
    ) -> Self {
        Self::with_profile(
            device,
            queue,
            width,
            height,
            ProfilePaths::in_directory(directory),
        )
    }

    fn with_profile(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        profile: ProfilePaths,
    ) -> Self {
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
        let color_hex_input = format_hex_color([
            brush_settings.color[0],
            brush_settings.color[1],
            brush_settings.color[2],
        ]);
        let color_rgb_input = format!(
            "{}, {}, {}",
            (brush_settings.color[0] * 255.0).round() as u8,
            (brush_settings.color[1] * 255.0).round() as u8,
            (brush_settings.color[2] * 255.0).round() as u8
        );
        let color_hsv_input = format!(
            "{:.0}, {:.2}, {:.2}",
            current_hsv[0], current_hsv[1], current_hsv[2]
        );

        let mut ui_layout = DockLayout::load_from_path(&profile.layout);
        if ui_layout.bottom_height <= 0.0
            && ui_layout
                .panels_in_zone(DockZone::Bottom)
                .iter()
                .any(|id| ui_layout.panel(*id).is_some_and(|panel| panel.open))
        {
            ui_layout.bottom_height = MIN_BOTTOM_HEIGHT;
        }

        let recent_store =
            crate::storage::recent_projects::RecentProjectsStore::new_with_path(&profile.recents);
        let recovery_candidate = crate::storage::autosave::find_recoverable_with_default(
            &recent_store.projects,
            &profile.autosave,
        )
        .map(|info| AutosaveCandidate {
            autosave_path: info.path,
            project_path: info.project_path,
        });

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
            symmetry_settings: SymmetrySettings::default(),
            shape_settings: ShapeSettings::default(),
            shape_start: None,
            shape_current: None,
            polyline_points: Vec::new(),
            last_polyline_click: None,
            input_modifiers: InputModifiers::default(),
            shortcuts: profile
                .shortcuts
                .as_deref()
                .map(ShortcutTable::load_from_path)
                .unwrap_or_default(),
            draft_autosave_path: crate::storage::autosave::new_draft_path(&profile.autosave),
            profile,
            shortcut_dialog: ShortcutDialogState::default(),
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
            color_hex_input,
            color_rgb_input,
            color_hsv_input,
            color_input_error: None,
            ui_visible: true,
            ui_layout,
            panel_rects: HashMap::new(),
            dock_renderer: DockRenderer::default(),
            renaming_layer: None,
            clipboard: None,
            is_alt_pressed: false,
            tool_before_alt: None,
            brush_popup_open: false,
            brush_popup_anchor: None,
            brush_popup_rect: None,
            canvas_content_rect: None,
            cursor_screen_pos: [0.0, 0.0],
            physical_screen_size: [1920.0, 1080.0],
            loupe_data: None,
            last_loupe_canvas_coord: None,
            loupe_result_rx: None,
            loupe_pending_coord: None,
            current_tilt: [0.0, 0.0],
            status_message: None,
            slider_initial_opacity: None,
            selection_mode: crate::drawing::selection::SelectionMode::Replace,
            lasso_points: Vec::new(),
            rect_select_start: None,
            rect_select_current: None,
            active_gizmo_handle: crate::engine::transform::GizmoHandle::None,
            gizmo_drag_start_canvas: [0.0, 0.0],
            gizmo_initial_center: [0.0, 0.0],
            gizmo_initial_size: [0.0, 0.0],
            gizmo_initial_angle: 0.0,
            canvas_dialog: CanvasSizeDialogState::default(),
            recent_store,
            show_welcome_screen: true,
            show_rulers: true,
            show_pixel_grid: true,
            show_symmetry_guides: true,
            grid_snap_enabled: false,
            grid_snap_size: 8,
            logo_texture: None,
            icon_texture: None,
            thumbnails: ThumbnailCache::default(),
            hud_visible: true,
            perf: PerfStats::default(),
            flood_fill_settings: crate::drawing::flood_fill::FloodFillSettings::default(),
            visuals_configured: false,
            tool_dock_anim: tool_dock::DockAnimation::default(),
            perf_popover_open: false,
            file_dialog: FileDialogState::default(),
            dirty_confirm_open: false,
            pending_action: None,
            pending_path: None,
            save_follow_up: None,
            quit_confirmed: false,
            current_project_path: None,
            saved_state: Some(document_state),
            autosave_interval: std::time::Duration::from_secs(2),
            last_autosave: Instant::now(),
            autosaved_fingerprint: None,
            autosave_session: None,
            autosave_write: None,
            autosave_error: None,
            recovery_candidate,
            recovery_error: None,
        }
    }

    /// Saute directement à un état de l'historique (annulations ou rétablissements).
    pub fn jump_history(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: usize,
    ) -> bool {
        let ok = self.canvas.jump_to_history_state(device, queue, target);
        self.status_message = Some((
            if ok {
                format!("Historique : état {target}")
            } else {
                "Saut d'historique interrompu".to_string()
            },
            Instant::now(),
        ));
        ok
    }

    /// Vrai lorsqu'une modale ou un champ de saisie interdit les raccourcis.
    pub fn are_shortcuts_blocked(&self, ctx: &egui::Context) -> bool {
        self.has_modal_dialog() || ctx.egui_wants_keyboard_input()
    }

    pub fn has_modal_dialog(&self) -> bool {
        self.canvas_dialog.is_open
            || self.show_welcome_screen
            || self.dirty_confirm_open
            || self.file_dialog.open
            || self.shortcut_dialog.open
            || self.recovery_candidate.is_some()
    }

    /// Émet des dabs en appliquant immédiatement la symétrie courante.
    fn emit_dabs(&mut self, dabs: Vec<DabInstance>) {
        if self.symmetry_settings.mode == SymmetryMode::None {
            // Chemin chaud : évite une copie de tous les dabs à chaque événement
            // de souris quand aucune symétrie n'est active.
            self.pending_dabs.extend(dabs);
            self.pending_dabs.truncate(PENDING_DABS_CAP);
            return;
        }
        let expanded = expand_symmetry(
            &dabs,
            self.symmetry_settings.mode,
            self.canvas.width,
            self.canvas.height,
        );
        self.pending_dabs.extend(expanded);
        self.pending_dabs.truncate(PENDING_DABS_CAP);
    }

    /// Fait défiler les modes de symétrie et affiche le mode courant.
    fn cycle_symmetry(&mut self) {
        let mode = self.symmetry_settings.cycle();
        self.status_message = Some((format!("Symétrie : {}", mode.name()), Instant::now()));
    }

    fn active_shape_kind(&self) -> Option<ShapeKind> {
        match self.active_tool {
            ActiveTool::Line => Some(ShapeKind::Line),
            ActiveTool::Rectangle => Some(ShapeKind::Rectangle),
            ActiveTool::Ellipse => Some(ShapeKind::Ellipse),
            _ => None,
        }
    }

    fn clear_polyline(&mut self) {
        self.polyline_points.clear();
        self.shape_start = None;
        self.shape_current = None;
        self.last_polyline_click = None;
    }

    /// Convertit l'aperçu de forme en masque 8 bits puis en dabs soumis au
    /// pipeline existant (dirty-rect, fusion, sélection, masque, écrêtage).
    pub fn commit_shape(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) {
        let Some(kind) = self.active_shape_kind() else {
            self.clear_polyline();
            return;
        };
        let is_polyline = kind == ShapeKind::Line && self.polyline_points.len() >= 2;
        let segment_note = if is_polyline {
            format!(" ({} segments)", self.polyline_points.len() - 1)
        } else {
            String::new()
        };

        let mode = self.symmetry_settings.mode;
        let masks: Vec<ShapeMask> = if is_polyline {
            rasterize_polyline_symmetry(
                &self.polyline_points,
                self.canvas.width,
                self.canvas.height,
                self.shape_settings,
                mode,
            )
        } else {
            let (Some(start), Some(end)) = (self.shape_start, self.shape_current) else {
                self.clear_polyline();
                return;
            };
            let (start, end) = constrain_shape_endpoints(start, end, self.input_modifiers.shape());
            rasterize_shape_symmetry(
                kind,
                start,
                end,
                self.canvas.width,
                self.canvas.height,
                self.shape_settings,
                mode,
            )
        };
        self.clear_polyline();
        let color = [
            self.brush_settings.color[0],
            self.brush_settings.color[1],
            self.brush_settings.color[2],
            self.brush_settings.opacity,
        ];
        // Le premier masque est la forme d'origine : il sert de référence pour
        // décider si un message de symétrie doit accompagner le tracé.
        let single_len = masks
            .first()
            .map_or(0, |mask| dabs_from_mask(mask, color).len());
        let mut dabs = Vec::new();
        for mask in &masks {
            dabs.extend(dabs_from_mask(mask, color));
        }
        self.pending_erase = false;

        if dabs.is_empty() {
            self.canvas.clear_stroke_texture(queue, device);
            return;
        }
        self.canvas.draw_shape_dabs(queue, device, &dabs);
        self.canvas.commit_stroke(queue, device);
        Self::record_color_usage(&mut self.dynamic_palette, [color[0], color[1], color[2]]);
        self.status_message = Some((
            format!(
                "{}{} tracé(e){}",
                kind.name(),
                segment_note,
                if dabs.len() > single_len {
                    " (symétrie)"
                } else {
                    ""
                }
            ),
            Instant::now(),
        ));
    }

    /// Peint une icône de l'atlas dans un rectangle donné, avec la teinte voulue.
    pub fn draw_icon(&self, ui: &egui::Ui, icon: Icon, rect: egui::Rect, color: egui::Color32) {
        if let Some(atlas) = &self.icon_texture {
            egui::Image::new(atlas)
                .uv(icon.uv())
                .fit_to_exact_size(rect.size())
                .tint(color)
                .paint_at(ui, rect);
        }
    }

    /// Sauvegarde la disposition, en ignorant silencieusement un disque
    /// inaccessible (l'interface reste utilisable dans ce cas).
    fn save_shortcuts(&self) -> Result<(), String> {
        let path = self
            .profile
            .shortcuts
            .as_deref()
            .ok_or_else(|| "répertoire utilisateur introuvable".to_string())?;
        self.shortcuts.save_to_path(path)
    }

    pub fn cancel_dock_drag(&mut self) {
        self.dock_renderer = DockRenderer::default();
    }

    fn save_layout(&mut self) {
        if let Err(error) = self.ui_layout.save_to_path(&self.profile.layout) {
            crate::error_log::log("ERREUR", &format!("Disposition : {error}"));
        }
    }

    /// Poids relatif d'un panneau dans sa zone (hauteur ou largeur).
    fn panel_weight(id: PanelId) -> f32 {
        match id {
            PanelId::Color => 0.56,
            PanelId::Settings => 0.44,
            PanelId::Layers | PanelId::Brush => 1.0,
        }
    }

    /// Rectangles des panneaux ancrés dans leurs zones respectives.
    fn docked_panel_rects(&self, zones: [egui::Rect; 3]) -> HashMap<PanelId, egui::Rect> {
        const MARGIN: f32 = 8.0;
        const GAP: f32 = 8.0;
        let mut result = HashMap::new();
        for zone in [DockZone::Left, DockZone::Right, DockZone::Bottom] {
            let base = match zone {
                DockZone::Left => zones[0],
                DockZone::Right => zones[1],
                DockZone::Bottom => zones[2],
                DockZone::Floating => continue,
            };
            let ids: Vec<PanelId> = self
                .ui_layout
                .panels_in_zone(zone)
                .into_iter()
                .filter(|id| self.ui_layout.panel(*id).is_some_and(|p| p.open))
                .collect();
            if ids.is_empty() || !base.is_positive() {
                continue;
            }
            let vertical = zone != DockZone::Bottom;
            let available = if vertical {
                base.height() - 2.0 * MARGIN - GAP * (ids.len() - 1) as f32
            } else {
                base.width() - 2.0 * MARGIN - GAP * (ids.len() - 1) as f32
            };
            let total_weight: f32 = ids.iter().map(|id| Self::panel_weight(*id)).sum();
            if available <= 0.0 || total_weight <= 0.0 {
                continue;
            }
            let mut cursor = if vertical {
                base.top() + MARGIN
            } else {
                base.left() + MARGIN
            };
            for id in ids {
                let extent = available * Self::panel_weight(id) / total_weight;
                let rect = if vertical {
                    egui::Rect::from_min_max(
                        egui::pos2(base.left() + MARGIN, cursor),
                        egui::pos2(base.right() - MARGIN, cursor + extent),
                    )
                } else {
                    egui::Rect::from_min_max(
                        egui::pos2(cursor, base.top() + MARGIN),
                        egui::pos2(cursor + extent, base.bottom() - MARGIN),
                    )
                };
                if rect.is_positive() {
                    result.insert(id, rect);
                }
                cursor += extent + GAP;
            }
        }
        result
    }

    /// Index d'insertion dans une zone à partir de la position du pointeur.
    fn drop_index(&self, zone: DockZone, pos: egui::Pos2) -> Option<usize> {
        let ids = self.ui_layout.panels_in_zone(zone);
        let mut index = 0;
        for id in ids {
            let Some(rect) = self.panel_rects.get(&id) else {
                continue;
            };
            let is_before = if zone == DockZone::Bottom {
                pos.x < rect.center().x
            } else {
                pos.y < rect.center().y
            };
            if is_before {
                break;
            }
            index += 1;
        }
        Some(index)
    }

    /// Applique au modèle les événements produits par le rendu des panneaux.
    /// Le rectangle de chaque panneau reste piloté par `DockLayout`.
    fn apply_dock_events(
        &mut self,
        events: Vec<DockEvent>,
        screen: egui::Rect,
        nav_height: f32,
        tool_dock_width: f32,
    ) {
        if events.is_empty() {
            return;
        }
        let mut changed = false;
        for event in events {
            match event {
                DockEvent::Dropped {
                    id,
                    pointer,
                    panel_pos,
                    size,
                } => {
                    let zone =
                        self.ui_layout
                            .drop_zone(pointer, screen, nav_height, tool_dock_width);
                    let index = if zone == DockZone::Floating {
                        None
                    } else {
                        self.drop_index(zone, pointer)
                    };
                    if zone == DockZone::Bottom && self.ui_layout.bottom_height <= 0.0 {
                        self.ui_layout.bottom_height = MIN_BOTTOM_HEIGHT;
                    }
                    self.ui_layout.move_or_swap(id, zone, index);
                    if zone == DockZone::Floating
                        && let Some(panel) = self.ui_layout.panel_mut(id)
                    {
                        panel.floating_pos = Some([panel_pos.x, panel_pos.y]);
                        panel.floating_size = Some([size.x, size.y]);
                    }
                    changed = true;
                }
                DockEvent::FloatingResized { id, size, commit } => {
                    if let Some(panel) = self.ui_layout.panel_mut(id) {
                        let values = [size.x, size.y];
                        if panel.floating_size != Some(values) {
                            panel.floating_size = Some(values);
                            changed |= commit;
                        }
                    }
                    if commit {
                        changed = true;
                    }
                }
                DockEvent::OpenChanged { id, open } => {
                    if let Some(panel) = self.ui_layout.panel_mut(id)
                        && panel.open != open
                    {
                        panel.open = open;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.save_layout();
        }
    }

    /// Regroupe toutes les actions poussées par `op` en une seule entrée
    /// d'historique, sans laisser les actions individuelles dans la pile.
    fn with_batched_undo<F>(&mut self, op: F)
    where
        F: FnOnce(&mut Self),
    {
        let before = self.canvas.undo_stack.len();
        op(self);
        if self.canvas.undo_stack.len() > before {
            let actions: Vec<_> = self.canvas.undo_stack.drain(before..).collect();
            self.canvas.push_batch(actions);
        }
    }

    /// Efface tous les calques sélectionnés en une seule étape d'annulation.
    pub fn clear_selected_layers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let indices = self.canvas.selected_layer_indices();
        self.with_batched_undo(|app| {
            for idx in indices {
                app.canvas.clear_layer_with_undo(device, queue, idx);
            }
        });
    }

    /// Supprime les calques sélectionnés (hors fond) en une seule étape.
    fn remove_selected_layers(&mut self) {
        let mut indices: Vec<usize> = self
            .canvas
            .selected_layer_indices()
            .into_iter()
            .filter(|idx| *idx > 0)
            .collect();
        indices.sort_unstable_by(|a, b| b.cmp(a));
        while indices.len() >= self.canvas.layers.len() {
            indices.pop();
        }
        self.with_batched_undo(|app| {
            for idx in indices {
                if let Some(saved) = app.canvas.delete_layer_saved(idx) {
                    app.canvas
                        .push_undo_action(crate::engine::UndoAction::LayerRemoved {
                            layer_idx: idx,
                            saved_layer: saved,
                        });
                }
            }
        });
        self.canvas.reconcile_layer_selection();
    }

    /// Monte ou descend tous les calques sélectionnés en une seule étape.
    pub fn move_selected_layers(&mut self, up: bool) {
        let mut indices = self.canvas.selected_layer_indices();
        if up {
            indices.sort_unstable_by(|a, b| b.cmp(a));
        } else {
            indices.sort_unstable();
        }
        self.with_batched_undo(|app| {
            for idx in indices {
                let moved = if up {
                    app.canvas.move_layer_up(idx)
                } else {
                    app.canvas.move_layer_down(idx)
                };
                if moved {
                    app.canvas
                        .push_undo_action(crate::engine::UndoAction::LayerOrderChanged {
                            from_idx: idx,
                            to_idx: if up { idx + 1 } else { idx - 1 },
                        });
                }
            }
        });
    }

    /// Bascule l'écrêtage pour tous les calques sélectionnés.
    fn toggle_clipping_for_selected(&mut self, queue: &wgpu::Queue, idx: usize) {
        let enabled = !self
            .canvas
            .layers
            .get(idx)
            .is_some_and(|layer| layer.clipping);
        let indices = self.canvas.selected_layer_indices();
        self.with_batched_undo(|app| {
            for idx in indices {
                if let Some(layer) = app.canvas.layers.get(idx)
                    && layer.clipping != enabled
                {
                    let old_clipping = layer.clipping;
                    app.canvas.set_layer_clipping(queue, idx, enabled);
                    app.canvas
                        .push_undo_action(crate::engine::UndoAction::LayerClippingChanged {
                            layer_idx: idx,
                            old_clipping,
                            new_clipping: enabled,
                        });
                }
            }
        });
    }

    /// Verrouille ou déverrouille l'alpha de tous les calques sélectionnés.
    fn set_alpha_lock_for_selected(&mut self, locked: bool) {
        let indices = self.canvas.selected_layer_indices();
        self.with_batched_undo(|app| {
            for idx in indices {
                app.canvas.set_layer_alpha_lock(idx, locked);
            }
        });
    }

    fn add_new_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let count = self.canvas.layers.len();
        let new_idx = self
            .canvas
            .add_layer(device, queue, format!("Calque {}", count));
        self.canvas
            .push_undo_action(crate::engine::UndoAction::LayerAdded { layer_idx: new_idx });
    }

    fn duplicate_active_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let active = self.canvas.active_layer;
        if let Some(new_idx) = self.canvas.duplicate_layer(device, queue, active) {
            self.canvas
                .push_undo_action(crate::engine::UndoAction::LayerAdded { layer_idx: new_idx });
        }
    }

    fn merge_active_layer_down(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let idx = self.canvas.active_layer;
        if let Some(reason) = self.canvas.merge_down_block_reason(idx) {
            self.status_message = Some((format!("Fusion refusée. {reason}"), Instant::now()));
            return;
        }
        if self.canvas.merge_layer_down(device, queue, idx) {
            self.status_message = Some((
                format!("Calque {} fusionne vers le bas.", idx + 1),
                Instant::now(),
            ));
        }
    }

    fn flatten_layers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.canvas.flatten_layers(device, queue) {
            self.status_message = Some((
                "Calques aplatis (une seule etape d'annulation).".to_string(),
                Instant::now(),
            ));
        }
    }

    fn rename_layer(&mut self, idx: usize, new_name: String) {
        let Some(layer) = self.canvas.layers.get(idx) else {
            return;
        };
        let old_name = layer.name.clone();
        let trimmed = new_name.trim().to_string();
        if trimmed.is_empty() || trimmed == old_name {
            return;
        }
        self.canvas.layers[idx].name = trimmed.clone();
        self.canvas
            .push_undo_action(crate::engine::UndoAction::LayerRenamed {
                layer_idx: idx,
                old_name,
                new_name: trimmed,
            });
    }

    /// Copie la selection du calque actif dans le presse-papiers interne.
    fn copy_selection(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        match self.canvas.copy_selection(device, queue) {
            Some(data) => {
                self.status_message = Some((
                    format!("Copie : {} x {} px", data.width, data.height),
                    Instant::now(),
                ));
                self.clipboard = Some(data);
            }
            None => {
                self.status_message =
                    Some(("Aucune selection a copier".to_string(), Instant::now()));
            }
        }
    }

    /// Copie puis efface la selection (l'effacement reste annulable).
    fn cut_selection(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(data) = self.canvas.copy_selection(device, queue) else {
            self.status_message = Some(("Aucune selection a couper".to_string(), Instant::now()));
            return;
        };
        if self.canvas.delete_selected_pixels(queue, device) {
            self.clipboard = Some(data);
            self.status_message = Some(("Selection coupee".to_string(), Instant::now()));
        }
    }

    /// Colle le presse-papiers au centre de la selection courante, ou au centre
    /// de la toile en l'absence de selection. Le college cree un calque annulable.
    fn paste_selection(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(data) = self.clipboard.clone() else {
            self.status_message = Some(("Presse-papiers vide".to_string(), Instant::now()));
            return;
        };
        let center = crate::drawing::selection::compute_selection_bounds(
            &self.canvas.selection_cpu_mask,
            self.canvas.width,
            self.canvas.height,
        )
        .map_or_else(
            || [self.canvas.width as i32 / 2, self.canvas.height as i32 / 2],
            |bounds| {
                [
                    bounds[0] as i32 + bounds[2] as i32 / 2,
                    bounds[1] as i32 + bounds[3] as i32 / 2,
                ]
            },
        );
        let origin = [
            center[0] - data.width as i32 / 2,
            center[1] - data.height as i32 / 2,
        ];
        if self
            .canvas
            .paste_clipboard(device, queue, &data, origin)
            .is_some()
        {
            self.status_message = Some(("Selection collee".to_string(), Instant::now()));
        }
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
        let result = self
            .canvas
            .read_composite_rgba(device, queue)
            .and_then(|pixels| {
                crate::storage::png::save_rgba(path, self.canvas.width, self.canvas.height, &pixels)
            });
        match result {
            Ok(filename) => {
                self.status_message = Some((
                    format!("Image enregistrée avec succès : {}", filename),
                    Instant::now(),
                ));
            }
            Err(e) => {
                crate::error_log::log_error("Export PNG", &e);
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
        self.reset_document_session(None, true);
        self.pan = [0.0, 0.0];
        self.zoom = 0.65;
        self.show_welcome_screen = false;
        self.status_message = Some((
            format!("Nouveau projet créé ({} x {} px)", width, height),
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
            format!("Toile redimensionnée à {} x {} px", width, height),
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

    /// Applique l'aimantation a la grille aux outils de tracé et de selection.
    /// La navigation, la loupe et l'echantillonnage restent en precision libre.
    fn snapped_canvas_pos(&self, point: [f32; 2]) -> [f32; 2] {
        if self.grid_snap_enabled {
            snap_to_grid(point, self.grid_snap_size)
        } else {
            point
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
        let draw_pos = self.snapped_canvas_pos(canvas_pos);

        // Outil Ligne : chaque press ajoute un sommet ; double-clic pour finir.
        if self.active_tool == ActiveTool::Line {
            let now = Instant::now();
            let is_double_click = self.last_polyline_click.is_some_and(|(when, last)| {
                now.saturating_duration_since(when).as_millis() < 350
                    && (last[0] - draw_pos[0]).powi(2) + (last[1] - draw_pos[1]).powi(2) < 64.0
            });
            if is_double_click {
                self.commit_shape(queue, device);
            } else {
                self.polyline_points.push(draw_pos);
                self.shape_start = self.polyline_points.first().copied();
                self.shape_current = Some(draw_pos);
                self.last_polyline_click = Some((now, draw_pos));
            }
            self.is_drawing = false;
            return;
        }

        // Rectangle / Ellipse : clic-glisser avec aperçu, validation au relâchement.
        if self.active_shape_kind().is_some() {
            self.shape_start = Some(draw_pos);
            self.shape_current = Some(draw_pos);
            self.is_drawing = false;
            return;
        }

        // Outil Pipette : prélèvement immédiat de la couleur sous le pointeur
        if self.active_tool == ActiveTool::Pipette {
            if let Some(col) =
                self.canvas
                    .sample_composite_pixel(device, queue, canvas_pos[0], canvas_pos[1])
            {
                self.set_brush_color(col, true);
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
            // L'opacité du pot est appliquée une seule fois, dans
            // `execute_flood_fill` ; la multiplier ici aussi rendait le
            // remplissage quasiment invisible aux faibles opacités.
            let fill_color = [
                self.brush_settings.color[0],
                self.brush_settings.color[1],
                self.brush_settings.color[2],
                self.brush_settings.color[3],
            ];
            let filled = self.canvas.flood_fill(
                device,
                queue,
                draw_pos[0],
                draw_pos[1],
                fill_color,
                &self.flood_fill_settings,
            );
            if filled {
                Self::record_color_usage(
                    &mut self.dynamic_palette,
                    [fill_color[0], fill_color[1], fill_color[2]],
                );
                self.status_message = Some(("Remplissage appliqué".to_string(), Instant::now()));
            }
            return;
        }

        // Outil Rectangle de sélection
        if self.active_tool == ActiveTool::RectSelection {
            self.rect_select_start = Some(draw_pos);
            self.rect_select_current = Some(draw_pos);
            return;
        }

        // Outil Lasso de sélection
        if self.active_tool == ActiveTool::LassoSelection {
            self.lasso_points.clear();
            self.lasso_points.push(draw_pos);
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
                if handle != crate::engine::transform::GizmoHandle::None {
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
        self.last_canvas_pos = Some(draw_pos);

        let pt = StrokePoint {
            x: draw_pos[0],
            y: draw_pos[1],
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
            self.emit_dabs(dabs);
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
        let draw_pos = self.snapped_canvas_pos(canvas_pos);

        if self.active_tool == ActiveTool::RectSelection {
            if self.rect_select_start.is_some() {
                self.rect_select_current = Some(draw_pos);
            }
            return;
        }

        if self.active_tool == ActiveTool::LassoSelection {
            if !self.lasso_points.is_empty()
                && let Some(last) = self.lasso_points.last()
            {
                let dx = draw_pos[0] - last[0];
                let dy = draw_pos[1] - last[1];
                let min_canvas_dist = 2.5 / self.zoom.max(0.01);
                if dx * dx + dy * dy >= min_canvas_dist * min_canvas_dist {
                    self.lasso_points.push(draw_pos);
                }
            }
            return;
        }

        if self.active_tool == ActiveTool::Transform && self.canvas.transform_session.is_active {
            if self.active_gizmo_handle != crate::engine::transform::GizmoHandle::None {
                let delta = [
                    canvas_pos[0] - self.gizmo_drag_start_canvas[0],
                    canvas_pos[1] - self.gizmo_drag_start_canvas[1],
                ];

                match self.active_gizmo_handle {
                    crate::engine::transform::GizmoHandle::Translate => {
                        self.canvas.transform_session.center = [
                            self.gizmo_initial_center[0] + delta[0],
                            self.gizmo_initial_center[1] + delta[1],
                        ];
                        self.canvas.needs_composite = true;
                    }
                    crate::engine::transform::GizmoHandle::Rotate => {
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

        if self.active_shape_kind().is_some() {
            if self.shape_start.is_some() {
                self.shape_current = Some(draw_pos);
            }
            return;
        }

        if self.is_drawing {
            let eff_pressure = if pressure > 0.0 { pressure } else { 1.0 };
            self.last_pressure = eff_pressure;
            self.last_canvas_pos = Some(draw_pos);

            let pt = StrokePoint {
                x: draw_pos[0],
                y: draw_pos[1],
                pressure: eff_pressure,
                tilt: self.current_tilt,
            };

            self.pending_erase = self.active_tool == ActiveTool::Eraser;
            let dabs = if self.pending_erase {
                // Seule la gomme a besoin d'une copie modifiée ; le pinceau
                // emprunte les réglages directement sur le chemin chaud.
                let mut settings = self.brush_settings.clone();
                settings.mode = BrushMode::Erase;
                settings.opacity = 1.0;
                settings.pressure_opacity = false;
                self.interpolator.push_point(pt, &settings)
            } else {
                self.interpolator.push_point(pt, &self.brush_settings)
            };
            if !dabs.is_empty() {
                self.emit_dabs(dabs);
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
            self.active_gizmo_handle = crate::engine::transform::GizmoHandle::None;
            return;
        }

        if self.active_tool == ActiveTool::Line {
            // Un glisser ajoute le point final du premier segment, puis on
            // reste en mode polyligne jusqu'à Entrée ou double-clic.
            if let Some(current) = self.shape_current {
                let last = self.polyline_points.last().copied().unwrap_or(current);
                if (last[0] - current[0]).powi(2) + (last[1] - current[1]).powi(2) > 9.0 {
                    self.polyline_points.push(current);
                    self.last_polyline_click = Some((Instant::now(), current));
                }
            }
            return;
        }

        if self.shape_start.is_some() {
            self.commit_shape(queue, device);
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
                Self::record_color_usage(&mut self.dynamic_palette, col);
            }
        }
        self.is_panning = false;
    }

    /// Ajuste le zoom pour que tout le canevas tienne dans la fenetre.
    pub fn fit_view_to_window(&mut self, ctx: &egui::Context) {
        let rect = ctx.input(|input| input.raw.screen_rect).unwrap_or_else(|| {
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0))
        });
        let available_width = (rect.width() - 320.0).max(64.0);
        let available_height = (rect.height() - 140.0).max(64.0);
        self.zoom = (available_width / self.canvas.width as f32)
            .min(available_height / self.canvas.height as f32)
            .clamp(0.05, 4.0);
        self.pan = [0.0, 0.0];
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

    /// Aperçu d'une couleur issue de la roue : la couleur courante change,
    /// mais le nuancier dynamique n'est pas touché. Seul un usage effectif
    /// (tracé, forme, remplissage, validation explicite) l'enregistre.
    pub fn preview_color_from_hsv(&mut self) {
        let rgb = hsv_to_rgb(
            self.current_hsv[0],
            self.current_hsv[1],
            self.current_hsv[2],
        );
        self.set_brush_color(rgb, false);
    }

    /// Enregistre une couleur dans le nuancier seulement quand elle est
    /// réellement utilisée. Point central pour éviter que la navigation dans
    /// la roue chromatique ne pollue les couleurs récentes.
    fn record_color_usage(palette: &mut DynamicPalette, rgb: [f32; 3]) {
        palette.insert(rgb);
    }

    /// Met à jour l'état des modificateurs reçus de winit.
    pub fn set_modifiers(&mut self, modifiers: InputModifiers) {
        self.input_modifiers = modifiers;
    }

    /// Ouvre le volet flottant Taille/Type de pinceau et annule tout
    /// échantillonnage de loupe démarré par le simple maintien d'Alt.
    pub fn open_brush_popup(&mut self) {
        self.brush_popup_open = true;
        self.loupe_data = None;
        self.loupe_pending_coord = None;
        self.loupe_result_rx = None;
        self.last_loupe_canvas_coord = None;
    }

    /// Ouvre le volet en figeant son ancrage au point du clic droit.
    /// Les coordonnees physiques sont converties en points egui une seule fois.
    pub fn open_brush_popup_at(&mut self, physical_pos: [f32; 2], ppp: f32) {
        self.brush_popup_anchor = Some(egui::pos2(physical_pos[0] / ppp, physical_pos[1] / ppp));
        self.brush_popup_rect = None;
        self.open_brush_popup();
    }

    pub fn close_brush_popup(&mut self) {
        self.brush_popup_open = false;
        self.brush_popup_anchor = None;
        self.brush_popup_rect = None;
    }

    /// Bascule le volet rapide au clic droit, indépendamment d'Alt.
    pub fn toggle_brush_popup_at(&mut self, physical_pos: [f32; 2], ppp: f32) {
        if self.brush_popup_open {
            self.close_brush_popup();
        } else {
            self.open_brush_popup_at(physical_pos, ppp);
        }
    }

    /// Vrai quand le point physique tombe dans le volet affiche a la frame
    /// precedente. Sert a laisser egui traiter les clics sur le volet tout en
    /// fermant le popup sur un clic exterieur.
    pub fn is_brush_popup_hit(&self, physical_pos: [f32; 2], ppp: f32) -> bool {
        let Some(rect) = self.brush_popup_rect else {
            return false;
        };
        rect.contains(egui::pos2(physical_pos[0] / ppp, physical_pos[1] / ppp))
    }

    /// Vrai quand le point physique est dans le rectangle du canevas calcule
    /// a la frame precedente.
    pub fn is_pointer_over_canvas(&self, physical_pos: [f32; 2], ppp: f32) -> bool {
        let Some(rect) = self.canvas_content_rect else {
            return false;
        };
        rect.contains(egui::pos2(physical_pos[0] / ppp, physical_pos[1] / ppp))
    }

    /// Finalise au plus une lecture de vignette par frame et en demarre une
    /// nouvelle apres un court delai, sans jamais attendre le GPU.
    fn poll_layer_thumbnails(
        &mut self,
        ctx: &egui::Context,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let status = self
            .thumbnails
            .pending
            .as_mut()
            .map(|pending| pending.read.poll(device));
        match status {
            Some(LayerReadStatus::Ready(layer)) => {
                let pending = self.thumbnails.pending.take().expect("lecture en cours");
                let image = downsample_thumbnail(
                    &layer.pixels,
                    pending.width as usize,
                    pending.height as usize,
                    THUMBNAIL_SIZE,
                );
                let texture = ctx.load_texture(
                    format!("layer_thumb_{}", pending.layer_id),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                self.thumbnails.textures.insert(pending.layer_id, texture);
            }
            Some(LayerReadStatus::Failed(_)) => {
                self.thumbnails.pending = None;
            }
            Some(LayerReadStatus::Pending) | None => {}
        }

        if self.thumbnails.pending.is_some() {
            return;
        }
        if self
            .thumbnails
            .last_request
            .is_some_and(|instant| instant.elapsed() < THUMBNAIL_INTERVAL)
        {
            return;
        }
        let layer_count = self.canvas.layers.len();
        if layer_count == 0 {
            return;
        }
        let idx = self.thumbnails.next_idx % layer_count;
        self.thumbnails.next_idx = self.thumbnails.next_idx.wrapping_add(1);
        self.thumbnails.last_request = Some(Instant::now());
        let layer_id = self.canvas.layers[idx].id;
        let width = self.canvas.width;
        let height = self.canvas.height;
        if let Ok(read) = self.canvas.begin_autosave_layer_read(device, queue, idx) {
            self.thumbnails.pending = Some(ThumbnailRead {
                layer_id,
                width,
                height,
                read,
            });
        }
    }

    /// Applique une couleur RGB à tous les outils et resynchronise les champs.
    fn set_brush_color(&mut self, rgb: [f32; 3], remember: bool) {
        self.brush_settings.color[0] = rgb[0];
        self.brush_settings.color[1] = rgb[1];
        self.brush_settings.color[2] = rgb[2];
        self.current_hsv = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        self.color_hex_input = format_hex_color(rgb);
        self.color_rgb_input = format!(
            "{}, {}, {}",
            (rgb[0] * 255.0).round() as u8,
            (rgb[1] * 255.0).round() as u8,
            (rgb[2] * 255.0).round() as u8
        );
        self.color_hsv_input = format!(
            "{:.0}, {:.2}, {:.2}",
            self.current_hsv[0], self.current_hsv[1], self.current_hsv[2]
        );
        self.color_input_error = None;
        if remember {
            Self::record_color_usage(&mut self.dynamic_palette, rgb);
        }
    }

    /// Met à jour l'état de la touche Alt (loupe pipette).
    ///
    /// Avec un outil de forme, Alt est un modificateur géométrique (tracé
    /// depuis le centre) : il ne doit pas basculer vers la loupe pipette.
    pub fn set_alt_pressed(&mut self, pressed: bool, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.shape_start.is_some() || self.active_shape_kind().is_some() {
            self.is_alt_pressed = false;
            self.tool_before_alt = None;
            return;
        }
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
                self.set_brush_color(color, true);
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
    ///
    /// La boucle principale poll déjà le périphérique une fois par trame : on
    /// n'ajoute un poll ici que lorsqu'un échantillon de loupe est en attente.
    pub fn poll_loupe_result(&mut self, device: &wgpu::Device) {
        if self.loupe_result_rx.is_some() {
            let _ = device.poll(wgpu::PollType::Poll);
            self.take_loupe_result();
        }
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

    /// Déplace la vue sans changer le zoom (Ctrl + molette).
    pub fn handle_pan(&mut self, delta_x: f32, delta_y: f32) {
        const PIXELS_PER_LINE: f32 = 32.0;
        self.pan[0] -= delta_x * PIXELS_PER_LINE;
        self.pan[1] -= delta_y * PIXELS_PER_LINE;
    }

    /// Sélecteur de couleur : roue HSV centrée, saisies HEX/RGB/HSV sur
    /// toute la largeur du panneau et nuancier dynamique.
    fn color_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("color_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 5.0;
                // Roue chromatique centree dans la largeur disponible.
                let wheel = ui.available_width().min(150.0);
                let offset = ((ui.available_width() - wheel) * 0.5).max(0.0);
                let hsv_resp = ui
                    .horizontal(|ui| {
                        ui.add_space(offset);
                        hsv_color_picker(ui, &mut self.current_hsv, wheel)
                    })
                    .inner;
                if hsv_resp.changed() {
                    self.preview_color_from_hsv();
                }

                ui.add_space(6.0);
                // Saisie en cours : apercu sans toucher au nuancier. Validation
                // par Entree : la couleur est alors consideree comme utilisee.
                let mut preview = None;
                let mut committed = None;
                for (label, which) in [("HEX", 0usize), ("RGB", 1usize), ("HSV", 2usize)] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new(label)
                                .size(11.0)
                                .color(theme::TEXT_SECONDARY),
                        );
                        let right_limit = ui.max_rect().right().min(ui.clip_rect().right());
                        let field_width =
                            (right_limit - ui.next_widget_position().x - 2.0).max(80.0);
                        let input = match which {
                            0 => &mut self.color_hex_input,
                            1 => &mut self.color_rgb_input,
                            _ => &mut self.color_hsv_input,
                        };
                        let resp = ui.add_sized(
                            [field_width, 26.0],
                            egui::TextEdit::singleline(input)
                                .font(egui::FontId::monospace(12.0))
                                .margin(egui::Margin::symmetric(8, 5)),
                        );
                        if resp.changed() {
                            let parsed = match which {
                                0 => parse_hex_color(&self.color_hex_input),
                                1 => parse_rgb_color(&self.color_rgb_input),
                                _ => parse_hsv_color(&self.color_hsv_input),
                            };
                            match parsed {
                                Ok(rgb) => preview = Some(rgb),
                                Err(err) => {
                                    let text = match which {
                                        0 => &self.color_hex_input,
                                        1 => &self.color_rgb_input,
                                        _ => &self.color_hsv_input,
                                    };
                                    self.color_input_error =
                                        (!text.trim().is_empty()).then_some(err);
                                }
                            }
                        }
                        if is_committed(&resp, ui) {
                            committed = match which {
                                0 => parse_hex_color(&self.color_hex_input).ok(),
                                1 => parse_rgb_color(&self.color_rgb_input).ok(),
                                _ => parse_hsv_color(&self.color_hsv_input).ok(),
                            };
                        }
                    });
                }
                if let Some(rgb) = committed {
                    self.set_brush_color(rgb, true);
                } else if let Some(rgb) = preview {
                    self.set_brush_color(rgb, false);
                }
                if let Some(error) = &self.color_input_error {
                    ui.label(
                        egui::RichText::new(error.as_str())
                            .size(11.0)
                            .color(theme::RED),
                    );
                }

                ui.add_space(6.0);
                ui.separator();
                theme::header_row(
                    ui,
                    "NUANCIER",
                    &format!("{} / 16", self.dynamic_palette.colors.len()),
                );
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    let mut clicked_color = None;
                    for col in &self.dynamic_palette.colors {
                        let c32 = egui::Color32::from_rgb(
                            (col[0] * 255.0).round() as u8,
                            (col[1] * 255.0).round() as u8,
                            (col[2] * 255.0).round() as u8,
                        );
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                        let rounding = egui::CornerRadius::same(7);
                        ui.painter().rect_filled(rect, rounding, c32);
                        let stroke = if resp.hovered() {
                            egui::Stroke::new(1.5, egui::Color32::WHITE)
                        } else {
                            egui::Stroke::new(1.0, theme::white_alpha(36))
                        };
                        ui.painter()
                            .rect_stroke(rect, rounding, stroke, egui::StrokeKind::Inside);
                        if resp.clicked() {
                            clicked_color = Some(*col);
                        }
                    }
                    if let Some(col) = clicked_color {
                        self.set_brush_color(col, true);
                    }
                });
            });
    }

    /// Volet flottant Taille/Type de pinceau, ancré au point du clic droit et
    /// affiché tant que la bascule est active.
    fn brush_popup_ui(&mut self, ctx: &egui::Context, ppp: f32) {
        if !self.brush_popup_open {
            self.brush_popup_rect = None;
            return;
        }
        let anchor = self.brush_popup_anchor.unwrap_or_else(|| {
            egui::pos2(
                self.cursor_screen_pos[0] / ppp,
                self.cursor_screen_pos[1] / ppp,
            )
        });
        let screen_rect = ctx.input(|i| i.raw.screen_rect).unwrap_or_else(|| {
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0))
        });
        let content_width = 252.0_f32;
        let outer_width = content_width + 28.0;
        let estimated_height = 286.0_f32;
        let pos = egui::pos2(
            (anchor.x + 14.0)
                .min((screen_rect.right() - outer_width - 8.0).max(screen_rect.left() + 4.0))
                .max(screen_rect.left() + 4.0),
            (anchor.y + 14.0)
                .min((screen_rect.bottom() - estimated_height - 8.0).max(screen_rect.top() + 4.0))
                .max(screen_rect.top() + 4.0),
        );
        let mut open = self.brush_popup_open;
        let mut preset_selected = false;
        let shown = egui::Area::new(egui::Id::unique("brush_quick_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(31, 32, 38))
                    .stroke(egui::Stroke::new(1.0, theme::white_alpha(30)))
                    .corner_radius(egui::CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(14))
                    .shadow(theme::floating_shadow())
                    .show(ui, |ui| {
                        ui.set_width(content_width);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Pinceau")
                                    .size(13.5)
                                    .color(theme::TEXT_PRIMARY)
                                    .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::close_circle(ui, "Fermer").clicked() {
                                        open = false;
                                    }
                                },
                            );
                        });
                        ui.add_space(2.0);
                        theme::section_label(ui, "TYPE DE PINCEAU");
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                            let presets = [
                                BrushType::Standard,
                                BrushType::Pencil,
                                BrushType::InkPen,
                                BrushType::Airbrush,
                                BrushType::Marker,
                            ];
                            for preset in presets {
                                let selected = self.brush_settings.brush_type == preset;
                                if theme::pill_button(ui, preset.name(), selected, true).clicked() {
                                    preset.apply_preset(&mut self.brush_settings);
                                    self.status_message = Some((
                                        format!("Pinceau sélectionné : {}", preset.name()),
                                        Instant::now(),
                                    ));
                                    preset_selected = true;
                                }
                            }
                        });
                        ui.add_space(4.0);
                        theme::section_label(ui, "TAILLE");
                        ui.spacing_mut().slider_width = (content_width - 66.0).max(90.0);
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                                .logarithmic(true)
                                .suffix(" px")
                                .trailing_fill(true),
                        );
                        ui.label(
                            egui::RichText::new("Raccourcis : [ réduit, ] agrandit.")
                                .size(11.0)
                                .color(theme::TEXT_TERTIARY),
                        );
                    });
            });
        self.brush_popup_rect = Some(shown.response.rect);
        if preset_selected {
            open = false;
        }
        self.brush_popup_open = open;
        if !open {
            self.close_brush_popup();
        }
    }

    pub fn render_ui(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Traite les callbacks GPU déjà prêts sans jamais bloquer la trame.
        self.poll_loupe_result(device);
        if self.ui_visible {
            self.poll_layer_thumbnails(root_ui.ctx(), device, queue);
        }

        // Theme "Atelier" inspire de macOS : palette graphite, cartes arrondies,
        // typographie systeme et controles facon Apple.
        if !self.visuals_configured {
            theme::apply(root_ui.ctx());
            self.visuals_configured = true;
        }

        // Initialisation des textures procédurales lors de la première trame
        if self.logo_texture.is_none() {
            let logo_bytes = crate::logo::generate_app_logo(64);
            let color_image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &logo_bytes);
            self.logo_texture = Some(root_ui.ctx().load_texture(
                "app_logo",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }
        if self.icon_texture.is_none() {
            let atlas = crate::icons::generate_icon_atlas();
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [crate::icons::ATLAS_WIDTH, crate::icons::ATLAS_HEIGHT],
                &atlas,
            );
            self.icon_texture = Some(root_ui.ctx().load_texture(
                "procedural_icon_atlas",
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }

        // Polyligne en cours : Entrée valide, Échap abandonne. Ces touches sont
        // contextuelles et ne passent pas par la table de raccourcis.
        if !self.are_shortcuts_blocked(root_ui.ctx())
            && self.active_tool == ActiveTool::Line
            && !self.polyline_points.is_empty()
        {
            let (mut confirm, mut cancel) = (false, false);
            root_ui.input(|i| {
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        ..
                    } = event
                    {
                        match key {
                            egui::Key::Enter => confirm = true,
                            egui::Key::Escape => cancel = true,
                            _ => {}
                        }
                    }
                }
            });
            if confirm {
                self.commit_shape(queue, device);
            } else if cancel {
                self.clear_polyline();
            }
        }

        // Les raccourcis ne doivent pas agir sur la toile pendant une saisie
        // ou lorsqu'une modale a le focus (technique standard des éditeurs).
        // Toutes les combinaisons, hors Alt/Tab niveau fenêtre, passent par la
        // table personnalisable.
        if !self.are_shortcuts_blocked(root_ui.ctx()) {
            let actions = root_ui.input(|i| {
                let mut actions = Vec::new();
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } = event
                    {
                        actions.extend(self.shortcuts.pressed_actions(*key, modifiers));
                    }
                }
                actions
            });
            for action in actions {
                self.execute_command(action, device, queue);
            }
        }

        let ppp = root_ui.ctx().pixels_per_point();
        let ctx = root_ui.ctx().clone();
        let screen_rect = root_ui
            .ctx()
            .input(|i| i.raw.screen_rect)
            .unwrap_or(root_ui.clip_rect());
        let physical_screen_size = [screen_rect.width() * ppp, screen_rect.height() * ppp];
        self.physical_screen_size = physical_screen_size;

        // Hauteur occupée par les barres fixes, utilisée à la fois par les
        // zones ancrables et par le calcul du viewport central.
        let selection_bar_visible = self.canvas.has_selection
            || self.canvas.transform_session.is_active
            || self.active_tool == ActiveTool::RectSelection
            || self.active_tool == ActiveTool::LassoSelection
            || self.active_tool == ActiveTool::Transform;
        let nav_height = 36.0 + if selection_bar_visible { 32.0 } else { 0.0 };
        let mut zone_rects = self.ui_layout.zone_rects(
            screen_rect,
            nav_height,
            TOOL_DOCK_WIDTH,
            egui::vec2(320.0, 240.0),
        );

        if self.ui_visible {
            self.render_menus(root_ui, device, queue);

            zone_rects =
                self.render_panels(root_ui, device, queue, zone_rects, nav_height, screen_rect);
        }

        // Calcul précis du viewport central délimité par les zones ancrées,
        // SANS la bande du Dock : c'est la zone ou le Dock s'attache et ou
        // sont dessinees les bandes d'aimantation pendant un glisser.
        let base_viewport = if self.ui_visible {
            let center = egui::Rect::from_min_max(
                egui::pos2(zone_rects[0].right(), screen_rect.top() + nav_height),
                egui::pos2(zone_rects[1].left(), zone_rects[2].top()),
            );
            if center.width() > 50.0 && center.height() > 50.0 {
                center
            } else {
                // Garde de secours si l'écran est trop petit pour les zones.
                let avail = root_ui.available_rect_before_wrap();
                if avail.is_positive() && avail.width() > 50.0 && avail.height() > 50.0 {
                    avail
                } else {
                    let mut vr = screen_rect;
                    vr.min.y += nav_height;
                    vr.min.x += 52.0 + 240.0;
                    vr.max.x -= 240.0;
                    vr
                }
            }
        } else {
            screen_rect
        };
        // La bande libre de 96 px est retiree du cote du bord d'attache actif.
        let viewport_rect = if self.ui_visible {
            let clearance = tool_dock::DOCK_CLEARANCE;
            let mut rect = base_viewport;
            match self.ui_layout.tool_dock_edge {
                crate::ui::dock::layout::DockEdge::Bottom => {
                    if rect.height() > clearance + 90.0 {
                        rect.max.y -= clearance;
                    }
                }
                crate::ui::dock::layout::DockEdge::Top => {
                    if rect.height() > clearance + 90.0 {
                        rect.min.y += clearance;
                    }
                }
                crate::ui::dock::layout::DockEdge::Left => {
                    if rect.width() > clearance + 90.0 {
                        rect.min.x += clearance;
                    }
                }
                crate::ui::dock::layout::DockEdge::Right => {
                    if rect.width() > clearance + 90.0 {
                        rect.max.x -= clearance;
                    }
                }
            }
            rect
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
        self.canvas_content_rect = Some(canvas_content_rect);

        let loupe_ppp = root_ui.ctx().pixels_per_point();
        if self.is_alt_pressed
            && !self.brush_popup_open
            && self.is_pointer_over_canvas(self.cursor_screen_pos, loupe_ppp)
        {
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
                canvas_overlay::render_circular_loupe(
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

        self.render_canvas_overlay(
            root_ui,
            ppp,
            physical_screen_size,
            canvas_content_rect,
            viewport_rect,
        );

        // Calques flottants de l'interface : HUD compact, popover de
        // performance, Dock d'outils (au-dessus du HUD pour ses infobulles)
        // puis notifications, tous sous les modales.
        if self.ui_visible {
            self.render_perf_popover(&ctx, screen_rect);
            self.render_tool_dock(&ctx, screen_rect, base_viewport, device, queue);
            self.render_toast(&ctx, viewport_rect);
        }

        self.render_dialogs(root_ui, device, queue);

        // Volet flottant basculé par clic droit, dessiné en dernier pour rester au-dessus.
        self.brush_popup_ui(&ctx, ppp);

        // Changer d'outil abandonne une polyligne incomplète.
        if self.active_tool != ActiveTool::Line && !self.polyline_points.is_empty() {
            self.clear_polyline();
        }
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    #[test]
    fn perf_stats_ring_buffer_is_bounded() {
        let mut stats = PerfStats::default();
        assert_eq!(stats.median_ms(), 0.0);
        assert_eq!(stats.p95_ms(), 0.0);

        for i in 0..(PERF_SAMPLE_COUNT * 2) {
            stats.record_frame(i as f32, i as f32 * 0.25, i);
        }
        assert_eq!(stats.sample_count(), PERF_SAMPLE_COUNT);
        assert!(stats.median_ms() > 0.0);
        assert!(stats.p95_ms() >= stats.median_ms());
        assert_eq!(
            stats.gpu_poll_ms(),
            (PERF_SAMPLE_COUNT * 2 - 1) as f32 * 0.25
        );
        assert_eq!(stats.dabs_last_frame(), PERF_SAMPLE_COUNT * 2 - 1);
    }

    #[test]
    fn perf_stats_phase_percentiles_are_recorded() {
        let mut stats = PerfStats::default();
        for i in 0..20 {
            stats.record_frame_with_phases(
                10.0,
                1.0,
                i,
                PerfPhases {
                    dabs_ms: i as f32,
                    autosave_ms: 2.0,
                    composite_ms: 3.0,
                    ui_ms: 4.0,
                    render_ms: 5.0,
                    present_ms: 6.0,
                    poll_ms: 7.0,
                },
            );
        }
        assert_eq!(stats.dabs_p95_ms(), 18.0);
        assert_eq!(stats.autosave_p95_ms(), 2.0);
        assert_eq!(stats.composite_p95_ms(), 3.0);
        assert_eq!(stats.ui_p95_ms(), 4.0);
        assert_eq!(stats.render_p95_ms(), 5.0);
        assert_eq!(stats.present_p95_ms(), 6.0);
        assert_eq!(stats.poll_p95_ms(), 7.0);
    }
}
