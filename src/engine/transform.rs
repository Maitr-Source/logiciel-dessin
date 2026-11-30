use super::*;

use std::borrow::Cow;
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TransformUniform {
    pub canvas_size: [f32; 2],
    pub dest_pos: [f32; 2],
    pub dest_size: [f32; 2],
    pub src_size: [f32; 2],
    pub angle: f32,
    pub flip_h: u32,
    pub flip_v: u32,
    pub opacity: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CutoutUniform {
    pub origin: [f32; 2],
    pub size: [f32; 2],
    pub has_selection: u32,
    pub _pad0: f32,
    pub _pad1: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<CutoutUniform>() == 32);

use crate::drawing::transform as geometry;
pub use crate::drawing::transform::GizmoHandle;

pub struct TransformRenderer {
    pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    pub texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,

    cutout_pipeline: wgpu::RenderPipeline,
    cutout_uniform_buffer: wgpu::Buffer,
    cutout_uniform_bind_group: wgpu::BindGroup,
    cutout_textures_bind_group_layout: wgpu::BindGroupLayout,
}

impl TransformRenderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Transform Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/transform.wgsl"))),
        });

        let dummy_uniform = TransformUniform {
            canvas_size: [100.0, 100.0],
            dest_pos: [50.0, 50.0],
            dest_size: [50.0, 50.0],
            src_size: [50.0, 50.0],
            angle: 0.0,
            flip_h: 0,
            flip_v: 0,
            opacity: 1.0,
        };

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Transform Uniform Buffer"),
            contents: bytemuck::cast_slice(&[dummy_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Transform Uniform Bind Group Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Transform Uniform Bind Group"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Transform Texture Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Transform Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Transform Pipeline Layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Transform Render Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Pipeline Cutout pour l'extraction masquée selon la sélection (Lasso / Rectangle)
        let cutout_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Transform Cutout Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/transform_cutout.wgsl"
            ))),
        });

        let dummy_cutout = CutoutUniform {
            origin: [0.0, 0.0],
            size: [100.0, 100.0],
            has_selection: 0,
            _pad0: 0.0,
            _pad1: [0.0; 2],
        };

        let cutout_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Transform Cutout Uniform Buffer"),
            contents: bytemuck::cast_slice(&[dummy_cutout]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let cutout_uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Transform Cutout Uniform Layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let cutout_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Transform Cutout Uniform Bind Group"),
            layout: &cutout_uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cutout_uniform_buffer.as_entire_binding(),
            }],
        });

        let cutout_textures_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Transform Cutout Textures Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        let cutout_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Transform Cutout Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&cutout_uniform_bind_group_layout),
                    Some(&cutout_textures_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let cutout_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Transform Cutout Render Pipeline"),
            layout: Some(&cutout_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &cutout_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &cutout_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            uniform_buffer,
            uniform_bind_group,
            texture_bind_group_layout,
            sampler,
            cutout_pipeline,
            cutout_uniform_buffer,
            cutout_uniform_bind_group,
            cutout_textures_bind_group_layout,
        }
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        floating_view: &wgpu::TextureView,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniform: TransformUniform,
    ) {
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[uniform]));

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Transform Dynamic Bind Group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(floating_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Transform Render Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        pass.set_bind_group(1, &bind_group, &[]);
        pass.draw(0..6, 0..1);
    }

    /// Extrait la zone de sélection en appliquant le masque binaire (Lasso / Rectangle)
    /// Les pixels hors du masque de sélection restent strictement transparents (alpha = 0)
    pub fn cutout(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        floating_view: &wgpu::TextureView,
        layer_view: &wgpu::TextureView,
        mask_view: &wgpu::TextureView,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        origin: [u32; 2],
        size: [u32; 2],
        has_selection: bool,
    ) {
        let uniform = CutoutUniform {
            origin: [origin[0] as f32, origin[1] as f32],
            size: [size[0] as f32, size[1] as f32],
            has_selection: if has_selection { 1 } else { 0 },
            _pad0: 0.0,
            _pad1: [0.0; 2],
        };
        queue.write_buffer(
            &self.cutout_uniform_buffer,
            0,
            bytemuck::cast_slice(&[uniform]),
        );

        let textures_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Transform Cutout Textures Bind Group"),
            layout: &self.cutout_textures_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(layer_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
            ],
        });

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Transform Cutout Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: floating_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.cutout_pipeline);
        pass.set_bind_group(0, &self.cutout_uniform_bind_group, &[]);
        pass.set_bind_group(1, &textures_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

pub struct TransformSession {
    pub is_active: bool,
    pub source_layer_idx: usize,
    pub origin_rect: [u32; 4], // [x, y, w, h]
    pub center: [f32; 2],
    pub size: [f32; 2],
    pub angle: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub floating_texture: Option<wgpu::Texture>,
    pub floating_view: Option<wgpu::TextureView>,
    pub snapshot_texture: Option<wgpu::Texture>,
    pub active_handle: GizmoHandle,
    pub drag_start_mouse: [f32; 2],
    pub drag_start_center: [f32; 2],
    pub drag_start_size: [f32; 2],
    pub drag_start_angle: f32,
}

impl Default for TransformSession {
    fn default() -> Self {
        Self::new()
    }
}

impl TransformSession {
    pub fn new() -> Self {
        Self {
            is_active: false,
            source_layer_idx: 0,
            origin_rect: [0, 0, 0, 0],
            center: [0.0, 0.0],
            size: [0.0, 0.0],
            angle: 0.0,
            flip_h: false,
            flip_v: false,
            floating_texture: None,
            floating_view: None,
            snapshot_texture: None,
            active_handle: GizmoHandle::None,
            drag_start_mouse: [0.0, 0.0],
            drag_start_center: [0.0, 0.0],
            drag_start_size: [0.0, 0.0],
            drag_start_angle: 0.0,
        }
    }

    pub fn get_corners(&self) -> [[f32; 2]; 4] {
        geometry::corners(self.center, self.size, self.angle)
    }

    pub fn get_rotate_handle_pos(&self) -> [f32; 2] {
        geometry::rotate_handle_pos(self.center, self.size, self.angle)
    }

    pub fn hit_test(&self, canvas_pt: [f32; 2], hit_radius: f32) -> GizmoHandle {
        if !self.is_active {
            return GizmoHandle::None;
        }
        geometry::hit_test(self.center, self.size, self.angle, canvas_pt, hit_radius)
    }
}

impl Canvas {
    pub fn start_transform(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.active_layer >= self.layers.len() {
            return false;
        }

        let bounds = if self.has_selection {
            crate::drawing::selection::compute_selection_bounds(
                &self.selection_cpu_mask,
                self.width,
                self.height,
            )
        } else {
            Some([0, 0, self.width, self.height])
        };

        let [x, y, w, h] = match bounds {
            Some(b) => b,
            None => return false,
        };

        if w == 0 || h == 0 {
            return false;
        }

        let floating_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Floating Transform Texture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let floating_view = floating_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let snapshot_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Transform Layer Snapshot"),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Extract Floating & Snapshot Encoder"),
        });

        // Copie du snapshot complet du calque
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[self.active_layer].texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &snapshot_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        // Extraction de la zone sélectionnée avec application stricte du masque (Lasso / Rectangle)
        // Les pixels hors de la sélection restent strictement transparents dans floating_texture
        self.transform_renderer.cutout(
            &mut encoder,
            &floating_view,
            &self.layers[self.active_layer].view,
            &self.selection_mask_view,
            device,
            queue,
            [x, y],
            [w, h],
            self.has_selection,
        );

        queue.submit(std::iter::once(encoder.finish()));

        // Effacer la région d'origine du calque actif sans polluer la pile undo
        let max_dim = (self.width.max(self.height) as f32) * 2.0;
        let erase_dab = DabInstance {
            position: [self.width as f32 * 0.5, self.height as f32 * 0.5],
            radius: max_dim,
            hardness: 1.0,
            color: [0.0, 0.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 0,
            tilt: [0.0, 0.0],
            erase: 1,
            _pad: [0; 3],
        };
        self.draw_dabs(queue, device, &[erase_dab], true);

        self.transform_session.is_active = true;
        self.transform_session.source_layer_idx = self.active_layer;
        self.transform_session.origin_rect = [x, y, w, h];
        self.transform_session.center = [x as f32 + w as f32 * 0.5, y as f32 + h as f32 * 0.5];
        self.transform_session.size = [w as f32, h as f32];
        self.transform_session.angle = 0.0;
        self.transform_session.flip_h = false;
        self.transform_session.flip_v = false;
        self.transform_session.floating_texture = Some(floating_texture);
        self.transform_session.floating_view = Some(floating_view);
        self.transform_session.snapshot_texture = Some(snapshot_texture);
        self.needs_composite = true;
        true
    }

    pub fn commit_transform(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.transform_session.is_active || self.active_layer >= self.layers.len() {
            return;
        }

        let tf_uniform = crate::engine::transform::TransformUniform {
            canvas_size: [self.width as f32, self.height as f32],
            dest_pos: self.transform_session.center,
            dest_size: self.transform_session.size,
            src_size: [
                self.transform_session.origin_rect[2] as f32,
                self.transform_session.origin_rect[3] as f32,
            ],
            angle: self.transform_session.angle,
            flip_h: if self.transform_session.flip_h { 1 } else { 0 },
            flip_v: if self.transform_session.flip_v { 1 } else { 0 },
            opacity: 1.0,
        };

        if let Some(ref float_view) = self.transform_session.floating_view {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Commit Transform Encoder"),
            });

            self.transform_renderer.render(
                &mut encoder,
                &self.layers[self.active_layer].view,
                float_view,
                device,
                queue,
                tf_uniform,
            );

            queue.submit(std::iter::once(encoder.finish()));
        }

        if let Some(snapshot) = self.transform_session.snapshot_texture.take() {
            self.push_undo_action(UndoAction::PaintStroke {
                layer_idx: self.active_layer,
                dirty_rect: DirtyRect::new(0, 0, self.width, self.height),
                sub_texture: snapshot,
            });
        }

        self.transform_session.is_active = false;
        self.transform_session.floating_texture = None;
        self.transform_session.floating_view = None;
        self.clear_selection(queue);
        self.needs_composite = true;
    }

    pub fn cancel_transform(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.transform_session.is_active || self.active_layer >= self.layers.len() {
            return;
        }

        if let Some(snapshot) = self.transform_session.snapshot_texture.take() {
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Restore Snapshot Encoder"),
            });
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &snapshot,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &self.layers[self.active_layer].texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(std::iter::once(encoder.finish()));
        }

        self.transform_session.is_active = false;
        self.transform_session.floating_texture = None;
        self.transform_session.floating_view = None;
        self.needs_composite = true;
    }
}
