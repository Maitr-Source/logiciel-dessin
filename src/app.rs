use crate::brush::{
    BrushMode, BrushSettings, BrushType, DabInstance, StrokeInterpolator, StrokePoint,
    SymmetryMode, SymmetrySettings, expand_symmetry,
};
use crate::canvas::{Canvas, Clipboard, LayerReadStatus};
use crate::color::{
    DynamicPalette, format_hex_color, hsv_color_picker, hsv_to_rgb, parse_hex_color,
    parse_hsv_color, parse_rgb_color, rgb_to_hsv,
};
use crate::file_browser::{FileDialogAction, FileDialogKind, FileDialogState};
use crate::icons::Icon;
use crate::layer::BlendMode;
use crate::shape::{
    LineCap, LineJoin, ShapeKind, ShapeMask, ShapeModifiers, ShapeSettings,
    constrain_shape_endpoints, dabs_from_mask, rasterize_polyline_symmetry,
    rasterize_shape_symmetry,
};
use crate::shortcuts::{ShortcutAction, ShortcutKey, ShortcutTable};
use crate::ui_layout::{DockLayout, DockZone, MIN_BOTTOM_HEIGHT, PanelId};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Instant;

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
    read: crate::canvas::LayerReadback,
}

/// État observé d'une fenêtre de panneau, utilisé pour le glisser-déposer.
#[derive(Debug, Clone, Copy)]
struct DockPanelFeedback {
    rect: egui::Rect,
    dragged: bool,
    drag_stopped: bool,
    pointer: Option<egui::Pos2>,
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

/// Dessine une vignette sur un fond en damier representant la transparence.
fn paint_thumbnail(ui: &mut egui::Ui, texture: Option<&egui::TextureHandle>) {
    let size = egui::vec2(THUMBNAIL_SIZE as f32, THUMBNAIL_SIZE as f32);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    let light = egui::Color32::from_rgb(58, 62, 72);
    let dark = egui::Color32::from_rgb(40, 43, 50);
    let mut row = 0u32;
    let mut y = rect.top();
    while y < rect.bottom() {
        let height = 8.0_f32.min(rect.bottom() - y);
        let mut column = 0u32;
        let mut x = rect.left();
        while x < rect.right() {
            let width = 8.0_f32.min(rect.right() - x);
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
            x += 8.0;
            column += 1;
        }
        y += 8.0;
        row += 1;
    }
    if let Some(texture) = texture {
        ui.put(rect, egui::Image::new(texture).fit_to_exact_size(size));
    }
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

/// Signature légère du document, comparée à chaque frame pendant un autosave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveFingerprint {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<(String, bool, u32, u32)>,
    pub active_layer: usize,
    pub undo_len: usize,
    pub redo_len: usize,
    pub pending_dabs: usize,
    pub stroke_active: bool,
    pub project_path: Option<std::path::PathBuf>,
}

/// Phases de la machine à états d'autosave, étalée sur plusieurs frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosavePhase {
    Idle,
    /// Une couche est lue par frame ; le numéro est l'index de cette couche.
    ReadingLayer(usize),
    /// Écriture atomique unique, sur une frame dédiée.
    Writing,
    Completed,
    Failed,
}

/// Machine à états pure (sans GPU), testable indépendamment de la trame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveState {
    pub phase: AutosavePhase,
    pub layer_count: usize,
    pub next_layer: usize,
}

impl AutosaveState {
    pub fn idle() -> Self {
        Self {
            phase: AutosavePhase::Idle,
            layer_count: 0,
            next_layer: 0,
        }
    }

    pub fn start(layer_count: usize) -> Self {
        Self {
            phase: if layer_count == 0 {
                AutosavePhase::Writing
            } else {
                AutosavePhase::ReadingLayer(0)
            },
            layer_count,
            next_layer: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self.phase,
            AutosavePhase::ReadingLayer(_) | AutosavePhase::Writing
        )
    }

    /// Index de la couche à traiter sur cette frame, s'il y en a une.
    pub fn current_layer(&self) -> Option<usize> {
        match self.phase {
            AutosavePhase::ReadingLayer(index) => Some(index),
            _ => None,
        }
    }

    /// Passe à la couche suivante, ou à l'écriture lorsque tout est collecté.
    pub fn layer_committed(&mut self) {
        self.next_layer = self.next_layer.saturating_add(1);
        self.phase = if self.next_layer < self.layer_count {
            AutosavePhase::ReadingLayer(self.next_layer)
        } else {
            AutosavePhase::Writing
        };
    }

    /// Annule immédiatement la session (document modifié pendant la lecture).
    pub fn cancel(&mut self) {
        *self = Self::idle();
    }

    pub fn finish(&mut self) {
        self.phase = AutosavePhase::Completed;
    }

    pub fn fail(&mut self) {
        self.phase = AutosavePhase::Failed;
    }
}

/// Session d'autosave en cours : une seule couche est dupliquée à la fois.
#[derive(Debug)]
pub struct AutosaveSession {
    pub state: AutosaveState,
    pub fingerprint: AutosaveFingerprint,
    pub target: std::path::PathBuf,
    pub project: crate::project::AgdProject,
    pub read: Option<crate::canvas::LayerReadback>,
}

/// Candidat de récupération détecté au démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveCandidate {
    pub autosave_path: std::path::PathBuf,
    pub project_path: Option<std::path::PathBuf>,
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

/// Variante statique du bouton icône, utilisable lorsque `DrawingApp` est déjà
/// emprunté mutuellement (liste des calques).
fn icon_button_from_atlas(
    ui: &mut egui::Ui,
    atlas: &egui::TextureHandle,
    icon: Icon,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let color = if active {
        egui::Color32::from_rgb(95, 190, 255)
    } else {
        egui::Color32::from_rgb(176, 184, 200)
    };
    let image = egui::Image::new(atlas)
        .uv(icon.uv())
        .fit_to_exact_size(egui::vec2(20.0, 20.0))
        .tint(color);
    let button = egui::Button::image(image)
        .selected(active)
        .min_size(egui::vec2(34.0, 28.0));
    ui.add_enabled(enabled, button)
        .on_hover_text(tooltip)
        .clicked()
}

pub struct DrawingApp {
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
    /// Fenêtre en cours de glisser ; suspend `current_pos` le temps du geste.
    dragging_panel: Option<PanelId>,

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

    // Autosave incrémental : une couche par frame, écriture atomique à la fin.
    pub autosave_interval: std::time::Duration,
    pub last_autosave: Instant,
    pub autosaved_fingerprint: Option<AutosaveFingerprint>,
    pub autosave_session: Option<AutosaveSession>,
    pub autosave_error: Option<String>,
    pub recovery_candidate: Option<AutosaveCandidate>,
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

        let mut ui_layout = DockLayout::load();
        if ui_layout.bottom_height <= 0.0
            && ui_layout
                .panels_in_zone(DockZone::Bottom)
                .iter()
                .any(|id| ui_layout.panel(*id).is_some_and(|panel| panel.open))
        {
            ui_layout.bottom_height = MIN_BOTTOM_HEIGHT;
        }

