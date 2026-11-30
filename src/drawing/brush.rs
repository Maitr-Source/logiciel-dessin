#[derive(Debug, Clone, Copy, PartialEq)]
#[allow(dead_code)]
pub enum BrushMode {
    Paint,
    Erase,
    Smudge,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum BrushType {
    Standard = 0, // Pinceau rond classique (Gaussien)
    Pencil = 1,   // Crayon graphite / esquisse (Grain microporeux)
    InkPen = 2,   // Plume à encre / encrage net (Biseau orienté)
    Airbrush = 3, // Aérographe doux / dégradés (Particules diffuses)
    Marker = 4,   // Feutre / Marqueur (Biseauté rectangulaire)
}

#[allow(dead_code)]
impl BrushType {
    pub fn name(&self) -> &'static str {
        match self {
            BrushType::Standard => "Pinceau rond",
            BrushType::Pencil => "Crayon graphite",
            BrushType::InkPen => "Plume à encre",
            BrushType::Airbrush => "Aérographe doux",
            BrushType::Marker => "Feutre / Marqueur",
        }
    }

    pub fn apply_preset(&self, settings: &mut BrushSettings) {
        settings.brush_type = *self;
        match self {
            BrushType::Standard => {
                settings.size = 20.0;
                settings.opacity = 1.0;
                settings.hardness = 0.8;
                settings.spacing = 0.03; // 3% du diamètre pour tracé parfaitement continu
                settings.pressure_size = true;
                settings.pressure_opacity = true;
            }
            BrushType::Pencil => {
                settings.size = 5.0;
                settings.opacity = 0.85;
                settings.hardness = 0.95;
                settings.spacing = 0.025; // 2.5% pour dépôt graphite régulier
                settings.pressure_size = true;
                settings.pressure_opacity = true;
            }
            BrushType::InkPen => {
                settings.size = 8.0;
                settings.opacity = 1.0;
                settings.hardness = 1.0;
                settings.spacing = 0.025; // 2.5% pour encrage net sans crans
                settings.pressure_size = true;
                settings.pressure_opacity = false;
            }
            BrushType::Airbrush => {
                settings.size = 65.0;
                settings.opacity = 0.30;
                settings.hardness = 0.0;
                settings.spacing = 0.02; // 2% pour pulvérisation continue soyeuse sans anneaux
                settings.pressure_size = false;
                settings.pressure_opacity = true;
            }
            BrushType::Marker => {
                settings.size = 32.0;
                settings.opacity = 0.50;
                settings.hardness = 0.85;
                settings.spacing = 0.02; // 2% pour ruban feutre continu sans crénelage
                settings.pressure_size = false;
                settings.pressure_opacity = false;
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct BrushSettings {
    pub brush_type: BrushType,
    pub size: f32,
    pub opacity: f32,
    pub hardness: f32,
    pub spacing: f32,
    pub color: [f32; 4],
    pub pressure_size: bool,
    pub pressure_opacity: bool,
    pub mode: BrushMode,
    pub stabilization: f32, // 0.0 to 1.0 (0% to 100%)
}

impl Default for BrushSettings {
    fn default() -> Self {
        Self {
            brush_type: BrushType::Standard,
            size: 20.0,
            opacity: 1.0,
            hardness: 0.8,
            spacing: 0.03,               // 3% du diamètre pour tracé très lisse
            color: [0.1, 0.1, 0.1, 1.0], // Noir par défaut
            pressure_size: true,
            pressure_opacity: true,
            mode: BrushMode::Paint,
            stabilization: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub tilt: [f32; 2],
}

impl StrokePoint {
    #[allow(dead_code)]
    pub fn new(x: f32, y: f32, pressure: f32) -> Self {
        Self {
            x,
            y,
            pressure,
            tilt: [0.0, 0.0],
        }
    }

    #[allow(dead_code)]
    pub fn with_tilt(x: f32, y: f32, pressure: f32, tilt: [f32; 2]) -> Self {
        Self {
            x,
            y,
            pressure,
            tilt,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub struct DabInstance {
    pub position: [f32; 2], // 8 octets  - Offset 0  - Location 0 (Float32x2)
    pub radius: f32,        // 4 octets  - Offset 8  - Location 1 (Float32)
    pub hardness: f32,      // 4 octets  - Offset 12 - Location 2 (Float32)
    pub color: [f32; 4],    // 16 octets - Offset 16 - Location 3 (Float32x4)
    pub angle: f32,         // 4 octets  - Offset 32 - Location 4 (Float32)
    pub brush_type: u32,    // 4 octets  - Offset 36 - Location 5 (Uint32)
    pub tilt: [f32; 2],     // 8 octets  - Offset 40 - Location 6 (Float32x2)
    pub erase: u32,         // 4 octets  - Offset 48 - Location 7 (Uint32)
    pub _pad: [u32; 3],     // 12 octets - Offset 52 (Padding à 64 octets)
}

/// Modes de symétrie appliqués au moment de l'émission des dabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SymmetryMode {
    #[default]
    None,
    Horizontal,
    Vertical,
    Quad,
    Radial2,
    Radial4,
    Radial8,
}

impl SymmetryMode {
    /// Toutes les variantes, dans l'ordre de défilement de la touche `S`.
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Horizontal,
        Self::Vertical,
        Self::Quad,
        Self::Radial2,
        Self::Radial4,
        Self::Radial8,
    ];

    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "Aucune",
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
            Self::Quad => "Quadruple",
            Self::Radial2 => "Radial 2",
            Self::Radial4 => "Radial 4",
            Self::Radial8 => "Radial 8",
        }
    }

    /// Segments de guide a superposer sur la toile, en coordonnees canvas.
    /// Les axes passes par le centre representent exactement les invariances
    /// utilisees par [`transform_dab`]. Les segments sont bornes a la toile.
    pub fn guide_segments(self, width: u32, height: u32) -> Vec<([f32; 2], [f32; 2])> {
        if self == Self::None {
            return Vec::new();
        }
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let mut segments = Vec::new();
        let vertical_axes = matches!(
            self,
            Self::Vertical | Self::Quad | Self::Radial4 | Self::Radial8
        );
        let horizontal_axes = matches!(
            self,
            Self::Horizontal | Self::Quad | Self::Radial2 | Self::Radial4 | Self::Radial8
        );
        if horizontal_axes {
            segments.push(([0.0, cy], [width as f32, cy]));
        }
        if vertical_axes {
            segments.push(([cx, 0.0], [cx, height as f32]));
        }
        if self == Self::Radial8 {
            let radius = cx.min(cy);
            for offset in [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4] {
                let dx = radius * offset.cos();
                let dy = radius * offset.sin();
                segments.push(([cx - dx, cy - dy], [cx + dx, cy + dy]));
            }
        }
        segments
    }

    /// Nombre de dabs émis pour un dab source (le mode `None` émet l'original).
    pub fn count(self) -> usize {
        match self {
            Self::None => 1,
            Self::Horizontal | Self::Vertical | Self::Radial2 => 2,
            Self::Quad | Self::Radial4 => 4,
            Self::Radial8 => 8,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|mode| mode.name().eq_ignore_ascii_case(name))
            .copied()
            .or_else(|| match name.trim().to_ascii_lowercase().as_str() {
                "none" | "off" => Some(Self::None),
                "h" => Some(Self::Horizontal),
                "v" => Some(Self::Vertical),
                "quad" => Some(Self::Quad),
                "r2" => Some(Self::Radial2),
                "r4" => Some(Self::Radial4),
                "r8" => Some(Self::Radial8),
                _ => None,
            })
    }
}

/// Réglage de symétrie conservé dans `DrawingApp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SymmetrySettings {
    pub mode: SymmetryMode,
}

impl SymmetrySettings {
    pub fn cycle(&mut self) -> SymmetryMode {
        self.mode = self.mode.next();
        self.mode
    }
}

/// Applique la transformation de symétrie à un point de la toile.
///
/// L'index 0 (comme le mode [`SymmetryMode::None`]) renvoie le point inchangé.
/// La convention est exactement celle de [`transform_dab`] :
/// - `Horizontal` et `Vertical` miroitent autour de l'axe médian de la toile
///   (`y = height / 2` et `x = width / 2`) ;
/// - `Quad` combine les deux miroirs selon les bits de `index` : bit 0 pour le
///   miroir horizontal, bit 1 pour le miroir vertical ;
/// - `Radial2`, `Radial4` et `Radial8` tournent autour du centre de la toile
///   d'un angle `-2 * PI * index / steps`, dans la convention de
///   [`rotate_2d`] (x vers y, visuellement horaire car l'axe y descend).
///
/// Cette fonction est aussi utilisée par les formes pour transformer leurs
/// extrémités avant rastérisation, afin que formes et dabs partagent la même
/// géométrie de symétrie.
pub fn transform_point(
    point: [f32; 2],
    mode: SymmetryMode,
    index: usize,
    canvas_width: u32,
    canvas_height: u32,
) -> [f32; 2] {
    if index == 0 || mode == SymmetryMode::None {
        return point;
    }

    match mode {
        SymmetryMode::None => point,
        SymmetryMode::Horizontal => [point[0], canvas_height as f32 - point[1]],
        SymmetryMode::Vertical => [canvas_width as f32 - point[0], point[1]],
        SymmetryMode::Quad => {
            let mut out = point;
            let mirror_h = index & 1 != 0;
            let mirror_v = index & 2 != 0;
            if mirror_h {
                out[0] = canvas_width as f32 - point[0];
            }
            if mirror_v {
                out[1] = canvas_height as f32 - point[1];
            }
            out
        }
        SymmetryMode::Radial2 | SymmetryMode::Radial4 | SymmetryMode::Radial8 => {
            let steps = mode.count();
            let theta = -2.0 * std::f32::consts::PI * (index as f32 / steps as f32);
            let cx = canvas_width as f32 * 0.5;
            let cy = canvas_height as f32 * 0.5;
            let rotated = rotate_2d([point[0] - cx, point[1] - cy], theta);
            [cx + rotated[0], cy + rotated[1]]
        }
    }
}

/// Applique une symétrie à un dab source. L'index 0 est toujours le dab
/// original : les positions, angles et inclinaisons sont transformés ensemble.
pub fn transform_dab(
    dab: DabInstance,
    mode: SymmetryMode,
    index: usize,
    canvas_width: u32,
    canvas_height: u32,
) -> DabInstance {
    if index == 0 || mode == SymmetryMode::None {
        return dab;
    }

    let mut out = dab;
    out.position = transform_point(dab.position, mode, index, canvas_width, canvas_height);

    match mode {
        SymmetryMode::None => {}
        SymmetryMode::Horizontal => {
            out.angle = -dab.angle;
            out.tilt = [dab.tilt[0], -dab.tilt[1]];
        }
        SymmetryMode::Vertical => {
            out.angle = std::f32::consts::PI - dab.angle;
            out.tilt = [-dab.tilt[0], dab.tilt[1]];
        }
        SymmetryMode::Quad => {
            let mirror_h = index & 1 != 0;
            let mirror_v = index & 2 != 0;
            if mirror_h {
                out.angle = std::f32::consts::PI - out.angle;
                out.tilt[0] = -out.tilt[0];
            }
            if mirror_v {
                out.angle = -out.angle;
                out.tilt[1] = -out.tilt[1];
            }
        }
        SymmetryMode::Radial2 | SymmetryMode::Radial4 | SymmetryMode::Radial8 => {
            let steps = mode.count();
            let theta = -2.0 * std::f32::consts::PI * (index as f32 / steps as f32);
            out.angle = dab.angle + theta;
            out.tilt = rotate_2d(dab.tilt, theta);
        }
    }

    out
}

/// Étend une liste de dabs avec toutes les variantes de symétrie demandées.
pub fn expand_symmetry(
    dabs: &[DabInstance],
    mode: SymmetryMode,
    canvas_width: u32,
    canvas_height: u32,
) -> Vec<DabInstance> {
    if mode == SymmetryMode::None {
        return dabs.to_vec();
    }
    let mut out = Vec::with_capacity(dabs.len() * mode.count());
    for dab in dabs {
        for index in 0..mode.count() {
            out.push(transform_dab(
                *dab,
                mode,
                index,
                canvas_width,
                canvas_height,
            ));
        }
    }
    out
}

/// Angle tangent d'une trajectoire : `atan2(dy, dx)`, avec conservation de
/// l'angle précédent lorsque le déplacement est nul (évite les sauts brutaux).
pub fn compute_tangent_angle(dx: f32, dy: f32, prev_angle: f32) -> f32 {
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        prev_angle
    } else {
        dy.atan2(dx)
    }
}

/// Applique la matrice de rotation 2D usuelle à un point.
pub fn rotate_2d(point: [f32; 2], theta: f32) -> [f32; 2] {
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    [
        point[0] * cos_t - point[1] * sin_t,
        point[0] * sin_t + point[1] * cos_t,
    ]
}

/// Facteur de déformation de la pointe selon l'inclinaison du stylet (tiltX, tiltY).
/// Les composantes sont bornées à [-1.0, 1.0] avant calcul de la norme.
pub fn tilt_modulation_factor(tilt: [f32; 2]) -> f32 {
    let tx = tilt[0].clamp(-1.0, 1.0);
    let ty = tilt[1].clamp(-1.0, 1.0);
    (1.0 + tx * tx + ty * ty).sqrt()
}

/// Profil radial d'opacité d'un dab : plateau plein jusqu'à `hardness`,
/// puis décroissance linéaire jusqu'au bord.
pub fn evaluate_radial_hardness(dist_norm: f32, hardness: f32) -> f32 {
    let d = dist_norm.clamp(0.0, 1.0);
    let h = hardness.clamp(0.0, 1.0);
    if d <= h {
        1.0
    } else if h >= 1.0 {
        0.0
    } else {
        let t = (d - h) / (1.0 - h);
        (1.0 - t).clamp(0.0, 1.0)
    }
}

/// Évalue la spline cubique de Catmull-Rom au paramètre t in [0.0, 1.0]
/// C(t) = 0.5 * [(2*P1) + (-P0 + P2)*t + (2*P0 - 5*P1 + 4*P2 - P3)*t^2 + (-P0 + 3*P1 - 3*P2 + P3)*t^3]
pub fn catmull_rom(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2], t: f32) -> [f32; 2] {
    let t2 = t * t;
    let t3 = t2 * t;

    let a0_x = 2.0 * p1[0];
    let a1_x = -p0[0] + p2[0];
    let a2_x = 2.0 * p0[0] - 5.0 * p1[0] + 4.0 * p2[0] - p3[0];
    let a3_x = -p0[0] + 3.0 * p1[0] - 3.0 * p2[0] + p3[0];

    let a0_y = 2.0 * p1[1];
    let a1_y = -p0[1] + p2[1];
    let a2_y = 2.0 * p0[1] - 5.0 * p1[1] + 4.0 * p2[1] - p3[1];
    let a3_y = -p0[1] + 3.0 * p1[1] - 3.0 * p2[1] + p3[1];

    let x = 0.5 * (a0_x + a1_x * t + a2_x * t2 + a3_x * t3);
    let y = 0.5 * (a0_y + a1_y * t + a2_y * t2 + a3_y * t3);
    [x, y]
}

/// Dérivée analytique C'(t) de la spline cubique de Catmull-Rom
/// C'(t) = 0.5 * [(-P0 + P2) + 2*(2*P0 - 5*P1 + 4*P2 - P3)*t + 3*(-P0 + 3*P1 - 3*P2 + P3)*t^2]
pub fn catmull_rom_derivative(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let a1_x = -p0[0] + p2[0];
    let a2_x = 2.0 * p0[0] - 5.0 * p1[0] + 4.0 * p2[0] - p3[0];
    let a3_x = -p0[0] + 3.0 * p1[0] - 3.0 * p2[0] + p3[0];

    let a1_y = -p0[1] + p2[1];
    let a2_y = 2.0 * p0[1] - 5.0 * p1[1] + 4.0 * p2[1] - p3[1];
    let a3_y = -p0[1] + 3.0 * p1[1] - 3.0 * p2[1] + p3[1];

    let vx = 0.5 * (a1_x + 2.0 * a2_x * t + 3.0 * a3_x * t * t);
    let vy = 0.5 * (a1_y + 2.0 * a2_y * t + 3.0 * a3_y * t * t);
    [vx, vy]
}

fn normalize_angle(mut a: f32) -> f32 {
    while a > std::f32::consts::PI {
        a -= 2.0 * std::f32::consts::PI;
    }
    while a < -std::f32::consts::PI {
        a += 2.0 * std::f32::consts::PI;
    }
    a
}

pub struct StrokeInterpolator {
    points: Vec<StrokePoint>,
    filtered_pos: Option<[f32; 2]>,
    dist_accumulator: f32,
    last_angle: f32,
}

impl Default for StrokeInterpolator {
    fn default() -> Self {
        Self::new()
    }
}

impl StrokeInterpolator {
    pub fn new() -> Self {
        Self {
            points: Vec::with_capacity(8),
            filtered_pos: None,
            dist_accumulator: 0.0,
            last_angle: 0.0,
        }
    }

    /// Filtre passe-bas exponentiel de stabilisation :
    /// P_filtre = P_prec + (P_cible - P_prec) * factor
    /// où factor = (1.0 - stabilization).clamp(0.02, 1.0) (ou 1:1 si stabilization <= 0.001)
    pub fn filter_position(&mut self, target: [f32; 2], stabilization: f32) -> [f32; 2] {
        if !target[0].is_finite() || !target[1].is_finite() {
            return self.filtered_pos.unwrap_or([0.0, 0.0]);
        }

        if stabilization <= 0.001 {
            self.filtered_pos = Some(target);
            return target;
        }

        let prev = match self.filtered_pos {
            Some(p) => p,
            None => {
                self.filtered_pos = Some(target);
                return target;
            }
        };

        let factor = (1.0 - stabilization).clamp(0.02, 1.0);
        let fx = prev[0] + (target[0] - prev[0]) * factor;
        let fy = prev[1] + (target[1] - prev[1]) * factor;
        let filtered = [fx, fy];
        self.filtered_pos = Some(filtered);
        filtered
    }

    #[allow(dead_code)]
    pub fn last_angle(&self) -> f32 {
        self.last_angle
    }

    #[allow(dead_code)]
    pub fn set_last_angle(&mut self, angle: f32) {
        self.last_angle = angle;
    }

    pub fn make_dab(point: &StrokePoint, settings: &BrushSettings, angle: f32) -> DabInstance {
        let radius = if settings.pressure_size {
            (settings.size * (0.1 + 0.9 * point.pressure) * 0.5).max(0.5)
        } else {
            (settings.size * 0.5).max(0.5)
        };

        let alpha = if settings.pressure_opacity {
            settings.opacity * (0.15 + 0.85 * point.pressure)
        } else {
            settings.opacity
        };

        let mut dab_color = settings.color;
        dab_color[3] = alpha;

        DabInstance {
            position: [point.x, point.y],
            radius,
            hardness: settings.hardness.clamp(0.0, 1.0),
            color: dab_color,
            angle,
            brush_type: settings.brush_type as u32,
            tilt: point.tilt,
            erase: if settings.mode == BrushMode::Erase {
                1
            } else {
                0
            },
            _pad: [0; 3],
        }
    }

    pub fn start(&mut self, point: StrokePoint, settings: &BrushSettings) -> Vec<DabInstance> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Vec::new();
        }

        let filt_xy = self.filter_position([point.x, point.y], settings.stabilization);
        let filtered_point = StrokePoint {
            x: filt_xy[0],
            y: filt_xy[1],
            pressure: point.pressure,
            tilt: point.tilt,
        };

        self.points.clear();
        self.points.push(filtered_point);
        self.dist_accumulator = 0.0;

        vec![Self::make_dab(&filtered_point, settings, self.last_angle)]
    }

