//! Atlas d'icônes 100 % procédural : aucun glyphe, aucun emoji, aucune dépendance.
//!
//! Chaque icône occupe une cellule fixe de l'atlas et possède une UV propre.
//! Le masque est rasterisé avec un sur-échantillonnage 4x4, puis exporté en
//! RGBA8 (RGB blanc, alpha = couverture) afin de pouvoir être teinté par egui.

use egui::{Rect, pos2};

/// Taille d'une cellule, en pixels, dans l'atlas.
pub const CELL_SIZE: usize = 24;
/// Nombre de colonnes de l'atlas.
pub const ATLAS_COLS: usize = 8;
/// Nombre de lignes de l'atlas.
pub const ATLAS_ROWS: usize = 6;
/// Largeur totale de l'atlas en pixels.
pub const ATLAS_WIDTH: usize = CELL_SIZE * ATLAS_COLS;
/// Hauteur totale de l'atlas en pixels.
pub const ATLAS_HEIGHT: usize = CELL_SIZE * ATLAS_ROWS;

const SAMPLES: usize = 4;

/// Toutes les icônes disponibles dans l'atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Brush,
    Eraser,
    PaintBucket,
    Pan,
    Pipette,
    SelectRect,
    Lasso,
    Transform,
    Line,
    Rectangle,
    Ellipse,
    Symmetry,
    Undo,
    Redo,
    Save,
    Open,
    Export,
    Settings,
    Performance,
    Home,
    NewFile,
    SaveAs,
    Resize,
    Recenter,
    Rulers,
    Grid,
    Layer,
    AddLayer,
    DeleteLayer,
    DuplicateLayer,
    LayerUp,
    LayerDown,
    Eye,
    EyeOff,
    Validate,
    Cancel,
    SelectAll,
    Deselect,
    InvertSelection,
    Delete,
    ClearLayer,
    Zoom100,
    Zoom200,
    Zoom400,
    Recent,
    MirrorH,
    MirrorV,
    Panels,
}

impl Icon {
    /// Liste exhaustive, ordonnée comme les cellules de l'atlas.
    pub const ALL: [Self; 48] = [
        Self::Brush,
        Self::Eraser,
        Self::PaintBucket,
        Self::Pan,
        Self::Pipette,
        Self::SelectRect,
        Self::Lasso,
        Self::Transform,
        Self::Line,
        Self::Rectangle,
        Self::Ellipse,
        Self::Symmetry,
        Self::Undo,
        Self::Redo,
        Self::Save,
        Self::Open,
        Self::Export,
        Self::Settings,
        Self::Performance,
        Self::Home,
        Self::NewFile,
        Self::SaveAs,
        Self::Resize,
        Self::Recenter,
        Self::Rulers,
        Self::Grid,
        Self::Layer,
        Self::AddLayer,
        Self::DeleteLayer,
        Self::DuplicateLayer,
        Self::LayerUp,
        Self::LayerDown,
        Self::Eye,
        Self::EyeOff,
        Self::Validate,
        Self::Cancel,
        Self::SelectAll,
        Self::Deselect,
        Self::InvertSelection,
        Self::Delete,
        Self::ClearLayer,
        Self::Zoom100,
        Self::Zoom200,
        Self::Zoom400,
        Self::Recent,
        Self::MirrorH,
        Self::MirrorV,
        Self::Panels,
    ];

    /// Coordonnée du coin supérieur gauche de la cellule dans l'atlas.
    fn cell_origin(self) -> (usize, usize) {
        let index = self as usize;
        (
            (index % ATLAS_COLS) * CELL_SIZE,
            (index / ATLAS_COLS) * CELL_SIZE,
        )
    }

    /// Rectangle de coordonnées de texture (UV) de l'icône.
    ///
    /// Un demi-pixel d'inset évite tout saignement entre cellules avec un
    /// filtrage linéaire.
    pub fn uv(self) -> Rect {
        let (x, y) = self.cell_origin();
        let inset = 0.5;
        Rect::from_min_max(
            pos2(
                (x as f32 + inset) / ATLAS_WIDTH as f32,
                (y as f32 + inset) / ATLAS_HEIGHT as f32,
            ),
            pos2(
                ((x + CELL_SIZE) as f32 - inset) / ATLAS_WIDTH as f32,
                ((y + CELL_SIZE) as f32 - inset) / ATLAS_HEIGHT as f32,
            ),
        )
    }
}