        let mut recent_store = crate::project::RecentProjectsStore::new_default();
        let _ = recent_store.load();
        let recovery_candidate = crate::project::find_recoverable_autosave(&recent_store.projects)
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
            shortcuts: ShortcutTable::load(),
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
            dragging_panel: None,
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
            show_symmetry_guides: true,
            grid_snap_enabled: false,
            grid_snap_size: 8,
            logo_texture: None,
            icon_texture: None,
            thumbnails: ThumbnailCache::default(),
            hud_visible: true,
            perf: PerfStats::default(),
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
            autosave_interval: std::time::Duration::from_secs(2),
            last_autosave: Instant::now(),
            autosaved_fingerprint: None,
            autosave_session: None,
            autosave_error: None,
            recovery_candidate,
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
        self.autosaved_fingerprint = Some(self.autosave_fingerprint());
    }

    /// Marque le document comme non enregistré (récupération d'un autosave).
    fn mark_unsaved(&mut self) {
        let mut state = Self::capture_document_state(&self.canvas);
        // Largeur sentinelle : `is_dirty()` reste vraie jusqu'à un vrai .agd.
        state.width = 0;
        self.saved_state = state;
        self.autosaved_fingerprint = None;
    }

    /// Signature du document utilisée pour invalider un autosave en cours.
    pub fn autosave_fingerprint(&self) -> AutosaveFingerprint {
        let state = Self::capture_document_state(&self.canvas);
        AutosaveFingerprint {
            width: state.width,
            height: state.height,
            layers: state.layers,
            active_layer: state.active_layer,
            undo_len: state.undo_len,
            redo_len: state.redo_len,
            pending_dabs: self.pending_dabs.len(),
            stroke_active: self.canvas.is_stroke_active,
            project_path: self.current_project_path.clone(),
        }
    }

    /// Avance la machine à états d'autosave d'une seule frame.
    ///
    /// Au plus une couche est lue par frame, avec un sondage GPU non bloquant ;
    /// l'écriture atomique intervient sur une frame distincte, une fois toutes
    /// les couches collectées.
    pub fn tick_autosave(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        // Chemin chaud : la signature du document clone le nom de chaque calque
        // et le chemin du projet. Avec un intervalle de 2 s, plus de 99 % des
        // frames n'ont rien à faire : on teste d'abord les conditions bon marché.
        let session_active = self.autosave_session.is_some();
        if !session_active
            && (self.recovery_candidate.is_some()
                || self.last_autosave.elapsed() < self.autosave_interval)
        {
            return;
        }

        let fingerprint = self.autosave_fingerprint();
        if session_active {
            self.resume_autosave(device, queue, fingerprint);
            return;
        }
        if !self.is_dirty() || self.autosaved_fingerprint.as_ref() == Some(&fingerprint) {
            return;
        }
        self.start_autosave(device, queue, fingerprint);
    }

    fn start_autosave(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fingerprint: AutosaveFingerprint,
    ) {
        let target = crate::project::autosave_path_for(self.current_project_path.as_deref());
        let state = AutosaveState::start(self.canvas.layers.len());
        let mut read = None;
        if let Some(index) = state.current_layer() {
            match self.canvas.begin_autosave_layer_read(device, queue, index) {
                Ok(handle) => read = Some(handle),
                Err(err) => {
                    self.set_autosave_error(err);
                    self.last_autosave = Instant::now();
                    return;
                }
            }
        }
        let project_data = crate::project::AgdProject {
            width: self.canvas.width,
            height: self.canvas.height,
            layers: Vec::with_capacity(self.canvas.layers.len()),
        };
        self.autosave_session = Some(AutosaveSession {
            state,
            fingerprint,
            target,
            project: project_data,
            read,
        });
    }

    fn resume_autosave(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        fingerprint: AutosaveFingerprint,
    ) {
        let Some(mut session) = self.autosave_session.take() else {
            return;
        };
        if session.fingerprint != fingerprint {
            session.state.cancel();
            self.set_autosave_error(
                "Autosave annule : le document a change pendant la sauvegarde".to_string(),
            );
            self.last_autosave = Instant::now();
            return;
        }

        match session.state.phase {
            AutosavePhase::ReadingLayer(index) => {
                if session.read.is_none() {
                    match self.canvas.begin_autosave_layer_read(device, queue, index) {
                        Ok(handle) => session.read = Some(handle),
                        Err(err) => {
                            self.set_autosave_error(err);
                            self.last_autosave = Instant::now();
                            return;
                        }
                    }
                }
                let status = match session.read.as_mut() {
                    Some(read) => read.poll(device),
                    None => crate::canvas::LayerReadStatus::Failed("Lecture absente".to_string()),
                };
                match status {
                    crate::canvas::LayerReadStatus::Pending => {
                        self.autosave_session = Some(session);
                    }
                    crate::canvas::LayerReadStatus::Ready(layer) => {
                        session.read = None;
                        session.project.layers.push(layer);
                        session.state.layer_committed();
                        self.autosave_session = Some(session);
                    }
                    crate::canvas::LayerReadStatus::Failed(err) => {
                        session.state.fail();
                        self.set_autosave_error(err);
                        self.last_autosave = Instant::now();
                    }
                }
            }
            AutosavePhase::Writing => {
                match crate::project::save_to_path(&session.project, &session.target) {
                    Ok(()) => {
                        session.state.finish();
                        self.autosaved_fingerprint = Some(session.fingerprint.clone());
                        self.autosave_error = None;
                        self.last_autosave = Instant::now();
                    }
                    Err(err) => {
                        session.state.fail();
                        self.set_autosave_error(err);
                        self.last_autosave = Instant::now();
                    }
                }
            }
            _ => {
                session.state.cancel();
            }
        }
    }

    /// Accepte la récupération de l'autosave détecté au démarrage.
    pub fn accept_recovery(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if let Some(candidate) = self.recovery_candidate.take() {
            self.load_agd(device, queue, &candidate.autosave_path);
            if let Some(project_path) = candidate.project_path {
                self.current_project_path = Some(project_path);
            }
            self.mark_unsaved();
            self.status_message = Some((
                "Autosave récupéré - enregistrez-le pour le conserver".to_string(),
                Instant::now(),
            ));
        }
    }

    pub fn dismiss_recovery(&mut self) {
        self.recovery_candidate = None;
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
        self.canvas_dialog.is_open
            || self.show_welcome_screen
            || self.dirty_confirm_open
            || self.file_dialog.open
            || self.shortcut_dialog.open
            || self.recovery_candidate.is_some()
            || ctx.egui_wants_keyboard_input()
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

    /// Consigne une erreur d'autosave dans le HUD et dans le journal disque.
    fn set_autosave_error(&mut self, error: String) {
        crate::error_log::log("ERREUR", &format!("Autosave : {}", error));
        self.autosave_error = Some(error);
    }

    /// Exécute une action de raccourci (table personnalisable).
    fn apply_shortcut(
        &mut self,
        action: ShortcutAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        match action {
            ShortcutAction::NewProject => self.request_new_project(device, queue),
            ShortcutAction::OpenProject => self.request_open_project(device, queue),
            ShortcutAction::Save => self.file_dialog.open(
                FileDialogKind::SaveAgd,
                self.current_project_path.as_deref(),
            ),
            ShortcutAction::SaveAs => {
                self.current_project_path = None;
                self.file_dialog.open(FileDialogKind::SaveAgd, None);
            }
            ShortcutAction::ExportPng => self.file_dialog.open(
                FileDialogKind::ExportPng,
                self.current_project_path.as_deref(),
            ),
            ShortcutAction::Undo => self.undo(device, queue),
            ShortcutAction::Redo => self.redo(device, queue),
            ShortcutAction::SelectAll => self.canvas.select_all(queue),
            ShortcutAction::Deselect => self.canvas.clear_selection(queue),
            ShortcutAction::InvertSelection => self.canvas.invert_selection(queue),
            ShortcutAction::ToggleRulers => self.show_rulers = !self.show_rulers,
            ShortcutAction::ToggleGrid => self.show_pixel_grid = !self.show_pixel_grid,
            ShortcutAction::ResetView => {
                self.pan = [0.0, 0.0];
                self.zoom = 0.65;
            }
            ShortcutAction::Zoom100 => self.zoom = 1.0,
            ShortcutAction::Brush => self.active_tool = ActiveTool::Brush,
            ShortcutAction::Eraser => self.active_tool = ActiveTool::Eraser,
            ShortcutAction::BucketFill => self.active_tool = ActiveTool::BucketFill,
            ShortcutAction::Pan => self.active_tool = ActiveTool::Pan,
            ShortcutAction::Pipette => self.active_tool = ActiveTool::Pipette,
            ShortcutAction::RectSelection => self.active_tool = ActiveTool::RectSelection,
            ShortcutAction::LassoSelection => self.active_tool = ActiveTool::LassoSelection,
            ShortcutAction::Transform => {
                self.active_tool = ActiveTool::Transform;
                if !self.canvas.transform_session.is_active {
                    self.canvas.start_transform(device, queue);
                }
            }
            ShortcutAction::Line => self.active_tool = ActiveTool::Line,
            ShortcutAction::Rectangle => self.active_tool = ActiveTool::Rectangle,
            ShortcutAction::Ellipse => self.active_tool = ActiveTool::Ellipse,
            ShortcutAction::DeleteSelection => {
                let _ = self.canvas.delete_selected_pixels(queue, device);
            }
            ShortcutAction::CopySelection => self.copy_selection(device, queue),
            ShortcutAction::CutSelection => self.cut_selection(device, queue),
            ShortcutAction::PasteSelection => self.paste_selection(device, queue),
            ShortcutAction::Cancel => {
                if self.shape_start.take().is_some() {
                    self.shape_current = None;
                } else if self.canvas.transform_session.is_active {
                    self.canvas.cancel_transform(device, queue);
                } else {
                    self.canvas.clear_selection(queue);
                }
            }
            ShortcutAction::CommitTransform => {
                if self.canvas.transform_session.is_active {
                    self.canvas.commit_transform(device, queue);
                }
            }
            ShortcutAction::BrushSizeDown => {
                self.brush_settings.size = (self.brush_settings.size * 0.8).max(1.0);
            }
            ShortcutAction::BrushSizeUp => {
                self.brush_settings.size = (self.brush_settings.size * 1.25).min(150.0);
            }
            ShortcutAction::ToggleHud => self.hud_visible = !self.hud_visible,
            ShortcutAction::CycleSymmetry => self.cycle_symmetry(),
            ShortcutAction::OpenShortcuts => {
                self.shortcut_dialog.open = true;
                self.shortcut_dialog.capturing = None;
                self.shortcut_dialog.message = None;
            }
        }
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
        self.canvas.draw_dabs(queue, device, &dabs, false);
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

    /// Bouton de dock icône uniquement, avec infobulle et état actif coloré.
    fn icon_button(
        &self,
        ui: &mut egui::Ui,
        icon: Icon,
        tooltip: &str,
        active: bool,
        enabled: bool,
    ) -> bool {
        let Some(atlas) = &self.icon_texture else {
            return false;
        };
        icon_button_from_atlas(ui, atlas, icon, tooltip, active, enabled)
    }

    /// Sauvegarde la disposition, en ignorant silencieusement un disque
    /// inaccessible (l'interface reste utilisable dans ce cas).
    fn save_layout(&mut self) {
        if let Err(error) = self.ui_layout.save() {
            crate::error_log::log("ERREUR", &format!("Disposition : {error}"));
        }
    }

    /// Poids relatif d'un panneau dans sa zone (hauteur ou largeur).
    fn panel_weight(id: PanelId) -> f32 {
        match id {
            PanelId::Color => 0.38,
            PanelId::Settings => 0.62,
            PanelId::Layers | PanelId::Brush => 1.0,
        }
    }

    /// Rectangles des panneaux ancrés dans leurs zones respectives.
    fn docked_panel_rects(&self, zones: [egui::Rect; 3]) -> HashMap<PanelId, egui::Rect> {
        const MARGIN: f32 = 6.0;
        const GAP: f32 = 6.0;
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

    /// Affiche une fenêtre de panneau ancrée ou flottante. Fonction statique :
    /// le contenu peut donc emprunter `self` sans conflit de borrow.
    fn show_dock_panel<F>(
        ctx: &egui::Context,
        id: PanelId,
        rect: egui::Rect,
        floating: bool,
        sync_pos: bool,
        open: &mut bool,
        content: F,
    ) -> Option<DockPanelFeedback>
    where
        F: FnOnce(&mut egui::Ui),
    {
        if !*open {
            return None;
        }
        let mut window = egui::Window::new(id.title())
            .id(egui::Id::unique(("dock_panel", id.as_str())))
            .open(open)
            .collapsible(false)
            // Le mode par defaut (barre de titre) deplace la fenetre via un
            // widget interne : `inner.response.dragged()` reste alors faux et
            // le glisser-déposer n'est jamais déclenché. `Anywhere` fait porter
            // le geste par la réponse de la fenêtre elle-même ; les widgets
            // interactifs du contenu gardent la priorité au test de collision.
            .drag_area(egui::WindowDrag::Anywhere)
            .default_pos(rect.min)
            .default_size(rect.size());
        // `current_pos` doit etre suspendu pendant le glisser et sur l'image du
        // relachement : sinon egui replace la fenetre a son ancienne position
        // avant que la disposition ne soit mise a jour.
        if sync_pos {
            window = window.current_pos(rect.min);
        }
        window = if floating {
            window.resizable(true).min_size(egui::vec2(180.0, 120.0))
        } else {
            window.resizable(false).fixed_size(rect.size())
        };
        let shown = window.show(ctx, |ui| {
            content(ui);
            if !floating {
                // egui 0.37 dimensionne une fenetre non redimensionnable sur son
                // contenu, ignore `fixed_size`. Allouer l'espace restant force le
                // panneau ancre a remplir exactement le rectangle de sa zone.
                let remaining = ui.available_size();
                if remaining.x > 0.0 && remaining.y > 0.0 {
                    ui.allocate_space(remaining);
                }
            }
        });
        shown.map(|inner| {
            let response = inner.response;
            DockPanelFeedback {
                rect: response.rect,
                dragged: response.dragged(),
                drag_stopped: response.drag_stopped(),
                pointer: ctx.input(|input| input.pointer.latest_pos()),
            }
        })
    }

    /// Enregistre l'état observé d'une fenêtre et sauvegarde si nécessaire.
    fn record_dock_panel(
        &mut self,
        id: PanelId,
        feedback: Option<DockPanelFeedback>,
        floating: bool,
        open: bool,
    ) {
        let mut changed = false;
        if let Some(panel) = self.ui_layout.panel_mut(id)
            && panel.open != open
        {
            panel.open = open;
            changed = true;
        }
        if floating
            && let Some(feedback) = &feedback
            && let Some(panel) = self.ui_layout.panel_mut(id)
        {
            // Pendant un glisser, `current_pos` réapplique la position de la
            // disposition à chaque image. Réinjecter la position observée ferait
            // additionner le delta total egui et provoquerait une fuite du
            // panneau. La position n'est enregistrée qu'au relâchement, via le
            // dépôt, et la taille reste toujours synchronisée.
            if !feedback.dragged {
                let pos = [feedback.rect.min.x, feedback.rect.min.y];
                if panel.floating_pos != Some(pos) {
                    panel.floating_pos = Some(pos);
                    changed = true;
                }
            }
            let size = [feedback.rect.width(), feedback.rect.height()];
            if panel.floating_size != Some(size) {
                panel.floating_size = Some(size);
                changed = true;
            }
        }
        if let Some(feedback) = feedback {
            self.panel_rects.insert(id, feedback.rect);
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
                        .push_undo_action(crate::canvas::UndoAction::LayerRemoved {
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
                        .push_undo_action(crate::canvas::UndoAction::LayerOrderChanged {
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
                        .push_undo_action(crate::canvas::UndoAction::LayerClippingChanged {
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
            .push_undo_action(crate::canvas::UndoAction::LayerAdded { layer_idx: new_idx });
    }

    fn duplicate_active_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let active = self.canvas.active_layer;
        if let Some(new_idx) = self.canvas.duplicate_layer(device, queue, active) {
            self.canvas
                .push_undo_action(crate::canvas::UndoAction::LayerAdded { layer_idx: new_idx });
        }
    }

    fn merge_active_layer_down(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let idx = self.canvas.active_layer;
        if idx == 0 || idx >= self.canvas.layers.len() {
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
            .push_undo_action(crate::canvas::UndoAction::LayerRenamed {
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
        let center = crate::selection::compute_selection_bounds(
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
        match self.canvas.export_png(device, queue, path) {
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
                if let Err(err) = self.recent_store.save() {
                    crate::error_log::log_error("Projets recents", &err);
                }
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
                crate::error_log::log_error("Enregistrement .agd", &e);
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
                if let Err(err) = self.recent_store.save() {
                    crate::error_log::log_error("Projets recents", &err);
                }
                self.show_welcome_screen = false;
                self.current_project_path = Some(p_ref.to_path_buf());
                self.mark_saved();
                self.status_message = Some((
                    format!("Projet chargé avec succès : {}", p_display),
                    Instant::now(),
                ));
            }
            Err(e) => {
                crate::error_log::log_error("Chargement .agd", &e);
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
            self.active_gizmo_handle = crate::transform::GizmoHandle::None;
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
        self.brush_popup_anchor = Some(egui::pos2(
            physical_pos[0] / ppp.max(1.0),
            physical_pos[1] / ppp.max(1.0),
        ));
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
        rect.contains(egui::pos2(
            physical_pos[0] / ppp.max(1.0),
            physical_pos[1] / ppp.max(1.0),
        ))
    }

    /// Vrai quand le point physique est dans le rectangle du canevas calcule
    /// a la frame precedente.
    pub fn is_pointer_over_canvas(&self, physical_pos: [f32; 2], ppp: f32) -> bool {
        let Some(rect) = self.canvas_content_rect else {
            return false;
        };
        rect.contains(egui::pos2(
            physical_pos[0] / ppp.max(1.0),
            physical_pos[1] / ppp.max(1.0),
        ))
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

    /// Sélecteur de couleur commun à tous les outils : roue HUE, saisie
    /// HEX/RGB/HSV et nuancier dynamique.
    fn color_panel(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.heading("Couleur");
        ui.separator();

        let hsv_resp = hsv_color_picker(ui, &mut self.current_hsv, 180.0);
        if hsv_resp.changed() {
            self.preview_color_from_hsv();
        }

        ui.add_space(8.0);
        // Saisie en cours : aperçu sans toucher au nuancier. Validation par
        // Entrée : la couleur est alors considérée comme utilisée.
        let mut preview = None;
        let mut committed = None;
        ui.horizontal(|ui| {
            ui.label("HEX :");
            let resp = ui.text_edit_singleline(&mut self.color_hex_input);
            if resp.changed() {
                match parse_hex_color(&self.color_hex_input) {
                    Ok(rgb) => preview = Some(rgb),
                    Err(err) => {
                        self.color_input_error =
                            (!self.color_hex_input.trim().is_empty()).then_some(err);
                    }
                }
            }
            if is_committed(&resp, ui) {
                committed = parse_hex_color(&self.color_hex_input).ok();
            }
        });
        ui.horizontal(|ui| {
            ui.label("RGB :");
            let resp = ui.text_edit_singleline(&mut self.color_rgb_input);
            if resp.changed() {
                match parse_rgb_color(&self.color_rgb_input) {
                    Ok(rgb) => preview = Some(rgb),
                    Err(err) => {
                        self.color_input_error =
                            (!self.color_rgb_input.trim().is_empty()).then_some(err);
                    }
                }
            }
            if is_committed(&resp, ui) {
                committed = parse_rgb_color(&self.color_rgb_input).ok();
            }
        });
        ui.horizontal(|ui| {
            ui.label("HSV :");
            let resp = ui.text_edit_singleline(&mut self.color_hsv_input);
            if resp.changed() {
                match parse_hsv_color(&self.color_hsv_input) {
                    Ok(rgb) => preview = Some(rgb),
                    Err(err) => {
                        self.color_input_error =
                            (!self.color_hsv_input.trim().is_empty()).then_some(err);
                    }
                }
            }
            if is_committed(&resp, ui) {
                committed = parse_hsv_color(&self.color_hsv_input).ok();
            }
        });
        if let Some(rgb) = committed {
            self.set_brush_color(rgb, true);
        } else if let Some(rgb) = preview {
            self.set_brush_color(rgb, false);
        }
        if let Some(error) = &self.color_input_error {
            ui.colored_label(egui::Color32::LIGHT_RED, error);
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
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
                ui.painter().rect_filled(rect, 4.0, c32);
                ui.painter().rect_stroke(
                    rect,
                    4.0,
                    egui::Stroke::new(1.0, egui::Color32::from_gray(80)),
                    egui::StrokeKind::Inside,
                );
                if resp.clicked() {
                    clicked_color = Some(*col);
                }
            }
            if let Some(col) = clicked_color {
                self.set_brush_color(col, true);
            }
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
        let pos = egui::pos2(
            (anchor.x + 14.0)
                .min((screen_rect.right() - 250.0).max(screen_rect.left() + 4.0))
                .max(screen_rect.left() + 4.0),
            (anchor.y + 14.0)
                .min((screen_rect.bottom() - 210.0).max(screen_rect.top() + 4.0))
                .max(screen_rect.top() + 4.0),
        );
        let mut open = self.brush_popup_open;
        let mut preset_selected = false;
        let response = egui::Window::new("Pinceau")
            .id(egui::Id::unique("brush_quick_popup"))
            .fixed_pos(pos)
            .resizable(false)
            .collapsible(false)
            .movable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Type de pinceau :");
                ui.horizontal_wrapped(|ui| {
                    let presets = [
                        BrushType::Standard,
                        BrushType::Pencil,
                        BrushType::InkPen,
                        BrushType::Airbrush,
                        BrushType::Marker,
                    ];
                    for preset in presets {
                        let selected = self.brush_settings.brush_type == preset;
                        if ui.selectable_label(selected, preset.name()).clicked() {
                            preset.apply_preset(&mut self.brush_settings);
                            self.status_message = Some((
                                format!("Pinceau sélectionné : {}", preset.name()),
                                Instant::now(),
                            ));
                            preset_selected = true;
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label("Taille (diamètre) :");
                ui.add(
                    egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                        .logarithmic(true)
                        .suffix(" px"),
                );
                ui.label("Raccourcis : [ reduit, ] agrandit.");
            });
        self.brush_popup_rect = response.map(|shown| shown.response.rect);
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
                self.apply_shortcut(action, device, queue);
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
        let tool_dock_width = 52.0;
        let mut zone_rects = self.ui_layout.zone_rects(
            screen_rect,
            nav_height,
            tool_dock_width,
            egui::vec2(320.0, 240.0),
        );

        if self.ui_visible {
            // Dock latéral : grille une colonne x n lignes, boutons icône uniquement.
            egui::containers::Panel::left("tool_dock")
                .resizable(false)
                .exact_size(52.0)
                .show(root_ui, |ui| {
                    ui.vertical_centered(|ui| {
                        if let Some(logo) = &self.logo_texture {
                            ui.add(
                                egui::Image::new(logo).fit_to_exact_size(egui::vec2(24.0, 24.0)),
                            );
                        }
                    });
                    ui.add_space(4.0);
                    ui.separator();

                    egui::ScrollArea::vertical().show(ui, |ui| {
                        egui::Grid::new("tool_dock_grid")
                            .num_columns(1)
                            .show(ui, |ui| {
                                // Outils de dessin
                                if self.icon_button(
                                    ui,
                                    Icon::Brush,
                                    "Pinceau (B)",
                                    self.active_tool == ActiveTool::Brush,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Brush;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Eraser,
                                    "Gomme (E)",
                                    self.active_tool == ActiveTool::Eraser,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Eraser;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::PaintBucket,
                                    "Pot de peinture (F)",
                                    self.active_tool == ActiveTool::BucketFill,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::BucketFill;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Pan,
                                    "Déplacement (H)",
                                    self.active_tool == ActiveTool::Pan,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Pan;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Pipette,
                                    "Pipette (I)",
                                    self.active_tool == ActiveTool::Pipette,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Pipette;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::SelectRect,
                                    "Sélection rectangle (M)",
                                    self.active_tool == ActiveTool::RectSelection,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::RectSelection;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Lasso,
                                    "Lasso (L)",
                                    self.active_tool == ActiveTool::LassoSelection,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::LassoSelection;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Transform,
                                    "Transformation (T)",
                                    self.active_tool == ActiveTool::Transform,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Transform;
                                    if !self.canvas.transform_session.is_active {
                                        self.canvas.start_transform(device, queue);
                                    }
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Line,
                                    "Ligne (U)",
                                    self.active_tool == ActiveTool::Line,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Line;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Rectangle,
                                    "Rectangle (R)",
                                    self.active_tool == ActiveTool::Rectangle,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Rectangle;
                                }
                                ui.end_row();

                                if self.icon_button(
                                    ui,
                                    Icon::Ellipse,
                                    "Ellipse (O)",
                                    self.active_tool == ActiveTool::Ellipse,
                                    true,
                                ) {
                                    self.active_tool = ActiveTool::Ellipse;
                                }
                                ui.end_row();

                                let symmetry_tooltip = format!(
                                    "Symétrie : {} (S)",
                                    self.symmetry_settings.mode.name()
                                );
                                if self.icon_button(
                                    ui,
                                    Icon::Symmetry,
                                    &symmetry_tooltip,
                                    self.symmetry_settings.mode != SymmetryMode::None,
                                    true,
                                ) {
                                    self.cycle_symmetry();
                                }
                                ui.end_row();
                            });
                    });
                });

            // Barre de navigation : trois catégories de 3 à 4 options,
            // menus non scrollables. Le dock latéral ne garde que les outils
            // de dessin ; les actions de projet/affichage vivent ici.
            egui::containers::Panel::top("nav_bar").show(root_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button("Fichier", |ui| {
                        if ui.button("Nouveau projet (Ctrl+N)").clicked() {
                            self.request_new_project(device, queue);
                            ui.close();
                        }
                        if ui.button("Ouvrir un projet (Ctrl+O)").clicked() {
                            self.request_open_project(device, queue);
                            ui.close();
                        }
                        let _ = ui.menu_button("Projets récents", |ui| {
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
                                    let label =
                                        format!("{} ({} x {})", filename, meta.width, meta.height);
                                    if ui.button(label).clicked() && meta.path.exists() {
                                        self.pending_path = Some(meta.path.clone());
                                        self.request_open_project(device, queue);
                                        ui.close();
                                    }
                                }
                            }
                        });

                        let _ = ui.menu_button("Enregistrer / Exporter", |ui| {
                            if ui.button("Enregistrer (Ctrl+S)").clicked() {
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
                            if ui.button("Exporter PNG (Ctrl+Shift+S)").clicked() {
                                self.file_dialog.open(
                                    FileDialogKind::ExportPng,
                                    self.current_project_path.as_deref(),
                                );
                                ui.close();
                            }
                            if ui.button("Redimensionner la toile").clicked() {
                                self.request_resize_canvas(device, queue);
                                ui.close();
                            }
                        });
                    });

                    ui.menu_button("Édition", |ui| {
                        let has_undo = !self.canvas.undo_stack.is_empty();
                        if ui
                            .add_enabled(has_undo, egui::Button::new("Annuler (Ctrl+Z)"))
                            .clicked()
                        {
                            self.undo(device, queue);
                            ui.close();
                        }
                        let has_redo = !self.canvas.redo_stack.is_empty();
                        if ui
                            .add_enabled(has_redo, egui::Button::new("Rétablir (Ctrl+Y)"))
                            .clicked()
                        {
                            self.redo(device, queue);
                            ui.close();
                        }
                        if ui.button("Inverser la sélection (Ctrl+I)").clicked() {
                            self.canvas.invert_selection(queue);
                            ui.close();
                        }
                        if ui.button("Tout sélectionner (Ctrl+A)").clicked() {
                            self.canvas.select_all(queue);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Copier (Ctrl+C)").clicked() {
                            self.copy_selection(device, queue);
                            ui.close();
                        }
                        if ui.button("Couper (Ctrl+X)").clicked() {
                            self.cut_selection(device, queue);
                            ui.close();
                        }
                        if ui
                            .add_enabled(
                                self.clipboard.is_some(),
                                egui::Button::new("Coller (Ctrl+V)"),
                            )
                            .clicked()
                        {
                            self.paste_selection(device, queue);
                            ui.close();
                        }
                    });

                    ui.menu_button("Affichage", |ui| {
                        if ui.button("Accueil").clicked() {
                            self.show_welcome_screen = true;
                            ui.close();
                        }
                        if ui.button("Recentrer la vue (Ctrl+0)").clicked() {
                            self.pan = [0.0, 0.0];
                            self.zoom = 0.65;
                            ui.close();
                        }
                        if ui.button("Zoom 100 % (Ctrl+1)").clicked() {
                            self.zoom = 1.0;
                            ui.close();
                        }
                        if ui.button("Ajuster a la fenetre").clicked() {
                            let ctx = ui.ctx().clone();
                            self.fit_view_to_window(&ctx);
                            ui.close();
                        }
                        let _ = ui.menu_button("Panneaux et aides", |ui| {
                            if ui.button("Plein écran (Tab)").clicked() {
                                self.ui_visible = !self.ui_visible;
                                ui.close();
                            }
                            if ui.button("HUD (F3)").clicked() {
                                self.hud_visible = !self.hud_visible;
                                ui.close();
                            }
                            if ui.button("Règles (Ctrl+R)").clicked() {
                                self.show_rulers = !self.show_rulers;
                                ui.close();
                            }
                            if ui.button("Grille de pixels (Ctrl+G)").clicked() {
                                self.show_pixel_grid = !self.show_pixel_grid;
                                ui.close();
                            }
                            if ui.button("Guides de symetrie").clicked() {
                                self.show_symmetry_guides = !self.show_symmetry_guides;
                                ui.close();
                            }
                            if ui.button("Aimantation grille").clicked() {
                                self.grid_snap_enabled = !self.grid_snap_enabled;
                                ui.close();
                            }
                            ui.separator();
                            ui.label("Panneaux ancrables :");
                            let mut layout_changed = false;
                            for id in PanelId::ALL {
                                let mut open =
                                    self.ui_layout.panel(id).is_some_and(|panel| panel.open);
                                if ui.checkbox(&mut open, id.title()).changed() {
                                    if let Some(panel) = self.ui_layout.panel_mut(id) {
                                        panel.open = open;
                                    }
                                    layout_changed = true;
                                }
                            }
                            if ui.button("Réinitialiser la disposition").clicked() {
                                self.ui_layout = DockLayout::default();
                                layout_changed = true;
                            }
                            if layout_changed {
                                self.save_layout();
                            }
                        });
                    });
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
                            if ui.button("-90 deg").clicked() {
                                self.canvas.transform_session.angle -= std::f32::consts::FRAC_PI_2;
                                self.canvas.needs_composite = true;
                            }
                            if ui.button("+90 deg").clicked() {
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

            // Fenêtres ancrables : leur disposition est entièrement pilotée
            // par `DockLayout` (voir Affichage / Panneaux et aides).
            let mut panel_rects = self.docked_panel_rects(zone_rects);
            // Les panneaux passés en flottant ne sont plus dans les zones :
            // leur rectangle vient de `DockLayout::floating_rect`.
            for id in PanelId::ALL {
                if self
                    .ui_layout
                    .panel(id)
                    .is_some_and(|panel| panel.zone == DockZone::Floating)
                    && let Some(rect) = self.ui_layout.floating_rect(id, screen_rect)
                {
                    panel_rects.insert(id, rect);
                }
            }
            for (id, rect) in &panel_rects {
                self.panel_rects.insert(*id, *rect);
            }

            // Couleur : sélecteur HSV, saisies texte et nuancier dynamique.
            let mut color_feedback = None;
            if let Some(rect) = panel_rects.get(&PanelId::Color).copied() {
                let floating = self
                    .ui_layout
                    .panel(PanelId::Color)
                    .is_some_and(|panel| panel.zone == DockZone::Floating);
                let mut open = self
                    .ui_layout
                    .panel(PanelId::Color)
                    .is_some_and(|panel| panel.open);
                color_feedback = Self::show_dock_panel(
                    &ctx,
                    PanelId::Color,
                    rect,
                    floating,
                    self.dragging_panel != Some(PanelId::Color),
                    &mut open,
                    |ui| self.color_panel(ui),
                );
                self.record_dock_panel(PanelId::Color, color_feedback, floating, open);
            }

            // Réglages : symétrie, guides et options de l'outil actif.
            let mut settings_feedback = None;
            if let Some(rect) = panel_rects.get(&PanelId::Settings).copied() {
                let floating = self
                    .ui_layout
                    .panel(PanelId::Settings)
                    .is_some_and(|panel| panel.zone == DockZone::Floating);
                let mut open = self
                    .ui_layout
                    .panel(PanelId::Settings)
                    .is_some_and(|panel| panel.open);
                settings_feedback = Self::show_dock_panel(
                    &ctx,
                    PanelId::Settings,
                    rect,
                    floating,
                    self.dragging_panel != Some(PanelId::Settings),
                    &mut open,
                    |ui| {
                        ui.add_space(6.0);

                        // Symétrie : une seule liste déroulante, disponible quel que
                        // soit l'outil actif (le raccourci S reste opérationnel).
                        let mut symmetry_changed = false;
                        ui.horizontal(|ui| {
                            ui.label("Symétrie :");
                            egui::ComboBox::from_id_salt("symmetry_mode")
                                .selected_text(self.symmetry_settings.mode.name())
                                .show_ui(ui, |ui| {
                                    for mode in SymmetryMode::ALL {
                                        symmetry_changed |= ui
                                            .selectable_value(
                                                &mut self.symmetry_settings.mode,
                                                mode,
                                                mode.name(),
                                            )
                                            .clicked();
                                    }
                                });
                        });
                        if symmetry_changed {
                            self.status_message = Some((
                                format!("Symétrie : {}", self.symmetry_settings.mode.name()),
                                Instant::now(),
                            ));
                        }
                        ui.checkbox(&mut self.show_symmetry_guides, "Guides de symetrie");
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.grid_snap_enabled, "Aimanter grille");
                            ui.add(
                                egui::DragValue::new(&mut self.grid_snap_size)
                                    .range(1..=256)
                                    .speed(0.5)
                                    .prefix("pas "),
                            );
                        });
                        ui.separator();

                        match self.active_tool {
                            ActiveTool::Brush => {
                                ui.label("Réglages complets du pinceau : fenêtre Pinceau.");
                                if ui.button("Ouvrir le panneau Pinceau").clicked()
                                    && let Some(panel) = self.ui_layout.panel_mut(PanelId::Brush)
                                {
                                    panel.open = true;
                                    self.save_layout();
                                }
                            }
                            ActiveTool::Eraser => {
                                ui.heading("Réglages de la gomme");
                                ui.separator();

                                ui.label("Clic droit : taille du pinceau/gomme.");
                                ui.label("Dureté du contour :");
                                ui.add(
                                    egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                        .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                                );

                                ui.add_space(8.0);
                                ui.label("Dynamique stylet S-Pen :");
                                ui.checkbox(
                                    &mut self.brush_settings.pressure_size,
                                    "Pression -> Taille",
                                );

                                ui.add_space(14.0);
                                ui.separator();
                                ui.label("La gomme efface directement la matière du calque actif sans altérer le fond.");
                            }
                            ActiveTool::Pan => {
                                ui.heading("Mode Déplacement");
                                ui.separator();

                                ui.label("Navigation active sur la toile.");
                                ui.add_space(8.0);
                                ui.label("- Cliquez et glissez sur la toile pour déplacer la vue.");
                                ui.label("- Utilisez la molette pour zoomer, Ctrl + molette pour déplacer la vue.");
                                ui.label(
                                    "- Le clic molette permet aussi de naviguer à tout moment.",
                                );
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
                                ui.label("- Cliquez sur n'importe quelle zone de la toile pour prélever sa couleur exacte.");
                                ui.label(
                                    "- Après prélèvement, le pinceau est automatiquement réactivé.",
                                );
                            }
                            ActiveTool::BucketFill => {
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(18.0, 18.0),
                                        egui::Sense::hover(),
                                    );
                                    self.draw_icon(
                                        ui,
                                        Icon::PaintBucket,
                                        rect,
                                        egui::Color32::from_rgb(95, 175, 255),
                                    );
                                    ui.heading("Pot de peinture");
                                });
                                ui.separator();

                                ui.label("Tolérance de couleur :");
                                let mut tol_pct = self.flood_fill_settings.tolerance * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut tol_pct, 0.0..=100.0).suffix("%"))
                                    .changed()
                                {
                                    self.flood_fill_settings.tolerance = tol_pct / 100.0;
                                }

                                ui.add_space(8.0);
                                ui.label("Adoucissement des bords (Feather) :");
                                let mut feat_pct = self.flood_fill_settings.feather * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut feat_pct, 0.0..=20.0).suffix("%"))
                                    .changed()
                                {
                                    self.flood_fill_settings.feather = feat_pct / 100.0;
                                }

                                ui.add_space(8.0);
                                ui.label("Dilatation sous le trait (Expansion) :");
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.flood_fill_settings.expansion,
                                        0..=5,
                                    )
                                    .suffix(" px"),
                                );

                                ui.add_space(8.0);
                                ui.label("Opacité du remplissage :");
                                let mut opac_pct = self.flood_fill_settings.opacity * 100.0;
                                if ui
                                    .add(egui::Slider::new(&mut opac_pct, 1.0..=100.0).suffix("%"))
                                    .changed()
                                {
                                    self.flood_fill_settings.opacity = opac_pct / 100.0;
                                }

                                ui.add_space(8.0);
                                ui.checkbox(
                                    &mut self.flood_fill_settings.sample_all_layers,
                                    "Échantillonner tous les calques",
                                );

                                ui.add_space(14.0);
                                ui.separator();
                                ui.horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(14.0, 14.0),
                                        egui::Sense::hover(),
                                    );
                                    self.draw_icon(
                                        ui,
                                        Icon::Settings,
                                        rect,
                                        egui::Color32::from_rgb(180, 190, 205),
                                    );
                                    ui.label("Astuces :");
                                });
                                ui.label("- L'expansion (1-2 px) évite les contours blancs autour du trait.");
                                ui.label("- L'adoucissement fusionne avec l'anti-aliasing.");
                                ui.label("- Si une sélection est active, le remplissage reste confiné à celle-ci.");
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
                                let is_replace =
                                    self.selection_mode == crate::selection::SelectionMode::Replace;
                                let is_add =
                                    self.selection_mode == crate::selection::SelectionMode::Add;
                                let is_sub = self.selection_mode
                                    == crate::selection::SelectionMode::Subtract;

                                if ui
                                    .selectable_label(is_replace, "Remplacer (Nouveau)")
                                    .clicked()
                                {
                                    self.selection_mode = crate::selection::SelectionMode::Replace;
                                }
                                if ui.selectable_label(is_add, "+ Ajouter (Union)").clicked() {
                                    self.selection_mode = crate::selection::SelectionMode::Add;
                                }
                                if ui
                                    .selectable_label(is_sub, "- Soustraire (Différence)")
                                    .clicked()
                                {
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
                                            self.canvas.transform_session.flip_h =
                                                !self.canvas.transform_session.flip_h;
                                            self.canvas.needs_composite = true;
                                        }
                                        if ui.button("Miroir V").clicked() {
                                            self.canvas.transform_session.flip_v =
                                                !self.canvas.transform_session.flip_v;
                                            self.canvas.needs_composite = true;
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        if ui.button("-90 deg").clicked() {
                                            self.canvas.transform_session.angle -=
                                                std::f32::consts::FRAC_PI_2;
                                            self.canvas.needs_composite = true;
                                        }
                                        if ui.button("+90 deg").clicked() {
                                            self.canvas.transform_session.angle +=
                                                std::f32::consts::FRAC_PI_2;
                                            self.canvas.needs_composite = true;
                                        }
                                    });

                                    ui.add_space(8.0);
                                    let mut deg = self.canvas.transform_session.angle.to_degrees();
                                    ui.label("Angle précis :");
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut deg, -180.0..=180.0)
                                                .suffix(" deg"),
                                        )
                                        .changed()
                                    {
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
                            ActiveTool::Line | ActiveTool::Rectangle | ActiveTool::Ellipse => {
                                ui.heading(format!(
                                    "Outil {}",
                                    self.active_shape_kind()
                                        .map_or("?", |k| k.name())
                                        .to_lowercase()
                                ));
                                ui.separator();

                                if self.active_tool == ActiveTool::Line {
                                    ui.label("Clic : ajouter un sommet. Glisser : tracer le premier segment.");
                                    ui.label("Double-clic ou Entrée : valider. Échap : annuler.");
                                } else {
                                    ui.label(
                                        "Cliquez et glissez sur la toile pour tracer la forme.",
                                    );
                                    ui.label(
                                        "Le tracé est validé au relâchement et annulable (Ctrl+Z).",
                                    );
                                }
                                ui.label("Maj : carré/cercle. Alt : tracer depuis le centre. Maj+Alt : les deux.");
                                ui.add_space(8.0);

                                ui.checkbox(&mut self.shape_settings.filled, "Remplir la forme");
                                if !self.shape_settings.filled {
                                    ui.label("Épaisseur du contour :");
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.shape_settings.stroke_width,
                                            0.5..=64.0,
                                        )
                                        .suffix(" px"),
                                    );
                                    if self.active_tool == ActiveTool::Line {
                                        ui.horizontal(|ui| {
                                            ui.label("Extrémité :");
                                            egui::ComboBox::from_id_salt("line_cap")
                                                .selected_text(self.shape_settings.line_cap.name())
                                                .show_ui(ui, |ui| {
                                                    for cap in LineCap::ALL {
                                                        ui.selectable_value(
                                                            &mut self.shape_settings.line_cap,
                                                            cap,
                                                            cap.name(),
                                                        );
                                                    }
                                                });
                                        });
                                        ui.horizontal(|ui| {
                                            ui.label("Jonction :");
                                            egui::ComboBox::from_id_salt("line_join")
                                                .selected_text(self.shape_settings.line_join.name())
                                                .show_ui(ui, |ui| {
                                                    for join in LineJoin::ALL {
                                                        ui.selectable_value(
                                                            &mut self.shape_settings.line_join,
                                                            join,
                                                            join.name(),
                                                        );
                                                    }
                                                });
                                        });
                                    }
                                }

                                ui.add_space(8.0);
                                ui.label("Touche S : faire défiler les modes de symétrie.");
                            }
                        }
                    },
                );
                self.record_dock_panel(PanelId::Settings, settings_feedback, floating, open);
            }

            // Pinceau : fenêtre ancrable distincte du popup rapide (clic droit).
            let mut brush_feedback = None;
            if let Some(rect) = panel_rects.get(&PanelId::Brush).copied() {
                let floating_brush = self
                    .ui_layout
                    .panel(PanelId::Brush)
                    .is_some_and(|p| p.zone == DockZone::Floating);
                let mut brush_open = self
                    .ui_layout
                    .panel(PanelId::Brush)
                    .is_some_and(|panel| panel.open);
                brush_feedback = Self::show_dock_panel(
                    &ctx,
                    PanelId::Brush,
                    rect,
                    floating_brush,
                    self.dragging_panel != Some(PanelId::Brush),
                    &mut brush_open,
                    |ui| {
                        ui.label("Type de pinceau :");
                        ui.horizontal_wrapped(|ui| {
                            let presets = [
                                BrushType::Standard,
                                BrushType::Pencil,
                                BrushType::InkPen,
                                BrushType::Airbrush,
                                BrushType::Marker,
                            ];
                            for preset in presets {
                                let selected = self.brush_settings.brush_type == preset;
                                if ui.selectable_label(selected, preset.name()).clicked() {
                                    preset.apply_preset(&mut self.brush_settings);
                                    self.status_message = Some((
                                        format!("Pinceau sélectionné : {}", preset.name()),
                                        Instant::now(),
                                    ));
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label("Taille (diamètre) :");
                        ui.add(
                            egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                                .logarithmic(true)
                                .suffix(" px"),
                        );
                        ui.separator();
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
                        ui.checkbox(
                            &mut self.brush_settings.pressure_opacity,
                            "Pression -> Opacité",
                        );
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
                        ui.label("Clic droit sur la toile : réglages rapides.");
                    },
                );
                self.record_dock_panel(PanelId::Brush, brush_feedback, floating_brush, brush_open);
            }

            // Calques : panneau ancrable, flottant ou dans une zone latérale/basse.
            let mut layers_feedback = None;
            if let Some(rect) = panel_rects.get(&PanelId::Layers).copied() {
                let floating_layers = self
                    .ui_layout
                    .panel(PanelId::Layers)
                    .is_some_and(|p| p.zone == DockZone::Floating);
                let mut layers_open = self
                    .ui_layout
                    .panel(PanelId::Layers)
                    .is_some_and(|panel| panel.open);
                layers_feedback = Self::show_dock_panel(
                    &ctx,
                    PanelId::Layers,
                    rect,
                    floating_layers,
                    self.dragging_panel != Some(PanelId::Layers),
                    &mut layers_open,
                    |ui| {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.heading("Calques");
                            ui.label(format!("{}", self.canvas.layers.len()));
                        });
                        ui.label("Double-clic sur un nom pour le renommer.");
                        ui.separator();

                        let active = self.canvas.active_layer;
                        let num_layers = self.canvas.layers.len();
                        let icon_atlas = self.icon_texture.clone();
                        let thumbnails = self.thumbnails.textures.clone();
                        let selected_indices = self.canvas.selected_layer_indices();
                        let can_delete =
                            num_layers > 1 && selected_indices.iter().any(|idx| *idx > 0);
                        let can_up = selected_indices
                            .iter()
                            .any(|idx| *idx > 0 && *idx + 1 < num_layers);
                        let can_down = selected_indices.iter().any(|idx| *idx > 1);
                        let mut merge_down = false;
                        let mut flatten = false;
                        let mut clear_active = false;
                        let mut move_up_idx = None;
                        let mut move_down_idx = None;
                        let mut blend_mode_change = None;
                        let mut opacity_change = None;
                        let mut visibility_change = Vec::new();
                        let mut layer_selection_change = None;
                        let mut clip_toggle_idx = None;
                        let mut alpha_lock_change = None;
                        let mut mask_edit_change = None;
                        let mut rename_change = None;
                        let mut renaming = self.renaming_layer.take();
                        let mask_editing_idx = self.canvas.mask_edit_target();

                        ui.horizontal(|ui| {
                            if let Some(atlas) = &icon_atlas {
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::AddLayer,
                                    "Nouveau calque",
                                    false,
                                    true,
                                ) {
                                    self.add_new_layer(device, queue);
                                }
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::DuplicateLayer,
                                    "Dupliquer le calque actif",
                                    false,
                                    true,
                                ) {
                                    self.duplicate_active_layer(device, queue);
                                }
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::DeleteLayer,
                                    "Supprimer les calques selectionnés",
                                    false,
                                    can_delete,
                                ) {
                                    self.remove_selected_layers();
                                }
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::ClearLayer,
                                    "Effacer les calques selectionnés",
                                    false,
                                    true,
                                ) {
                                    clear_active = true;
                                }
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::LayerUp,
                                    "Monter les calques selectionnés",
                                    false,
                                    can_up,
                                ) {
                                    move_up_idx = Some(active);
                                }
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    Icon::LayerDown,
                                    "Descendre les calques selectionnés",
                                    false,
                                    can_down,
                                ) {
                                    move_down_idx = Some(active);
                                }
                            }
                            if ui
                                .button("Fusionner")
                                .on_hover_text("Fusionner vers le calque inferieur")
                                .clicked()
                            {
                                merge_down = true;
                            }
                            if ui.button("Aplatir").clicked() {
                                flatten = true;
                            }
                        });

                        if let Some(layer) = self.canvas.layers.get_mut(active) {
                            ui.separator();
                            ui.horizontal(|ui| {
                                ui.label("Mode");
                                let mut current_mode = layer.blend_mode;
                                egui::ComboBox::from_id_salt(format!("blend_mode_{}", layer.id))
                                    .selected_text(current_mode.as_str())
                                    .show_ui(ui, |ui| {
                                        for mode in BlendMode::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut current_mode,
                                                    mode,
                                                    mode.as_str(),
                                                )
                                                .changed()
                                            {
                                                blend_mode_change =
                                                    Some((active, layer.blend_mode, current_mode));
                                            }
                                        }
                                    });
                                ui.label("Opacite");
                                let mut op = layer.opacity;
                                let slider_resp =
                                    ui.add(egui::Slider::new(&mut op, 0.0..=1.0).custom_formatter(
                                        |value, _| format!("{:.0} %", value * 100.0),
                                    ));
                                if slider_resp.drag_started() {
                                    self.slider_initial_opacity = Some((active, layer.opacity));
                                }
                                if slider_resp.changed() {
                                    let old_op = self
                                        .slider_initial_opacity
                                        .filter(|(idx, _)| *idx == active)
                                        .map(|(_, value)| value)
                                        .unwrap_or(layer.opacity);
                                    self.slider_initial_opacity = Some((active, old_op));
                                    layer.set_opacity(queue, op);
                                    self.canvas.needs_composite = true;
                                }
                                let committed = slider_resp.drag_stopped()
                                    || (slider_resp.changed() && !slider_resp.dragged());
                                if committed
                                    && let Some((idx, old_op)) = self.slider_initial_opacity.take()
                                    && idx == active
                                    && (old_op - op).abs() > 1e-4
                                {
                                    opacity_change = Some((idx, old_op, op));
                                }
                            });
                            ui.horizontal(|ui| {
                                let mut visible = layer.visible;
                                if let Some(atlas) = &icon_atlas {
                                    let icon = if visible { Icon::Eye } else { Icon::EyeOff };
                                    if icon_button_from_atlas(
                                        ui,
                                        atlas,
                                        icon,
                                        "Afficher ou masquer le calque",
                                        false,
                                        true,
                                    ) {
                                        visibility_change.push((active, visible, !visible));
                                        visible = !visible;
                                    }
                                }
                                layer.visible = visible;

                                let locked = layer.alpha_locked;
                                if ui
                                    .add(egui::Button::new("A").selected(locked))
                                    .on_hover_text("Verrouiller l'alpha existant")
                                    .clicked()
                                {
                                    alpha_lock_change = Some((active, !locked));
                                }
                                let clipping = layer.clipping;
                                if ui
                                    .add(egui::Button::new("C").selected(clipping))
                                    .on_hover_text("Ecreter avec le calque inferieur direct")
                                    .clicked()
                                {
                                    clip_toggle_idx = Some(active);
                                }
                                let has_mask = layer.mask_cpu.is_some();
                                let is_editing = mask_editing_idx == Some(active);
                                if ui
                                    .add_enabled(
                                        has_mask || !is_editing,
                                        egui::Button::new("M").selected(is_editing),
                                    )
                                    .on_hover_text("Ajouter ou editer le masque 8 bits")
                                    .clicked()
                                {
                                    mask_edit_change = Some((active, !is_editing));
                                }
                            });
                        }
                        ui.separator();

                        let list_height = (ui.available_height() - 160.0).clamp(120.0, 360.0);
                        egui::ScrollArea::vertical()
                        .id_salt("layers_list_scroll")
                        .auto_shrink([false, false])
                        .max_height(list_height)
                        .show(ui, |ui| {
                            for idx in (0..num_layers).rev() {
                                let is_selected = self.canvas.is_layer_selected(idx);
                                let is_background = idx == 0;
                                let layer = &self.canvas.layers[idx];

                                ui.horizontal(|ui| {
                                    paint_thumbnail(ui, thumbnails.get(&layer.id));

                                    if let Some(atlas) = &icon_atlas {
                                        let icon = if layer.visible {
                                            Icon::Eye
                                        } else {
                                            Icon::EyeOff
                                        };
                                        if icon_button_from_atlas(
                                            ui,
                                            atlas,
                                            icon,
                                            "Afficher ou masquer le calque",
                                            false,
                                            true,
                                        ) {
                                            if self.canvas.is_layer_selected(idx) {
                                                for other in self.canvas.selected_layer_indices() {
                                                    let old = self.canvas.layers[other].visible;
                                                    visibility_change.push((other, old, !old));
                                                }
                                            } else {
                                                visibility_change
                                                    .push((idx, layer.visible, !layer.visible));
                                            }
                                        }
                                    }

                                    let is_renaming =
                                        renaming.as_ref().is_some_and(|(target, _)| *target == idx);
                                    if is_renaming {
                                        if let Some((_, name)) = renaming.as_mut() {
                                            let response = ui.text_edit_singleline(name);
                                            let commit = is_committed(&response, ui);
                                            let cancel = ui.input(|input| {
                                                input.key_pressed(egui::Key::Escape)
                                            });
                                            if commit {
                                                rename_change = Some((idx, name.clone()));
                                            }
                                            if commit || cancel {
                                                renaming = None;
                                            }
                                        }
                                    } else {
                                        let display_title = if is_background {
                                            format!("{} (Fond)", layer.name)
                                        } else {
                                            layer.name.clone()
                                        };
                                        let (shift_held, alt_held) = ui.input(|input| {
                                            (input.modifiers.shift, input.modifiers.alt)
                                        });
                                        let response = ui
                                            .selectable_label(is_selected, display_title)
                                            .on_hover_text(
                                                "Maj+clic : ajouter/retirer de la selection. Alt+clic : ecretrage",
                                            );
                                        if response.clicked() {
                                            if alt_held && !is_background {
                                                clip_toggle_idx = Some(idx);
                                            } else {
                                                layer_selection_change = Some((idx, shift_held));
                                            }
                                        }
                                        if response.double_clicked() {
                                            renaming = Some((idx, layer.name.clone()));
                                        }
                                    }

                                    if layer.alpha_locked {
                                        ui.label(
                                            egui::RichText::new("A")
                                                .small()
                                                .color(egui::Color32::from_rgb(255, 192, 92)),
                                        )
                                        .on_hover_text("Alpha verrouille");
                                    }
                                    if layer.clipping {
                                        ui.label(
                                            egui::RichText::new("C")
                                                .small()
                                                .color(egui::Color32::from_rgb(120, 200, 255)),
                                        )
                                        .on_hover_text("Ecritage vers le bas");
                                    }
                                    if layer.mask_cpu.is_some() {
                                        let badge = if mask_editing_idx == Some(idx) {
                                            egui::RichText::new("M*")
                                                .small()
                                                .color(egui::Color32::from_rgb(180, 140, 255))
                                        } else {
                                            egui::RichText::new("M")
                                                .small()
                                                .color(egui::Color32::from_rgb(150, 150, 170))
                                        };
                                        ui.label(badge).on_hover_text("Masque 8 bits");
                                    }

                                    if !is_background && let Some(atlas) = &icon_atlas {
                                        if icon_button_from_atlas(
                                            ui,
                                            atlas,
                                            Icon::LayerUp,
                                            "Monter le calque",
                                            false,
                                            idx + 1 < num_layers,
                                        ) {
                                            move_up_idx = Some(idx);
                                        }
                                        if icon_button_from_atlas(
                                            ui,
                                            atlas,
                                            Icon::LayerDown,
                                            "Descendre le calque",
                                            false,
                                            idx > 1,
                                        ) {
                                            move_down_idx = Some(idx);
                                        }
                                    }
                                });
                            }
                        });

                        if let Some((idx, additive)) = layer_selection_change {
                            let prev = self.canvas.selection_snapshot();
                            if additive {
                                self.canvas.toggle_layer_selection(idx);
                            } else {
                                self.canvas.select_layer_only(idx);
                            }
                            let next = self.canvas.selection_snapshot();
                            self.canvas.push_layer_selection_change(prev, next);
                            // `restore_layer_selection_ids` choisit le plus petit ID
                            // comme actif ; on conserve le calque réellement cliqué.
                            if self.canvas.is_layer_selected(idx) {
                                self.canvas.active_layer = idx;
                            }
                        }
                        let mut visibility_actions = Vec::new();
                        for (idx, old_visible, new_visible) in visibility_change {
                            if old_visible == new_visible {
                                continue;
                            }
                            if let Some(layer) = self.canvas.layers.get_mut(idx) {
                                layer.visible = new_visible;
                            }
                            self.canvas.needs_composite = true;
                            visibility_actions.push(
                                crate::canvas::UndoAction::LayerVisibilityChanged {
                                    layer_idx: idx,
                                    old_visible,
                                    new_visible,
                                },
                            );
                        }
                        self.canvas.push_batch(visibility_actions);
                        if move_up_idx.is_some() {
                            self.move_selected_layers(true);
                        }
                        if move_down_idx.is_some() {
                            self.move_selected_layers(false);
                        }
                        self.renaming_layer = renaming;
                        if let Some((idx, new_name)) = rename_change {
                            self.rename_layer(idx, new_name);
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
                        if let Some(idx) = clip_toggle_idx {
                            self.toggle_clipping_for_selected(queue, idx);
                        }
                        if let Some((_, locked)) = alpha_lock_change {
                            self.set_alpha_lock_for_selected(locked);
                        }
                        if let Some((idx, enabled)) = mask_edit_change {
                            self.canvas.set_mask_editing(device, queue, idx, enabled);
                        }
                        if merge_down {
                            self.merge_active_layer_down(device, queue);
                        }
                        if flatten {
                            self.flatten_layers(device, queue);
                        }
                        if clear_active {
                            self.clear_selected_layers(device, queue);
                        }

                        ui.add_space(10.0);
                        ui.separator();

                        // Historique visible : 100 actions max, cliquables pour sauter
                        // directement à l'état correspondant (undo ou redo). La zone
                        // de défilement occupe toute la hauteur restante du panneau.
                        ui.add_space(14.0);
                        ui.separator();
                        ui.heading("Historique");
                        let current_state = self.canvas.history_current_index();
                        let entries = self.canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
                        let total_states = self.canvas.history_state_count();
                        let history_atlas = self.icon_texture.clone();
                        let mut jump_target = None;
                        ui.label(format!("État {current_state} / {total_states}"));
                        egui::ScrollArea::vertical()
                            .id_salt("history_scroll")
                            .auto_shrink([false, false])
                            .min_scrolled_height(120.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(atlas) = &history_atlas {
                                        ui.add(
                                            egui::Image::new(atlas)
                                                .uv(Icon::NewFile.uv())
                                                .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                                .tint(egui::Color32::from_rgb(176, 184, 200)),
                                        );
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new("État initial")
                                                .selected(current_state == 0)
                                                .min_size(egui::vec2(160.0, 22.0)),
                                        )
                                        .clicked()
                                        && current_state != 0
                                    {
                                        jump_target = Some(0);
                                    }
                                });
                                for entry in entries {
                                    ui.horizontal(|ui| {
                                        if let Some(atlas) = &history_atlas {
                                            ui.add(
                                                egui::Image::new(atlas)
                                                    .uv(entry.icon.uv())
                                                    .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                                    .tint(egui::Color32::from_rgb(176, 184, 200)),
                                            );
                                        }
                                        let prefix = if entry.is_redo { "R: " } else { "U: " };
                                        let label = format!("{prefix}{}", entry.label);
                                        if ui
                                            .add(
                                                egui::Button::new(label)
                                                    .selected(entry.state_index == current_state)
                                                    .min_size(egui::vec2(160.0, 22.0)),
                                            )
                                            .on_hover_text(format!(
                                                "Aller à l'état {} ({} action{})",
                                                entry.state_index,
                                                entry.state_index,
                                                if entry.state_index > 1 { "s" } else { "" }
                                            ))
                                            .clicked()
                                            && entry.state_index != current_state
                                        {
                                            jump_target = Some(entry.state_index);
                                        }
                                    });
                                }
                            });
                        if let Some(target) = jump_target {
                            self.jump_history(device, queue, target);
                        }
                    },
                );
                self.record_dock_panel(
                    PanelId::Layers,
                    layers_feedback,
                    floating_layers,
                    layers_open,
                );
            }

            // Glisser-déposer : une fenêtre déplacée change de zone à la
            // libération du bouton. L'aperçu suit le pointeur pendant le drag.
            let feedbacks = [
                (PanelId::Color, color_feedback),
                (PanelId::Settings, settings_feedback),
                (PanelId::Layers, layers_feedback),
                (PanelId::Brush, brush_feedback),
            ];
            let mut drop_request = None;
            let pointer = ctx.input(|input| input.pointer.latest_pos());
            let active_drag = feedbacks
                .iter()
                .find(|(_, feedback)| feedback.as_ref().is_some_and(|feedback| feedback.dragged))
                .map(|(id, _)| *id);
            for (id, feedback) in feedbacks
                .into_iter()
                .filter_map(|(id, feedback)| feedback.map(|feedback| (id, feedback)))
            {
                if feedback.drag_stopped
                    && let Some(pos) = feedback.pointer
                {
                    let zone =
                        self.ui_layout
                            .drop_zone(pos, screen_rect, nav_height, tool_dock_width);
                    let index = if zone == DockZone::Floating {
                        None
                    } else {
                        self.drop_index(zone, pos)
                    };
                    drop_request = Some((
                        id,
                        zone,
                        index,
                        pos,
                        feedback.rect.min,
                        feedback.rect.size(),
                    ));
                }
                if feedback.dragged
                    && !feedback.drag_stopped
                    && let Some(pos) = feedback.pointer
                {
                    let zone =
                        self.ui_layout
                            .drop_zone(pos, screen_rect, nav_height, tool_dock_width);
                    let preview_rect = match zone {
                        DockZone::Left => zone_rects[0],
                        DockZone::Right => zone_rects[1],
                        DockZone::Bottom => zone_rects[2],
                        DockZone::Floating => screen_rect,
                    };
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::unique("dock_drop_preview"),
                    ));
                    painter.rect_filled(
                        preview_rect,
                        4.0,
                        egui::Color32::from_rgba_premultiplied(70, 130, 230, 45),
                    );
                    painter.rect_stroke(
                        preview_rect,
                        4.0,
                        egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 160, 255)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            if let Some((id, zone, index, _, window_pos, size)) = drop_request {
                if zone == DockZone::Bottom && self.ui_layout.bottom_height <= 0.0 {
                    self.ui_layout.bottom_height = MIN_BOTTOM_HEIGHT;
                }
                self.ui_layout.move_or_swap(id, zone, index);
                if zone == DockZone::Floating
                    && let Some(panel) = self.ui_layout.panel_mut(id)
                {
                    // Conserve la position visuelle du relachement : le panneau
                    // ne doit pas sauter sous le pointeur au changement de mode.
                    panel.floating_pos = Some([window_pos.x, window_pos.y]);
                    panel.floating_size = Some([size.x, size.y]);
                }
                self.save_layout();
            }
            // Conserve le geste une image de plus pour ne pas rapatrier la
            // fenetre a son ancienne position sur l'image du relachement.
            self.dragging_panel = active_drag;

            // Poignées de redimensionnement des zones ancrées.
            let mut pending_resize = Vec::new();
            for (zone, handle_rect) in [
                (DockZone::Left, zone_rects[0]),
                (DockZone::Right, zone_rects[1]),
                (DockZone::Bottom, zone_rects[2]),
            ] {
                let has_panel = self
                    .ui_layout
                    .panels_in_zone(zone)
                    .iter()
                    .any(|id| self.ui_layout.panel(*id).is_some_and(|p| p.open));
                if !has_panel || !handle_rect.is_positive() {
                    continue;
                }
                let handle = if zone == DockZone::Bottom {
                    egui::Rect::from_min_max(
                        egui::pos2(handle_rect.left(), handle_rect.top() - 4.0),
                        egui::pos2(handle_rect.right(), handle_rect.top() + 2.0),
                    )
                } else {
                    let edge = if zone == DockZone::Left {
                        handle_rect.right()
                    } else {
                        handle_rect.left()
                    };
                    egui::Rect::from_min_max(
                        egui::pos2(edge - 3.0, handle_rect.top()),
                        egui::pos2(edge + 3.0, handle_rect.bottom()),
                    )
                };
                let response = egui::Area::new(egui::Id::unique(("dock_resize", zone.as_str())))
                    .fixed_pos(handle.min)
                    .movable(false)
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(handle.size(), egui::Sense::drag());
                        ui.painter().rect_filled(
                            rect,
                            2.0,
                            egui::Color32::from_rgba_premultiplied(90, 150, 235, 120),
                        );
                        response
                    });
                let drag_resp = response.inner;
                if drag_resp.dragged()
                    && let Some(pos) = pointer
                {
                    let size = match zone {
                        DockZone::Left => pos.x - handle_rect.left(),
                        DockZone::Right => handle_rect.right() - pos.x,
                        DockZone::Bottom => handle_rect.bottom() - pos.y,
                        DockZone::Floating => 0.0,
                    };
                    pending_resize.push((zone, size));
                }
            }
            if !pending_resize.is_empty() {
                for (zone, size) in pending_resize {
                    self.ui_layout.resize_zone(zone, size);
                }
                self.save_layout();
            }

            // Rafraîchit les zones après un éventuel dépôt/redimensionnement.
            zone_rects = self.ui_layout.zone_rects(
                screen_rect,
                nav_height,
                tool_dock_width,
                egui::vec2(320.0, 240.0),
            );
        }

        // Calcul précis du viewport central délimité par les zones ancrées.
        let viewport_rect = if self.ui_visible {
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

        // 0b. Guides de symetrie : axes d'invariance du mode courant.
        if self.show_symmetry_guides {
            let guide_color = egui::Color32::from_rgba_premultiplied(110, 190, 255, 130);
            for (start, end) in self
                .symmetry_settings
                .mode
                .guide_segments(self.canvas.width, self.canvas.height)
            {
                let p0 = self.canvas.canvas_to_egui_point(
                    start,
                    physical_screen_size,
                    self.pan,
                    self.zoom,
                    ppp,
                );
                let p1 = self.canvas.canvas_to_egui_point(
                    end,
                    physical_screen_size,
                    self.pan,
                    self.zoom,
                    ppp,
                );
                content_painter.line_segment([p0, p1], egui::Stroke::new(1.0, guide_color));
            }
        }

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

        // 2b. Aperçu des formes géométriques en cours de clic-glisser.
        if let (Some(start), Some(curr)) = (self.shape_start, self.shape_current) {
            let (start, curr) =
                constrain_shape_endpoints(start, curr, self.input_modifiers.shape());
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
            let stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 205, 90));
            match self.active_shape_kind() {
                Some(ShapeKind::Line) => {
                    let preview_width =
                        (self.shape_settings.stroke_width * self.zoom).clamp(1.0, 64.0);
                    let preview_stroke =
                        egui::Stroke::new(preview_width, egui::Color32::from_rgb(255, 205, 90));
                    let mut points: Vec<egui::Pos2> = self
                        .polyline_points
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
                    if points.is_empty() {
                        points.push(sc_start);
                    }
                    points.push(sc_curr);
                    for pair in points.windows(2) {
                        content_painter.line_segment([pair[0], pair[1]], preview_stroke);
                    }
                }
                Some(ShapeKind::Rectangle) => {
                    let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
                    if self.shape_settings.filled {
                        content_painter.rect_filled(
                            rect,
                            0.0,
                            egui::Color32::from_rgba_unmultiplied(255, 205, 90, 70),
                        );
                    }
                    content_painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
                }
                Some(ShapeKind::Ellipse) => {
                    let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
                    let center = rect.center();
                    let rx = rect.width() * 0.5;
                    let ry = rect.height() * 0.5;
                    let points: Vec<egui::Pos2> = (0..=64)
                        .map(|i| {
                            let theta = std::f32::consts::TAU * i as f32 / 64.0;
                            egui::pos2(center.x + rx * theta.cos(), center.y + ry * theta.sin())
                        })
                        .collect();
                    for pair in points.windows(2) {
                        content_painter.line_segment([pair[0], pair[1]], stroke);
                    }
                }
                None => {}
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

        // 5. Pilule HUD d'informations, de statut et de performance en bas du canevas
        if self.ui_visible && self.hud_visible && canvas_content_rect.width() > 320.0 {
            render_canvas_hud_pill(root_ui, canvas_content_rect, self);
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

        // Modale de personnalisation des raccourcis : capture de la prochaine touche.
        if self.shortcut_dialog.open {
            let capturing_action = self.shortcut_dialog.capturing;
            let events: Vec<(egui::Key, egui::Modifiers)> = if capturing_action.is_some() {
                root_ui.ctx().input(|i| {
                    i.events
                        .iter()
                        .filter_map(|event| match event {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                modifiers,
                                ..
                            } => Some((*key, *modifiers)),
                            _ => None,
                        })
                        .collect()
                })
            } else {
                Vec::new()
            };

            let mut close_shortcuts = false;
            let response =
                egui::Modal::new(egui::Id::unique("shortcuts_modal")).show(root_ui.ctx(), |ui| {
                    ui.set_width(520.0);
                    ui.set_max_height(
                        ui.input(|i| {
                            i.raw
                                .screen_rect
                                .map_or(ui.clip_rect().height(), |r| r.height())
                        }) - 80.0,
                    );
                    ui.heading("Raccourcis personnalisables");
                    ui.separator();

                    if let (Some(action), Some((key, modifiers))) =
                        (capturing_action, events.first())
                    {
                        if *key == egui::Key::Escape
                            && !modifiers.ctrl
                            && !modifiers.shift
                            && !modifiers.alt
                        {
                            self.shortcut_dialog.capturing = None;
                            self.shortcut_dialog.message = Some("Capture annulée.".to_string());
                        } else {
                            let shortcut = crate::shortcuts::Shortcut::from_egui(*key, modifiers);
                            let reserved = shortcut.is_reserved()
                                || ShortcutKey::from_egui(*key).as_str() == "Alt";
                            if reserved {
                                self.shortcut_dialog.message =
                                    Some("Tab et Alt sont réservés au niveau fenêtre.".to_string());
                            } else if let Some(conflict) =
                                self.shortcuts.conflict_with(action, &shortcut)
                            {
                                self.shortcut_dialog.message =
                                    Some(format!("Conflit avec \"{}\".", conflict.label()));
                            } else if let Err(conflict) = self.shortcuts.set(action, shortcut) {
                                self.shortcut_dialog.message =
                                    Some(format!("Conflit avec \"{}\".", conflict.label()));
                            } else {
                                match self.shortcuts.save() {
                                    Ok(()) => {
                                        self.shortcut_dialog.message = Some(format!(
                                            "Raccourci enregistré pour \"{}\".",
                                            action.label()
                                        ))
                                    }
                                    Err(error) => self.shortcut_dialog.message = Some(error),
                                }
                                self.shortcut_dialog.capturing = None;
                            }
                        }
                    }

                    if let Some(message) = &self.shortcut_dialog.message {
                        ui.label(
                            egui::RichText::new(message)
                                .color(egui::Color32::from_rgb(255, 205, 90)),
                        );
                    }

                    if let Some(action) = capturing_action {
                        ui.label(format!(
                            "Appuyez sur une touche pour \"{}\" (Échap pour annuler)...",
                            action.label()
                        ));
                    }

                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            egui::Grid::new("shortcut_bindings_grid")
                                .num_columns(2)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    for action in ShortcutAction::ALL {
                                        let binding = self
                                            .shortcuts
                                            .shortcut(action)
                                            .map_or_else(|| "-".to_string(), |s| s.label());
                                        ui.label(action.label());
                                        let button = egui::Button::new(binding).selected(
                                            self.shortcut_dialog.capturing == Some(action),
                                        );
                                        if ui.add(button).clicked() {
                                            self.shortcut_dialog.capturing = Some(action);
                                            self.shortcut_dialog.message = None;
                                        }
                                        ui.end_row();
                                    }
                                });
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Réinitialiser").clicked() {
                            self.shortcuts.reset();
                            let _ = self.shortcuts.save();
                            self.shortcut_dialog.capturing = None;
                            self.shortcut_dialog.message =
                                Some("Valeurs par défaut restaurées.".to_string());
                        }
                        if ui.button("Fermer").clicked() {
                            close_shortcuts = true;
                        }
                    });
                });
            if response.should_close() {
                close_shortcuts = true;
            }
            if close_shortcuts {
                self.shortcut_dialog.open = false;
                self.shortcut_dialog.capturing = None;
                self.shortcut_dialog.message = None;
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

        // Récupération d'un autosave plus récent que le dernier .agd (démarrage).
        if self.recovery_candidate.is_some() {
            let recovery_atlas = self.icon_texture.clone();
            let autosave_display = self
                .recovery_candidate
                .as_ref()
                .map(|c| c.autosave_path.display().to_string())
                .unwrap_or_default();
            let mut recover = false;
            let mut dismiss = false;
            let response =
                egui::Modal::new(egui::Id::unique("autosave_recovery_modal")).show(
                    root_ui.ctx(),
                    |ui| {
                        ui.set_width(460.0);
                        ui.horizontal(|ui| {
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Save.uv())
                                        .fit_to_exact_size(egui::vec2(26.0, 26.0))
                                        .tint(egui::Color32::from_rgb(95, 190, 255)),
                                );
                            }
                            ui.heading("Récupérer l'autosave ?");
                        });
                        ui.add_space(8.0);
                        ui.label(format!(
                            "Un autosave plus récent que le dernier projet enregistré a été détecté : {autosave_display}"
                        ));
                        ui.label(
                            "Calques, masques et écrêtage seront restaurés. Le document restera à enregistrer explicitement.",
                        );
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Validate.uv())
                                        .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                        .tint(egui::Color32::from_rgb(80, 200, 120)),
                                );
                            }
                            if ui.button(egui::RichText::new("Récupérer").strong()).clicked() {
                                recover = true;
                            }
                            ui.add_space(8.0);
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Cancel.uv())
                                        .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                        .tint(egui::Color32::from_rgb(200, 110, 110)),
                                );
                            }
                            if ui.button("Ignorer").clicked() {
                                dismiss = true;
                            }
                        });
                    },
                );
            if response.should_close() {
                dismiss = true;
            }
            if recover {
                self.accept_recovery(device, queue);
            } else if dismiss {
                self.dismiss_recovery();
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

        // Volet flottant basculé par clic droit, dessiné en dernier pour rester au-dessus.
        self.brush_popup_ui(&ctx, ppp);

        // Changer d'outil abandonne une polyligne incomplète.
        if self.active_tool != ActiveTool::Line && !self.polyline_points.is_empty() {
            self.clear_polyline();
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

/// Rendu d'une pilule HUD moderne et semi-transparente en bas du canevas.
///
/// Tous les pictogrammes proviennent de l'atlas procédural : aucune emoji,
/// aucun glyphe texte. Les métriques sont lues dans le ring buffer `PerfStats`.
fn render_canvas_hud_pill(
    root_ui: &mut egui::Ui,
    canvas_content_rect: egui::Rect,
    app: &DrawingApp,
) {
    let cur_canvas = app.canvas.screen_to_canvas(
        app.cursor_screen_pos,
        app.physical_screen_size,
        app.pan,
        app.zoom,
    );
    let is_inside_canvas = cur_canvas[0] >= 0.0
        && cur_canvas[0] < app.canvas.width as f32
        && cur_canvas[1] >= 0.0
        && cur_canvas[1] < app.canvas.height as f32;

    let (tool_icon, tool_name) = match app.active_tool {
        ActiveTool::Brush => (Icon::Brush, "Pinceau"),
        ActiveTool::Eraser => (Icon::Eraser, "Gomme"),
        ActiveTool::BucketFill => (Icon::PaintBucket, "Remplir"),
        ActiveTool::Pipette => (Icon::Pipette, "Pipette"),
        ActiveTool::Pan => (Icon::Pan, "Vue"),
        ActiveTool::RectSelection => (Icon::SelectRect, "Rectangle"),
        ActiveTool::LassoSelection => (Icon::Lasso, "Lasso"),
        ActiveTool::Transform => (Icon::Transform, "Transf."),
        ActiveTool::Line => (Icon::Line, "Ligne"),
        ActiveTool::Rectangle => (Icon::Rectangle, "Rectangle"),
        ActiveTool::Ellipse => (Icon::Ellipse, "Ellipse"),
    };

    let accent = egui::Color32::from_rgb(95, 175, 255);
    let muted = egui::Color32::from_rgb(176, 184, 200);
    let separator = egui::Color32::from_rgb(60, 65, 75);
    let icon_color = egui::Color32::from_rgb(120, 210, 255);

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
        .inner_margin(egui::Margin::symmetric(12, 6));

    let paint_icon = |ui: &mut egui::Ui, icon: Icon, color: egui::Color32| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        app.draw_icon(ui, icon, rect, color);
    };

    egui::Area::new(egui::Id::unique("canvas_hud_pill"))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(hud_pos)
        .show(root_ui.ctx(), |ui| {
            hud_frame.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 2.0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        paint_icon(ui, tool_icon, accent);
                        ui.colored_label(accent, tool_name);
                        ui.colored_label(separator, "|");

                        if is_inside_canvas {
                            ui.monospace(format!(
                                "X:{:<4.0} Y:{:<4.0}",
                                cur_canvas[0], cur_canvas[1]
                            ));
                        } else {
                            ui.label(format!("{} x {} px", app.canvas.width, app.canvas.height));
                        }
                        ui.colored_label(separator, "|");
                        ui.monospace(format!("{:.0}%", app.zoom * 100.0));

                        if app.last_pressure > 0.01 {
                            ui.colored_label(separator, "|");
                            ui.monospace(format!("Pen: {:.0}%", app.last_pressure * 100.0));
                        }
                        if let Some(idx) = app.canvas.mask_edit_target() {
                            ui.colored_label(separator, "|");
                            ui.colored_label(
                                egui::Color32::from_rgb(120, 210, 160),
                                format!("Masque C{idx}"),
                            );
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        paint_icon(ui, Icon::Performance, icon_color);
                        ui.monospace(format!(
                            "frame méd {:.1} ms | p95 {:.1} ms | poll GPU {:.2} ms",
                            app.perf.median_ms(),
                            app.perf.p95_ms(),
                            app.perf.gpu_poll_ms(),
                        ));
                        ui.colored_label(separator, "|");
                        paint_icon(ui, Icon::Brush, muted);
                        ui.monospace(format!("{} dabs/frame", app.perf.dabs_last_frame()));
                        ui.colored_label(separator, "|");
                        paint_icon(ui, Icon::Undo, muted);
                        ui.monospace(app.canvas.undo_stack.len().to_string());
                        paint_icon(ui, Icon::Redo, muted);
                        ui.monospace(app.canvas.redo_stack.len().to_string());
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        ui.monospace(format!(
                            "p95 phases : dabs {:.2} | autosave {:.2} | composite {:.2} | ui {:.2} | rendu {:.2} | present {:.2} | poll {:.2} ms",
                            app.perf.dabs_p95_ms(),
                            app.perf.autosave_p95_ms(),
                            app.perf.composite_p95_ms(),
                            app.perf.ui_p95_ms(),
                            app.perf.render_p95_ms(),
                            app.perf.present_p95_ms(),
                            app.perf.poll_p95_ms(),
                        ));
                    });

                    if let Some((msg, time)) = &app.status_message
                        && time.elapsed().as_secs() < 4
                    {
                        ui.horizontal(|ui| {
                            paint_icon(ui, Icon::Validate, egui::Color32::from_rgb(80, 200, 120));
                            ui.colored_label(egui::Color32::from_rgb(80, 200, 120), msg);
                        });
                    }
                });
            });
        });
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

