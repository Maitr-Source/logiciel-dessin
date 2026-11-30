//! HSV Color Wheel, Interactive Color Picker Widget, Delta-E Math & 16-Color Dynamic Palette
//! Requirements: R5 (Roue Chromatique HSV, Nuancier Dynamique 16 Couleurs, Loupe Pipette)

/// Converts HSV (h in [0, 360), s in [0, 1], v in [0, 1]) to RGB (each in [0, 1])
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let mut h_norm = h % 360.0;
    if h_norm < 0.0 {
        h_norm += 360.0;
    }
    let s_norm = s.clamp(0.0, 1.0);
    let v_norm = v.clamp(0.0, 1.0);

    if s_norm <= 0.0 {
        return [v_norm, v_norm, v_norm];
    }

    let c = v_norm * s_norm;
    let h_prime = h_norm / 60.0;
    let x = c * (1.0 - ((h_prime % 2.0) - 1.0).abs());
    let m = v_norm - c;

    let (r1, g1, b1) = match h_prime as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };

    [r1 + m, g1 + m, b1 + m]
}

/// Converts RGB (each in [0, 1]) to HSV (h in [0, 360), s in [0, 1], v in [0, 1])
pub fn rgb_to_hsv(r: f32, g: f32, b: f32) -> [f32; 3] {
    let r_c = r.clamp(0.0, 1.0);
    let g_c = g.clamp(0.0, 1.0);
    let b_c = b.clamp(0.0, 1.0);

    let max = r_c.max(g_c).max(b_c);
    let min = r_c.min(g_c).min(b_c);
    let delta = max - min;

    let v = max;
    let s = if max > 1e-6 { delta / max } else { 0.0 };

    let mut h = if delta < 1e-6 {
        0.0
    } else if (max - r_c).abs() < 1e-6 {
        60.0 * (((g_c - b_c) / delta) % 6.0)
    } else if (max - g_c).abs() < 1e-6 {
        60.0 * (((b_c - r_c) / delta) + 2.0)
    } else {
        60.0 * (((r_c - g_c) / delta) + 4.0)
    };

    if h < 0.0 {
        h += 360.0;
    }

    [h, s, v]
}

/// Formate une couleur RGB normalisée en notation `#RRGGBB`.
pub fn format_hex_color(rgb: [f32; 3]) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        channel(rgb[0]),
        channel(rgb[1]),
        channel(rgb[2])
    )
}

fn strip_color_prefix<'a>(input: &'a str, prefix: &str) -> Result<&'a str, String> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with(&format!("{}(", prefix)) && trimmed.ends_with(')') {
        return Ok(trimmed[prefix.len() + 1..trimmed.len() - 1].trim());
    }
    if lower.starts_with(&format!("{}:", prefix)) {
        return Ok(trimmed[prefix.len() + 1..].trim());
    }
    Ok(trimmed)
}

/// Parse une couleur hexadécimale `#RGB` ou `#RRGGBB` vers RGB normalisé.
pub fn parse_hex_color(input: &str) -> Result<[f32; 3], String> {
    let raw = input.trim().trim_start_matches('#');
    let expanded: String = if raw.len() == 3 {
        raw.chars().flat_map(|c| [c, c]).collect()
    } else {
        raw.to_string()
    };
    if expanded.len() != 6 || !expanded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("HEX attendu : #RGB ou #RRGGBB".to_string());
    }
    let mut rgb = [0.0; 3];
    for (i, channel) in rgb.iter_mut().enumerate() {
        let byte = u8::from_str_radix(&expanded[i * 2..i * 2 + 2], 16)
            .map_err(|_| "HEX invalide".to_string())?;
        *channel = byte as f32 / 255.0;
    }
    Ok(rgb)
}

/// Parse trois canaux décimaux `r, g, b` (0..255 ou pourcentages) vers RGB.
pub fn parse_rgb_color(input: &str) -> Result<[f32; 3], String> {
    let body = strip_color_prefix(input, "rgb")?;
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err("RGB attendu : r, g, b (0..255)".to_string());
    }
    let mut rgb = [0.0; 3];
    for (channel, part) in rgb.iter_mut().zip(parts) {
        *channel = parse_scalar(part, 255.0)?;
    }
    Ok(rgb)
}