const _: () = assert!(Icon::ALL.len() == ATLAS_COLS * ATLAS_ROWS);

/// Génère l'atlas RGBA8 complet (un pixel = quatre octets).
pub fn generate_icon_atlas() -> Vec<u8> {
    let mut atlas = vec![255u8; ATLAS_WIDTH * ATLAS_HEIGHT * 4];

    for icon in Icon::ALL {
        let mask = render_icon_mask(icon);
        let (origin_x, origin_y) = icon.cell_origin();
        for y in 0..CELL_SIZE {
            for x in 0..CELL_SIZE {
                let alpha = (mask.coverage[y * CELL_SIZE + x] * 255.0).round() as u8;
                let index = ((origin_y + y) * ATLAS_WIDTH + origin_x + x) * 4;
                atlas[index] = 255;
                atlas[index + 1] = 255;
                atlas[index + 2] = 255;
                atlas[index + 3] = alpha;
            }
        }
    }

    atlas
}

/// Masque de couverture flottant d'une cellule.
struct Mask {
    coverage: Vec<f32>,
}

impl Mask {
    fn new() -> Self {
        Self {
            coverage: vec![0.0; CELL_SIZE * CELL_SIZE],
        }
    }

    /// Ajoute une forme définie par un prédicat, avec anti-aliasing par
    /// sur-échantillonnage.
    fn add<F>(&mut self, min: [f32; 2], max: [f32; 2], contains: F)
    where
        F: Fn(f32, f32) -> bool,
    {
        let x0 = min[0].floor().max(0.0) as usize;
        let y0 = min[1].floor().max(0.0) as usize;
        let x1 = (max[0].ceil() as usize).min(CELL_SIZE);
        let y1 = (max[1].ceil() as usize).min(CELL_SIZE);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        for py in y0..y1 {
            for px in x0..x1 {
                let mut hits = 0.0f32;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let x = px as f32 + (sx as f32 + 0.5) / SAMPLES as f32;
                        let y = py as f32 + (sy as f32 + 0.5) / SAMPLES as f32;
                        if contains(x, y) {
                            hits += 1.0;
                        }
                    }
                }
                let alpha = hits / (SAMPLES * SAMPLES) as f32;
                let index = py * CELL_SIZE + px;
                self.coverage[index] = self.coverage[index].max(alpha);
            }
        }
    }

    fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32) {
        let pad = width * 0.5 + 1.0;
        self.add(
            [a[0].min(b[0]) - pad, a[1].min(b[1]) - pad],
            [a[0].max(b[0]) + pad, a[1].max(b[1]) + pad],
            |x, y| distance_to_segment(x, y, a, b) <= width * 0.5,
        );
    }

    fn polyline(&mut self, points: &[[f32; 2]], width: f32) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], width);
        }
    }

    fn polygon(&mut self, points: &[[f32; 2]]) {
        if points.is_empty() {
            return;
        }
        let mut min = points[0];
        let mut max = points[0];
        for point in points.iter().skip(1) {
            min[0] = min[0].min(point[0]);
            min[1] = min[1].min(point[1]);
            max[0] = max[0].max(point[0]);
            max[1] = max[1].max(point[1]);
        }
        self.add(
            [min[0] - 1.0, min[1] - 1.0],
            [max[0] + 1.0, max[1] + 1.0],
            |x, y| point_in_polygon(x, y, points),
        );
    }

    fn disc(&mut self, center: [f32; 2], radius: f32) {
        self.ring(center, radius, radius * 2.0);
    }

    fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32) {
        let outer = radius + thickness * 0.5 + 1.0;
        self.add(
            [center[0] - outer, center[1] - outer],
            [center[0] + outer, center[1] + outer],
            |x, y| {
                let dx = x - center[0];
                let dy = y - center[1];
                let dist = (dx * dx + dy * dy).sqrt();
                (dist - radius).abs() <= thickness * 0.5
            },
        );
    }

    fn rect(&mut self, min: [f32; 2], max: [f32; 2]) {
        self.add(min, max, |x, y| {
            x >= min[0] && x <= max[0] && y >= min[1] && y <= max[1]
        });
    }

    fn rect_outline(&mut self, min: [f32; 2], max: [f32; 2], thickness: f32) {
        self.rect([min[0], min[1]], [max[0], min[1] + thickness]);
        self.rect([min[0], max[1] - thickness], [max[0], max[1]]);
        self.rect([min[0], min[1]], [min[0] + thickness, max[1]]);
        self.rect([max[0] - thickness, min[1]], [max[0], max[1]]);
    }

    fn ellipse_outline(&mut self, center: [f32; 2], rx: f32, ry: f32, thickness: f32) {
        const STEPS: usize = 48;
        let tau = std::f32::consts::TAU;
        let mut previous = [center[0] + rx, center[1]];
        for step in 1..=STEPS {
            let angle = step as f32 * tau / STEPS as f32;
            let current = [center[0] + rx * angle.cos(), center[1] + ry * angle.sin()];
            self.line(previous, current, thickness);
            previous = current;
        }
    }

    fn arc(&mut self, center: [f32; 2], radius: f32, thickness: f32, start: f32, end: f32) {
        const STEPS: usize = 20;
        let mut previous = [
            center[0] + radius * start.cos(),
            center[1] + radius * start.sin(),
        ];
        for step in 1..=STEPS {
            let angle = start + (end - start) * step as f32 / STEPS as f32;
            let current = [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ];
            self.line(previous, current, thickness);
            previous = current;
        }
    }

    fn arrow_head(&mut self, tip: [f32; 2], direction: [f32; 2], size: f32) {
        let len = (direction[0] * direction[0] + direction[1] * direction[1]).sqrt();
        if len <= 0.0 {
            return;
        }
        let dx = direction[0] / len;
        let dy = direction[1] / len;
        let base = [tip[0] - dx * size, tip[1] - dy * size];
        let px = -dy * size * 0.55;
        let py = dx * size * 0.55;
        self.polygon(&[
            tip,
            [base[0] + px, base[1] + py],
            [base[0] - px, base[1] - py],
        ]);
    }
}

