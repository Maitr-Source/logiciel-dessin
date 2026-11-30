//! Formes géométriques antialiased : le module ne produit qu'un masque de
//! couverture 8 bits, sans aucune dépendance GPU. Le masque est ensuite
//! converti en dabs afin de réutiliser intégralement le pipeline de blit,
//! les modes de fusion, les masques de calque et l'écrêtage existants.

use super::brush::{BrushType, DabInstance, SymmetryMode, rotate_2d, transform_point};

/// Types de formes dessinables par clic-glisser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Line,
    Rectangle,
    Ellipse,
}

impl ShapeKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Line => "Ligne",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
        }
    }
}

/// Style des extrémités d'un trait (appliqué aussi au segment unique).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineCap {
    /// Extrémité coupée à l'aplomb du point final.
    Butt,
    /// Extrémité arrondie : comportement historique de l'outil Ligne.
    #[default]
    Round,
    /// Extrémité prolongée d'une demi-épaisseur, en rectangle.
    Square,
}

impl LineCap {
    pub const ALL: [Self; 3] = [Self::Butt, Self::Round, Self::Square];

    pub fn name(self) -> &'static str {
        match self {
            Self::Butt => "Plat",
            Self::Round => "Rond",
            Self::Square => "Carré",
        }
    }
}

/// Style de jonction entre deux segments consécutifs d'une polyligne.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineJoin {
    /// Onglet pointu, replié sur un biseau au-delà de la limite de miter.
    Miter,
    #[default]
    Round,
    /// Biseau : intersection des deux bords extérieurs coupée droit.
    Bevel,
}

impl LineJoin {
    pub const ALL: [Self; 3] = [Self::Miter, Self::Round, Self::Bevel];

    pub fn name(self) -> &'static str {
        match self {
            Self::Miter => "Onglet",
            Self::Round => "Rond",
            Self::Bevel => "Biseau",
        }
    }
}

/// Réglages partagés par les trois outils de forme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeSettings {
    pub filled: bool,
    pub stroke_width: f32,
    pub line_cap: LineCap,
    pub line_join: LineJoin,
}

impl Default for ShapeSettings {
    fn default() -> Self {
        Self {
            filled: false,
            stroke_width: 4.0,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
        }
    }
}

/// Modificateurs de tracé des formes, capturés depuis l'état du clavier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShapeModifiers {
    /// `Maj` : le grand côté impose un carré ou un cercle.
    pub uniform: bool,
    /// `Alt` : le point de départ devient le centre de la forme.
    pub from_center: bool,
}

impl ShapeModifiers {
    pub fn new(uniform: bool, from_center: bool) -> Self {
        Self {
            uniform,
            from_center,
        }
    }
}

/// Applique les contraintes `Maj` / `Alt` aux extrémités d'une forme.
///
/// Les deux modificateurs sont commutatifs : `Maj + Alt` produit un carré ou
/// un cercle centré sur le point de départ. Les entrées non finies sont
/// laissées telles quelles : `rasterize_shape` les rejette déjà.
pub fn constrain_shape_endpoints(
    start: [f32; 2],
    end: [f32; 2],
    modifiers: ShapeModifiers,
) -> ([f32; 2], [f32; 2]) {
    if !start.iter().all(|v| v.is_finite()) || !end.iter().all(|v| v.is_finite()) {
        return (start, end);
    }
    if !modifiers.uniform && !modifiers.from_center {
        return (start, end);
    }

    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };

    if modifiers.uniform {
        let side = (end[0] - start[0]).abs().max((end[1] - start[1]).abs());
        let corner = [
            start[0] + sign(end[0] - start[0]) * side,
            start[1] + sign(end[1] - start[1]) * side,
        ];
        if modifiers.from_center {
            let opposite = [2.0 * start[0] - corner[0], 2.0 * start[1] - corner[1]];
            (opposite, corner)
        } else {
            (start, corner)
        }
    } else {
        // `Alt` seul : le départ est le centre, l'arrivée un coin.
        let opposite = [2.0 * start[0] - end[0], 2.0 * start[1] - end[1]];
        (opposite, end)
    }
}

