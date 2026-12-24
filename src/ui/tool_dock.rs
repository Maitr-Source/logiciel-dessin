//! Dock d'outils flottant, inspire du Dock de macOS : capsule de verre que
//! l'on peut attacher a n'importe quel bord de la zone de toile (haut, bas,
//! gauche, droite), avec deformation elastique de la barre au survol et
//! infobulle nom + raccourci.
//!
//! Le Dock est peint comme une union de formes arrondies (capsule de base et
//! bosses sous les icones agrandies) : il n'y a aucun cadre carre autour de
//! l'icone survolee, c'est la barre elle-meme qui se deforme.

use super::*;
use crate::ui::dock::layout::DockEdge;
use crate::ui::theme;
use egui::{Color32, FontId, Pos2, Rect, Sense, Vec2};

/// Nombre d'entrees du Dock (outils de dessin, transformation, symetrie).
pub const DOCK_ITEM_COUNT: usize = 12;

/// Tuile de base (avant agrandissement), marges et espacements.
const TILE: f32 = 42.0;
const GAP: f32 = 4.0;
const PAD: f32 = 9.0;
const SEPARATOR: f32 = 12.0;
/// Poignee de deplacement en debut de capsule.
const GRIP: f32 = 12.0;
const GRIP_GAP: f32 = 4.0;
/// Epaisseur de la capsule (tuile + marges).
const CAPSULE_THICKNESS: f32 = TILE + 2.0 * PAD;
/// Marge entre la capsule et le bord de la zone de toile.
const EDGE_MARGIN: f32 = 12.0;
/// Reserve au-dessus (ou a cote) de la capsule pour les icones agrandies.
const BUMP_HEADROOM: f32 = 60.0;
/// Bande libre retiree a la zone de toile du cote ou le Dock est attache.
pub const DOCK_CLEARANCE: f32 = 96.0;
/// Grossissement maximal de l'icone survolee.
const MAX_GROW: f32 = 0.55;
/// Largeur caracteristique de l'effet de loupe.
const SIGMA: f32 = 56.0;
/// Hauteur maximale de la deformation elastique de la capsule au-dessus de
/// l'outil survole.
const BUMP_HEIGHT: f32 = 26.0;
/// Ecart-type de la gaussienne qui module la deformation le long du grand axe.
const BUMP_SIGMA: f32 = 42.0;
/// Pas d'echantillonnage des cercles dont l'enveloppe forme la deformation.
const BUMP_STEP: f32 = 3.5;

#[derive(Clone, Copy)]
enum DockAction {
    Tool(ActiveTool),
    Transform,
    Symmetry,
}

struct DockItem {
    icon: Icon,
    name: &'static str,
    shortcut: &'static str,
    action: DockAction,
    separator_before: bool,
}

static DOCK_ITEMS: [DockItem; DOCK_ITEM_COUNT] = [
    DockItem {
        icon: Icon::Brush,
        name: "Pinceau",
        shortcut: "B",
        action: DockAction::Tool(ActiveTool::Brush),
        separator_before: false,
    },
    DockItem {
        icon: Icon::Eraser,
        name: "Gomme",
        shortcut: "E",
        action: DockAction::Tool(ActiveTool::Eraser),
        separator_before: false,
    },
    DockItem {
        icon: Icon::PaintBucket,
        name: "Remplir",
        shortcut: "F",
        action: DockAction::Tool(ActiveTool::BucketFill),
        separator_before: false,
    },
    DockItem {
        icon: Icon::Pipette,
        name: "Pipette",
        shortcut: "I",
        action: DockAction::Tool(ActiveTool::Pipette),
        separator_before: false,
    },
    DockItem {
        icon: Icon::SelectRect,
        name: "Sélection rectangle",
        shortcut: "M",
        action: DockAction::Tool(ActiveTool::RectSelection),
        separator_before: true,
    },
    DockItem {
        icon: Icon::Lasso,
        name: "Lasso",
        shortcut: "L",
        action: DockAction::Tool(ActiveTool::LassoSelection),
        separator_before: false,
    },
    DockItem {
        icon: Icon::Transform,
        name: "Transformation",
        shortcut: "T",
        action: DockAction::Transform,
        separator_before: false,
    },
    DockItem {
        icon: Icon::Line,
        name: "Ligne",
        shortcut: "U",
        action: DockAction::Tool(ActiveTool::Line),
        separator_before: true,
    },
    DockItem {
        icon: Icon::Rectangle,
        name: "Rectangle",
        shortcut: "R",
        action: DockAction::Tool(ActiveTool::Rectangle),
        separator_before: false,
    },
    DockItem {
        icon: Icon::Ellipse,
        name: "Ellipse",
        shortcut: "O",
        action: DockAction::Tool(ActiveTool::Ellipse),
        separator_before: false,
    },
    DockItem {
        icon: Icon::Pan,
        name: "Déplacement",
        shortcut: "H",
        action: DockAction::Tool(ActiveTool::Pan),
        separator_before: true,
    },
    DockItem {
        icon: Icon::Symmetry,
        name: "Symétrie",
        shortcut: "S",
        action: DockAction::Symmetry,
        separator_before: false,
    },
];

/// Geometrie du Dock le long de son grand axe (coordonnees relatives au coin
/// haut-gauche de la capsule, que le Dock soit horizontal ou vertical).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DockGeometry {
    /// Longueur totale de la capsule (grand axe).
    pub length: f32,
    /// Epaisseur de la capsule (petit axe).
    pub thickness: f32,
    /// Centre de chaque tuile sur le grand axe.
    pub centers: [f32; DOCK_ITEM_COUNT],
    /// Position des separateurs de groupes sur le grand axe.
    pub separators: [f32; 3],
    /// Debut de chaque tuile sur le grand axe.
    pub left_edges: [f32; DOCK_ITEM_COUNT],
    /// Position de la poignee de deplacement sur le grand axe.
    pub grip_center: f32,
}

