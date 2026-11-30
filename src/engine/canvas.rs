use super::*;

use std::borrow::Cow;
use wgpu::util::DeviceExt;

impl Canvas {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) -> Self {
        let layer_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Layer Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // Backdrop d'écrêtage neutre (alpha nul) pour les calques sans dessous.
        let clip_fallback_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Clipping Fallback Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &clip_fallback_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0u8; 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let clip_fallback_view =
            clip_fallback_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Repli de masque : 255 = aucun masque (identité multiplicative).
        let mask_fallback_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Mask Fallback White Texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mask_fallback_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(1),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let mask_fallback_view =
            mask_fallback_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let layer_blit_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Layer Blit Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        let commit_paint_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Commit Paint Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let alpha_lock_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Alpha Lock Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        // 1. Calque Fond blanc (Arrière-plan)
        let background_layer = Layer::new(
            device,
            queue,
            width,
            height,
            "Arrière-plan (Blanc)".to_string(),
            &layer_blit_bind_group_layout,
            &layer_sampler,
            &mask_fallback_view,
            wgpu::Color::WHITE,
        );

        // 2. Calque de dessin initial (Calque 1 transparent)
        let drawing_layer = Layer::new(
            device,
            queue,
            width,
            height,
            "Calque 1".to_string(),
            &layer_blit_bind_group_layout,
            &layer_sampler,
            &mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );

        let layers = vec![background_layer, drawing_layer];
        let active_layer = 1;