/// Masque 8 bits rogné sur la toile. Les pixels hors limites ne sont jamais
/// alloués : les formes qui débordent simplement produit un masque tronqué.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeMask {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Couverture par ligne, dans l'ordre (y * width + x), 0 = transparent.
    pub coverage: Vec<u8>,
}

impl ShapeMask {
    pub fn empty() -> Self {
        Self {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            coverage: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.coverage.is_empty()
    }

    /// Couverture en coordonnées écran (hors masque : 0).
    pub fn coverage_at(&self, x: u32, y: u32) -> u8 {
        if x < self.x || y < self.y {
            return 0;
        }
        let lx = x - self.x;
        let ly = y - self.y;
        if lx >= self.width || ly >= self.height {
            return 0;
        }
        self.coverage[(ly * self.width + lx) as usize]
    }
}

const SAMPLES: u32 = 4;
const SAMPLE_COUNT: u32 = SAMPLES * SAMPLES;

fn distance_to_segment(px: f32, py: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-8 {
        return ((px - a[0]) * (px - a[0]) + (py - a[1]) * (py - a[1])).sqrt();
    }
    let t = (((px - a[0]) * dx + (py - a[1]) * dy) / len_sq).clamp(0.0, 1.0);
    let cx = a[0] + t * dx;
    let cy = a[1] + t * dy;
    ((px - cx) * (px - cx) + (py - cy) * (py - cy)).sqrt()
}

fn inside_shape(
    kind: ShapeKind,
    px: f32,
    py: f32,
    a: [f32; 2],
    b: [f32; 2],
    half: f32,
    filled: bool,
) -> bool {
    match kind {
        ShapeKind::Line => distance_to_segment(px, py, a, b) <= half.max(0.25),
        ShapeKind::Rectangle => {
            let min_x = a[0].min(b[0]);
            let max_x = a[0].max(b[0]);
            let min_y = a[1].min(b[1]);
            let max_y = a[1].max(b[1]);
            let outer = px >= min_x && px <= max_x && py >= min_y && py <= max_y;
            if filled || half <= 0.0 {
                return outer;
            }
            let inner_min_x = min_x + half;
            let inner_max_x = max_x - half;
            let inner_min_y = min_y + half;
            let inner_max_y = max_y - half;
            let inner = inner_min_x < inner_max_x
                && inner_min_y < inner_max_y
                && px > inner_min_x
                && px < inner_max_x
                && py > inner_min_y
                && py < inner_max_y;
            outer && !inner
        }
        ShapeKind::Ellipse => {
            let cx = (a[0] + b[0]) * 0.5;
            let cy = (a[1] + b[1]) * 0.5;
            let rx = (a[0] - b[0]).abs() * 0.5;
            let ry = (a[1] - b[1]).abs() * 0.5;
            if rx <= 0.0 || ry <= 0.0 {
                return false;
            }
            let outer = {
                let nx = (px - cx) / rx;
                let ny = (py - cy) / ry;
                nx * nx + ny * ny <= 1.0
            };
            if filled || half <= 0.0 {
                return outer;
            }
            let irx = (rx - half).max(0.0);
            let iry = (ry - half).max(0.0);
            let inner = irx > 0.0 && iry > 0.0 && {
                let nx = (px - cx) / irx;
                let ny = (py - cy) / iry;
                nx * nx + ny * ny < 1.0
            };
            outer && !inner
        }
    }
}

/// Rasterise une forme avec un sur-échantillonnage 4x4 produisant une
/// couverture 8 bits antialiased. Les entrées non finies et les dimensions
/// nulles produisent un masque vide.
///
/// Cette fonction est l'équivalent de [`rasterize_shape_rotated`] avec une
/// rotation nulle : elle conserve donc exactement le comportement historique.
pub fn rasterize_shape(
    kind: ShapeKind,
    start: [f32; 2],
    end: [f32; 2],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
) -> ShapeMask {
    rasterize_shape_rotated(kind, start, end, canvas_width, canvas_height, settings, 0.0)
}

/// Rastérisation historique, sans rotation. Utilisée par
/// [`rasterize_shape_rotated`] lorsque l'angle est nul, ce qui garantit un
/// résultat identique au pixel près dans ce cas.
fn rasterize_shape_unrotated(
    kind: ShapeKind,
    start: [f32; 2],
    end: [f32; 2],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
) -> ShapeMask {
    if !start.iter().all(|v| v.is_finite()) || !end.iter().all(|v| v.is_finite()) {
        return ShapeMask::empty();
    }
    if canvas_width == 0 || canvas_height == 0 {
        return ShapeMask::empty();
    }
    if kind == ShapeKind::Line {
        return rasterize_polyline(&[start, end], canvas_width, canvas_height, settings);
    }

    let half = if settings.filled {
        0.5
    } else {
        (settings.stroke_width.max(0.5) * 0.5).min(256.0)
    };
    let pad = half + 2.0;
    let min_x = (start[0].min(end[0]) - pad).floor().max(0.0) as u32;
    let min_y = (start[1].min(end[1]) - pad).floor().max(0.0) as u32;
    let max_x = (start[0].max(end[0]) + pad).ceil().min(canvas_width as f32) as u32;
    let max_y = (start[1].max(end[1]) + pad)
        .ceil()
        .min(canvas_height as f32) as u32;
    if min_x >= max_x || min_y >= max_y {
        return ShapeMask::empty();
    }

    let width = max_x - min_x;
    let height = max_y - min_y;
    let mut coverage = vec![0u8; (width as usize) * (height as usize)];

    for row in 0..height {
        for col in 0..width {
            let mut hits = 0u32;
            for sy in 0..SAMPLES {
                let py = (min_y + row) as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                for sx in 0..SAMPLES {
                    let px = (min_x + col) as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    if inside_shape(kind, px, py, start, end, half, settings.filled) {
                        hits += 1;
                    }
                }
            }
            coverage[(row * width + col) as usize] =
                ((hits * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8;
        }
    }

    ShapeMask {
        x: min_x,
        y: min_y,
        width,
        height,
        coverage,
    }
}

/// Fait tourner un point autour d'un centre arbitraire avec la convention de
/// [`rotate_2d`].
fn rotate_around(point: [f32; 2], center: [f32; 2], theta: f32) -> [f32; 2] {
    let rotated = rotate_2d([point[0] - center[0], point[1] - center[1]], theta);
    [center[0] + rotated[0], center[1] + rotated[1]]
}

/// Calcule la boîte englobante écran d'un rectangle tourné autour du centre de
/// la toile, puis la rogne sur les dimensions du canevas. Renvoie `None` si le
/// résultat est vide.
fn rotated_bounds(
    corners: [[f32; 2]; 4],
    center: [f32; 2],
    rotation: f32,
    canvas_width: u32,
    canvas_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for corner in corners {
        let p = rotate_around(corner, center, rotation);
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    let min_x = min_x.floor().max(0.0) as u32;
    let min_y = min_y.floor().max(0.0) as u32;
    let max_x = max_x.ceil().min(canvas_width as f32) as u32;
    let max_y = max_y.ceil().min(canvas_height as f32) as u32;
    if min_x >= max_x || min_y >= max_y {
        None
    } else {
        Some((min_x, min_y, max_x, max_y))
    }
}

/// Rasterise une forme tournée autour du centre de la toile.
///
/// `rotation` est l'angle direct (dans la convention de [`rotate_2d`], l'axe
/// `y` descendant) appliqué à la géométrie d'origine : un point `q` de la
/// forme devient `centre + R(rotation) * (q - centre)`. La rastérisation
/// applique donc la rotation inverse `-rotation` à chaque échantillon 4x4
/// avant de tester `inside_shape`. La boîte englobante est celle du rectangle
/// d'origine (élargi du demi-trait) tourné, ce qui évite toute troncature.
///
/// Une rotation nulle délègue au chemin historique utilisé par
/// [`rasterize_shape`] et produit un masque strictement identique. Une
/// rotation non finie produit un masque vide.
pub fn rasterize_shape_rotated(
    kind: ShapeKind,
    start: [f32; 2],
    end: [f32; 2],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
    rotation: f32,
) -> ShapeMask {
    if !rotation.is_finite() {
        return ShapeMask::empty();
    }
    if rotation == 0.0 {
        return rasterize_shape_unrotated(kind, start, end, canvas_width, canvas_height, settings);
    }
    if !start.iter().all(|v| v.is_finite()) || !end.iter().all(|v| v.is_finite()) {
        return ShapeMask::empty();
    }
    if canvas_width == 0 || canvas_height == 0 {
        return ShapeMask::empty();
    }
    if kind == ShapeKind::Line {
        return rasterize_polyline_rotated(
            &[start, end],
            canvas_width,
            canvas_height,
            settings,
            rotation,
        );
    }

    let half = if settings.filled {
        0.5
    } else {
        (settings.stroke_width.max(0.5) * 0.5).min(256.0)
    };
    let pad = half + 2.0;
    let center = [canvas_width as f32 * 0.5, canvas_height as f32 * 0.5];
    let bounds = rotated_bounds(
        [
            [start[0].min(end[0]) - pad, start[1].min(end[1]) - pad],
            [start[0].max(end[0]) + pad, start[1].min(end[1]) - pad],
            [start[0].max(end[0]) + pad, start[1].max(end[1]) + pad],
            [start[0].min(end[0]) - pad, start[1].max(end[1]) + pad],
        ],
        center,
        rotation,
        canvas_width,
        canvas_height,
    );
    let Some((min_x, min_y, max_x, max_y)) = bounds else {
        return ShapeMask::empty();
    };

    let width = max_x - min_x;
    let height = max_y - min_y;
    let mut coverage = vec![0u8; (width as usize) * (height as usize)];

    for row in 0..height {
        for col in 0..width {
            let mut hits = 0u32;
            for sy in 0..SAMPLES {
                let py = (min_y + row) as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                for sx in 0..SAMPLES {
                    let px = (min_x + col) as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let sample = rotate_around([px, py], center, -rotation);
                    if inside_shape(
                        kind,
                        sample[0],
                        sample[1],
                        start,
                        end,
                        half,
                        settings.filled,
                    ) {
                        hits += 1;
                    }
                }
            }
            coverage[(row * width + col) as usize] =
                ((hits * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8;
        }
    }

    ShapeMask {
        x: min_x,
        y: min_y,
        width,
        height,
        coverage,
    }
}

fn point_in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let cross = |u: [f32; 2], v: [f32; 2]| u[0] * v[1] - u[1] * v[0];
    let s1 = cross([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let s2 = cross([c[0] - b[0], c[1] - b[1]], [p[0] - b[0], p[1] - b[1]]);
    let s3 = cross([a[0] - c[0], a[1] - c[1]], [p[0] - c[0], p[1] - c[1]]);
    (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0)
}

/// Couverture d'un segment avec le style d'extrémité demandé.
fn inside_capped_segment(
    px: f32,
    py: f32,
    a: [f32; 2],
    b: [f32; 2],
    half: f32,
    cap: LineCap,
) -> bool {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len_sq = dx * dx + dy * dy;
    let radius_sq = half * half;
    if len_sq <= 1e-8 {
        return (px - a[0]).powi(2) + (py - a[1]).powi(2) <= radius_sq;
    }
    let raw_t = ((px - a[0]) * dx + (py - a[1]) * dy) / len_sq;
    let on_line_x = a[0] + raw_t * dx;
    let on_line_y = a[1] + raw_t * dy;
    let perp_sq = (px - on_line_x).powi(2) + (py - on_line_y).powi(2);
    match cap {
        // Les extrémités plates et carrées sont des demi-plans : on mesure la
        // distance perpendiculaire, pas la distance au point projeté borné.
        LineCap::Butt => (0.0..=1.0).contains(&raw_t) && perp_sq <= radius_sq,
        LineCap::Square => {
            let overhang = half / len_sq.sqrt();
            (-overhang..=1.0 + overhang).contains(&raw_t) && perp_sq <= radius_sq
        }
        LineCap::Round => {
            let t = raw_t.clamp(0.0, 1.0);
            let cx = a[0] + t * dx;
            let cy = a[1] + t * dy;
            (px - cx).powi(2) + (py - cy).powi(2) <= radius_sq
        }
    }
}

/// Remplit la zone extérieure d'une jonction entre deux segments.
fn inside_join(
    px: f32,
    py: f32,
    prev: [f32; 2],
    vertex: [f32; 2],
    next: [f32; 2],
    half: f32,
    join: LineJoin,
) -> bool {
    let p = [px, py];
    let d0_len = ((vertex[0] - prev[0]).powi(2) + (vertex[1] - prev[1]).powi(2)).sqrt();
    let d1_len = ((next[0] - vertex[0]).powi(2) + (next[1] - vertex[1]).powi(2)).sqrt();
    if d0_len <= 1e-5 || d1_len <= 1e-5 {
        return (px - vertex[0]).powi(2) + (py - vertex[1]).powi(2) <= half * half;
    }
    let d0 = [
        (vertex[0] - prev[0]) / d0_len,
        (vertex[1] - prev[1]) / d0_len,
    ];
    let d1 = [
        (next[0] - vertex[0]) / d1_len,
        (next[1] - vertex[1]) / d1_len,
    ];
    let den = d0[0] * d1[1] - d0[1] * d1[0];
    if den.abs() <= 1e-5 {
        // Demi-tour ou alignement parfait : le disque évite un trou.
        return (px - vertex[0]).powi(2) + (py - vertex[1]).powi(2) <= half * half;
    }
    let (n0, n1) = if den > 0.0 {
        ([d0[1], -d0[0]], [d1[1], -d1[0]])
    } else {
        ([-d0[1], d0[0]], [-d1[1], d1[0]])
    };
    let outer0 = [vertex[0] + n0[0] * half, vertex[1] + n0[1] * half];
    let outer1 = [vertex[0] + n1[0] * half, vertex[1] + n1[1] * half];

    match join {
        LineJoin::Round => (px - vertex[0]).powi(2) + (py - vertex[1]).powi(2) <= half * half,
        LineJoin::Bevel => point_in_triangle(p, vertex, outer0, outer1),
        LineJoin::Miter => {
            let diff = [outer1[0] - outer0[0], outer1[1] - outer0[1]];
            let s = (diff[0] * d1[1] - diff[1] * d1[0]) / den;
            let tip = [outer0[0] + s * d0[0], outer0[1] + s * d0[1]];
            let miter_len = ((tip[0] - vertex[0]).powi(2) + (tip[1] - vertex[1]).powi(2)).sqrt();
            if miter_len > 4.0 * half {
                point_in_triangle(p, vertex, outer0, outer1)
            } else {
                point_in_triangle(p, outer0, tip, outer1)
            }
        }
    }
}

fn inside_polyline(
    px: f32,
    py: f32,
    points: &[[f32; 2]],
    half: f32,
    settings: ShapeSettings,
) -> bool {
    if points.len() == 1 {
        return (px - points[0][0]).powi(2) + (py - points[0][1]).powi(2) <= half.max(0.25).powi(2);
    }
    for pair in points.windows(2) {
        if inside_capped_segment(px, py, pair[0], pair[1], half, settings.line_cap) {
            return true;
        }
    }
    for i in 1..points.len() - 1 {
        if inside_join(
            px,
            py,
            points[i - 1],
            points[i],
            points[i + 1],
            half,
            settings.line_join,
        ) {
            return true;
        }
    }
    false
}

/// Rasterise une polyligne avec extrémités et jonctions configurables.
/// Le même chemin sert au segment unique : avec les réglages par défaut
/// (`Round`/`Round`) le résultat reste identique à `rasterize_shape`.
///
/// Équivalent de [`rasterize_polyline_rotated`] avec une rotation nulle.
pub fn rasterize_polyline(
    points: &[[f32; 2]],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
) -> ShapeMask {
    rasterize_polyline_rotated(points, canvas_width, canvas_height, settings, 0.0)
}

/// Rastérisation historique d'une polyligne, sans rotation.
fn rasterize_polyline_unrotated(
    points: &[[f32; 2]],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
) -> ShapeMask {
    if points.is_empty() || canvas_width == 0 || canvas_height == 0 {
        return ShapeMask::empty();
    }
    if !points.iter().all(|p| p.iter().all(|v| v.is_finite())) {
        return ShapeMask::empty();
    }

    let mut filtered: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for point in points {
        if filtered.last().is_none_or(|last: &[f32; 2]| {
            (point[0] - last[0]).powi(2) + (point[1] - last[1]).powi(2) > 1e-6
        }) {
            filtered.push(*point);
        }
    }
    if filtered.is_empty() {
        return ShapeMask::empty();
    }

    let half = (settings.stroke_width.max(0.5) * 0.5).min(256.0);
    let pad = half + 2.0;
    let bounds = points.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |acc, p| {
            [
                acc[0].min(p[0]),
                acc[1].min(p[1]),
                acc[2].max(p[0]),
                acc[3].max(p[1]),
            ]
        },
    );
    let min_x = (bounds[0] - pad).floor().max(0.0) as u32;
    let min_y = (bounds[1] - pad).floor().max(0.0) as u32;
    let max_x = (bounds[2] + pad).ceil().min(canvas_width as f32) as u32;
    let max_y = (bounds[3] + pad).ceil().min(canvas_height as f32) as u32;
    if min_x >= max_x || min_y >= max_y {
        return ShapeMask::empty();
    }

    let width = max_x - min_x;
    let height = max_y - min_y;
    let mut coverage = vec![0u8; (width as usize) * (height as usize)];
    for row in 0..height {
        for col in 0..width {
            let mut hits = 0u32;
            for sy in 0..SAMPLES {
                let py = (min_y + row) as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                for sx in 0..SAMPLES {
                    let px = (min_x + col) as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    if inside_polyline(px, py, &filtered, half, settings) {
                        hits += 1;
                    }
                }
            }
            coverage[(row * width + col) as usize] =
                ((hits * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8;
        }
    }

    ShapeMask {
        x: min_x,
        y: min_y,
        width,
        height,
        coverage,
    }
}

/// Rasterise une polyligne tournée autour du centre de la toile.
///
/// La convention est identique à [`rasterize_shape_rotated`] : `rotation` est
/// l'angle direct appliqué à la géométrie, et chaque échantillon 4x4 subit la
/// rotation inverse avant le test d'appartenance. Les extrémités et jonctions
/// (`LineCap` / `LineJoin`) sont donc préservées dans la copie tournée.
///
/// Une rotation nulle délègue au chemin historique utilisé par
/// [`rasterize_polyline`] et produit un masque strictement identique. Une
/// rotation non finie produit un masque vide.
pub fn rasterize_polyline_rotated(
    points: &[[f32; 2]],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
    rotation: f32,
) -> ShapeMask {
    if !rotation.is_finite() {
        return ShapeMask::empty();
    }
    if rotation == 0.0 {
        return rasterize_polyline_unrotated(points, canvas_width, canvas_height, settings);
    }
    if points.is_empty() || canvas_width == 0 || canvas_height == 0 {
        return ShapeMask::empty();
    }
    if !points.iter().all(|p| p.iter().all(|v| v.is_finite())) {
        return ShapeMask::empty();
    }

    let mut filtered: Vec<[f32; 2]> = Vec::with_capacity(points.len());
    for point in points {
        if filtered.last().is_none_or(|last: &[f32; 2]| {
            (point[0] - last[0]).powi(2) + (point[1] - last[1]).powi(2) > 1e-6
        }) {
            filtered.push(*point);
        }
    }
    if filtered.is_empty() {
        return ShapeMask::empty();
    }

    let half = (settings.stroke_width.max(0.5) * 0.5).min(256.0);
    let pad = half + 2.0;
    let bounds = points.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |acc, p| {
            [
                acc[0].min(p[0]),
                acc[1].min(p[1]),
                acc[2].max(p[0]),
                acc[3].max(p[1]),
            ]
        },
    );
    let center = [canvas_width as f32 * 0.5, canvas_height as f32 * 0.5];
    let rotated = rotated_bounds(
        [
            [bounds[0] - pad, bounds[1] - pad],
            [bounds[2] + pad, bounds[1] - pad],
            [bounds[2] + pad, bounds[3] + pad],
            [bounds[0] - pad, bounds[3] + pad],
        ],
        center,
        rotation,
        canvas_width,
        canvas_height,
    );
    let Some((min_x, min_y, max_x, max_y)) = rotated else {
        return ShapeMask::empty();
    };

    let width = max_x - min_x;
    let height = max_y - min_y;
    let mut coverage = vec![0u8; (width as usize) * (height as usize)];
    for row in 0..height {
        for col in 0..width {
            let mut hits = 0u32;
            for sy in 0..SAMPLES {
                let py = (min_y + row) as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                for sx in 0..SAMPLES {
                    let px = (min_x + col) as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                    let sample = rotate_around([px, py], center, -rotation);
                    if inside_polyline(sample[0], sample[1], &filtered, half, settings) {
                        hits += 1;
                    }
                }
            }
            coverage[(row * width + col) as usize] =
                ((hits * 255 + SAMPLE_COUNT / 2) / SAMPLE_COUNT) as u8;
        }
    }

    ShapeMask {
        x: min_x,
        y: min_y,
        width,
        height,
        coverage,
    }
}

/// Rotation directe associée à un index de symétrie radiale, ou `None` pour
/// les miroirs et le mode `None`.
fn symmetry_rotation(mode: SymmetryMode, index: usize) -> Option<f32> {
    match mode {
        SymmetryMode::Radial2 | SymmetryMode::Radial4 | SymmetryMode::Radial8 => {
            Some(-2.0 * std::f32::consts::PI * (index as f32 / mode.count() as f32))
        }
        _ => None,
    }
}

/// Produit un masque par copie de symétrie d'une forme (rectangle, ellipse ou
/// segment), dans l'ordre des index de [`SymmetryMode::count`].
///
/// Convention géométrique, identique à [`transform_point`] :
/// - `None` renvoie exactement un masque, la forme d'origine ;
/// - `Horizontal`, `Vertical` et `Quad` transforment les deux extrémités par
///   miroir autour des axes médians de la toile, puis rastérisent sans
///   rotation (les rectangles et ellipses restent donc exacts) ;
/// - `Radial2`, `Radial4` et `Radial8` conservent les extrémités d'origine et
///   passent à [`rasterize_shape_rotated`] l'angle
///   `-2 * PI * index / steps`, qui est exactement la rotation appliquée par
///   [`transform_point`]. Le masque d'index `k` couvre donc
///   `{ transform_point(q, mode, k) : q dans la forme d'origine }`.
///
/// Les extrémités doivent déjà avoir reçu les contraintes `Maj` / `Alt`
/// (voir [`constrain_shape_endpoints`]) : la symétrie s'applique à la forme
/// effectivement dessinée.
pub fn rasterize_shape_symmetry(
    kind: ShapeKind,
    start: [f32; 2],
    end: [f32; 2],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
    mode: SymmetryMode,
) -> Vec<ShapeMask> {
    if mode == SymmetryMode::None {
        return vec![rasterize_shape(
            kind,
            start,
            end,
            canvas_width,
            canvas_height,
            settings,
        )];
    }

    (0..mode.count())
        .map(|index| {
            if let Some(rotation) = symmetry_rotation(mode, index) {
                rasterize_shape_rotated(
                    kind,
                    start,
                    end,
                    canvas_width,
                    canvas_height,
                    settings,
                    rotation,
                )
            } else {
                let mirrored_start =
                    transform_point(start, mode, index, canvas_width, canvas_height);
                let mirrored_end = transform_point(end, mode, index, canvas_width, canvas_height);
                rasterize_shape(
                    kind,
                    mirrored_start,
                    mirrored_end,
                    canvas_width,
                    canvas_height,
                    settings,
                )
            }
        })
        .collect()
}

/// Produit un masque par copie de symétrie d'une polyligne, dans l'ordre des
/// index de [`SymmetryMode::count`].
///
/// Même convention que [`rasterize_shape_symmetry`] : les miroirs transforment
/// chaque sommet par [`transform_point`], les modes radiaux conservent la
/// polyligne d'origine et tournent la rastérisation de
/// `-2 * PI * index / steps` autour du centre de la toile. Le mode `None`
/// renvoie exactement un masque.
pub fn rasterize_polyline_symmetry(
    points: &[[f32; 2]],
    canvas_width: u32,
    canvas_height: u32,
    settings: ShapeSettings,
    mode: SymmetryMode,
) -> Vec<ShapeMask> {
    if mode == SymmetryMode::None {
        return vec![rasterize_polyline(
            points,
            canvas_width,
            canvas_height,
            settings,
        )];
    }

    (0..mode.count())
        .map(|index| {
            if let Some(rotation) = symmetry_rotation(mode, index) {
                rasterize_polyline_rotated(points, canvas_width, canvas_height, settings, rotation)
            } else {
                let mirrored: Vec<[f32; 2]> = points
                    .iter()
                    .map(|point| transform_point(*point, mode, index, canvas_width, canvas_height))
                    .collect();
                rasterize_polyline(&mirrored, canvas_width, canvas_height, settings)
            }
        })
        .collect()
}

/// Convertit le masque en dabs groupés par plages horizontales de couverture
/// identique : une ligne de 500 pixels ne coûte qu'un seul dab.
pub fn dabs_from_mask(mask: &ShapeMask, color: [f32; 4]) -> Vec<DabInstance> {
    if mask.is_empty() {
        return Vec::new();
    }

    const RADIUS: f32 = 0.62;
    let mut dabs = Vec::new();

    for row in 0..mask.height {
        let base = (row * mask.width) as usize;
        let mut col = 0usize;
        while col < mask.width as usize {
            let value = mask.coverage[base + col];
            if value == 0 {
                col += 1;
                continue;
            }
            let mut end = col + 1;
            while end < mask.width as usize && mask.coverage[base + end] == value {
                end += 1;
            }
            let run_len = (end - col) as f32;
            let stretch = (run_len * 0.5 / RADIUS).max(1.0);
            // Le tilt est ici un facteur d'étirement synthétique, pas une valeur
            // capteur S-Pen bornée à [-1, 1]. Le shader reconstruit une demi-
            // longueur de `RADIUS * stretch` : toute borne artificielle laisse
            // un vide aux extrémités des grands cotés de rectangle.
            let tilt_x = (stretch - 1.0) / 0.75;
            dabs.push(DabInstance {
                position: [
                    mask.x as f32 + col as f32 + run_len * 0.5,
                    mask.y as f32 + row as f32 + 0.5,
                ],
                radius: RADIUS,
                hardness: 1.0,
                color: [
                    color[0],
                    color[1],
                    color[2],
                    color[3] * value as f32 / 255.0,
                ],
                angle: 0.0,
                brush_type: BrushType::Standard as u32,
                tilt: [tilt_x, 0.0],
                erase: 0,
                _pad: [0; 3],
            });
            col = end;
        }
    }

    dabs
}
