use std::sync::atomic::{AtomicUsize, Ordering};
use wgpu::util::DeviceExt;

static NEXT_LAYER_ID: AtomicUsize = AtomicUsize::new(1);

/// Mode de fusion : 12 opérations W3C et l'addition historique (0..=12).
///
/// Les discriminants sont exactement ceux de [`crate::blend::BlendMode`] : le
/// mode historique `Add` reste 4, les huit modes supplémentaires viennent à la
/// suite. Le shader `layer_blit.wgsl` et la référence CPU `blend` partagent
/// cette numérotation.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Overlay = 3,
    Add = 4,
    Darken = 5,
    Lighten = 6,
    ColorDodge = 7,
    ColorBurn = 8,
    HardLight = 9,
    SoftLight = 10,
    Difference = 11,
    Exclusion = 12,
}

// Vérification compile-time de l'alignement CPU / GPU / sérialisation.
const _: () = assert!(BlendMode::Normal as u32 == crate::blend::BlendMode::Normal as u32);
const _: () = assert!(BlendMode::Add as u32 == crate::blend::BlendMode::Add as u32);
const _: () = assert!(BlendMode::Darken as u32 == crate::blend::BlendMode::Darken as u32);
const _: () = assert!(BlendMode::Exclusion as u32 == crate::blend::BlendMode::Exclusion as u32);

impl BlendMode {
    pub const ALL: [BlendMode; 13] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Add,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Produit (Multiply)",
            BlendMode::Screen => "Écran (Screen)",
            BlendMode::Overlay => "Incrustation (Overlay)",
            BlendMode::Add => "Addition (Add)",
            BlendMode::Darken => "Assombrir (Darken)",
            BlendMode::Lighten => "Éclaircir (Lighten)",
            BlendMode::ColorDodge => "Dodge de couleur (Color Dodge)",
            BlendMode::ColorBurn => "Brûler la couleur (Color Burn)",
            BlendMode::HardLight => "Lumière dure (Hard Light)",
            BlendMode::SoftLight => "Lumière douce (Soft Light)",
            BlendMode::Difference => "Différence (Difference)",
            BlendMode::Exclusion => "Exclusion (Exclusion)",
        }
    }

    #[allow(dead_code)]
    pub fn from_u32(val: u32) -> Self {
        match val {
            1 => BlendMode::Multiply,
            2 => BlendMode::Screen,
            3 => BlendMode::Overlay,
            4 => BlendMode::Add,
            5 => BlendMode::Darken,
            6 => BlendMode::Lighten,
            7 => BlendMode::ColorDodge,
            8 => BlendMode::ColorBurn,
            9 => BlendMode::HardLight,
            10 => BlendMode::SoftLight,
            11 => BlendMode::Difference,
            12 => BlendMode::Exclusion,
            _ => BlendMode::Normal,
        }
    }
}

impl std::fmt::Display for BlendMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LayerUniform {
    pub opacity: f32,
    pub blend_mode: u32,
    /// Drapeau d'écrêtage (1.0 = actif). Le shader multiplie l'alpha source
    /// effectif par l'alpha du calque inférieur lorsque ce champ vaut 1.0.
    pub _pad0: f32,
    pub _pad1: f32,
    pub _extra_pad: [f32; 4],
}

// Compile-time check that LayerUniform is exactly 32 bytes
const _: () = assert!(std::mem::size_of::<LayerUniform>() == 32);

#[allow(dead_code)]
pub struct Layer {
    pub id: usize,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    /// Découpe ce calque avec l'alpha brut du calque immédiatement inférieur.
    pub clipping: bool,
    /// Empeche tout tracé d'etendre ou de reduire l'alpha de ce calque.
    pub alpha_locked: bool,
    pub width: u32,
    pub height: u32,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub uniform_buffer: wgpu::Buffer,
    pub bind_group: wgpu::BindGroup,
    /// Masque 8 bits (1 octet par pixel, 255 = neutre). `None` = pas de masque.
    pub mask_cpu: Option<Vec<u8>>,
    pub mask_texture: Option<wgpu::Texture>,
    pub mask_view: Option<wgpu::TextureView>,
}