        let composite_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Canvas Composite Texture"),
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
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let composite_view = composite_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let ping_pong_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Canvas Ping-Pong Texture"),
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
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let ping_pong_view = ping_pong_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Pré-allocation des bind groups de composition (un par calque, deux
        // variantes selon la texture source : composite_view ou ping_pong_view).
        let mut composite_bg_from_composite = Vec::with_capacity(layers.len());
        let mut composite_bg_from_pingpong = Vec::with_capacity(layers.len());
        for (layer_idx, layer) in layers.iter().enumerate() {
            composite_bg_from_composite.push(Self::make_composite_bind_group(
                device,
                layer,
                layer_idx,
                &layers,
                &composite_view,
                &layer_blit_bind_group_layout,
                &layer_sampler,
                &clip_fallback_view,
                &mask_fallback_view,
            ));
            composite_bg_from_pingpong.push(Self::make_composite_bind_group(
                device,
                layer,
                layer_idx,
                &layers,
                &ping_pong_view,
                &layer_blit_bind_group_layout,
                &layer_sampler,
                &clip_fallback_view,
                &mask_fallback_view,
            ));
        }

        let stroke_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Stroke Scratch Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let stroke_view = stroke_texture.create_view(&wgpu::TextureViewDescriptor::default());

        // Nettoyage initial du tampon de tracé
        let mut stroke_init_encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Clear Stroke Scratch Init Encoder"),
            });
        {
            let _pass = stroke_init_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Stroke Init Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &stroke_view,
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
        }
        queue.submit(std::iter::once(stroke_init_encoder.finish()));

        let stroke_uniform = LayerUniform {
            opacity: 1.0,
            blend_mode: 0,
            _pad0: 0.0,
            _pad1: 0.0,
            _extra_pad: [0.0; 4],
        };
        let stroke_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Stroke Uniform Buffer"),
            contents: bytemuck::cast_slice(&[stroke_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let stroke_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Stroke Bind Group"),
            layout: &commit_paint_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: stroke_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&stroke_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&layer_sampler),
                },
            ],
        });

        // Snapshot réutilisé pour le verrouillage alpha : taille canvas, alloué une seule fois.
        let alpha_lock_snapshot = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Alpha Lock Snapshot Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let alpha_lock_snapshot_view =
            alpha_lock_snapshot.create_view(&wgpu::TextureViewDescriptor::default());
        let alpha_lock_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Alpha Lock Bind Group"),
            layout: &alpha_lock_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: stroke_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&stroke_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&layer_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&alpha_lock_snapshot_view),
                },
            ],
        });

        let canvas_uniform = CanvasUniform {
            canvas_size: [width as f32, height as f32],
            has_selection: 0,
            _pad: 0.0,
        };
        let canvas_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Canvas Uniform Buffer"),
            contents: bytemuck::cast_slice(&[canvas_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let canvas_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Canvas Bind Group Layout"),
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

        let canvas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Canvas Bind Group"),
            layout: &canvas_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: canvas_uniform_buffer.as_entire_binding(),
            }],
        });

        let selection_mask_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Selection Mask Texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let selection_mask_view =
            selection_mask_texture.create_view(&wgpu::TextureViewDescriptor::default());

        let selection_mask_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Selection Mask Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let selection_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Selection Mask Bind Group Layout"),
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

        let selection_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Selection Mask Bind Group"),
            layout: &selection_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&selection_mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&selection_mask_sampler),
                },
            ],
        });

        let selection_cpu_mask = vec![0u8; (width * height) as usize];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &selection_mask_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &selection_cpu_mask,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let brush_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Brush Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/brush.wgsl"))),
        });

        // -----------------------------------------------------------------------
        // Atlas de textures de brosses (2D Array Texture : 5 masques x 256x256)
        // -----------------------------------------------------------------------
        let atlas_data = crate::drawing::brush::generate_brush_atlas_data();
        let brush_atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Brush Atlas 2D Array Texture"),
            size: wgpu::Extent3d {
                width: crate::drawing::brush::BRUSH_ATLAS_WIDTH,
                height: crate::drawing::brush::BRUSH_ATLAS_HEIGHT,
                depth_or_array_layers: crate::drawing::brush::BRUSH_ATLAS_LAYERS,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &brush_atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &atlas_data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(crate::drawing::brush::BRUSH_ATLAS_WIDTH),
                rows_per_image: Some(crate::drawing::brush::BRUSH_ATLAS_HEIGHT),
            },
            wgpu::Extent3d {
                width: crate::drawing::brush::BRUSH_ATLAS_WIDTH,
                height: crate::drawing::brush::BRUSH_ATLAS_HEIGHT,
                depth_or_array_layers: crate::drawing::brush::BRUSH_ATLAS_LAYERS,
            },
        );

        let brush_atlas_view = brush_atlas_texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Brush Atlas 2D Array View"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        let brush_atlas_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Brush Atlas Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let brush_atlas_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Brush Atlas Bind Group Layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2Array,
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

        let brush_atlas_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Brush Atlas Bind Group"),
            layout: &brush_atlas_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&brush_atlas_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&brush_atlas_sampler),
                },
            ],
        });

        let brush_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Brush Pipeline Layout"),
                bind_group_layouts: &[
                    Some(&canvas_bind_group_layout),
                    Some(&brush_atlas_bind_group_layout),
                    Some(&selection_bind_group_layout),
                ],
                immediate_size: 0,
            });

        let dab_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<DabInstance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                // 0: Float32x2 (pos) - offset 0
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                // 1: Float32 (radius) - offset 8
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32,
                },
                // 2: Float32 (hardness) - offset 12
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32,
                },
                // 3: Float32x4 (color) - offset 16
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x4,
                },
                // 4: Float32 (angle) - offset 32
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
                // 5: Uint32 (type) - offset 36
                wgpu::VertexAttribute {
                    offset: 36,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Uint32,
                },
                // 6: Float32x2 (tilt) - offset 40
                wgpu::VertexAttribute {
                    offset: 40,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32x2,
                },
                // 7: Uint32 (erase) - offset 48
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };

        // Pipeline d'accumulation pour le pinceau (Opération Max = ruban d'opacité uniforme)
        let brush_stroke_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Brush Stroke Max Pipeline"),
                layout: Some(&brush_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &brush_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(dab_vertex_layout.clone())],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &brush_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Max,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Max,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });

        // Pipeline direct pour la gomme (effacement direct sur le calque actif sans trou dans le composite)
        let brush_erase_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Direct Brush Erase Pipeline"),
            layout: Some(&brush_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &brush_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(dab_vertex_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &brush_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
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

        // Gomme directe dans le masque 8 bits : restaure de l'opacité (255).
        // Le shader renvoie `vec4(alpha)` pour un dab d'effacement ; le blending
        // prémultiplié donne `dst = alpha + dst * (1 - alpha)`.
        let mask_erase_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Mask Erase Pipeline"),
            layout: Some(&brush_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &brush_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(dab_vertex_layout.clone())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &brush_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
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

        // Pipeline direct peinture blanche pour l'arrière-plan
        let brush_paint_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Direct Brush Paint Pipeline"),
            layout: Some(&brush_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &brush_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(dab_vertex_layout)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &brush_shader,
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

        let layer_blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Layer Blit Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/layer_blit.wgsl"
            ))),
        });

        let layer_blit_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Layer Blit Pipeline Layout"),
                bind_group_layouts: &[Some(&layer_blit_bind_group_layout)],
                immediate_size: 0,
            });

        let layer_blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Layer Blit Pipeline"),
            layout: Some(&layer_blit_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &layer_blit_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &layer_blit_shader,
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

        let commit_stroke_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Commit Stroke Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(
                r#"
struct StrokeUniform {
    opacity: f32,
    blend_mode: u32,
    _pad0: f32,
    _pad1: f32,
    _extra_pad: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u_stroke: StrokeUniform;
@group(0) @binding(1) var t_stroke: texture_2d<f32>;
@group(0) @binding(2) var s_stroke: sampler;
// Alpha d'origine du calque, utilise uniquement par fs_alpha_lock.
@group(0) @binding(3) var t_original: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index << 1u) & 2) * 2.0 - 1.0;
    let y = f32(i32(vertex_index & 2u) * -2) + 1.0;
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let col = textureSample(t_stroke, s_stroke, in.uv);
    return col * u_stroke.opacity;
}