    pub fn push_point(&mut self, next: StrokePoint, settings: &BrushSettings) -> Vec<DabInstance> {
        if !next.x.is_finite() || !next.y.is_finite() {
            return Vec::new();
        }

        let filt_xy = self.filter_position([next.x, next.y], settings.stabilization);
        let filtered_next = StrokePoint {
            x: filt_xy[0],
            y: filt_xy[1],
            pressure: next.pressure,
            tilt: next.tilt,
        };

        if self.points.is_empty() {
            return self.start(next, settings);
        }

        let Some(&p_prev) = self.points.last() else {
            return Vec::new();
        };
        let dx = filtered_next.x - p_prev.x;
        let dy = filtered_next.y - p_prev.y;
        let chord_dist = (dx * dx + dy * dy).sqrt();
        if chord_dist < 0.0001 {
            return Vec::new();
        }

        self.points.push(filtered_next);
        let n = self.points.len();

        // Les 4 points de contrôle pour interpoler entre points[n-2] et points[n-1]
        let p1 = [self.points[n - 2].x, self.points[n - 2].y];
        let p2 = [self.points[n - 1].x, self.points[n - 1].y];

        let p0 = if n >= 3 {
            [self.points[n - 3].x, self.points[n - 3].y]
        } else {
            p1 // Début de trait : duplicate P0 = P1
        };

        // Fin de trait actuelle : duplicate P3 = P2
        let p3 = p2;

        let p1_pt = self.points[n - 2];
        let p2_pt = self.points[n - 1];

        let mut dabs = Vec::with_capacity(16);

        // Sous-division du segment cubique : il suffit de descendre sous la
        // distance entre dabs (`step`) pour un espacement régulier. L'ancien
        // minimum de 32 évaluations gaspillait ~31 calculs de spline par
        // événement souris pour un déplacement d'un pixel.
        let step = (settings.size * settings.spacing).max(1.0);
        let num_steps = ((chord_dist / step) * 2.0).ceil() as usize;
        let num_steps = num_steps.clamp(4, 256);
        let mut prev_pos = p1;
        let mut prev_t = 0.0;

        for step_idx in 1..=num_steps {
            let t = step_idx as f32 / num_steps as f32;
            let curr_pos = catmull_rom(p0, p1, p2, p3, t);
            let seg_dx = curr_pos[0] - prev_pos[0];
            let seg_dy = curr_pos[1] - prev_pos[1];
            let seg_len = (seg_dx * seg_dx + seg_dy * seg_dy).sqrt();

            if seg_len < 1e-6 {
                continue;
            }

            let mut segment_covered = 0.0;
            while self.dist_accumulator + (seg_len - segment_covered) >= step {
                let needed = step - self.dist_accumulator;
                segment_covered += needed;
                self.dist_accumulator = 0.0;

                let frac = (segment_covered / seg_len).clamp(0.0, 1.0);
                let dab_pos = [prev_pos[0] + seg_dx * frac, prev_pos[1] + seg_dy * frac];

                let dab_t = prev_t + (t - prev_t) * frac;

                // Calcul de la dérivée et de l'angle theta lissé
                let deriv = catmull_rom_derivative(p0, p1, p2, p3, dab_t);
                let v_len_sq = deriv[0] * deriv[0] + deriv[1] * deriv[1];
                let angle = if v_len_sq > 1e-8 {
                    let theta = deriv[1].atan2(deriv[0]);
                    if self.points.len() <= 2 && dabs.is_empty() {
                        self.last_angle = theta;
                        theta
                    } else {
                        let diff = normalize_angle(theta - self.last_angle);
                        let smoothed = self.last_angle + diff * 0.25;
                        self.last_angle = smoothed;
                        smoothed
                    }
                } else {
                    self.last_angle
                };

                let interp_pressure = p1_pt.pressure + (p2_pt.pressure - p1_pt.pressure) * dab_t;
                let interp_tilt = [
                    p1_pt.tilt[0] + (p2_pt.tilt[0] - p1_pt.tilt[0]) * dab_t,
                    p1_pt.tilt[1] + (p2_pt.tilt[1] - p1_pt.tilt[1]) * dab_t,
                ];

                let pt = StrokePoint {
                    x: dab_pos[0],
                    y: dab_pos[1],
                    pressure: interp_pressure,
                    tilt: interp_tilt,
                };

                dabs.push(Self::make_dab(&pt, settings, angle));
            }

            self.dist_accumulator += seg_len - segment_covered;
            prev_pos = curr_pos;
            prev_t = t;
        }

        // Garde un buffer de points borné (les 4 derniers suffisent pour la spline)
        if self.points.len() > 8 {
            let drain_count = self.points.len() - 4;
            self.points.drain(0..drain_count);
        }

        dabs
    }

