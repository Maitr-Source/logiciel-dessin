use self::layer::{BlendMode, Layer, LayerUniform};
use crate::drawing::brush::DabInstance;
use crate::drawing::document as project;
use std::collections::BTreeSet;

mod canvas;
mod composition;
mod history;
pub mod layer;
mod layers;
mod readback;
mod selection;
mod strokes;
pub mod transform;
pub mod viewport;

pub use crate::drawing::geometry::DirtyRect;
pub use history::UndoAction;
pub use readback::{LayerReadStatus, LayerReadback};
pub use selection::Clipboard;

use readback::{read_mask_rect, read_rgba_texture, write_rgba_texture};

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CanvasUniform {
    pub canvas_size: [f32; 2],
    pub has_selection: u32,
    pub _pad: f32,
}

#[allow(dead_code)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<Layer>,
    pub active_layer: usize,
    /// IDs stables des calques sélectionnés. Contient toujours l'ID du calque
    /// actif après `reconcile_layer_selection`; le calque actif reste unique
    /// pour la peinture.
    pub selected_layer_ids: BTreeSet<usize>,
    pub composite_texture: wgpu::Texture,
    pub composite_view: wgpu::TextureView,
    pub ping_pong_texture: wgpu::Texture,
    pub ping_pong_view: wgpu::TextureView,
    /// Vue transparente 1x1 utilisée comme backdrop d'écrêtage lorsqu'aucun
    /// calque inférieur n'existe (calque de fond) ou quand l'écrêtage est inactif.
    clip_fallback_texture: wgpu::Texture,
    clip_fallback_view: wgpu::TextureView,
    /// Vue blanche 1x1 utilisée par les calques sans masque (identité).
    mask_fallback_texture: wgpu::Texture,
    mask_fallback_view: wgpu::TextureView,
    /// Calque dont le masque est en cours d'édition, le cas échéant.
    pub mask_edit_layer: Option<usize>,

    // Pile Annuler / Rétablir (Undo / Redo) polymorphe et bornée sur GPU
    pub undo_stack: Vec<UndoAction>,
    pub redo_stack: Vec<UndoAction>,
    document_revision: u64,
    next_document_revision: u64,
    undo_revisions: Vec<u64>,
    redo_revisions: Vec<u64>,

    // Réutilisé par `composite` pour éviter une allocation à chaque frame.
    visible_layer_scratch: Vec<usize>,

    // Cache de bind groups de composition pré-alloués (un par calque, deux
    // variantes selon la texture source : composite_view ou ping_pong_view).
    // Évite de recréer un BindGroup driver-side à chaque frame de redraw.
    composite_bg_from_composite: Vec<wgpu::BindGroup>,
    composite_bg_from_pingpong: Vec<wgpu::BindGroup>,
    /// Génération structurelle ayant servi à construire les caches ci-dessus.
    /// Incrémentée par toute mutation qui change les vues liées aux calques.
    pub composition_generation: u64,
    composite_bg_generation: u64,
    /// Signature (id, clipping, présence d'un masque) des calques liés par le
    /// cache. Sert de garde-fou si un appelant mute un `Layer` sans passer par
    /// les méthodes d'invalidation du Canvas.
    composite_bg_signature: Vec<(usize, bool, bool)>,

    // Dabs accumulés pour le calcul du dirty-rect au commit du trait
    pub accumulated_dabs: Vec<DabInstance>,

    // Texture tampon de tracé en cours (opacité uniforme sans sur-accumulation)
    pub stroke_texture: wgpu::Texture,
    pub stroke_view: wgpu::TextureView,
    pub stroke_bind_group: wgpu::BindGroup,
    stroke_uniform_buffer: wgpu::Buffer,
    pub is_stroke_active: bool,
    pub is_stroke_erase: bool,

    // Snapshot réutilisé pour le verrouillage alpha (évite une alloc full-canvas par trait).
    alpha_lock_snapshot: Option<wgpu::Texture>,
    alpha_lock_snapshot_view: Option<wgpu::TextureView>,
    alpha_lock_bind_group: Option<wgpu::BindGroup>,

    // GPU resources
    canvas_uniform_buffer: wgpu::Buffer,
    canvas_bind_group: wgpu::BindGroup,

    // Pipeline d'accumulation des dabs du pinceau avec Max
    brush_stroke_pipeline: wgpu::RenderPipeline,

    // Pipeline pour le dessin direct (gomme / fond blanc)
    brush_paint_pipeline: wgpu::RenderPipeline,
    brush_erase_pipeline: wgpu::RenderPipeline,
    /// Gomme directe dans un masque R8Unorm.
    mask_erase_pipeline: wgpu::RenderPipeline,

    // Pipelines de fusion finale du tracé sur le calque actif
    commit_paint_pipeline: wgpu::RenderPipeline,
    /// Restauration du canal alpha d'origine pour un calque verrouille.
    alpha_lock_pipeline: wgpu::RenderPipeline,
    /// Fusion du tracé dans le masque R8Unorm (cible R8).
    commit_mask_pipeline: wgpu::RenderPipeline,

    // Pipeline de composition générale
    layer_blit_pipeline: wgpu::RenderPipeline,
    pub layer_blit_bind_group_layout: wgpu::BindGroupLayout,
    pub layer_sampler: wgpu::Sampler,

    // Atlas de textures de brosses (2D Array Texture)
    pub brush_atlas_texture: wgpu::Texture,
    pub brush_atlas_view: wgpu::TextureView,
    pub brush_atlas_sampler: wgpu::Sampler,
    pub brush_atlas_bind_group_layout: wgpu::BindGroupLayout,
    pub brush_atlas_bind_group: wgpu::BindGroup,

    dab_instance_buffer: wgpu::Buffer,
    dab_instance_capacity: usize,

    // Masque de sélection R8Unorm
    pub selection_mask_texture: wgpu::Texture,
    pub selection_mask_view: wgpu::TextureView,
    pub selection_mask_sampler: wgpu::Sampler,
    pub selection_bind_group_layout: wgpu::BindGroupLayout,
    pub selection_bind_group: wgpu::BindGroup,
    pub has_selection: bool,
    pub selection_cpu_mask: Vec<u8>,
    pub anim_time: f32,

    // Module de transformation interactive
    pub transform_renderer: crate::engine::transform::TransformRenderer,
    pub transform_session: crate::engine::transform::TransformSession,

    pub needs_composite: bool,
}
