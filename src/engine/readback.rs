use super::*;

/// Attend un mapping de buffer avec une borne temporelle : le rendu UI n'est
/// jamais bloqué indéfiniment si le pilote GPU ne répond pas.
fn wait_for_buffer_map(
    device: &wgpu::Device,
    rx: &std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
) -> bool {
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(2)),
    });
    matches!(
        rx.recv_timeout(std::time::Duration::from_millis(250)),
        Ok(Ok(()))
    )
}

/// Lit une région R8Unorm d'une texture de masque vers des octets CPU.
pub(super) fn read_mask_rect(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    rect: DirtyRect,
) -> Option<Vec<u8>> {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded = rect.width.div_ceil(align) * align;
    let buffer_size = u64::from(padded) * u64::from(rect.height);
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Mask Readback Buffer"),
        size: buffer_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Mask Readback Encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: rect.x,
                y: rect.y,
                z: 0,
            },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(rect.height),
            },
        },
        wgpu::Extent3d {
            width: rect.width,
            height: rect.height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    if !wait_for_buffer_map(device, &rx) {
        return None;
    }
    let data = slice.get_mapped_range().ok()?;
    let mut out = Vec::with_capacity((rect.width * rect.height) as usize);
    for row in 0..rect.height {
        let start = (row * padded) as usize;
        out.extend_from_slice(&data[start..start + rect.width as usize]);
    }
    drop(data);
    staging.unmap();
    Some(out)
}

/// Lit une texture RGBA8 complete vers des octets CPU (4 octets par pixel).
pub(super) fn read_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row_bytes = width * 4;
    let padded = row_bytes.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("RGBA Readback Buffer"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("RGBA Readback Encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |res| {
        let _ = tx.send(res);
    });
    if !wait_for_buffer_map(device, &rx) {
        return None;
    }
    let data = slice.get_mapped_range().ok()?;
    let mut out = Vec::with_capacity(row_bytes as usize * height as usize);
    for row in 0..height {
        let start = (row * padded) as usize;
        out.extend_from_slice(&data[start..start + row_bytes as usize]);
    }
    drop(data);
    staging.unmap();
    Some(out)
}