/// Calcule la disposition des tuiles et de la poignee.
pub fn dock_geometry() -> DockGeometry {
    let mut centers = [0.0_f32; DOCK_ITEM_COUNT];
    let mut left_edges = [0.0_f32; DOCK_ITEM_COUNT];
    let mut separators = [0.0_f32; 3];
    let mut separator_count = 0usize;
    let mut cursor = PAD;
    let grip_center = cursor + GRIP * 0.5;
    cursor += GRIP + GRIP_GAP;
    for (index, item) in DOCK_ITEMS.iter().enumerate() {
        if item.separator_before {
            separators[separator_count] = cursor + SEPARATOR * 0.5;
            separator_count += 1;
            cursor += SEPARATOR;
        }
        left_edges[index] = cursor;
        centers[index] = cursor + TILE * 0.5;
        cursor += TILE + GAP;
    }
    let length = cursor - GAP + PAD;
    DockGeometry {
        length,
        thickness: CAPSULE_THICKNESS,
        centers,
        separators,
        left_edges,
        grip_center,
    }
}

/// Facteur de grossissement d'une tuile situee a `dx` du pointeur.
pub fn magnified_scale(dx: f32, hovering: bool) -> f32 {
    if !hovering {
        return 1.0;
    }
    let normalized = dx / SIGMA;
    1.0 + MAX_GROW * (-0.5 * normalized * normalized).exp()
}

/// Session de deplacement en cours : la capsule suit le pointeur.
#[derive(Clone, Copy, Debug)]
pub struct DockDrag {
    pub grab_offset: Vec2,
    pub pointer: Pos2,
}

/// Etat anime du Dock : echelles des tuiles, glisser, aimantation et pulsation.
#[derive(Clone, Debug)]
pub struct DockAnimation {
    pub scales: [f32; DOCK_ITEM_COUNT],
    pub drag: Option<DockDrag>,
    /// Rectangle de depart de l'animation d'aimantation vers le bord choisi.
    pub snap_from: Option<Rect>,
    /// Avancement de l'aimantation, de 0 a 1.
    pub snap_t: f32,
    /// Lueur d'accrochage qui s'eteint progressivement apres l'aimantation.
    pub pulse: f32,
    /// Position de la bosse unique sur le grand axe, relative au debut de la
    /// capsule. Elle suit le pointeur et s'estompe quand il quitte le Dock.
    pub bump_pos: Option<f32>,
    /// Amplitude de la bosse, de 0 (aucune) a 1 (pleine).
    pub bump_strength: f32,
}

impl Default for DockAnimation {
    fn default() -> Self {
        Self {
            scales: [1.0; DOCK_ITEM_COUNT],
            drag: None,
            snap_from: None,
            snap_t: 1.0,
            pulse: 0.0,
            bump_pos: None,
            bump_strength: 0.0,
        }
    }
}

impl DockAnimation {
    /// Avance d'une image vers les echelles cibles. Renvoie `true` tant que
    /// l'animation n'est pas stabilisee (il faut alors redessiner).
    pub fn step(&mut self, targets: &[f32; DOCK_ITEM_COUNT]) -> bool {
        let mut animating = false;
        for (current, target) in self.scales.iter_mut().zip(targets.iter()) {
            let delta = target - *current;
            if delta.abs() > 0.002 {
                *current += delta * 0.35;
                animating = true;
            } else {
                *current = *target;
            }
        }
        animating
    }

    /// Avance l'aimantation et la lueur d'accrochage.
    pub fn step_snap(&mut self) -> bool {
        let mut animating = false;
        if self.snap_t < 1.0 {
            self.snap_t = (self.snap_t + 0.15).min(1.0);
            animating = true;
            if self.snap_t >= 1.0 {
                self.snap_from = None;
            }
        }
        if self.pulse > 0.0 {
            self.pulse = (self.pulse - 0.065).max(0.0);
            animating = true;
        }
        animating
    }

    /// Avance la bosse unique du Dock. `target` est la position du pointeur sur
    /// le grand axe (relative au debut de la capsule), ou `None` quand la
    /// souris est hors du Dock : la bosse glisse alors vers sa cible ou
    /// s'estompe. Renvoie `true` tant que l'animation continue.
    pub fn step_bump(&mut self, target: Option<f32>) -> bool {
        let mut animating = false;
        match target {
            Some(x) => {
                match self.bump_pos.as_mut() {
                    Some(current) => {
                        let delta = x - *current;
                        if delta.abs() > 0.05 {
                            *current += delta * 0.28;
                            animating = true;
                        } else {
                            *current = x;
                        }
                    }
                    None => self.bump_pos = Some(x),
                }
                if self.bump_strength < 1.0 {
                    self.bump_strength = (self.bump_strength + 0.14).min(1.0);
                    animating = true;
                }
            }
            None => {
                if self.bump_strength > 0.0 {
                    self.bump_strength = (self.bump_strength - 0.12).max(0.0);
                    animating = true;
                    if self.bump_strength <= 0.0 {
                        self.bump_pos = None;
                    }
                }
            }
        }
        animating
    }
}

/// Courbe d'aimantation avec un leger depassement elastique.
pub fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.25_f32;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// Rectangle de la capsule attachee au bord `edge` de la zone de toile `base`.
pub fn dock_rect_on_edge(edge: DockEdge, base: Rect, length: f32, thickness: f32) -> Rect {
    match edge {
        DockEdge::Bottom => Rect::from_min_size(
            Pos2::new(
                base.center().x - length * 0.5,
                base.bottom() - EDGE_MARGIN - thickness,
            ),
            Vec2::new(length, thickness),
        ),
        DockEdge::Top => Rect::from_min_size(
            Pos2::new(base.center().x - length * 0.5, base.top() + EDGE_MARGIN),
            Vec2::new(length, thickness),
        ),
        DockEdge::Left => Rect::from_min_size(
            Pos2::new(base.left() + EDGE_MARGIN, base.center().y - length * 0.5),
            Vec2::new(thickness, length),
        ),
        DockEdge::Right => Rect::from_min_size(
            Pos2::new(
                base.right() - EDGE_MARGIN - thickness,
                base.center().y - length * 0.5,
            ),
            Vec2::new(thickness, length),
        ),
    }
}