    #[allow(dead_code)]
    pub fn end(&mut self) -> Vec<DabInstance> {
        self.points.clear();
        self.filtered_pos = None;
        self.dist_accumulator = 0.0;
        Vec::new()
    }
}

// ---------------------------------------------------------------------------
// Génération procédurale de l'atlas de textures de brosses (2D Array Texture)
// ---------------------------------------------------------------------------

pub const BRUSH_ATLAS_WIDTH: u32 = 256;
pub const BRUSH_ATLAS_HEIGHT: u32 = 256;
pub const BRUSH_ATLAS_LAYERS: u32 = 5;

pub fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(dead_code)]
fn hash2(x: f32, y: f32) -> f32 {
    let sin_val = ((x * 12.9898 + y * 78.233).sin() * 43_758.547).fract();
    sin_val.abs()
}

#[allow(dead_code)]
fn value_noise(x: f32, y: f32) -> f32 {
    let ix = x.floor();
    let iy = y.floor();
    let fx = x - ix;
    let fy = y - iy;
    let wx = fx * fx * (3.0 - 2.0 * fx);
    let wy = fy * fy * (3.0 - 2.0 * fy);

    let v00 = hash2(ix, iy);
    let v10 = hash2(ix + 1.0, iy);
    let v01 = hash2(ix, iy + 1.0);
    let v11 = hash2(ix + 1.0, iy + 1.0);

    let top = v00 * (1.0 - wx) + v10 * wx;
    let btm = v01 * (1.0 - wx) + v11 * wx;
    top * (1.0 - wy) + btm * wy
}

