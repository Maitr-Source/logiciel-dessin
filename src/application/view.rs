use super::{BlendMode, DrawingApp};

pub(super) struct LayerControls {
    pub id: usize,
    pub blend_mode: BlendMode,
    pub opacity: f32,
    pub visible: bool,
    pub alpha_locked: bool,
    pub clipping: bool,
    pub has_mask: bool,
}

impl DrawingApp {
    pub(super) fn layer_controls(&self, index: usize) -> Option<LayerControls> {
        self.canvas.layers.get(index).map(|layer| LayerControls {
            id: layer.id,
            blend_mode: layer.blend_mode,
            opacity: layer.opacity,
            visible: layer.visible,
            alpha_locked: layer.alpha_locked,
            clipping: layer.clipping,
            has_mask: layer.mask_cpu.is_some(),
        })
    }
}
