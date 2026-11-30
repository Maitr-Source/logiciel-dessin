use super::*;

/// Donnees RGBA8 d'une selection copiee, avec son masque 8 bits.
#[derive(Debug, Clone)]
pub struct Clipboard {
    pub width: u32,
    pub height: u32,
    /// RGBA non prémultiplié, ligne par ligne, sans padding.
    pub pixels: Vec<u8>,
    /// Un octet par pixel : 255 = opaque, 0 = transparent.
    pub mask: Vec<u8>,
}

impl Canvas {
    pub fn upload_selection_mask(&self, queue: &wgpu::Queue) {
        if self.width == 0
            || self.height == 0
            || self.selection_cpu_mask.len() != (self.width * self.height) as usize
        {
            return;
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.selection_mask_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &self.selection_cpu_mask,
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
        self.update_canvas_uniform(queue);
    }

    pub fn clear_selection(&mut self, queue: &wgpu::Queue) {
        self.selection_cpu_mask.fill(0);
        self.has_selection = false;
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn select_all(&mut self, queue: &wgpu::Queue) {
        self.selection_cpu_mask.fill(255);
        self.has_selection = true;
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn invert_selection(&mut self, queue: &wgpu::Queue) {
        self.has_selection =
            crate::drawing::selection::invert_selection_mask(&mut self.selection_cpu_mask);
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn apply_rect_selection(
        &mut self,
        queue: &wgpu::Queue,
        rect: [f32; 4],
        mode: crate::drawing::selection::SelectionMode,
    ) {
        self.has_selection = crate::drawing::selection::rasterize_rectangle(
            self.width,
            self.height,
            rect,
            mode,
            &mut self.selection_cpu_mask,
        );
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn apply_lasso_selection(
        &mut self,
        queue: &wgpu::Queue,
        points: &[[f32; 2]],
        mode: crate::drawing::selection::SelectionMode,
    ) {
        self.has_selection = crate::drawing::selection::rasterize_lasso(
            self.width,
            self.height,
            points,
            mode,
            &mut self.selection_cpu_mask,
        );
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn delete_selected_pixels(&mut self, queue: &wgpu::Queue, device: &wgpu::Device) -> bool {
        if !self.has_selection || self.active_layer >= self.layers.len() {
            return false;
        }

        let bounds = match crate::drawing::selection::compute_selection_bounds(
            &self.selection_cpu_mask,
            self.width,
            self.height,
        ) {
            Some(b) => b,
            None => return false,
        };

        let dirty = DirtyRect {
            x: bounds[0],
            y: bounds[1],
            width: bounds[2],
            height: bounds[3],
        };

        let sub_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Delete Selection Undo Sub-Texture"),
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
            label: Some("Delete Selection Undo Encoder"),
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

        // Enregistrer l'action dans l'Undo stack
        self.push_undo_action(UndoAction::PaintStroke {
            layer_idx: self.active_layer,
            dirty_rect: dirty,
            sub_texture,
        });

        // Appliquer l'effacement GPU avec un dab couvrant toute la toile (filtré par le masque de sélection)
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
        self.needs_composite = true;
        true
    }

    /// Copie la partie selectionnee du calque actif dans le presse-papiers interne.
    /// Les pixels hors selection sont rendus transparents par le masque.
    pub fn copy_selection(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Clipboard> {
        if !self.has_selection || self.active_layer >= self.layers.len() {
            return None;
        }
        let bounds = crate::drawing::selection::compute_selection_bounds(
            &self.selection_cpu_mask,
            self.width,
            self.height,
        )?;
        let [x0, y0, w, h] = bounds;
        if w == 0 || h == 0 {
            return None;
        }
        let full = read_rgba_texture(
            device,
            queue,
            &self.layers[self.active_layer].texture,
            self.width,
            self.height,
        )?;
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        let mut mask = vec![0u8; w as usize * h as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let src_x = x0 as usize + x;
                let src_y = y0 as usize + y;
                let src = (src_y * self.width as usize + src_x) * 4;
                let dst = (y * w as usize + x) * 4;
                let alpha = self.selection_cpu_mask[src_y * self.width as usize + src_x];
                pixels[dst..dst + 4].copy_from_slice(&full[src..src + 4]);
                pixels[dst + 3] = ((pixels[dst + 3] as u16 * alpha as u16) / 255) as u8;
                mask[y * w as usize + x] = alpha;
            }
        }
        Some(Clipboard {
            width: w,
            height: h,
            pixels,
            mask,
        })
    }

    /// Colle le presse-papiers dans un nouveau calque annulable.
    /// L'origine est donnee en coordonnees canvas (coin superieur gauche).
    pub fn paste_clipboard(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        clipboard: &Clipboard,
        origin: [i32; 2],
    ) -> Option<usize> {
        let idx = self.add_layer(device, queue, "Colle".to_string());
        let mut full = vec![0u8; self.width as usize * self.height as usize * 4];
        for y in 0..clipboard.height as i32 {
            let target_y = origin[1] + y;
            if target_y < 0 || target_y >= self.height as i32 {
                continue;
            }
            for x in 0..clipboard.width as i32 {
                let target_x = origin[0] + x;
                if target_x < 0 || target_x >= self.width as i32 {
                    continue;
                }
                let src = (y as usize * clipboard.width as usize + x as usize) * 4;
                let dst = (target_y as usize * self.width as usize + target_x as usize) * 4;
                full[dst..dst + 4].copy_from_slice(&clipboard.pixels[src..src + 4]);
            }
        }
        write_rgba_texture(
            queue,
            &self.layers[idx].texture,
            self.width,
            self.height,
            &full,
        );
        self.push_undo_action(UndoAction::LayerAdded { layer_idx: idx });
        self.needs_composite = true;
        Some(idx)
    }
}