#[cfg(test)]
mod dock_window_tests {
    use super::*;

    fn input(screen: egui::Rect, events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        }
    }

    /// Un glisser de la barre de titre doit etre visible par le code qui
    /// decide du changement de zone, sinon les fenetres ne sont pas ancrables.
    #[test]
    fn title_bar_drag_is_reported_to_the_docking_code() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let rect = egui::Rect::from_min_size(egui::pos2(60.0, 40.0), egui::vec2(220.0, 300.0));
        let title = egui::pos2(rect.min.x + 80.0, rect.min.y + 12.0);

        // La premiere image d'une fenetre est une passe de dimensionnement :
        // ses widgets ne participent pas encore au test de collision.
        let mut steps = vec![
            vec![egui::Event::PointerMoved(title)],
            vec![egui::Event::PointerMoved(title)],
        ];
        steps.push(vec![egui::Event::PointerButton {
            pos: title,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        for step in 1..=4 {
            steps.push(vec![egui::Event::PointerMoved(
                title + egui::vec2(30.0 * step as f32, 0.0),
            )]);
        }
        steps.push(vec![egui::Event::PointerButton {
            pos: title + egui::vec2(120.0, 0.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);

        let mut open = true;
        let mut dragging = false;
        let mut dragged = false;
        let mut stopped = false;
        let mut last_rect = rect;
        for events in steps {
            let sync_pos = !dragging;
            let mut output = ctx.run_ui(input(screen, events), |_| {
                if let Some(feedback) = DrawingApp::show_dock_panel(
                    &ctx,
                    PanelId::Color,
                    rect,
                    false,
                    sync_pos,
                    &mut open,
                    |ui| {
                        ui.label("contenu de test");
                    },
                ) {
                    dragged |= feedback.dragged;
                    stopped |= feedback.drag_stopped;
                    last_rect = feedback.rect;
                    dragging = feedback.dragged;
                }
            });
            output.textures_delta.clear();
        }

        assert!(
            dragged,
            "le glisser sur la barre de titre doit etre signale au code d'ancrage"
        );
        assert!(stopped, "le relachement doit etre signale");
        assert!(
            (last_rect.size() - rect.size()).length() < 2.0,
            "un panneau ancre doit remplir son rectangle"
        );
        assert!(
            last_rect.min.x > rect.min.x + 50.0,
            "la fenetre doit suivre le pointeur pendant le glisser"
        );
    }

    /// Une fenetre flottante ne doit pas additionner le delta total a une
    /// position deja deplacee, sinon elle s'enfuit hors de l'ecran.
    #[test]
    fn floating_drag_follows_pointer_without_acceleration() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let rect = egui::Rect::from_min_size(egui::pos2(340.0, 160.0), egui::vec2(380.0, 300.0));
        let title = egui::pos2(rect.min.x + 80.0, rect.min.y + 12.0);

        let mut steps = vec![
            vec![egui::Event::PointerMoved(title)],
            vec![egui::Event::PointerMoved(title)],
        ];
        steps.push(vec![egui::Event::PointerButton {
            pos: title,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }]);
        for step in 1..=4 {
            steps.push(vec![egui::Event::PointerMoved(
                title + egui::vec2(30.0 * step as f32, 0.0),
            )]);
        }
        steps.push(vec![egui::Event::PointerButton {
            pos: title + egui::vec2(120.0, 0.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }]);

        let mut open = true;
        let mut dragging = false;
        let mut last_rect = rect;
        for events in steps {
            let sync_pos = !dragging;
            let mut output = ctx.run_ui(input(screen, events), |_| {
                if let Some(feedback) = DrawingApp::show_dock_panel(
                    &ctx,
                    PanelId::Brush,
                    rect,
                    true,
                    sync_pos,
                    &mut open,
                    |ui| {
                        ui.label("pinceau");
                    },
                ) {
                    last_rect = feedback.rect;
                    dragging = feedback.dragged;
                }
            });
            output.textures_delta.clear();
        }

        let travelled = last_rect.min.x - rect.min.x;
        assert!(
            (travelled - 120.0).abs() < 12.0,
            "la fenetre flottante doit suivre le pointeur sans accelerer, debordement : {travelled}"
        );
    }

    /// Le glisser de la fenetre ne doit pas voler les clics des widgets du panneau.
    #[test]
    fn window_content_remains_clickable() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let rect = egui::Rect::from_min_size(egui::pos2(60.0, 40.0), egui::vec2(220.0, 300.0));
        let mut open = true;
        let mut clicks = 0;
        let mut button_rect = rect;

        // Deux images d'attente : les widgets de la premiere passe ne sont pas
        // encore connus du test de collision d'egui.
        for _ in 0..2 {
            let mut output = ctx.run_ui(input(screen, Vec::new()), |_| {
                DrawingApp::show_dock_panel(
                    &ctx,
                    PanelId::Color,
                    rect,
                    false,
                    true,
                    &mut open,
                    |ui| {
                        button_rect = ui.button("bouton").rect;
                    },
                );
            });
            output.textures_delta.clear();
        }

        let button = button_rect.center();
        let events = vec![
            vec![egui::Event::PointerMoved(button)],
            vec![egui::Event::PointerButton {
                pos: button,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            vec![egui::Event::PointerButton {
                pos: button,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            }],
        ];
        let mut last_rect = rect;
        for step in events {
            let mut output = ctx.run_ui(input(screen, step), |_| {
                if let Some(feedback) = DrawingApp::show_dock_panel(
                    &ctx,
                    PanelId::Color,
                    rect,
                    false,
                    true,
                    &mut open,
                    |ui| {
                        if ui.button("bouton").clicked() {
                            clicks += 1;
                        }
                    },
                ) {
                    last_rect = feedback.rect;
                }
            });
            output.textures_delta.clear();
        }

        assert_eq!(clicks, 1, "un bouton du panneau doit rester cliquable");
        assert!(
            (last_rect.min - rect.min).length() < 2.0,
            "un clic sur un bouton ne doit pas deplacer la fenetre"
        );
    }
}