/// Ecrit des octets RGBA8 complets dans une texture, avec lignes alignees.
pub(super) fn write_rgba_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    pixels: &[u8],
) {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row_bytes = width * 4;
    let padded = row_bytes.div_ceil(align) * align;
    let mut padded_pixels = vec![0u8; (padded * height) as usize];
    for row in 0..height {
        let src = (row * row_bytes) as usize;
        let dst = (row * padded) as usize;
        padded_pixels[dst..dst + row_bytes as usize]
            .copy_from_slice(&pixels[src..src + row_bytes as usize]);
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &padded_pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(padded),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// Résultat d'une lecture GPU asynchrone d'un calque pour l'autosave.
#[derive(Debug)]
pub enum LayerReadStatus {
    Pending,
    Ready(project::AgdLayer),
    Failed(String),
}

/// Lecture d'un seul calque vers le CPU. Le mapping est sondé sans attente :
/// aucune trame n'est bloquée, même si le pilote GPU est lent.
#[derive(Debug)]
pub struct LayerReadback {
    buffer: wgpu::Buffer,
    receiver: std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    meta: project::AgdLayer,
    finished: bool,
}

impl LayerReadback {
    /// Tente de finaliser la lecture. `Pending` signifie qu'il faut repasser
    /// sur une trame ultérieure ; les octets ne sont copiés qu'une seule fois.
    pub fn poll(&mut self, device: &wgpu::Device) -> LayerReadStatus {
        if self.finished {
            return LayerReadStatus::Failed("Lecture déjà finalisée".to_string());
        }
        let _ = device.poll(wgpu::PollType::Poll);
        let mapped = match self.receiver.try_recv() {
            Ok(Ok(())) => true,
            Ok(Err(err)) => {
                self.finished = true;
                return LayerReadStatus::Failed(format!("Mapping GPU échoué : {err:?}"));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => return LayerReadStatus::Pending,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.finished = true;
                return LayerReadStatus::Failed("Callback de lecture GPU perdu".to_string());
            }
        };
        if !mapped {
            return LayerReadStatus::Pending;
        }

        let result = (|| -> Result<Vec<u8>, String> {
            let slice = self.buffer.slice(..);
            let data = slice
                .get_mapped_range()
                .map_err(|err| format!("Mapping GPU invalide : {err:?}"))?;
            let row_bytes = self.width as usize * 4;
            let padded = self.padded_bytes_per_row as usize;
            let needed = padded * self.height as usize;
            if data.len() < needed {
                drop(data);
                return Err("Buffer de lecture GPU tronqué".to_string());
            }
            let mut pixels = Vec::with_capacity(row_bytes * self.height as usize);
            for row in 0..self.height as usize {
                let start = row * padded;
                pixels.extend_from_slice(&data[start..start + row_bytes]);
            }
            drop(data);
            Ok(pixels)
        })();

        self.buffer.unmap();
        self.finished = true;
        match result {
            Ok(pixels) => {
                let mut layer = std::mem::take(&mut self.meta);
                layer.pixels = pixels;
                LayerReadStatus::Ready(layer)
            }
            Err(err) => LayerReadStatus::Failed(err),
        }
    }
}

impl Canvas {
    /// Démarre la lecture GPU d'un seul calque pour l'autosave incrémental.
    pub fn begin_autosave_layer_read(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
    ) -> Result<LayerReadback, String> {
        let layer = self
            .layers
            .get(layer_idx)
            .ok_or_else(|| format!("Calque d'autosave invalide : {layer_idx}"))?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded = self.width.saturating_mul(4);
        let padded = unpadded.div_ceil(align) * align;
        let buffer_size = u64::from(padded) * u64::from(self.height);
        if buffer_size > device.limits().max_buffer_size {
            return Err("Autosave : buffer de lecture trop volumineux".to_string());
        }

        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Autosave Layer Readback Buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Autosave Layer Readback Encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let (tx, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });

        let mut meta = project::AgdLayer {
            name: layer.name.clone(),
            visible: layer.visible,
            opacity: layer.opacity,
            blend_mode: layer.blend_mode as u32,
            pixels: Vec::new(),
            mask: layer.mask_cpu.clone(),
        };
        meta.set_clipping(layer.clipping);
        Ok(LayerReadback {
            buffer,
            receiver,
            width: self.width,
            height: self.height,
            padded_bytes_per_row: padded,
            meta,
            finished: false,
        })
    }

    /// Samples an N x N patch (e.g. 9x9) from composite_texture centered at (cx, cy).
    /// Center pixel is clamped to canvas bounds [0, width - 1], [0, height - 1].
    /// Pixels falling outside the canvas are clamped to edge pixels.
    /// Returns (center_pixel_rgb, patch_pixels_rgba8) with size * size elements in patch.
    pub fn sample_patch(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cx: f32,
        cy: f32,
        size: u32,
    ) -> Option<([f32; 3], Vec<[u8; 4]>)> {
        if self.width == 0 || self.height == 0 || size == 0 {
            return None;
        }

        let cx_clamped = (cx.round() as i32).clamp(0, self.width as i32 - 1);
        let cy_clamped = (cy.round() as i32).clamp(0, self.height as i32 - 1);

        let r = (size / 2) as i32;
        let origin_x = cx_clamped - r;
        let origin_y = cy_clamped - r;

        let rect_x0 = origin_x.clamp(0, self.width as i32) as u32;
        let rect_x1 = (origin_x + size as i32).clamp(0, self.width as i32) as u32;
        let rect_y0 = origin_y.clamp(0, self.height as i32) as u32;
        let rect_y1 = (origin_y + size as i32).clamp(0, self.height as i32) as u32;

        let copy_w = rect_x1.saturating_sub(rect_x0);
        let copy_h = rect_y1.saturating_sub(rect_y0);

        if copy_w == 0 || copy_h == 0 {
            return None;
        }

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT; // 256
        let unpadded_bytes = copy_w * 4;
        let padded_bytes_per_row = unpadded_bytes.div_ceil(align) * align;
        let buffer_size = (padded_bytes_per_row * copy_h) as u64;

        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Patch Sample Staging Buffer"),
            size: buffer_size.max(align as u64),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Sample Patch Encoder"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.composite_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: rect_x0,
                    y: rect_y0,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(copy_h),
                },
            },
            wgpu::Extent3d {
                width: copy_w,
                height: copy_h,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });

        if !wait_for_buffer_map(device, &rx) {
            return None;
        }
        if let Ok(data) = slice.get_mapped_range() {
            let mut patch_pixels = Vec::with_capacity((size * size) as usize);

            for py in 0..size {
                let canvas_y = (origin_y + py as i32).clamp(0, self.height as i32 - 1) as u32;
                let buf_y = canvas_y - rect_y0;

                for px in 0..size {
                    let canvas_x = (origin_x + px as i32).clamp(0, self.width as i32 - 1) as u32;
                    let buf_x = canvas_x - rect_x0;

                    let byte_offset = (buf_y * padded_bytes_per_row + buf_x * 4) as usize;
                    let rgba = [
                        data[byte_offset],
                        data[byte_offset + 1],
                        data[byte_offset + 2],
                        data[byte_offset + 3],
                    ];
                    patch_pixels.push(rgba);
                }
            }

            let center_buf_x = (cx_clamped as u32) - rect_x0;
            let center_buf_y = (cy_clamped as u32) - rect_y0;
            let center_offset = (center_buf_y * padded_bytes_per_row + center_buf_x * 4) as usize;
            let center_rgb = [
                data[center_offset] as f32 / 255.0,
                data[center_offset + 1] as f32 / 255.0,
                data[center_offset + 2] as f32 / 255.0,
            ];

            drop(data);
            staging_buffer.unmap();
            return Some((center_rgb, patch_pixels));
        }
        None
    }

    /// Variante non bloquante de `sample_patch` : le résultat est transmis au
    /// callback une fois le mapping GPU terminé, sans attendre dans la trame.
    pub fn sample_patch_async<F>(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cx: f32,
        cy: f32,
        size: u32,
        on_result: F,
    ) -> bool
    where
        F: FnOnce(([f32; 3], Vec<[u8; 4]>)) + Send + 'static,
    {
        if self.width == 0 || self.height == 0 || size == 0 {
            return false;
        }

        let cx_clamped = (cx.round() as i32).clamp(0, self.width as i32 - 1);
        let cy_clamped = (cy.round() as i32).clamp(0, self.height as i32 - 1);
        let radius = (size / 2) as i32;
        let origin_x = cx_clamped - radius;
        let origin_y = cy_clamped - radius;
        let rect_x0 = origin_x.clamp(0, self.width as i32) as u32;
        let rect_x1 = (origin_x + size as i32).clamp(0, self.width as i32) as u32;
        let rect_y0 = origin_y.clamp(0, self.height as i32) as u32;
        let rect_y1 = (origin_y + size as i32).clamp(0, self.height as i32) as u32;
        let copy_w = rect_x1.saturating_sub(rect_x0);
        let copy_h = rect_y1.saturating_sub(rect_y0);
        if copy_w == 0 || copy_h == 0 {
            return false;
        }

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = (copy_w * 4).div_ceil(align) * align;
        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Async Patch Sample Buffer"),
            size: (u64::from(padded_bytes_per_row) * u64::from(copy_h)).max(u64::from(align)),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Async Sample Patch Encoder"),
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.composite_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: rect_x0,
                    y: rect_y0,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(copy_h),
                },
            },
            wgpu::Extent3d {
                width: copy_w,
                height: copy_h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let callback_buffer = staging_buffer.clone();
        let canvas_width = self.width;
        let canvas_height = self.height;
        staging_buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                if result.is_err() {
                    return;
                }
                let slice = callback_buffer.slice(..);
                let Ok(data) = slice.get_mapped_range() else {
                    return;
                };
                let mut patch_pixels = Vec::with_capacity((size * size) as usize);
                for py in 0..size {
                    let canvas_y = (origin_y + py as i32).clamp(0, canvas_height as i32 - 1) as u32;
                    let buf_y = canvas_y.saturating_sub(rect_y0);
                    for px in 0..size {
                        let canvas_x =
                            (origin_x + px as i32).clamp(0, canvas_width as i32 - 1) as u32;
                        let buf_x = canvas_x.saturating_sub(rect_x0);
                        let offset = (buf_y * padded_bytes_per_row + buf_x * 4) as usize;
                        if offset + 3 >= data.len() {
                            continue;
                        }
                        patch_pixels.push([
                            data[offset],
                            data[offset + 1],
                            data[offset + 2],
                            data[offset + 3],
                        ]);
                    }
                }
                let center_x = (cx_clamped as u32).saturating_sub(rect_x0);
                let center_y = (cy_clamped as u32).saturating_sub(rect_y0);
                let center_offset = (center_y * padded_bytes_per_row + center_x * 4) as usize;
                let center_rgb = if center_offset + 2 < data.len() {
                    [
                        data[center_offset] as f32 / 255.0,
                        data[center_offset + 1] as f32 / 255.0,
                        data[center_offset + 2] as f32 / 255.0,
                    ]
                } else {
                    [0.0; 3]
                };
                drop(data);
                callback_buffer.unmap();
                on_result((center_rgb, patch_pixels));
            });
        true
    }

    pub fn sample_composite_pixel(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas_x: f32,
        canvas_y: f32,
    ) -> Option<[f32; 3]> {
        if canvas_x < 0.0
            || canvas_y < 0.0
            || canvas_x >= self.width as f32
            || canvas_y >= self.height as f32
        {
            return None;
        }

        let px = (canvas_x as u32).min(self.width.saturating_sub(1));
        let py = (canvas_y as u32).min(self.height.saturating_sub(1));

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT; // 256
        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pixel Sample Buffer"),
            size: align as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Sample Pixel Encoder"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.composite_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: px, y: py, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(align),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });

        if !wait_for_buffer_map(device, &rx) {
            return None;
        }
        if let Ok(data) = slice.get_mapped_range() {
            let r = data[0] as f32 / 255.0;
            let g = data[1] as f32 / 255.0;
            let b = data[2] as f32 / 255.0;
            drop(data);
            staging_buffer.unmap();
            return Some([r, g, b]);
        }
        None
    }

    pub fn export_png(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<String, String> {
        let pixels = self.read_composite_rgba(device, queue)?;
        crate::storage::png::save_rgba(path.as_ref(), self.width, self.height, &pixels)
    }

    pub(crate) fn read_composite_rgba(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u8>, String> {
        let unpadded_bytes_per_row = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buffer_size = (padded_bytes_per_row * self.height) as u64;

        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("PNG Export Staging Buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("PNG Export Encoder"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.composite_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });

        if !wait_for_buffer_map(device, &rx) {
            return Err("Lecture GPU expirée".to_string());
        }

        let data = slice.get_mapped_range().map_err(|e| format!("{:?}", e))?;
        let mut img_bytes = Vec::with_capacity((self.width * self.height * 4) as usize);
        for row in 0..self.height {
            let start = (row * padded_bytes_per_row) as usize;
            let end = start + unpadded_bytes_per_row as usize;
            img_bytes.extend_from_slice(&data[start..end]);
        }
        drop(data);
        staging_buffer.unmap();

        Ok(img_bytes)
    }

    pub fn save_agd(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let project = self.read_project(device, queue)?;
        crate::storage::agd_file::save_to_path(&project, path)
    }

    pub(crate) fn read_project(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<project::AgdProject, String> {
        let unpadded_bytes_per_row = self.width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buffer_size = (padded_bytes_per_row * self.height) as u64;

        let mut agd_layers = Vec::with_capacity(self.layers.len());

        for layer in &self.layers {
            let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Layer Save Staging Buffer"),
                size: buffer_size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Save Layer Encoder"),
            });

            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &layer.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &staging_buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bytes_per_row),
                        rows_per_image: Some(self.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
                    depth_or_array_layers: 1,
                },
            );

            queue.submit(std::iter::once(encoder.finish()));

            let slice = staging_buffer.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });

            if !wait_for_buffer_map(device, &rx) {
                return Err("Lecture GPU expirée".to_string());
            }

            let data = slice.get_mapped_range().map_err(|e| format!("{:?}", e))?;
            let mut pixels = Vec::with_capacity((self.width * self.height * 4) as usize);
            for row in 0..self.height {
                let start = (row * padded_bytes_per_row) as usize;
                let end = start + unpadded_bytes_per_row as usize;
                pixels.extend_from_slice(&data[start..end]);
            }
            drop(data);
            staging_buffer.unmap();

            agd_layers.push(
                project::AgdLayer {
                    name: layer.name.clone(),
                    visible: layer.visible,
                    opacity: layer.opacity,
                    blend_mode: layer.blend_mode as u32,
                    pixels,
                    mask: layer.mask_cpu.clone(),
                }
                .with_clipping(layer.clipping),
            );
        }

        Ok(project::AgdProject {
            width: self.width,
            height: self.height,
            layers: agd_layers,
        })
    }

    pub fn load_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let project = crate::storage::agd_file::load_from_path(path)?;
        self.apply_project(device, queue, project)
    }

    pub(crate) fn apply_project(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: project::AgdProject,
    ) -> Result<(), String> {
        if project.layers.is_empty() {
            return Err("Projet invalide : aucun calque".to_string());
        }
        let limits = device.limits();
        if project.width > limits.max_texture_dimension_2d
            || project.height > limits.max_texture_dimension_2d
        {
            return Err(format!(
                "Dimensions {} x {} au-delà des limites GPU ({} px)",
                project.width, project.height, limits.max_texture_dimension_2d
            ));
        }
        let row_bytes = u64::from(project.width) * 4;
        let align = u64::from(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let padded = row_bytes.div_ceil(align) * align;
        if padded.saturating_mul(u64::from(project.height)) > limits.max_buffer_size {
            return Err("Projet trop volumineux pour les limites GPU".to_string());
        }

        // Création des nouveaux calques
        let mut new_layers = Vec::with_capacity(project.layers.len());
        for agd_layer in project.layers {
            let blend_mode = BlendMode::from_u32(agd_layer.blend_mode_id());
            let clipping = agd_layer.clipping();
            let opacity = agd_layer.opacity;
            let visible = agd_layer.visible;
            let mut layer = Layer::new(
                device,
                queue,
                project.width,
                project.height,
                agd_layer.name,
                &self.layer_blit_bind_group_layout,
                &self.layer_sampler,
                &self.mask_fallback_view,
                wgpu::Color::TRANSPARENT,
            );

            // Téléverser les pixels RGBA décompressés sur la texture GPU du calque
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &layer.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &agd_layer.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(project.width * 4),
                    rows_per_image: Some(project.height),
                },
                wgpu::Extent3d {
                    width: project.width,
                    height: project.height,
                    depth_or_array_layers: 1,
                },
            );

            layer.set_opacity(queue, opacity);
            layer.set_blend_mode(queue, blend_mode);
            layer.set_clipping(queue, clipping);
            layer.visible = visible;

            if let Some(mask) = agd_layer.mask {
                let layout = self.layer_blit_bind_group_layout.clone();
                let sampler = self.layer_sampler.clone();
                let fallback = self.mask_fallback_view.clone();
                layer.set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, mask)?;
            }

            new_layers.push(layer);
        }

        if project.width != self.width || project.height != self.height {
            self.reallocate_system_textures(device, queue, project.width, project.height);
        }
        self.transform_session = crate::engine::transform::TransformSession::new();
        self.clear_selection(queue);
        self.clear_stroke_texture(queue, device);
        self.layers = new_layers;
        self.mask_edit_layer = None;
        self.reset_document_history();
        self.is_stroke_active = false;
        self.accumulated_dabs.clear();
        self.active_layer = if self.layers.len() > 1 { 1 } else { 0 };
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();

        self.composite(queue, device);
        Ok(())
    }

    /// Télécharge l'intégralité des pixels RGBA8 d'une texture 2D
    pub fn read_texture_pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
    ) -> Option<Vec<u8>> {
        let unpadded_bytes_per_row = self.width.checked_mul(4)?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
        let buffer_size = u64::from(padded_bytes_per_row).checked_mul(u64::from(self.height))?;

        // Une lecture dépassant la limite matérielle provoquerait une erreur
        // de validation GPU (et l'arrêt de l'application) dès que le pot de
        // peinture échantillonne la composition. On échoue proprement.
        if buffer_size > device.limits().max_buffer_size {
            return None;
        }

        let staging_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Read Texture Staging Buffer"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Read Texture Encoder"),
        });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );

        queue.submit(std::iter::once(encoder.finish()));

        let slice = staging_buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });

        if !wait_for_buffer_map(device, &rx) {
            return None;
        }
        if let Ok(data) = slice.get_mapped_range() {
            let pixel_bytes = u64::from(unpadded_bytes_per_row) * u64::from(self.height);
            let mut img_bytes = Vec::with_capacity(usize::try_from(pixel_bytes).unwrap_or(0));
            for row in 0..self.height {
                let start = (row * padded_bytes_per_row) as usize;
                let end = start + unpadded_bytes_per_row as usize;
                img_bytes.extend_from_slice(&data[start..end]);
            }
            drop(data);
            staging_buffer.unmap();
            return Some(img_bytes);
        }
        None
    }
}