/// Génère le masque 8-bit (256x256) pour une couche d'atlas donnée :
/// - Layer 0 : Standard soft round (profil gaussien doux)
/// - Layer 1 : Graphite pencil (grain microporeux)
/// - Layer 2 : Inking pen (plume à encre biseautée)
/// - Layer 3 : Airbrush (aérographe stochastique diffus)
/// - Layer 4 : Marker (feutre biseauté rectangulaire)
pub fn generate_brush_mask_layer(layer: usize) -> Vec<u8> {
    let width = BRUSH_ATLAS_WIDTH as usize;
    let height = BRUSH_ATLAS_HEIGHT as usize;
    let mut data = vec![0u8; width * height];

    let cx = (width as f32) * 0.5;
    let cy = (height as f32) * 0.5;
    let radius_norm = cx;

    for y in 0..height {
        for x in 0..width {
            // Règle stricte : les bords extérieurs sont strictement nuls (alpha == 0) pour éliminer tout débordement
            if x == 0 || x == width - 1 || y == 0 || y == height - 1 {
                data[y * width + x] = 0;
                continue;
            }

            let u = (x as f32 + 0.5 - cx) / radius_norm; // [-1.0, 1.0]
            let v = (y as f32 + 0.5 - cy) / radius_norm; // [-1.0, 1.0]
            let r = (u * u + v * v).sqrt();

            if r >= 1.0 {
                data[y * width + x] = 0;
                continue;
            }

            let alpha_f32 = match layer {
                0 => {
                    // Pinceau rond standard : disque unitaire plein franc
                    if r > 1.0 { 0.0 } else { 1.0 }
                }
                1 => {
                    // Crayon graphite : profil de mine arrondie (le grain papier est modulé en espace canevas dans le shader)
                    let d = r.clamp(0.0, 1.0);
                    let profile = (1.0 - d.powf(1.8)).max(0.0);
                    let edge = 1.0 - smoothstep(0.85, 1.0, d);
                    profile * edge
                }
                2 => {
                    // Plume à encre biseautée (chisel / beveled edge net)
                    let d = ((u / 0.85).powi(2) + (v / 0.40).powi(2)).sqrt();
                    if d > 1.0 { 0.0 } else { 1.0 }
                }
                3 => {
                    // Aérographe doux : dégradé quadratique soyeux continu sans speckle dab-local
                    let d = r.clamp(0.0, 1.0);
                    let falloff = (1.0 - d * d) * (1.0 - d * d);
                    falloff * (1.0 - smoothstep(0.88, 1.0, d))
                }
                4 => {
                    // Feutre / Marqueur : rectangle biseauté à coins arrondis (stadium / capsule)
                    let half_w = 0.75;
                    let half_h = 0.40;
                    let radius_corner = 0.18;
                    let qx = (u.abs() - (half_w - radius_corner)).max(0.0);
                    let qy = (v.abs() - (half_h - radius_corner)).max(0.0);
                    let corner_d = (qx * qx + qy * qy).sqrt();
                    if corner_d >= radius_corner {
                        0.0
                    } else {
                        1.0 - smoothstep(radius_corner * 0.75, radius_corner, corner_d)
                    }
                }
                _ => 0.0,
            };

            let byte_val = (alpha_f32.clamp(0.0, 1.0) * 255.0).round() as u8;
            data[y * width + x] = byte_val;
        }
    }

    // Assure que le pixel central (cx, cy) a une opacité élevée (> 0.5 soit > 128)
    let center_idx = (cy as usize) * width + (cx as usize);
    if data[center_idx] < 130 {
        data[center_idx] = 255;
    }

    data
}

/// Génère les 5 couches complètes d'atlas de textures sous forme de tampon contigu (5 x 256 x 256 octets)
pub fn generate_brush_atlas_data() -> Vec<u8> {
    let mut atlas =
        Vec::with_capacity((BRUSH_ATLAS_LAYERS * BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize);
    for layer in 0..BRUSH_ATLAS_LAYERS as usize {
        let layer_data = generate_brush_mask_layer(layer);
        atlas.extend_from_slice(&layer_data);
    }
    atlas
}
