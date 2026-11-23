//! GPU Blend Modes & Layer Stack Management Test Helpers
#![allow(dead_code)]

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Overlay = 3,
    Add = 4,
}

impl BlendMode {
    pub fn from_u32(val: u32) -> Self {
        match val {
            1 => BlendMode::Multiply,
            2 => BlendMode::Screen,
            3 => BlendMode::Overlay,
            4 => BlendMode::Add,
            _ => BlendMode::Normal,
        }
    }

    pub fn to_u32(&self) -> u32 {
        *self as u32
    }
}

/// Evaluates single-channel blending between destination and source (values in [0.0, 1.0])
pub fn blend_channel(mode: BlendMode, dst: f32, src: f32) -> f32 {
    let d = dst.clamp(0.0, 1.0);
    let s = src.clamp(0.0, 1.0);
    match mode {
        BlendMode::Normal => s,
        BlendMode::Multiply => d * s,
        BlendMode::Screen => 1.0 - (1.0 - d) * (1.0 - s),
        BlendMode::Overlay => {
            if d < 0.5 {
                2.0 * d * s
            } else {
                1.0 - 2.0 * (1.0 - d) * (1.0 - s)
            }
        }
        BlendMode::Add => (d + s).min(1.0),
    }
}

/// Composites source RGBA over destination RGBA according to blend mode and layer opacity
pub fn composite_pixel_rgba(
    dst: [f32; 4],
    src: [f32; 4],
    mode: BlendMode,
    layer_opacity: f32,
) -> [f32; 4] {
    let src_alpha = src[3] * layer_opacity.clamp(0.0, 1.0);
    if src_alpha <= 0.0 {
        return dst;
    }

    let mut out = [0.0f32; 4];
    for c in 0..3 {
        let blended = blend_channel(mode, dst[c], src[c]);
        out[c] = blended * src_alpha + dst[c] * (1.0 - src_alpha);
    }
    out[3] = (src_alpha + dst[3] * (1.0 - src_alpha)).min(1.0);
    out
}

#[derive(Debug, Clone)]
pub struct LayerData {
    pub id: usize,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct LayerStack {
    pub layers: Vec<LayerData>,
    pub width: u32,
    pub height: u32,
}

impl LayerStack {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            layers: Vec::new(),
            width,
            height,
        }
    }

    pub fn add_layer(&mut self, name: &str, blend_mode: BlendMode, opacity: f32) -> usize {
        let id = self.layers.len() + 1;
        let pixel_count = (self.width * self.height * 4) as usize;
        self.layers.push(LayerData {
            id,
            name: name.to_string(),
            visible: true,
            opacity,
            blend_mode,
            pixels: vec![0u8; pixel_count],
        });
        self.layers.len() - 1
    }

    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx < self.layers.len().saturating_sub(1) {
            self.layers.swap(idx, idx + 1);
            true
        } else {
            false
        }
    }

    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx > 0 && idx < self.layers.len() {
            self.layers.swap(idx, idx - 1);
            true
        } else {
            false
        }
    }

    pub fn duplicate(&mut self, idx: usize) -> Option<usize> {
        if idx < self.layers.len() {
            let mut clone = self.layers[idx].clone();
            clone.id = self.layers.len() + 1;
            clone.name = format!("{} (copie)", clone.name);
            self.layers.insert(idx + 1, clone);
            Some(idx + 1)
        } else {
            None
        }
    }

    pub fn composite(&self) -> Vec<u8> {
        let pixel_count = (self.width * self.height) as usize;
        let mut final_buf = vec![255u8; pixel_count * 4]; // Default opaque white background

        for layer in &self.layers {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            for i in 0..pixel_count {
                let base = i * 4;
                let dst = [
                    final_buf[base] as f32 / 255.0,
                    final_buf[base + 1] as f32 / 255.0,
                    final_buf[base + 2] as f32 / 255.0,
                    final_buf[base + 3] as f32 / 255.0,
                ];
                let src = [
                    layer.pixels[base] as f32 / 255.0,
                    layer.pixels[base + 1] as f32 / 255.0,
                    layer.pixels[base + 2] as f32 / 255.0,
                    layer.pixels[base + 3] as f32 / 255.0,
                ];
                let out = composite_pixel_rgba(dst, src, layer.blend_mode, layer.opacity);
                final_buf[base] = (out[0] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 1] = (out[1] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 2] = (out[2] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 3] = (out[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        final_buf
    }
}
