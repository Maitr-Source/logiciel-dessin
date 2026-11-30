use std::borrow::Cow;

use super::*;

impl Canvas {
    pub fn clear_stroke_texture(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Clear Stroke Scratch Pass Encoder"),
        });
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Stroke Scratch Pass"),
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
        queue.submit(std::iter::once(encoder.finish()));
    }

    /// Valide et clampe les dabs avant envoi GPU : rejette les valeurs non finies,
    /// clampe les positions et rayons aux limites du canvas, borne le rayon.
    fn sanitize_dabs(
        dabs: &[DabInstance],
        canvas_w: u32,
        canvas_h: u32,
        from_shape_mask: bool,
    ) -> Vec<DabInstance> {
        let cw = canvas_w as f32;
        let ch = canvas_h as f32;
        let mut out = Vec::with_capacity(dabs.len());
        for d in dabs {
            if !d.position[0].is_finite()
                || !d.position[1].is_finite()
                || !d.radius.is_finite()
                || !d.hardness.is_finite()
                || d.tilt.iter().any(|v| !v.is_finite())
                || d.color.iter().any(|c| !c.is_finite())
            {
                continue;
            }
            let mut copy = *d;
            copy.position[0] = copy.position[0].clamp(0.0, cw);
            copy.position[1] = copy.position[1].clamp(0.0, ch);
            copy.radius = copy.radius.clamp(0.01, cw.max(ch) * 0.5);
            copy.hardness = copy.hardness.clamp(0.0, 1.0);
            copy.color[0] = copy.color[0].clamp(0.0, 1.0);
            copy.color[1] = copy.color[1].clamp(0.0, 1.0);
            copy.color[2] = copy.color[2].clamp(0.0, 1.0);
            copy.color[3] = copy.color[3].clamp(0.0, 1.0);
            copy.angle = copy
                .angle
                .clamp(-std::f32::consts::PI, std::f32::consts::PI);
            if !from_shape_mask {
                copy.tilt[0] = copy.tilt[0].clamp(-1.0, 1.0);
                copy.tilt[1] = copy.tilt[1].clamp(-1.0, 1.0);
            }
            out.push(copy);
        }
        out
    }

    pub fn draw_dabs(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        dabs: &[DabInstance],
        is_erase: bool,
    ) {
        let dabs = Self::sanitize_dabs(dabs, self.width, self.height, false);
        self.submit_dabs(queue, device, dabs, is_erase);
    }

    /// Conserve l'étirement horizontal des segments produits par `dabs_from_mask`.
    pub(crate) fn draw_shape_dabs(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        dabs: &[DabInstance],
    ) {
        let dabs = Self::sanitize_dabs(dabs, self.width, self.height, true);
        self.submit_dabs(queue, device, dabs, false);
    }

    fn submit_dabs(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        dabs: Vec<DabInstance>,
        is_erase: bool,
    ) {
        if dabs.is_empty() || self.active_layer >= self.layers.len() {
            return;
        }

        if let Some(mask_layer) = self.mask_edit_layer {
            self.draw_mask_dabs(queue, device, &dabs, is_erase, mask_layer);
            return;
        }

        if is_erase {
            // Mode Gomme : modification directe du calque actif
            // L'arrière-plan blanc reste intact, aucun damier n'apparait !
            self.is_stroke_active = false;
            self.is_stroke_erase = false;

            let actual_dabs: Cow<'_, [DabInstance]> = if self.active_layer == 0 {
                // Sur le fond blanc, la gomme restaure du blanc pur
                Cow::Owned(
                    dabs.iter()
                        .map(|d| {
                            let mut copy = *d;
                            copy.color = [1.0, 1.0, 1.0, 1.0];
                            copy.erase = 0;
                            copy
                        })
                        .collect(),
                )
            } else {
                Cow::Borrowed(&dabs)
            };

            if actual_dabs.len() > self.dab_instance_capacity {
                self.dab_instance_capacity = (actual_dabs.len() * 2).max(2048);
                self.dab_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Resized Dab Instance Buffer"),
                    size: (self.dab_instance_capacity * std::mem::size_of::<DabInstance>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }

            queue.write_buffer(
                &self.dab_instance_buffer,
                0,
                bytemuck::cast_slice(actual_dabs.as_ref()),
            );

            let active_view = &self.layers[self.active_layer].view;
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Direct Erase Encoder"),
            });

            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Direct Erase Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: active_view,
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

                if self.active_layer == 0 {
                    pass.set_pipeline(&self.brush_paint_pipeline);
                } else {
                    pass.set_pipeline(&self.brush_erase_pipeline);
                }

                pass.set_bind_group(0, &self.canvas_bind_group, &[]);
                pass.set_bind_group(1, &self.brush_atlas_bind_group, &[]);
                pass.set_bind_group(2, &self.selection_bind_group, &[]);
                pass.set_vertex_buffer(0, self.dab_instance_buffer.slice(..));
                pass.draw(0..6, 0..actual_dabs.len() as u32);
            }

            queue.submit(std::iter::once(encoder.finish()));
            self.needs_composite = true;
        } else {
            // Mode Pinceau : rendu sur le tampon de tracé avec l'opération Max (opacité uniforme garantie)
            self.is_stroke_active = true;
            self.is_stroke_erase = false;
            self.accumulated_dabs.extend_from_slice(&dabs);

            if dabs.len() > self.dab_instance_capacity {
                self.dab_instance_capacity = (dabs.len() * 2).max(2048);
                self.dab_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Resized Dab Instance Buffer"),
                    size: (self.dab_instance_capacity * std::mem::size_of::<DabInstance>()) as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }

            queue.write_buffer(&self.dab_instance_buffer, 0, bytemuck::cast_slice(&dabs));

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Draw Stroke Dabs Encoder"),
            });

            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Draw Stroke Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.stroke_view,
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

                pass.set_pipeline(&self.brush_stroke_pipeline);
                pass.set_bind_group(0, &self.canvas_bind_group, &[]);
                pass.set_bind_group(1, &self.brush_atlas_bind_group, &[]);
                pass.set_bind_group(2, &self.selection_bind_group, &[]);
                pass.set_vertex_buffer(0, self.dab_instance_buffer.slice(..));
                pass.draw(0..6, 0..dabs.len() as u32);
            }

            queue.submit(std::iter::once(encoder.finish()));
            self.needs_composite = true;
        }
    }

    /// Tracé dans le masque 8 bits : la gomme agit directement sur la texture R8,
    /// le pinceau accumule un ruban blanc dans `stroke_texture` puis est fusionné.
    fn draw_mask_dabs(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        dabs: &[DabInstance],
        is_erase: bool,
        layer_idx: usize,
    ) {
        let (mask_texture, mask_view) = match self.layers.get(layer_idx) {
            Some(layer) => match (layer.mask_texture.clone(), layer.mask_view.clone()) {
                (Some(texture), Some(view)) => (texture, view),
                _ => return,
            },
            None => return,
        };

        let actual_dabs: Vec<DabInstance> = dabs
            .iter()
            .map(|d| {
                let mut copy = *d;
                copy.color = [1.0, 1.0, 1.0, 1.0];
                copy.erase = u32::from(is_erase);
                copy
            })
            .collect();

        if actual_dabs.len() > self.dab_instance_capacity {
            self.dab_instance_capacity = (actual_dabs.len() * 2).max(2048);
            self.dab_instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Resized Mask Dab Instance Buffer"),
                size: (self.dab_instance_capacity * std::mem::size_of::<DabInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(
            &self.dab_instance_buffer,
            0,
            bytemuck::cast_slice(&actual_dabs),
        );

        let dirty = match DirtyRect::from_dabs(&actual_dabs, self.width, self.height) {
            Some(d) => d,
            None => return,
        };

        if is_erase {
            let sub_cpu = read_mask_rect(device, queue, &mask_texture, dirty)
                .unwrap_or_else(|| self.mask_rect_from_cpu(layer_idx, dirty));
            let sub_texture = Self::new_mask_snapshot_texture(device, dirty);

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Mask Erase Encoder"),
            });
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &mask_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: dirty.x,
                        y: dirty.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &sub_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: dirty.width,
                    height: dirty.height,
                    depth_or_array_layers: 1,
                },
            );
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Mask Erase Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &mask_view,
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
                pass.set_pipeline(&self.mask_erase_pipeline);
                pass.set_bind_group(0, &self.canvas_bind_group, &[]);
                pass.set_bind_group(1, &self.brush_atlas_bind_group, &[]);
                pass.set_bind_group(2, &self.selection_bind_group, &[]);
                pass.set_vertex_buffer(0, self.dab_instance_buffer.slice(..));
                pass.draw(0..6, 0..actual_dabs.len() as u32);
            }
            queue.submit(std::iter::once(encoder.finish()));

            self.push_undo_action(UndoAction::MaskStroke {
                layer_idx,
                dirty_rect: dirty,
                sub_texture,
                sub_cpu,
            });
            self.sync_mask_rect_from_gpu(queue, device, layer_idx, dirty);
            self.needs_composite = true;
        } else {
            self.is_stroke_active = true;
            self.is_stroke_erase = false;
            self.accumulated_dabs.extend_from_slice(&actual_dabs);

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Draw Mask Dabs Encoder"),
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Draw Mask Dabs Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.stroke_view,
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
                pass.set_pipeline(&self.brush_stroke_pipeline);
                pass.set_bind_group(0, &self.canvas_bind_group, &[]);
                pass.set_bind_group(1, &self.brush_atlas_bind_group, &[]);
                pass.set_bind_group(2, &self.selection_bind_group, &[]);
                pass.set_vertex_buffer(0, self.dab_instance_buffer.slice(..));
                pass.draw(0..6, 0..actual_dabs.len() as u32);
            }
            queue.submit(std::iter::once(encoder.finish()));
        }
    }

    pub(super) fn new_mask_snapshot_texture(
        device: &wgpu::Device,
        dirty: DirtyRect,
    ) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Mask Undo Snapshot"),
            size: wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    pub(super) fn mask_rect_from_cpu(&self, layer_idx: usize, dirty: DirtyRect) -> Vec<u8> {
        self.layers
            .get(layer_idx)
            .and_then(|l| l.mask_cpu.as_deref())
            .map(|mask| dirty.extract_mask_subtexture(mask, self.width, self.height))
            .unwrap_or_else(|| vec![255u8; (dirty.width * dirty.height) as usize])
    }

    pub(super) fn sync_mask_rect_from_gpu(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        layer_idx: usize,
        dirty: DirtyRect,
    ) {
        let Some(texture) = self
            .layers
            .get(layer_idx)
            .and_then(|l| l.mask_texture.clone())
        else {
            return;
        };
        let Some(updated) = read_mask_rect(device, queue, &texture, dirty) else {
            return;
        };
        if let Some(mask) = self
            .layers
            .get_mut(layer_idx)
            .and_then(|l| l.mask_cpu.as_mut())
        {
            dirty.restore_mask_subtexture(mask, self.width, self.height, &updated);
        }
    }

    fn commit_mask_stroke(&mut self, queue: &wgpu::Queue, device: &wgpu::Device, dirty: DirtyRect) {
        let layer_idx = match self.mask_edit_layer {
            Some(idx) if idx < self.layers.len() => idx,
            _ => {
                self.clear_stroke_texture(queue, device);
                self.is_stroke_active = false;
                return;
            }
        };
        let (mask_texture, mask_view) = match self.layers.get(layer_idx) {
            Some(layer) => match (layer.mask_texture.clone(), layer.mask_view.clone()) {
                (Some(texture), Some(view)) => (texture, view),
                _ => {
                    self.clear_stroke_texture(queue, device);
                    self.is_stroke_active = false;
                    return;
                }
            },
            None => return,
        };

        let sub_cpu = read_mask_rect(device, queue, &mask_texture, dirty)
            .unwrap_or_else(|| self.mask_rect_from_cpu(layer_idx, dirty));
        let sub_texture = Self::new_mask_snapshot_texture(device, dirty);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Commit Mask Stroke Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mask_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &sub_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Commit Mask Stroke Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &mask_view,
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
            pass.set_pipeline(&self.commit_mask_pipeline);
            pass.set_bind_group(0, &self.stroke_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Mask Stroke Scratch Pass"),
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
        queue.submit(std::iter::once(encoder.finish()));

        self.push_undo_action(UndoAction::MaskStroke {
            layer_idx,
            dirty_rect: dirty,
            sub_texture,
            sub_cpu,
        });
        self.sync_mask_rect_from_gpu(queue, device, layer_idx, dirty);
        self.is_stroke_active = false;
        self.needs_composite = true;
    }

    pub fn commit_stroke(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) {
        if !self.is_stroke_active || self.active_layer >= self.layers.len() {
            self.accumulated_dabs.clear();
            self.is_stroke_active = false;
            return;
        }

        let dirty_rect = DirtyRect::from_dabs(&self.accumulated_dabs, self.width, self.height);
        self.accumulated_dabs.clear();

        let dirty = match dirty_rect {
            Some(d) => d,
            None => {
                // Tracé vide ou hors cadre : nettoyer le scratch texture et terminer
                self.clear_stroke_texture(queue, device);
                self.is_stroke_active = false;
                return;
            }
        };

        if self.mask_edit_layer.is_some() {
            self.commit_mask_stroke(queue, device, dirty);
            return;
        }

        // Allouer la sous-texture pour la sauvegarde de la région dirty-rect
        let sub_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("DirtyRect Undo Sub-Texture"),
            size: wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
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
            label: Some("Commit Stroke DirtyRect Encoder"),
        });

        // 1. Sauvegarder la sous-région du calque actif avant application du trait
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[self.active_layer].texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &sub_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );

        // Verrouillage alpha : on recopie l'etat courant du calque dans le
        // snapshot reuse (alloue une seule fois au lieu d'une texture full-canvas par trait).
        let alpha_lock_bg = if self.layers[self.active_layer].alpha_locked {
            let mut snapshot_encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Alpha Lock Snapshot Encoder"),
                });
            snapshot_encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.layers[self.active_layer].texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: self.alpha_lock_snapshot.as_ref().unwrap(),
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
            queue.submit(std::iter::once(snapshot_encoder.finish()));
            self.alpha_lock_bind_group.clone()
        } else {
            None
        };

        // 2. Fusionner stroke_texture sur le calque actif
        {
            let active_view = &self.layers[self.active_layer].view;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Commit Stroke Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: active_view,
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

            if let Some(bind_group) = &alpha_lock_bg {
                pass.set_pipeline(&self.alpha_lock_pipeline);
                pass.set_bind_group(0, bind_group, &[]);
            } else {
                pass.set_pipeline(&self.commit_paint_pipeline);
                pass.set_bind_group(0, &self.stroke_bind_group, &[]);
            }
            pass.draw(0..3, 0..1);
        }

        // 3. Réinitialiser la texture tampon de tracé
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Clear Stroke Scratch Pass"),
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

        queue.submit(std::iter::once(encoder.finish()));

        // 4. Enregistrer l'action PaintStroke dans undo_stack et vider redo_stack
        self.push_undo_action(UndoAction::PaintStroke {
            layer_idx: self.active_layer,
            dirty_rect: dirty,
            sub_texture,
        });

        self.is_stroke_active = false;
        self.needs_composite = true;
    }

    /// Exécute l'outil pot de peinture (Flood Fill) avec gestion de l'anti-aliasing, tolérance et expansion.
    pub fn flood_fill(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas_x: f32,
        canvas_y: f32,
        color: [f32; 4],
        settings: &crate::drawing::flood_fill::FloodFillSettings,
    ) -> bool {
        if self.active_layer >= self.layers.len() {
            return false;
        }

        if canvas_x < 0.0
            || canvas_y < 0.0
            || canvas_x >= self.width as f32
            || canvas_y >= self.height as f32
        {
            return false;
        }

        let start_x = canvas_x as u32;
        let start_y = canvas_y as u32;

        // Si une sélection est active et que le clic est en dehors de la sélection, ne rien faire.
        // Un masque désynchronisé (redimensionnement intervenu entre deux trames)
        // est ignoré : `execute_flood_fill` applique la même validation.
        let expected_mask_len = match (self.width as usize).checked_mul(self.height as usize) {
            Some(len) => len,
            None => return false,
        };
        let selection_valid =
            self.has_selection && self.selection_cpu_mask.len() == expected_mask_len;
        if selection_valid {
            let idx = (start_y as usize) * (self.width as usize) + (start_x as usize);
            if self.selection_cpu_mask[idx] == 0 {
                return false;
            }
        }

        // Échantillonnage source : calque actif ou composition globale
        let source_pixels = if settings.sample_all_layers {
            if self.needs_composite {
                self.composite(queue, device);
            }
            match self.read_texture_pixels(device, queue, &self.composite_texture) {
                Some(p) => p,
                None => return false,
            }
        } else {
            match self.read_texture_pixels(device, queue, &self.layers[self.active_layer].texture) {
                Some(p) => p,
                None => return false,
            }
        };

        // Calque cible (calque actif)
        let mut active_pixels = if !settings.sample_all_layers {
            source_pixels.clone()
        } else {
            match self.read_texture_pixels(device, queue, &self.layers[self.active_layer].texture) {
                Some(p) => p,
                None => return false,
            }
        };

        let selection_mask = if selection_valid {
            Some(self.selection_cpu_mask.as_slice())
        } else {
            None
        };

        let dirty = match crate::drawing::flood_fill::execute_flood_fill(
            self.width,
            self.height,
            start_x,
            start_y,
            &source_pixels,
            &mut active_pixels,
            color,
            settings,
            selection_mask,
        ) {
            Some(d) => d,
            None => return false,
        };

        // 1. Sauvegarder la sous-texture pour l'Undo
        let sub_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Flood Fill Undo Sub-Texture"),
            size: wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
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
            label: Some("Flood Fill Undo Encoder"),
        });

        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[self.active_layer].texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &sub_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        self.push_undo_action(UndoAction::PaintStroke {
            layer_idx: self.active_layer,
            dirty_rect: dirty,
            sub_texture,
        });

        // 2. Extraire la zone modifiée et la téléverser sur le GPU
        let needed = match u64::from(dirty.width)
            .checked_mul(u64::from(dirty.height))
            .and_then(|v| v.checked_mul(4))
        {
            Some(v) => v,
            None => return false,
        };
        let row_bytes = match usize::try_from(dirty.width)
            .ok()
            .and_then(|w| w.checked_mul(4))
        {
            Some(v) => v,
            None => return false,
        };
        let Some(row_end) = u64::from(dirty.y).checked_add(u64::from(dirty.height)) else {
            return false;
        };
        let mut dirty_slice = Vec::with_capacity(usize::try_from(needed).unwrap_or(0));
        for row in u64::from(dirty.y)..row_end {
            let Some(linear) = row
                .checked_mul(u64::from(self.width))
                .and_then(|v| v.checked_add(u64::from(dirty.x)))
                .and_then(|v| usize::try_from(v).ok())
            else {
                return false;
            };
            let Some(start) = linear.checked_mul(4) else {
                return false;
            };
            let Some(end) = start.checked_add(row_bytes) else {
                return false;
            };
            let Some(src) = active_pixels.get(start..end) else {
                return false;
            };
            dirty_slice.extend_from_slice(src);
        }

        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[self.active_layer].texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &dirty_slice,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dirty.width * 4),
                rows_per_image: Some(dirty.height),
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );

        self.needs_composite = true;
        true
    }
}