fn distance_to_segment(x: f32, y: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let vx = b[0] - a[0];
    let vy = b[1] - a[1];
    let len_sq = vx * vx + vy * vy;
    if len_sq <= 0.0 {
        return ((x - a[0]) * (x - a[0]) + (y - a[1]) * (y - a[1])).sqrt();
    }
    let t = (((x - a[0]) * vx + (y - a[1]) * vy) / len_sq).clamp(0.0, 1.0);
    let dx = x - (a[0] + t * vx);
    let dy = y - (a[1] + t * vy);
    (dx * dx + dy * dy).sqrt()
}

fn point_in_polygon(x: f32, y: f32, points: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = (points[i][0], points[i][1]);
        let (xj, yj) = (points[j][0], points[j][1]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn render_icon_mask(icon: Icon) -> Mask {
    let mut mask = Mask::new();
    match icon {
        Icon::Brush => {
            mask.line([19.0, 4.0], [11.0, 12.0], 3.2);
            mask.line([13.0, 10.0], [16.0, 7.0], 4.4);
            mask.polygon(&[
                [11.0, 11.0],
                [14.0, 11.0],
                [8.0, 20.0],
                [5.0, 20.0],
                [7.0, 14.0],
            ]);
            mask.line([6.0, 19.0], [9.0, 19.0], 1.4);
        }
        Icon::Eraser => {
            mask.polygon(&[[5.0, 17.0], [13.0, 5.0], [20.0, 9.0], [12.0, 21.0]]);
            mask.line([9.0, 10.0], [17.0, 15.0], 1.4);
        }
        Icon::PaintBucket => {
            mask.polygon(&[[4.0, 10.0], [16.0, 10.0], [14.0, 20.0], [6.0, 20.0]]);
            mask.arc(
                [10.0, 10.0],
                5.0,
                1.4,
                std::f32::consts::PI,
                std::f32::consts::TAU,
            );
            mask.line([16.0, 11.0], [20.0, 7.0], 1.6);
            mask.disc([21.0, 5.0], 1.8);
        }
        Icon::Pan => {
            mask.disc([12.0, 12.0], 2.4);
            for direction in [[0.0, -1.0], [0.0, 1.0], [-1.0, 0.0], [1.0, 0.0]] {
                let tip = [12.0 + direction[0] * 9.0, 12.0 + direction[1] * 9.0];
                mask.line([12.0, 12.0], tip, 1.8);
                mask.arrow_head(tip, direction, 3.2);
            }
        }
        Icon::Pipette => {
            mask.line([7.0, 19.0], [16.0, 10.0], 3.4);
            mask.line([16.0, 10.0], [20.0, 6.0], 2.0);
            mask.polygon(&[[4.0, 20.0], [7.0, 19.0], [8.0, 16.0]]);
            mask.disc([21.0, 5.0], 1.6);
        }
        Icon::SelectRect => {
            for y in [4.0, 20.0] {
                mask.line([5.0, y], [10.0, y], 1.8);
                mask.line([14.0, y], [19.0, y], 1.8);
            }
            for x in [4.0, 20.0] {
                mask.line([x, 5.0], [x, 10.0], 1.8);
                mask.line([x, 14.0], [x, 19.0], 1.8);
            }
            for corner in [[4.0, 4.0], [20.0, 4.0], [4.0, 20.0], [20.0, 20.0]] {
                mask.rect(
                    [corner[0] - 1.2, corner[1] - 1.2],
                    [corner[0] + 1.2, corner[1] + 1.2],
                );
            }
        }
        Icon::Lasso => {
            mask.ellipse_outline([11.0, 10.0], 7.0, 5.5, 1.6);
            mask.line([17.0, 12.0], [11.0, 21.0], 1.6);
            mask.disc([11.0, 21.0], 1.2);
        }
        Icon::Transform => {
            mask.rect_outline([3.0, 4.0], [19.0, 20.0], 1.4);
            for corner in [[3.0, 4.0], [19.0, 4.0], [3.0, 20.0], [19.0, 20.0]] {
                mask.rect(
                    [corner[0] - 1.1, corner[1] - 1.1],
                    [corner[0] + 1.1, corner[1] + 1.1],
                );
            }
            mask.arc([12.0, 12.0], 7.0, 1.3, -2.2, 0.3);
            mask.arrow_head([17.0, 7.0], [0.7, -0.7], 3.0);
        }
        Icon::Line => {
            mask.line([5.0, 19.0], [19.0, 5.0], 2.0);
            mask.disc([5.0, 19.0], 1.8);
            mask.disc([19.0, 5.0], 1.8);
        }
        Icon::Rectangle => {
            mask.rect_outline([4.0, 6.0], [20.0, 18.0], 1.8);
        }
        Icon::Ellipse => {
            mask.ellipse_outline([12.0, 12.0], 8.5, 6.0, 1.8);
        }
        Icon::Symmetry => {
            for y in (4..=20).step_by(5) {
                mask.line([12.0, y as f32], [12.0, (y + 2).min(20) as f32], 1.6);
            }
            mask.polyline(&[[9.0, 8.0], [5.0, 12.0], [9.0, 16.0]], 1.6);
            mask.polyline(&[[15.0, 8.0], [19.0, 12.0], [15.0, 16.0]], 1.6);
        }
        Icon::Undo => {
            mask.arc([13.0, 13.0], 7.0, 1.8, 0.4, 3.3);
            mask.arrow_head([7.0, 11.0], [-0.8, -0.6], 3.4);
        }
        Icon::Redo => {
            mask.arc([11.0, 13.0], 7.0, 1.8, -0.2, 2.7);
            mask.arrow_head([17.0, 11.0], [0.8, -0.6], 3.4);
        }
        Icon::Save => {
            mask.rect_outline([4.0, 4.0], [20.0, 20.0], 1.8);
            mask.rect_outline([8.0, 4.0], [16.0, 10.0], 1.5);
            mask.rect_outline([8.0, 13.0], [16.0, 19.0], 1.5);
            mask.line([11.0, 4.0], [11.0, 10.0], 1.1);
        }
        Icon::Open => {
            mask.polygon(&[
                [3.0, 8.0],
                [9.0, 8.0],
                [11.0, 6.0],
                [21.0, 6.0],
                [21.0, 19.0],
                [3.0, 19.0],
            ]);
            mask.line([3.0, 11.0], [21.0, 11.0], 1.1);
        }
        Icon::Export => {
            mask.rect_outline([4.0, 14.0], [20.0, 20.0], 1.8);
            mask.line([12.0, 17.0], [12.0, 4.0], 2.0);
            mask.arrow_head([12.0, 4.0], [0.0, -1.0], 3.6);
        }
        Icon::Settings => {
            mask.ring([12.0, 12.0], 6.0, 2.4);
            for index in 0..8 {
                let angle = index as f32 * std::f32::consts::TAU / 8.0;
                let inner = [12.0 + 6.0 * angle.cos(), 12.0 + 6.0 * angle.sin()];
                let outer = [12.0 + 9.0 * angle.cos(), 12.0 + 9.0 * angle.sin()];
                mask.line(inner, outer, 2.6);
            }
        }
        Icon::Performance => {
            mask.line([3.0, 19.0], [21.0, 19.0], 1.2);
            mask.polyline(
                &[
                    [3.0, 16.0],
                    [7.0, 11.0],
                    [11.0, 14.0],
                    [15.0, 6.0],
                    [21.0, 9.0],
                ],
                2.0,
            );
            mask.disc([15.0, 6.0], 1.6);
        }
        Icon::Home => {
            mask.polygon(&[
                [12.0, 3.0],
                [21.0, 11.0],
                [18.0, 11.0],
                [18.0, 20.0],
                [6.0, 20.0],
                [6.0, 11.0],
                [3.0, 11.0],
            ]);
            mask.rect_outline([10.0, 14.0], [14.0, 20.0], 1.4);
        }
        Icon::NewFile => {
            mask.rect_outline([5.0, 3.0], [19.0, 21.0], 1.6);
            mask.line([12.0, 8.0], [12.0, 16.0], 1.8);
            mask.line([8.0, 12.0], [16.0, 12.0], 1.8);
        }
        Icon::SaveAs => {
            mask.rect_outline([3.0, 5.0], [17.0, 20.0], 1.6);
            mask.rect_outline([7.0, 5.0], [13.0, 10.0], 1.2);
            mask.line([19.0, 7.0], [19.0, 15.0], 1.8);
            mask.line([15.0, 11.0], [23.0, 11.0], 1.8);
        }
        Icon::Resize => {
            mask.polyline(&[[8.0, 4.0], [4.0, 4.0], [4.0, 8.0]], 1.6);
            mask.polyline(&[[16.0, 4.0], [20.0, 4.0], [20.0, 8.0]], 1.6);
            mask.polyline(&[[8.0, 20.0], [4.0, 20.0], [4.0, 16.0]], 1.6);
            mask.polyline(&[[16.0, 20.0], [20.0, 20.0], [20.0, 16.0]], 1.6);
            mask.rect_outline([8.0, 8.0], [16.0, 16.0], 1.2);
        }
        Icon::Recenter => {
            mask.rect_outline([4.0, 4.0], [20.0, 20.0], 1.4);
            mask.line([12.0, 7.0], [12.0, 17.0], 1.4);
            mask.line([7.0, 12.0], [17.0, 12.0], 1.4);
            mask.ring([12.0, 12.0], 3.2, 1.2);
        }
        Icon::Rulers => {
            mask.rect_outline([3.0, 8.0], [21.0, 16.0], 1.4);
            for x in [6.0, 9.0, 12.0, 15.0, 18.0] {
                mask.line([x, 9.0], [x, 12.0], 1.2);
            }
        }
        Icon::Grid => {
            for value in [4.0, 12.0, 20.0] {
                mask.line([value, 4.0], [value, 20.0], 1.3);
                mask.line([4.0, value], [20.0, value], 1.3);
            }
        }
        Icon::Layer => {
            mask.rect_outline([4.0, 6.0], [18.0, 19.0], 1.5);
            mask.polyline(&[[7.0, 5.0], [12.0, 3.0], [20.0, 6.0], [20.0, 16.0]], 1.3);
        }
        Icon::AddLayer => {
            mask.rect_outline([3.0, 7.0], [17.0, 19.0], 1.5);
            mask.polyline(&[[6.0, 5.0], [11.0, 3.0], [20.0, 6.0]], 1.3);
            mask.line([10.0, 13.0], [10.0, 19.0], 1.8);
            mask.line([7.0, 16.0], [13.0, 16.0], 1.8);
        }
        Icon::DeleteLayer => {
            mask.rect_outline([3.0, 7.0], [17.0, 19.0], 1.5);
            mask.polyline(&[[6.0, 5.0], [11.0, 3.0], [20.0, 6.0]], 1.3);
            mask.line([7.0, 16.0], [13.0, 16.0], 1.8);
        }
        Icon::DuplicateLayer => {
            mask.rect_outline([3.0, 8.0], [15.0, 20.0], 1.5);
            mask.rect_outline([8.0, 4.0], [21.0, 16.0], 1.5);
        }
        Icon::LayerUp => {
            mask.rect_outline([3.0, 13.0], [17.0, 21.0], 1.4);
            mask.line([12.0, 11.0], [12.0, 3.0], 1.8);
            mask.arrow_head([12.0, 3.0], [0.0, -1.0], 3.4);
        }
        Icon::LayerDown => {
            mask.rect_outline([3.0, 3.0], [17.0, 11.0], 1.4);
            mask.line([12.0, 13.0], [12.0, 21.0], 1.8);
            mask.arrow_head([12.0, 21.0], [0.0, 1.0], 3.4);
        }
        Icon::Eye => {
            mask.ellipse_outline([12.0, 12.0], 9.0, 5.5, 1.5);
            mask.disc([12.0, 12.0], 2.6);
        }
        Icon::EyeOff => {
            mask.ellipse_outline([12.0, 12.0], 9.0, 5.5, 1.5);
            mask.line([4.0, 20.0], [20.0, 4.0], 1.8);
        }
        Icon::Validate => {
            mask.polyline(&[[4.0, 12.0], [9.0, 18.0], [20.0, 5.0]], 2.4);
        }
        Icon::Cancel => {
            mask.line([5.0, 5.0], [19.0, 19.0], 2.2);
            mask.line([19.0, 5.0], [5.0, 19.0], 2.2);
        }
        Icon::SelectAll => {
            mask.rect_outline([4.0, 4.0], [20.0, 20.0], 1.4);
            mask.polyline(&[[8.0, 12.0], [11.0, 15.0], [16.0, 9.0]], 1.8);
        }
        Icon::Deselect => {
            mask.rect_outline([4.0, 4.0], [20.0, 20.0], 1.4);
            mask.line([8.0, 16.0], [16.0, 8.0], 1.6);
        }
        Icon::InvertSelection => {
            mask.ring([12.0, 12.0], 8.0, 1.6);
            mask.line([12.0, 4.0], [12.0, 20.0], 1.8);
            mask.disc([8.0, 12.0], 1.6);
        }
        Icon::Delete => {
            mask.rect_outline([6.0, 7.0], [18.0, 21.0], 1.6);
            mask.line([4.0, 7.0], [20.0, 7.0], 1.8);
            mask.line([9.0, 4.0], [15.0, 4.0], 1.8);
            mask.line([11.0, 4.0], [11.0, 7.0], 1.4);
            mask.line([13.0, 4.0], [13.0, 7.0], 1.4);
            mask.line([10.0, 11.0], [10.0, 18.0], 1.2);
            mask.line([14.0, 11.0], [14.0, 18.0], 1.2);
        }
        Icon::ClearLayer => {
            mask.rect_outline([3.0, 5.0], [15.0, 19.0], 1.5);
            mask.polygon(&[[11.0, 18.0], [16.0, 9.0], [21.0, 12.0], [16.0, 21.0]]);
            mask.line([14.0, 13.0], [19.0, 16.0], 1.2);
        }
        Icon::Zoom100 | Icon::Zoom200 | Icon::Zoom400 => {
            mask.ring([10.0, 10.0], 6.0, 1.8);
            mask.line([15.0, 15.0], [21.0, 21.0], 2.0);
            let dots = match icon {
                Icon::Zoom100 => 1,
                Icon::Zoom200 => 2,
                _ => 3,
            };
            for index in 0..dots {
                let x = 7.0 + index as f32 * 3.0;
                mask.disc([x, 10.0], 1.0);
            }
        }
        Icon::Recent => {
            mask.ring([12.0, 12.0], 8.0, 1.6);
            mask.line([12.0, 7.0], [12.0, 12.0], 1.8);
            mask.line([12.0, 12.0], [16.0, 14.0], 1.8);
            mask.arrow_head([5.0, 7.0], [-0.8, -0.6], 2.8);
        }
        Icon::MirrorH => {
            mask.line([4.0, 12.0], [20.0, 12.0], 1.5);
            mask.polyline(&[[9.0, 7.0], [5.0, 12.0], [9.0, 17.0]], 1.6);
            mask.polyline(&[[15.0, 7.0], [19.0, 12.0], [15.0, 17.0]], 1.6);
        }
        Icon::MirrorV => {
            mask.line([12.0, 4.0], [12.0, 20.0], 1.5);
            mask.polyline(&[[7.0, 9.0], [12.0, 5.0], [17.0, 9.0]], 1.6);
            mask.polyline(&[[7.0, 15.0], [12.0, 19.0], [17.0, 15.0]], 1.6);
        }
        Icon::Panels => {
            mask.rect_outline([3.0, 4.0], [21.0, 20.0], 1.6);
            mask.line([9.0, 4.0], [9.0, 20.0], 1.4);
            mask.line([15.0, 4.0], [15.0, 20.0], 1.4);
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_icon_has_a_valid_and_distinct_uv() {
        let mut seen = HashSet::new();
        for icon in Icon::ALL {
            let uv = icon.uv();
            assert!(uv.min.x >= 0.0 && uv.min.y >= 0.0, "{icon:?}");
            assert!(uv.max.x <= 1.0 && uv.max.y <= 1.0, "{icon:?}");
            assert!(uv.width() > 0.0 && uv.height() > 0.0, "{icon:?}");
            assert!(
                seen.insert((uv.min.x.to_bits(), uv.min.y.to_bits())),
                "{icon:?}"
            );
        }
        assert_eq!(seen.len(), Icon::ALL.len());
    }

    #[test]
    fn every_icon_has_non_zero_alpha_in_its_cell() {
        let atlas = generate_icon_atlas();
        assert_eq!(atlas.len(), ATLAS_WIDTH * ATLAS_HEIGHT * 4);

        for icon in Icon::ALL {
            let (origin_x, origin_y) = icon.cell_origin();
            let mut max_alpha = 0u8;
            for y in 0..CELL_SIZE {
                for x in 0..CELL_SIZE {
                    let index = ((origin_y + y) * ATLAS_WIDTH + origin_x + x) * 4;
                    assert_eq!(atlas[index], 255, "RGB doit rester neutre : {icon:?}");
                    max_alpha = max_alpha.max(atlas[index + 3]);
                }
            }
            assert!(max_alpha > 0, "cellule vide pour {icon:?}");

            let uv = icon.uv();
            let px = (uv.min.x * ATLAS_WIDTH as f32).floor() as usize;
            let py = (uv.min.y * ATLAS_HEIGHT as f32).floor() as usize;
            assert!(px >= origin_x && px < origin_x + CELL_SIZE, "{icon:?}");
            assert!(py >= origin_y && py < origin_y + CELL_SIZE, "{icon:?}");
        }
    }
}
