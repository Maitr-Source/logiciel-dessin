use super::brush::{BrushType, DabInstance};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[allow(dead_code)]
impl DirtyRect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Calcule la bounding box minimale englobant l'ensemble des dabs avec une marge de 2 pixels,
    /// clampée strictement aux dimensions de la toile [0, canvas_w] x [0, canvas_h].
    /// Retourne None si la tranche est vide, les dimensions de la toile sont 0,
    /// ou si le tracé est entièrement hors toile / dégénéré.
    pub fn from_dabs(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Option<Self> {
        Self::from_dabs_with_margin(dabs, canvas_w, canvas_h, 2.0)
    }

    pub fn from_dabs_exact(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Option<Self> {
        Self::from_dabs_with_margin(dabs, canvas_w, canvas_h, 0.0)
    }

    pub fn from_dabs_with_margin(
        dabs: &[DabInstance],
        canvas_w: u32,
        canvas_h: u32,
        margin: f32,
    ) -> Option<Self> {
        if dabs.is_empty() || canvas_w == 0 || canvas_h == 0 {
            return None;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for dab in dabs {
            let radius = dab.radius.max(0.01);
            // Même étirement et même rotation que le quad de brush.wgsl.
            let rx = radius * (1.0 + dab.tilt[0].abs() * 0.75);
            let ry = radius * (1.0 + dab.tilt[1].abs() * 0.75);
            let (dx, dy) = if dab.brush_type == BrushType::Standard as u32
                || dab.brush_type == BrushType::Pencil as u32
                || dab.brush_type == BrushType::Airbrush as u32
                || dab.angle == 0.0
            {
                (rx, ry)
            } else {
                let (sin, cos) = dab.angle.sin_cos();
                let (sin, cos) = (sin.abs(), cos.abs());
                (rx * cos + ry * sin, rx * sin + ry * cos)
            };
            min_x = min_x.min(dab.position[0] - dx - margin);
            min_y = min_y.min(dab.position[1] - dy - margin);
            max_x = max_x.max(dab.position[0] + dx + margin);
            max_y = max_y.max(dab.position[1] + dy + margin);
        }

        if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
            return None;
        }

        // Rejeter les tracés entièrement hors des limites du canvas
        if max_x < 0.0 || max_y < 0.0 || min_x >= canvas_w as f32 || min_y >= canvas_h as f32 {
            return None;
        }

        // Clamper aux limites du canvas [0, canvas_w] x [0, canvas_h]
        let c_min_x = (min_x.floor() as i64).clamp(0, canvas_w as i64) as u32;
        let c_min_y = (min_y.floor() as i64).clamp(0, canvas_h as i64) as u32;
        let c_max_x = (max_x.ceil() as i64).clamp(0, canvas_w as i64) as u32;
        let c_max_y = (max_y.ceil() as i64).clamp(0, canvas_h as i64) as u32;

        let width = c_max_x.saturating_sub(c_min_x);
        let height = c_max_y.saturating_sub(c_min_y);

        if width == 0 || height == 0 {
            return None;
        }

        let eff_x = c_min_x.min(canvas_w.saturating_sub(1));
        let eff_y = c_min_y.min(canvas_h.saturating_sub(1));
        let eff_w = width.min(canvas_w - eff_x);
        let eff_h = height.min(canvas_h - eff_y);

        if eff_w == 0 || eff_h == 0 {
            return None;
        }

        Some(Self {
            x: eff_x,
            y: eff_y,
            width: eff_w,
            height: eff_h,
        })
    }

    pub fn area(&self) -> u64 {
        (self.width as u64) * (self.height as u64)
    }

    pub fn vram_bytes(&self) -> u64 {
        self.area() * 4
    }

    /// Extrait les pixels RGBA8 de la zone de ce rectangle depuis un tampon
    /// canvas complet. Utilisé comme instantané pour l'annulation d'un tracé.
    pub fn extract_subtexture(&self, canvas: &[u8], canvas_w: u32, canvas_h: u32) -> Vec<u8> {
        if canvas_w == 0 || canvas_h == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity((self.width * self.height * 4) as usize);
        for row in 0..self.height {
            let cy = (self.y + row).min(canvas_h - 1);
            for col in 0..self.width {
                let cx = (self.x + col).min(canvas_w - 1);
                let idx = ((cy * canvas_w + cx) * 4) as usize;
                if idx + 4 <= canvas.len() {
                    out.extend_from_slice(&canvas[idx..idx + 4]);
                } else {
                    out.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        out
    }

    /// Restaure un instantané RGBA8 précédemment extrait par
    /// [`Self::extract_subtexture`] dans le tampon canvas.
    pub fn restore_subtexture(&self, canvas: &mut [u8], canvas_w: u32, canvas_h: u32, sub: &[u8]) {
        let mut sub_idx = 0;
        for row in 0..self.height {
            let cy = self.y + row;
            if cy >= canvas_h {
                break;
            }
            for col in 0..self.width {
                let cx = self.x + col;
                if cx < canvas_w && sub_idx + 4 <= sub.len() {
                    let idx = ((cy * canvas_w + cx) * 4) as usize;
                    if idx + 4 <= canvas.len() {
                        canvas[idx..idx + 4].copy_from_slice(&sub[sub_idx..sub_idx + 4]);
                    }
                }
                sub_idx += 4;
            }
        }
    }

    /// Extrait la région du masque 8 bits (1 octet par pixel) couverte par ce rectangle.
    pub fn extract_mask_subtexture(&self, mask: &[u8], canvas_w: u32, canvas_h: u32) -> Vec<u8> {
        if canvas_w == 0 || canvas_h == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity((self.width * self.height) as usize);
        for row in 0..self.height {
            let cy = (self.y + row).min(canvas_h - 1);
            for col in 0..self.width {
                let cx = (self.x + col).min(canvas_w - 1);
                let idx = (cy * canvas_w + cx) as usize;
                out.push(mask.get(idx).copied().unwrap_or(255));
            }
        }
        out
    }

    /// Restaure un instantané 8 bits extrait par [`Self::extract_mask_subtexture`].
    pub fn restore_mask_subtexture(
        &self,
        mask: &mut [u8],
        canvas_w: u32,
        canvas_h: u32,
        sub: &[u8],
    ) {
        let mut sub_idx = 0;
        for row in 0..self.height {
            let cy = self.y + row;
            if cy >= canvas_h {
                break;
            }
            for col in 0..self.width {
                let cx = self.x + col;
                if cx < canvas_w && sub_idx < sub.len() {
                    let idx = (cy * canvas_w + cx) as usize;
                    if idx < mask.len() {
                        mask[idx] = sub[sub_idx];
                    }
                }
                sub_idx += 1;
            }
        }
    }
}