impl Layer {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        name: String,
        blit_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        mask_fallback_view: &wgpu::TextureView,
        initial_color: wgpu::Color,
    ) -> Self {
        let id = NEXT_LAYER_ID.fetch_add(1, Ordering::Relaxed);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("Layer Texture {}", id)),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Initialisation propre de la mémoire GPU (évite les données aléatoires)
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Init Layer Clear Encoder"),
        });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Init Layer Clear Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(initial_color),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        queue.submit(std::iter::once(encoder.finish()));

        // Buffer d'uniforme de 32 octets aligné
        let uniform = LayerUniform {
            opacity: 1.0,
            blend_mode: BlendMode::Normal as u32,
            _pad0: 0.0,
            _pad1: 0.0,
            _extra_pad: [0.0; 4],
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(&format!("Layer Uniform Buffer {}", id)),
            contents: bytemuck::cast_slice(&[uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("Layer Blit Bind Group {}", id)),
            layout: blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                // Alpha du calque inférieur (écrêtage). Le compositeur
                // construit son propre bind-group avec la vue adéquate.
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                // Masque 8 bits : repli blanc 1x1 tant qu'aucun masque n'existe.
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(mask_fallback_view),
                },
            ],
        });

        Self {
            id,
            name,
            visible: true,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            clipping: false,
            alpha_locked: false,
            width,
            height,
            texture,
            view,
            uniform_buffer,
            bind_group,
            mask_cpu: None,
            mask_texture: None,
            mask_view: None,
        }
    }

    fn current_uniform(&self) -> LayerUniform {
        LayerUniform {
            opacity: self.opacity,
            blend_mode: self.blend_mode as u32,
            _pad0: if self.clipping { 1.0 } else { 0.0 },
            _pad1: if self.mask_view.is_some() { 1.0 } else { 0.0 },
            _extra_pad: [0.0; 4],
        }
    }

    fn write_uniform(&self, queue: &wgpu::Queue) {
        let uniform = self.current_uniform();
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniform]));
    }

    pub fn set_opacity(&mut self, queue: &wgpu::Queue, opacity: f32) {
        self.opacity = opacity.clamp(0.0, 1.0);
        self.write_uniform(queue);
    }

    pub fn set_blend_mode(&mut self, queue: &wgpu::Queue, mode: BlendMode) {
        self.blend_mode = mode;
        self.write_uniform(queue);
    }

    /// Active ou désactive l'écrêtage par l'alpha du calque immédiatement
    /// inférieur. Le drapeau est transmis au shader via `LayerUniform::_pad0`.
    pub fn set_clipping(&mut self, queue: &wgpu::Queue, clipping: bool) {
        self.clipping = clipping;
        self.write_uniform(queue);
    }

    /// Retire le masque 8 bits et rebinde la texture blanche neutre.
    pub fn clear_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        fallback: &wgpu::TextureView,
    ) {
        self.mask_cpu = None;
        self.mask_texture = None;
        self.mask_view = None;
        self.rebuild_blit_bind_group(device, layout, sampler, fallback);
        self.write_uniform(queue);
    }

    fn rebuild_blit_bind_group(
        &mut self,
        device: &wgpu::Device,
        blit_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        mask_fallback_view: &wgpu::TextureView,
    ) {
        let mask_view = self.mask_view.as_ref().unwrap_or(mask_fallback_view);
        self.bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("Layer Blit Bind Group {}", self.id)),
            layout: blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&self.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
            ],
        });
    }

    fn new_mask_texture(&self, device: &wgpu::Device) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(&format!("Layer {} Mask Texture", self.id)),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
    }

    /// Crée un masque entièrement blanc (identité) s'il n'existe pas encore.
    pub fn ensure_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        blit_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        mask_fallback_view: &wgpu::TextureView,
    ) {
        if self.mask_texture.is_some() {
            return;
        }
        let texture = self.new_mask_texture(device);
        let mask_cpu = vec![255u8; (self.width * self.height) as usize];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mask_cpu,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.mask_view = Some(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        self.mask_texture = Some(texture);
        self.mask_cpu = Some(mask_cpu);
        self.write_uniform(queue);
        self.rebuild_blit_bind_group(device, blit_layout, sampler, mask_fallback_view);
    }

    /// Remplace le masque par les octets 8 bits fournis (un octet par pixel).
    pub fn set_mask_from_cpu(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        blit_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        mask_fallback_view: &wgpu::TextureView,
        mask: Vec<u8>,
    ) -> Result<(), String> {
        if mask.len() != (self.width * self.height) as usize {
            return Err(format!(
                "Taille masque inattendue : attendu {}, obtenu {}",
                self.width * self.height,
                mask.len()
            ));
        }
        self.ensure_mask(device, queue, blit_layout, sampler, mask_fallback_view);
        let texture = self
            .mask_texture
            .as_ref()
            .ok_or_else(|| "Texture de masque absente".to_string())?;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &mask,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width),
                rows_per_image: Some(self.height),
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.mask_cpu = Some(mask);
        Ok(())
    }

    pub fn clear(&self, queue: &wgpu::Queue, device: &wgpu::Device, color: wgpu::Color) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Clear Layer Encoder"),
        });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Layer Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(color),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        queue.submit(std::iter::once(encoder.finish()));
    }
}