@fragment
fn fs_alpha_lock(in: VertexOutput) -> @location(0) vec4<f32> {
    let stroke = textureSample(t_stroke, s_stroke, in.uv) * u_stroke.opacity;
    let original = textureSample(t_original, s_stroke, in.uv);
    let coverage = stroke.a * original.a;
    return vec4<f32>(stroke.rgb * original.a, coverage);
}
"#,
            )),
        });

        let commit_paint_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Commit Paint Pipeline Layout"),
                bind_group_layouts: &[Some(&commit_paint_bind_group_layout)],
                immediate_size: 0,
            });

        let commit_paint_pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Commit Paint Pipeline"),
                layout: Some(&commit_paint_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &commit_stroke_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &commit_stroke_shader,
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

        // Verrouillage alpha : le trait est multiplie par l'alpha d'origine et
        // la fusion laisse intact le canal alpha de destination. Les pixels
        // initialement transparents restent donc transparents.
        let alpha_lock_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Alpha Lock Pipeline Layout"),
                bind_group_layouts: &[Some(&alpha_lock_bind_group_layout)],
                immediate_size: 0,
            });
        let alpha_lock_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Alpha Lock Pipeline"),
            layout: Some(&alpha_lock_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &commit_stroke_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &commit_stroke_shader,
                entry_point: Some("fs_alpha_lock"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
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

        // Le shader de commit renvoie `col * opacity` : avec un tracé blanc
        // prémultiplié, `col.r = alpha`, exactement la valeur de masque voulue.
        let commit_mask_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Commit Mask Pipeline"),
            layout: Some(&commit_paint_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &commit_stroke_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &commit_stroke_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::R8Unorm,
                    // Le ruban accumule déjà la couverture maximale : on
                    // remplace la valeur du masque par cette couverture.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent::REPLACE,
                        alpha: wgpu::BlendComponent::REPLACE,
                    }),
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

        let selected_layer_ids = std::iter::once(layers[active_layer].id).collect::<BTreeSet<_>>();
        let composite_bg_signature = layers
            .iter()
            .map(|layer| (layer.id, layer.clipping, layer.mask_view.is_some()))
            .collect();

        let dab_instance_capacity = 2048;
        let dab_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Dab Instance Buffer"),
            size: (dab_instance_capacity * std::mem::size_of::<DabInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut canvas = Self {
            width,
            height,
            layers,
            active_layer,
            selected_layer_ids,
            composite_texture,
            composite_view,
            ping_pong_texture,
            ping_pong_view,
            clip_fallback_texture,
            clip_fallback_view,
            mask_fallback_texture,
            mask_fallback_view,
            mask_edit_layer: None,
            undo_stack: Vec::with_capacity(Self::MAX_UNDO_ACTIONS),
            redo_stack: Vec::with_capacity(Self::MAX_UNDO_ACTIONS),
            document_revision: 0,
            next_document_revision: 1,
            undo_revisions: Vec::new(),
            redo_revisions: Vec::new(),
            visible_layer_scratch: Vec::with_capacity(8),
            composite_bg_from_composite,
            composite_bg_from_pingpong,
            composition_generation: 0,
            composite_bg_generation: 0,
            composite_bg_signature,
            accumulated_dabs: Vec::with_capacity(1024),
            stroke_texture,
            stroke_view,
            stroke_bind_group,
            stroke_uniform_buffer,
            is_stroke_active: false,
            is_stroke_erase: false,
            alpha_lock_snapshot: Some(alpha_lock_snapshot),
            alpha_lock_snapshot_view: Some(alpha_lock_snapshot_view),
            alpha_lock_bind_group: Some(alpha_lock_bind_group),
            canvas_uniform_buffer,
            canvas_bind_group,
            brush_stroke_pipeline,
            brush_paint_pipeline,
            brush_erase_pipeline,
            mask_erase_pipeline,
            commit_paint_pipeline,
            alpha_lock_pipeline,
            commit_mask_pipeline,
            layer_blit_pipeline,
            layer_blit_bind_group_layout,
            layer_sampler,
            brush_atlas_texture,
            brush_atlas_view,
            brush_atlas_sampler,
            brush_atlas_bind_group_layout,
            brush_atlas_bind_group,
            dab_instance_buffer,
            dab_instance_capacity,
            selection_mask_texture,
            selection_mask_view,
            selection_mask_sampler,
            selection_bind_group_layout,
            selection_bind_group,
            has_selection: false,
            selection_cpu_mask,
            anim_time: 0.0,
            transform_renderer: crate::engine::transform::TransformRenderer::new(device),
            transform_session: crate::engine::transform::TransformSession::new(),
            needs_composite: true,
        };

        canvas.composite(queue, device);
        canvas
    }

    pub fn screen_to_canvas(
        &self,
        screen_pos: [f32; 2],
        screen_size: [f32; 2],
        pan: [f32; 2],
        zoom: f32,
    ) -> [f32; 2] {
        let center_x = screen_size[0] * 0.5;
        let center_y = screen_size[1] * 0.5;

        let canvas_x = (screen_pos[0] - center_x - pan[0]) / zoom + self.width as f32 * 0.5;
        let canvas_y = (screen_pos[1] - center_y - pan[1]) / zoom + self.height as f32 * 0.5;

        [canvas_x, canvas_y]
    }

    /// Réalloue les textures système du Canvas lorsque les dimensions changent (chargement .agd, redimensionnement, etc.)
    pub fn reallocate_system_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        new_width: u32,
        new_height: u32,
    ) {
        self.transform_session = crate::engine::transform::TransformSession::new();
        self.width = new_width;
        self.height = new_height;

        self.composite_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Canvas Composite Texture"),
            size: wgpu::Extent3d {
                width: new_width,
                height: new_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.composite_view = self
            .composite_texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.ping_pong_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Canvas Ping-Pong Texture"),
            size: wgpu::Extent3d {
                width: new_width,
                height: new_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.ping_pong_view = self
            .ping_pong_texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.stroke_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Stroke Scratch Texture"),
            size: wgpu::Extent3d {
                width: new_width,
                height: new_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        self.stroke_view = self
            .stroke_texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut stroke_clear_encoder =
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Clear Stroke Scratch Reinit Encoder"),
            });
        {
            let _pass = stroke_clear_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Stroke Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.stroke_view,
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
        }
        queue.submit(std::iter::once(stroke_clear_encoder.finish()));

        let commit_layout = self.commit_paint_pipeline.get_bind_group_layout(0);
        let stroke_uniform = LayerUniform {
            opacity: 1.0,
            blend_mode: 0,
            _pad0: 0.0,
            _pad1: 0.0,
            _extra_pad: [0.0; 4],
        };
        let stroke_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Stroke Uniform Buffer"),
            contents: bytemuck::cast_slice(&[stroke_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        self.stroke_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Stroke Bind Group"),
            layout: &commit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: stroke_uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.stroke_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.layer_sampler),
                },
            ],
        });

        self.selection_mask_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Selection Mask Texture"),
            size: wgpu::Extent3d {
                width: new_width,
                height: new_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.selection_mask_view = self
            .selection_mask_texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.selection_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Selection Mask Bind Group"),
            layout: &self.selection_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.selection_mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.selection_mask_sampler),
                },
            ],
        });

        self.selection_cpu_mask = vec![0u8; (new_width * new_height) as usize];
        self.has_selection = false;

        let canvas_uniform = CanvasUniform {
            canvas_size: [new_width as f32, new_height as f32],
            has_selection: 0,
            _pad: 0.0,
        };
        queue.write_buffer(
            &self.canvas_uniform_buffer,
            0,
            bytemuck::cast_slice(&[canvas_uniform]),
        );
        // Les vues composite/ping-pong viennent d'être recréées : les bind
        // groups en cache référencent les anciennes textures et doivent être
        // reconstruits même si le nombre de calques est inchangé.
        self.invalidate_composition_cache();
    }

    /// Crée un nouveau projet vierge avec les dimensions spécifiées
    pub fn new_project(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
    ) {
        self.transform_session = crate::engine::transform::TransformSession::new();
        self.reallocate_system_textures(device, queue, width, height);
        self.layers.clear();

        let background_layer = Layer::new(
            device,
            queue,
            width,
            height,
            "Calque 0 (Fond)".to_string(),
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::WHITE,
        );

        let drawing_layer = Layer::new(
            device,
            queue,
            width,
            height,
            "Calque 1".to_string(),
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );

        self.layers = vec![background_layer, drawing_layer];
        self.active_layer = 1;
        self.mask_edit_layer = None;
        self.reset_document_history();
        self.is_stroke_active = false;
        self.accumulated_dabs.clear();
        self.has_selection = false;
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();

        self.composite(queue, device);
    }

    /// Redimensionne la toile en conservant le contenu des calques existants ancré en haut à gauche
    pub fn resize_canvas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        new_width: u32,
        new_height: u32,
    ) {
        if new_width == self.width && new_height == self.height {
            return;
        }
        if new_width == 0 || new_height == 0 {
            return;
        }

        self.transform_session = crate::engine::transform::TransformSession::new();

        let old_w = self.width;
        let old_h = self.height;
        let copy_w = old_w.min(new_width);
        let copy_h = old_h.min(new_height);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Resize Canvas Copy Encoder"),
        });

        let mut new_layers = Vec::with_capacity(self.layers.len());
        for (i, old_layer) in self.layers.iter().enumerate() {
            let mut new_layer = Layer::new(
                device,
                queue,
                new_width,
                new_height,
                old_layer.name.clone(),
                &self.layer_blit_bind_group_layout,
                &self.layer_sampler,
                &self.mask_fallback_view,
                if i == 0 {
                    wgpu::Color::WHITE
                } else {
                    wgpu::Color::TRANSPARENT
                },
            );
            new_layer.visible = old_layer.visible;
            new_layer.set_opacity(queue, old_layer.opacity);
            new_layer.set_blend_mode(queue, old_layer.blend_mode);
            new_layer.set_clipping(queue, old_layer.clipping);
            new_layer.alpha_locked = old_layer.alpha_locked;

            if let Some(old_mask) = old_layer.mask_cpu.as_ref() {
                let mut resized = vec![255u8; (new_width * new_height) as usize];
                for y in 0..copy_h {
                    for x in 0..copy_w {
                        let old_idx = (y * old_w + x) as usize;
                        let new_idx = (y * new_width + x) as usize;
                        if let (Some(src), Some(dst)) =
                            (old_mask.get(old_idx), resized.get_mut(new_idx))
                        {
                            *dst = *src;
                        }
                    }
                }
                let layout = self.layer_blit_bind_group_layout.clone();
                let sampler = self.layer_sampler.clone();
                let fallback = self.mask_fallback_view.clone();
                new_layer
                    .set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, resized)
                    .map_err(|_| ())
                    .ok();
            }

            if copy_w > 0 && copy_h > 0 {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &old_layer.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &new_layer.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: copy_w,
                        height: copy_h,
                        depth_or_array_layers: 1,
                    },
                );
            }
            new_layers.push(new_layer);
        }
        queue.submit(std::iter::once(encoder.finish()));

        let prev_selection = std::mem::take(&mut self.selection_cpu_mask);
        let prev_has_selection = self.has_selection;
        self.reallocate_system_textures(device, queue, new_width, new_height);
        let prev_layers = std::mem::replace(&mut self.layers, new_layers);
        self.mask_edit_layer = None;
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();
        self.accumulated_dabs.clear();
        // Les actions anterieures restent valables : elles ne sont atteintes
        // qu'apres avoir annule ce redimensionnement et retrouve leurs dimensions.
        self.push_undo_action(UndoAction::CanvasResized {
            prev_width: old_w,
            prev_height: old_h,
            prev_layers,
            prev_selection,
            prev_has_selection,
        });

        self.composite(queue, device);
    }

    pub fn update_canvas_uniform(&self, queue: &wgpu::Queue) {
        let canvas_uniform = CanvasUniform {
            canvas_size: [self.width as f32, self.height as f32],
            has_selection: if self.has_selection { 1 } else { 0 },
            _pad: 0.0,
        };
        queue.write_buffer(
            &self.canvas_uniform_buffer,
            0,
            bytemuck::cast_slice(&[canvas_uniform]),
        );
    }

    pub fn canvas_to_screen(
        &self,
        canvas_pos: [f32; 2],
        screen_size: [f32; 2],
        pan: [f32; 2],
        zoom: f32,
    ) -> [f32; 2] {
        let center_x = screen_size[0] * 0.5;
        let center_y = screen_size[1] * 0.5;
        let screen_x = (canvas_pos[0] - self.width as f32 * 0.5) * zoom + center_x + pan[0];
        let screen_y = (canvas_pos[1] - self.height as f32 * 0.5) * zoom + center_y + pan[1];
        [screen_x, screen_y]
    }

    /// Projette une coordonnée de la toile en points logiques egui avec fidélité sous-pixellique et support DPI
    pub fn canvas_to_egui_point(
        &self,
        canvas_pos: [f32; 2],
        physical_screen_size: [f32; 2],
        pan: [f32; 2],
        zoom: f32,
        pixels_per_point: f32,
    ) -> egui::Pos2 {
        let center_x = physical_screen_size[0] * 0.5;
        let center_y = physical_screen_size[1] * 0.5;
        let phys_x = (canvas_pos[0] - self.width as f32 * 0.5) * zoom + center_x + pan[0];
        let phys_y = (canvas_pos[1] - self.height as f32 * 0.5) * zoom + center_y + pan[1];
        let ppp = pixels_per_point.max(0.01);
        egui::pos2(phys_x / ppp, phys_y / ppp)
    }
}
