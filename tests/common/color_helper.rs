//! HSV Color Wheel, Pipette Loupe, & 16-Color LRU Palette Helpers
#![allow(dead_code)]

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

/// Computes Euclidean color distance Delta-E in RGB color space
pub fn delta_e_rgb(c1: [f32; 3], c2: [f32; 3]) -> f32 {
    let dr = c1[0] - c2[0];
    let dg = c1[1] - c2[1];
    let db = c1[2] - c2[2];
    (dr * dr + dg * dg + db * db).sqrt()
}

/// Dynamic 16-color LRU Palette with Delta-E deduplication
#[derive(Debug, Clone)]
pub struct DynamicPalette {
    pub colors: Vec<[f32; 3]>,
    pub capacity: usize,
    pub delta_e_threshold: f32,
}

impl DynamicPalette {
    pub fn new(capacity: usize) -> Self {
        Self {
            colors: Vec::with_capacity(capacity),
            capacity,
            delta_e_threshold: 0.02,
        }
    }

    /// Inserts a color.
    /// If a color with Delta-E < 0.02 already exists, removes it and moves to MRU (front).
    /// If new, pushes to MRU (front). If exceeding capacity, evicts oldest (back).
    /// Returns true if a new color was inserted, false if an existing color was deduplicated.
    pub fn insert(&mut self, color: [f32; 3]) -> bool {
        if let Some(pos) = self
            .colors
            .iter()
            .position(|&c| delta_e_rgb(c, color) < self.delta_e_threshold)
        {
            // Deduplicate: move existing to front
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

/// Loupe Pipette pixel sampling with boundary clamping
pub fn sample_pixel(
    canvas_pixels: &[u8],
    width: u32,
    height: u32,
    x: i32,
    y: i32,
) -> [f32; 3] {
    if canvas_pixels.is_empty() || width == 0 || height == 0 {
        return [0.0, 0.0, 0.0];
    }
    let cx = x.clamp(0, width as i32 - 1) as u32;
    let cy = y.clamp(0, height as i32 - 1) as u32;
    let idx = ((cy * width + cx) * 4) as usize;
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
