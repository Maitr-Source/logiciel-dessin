use super::*;

impl Canvas {
    /// Invalide le cache de bind groups de composition et demande un nouveau
    /// composite. À appeler pour toute mutation structurelle (liste, ordre,
    /// textures ou vues liées par les bind groups).
    pub(super) fn invalidate_composition_cache(&mut self) {
        self.composition_generation = self.composition_generation.wrapping_add(1);
        self.needs_composite = true;
    }

    /// Compose deux calques sur fond transparent avec le shader d'affichage.
    pub(super) fn composite_pair_on_transparent(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lower_idx: usize,
        upper_idx: usize,
    ) -> Option<(wgpu::Texture, bool)> {
        let lower = self.layers.get(lower_idx)?;
        let upper = self.layers.get(upper_idx)?;
        let descriptor = wgpu::TextureDescriptor {
            label: Some("Merge Pair Target"),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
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
        };
        let first = device.create_texture(&descriptor);
        let second = device.create_texture(&descriptor);
        let first_view = first.create_view(&wgpu::TextureViewDescriptor::default());
        let second_view = second.create_view(&wgpu::TextureViewDescriptor::default());

        let make_group =
            |layer: &Layer, src_view: &wgpu::TextureView, clip_view: &wgpu::TextureView| {
                let mask_view = layer.mask_view.as_ref().unwrap_or(&self.mask_fallback_view);
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Merge Pair Blit Bind Group"),
                    layout: &self.layer_blit_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: layer.uniform_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(src_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&layer.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.layer_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(clip_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(mask_view),
                        },
                    ],
                })
            };

        let lower_clip = if lower.clipping && lower_idx > 0 {
            &self.layers[lower_idx - 1].view
        } else {
            &self.clip_fallback_view
        };
        let upper_clip = if upper.clipping {
            &lower.view
        } else {
            &self.clip_fallback_view
        };
        let lower_group = make_group(lower, &self.clip_fallback_view, lower_clip);
        let upper_group = make_group(upper, &first_view, upper_clip);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Merge Pair Encoder"),
        });
        if lower.visible {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Merge Pair Lower Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &first_view,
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
            pass.set_pipeline(&self.layer_blit_pipeline);
            pass.set_bind_group(0, &lower_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if upper.visible {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Merge Pair Upper Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &second_view,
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
            pass.set_pipeline(&self.layer_blit_pipeline);
            pass.set_bind_group(0, &upper_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(std::iter::once(encoder.finish()));

        let result = if upper.visible { second } else { first };
        Some((result, lower.visible || upper.visible))
    }

    /// Construit un bind group de composition pour un calque donné, lié à une
    /// texture source precise (composite_view ou ping_pong_view).
    pub(super) fn make_composite_bind_group(
        device: &wgpu::Device,
        layer: &Layer,
        layer_idx: usize,
        all_layers: &[Layer],
        src_view: &wgpu::TextureView,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        clip_fallback: &wgpu::TextureView,
        mask_fallback: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let clip_view = if layer.clipping && layer_idx > 0 {
            &all_layers[layer_idx - 1].view
        } else {
            clip_fallback
        };
        let mask_view = layer.mask_view.as_ref().unwrap_or(mask_fallback);
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!("Composite Blit Bind Group {}", layer.id)),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: layer.uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&layer.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(clip_view),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
            ],
        })
    }

    /// (Re)construit les caches de bind groups de composition pour tous les
    /// calques. Appele apres toute mutation de la liste des calques.
    fn rebuild_composite_bind_groups(&mut self, device: &wgpu::Device) {
        self.composite_bg_from_composite.clear();
        self.composite_bg_from_pingpong.clear();
        self.composite_bg_from_composite.reserve(self.layers.len());
        self.composite_bg_from_pingpong.reserve(self.layers.len());
        for (layer_idx, layer) in self.layers.iter().enumerate() {
            self.composite_bg_from_composite
                .push(Self::make_composite_bind_group(
                    device,
                    layer,
                    layer_idx,
                    &self.layers,
                    &self.composite_view,
                    &self.layer_blit_bind_group_layout,
                    &self.layer_sampler,
                    &self.clip_fallback_view,
                    &self.mask_fallback_view,
                ));
            self.composite_bg_from_pingpong
                .push(Self::make_composite_bind_group(
                    device,
                    layer,
                    layer_idx,
                    &self.layers,
                    &self.ping_pong_view,
                    &self.layer_blit_bind_group_layout,
                    &self.layer_sampler,
                    &self.clip_fallback_view,
                    &self.mask_fallback_view,
                ));
        }
        self.composite_bg_generation = self.composition_generation;
        self.composite_bg_signature = self
            .layers
            .iter()
            .map(|layer| (layer.id, layer.clipping, layer.mask_view.is_some()))
            .collect();
    }

    /// Vérifie que les bind groups en cache lient toujours les bonnes vues.
    /// La génération couvre les mutations passant par le Canvas ; la signature
    /// rattrape les modifications directes d'un `Layer` par l'UI.
    fn composite_bind_cache_is_current(&self) -> bool {
        self.composite_bg_from_composite.len() == self.layers.len()
            && self.composite_bg_from_pingpong.len() == self.layers.len()
            && self.composite_bg_generation == self.composition_generation
            && self.composite_bg_signature.len() == self.layers.len()
            && self
                .layers
                .iter()
                .zip(self.composite_bg_signature.iter())
                .all(|(layer, (id, clipping, has_mask))| {
                    layer.id == *id
                        && layer.clipping == *clipping
                        && layer.mask_view.is_some() == *has_mask
                })
    }

    pub fn composite(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) {
        self.visible_layer_scratch.clear();

        // S'assurer que le cache de bind groups correspond aux vues courantes.
        if !self.composite_bind_cache_is_current() {
            self.rebuild_composite_bind_groups(device);
        }
        self.visible_layer_scratch.extend(
            self.layers
                .iter()
                .enumerate()
                .filter(|(_, l)| l.visible && l.opacity > 0.0)
                .map(|(i, _)| i),
        );
        let visible_indices = &self.visible_layer_scratch;

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Canvas Composite Encoder"),
        });

        if visible_indices.is_empty() {
            {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Clear Composite Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.composite_view,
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
            queue.submit(std::iter::once(encoder.finish()));
            self.needs_composite = false;
            return;
        }

        // Les deux textures sont remises a zero : la source de la premiere
        // passe est toujours transparente, quel que soit le nombre de calques.
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Composite Targets Pass"),
                color_attachments: &[
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.composite_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    }),
                    Some(wgpu::RenderPassColorAttachment {
                        view: &self.ping_pong_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    }),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        // Alternance de cibles ping-pong : 0 = composite_view, 1 = ping_pong_view.
        // `current_target` designe la source de la passe courante. Choisir sa
        // valeur initiale selon la parite garantit que le resultat final est
        // toujours dans composite_view, sans copie supplementaire.
        let mut current_target = if visible_indices.len().is_multiple_of(2) {
            0
        } else {
            1
        };

        for &layer_idx in visible_indices.iter() {
            let use_composite_as_src = current_target == 0;
            let render_view = if use_composite_as_src {
                &self.ping_pong_view
            } else {
                &self.composite_view
            };
            current_target = 1 - current_target;

            // Bind group pre-alloue (pas d'allocation driver-side par frame).
            let blit_bind_group = if use_composite_as_src {
                &self.composite_bg_from_composite[layer_idx]
            } else {
                &self.composite_bg_from_pingpong[layer_idx]
            };

            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Composite Layer Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: render_view,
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

                pass.set_pipeline(&self.layer_blit_pipeline);
                pass.set_bind_group(0, blit_bind_group, &[]);
                pass.draw(0..3, 0..1);

                // Incrustation du tracé en cours au-dessus du calque actif pour le pinceau
                if self.is_stroke_active && layer_idx == self.active_layer {
                    pass.set_pipeline(&self.commit_paint_pipeline);
                    pass.set_bind_group(0, &self.stroke_bind_group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }

            if self.transform_session.is_active
                && layer_idx == self.transform_session.source_layer_idx
                && let Some(floating_view) = &self.transform_session.floating_view
            {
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
                self.transform_renderer.render(
                    &mut encoder,
                    render_view,
                    floating_view,
                    device,
                    queue,
                    tf_uniform,
                );
            }
        }

        // Gardien défensif : la parite choisie ci-dessus devrait toujours laisser
        // le resultat dans composite_view. La copie ne sert qu'en cas d'ecart.
        debug_assert_eq!(current_target, 0);
        if current_target == 1 {
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.ping_pong_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &self.composite_texture,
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
        }

        queue.submit(std::iter::once(encoder.finish()));
        self.needs_composite = false;
    }
}