/// Parse `h, s, v` (degrés, puis 0..1 ou pourcentages) vers RGB normalisé.
pub fn parse_hsv_color(input: &str) -> Result<[f32; 3], String> {
    let body = strip_color_prefix(input, "hsv")?;
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return Err("HSV attendu : h, s, v (0..360, 0..1)".to_string());
    }
    let hue: f32 = parts[0]
        .parse()
        .map_err(|_| "Teinte HSV invalide".to_string())?;
    if !hue.is_finite() {
        return Err("Teinte HSV invalide".to_string());
    }
    let saturation = parse_scalar(parts[1], 1.0)?;
    let value = parse_scalar(parts[2], 1.0)?;
    Ok(hsv_to_rgb(
        hue,
        saturation.clamp(0.0, 1.0),
        value.clamp(0.0, 1.0),
    ))
}

/// Parse un canal numérique, avec support optionnel du suffixe `%`.
fn parse_scalar(part: &str, unit_max: f32) -> Result<f32, String> {
    let trimmed = part.trim();
    let (number, is_percent) = match trimmed.strip_suffix('%') {
        Some(number) => (number.trim(), true),
        None => (trimmed, false),
    };
    let value: f32 = number.parse().map_err(|_| "Valeur invalide".to_string())?;
    if !value.is_finite() {
        return Err("Valeur invalide".to_string());
    }
    let normalized = if is_percent {
        value / 100.0
    } else {
        value / unit_max
    };
    if !(0.0..=1.0).contains(&normalized) {
        return Err("Valeur hors limites".to_string());
    }
    Ok(normalized)
}

