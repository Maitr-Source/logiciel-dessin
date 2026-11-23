//! Polymorphic Dirty-Rect Undo/Redo Engine Helpers
#![allow(dead_code)]

use super::brush_helper::DabInstance;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl DirtyRect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    /// Computes the minimal bounding box enclosing all dabs, clamped to canvas bounds.
    /// Returns None if dabs slice is empty or canvas has 0 dimensions.
    pub fn from_dabs(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Option<Self> {
        if dabs.is_empty() || canvas_w == 0 || canvas_h == 0 {
            return None;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for dab in dabs {
            let r = dab.radius.max(0.01);
            min_x = min_x.min(dab.position[0] - r);
            min_y = min_y.min(dab.position[1] - r);
            max_x = max_x.max(dab.position[0] + r);
            max_y = max_y.max(dab.position[1] + r);
        }

        if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
            return None;
        }

        // Reject strokes completely outside canvas bounds
        if max_x < 0.0 || max_y < 0.0 || min_x >= canvas_w as f32 || min_y >= canvas_h as f32 {
            return None;
        }

        // Clamp to canvas borders [0, canvas_w] x [0, canvas_h]
        let c_min_x = (min_x.floor() as i64).clamp(0, canvas_w as i64) as u32;
        let c_min_y = (min_y.floor() as i64).clamp(0, canvas_h as i64) as u32;
        let c_max_x = (max_x.ceil() as i64).clamp(0, canvas_w as i64) as u32;
        let c_max_y = (max_y.ceil() as i64).clamp(0, canvas_h as i64) as u32;

        let width = c_max_x.saturating_sub(c_min_x);
        let height = c_max_y.saturating_sub(c_min_y);

        if width == 0 || height == 0 {
            return None;
        }

        Some(Self {
            x: c_min_x.min(canvas_w.saturating_sub(1)),
            y: c_min_y.min(canvas_h.saturating_sub(1)),
            width: width.min(canvas_w - c_min_x.min(canvas_w.saturating_sub(1))),
            height: height.min(canvas_h - c_min_y.min(canvas_h.saturating_sub(1))),
        })
    }

    /// Extracts sub-texture pixels (RGBA8) from a full canvas buffer
    pub fn extract_subtexture(&self, canvas: &[u8], canvas_w: u32, canvas_h: u32) -> Vec<u8> {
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

    /// Restores sub-texture pixels back onto the full canvas buffer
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
}

#[derive(Debug, Clone, PartialEq)]
pub enum UndoAction {
    PaintStroke {
        layer_idx: usize,
        dirty_rect: DirtyRect,
        sub_texture: Vec<u8>,
    },
    LayerAdded {
        layer_idx: usize,
    },
    LayerRemoved {
        layer_idx: usize,
        name: String,
        opacity: f32,
        blend_mode: u32,
        pixels: Vec<u8>,
    },
    LayerOpacityChanged {
        layer_idx: usize,
        old_opacity: f32,
        new_opacity: f32,
    },
    LayerOrderChanged {
        from_idx: usize,
        to_idx: usize,
    },
    LayerBlendModeChanged {
        layer_idx: usize,
        old_blend_mode: u32,
        new_blend_mode: u32,
    },
}

#[derive(Debug, Clone)]
pub struct PolymorphicUndoStack {
    pub undo_stack: Vec<UndoAction>,
    pub redo_stack: Vec<UndoAction>,
    pub max_capacity: usize,
}

impl PolymorphicUndoStack {
    pub fn new(max_capacity: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_capacity,
        }
    }

    pub fn record_action(&mut self, action: UndoAction) {
        if self.undo_stack.len() >= self.max_capacity {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(action);
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> Option<UndoAction> {
        let action = self.undo_stack.pop()?;
        self.redo_stack.push(action.clone());
        Some(action)
    }

    pub fn redo(&mut self) -> Option<UndoAction> {
        let action = self.redo_stack.pop()?;
        self.undo_stack.push(action.clone());
        Some(action)
    }
}