/// Bord de la zone de toile le plus proche du pointeur.
pub fn nearest_edge(pointer: Pos2, base: Rect) -> DockEdge {
    let distances = [
        (DockEdge::Left, (pointer.x - base.left()).abs()),
        (DockEdge::Right, (pointer.x - base.right()).abs()),
        (DockEdge::Top, (pointer.y - base.top()).abs()),
        (DockEdge::Bottom, (pointer.y - base.bottom()).abs()),
    ];
    distances
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge)
        .unwrap_or(DockEdge::Bottom)
}

/// Bande mise en evidence pendant le glisser pour le bord vise.
fn edge_preview_rect(edge: DockEdge, base: Rect) -> Rect {
    match edge {
        DockEdge::Bottom => Rect::from_min_max(
            Pos2::new(base.left() + 48.0, base.bottom() - DOCK_CLEARANCE + 6.0),
            Pos2::new(base.right() - 48.0, base.bottom() - 6.0),
        ),
        DockEdge::Top => Rect::from_min_max(
            Pos2::new(base.left() + 48.0, base.top() + 6.0),
            Pos2::new(base.right() - 48.0, base.top() + DOCK_CLEARANCE - 6.0),
        ),
        DockEdge::Left => Rect::from_min_max(
            Pos2::new(base.left() + 6.0, base.top() + 48.0),
            Pos2::new(base.left() + DOCK_CLEARANCE - 6.0, base.bottom() - 48.0),
        ),
        DockEdge::Right => Rect::from_min_max(
            Pos2::new(base.right() - DOCK_CLEARANCE + 6.0, base.top() + 48.0),
            Pos2::new(base.right() - 6.0, base.bottom() - 48.0),
        ),
    }
}

fn item_is_active(action: DockAction, active_tool: ActiveTool, symmetry_on: bool) -> bool {
    match action {
        DockAction::Tool(tool) => active_tool == tool,
        DockAction::Transform => active_tool == ActiveTool::Transform,
        DockAction::Symmetry => symmetry_on,
    }
}

/// Rectangle d'une tuile (centre sur le grand axe, ancree du cote du bord)
/// pour une capsule donnee. `scale` agrandit la tuile vers l'interieur.
fn tile_rect(edge: DockEdge, capsule: Rect, geo: &DockGeometry, index: usize, scale: f32) -> Rect {
    let tile = TILE * scale;
    match edge {
        DockEdge::Bottom => {
            let cx = capsule.left() + geo.centers[index];
            let bottom = capsule.bottom() - PAD;
            Rect::from_min_max(
                Pos2::new(cx - tile * 0.5, bottom - tile),
                Pos2::new(cx + tile * 0.5, bottom),
            )
        }
        DockEdge::Top => {
            let cx = capsule.left() + geo.centers[index];
            let top = capsule.top() + PAD;
            Rect::from_min_max(
                Pos2::new(cx - tile * 0.5, top),
                Pos2::new(cx + tile * 0.5, top + tile),
            )
        }
        DockEdge::Left => {
            let cy = capsule.top() + geo.centers[index];
            let left = capsule.left() + PAD;
            Rect::from_min_max(
                Pos2::new(left, cy - tile * 0.5),
                Pos2::new(left + tile, cy + tile * 0.5),
            )
        }
        DockEdge::Right => {
            let cy = capsule.top() + geo.centers[index];
            let right = capsule.right() - PAD;
            Rect::from_min_max(
                Pos2::new(right - tile, cy - tile * 0.5),
                Pos2::new(right, cy + tile * 0.5),
            )
        }
    }
}

/// Enveloppe deformee du Dock : une nappe de cercles tous tangents au bord
/// interieur de la capsule, dont le rayon suit une gaussienne centree sur
/// `offset` (le long du grand axe) et modulee par `strength`.
///
/// Leur union avec la capsule forme une seule silhouette lisse : la barre
/// elle-meme se gonfle en une colline elastique au-dessus de l'outil survole,
/// au lieu d'un ovale rapporte. Les cercles etant des primitives antialiasees
/// d'epaint, le contour reste net a toutes les etapes de l'animation.
fn bump_circles(
    edge: DockEdge,
    capsule: Rect,
    geo: &DockGeometry,
    offset: f32,
    strength: f32,
) -> Vec<(Pos2, f32)> {
    if strength <= 0.02 {
        return Vec::new();
    }
    let base_radius = CAPSULE_THICKNESS * 0.5;
    let offset = offset.clamp(TILE * 0.9, (geo.length - TILE * 0.9).max(TILE * 0.9));
    // Au-dela de 2,8 ecarts-types, la gaussienne vaut moins de 2 % du pic.
    let reach = BUMP_SIGMA * 2.8;
    let steps = (reach / BUMP_STEP).ceil() as i32;
    let mut circles = Vec::with_capacity((steps * 2 + 1) as usize);
    for step in -steps..=steps {
        let dx = step as f32 * BUMP_STEP;
        let main = offset + dx;
        if main <= 0.0 || main >= geo.length {
            continue;
        }
        let gauss = (-0.5 * (dx / BUMP_SIGMA) * (dx / BUMP_SIGMA)).exp();
        // La deformation ne depasse jamais les extremites de la capsule : le
        // rayon est borne par la place restante jusqu'au bout le plus proche,
        // ce qui attenue naturellement la bosse pres des coins du Dock.
        let wanted = base_radius + BUMP_HEIGHT * 0.5 * strength * gauss;
        let radius = wanted.min(main.min(geo.length - main));
        // Un cercle de rayon inferieur ou egal a la demi-epaisseur reste
        // entierement dans la capsule : il ne change pas la silhouette.
        if radius <= base_radius + 0.02 {
            continue;
        }
        // Le bord externe de la capsule (cote ecran) reste fixe : les cercles
        // y sont tangents et ne gonflent que vers l'interieur de la toile.
        let center = match edge {
            DockEdge::Bottom => Pos2::new(capsule.left() + main, capsule.bottom() - radius),
            DockEdge::Top => Pos2::new(capsule.left() + main, capsule.top() + radius),
            DockEdge::Left => Pos2::new(capsule.left() + radius, capsule.top() + main),
            DockEdge::Right => Pos2::new(capsule.right() - radius, capsule.top() + main),
        };
        circles.push((center, radius));
    }
    circles
}