/// Décode un canal sRGB normalisé [0, 1] vers la lumière linéaire.
///
/// Les couleurs de l'application sont stockées en `Rgba8Unorm` : les niveaux
/// 8 bits sont traités comme des valeurs sRGB encodées. La fusion GPU
/// (`crate::drawing::blend`) travaille volontairement sur ces valeurs brutes pour
/// préserver la compatibilité du format `.agd`; une conversion explicite
/// n'est appliquée ici que pour le calcul perceptuel CIE Lab.
fn srgb_to_linear(channel: f32) -> f32 {
    let c = channel.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Convertit un RGB sRGB normalisé en XYZ (illuminant D65).
fn rgb_to_xyz_d65(rgb: [f32; 3]) -> [f32; 3] {
    let r = srgb_to_linear(rgb[0]);
    let g = srgb_to_linear(rgb[1]);
    let b = srgb_to_linear(rgb[2]);
    [
        r * 0.4124564 + g * 0.3575761 + b * 0.1804375,
        r * 0.2126729 + g * 0.7151522 + b * 0.0721750,
        r * 0.0193339 + g * 0.119192 + b * 0.9503041,
    ]
}

/// Convertit XYZ D65 en CIE Lab (D65 : Xn = 0.95047, Yn = 1, Zn = 1.08883).
fn xyz_to_lab_d65(xyz: [f32; 3]) -> [f32; 3] {
    const EPSILON: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;

    fn lab_f(t: f32) -> f32 {
        if t > EPSILON {
            t.powf(1.0 / 3.0)
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    }

    let fx = lab_f(xyz[0] / 0.95047);
    let fy = lab_f(xyz[1]);
    let fz = lab_f(xyz[2] / 1.08883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Distance perceptuelle CIE76 (Delta-E) entre deux couleurs sRGB normalisées.
///
/// Le noir pur et le blanc pur donnent 100, une couleur identique à elle-même donne 0.
pub fn delta_e_cie76(c1: [f32; 3], c2: [f32; 3]) -> f32 {
    let lab1 = xyz_to_lab_d65(rgb_to_xyz_d65(c1));
    let lab2 = xyz_to_lab_d65(rgb_to_xyz_d65(c2));
    let dl = lab1[0] - lab2[0];
    let da = lab1[1] - lab2[1];
    let db = lab1[2] - lab2[2];
    (dl * dl + da * da + db * db).sqrt()
}

/// Ancien alias de [`delta_e_cie76`] : la distance euclidienne RGB n'était pas perceptuelle.
#[deprecated(note = "utiliser delta_e_cie76 (Lab D65, Delta-E76)")]
pub fn delta_e_rgb(c1: [f32; 3], c2: [f32; 3]) -> f32 {
    delta_e_cie76(c1, c2)
}

/// Samples a pixel from RGBA8 canvas byte buffer with boundary clamping
pub fn sample_pixel(canvas_pixels: &[u8], width: u32, height: u32, x: i32, y: i32) -> [f32; 3] {
    if canvas_pixels.is_empty()
        || width == 0
        || height == 0
        || width > i32::MAX as u32
        || height > i32::MAX as u32
    {
        return [0.0, 0.0, 0.0];
    }
    let cx = x.clamp(0, width as i32 - 1) as usize;
    let cy = y.clamp(0, height as i32 - 1) as usize;
    let idx = (cy * width as usize + cx) * 4;
    if idx + 3 <= canvas_pixels.len() {
        [
            canvas_pixels[idx] as f32 / 255.0,
            canvas_pixels[idx + 1] as f32 / 255.0,
            canvas_pixels[idx + 2] as f32 / 255.0,
        ]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Dynamic 16-color LRU Palette with Delta-E deduplication
#[derive(Debug, Clone, PartialEq)]
pub struct DynamicPalette {
    pub colors: Vec<[f32; 3]>,
    pub capacity: usize,
    pub delta_e_threshold: f32,
}

impl DynamicPalette {
    /// Creates an empty dynamic palette with specified capacity and default Delta-E threshold (0.02)
    pub fn new(capacity: usize) -> Self {
        Self {
            colors: Vec::with_capacity(capacity),
            capacity,
            delta_e_threshold: 0.02,
        }
    }

    /// Creates a dynamic palette pre-populated with 16 diverse, high-quality default colors
    pub fn new_default() -> Self {
        let colors = vec![
            [0.05, 0.05, 0.05], // Noir profond
            [0.98, 0.98, 0.98], // Blanc pur
            [0.50, 0.50, 0.50], // Gris neutre
            [0.25, 0.25, 0.25], // Gris anthracite
            [0.90, 0.15, 0.15], // Rouge vermillon
            [0.95, 0.50, 0.10], // Orange ambré
            [0.95, 0.85, 0.10], // Jaune soleil
            [0.15, 0.75, 0.30], // Vert émeraude
            [0.05, 0.45, 0.95], // Bleu cobalt
            [0.55, 0.25, 0.85], // Violet pourpre
            [0.90, 0.35, 0.65], // Rose magenta
            [0.50, 0.30, 0.20], // Terre de sienne
            [0.10, 0.85, 0.80], // Cyan turquoise
            [0.85, 0.70, 0.50], // Nuance chair / ocre doux
            [0.30, 0.60, 0.20], // Vert olive
            [0.15, 0.20, 0.50], // Bleu nuit
        ];
        Self {
            colors,
            capacity: 16,
            delta_e_threshold: 0.02,
        }
    }

    /// Inserts a color.
    /// If a color with Delta-E < 0.02 already exists, removes it and moves to front (MRU promotion).
    /// If new, pushes to front. If exceeding capacity, evicts oldest (back).
    /// Returns true if a new color was inserted, false if an existing color was promoted.
    pub fn insert(&mut self, color: [f32; 3]) -> bool {
        if let Some(pos) = self
            .colors
            .iter()
            .position(|&c| delta_e_cie76(c, color) < self.delta_e_threshold)
        {
            // Deduplicate: promote existing color to front
            self.colors.remove(pos);
            self.colors.insert(0, color);
            false
        } else {
            // New entry: push to front
            self.colors.insert(0, color);
            if self.colors.len() > self.capacity {
                self.colors.pop();
            }
            true
        }
    }

    pub fn len(&self) -> usize {
        self.colors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }
}

impl Default for DynamicPalette {
    fn default() -> Self {
        Self::new_default()
    }
}