impl DrawingApp {
    /// Affiche le Dock d'outils (attachable aux quatre bords), gere sa
    /// deformation au survol, son deplacement et le clic sur les outils.
    ///
    /// `base_viewport` est la zone de toile SANS la bande reservee au Dock :
    /// le Dock s'y place et les bandes d'aimantation y sont dessinees.
    pub(super) fn render_tool_dock(
        &mut self,
        ctx: &egui::Context,
        screen_rect: egui::Rect,
        base_viewport: egui::Rect,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        let geo = dock_geometry();
        let edge = self.ui_layout.tool_dock_edge;
        let docked = dock_rect_on_edge(edge, base_viewport, geo.length, geo.thickness);

        let active_tool = self.active_tool;
        let symmetry_on = self.symmetry_settings.mode != SymmetryMode::None;
        let atlas = self.icon_texture.clone();
        let anim = &mut self.tool_dock_anim;
        let mut clicked: Option<usize> = None;
        let mut changed_edge: Option<DockEdge> = None;
        let mut tooltip_request: Option<(usize, Pos2)> = None;

        // Position affichee de la capsule : glisser, aimantation ou bord attache.
        let capsule_for = |anim: &DockAnimation| -> Rect {
            if let Some(drag) = anim.drag {
                Rect::from_min_size(drag.pointer - drag.grab_offset, docked.size())
            } else if let Some(from) = anim.snap_from {
                let t = ease_out_back(anim.snap_t);
                let size = from.size() + (docked.size() - from.size()) * t;
                Rect::from_min_size(from.min.lerp(docked.min, t), size)
            } else {
                docked
            }
        };
        let capsule = capsule_for(anim);
        let horizontal = edge.is_horizontal();

        // Rectangle de l'Area : capsule + reserve pour les icones agrandies du
        // cote de la deformation (inutile de bloquer le reste de la toile).
        let grow_rect = Rect::from_min_max(
            capsule.min - Vec2::new(28.0, 28.0),
            capsule.max + Vec2::new(28.0, 28.0),
        );
        let area_rect = match edge {
            DockEdge::Bottom => Rect::from_min_max(
                Pos2::new(grow_rect.left(), capsule.top() - BUMP_HEADROOM),
                grow_rect.max,
            ),
            DockEdge::Top => Rect::from_min_max(
                Pos2::new(grow_rect.left(), capsule.top()),
                Pos2::new(grow_rect.right(), capsule.bottom() + BUMP_HEADROOM),
            ),
            DockEdge::Left => Rect::from_min_max(
                Pos2::new(capsule.left(), grow_rect.top()),
                Pos2::new(capsule.right() + BUMP_HEADROOM, grow_rect.bottom()),
            ),
            DockEdge::Right => Rect::from_min_max(
                Pos2::new(capsule.left() - BUMP_HEADROOM, grow_rect.top()),
                Pos2::new(capsule.right(), grow_rect.bottom()),
            ),
        };

        let snap_animating = anim.step_snap();

        egui::Area::new(egui::Id::unique("atelier_tool_dock"))
            .order(egui::Order::Foreground)
            .fixed_pos(area_rect.min)
            .show(ctx, |ui| {
                // L'Area alloue exactement son rectangle (fixe a `area_rect.min`) :
                // les clics sur la capsule et les icones agrandies sont captures
                // par egui, et les coordonnees de `capsule` sont deja a l'ecran.
                let (_area_alloc, area_response) =
                    ui.allocate_exact_size(area_rect.size(), Sense::click());
                let capsule_now = capsule;

                // Poignee de deplacement : fine pilule en debut de capsule.
                let grip_hit = match edge {
                    DockEdge::Bottom | DockEdge::Top => Rect::from_center_size(
                        Pos2::new(
                            capsule_now.left() + PAD + GRIP * 0.5,
                            capsule_now.center().y,
                        ),
                        Vec2::new(GRIP + 8.0, CAPSULE_THICKNESS - 10.0),
                    ),
                    DockEdge::Left | DockEdge::Right => Rect::from_center_size(
                        Pos2::new(capsule_now.center().x, capsule_now.top() + PAD + GRIP * 0.5),
                        Vec2::new(CAPSULE_THICKNESS - 10.0, GRIP + 8.0),
                    ),
                };
                let grip_response = ui.interact(
                    grip_hit,
                    egui::Id::unique("atelier_dock_grip"),
                    Sense::click_and_drag(),
                );
                let pointer = ui.ctx().input(|input| input.pointer.interact_pos());

                if grip_response.drag_started()
                    && anim.drag.is_none()
                    && let Some(pos) = pointer
                {
                    anim.drag = Some(DockDrag {
                        grab_offset: pos - capsule_now.min,
                        pointer: pos,
                    });
                }
                if let Some(drag) = anim.drag.as_mut()
                    && let Some(pos) = pointer
                {
                    drag.pointer = pos;
                }
                if grip_response.drag_stopped()
                    && let Some(drag) = anim.drag.take()
                {
                    let target = nearest_edge(drag.pointer, base_viewport);
                    anim.snap_from = Some(capsule_now);
                    anim.snap_t = 0.0;
                    anim.pulse = 1.0;
                    if target != edge {
                        changed_edge = Some(target);
                    }
                }
                let dragging = anim.drag.is_some();
                let pointer = if dragging { None } else { pointer };

                // Aimantation : bande lumineuse sur le bord vise.
                if let Some(drag) = anim.drag {
                    let target = nearest_edge(drag.pointer, base_viewport);
                    let strip = edge_preview_rect(target, base_viewport);
                    let painter = ui.painter();
                    painter.rect_filled(strip, 18.0, theme::accent_alpha(26));
                    painter.rect_stroke(
                        strip,
                        18.0,
                        egui::Stroke::new(1.5, theme::accent_alpha(150)),
                        egui::StrokeKind::Inside,
                    );
                }

                // Effet de loupe : l'axe principal est x (Dock horizontal) ou y.
                let main_of = |p: Pos2| if horizontal { p.x } else { p.y };
                let in_dock_band = |pos: Pos2| {
                    let (lo, hi, cross_lo, cross_hi) = if horizontal {
                        (
                            capsule_now.left() - 14.0,
                            capsule_now.right() + 14.0,
                            capsule_now.top() - BUMP_HEADROOM,
                            capsule_now.bottom() + 8.0,
                        )
                    } else {
                        (
                            capsule_now.top() - 14.0,
                            capsule_now.bottom() + 14.0,
                            capsule_now.left() - BUMP_HEADROOM,
                            capsule_now.right() + 8.0,
                        )
                    };
                    let main = main_of(pos);
                    let cross = if horizontal { pos.y } else { pos.x };
                    main >= lo && main <= hi && cross >= cross_lo && cross <= cross_hi
                };
                let pointer_in = pointer.filter(|pos| in_dock_band(*pos));

                // Bosse unique : une seule vague qui glisse vers la position du
                // pointeur sur le grand axe et s'estompe quand la souris quitte
                // le Dock. Les icones gardent leur grossissement individuel.
                let origin_main = if horizontal {
                    capsule_now.left()
                } else {
                    capsule_now.top()
                };
                let bump_target = pointer_in.map(|pos| main_of(pos) - origin_main);
                if anim.step_bump(bump_target) {
                    ui.ctx().request_repaint();
                }

                let mut targets = [1.0_f32; DOCK_ITEM_COUNT];
                if let Some(pos) = pointer_in {
                    let main = main_of(pos);
                    for (index, target) in targets.iter_mut().enumerate() {
                        let center = if horizontal {
                            capsule_now.left() + geo.centers[index]
                        } else {
                            capsule_now.top() + geo.centers[index]
                        };
                        *target = magnified_scale(main - center, true);
                    }
                }
                if anim.step(&targets) {
                    ui.ctx().request_repaint();
                }
                let hovered = pointer_in.and_then(|pos| {
                    let main = main_of(pos);
                    let mut best: Option<(usize, f32)> = None;
                    for (index, center) in geo.centers.iter().enumerate() {
                        let item_center = if horizontal {
                            capsule_now.left() + center
                        } else {
                            capsule_now.top() + center
                        };
                        let dx = (main - item_center).abs();
                        if dx <= TILE * 0.62 && best.is_none_or(|(_, best_dx)| dx < best_dx) {
                            best = Some((index, dx));
                        }
                    }
                    best.map(|(index, _)| index)
                });
                let active_hover = if dragging { None } else { hovered };

                // --- Peinture de la barre deformee -------------------------
                let painter = ui.painter();
                let circles = anim
                    .bump_pos
                    .map(|offset| bump_circles(edge, capsule_now, &geo, offset, anim.bump_strength))
                    .unwrap_or_default();

                // 1. Ombres portees : capsule + voile doux sous chaque cercle
                //    de l'enveloppe (les remplissages opaques masquent le reste).
                painter.add(
                    theme::floating_shadow()
                        .as_shape(capsule_now.shrink(3.0), egui::CornerRadius::same(27)),
                );
                let veil = Color32::from_rgba_unmultiplied(0, 0, 0, 13);
                for (center, radius) in &circles {
                    painter.circle_filled(*center + Vec2::new(0.0, 6.0), radius + 7.0, veil);
                }

                // 2. Liseré de l'union : capsule et cercles legerement agrandis,
                //    puis remplissages opaques par-dessus : seul le contour externe
                //    de la silhouette deformee subsiste.
                let pulse = anim.pulse.clamp(0.0, 1.0);
                let rim = if pulse > 0.01 {
                    Color32::from_rgb(
                        (255.0 * (1.0 - pulse) + 10.0 * pulse) as u8,
                        (255.0 * (1.0 - pulse) + 132.0 * pulse) as u8,
                        (255.0 * (1.0 - pulse) + 255.0 * pulse) as u8,
                    )
                } else {
                    theme::white_alpha(46)
                };
                let fill = Color32::from_rgb(34, 35, 43);
                let rim_expand = 1.25;
                painter.rect_filled(
                    capsule_now.expand(rim_expand),
                    egui::CornerRadius::same(31),
                    rim,
                );
                for (center, radius) in &circles {
                    painter.circle_filled(*center, radius + rim_expand, rim);
                }
                painter.rect_filled(capsule_now, egui::CornerRadius::same(30), fill);
                for (center, radius) in &circles {
                    painter.circle_filled(*center, *radius, fill);
                }

                // 3. Separateurs de groupes.
                for separator in geo.separators {
                    if horizontal {
                        let x = capsule_now.left() + separator;
                        painter.line_segment(
                            [
                                Pos2::new(x, capsule_now.top() + 18.0),
                                Pos2::new(x, capsule_now.bottom() - 18.0),
                            ],
                            egui::Stroke::new(1.0, theme::white_alpha(26)),
                        );
                    } else {
                        let y = capsule_now.top() + separator;
                        painter.line_segment(
                            [
                                Pos2::new(capsule_now.left() + 18.0, y),
                                Pos2::new(capsule_now.right() - 18.0, y),
                            ],
                            egui::Stroke::new(1.0, theme::white_alpha(26)),
                        );
                    }
                }

                // 4. Poignee de deplacement (pilule discrete, accentuee au survol).
                let grip_hovered = grip_response.hovered() || dragging;
                let (grip_center, grip_size) = if horizontal {
                    (
                        Pos2::new(
                            capsule_now.left() + PAD + GRIP * 0.5,
                            capsule_now.center().y,
                        ),
                        Vec2::new(3.5, 20.0),
                    )
                } else {
                    (
                        Pos2::new(capsule_now.center().x, capsule_now.top() + PAD + GRIP * 0.5),
                        Vec2::new(20.0, 3.5),
                    )
                };
                if grip_response.hovered() || dragging {
                    painter.rect_filled(
                        Rect::from_center_size(grip_center, Vec2::new(20.0, 26.0)),
                        egui::CornerRadius::same(8),
                        theme::white_alpha(16),
                    );
                }
                painter.rect_filled(
                    Rect::from_center_size(grip_center, grip_size),
                    egui::CornerRadius::same(2),
                    if grip_hovered {
                        theme::white_alpha(170)
                    } else {
                        theme::white_alpha(80)
                    },
                );

                // 5. Icones : triees par grossissement croissant pour que la
                //    tuile survolee passe au-dessus de ses voisines.
                let mut order: Vec<usize> = (0..DOCK_ITEM_COUNT).collect();
                order.sort_by(|a, b| {
                    anim.scales[*a]
                        .partial_cmp(&anim.scales[*b])
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                for index in order {
                    let item = &DOCK_ITEMS[index];
                    let tile = tile_rect(edge, capsule_now, &geo, index, anim.scales[index]);
                    let active = item_is_active(item.action, active_tool, symmetry_on);
                    let is_hovered = active_hover == Some(index);
                    let tint = if active {
                        theme::ACCENT_HOVER
                    } else if is_hovered {
                        Color32::WHITE
                    } else {
                        Color32::from_rgb(206, 210, 222)
                    };
                    if let Some(atlas) = &atlas {
                        let icon_size = Vec2::splat((tile.width() * 0.56).clamp(16.0, 40.0));
                        let icon_rect = Rect::from_center_size(tile.center(), icon_size);
                        egui::Image::new(atlas)
                            .uv(item.icon.uv())
                            .fit_to_exact_size(icon_size)
                            .tint(tint)
                            .paint_at(ui, icon_rect);
                    }
                    // Petit point d'outil actif du cote du bord (facon macOS).
                    if active {
                        let dot = match edge {
                            DockEdge::Bottom => {
                                Pos2::new(tile.center().x, capsule_now.bottom() - 4.5)
                            }
                            DockEdge::Top => Pos2::new(tile.center().x, capsule_now.top() + 4.5),
                            DockEdge::Left => Pos2::new(capsule_now.left() + 4.5, tile.center().y),
                            DockEdge::Right => {
                                Pos2::new(capsule_now.right() - 4.5, tile.center().y)
                            }
                        };
                        painter.circle_filled(
                            dot,
                            2.2,
                            if is_hovered {
                                Color32::WHITE
                            } else {
                                theme::ACCENT_HOVER
                            },
                        );
                    }
                }

                // 6. Infobulle : on retient seulement le point d'ancrage, la
                //    bulle est dessinee dans son propre calque non interactif.
                if let Some(index) = active_hover {
                    let tile = tile_rect(edge, capsule_now, &geo, index, anim.scales[index]);
                    let anchor = match edge {
                        DockEdge::Bottom => Pos2::new(tile.center().x, tile.top()),
                        DockEdge::Top => Pos2::new(tile.center().x, tile.bottom()),
                        DockEdge::Left => Pos2::new(tile.right(), tile.center().y),
                        DockEdge::Right => Pos2::new(tile.left(), tile.center().y),
                    };
                    tooltip_request = Some((index, anchor));
                }

                // 7. Clic sur une icone (hors poignee et hors glisser).
                if !dragging
                    && anim.drag.is_none()
                    && area_response.clicked()
                    && let Some(pos) = area_response.interact_pointer_pos()
                    && !grip_hit.contains(pos)
                    && capsule_now.expand2(Vec2::new(6.0, 8.0)).contains(pos)
                {
                    let main = main_of(pos);
                    let mut best: Option<(usize, f32)> = None;
                    for (index, center) in geo.centers.iter().enumerate() {
                        let item_center = if horizontal {
                            capsule_now.left() + center
                        } else {
                            capsule_now.top() + center
                        };
                        let dx = (main - item_center).abs();
                        if dx <= TILE * 0.62 && best.is_none_or(|(_, best_dx)| dx < best_dx) {
                            best = Some((index, dx));
                        }
                    }
                    clicked = best.map(|(index, _)| index);
                }
            });

        // Infobulle dans un calque Tooltip non interactif (jamais coupee par
        // l'Area du Dock, jamais bloquante pour la toile).
        if let Some((index, anchor)) = tooltip_request {
            let item = &DOCK_ITEMS[index];
            let name_font = FontId::proportional(12.5);
            let key_font = FontId::proportional(11.0);
            // Calque Tooltip dedie, non interactif : la bulle n'est jamais
            // coupee par l'Area du Dock et ne bloque jamais la toile.
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("atelier_dock_tooltip"),
            ));
            let name_galley =
                painter.layout_no_wrap(item.name.to_owned(), name_font, theme::TEXT_PRIMARY);
            let key_galley =
                painter.layout_no_wrap(item.shortcut.to_owned(), key_font, theme::TEXT_SECONDARY);
            let key_box = Vec2::new(key_galley.size().x + 12.0, 18.0);
            let tip_size = Vec2::new(12.0 + name_galley.size().x + 8.0 + key_box.x + 10.0, 28.0);
            let gap = 14.0;
            let screen = screen_rect;
            let mut center = match edge {
                DockEdge::Bottom => Pos2::new(anchor.x, anchor.y - gap - tip_size.y * 0.5),
                DockEdge::Top => Pos2::new(anchor.x, anchor.y + gap + tip_size.y * 0.5),
                DockEdge::Left => Pos2::new(anchor.x + gap + tip_size.x * 0.5, anchor.y),
                DockEdge::Right => Pos2::new(anchor.x - gap - tip_size.x * 0.5, anchor.y),
            };
            center.x = center.x.clamp(
                screen.left() + tip_size.x * 0.5 + 4.0,
                (screen.right() - tip_size.x * 0.5 - 4.0)
                    .max(screen.left() + tip_size.x * 0.5 + 4.0),
            );
            center.y = center.y.clamp(
                screen.top() + tip_size.y * 0.5 + 4.0,
                (screen.bottom() - tip_size.y * 0.5 - 4.0)
                    .max(screen.top() + tip_size.y * 0.5 + 4.0),
            );
            let tip_rect = Rect::from_center_size(center, tip_size);
            theme::paint_glass(&painter, tip_rect, 14, Color32::from_rgb(38, 40, 48));
            painter.galley(
                Pos2::new(
                    tip_rect.left() + 12.0,
                    tip_rect.center().y - name_galley.size().y * 0.5,
                ),
                name_galley,
                theme::TEXT_PRIMARY,
            );
            let key_rect = Rect::from_min_size(
                Pos2::new(
                    tip_rect.right() - 10.0 - key_box.x,
                    tip_rect.center().y - key_box.y * 0.5,
                ),
                key_box,
            );
            painter.rect_filled(
                key_rect,
                egui::CornerRadius::same(5),
                theme::white_alpha(22),
            );
            painter.galley(
                key_rect.center() - key_galley.size() * 0.5,
                key_galley,
                theme::TEXT_SECONDARY,
            );
        }

        if snap_animating {
            ctx.request_repaint();
        }
        if let Some(new_edge) = changed_edge {
            self.ui_layout.tool_dock_edge = new_edge;
            self.save_layout();
        }
        if let Some(index) = clicked {
            match DOCK_ITEMS[index].action {
                DockAction::Tool(tool) => {
                    self.active_tool = tool;
                }
                DockAction::Transform => {
                    self.execute_command(ShortcutAction::Transform, device, queue);
                }
                DockAction::Symmetry => {
                    self.cycle_symmetry();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_geometry_keeps_tiles_inside_capsule() {
        let geo = dock_geometry();
        assert!(geo.length > 400.0 && geo.length < 700.0);
        assert_eq!(geo.thickness, CAPSULE_THICKNESS);
        assert!(geo.left_edges[0] >= PAD + GRIP + GRIP_GAP);
        let last = geo.left_edges[DOCK_ITEM_COUNT - 1];
        assert!(last + TILE <= geo.length - PAD + 0.01);
        assert!(geo.centers.windows(2).all(|pair| pair[1] > pair[0]));
        assert!(geo.separators.windows(2).all(|pair| pair[1] > pair[0]));
        assert!(geo.grip_center < geo.left_edges[0]);
    }

    #[test]
    fn magnification_is_maximal_under_pointer_and_decays() {
        let center = magnified_scale(0.0, true);
        let near = magnified_scale(30.0, true);
        let far = magnified_scale(220.0, true);
        assert!((center - (1.0 + MAX_GROW)).abs() < 1e-4);
        assert!(near < center && near > 1.2);
        assert!(far > 1.0 && far < 1.01);
        assert_eq!(magnified_scale(0.0, false), 1.0);
    }

    #[test]
    fn dock_animation_converges_to_targets() {
        let mut anim = DockAnimation::default();
        let mut targets = [1.0_f32; DOCK_ITEM_COUNT];
        targets[3] = 1.5;
        let mut frames = 0;
        while anim.step(&targets) {
            frames += 1;
            assert!(frames < 200, "l'animation doit converger");
        }
        assert!((anim.scales[3] - 1.5).abs() < 1e-3);
        assert_eq!(anim.scales[0], 1.0);
        assert!(frames > 3);
    }

    #[test]
    fn single_bump_slides_towards_pointer_and_fades_out() {
        let mut anim = DockAnimation::default();
        assert!(anim.step_bump(Some(300.0)));
        assert_eq!(anim.bump_pos, Some(300.0));
        for _ in 0..10 {
            anim.step_bump(Some(300.0));
        }
        assert!((anim.bump_strength - 1.0).abs() < 1e-4);
        // La cible se deplace : la bosse la rejoint progressivement.
        let before = anim.bump_pos.unwrap();
        anim.step_bump(Some(360.0));
        let after = anim.bump_pos.unwrap();
        assert!(after > before && after < 360.0);
        for _ in 0..40 {
            anim.step_bump(Some(360.0));
        }
        assert!((anim.bump_pos.unwrap() - 360.0).abs() < 0.1);
        // Souris hors du Dock : la bosse s'estompe puis disparait.
        for _ in 0..20 {
            anim.step_bump(None);
        }
        assert_eq!(anim.bump_strength, 0.0);
        assert!(anim.bump_pos.is_none());
    }

    #[test]
    fn single_bump_is_one_smooth_envelope_above_the_capsule() {
        let geo = dock_geometry();
        let base = Rect::from_min_max(Pos2::new(264.0, 36.0), Pos2::new(1000.0, 800.0));
        let capsule = dock_rect_on_edge(DockEdge::Bottom, base, geo.length, geo.thickness);
        let circles = bump_circles(DockEdge::Bottom, capsule, &geo, 300.0, 1.0);
        assert!(circles.len() > 20);
        let base_radius = CAPSULE_THICKNESS * 0.5;
        // Tous les cercles restent tangents au bord bas : la silhouette ne
        // depasse jamais sous la capsule.
        for (center, radius) in &circles {
            assert!((center.y + radius - capsule.bottom()).abs() < 0.01);
            assert!(*radius >= base_radius - 0.01);
        }
        // Enveloppe superieure de l'union des cercles en un point du grand axe.
        let top_at = |x: f32| -> f32 {
            circles
                .iter()
                .filter_map(|(center, radius)| {
                    let dx = x - center.x;
                    (dx.abs() <= *radius).then(|| center.y - (radius * radius - dx * dx).sqrt())
                })
                .fold(f32::INFINITY, f32::min)
        };
        let peak_x = capsule.left() + 300.0;
        let peak = top_at(peak_x);
        assert!(
            (capsule.top() - peak - BUMP_HEIGHT).abs() < 0.6,
            "hauteur de la deformation : {}",
            capsule.top() - peak
        );
        // Profil en cloche, symetrique et sans deuxieme bosse.
        let near = top_at(peak_x + 40.0);
        let far = top_at(peak_x + 90.0);
        assert!(peak < near && near < far);
        assert!((far - capsule.top()).abs() < 6.0);
        assert!((top_at(peak_x - 40.0) - near).abs() < 0.5);
        assert!(bump_circles(DockEdge::Bottom, capsule, &geo, 300.0, 0.0).is_empty());
        // Dock vertical : la deformation pousse vers l'interieur de la toile.
        let left_capsule = dock_rect_on_edge(DockEdge::Left, base, geo.length, geo.thickness);
        let left_circles = bump_circles(DockEdge::Left, left_capsule, &geo, 300.0, 1.0);
        assert!(
            left_circles
                .iter()
                .all(|(center, radius)| (center.x - radius - left_capsule.left()).abs() < 0.01)
        );
        let mut furthest = f32::NEG_INFINITY;
        for (center, radius) in &left_circles {
            let dx = left_capsule.top() + 300.0 - center.y;
            if dx.abs() <= *radius {
                furthest = furthest.max(center.x + (radius * radius - dx * dx).sqrt());
            }
        }
        assert!((furthest - (left_capsule.right() + BUMP_HEIGHT)).abs() < 0.6);
        // Dock a droite : la deformation pousse vers la gauche, bord droit fixe.
        let right_capsule = dock_rect_on_edge(DockEdge::Right, base, geo.length, geo.thickness);
        let right_circles = bump_circles(DockEdge::Right, right_capsule, &geo, 300.0, 1.0);
        assert!(
            right_circles
                .iter()
                .all(|(center, radius)| (center.x + radius - right_capsule.right()).abs() < 0.01)
        );
    }

    #[test]
    fn bump_never_overflows_past_the_ends_of_the_capsule() {
        let geo = dock_geometry();
        let base = Rect::from_min_max(Pos2::new(264.0, 36.0), Pos2::new(1000.0, 800.0));
        for edge in DockEdge::ALL {
            let capsule = dock_rect_on_edge(edge, base, geo.length, geo.thickness);
            let horizontal = edge.is_horizontal();
            let origin = if horizontal {
                capsule.left()
            } else {
                capsule.top()
            };
            // Pointeur partout, y compris tout au bout du widget.
            for offset in [
                5.0,
                20.0,
                38.0,
                46.0,
                92.0,
                300.0,
                geo.length - 92.0,
                geo.length - 46.0,
                geo.length - 30.0,
                geo.length - 8.0,
            ] {
                let circles = bump_circles(edge, capsule, &geo, offset, 1.0);
                for (center, radius) in &circles {
                    let main = if horizontal { center.x } else { center.y };
                    assert!(
                        main - radius >= origin - 0.01,
                        "debordement avant pour {edge:?} a {offset} : {main} - {radius} < {origin}"
                    );
                    assert!(
                        main + radius <= origin + geo.length + 0.01,
                        "debordement arriere pour {edge:?} a {offset}"
                    );
                    assert!(*radius > CAPSULE_THICKNESS * 0.5);
                }
            }
            // Au centre, la bosse atteint toute sa hauteur.
            let center_circles = bump_circles(edge, capsule, &geo, 300.0, 1.0);
            let peak_radius = center_circles
                .iter()
                .map(|(_, radius)| *radius)
                .fold(0.0_f32, f32::max);
            assert!((peak_radius - (CAPSULE_THICKNESS * 0.5 + BUMP_HEIGHT * 0.5)).abs() < 0.01);
            // Meme au bout du widget, la deformation existe mais reste bornee
            // par la capsule (aucun depassement possible).
            let end_circles = bump_circles(edge, capsule, &geo, 8.0, 1.0);
            assert!(!end_circles.is_empty());
            let end_peak = end_circles
                .iter()
                .map(|(_, radius)| *radius)
                .fold(CAPSULE_THICKNESS * 0.5, f32::max);
            assert!(end_peak > CAPSULE_THICKNESS * 0.5 + 4.0);
            assert!(end_peak <= CAPSULE_THICKNESS * 0.5 + BUMP_HEIGHT * 0.5 + 0.01);
        }
    }

    #[test]
    fn dock_rect_sticks_to_each_edge_of_the_viewport() {
        let base = Rect::from_min_max(Pos2::new(264.0, 36.0), Pos2::new(1000.0, 800.0));
        let length = 618.0;
        let thickness = 60.0;
        let bottom = dock_rect_on_edge(DockEdge::Bottom, base, length, thickness);
        assert!((bottom.center().x - base.center().x).abs() < 0.01);
        assert!((bottom.bottom() - (base.bottom() - EDGE_MARGIN)).abs() < 0.01);
        let top = dock_rect_on_edge(DockEdge::Top, base, length, thickness);
        assert!((top.top() - (base.top() + EDGE_MARGIN)).abs() < 0.01);
        assert!((top.center().x - base.center().x).abs() < 0.01);
        let left = dock_rect_on_edge(DockEdge::Left, base, length, thickness);
        assert!((left.left() - (base.left() + EDGE_MARGIN)).abs() < 0.01);
        assert!((left.center().y - base.center().y).abs() < 0.01);
        let right = dock_rect_on_edge(DockEdge::Right, base, length, thickness);
        assert!((right.right() - (base.right() - EDGE_MARGIN)).abs() < 0.01);
        assert!((right.center().y - base.center().y).abs() < 0.01);
    }

    #[test]
    fn nearest_edge_picks_the_closest_side() {
        let base = Rect::from_min_max(Pos2::new(264.0, 36.0), Pos2::new(1000.0, 800.0));
        assert_eq!(
            nearest_edge(Pos2::new(600.0, 790.0), base),
            DockEdge::Bottom
        );
        assert_eq!(nearest_edge(Pos2::new(600.0, 50.0), base), DockEdge::Top);
        assert_eq!(nearest_edge(Pos2::new(270.0, 400.0), base), DockEdge::Left);
        assert_eq!(nearest_edge(Pos2::new(990.0, 400.0), base), DockEdge::Right);
    }

    #[test]
    fn ease_out_back_overshoots_then_settles() {
        assert_eq!(ease_out_back(0.0), 0.0);
        assert_eq!(ease_out_back(1.0), 1.0);
        let mid = ease_out_back(0.7);
        assert!(mid > 1.0, "leger depassement elastique attendu : {mid}");
        assert!(ease_out_back(0.2) < 1.0);
    }
}
