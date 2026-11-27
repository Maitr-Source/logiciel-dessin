use crate::brush::DabInstance;
use crate::icons::Icon;
use crate::layer::{BlendMode, Layer, LayerUniform};
use crate::project;
use std::borrow::Cow;
use std::collections::BTreeSet;
use wgpu::util::DeviceExt;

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
fn read_mask_rect(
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
fn read_rgba_texture(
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
fn write_rgba_texture(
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

#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CanvasUniform {
    pub canvas_size: [f32; 2],
    pub has_selection: u32,
    pub _pad: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[allow(dead_code)]
impl DirtyRect {
    pub fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Calcule la bounding box minimale englobant l'ensemble des dabs avec une marge de 2 pixels,
    /// clampée strictement aux dimensions de la toile [0, canvas_w] x [0, canvas_h].
    /// Retourne None si la tranche est vide, les dimensions de la toile sont 0,
    /// ou si le tracé est entièrement hors toile / dégénéré.
    pub fn from_dabs(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Option<Self> {
        Self::from_dabs_with_margin(dabs, canvas_w, canvas_h, 2.0)
    }

    pub fn from_dabs_exact(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Option<Self> {
        Self::from_dabs_with_margin(dabs, canvas_w, canvas_h, 0.0)
    }

    pub fn from_dabs_with_margin(
        dabs: &[DabInstance],
        canvas_w: u32,
        canvas_h: u32,
        margin: f32,
    ) -> Option<Self> {
        if dabs.is_empty() || canvas_w == 0 || canvas_h == 0 {
            return None;
        }

        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;

        for dab in dabs {
            let r = dab.radius.max(0.01) + margin;
            min_x = min_x.min(dab.position[0] - r);
            min_y = min_y.min(dab.position[1] - r);
            max_x = max_x.max(dab.position[0] + r);
            max_y = max_y.max(dab.position[1] + r);
        }

        if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
            return None;
        }

        // Rejeter les tracés entièrement hors des limites du canvas
        if max_x < 0.0 || max_y < 0.0 || min_x >= canvas_w as f32 || min_y >= canvas_h as f32 {
            return None;
        }

        // Clamper aux limites du canvas [0, canvas_w] x [0, canvas_h]
        let c_min_x = (min_x.floor() as i64).clamp(0, canvas_w as i64) as u32;
        let c_min_y = (min_y.floor() as i64).clamp(0, canvas_h as i64) as u32;
        let c_max_x = (max_x.ceil() as i64).clamp(0, canvas_w as i64) as u32;
        let c_max_y = (max_y.ceil() as i64).clamp(0, canvas_h as i64) as u32;

        let width = c_max_x.saturating_sub(c_min_x);
        let height = c_max_y.saturating_sub(c_min_y);

        if width == 0 || height == 0 {
            return None;
        }

        let eff_x = c_min_x.min(canvas_w.saturating_sub(1));
        let eff_y = c_min_y.min(canvas_h.saturating_sub(1));
        let eff_w = width.min(canvas_w - eff_x);
        let eff_h = height.min(canvas_h - eff_y);

        if eff_w == 0 || eff_h == 0 {
            return None;
        }

        Some(Self {
            x: eff_x,
            y: eff_y,
            width: eff_w,
            height: eff_h,
        })
    }

    pub fn area(&self) -> u64 {
        (self.width as u64) * (self.height as u64)
    }

    pub fn vram_bytes(&self) -> u64 {
        self.area() * 4
    }

    /// Extrait les pixels RGBA8 de la zone de ce rectangle depuis un tampon
    /// canvas complet. Utilisé comme instantané pour l'annulation d'un tracé.
    pub fn extract_subtexture(&self, canvas: &[u8], canvas_w: u32, canvas_h: u32) -> Vec<u8> {
        if canvas_w == 0 || canvas_h == 0 {
            return Vec::new();
        }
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

    /// Restaure un instantané RGBA8 précédemment extrait par
    /// [`Self::extract_subtexture`] dans le tampon canvas.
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

    /// Extrait la région du masque 8 bits (1 octet par pixel) couverte par ce rectangle.
    pub fn extract_mask_subtexture(&self, mask: &[u8], canvas_w: u32, canvas_h: u32) -> Vec<u8> {
        if canvas_w == 0 || canvas_h == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity((self.width * self.height) as usize);
        for row in 0..self.height {
            let cy = (self.y + row).min(canvas_h - 1);
            for col in 0..self.width {
                let cx = (self.x + col).min(canvas_w - 1);
                let idx = (cy * canvas_w + cx) as usize;
                out.push(mask.get(idx).copied().unwrap_or(255));
            }
        }
        out
    }

    /// Restaure un instantané 8 bits extrait par [`Self::extract_mask_subtexture`].
    pub fn restore_mask_subtexture(
        &self,
        mask: &mut [u8],
        canvas_w: u32,
        canvas_h: u32,
        sub: &[u8],
    ) {
        let mut sub_idx = 0;
        for row in 0..self.height {
            let cy = self.y + row;
            if cy >= canvas_h {
                break;
            }
            for col in 0..self.width {
                let cx = self.x + col;
                if cx < canvas_w && sub_idx < sub.len() {
                    let idx = (cy * canvas_w + cx) as usize;
                    if idx < mask.len() {
                        mask[idx] = sub[sub_idx];
                    }
                }
                sub_idx += 1;
            }
        }
    }
}

// Une fusion doit conserver les reglages complets des deux calques dans une
// seule entree d'historique ; le leger surcout de taille evite une allocation
// supplementaire pour chaque action de la pile.
#[allow(clippy::large_enum_variant)]
pub enum UndoAction {
    PaintStroke {
        layer_idx: usize,
        dirty_rect: DirtyRect,
        sub_texture: wgpu::Texture,
    },
    /// Tracé ou effacement dans le masque 8 bits d'un calque, avec restauration
    /// par dirty-rect (texture GPU R8 et octets CPU synchronisés).
    MaskStroke {
        layer_idx: usize,
        dirty_rect: DirtyRect,
        sub_texture: wgpu::Texture,
        sub_cpu: Vec<u8>,
    },
    LayerAdded {
        layer_idx: usize,
    },
    LayerRemoved {
        layer_idx: usize,
        saved_layer: Box<Layer>,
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
        old_mode: BlendMode,
        new_mode: BlendMode,
    },
    LayerClippingChanged {
        layer_idx: usize,
        old_clipping: bool,
        new_clipping: bool,
    },
    LayerVisibilityChanged {
        layer_idx: usize,
        old_visible: bool,
        new_visible: bool,
    },
    LayerRenamed {
        layer_idx: usize,
        old_name: String,
        new_name: String,
    },
    /// Redimensionnement de la toile. Les calques et la selection de la
    /// dimension precedente sont conserves tels quels pour un aller-retour.
    CanvasResized {
        prev_width: u32,
        prev_height: u32,
        prev_layers: Vec<Layer>,
        prev_selection: Vec<u8>,
        prev_has_selection: bool,
    },
    LayerAlphaLockChanged {
        layer_idx: usize,
        old_locked: bool,
        new_locked: bool,
    },
    /// Fusion d'un calque dans celui du dessous, avec restauration des deux
    /// textures et recreation du calque superieur.
    LayersMerged {
        lower_idx: usize,
        upper_idx: usize,
        saved_lower: wgpu::Texture,
        merged_lower: wgpu::Texture,
        saved_upper_texture: wgpu::Texture,
        lower_opacity: f32,
        lower_blend_mode: BlendMode,
        lower_visible: bool,
        lower_clipping: bool,
        lower_alpha_locked: bool,
        lower_mask: Option<Vec<u8>>,
        upper_name: String,
        upper_opacity: f32,
        upper_blend_mode: BlendMode,
        upper_visible: bool,
        upper_clipping: bool,
        upper_alpha_locked: bool,
        upper_mask: Option<Vec<u8>>,
    },
    /// Aplatissement complet en une seule étape : la pile conserve ici est
    /// celle qui etait active avant l'operation.
    LayersFlattened {
        prev_layers: Vec<Layer>,
        prev_active: usize,
        layer_count: usize,
    },
    /// Plusieurs actions annulables en une seule entrée d'historique.
    ///
    /// Invariant d'indices : les actions sont enregistrées dans l'ordre où elles
    /// ont été appliquées. Chaque index se réfère à l'état de la pile au moment
    /// de l'action correspondante. `undo` les applique en ordre inverse,
    /// `redo` en ordre direct. En conséquence :
    /// - les suppressions d'une même rafale doivent être listées du plus haut
    ///   index vers le plus bas (pour que les indices restent valides quand on
    ///   les rejoue en ordre direct) ;
    /// - les réinsertions doivent être listées du plus bas vers le plus haut.
    Batch {
        actions: Vec<UndoAction>,
    },
    /// Changement de la sélection multiple de calques. Les identifiants sont
    /// stables (IDs de `Layer`) et non des indices de pile.
    SelectionChanged {
        prev_ids: Vec<usize>,
        next_ids: Vec<usize>,
    },
    LayerCleared {
        layer_idx: usize,
        saved_texture: wgpu::Texture,
    },
}

impl UndoAction {
    /// Libellé lisible affiché par le panneau d'historique.
    pub fn label(&self) -> String {
        match self {
            Self::PaintStroke { layer_idx, .. } => {
                format!("Tracé - calque {}", layer_idx.saturating_add(1))
            }
            Self::MaskStroke { layer_idx, .. } => {
                format!("Masque - calque {}", layer_idx.saturating_add(1))
            }
            Self::LayerAdded { layer_idx } => {
                format!("Calque ajouté - {}", layer_idx.saturating_add(1))
            }
            Self::LayerRemoved { saved_layer, .. } => {
                format!("Calque supprimé - {}", saved_layer.name)
            }
            Self::LayerOpacityChanged { layer_idx, .. } => {
                format!("Opacité - calque {}", layer_idx.saturating_add(1))
            }
            Self::LayerOrderChanged { from_idx, to_idx } => {
                format!(
                    "Ordre des calques - {} -> {}",
                    from_idx.saturating_add(1),
                    to_idx.saturating_add(1)
                )
            }
            Self::LayerBlendModeChanged {
                old_mode, new_mode, ..
            } => format!(
                "Mode de fusion - {} -> {}",
                old_mode.as_str(),
                new_mode.as_str()
            ),
            Self::LayerClippingChanged { new_clipping, .. } => {
                if *new_clipping {
                    "Écrêtage activé".to_string()
                } else {
                    "Écrêtage désactivé".to_string()
                }
            }
            Self::LayerVisibilityChanged { new_visible, .. } => {
                if *new_visible {
                    "Calque affiché".to_string()
                } else {
                    "Calque masqué".to_string()
                }
            }
            Self::LayerRenamed {
                old_name, new_name, ..
            } => format!("Renommer - {} -> {}", old_name, new_name),
            Self::LayersMerged {
                upper_name,
                lower_idx,
                ..
            } => format!(
                "Fusionner - {} dans {}",
                upper_name,
                lower_idx.saturating_add(1)
            ),
            Self::LayersFlattened { layer_count, .. } => {
                format!("Aplatir - {} calques", layer_count)
            }
            Self::CanvasResized {
                prev_width,
                prev_height,
                ..
            } => format!("Redimensionnement - {}x{}", prev_width, prev_height),
            Self::LayerAlphaLockChanged { new_locked, .. } => {
                if *new_locked {
                    "Verrouillage alpha active".to_string()
                } else {
                    "Verrouillage alpha desactive".to_string()
                }
            }
            Self::LayerCleared { layer_idx, .. } => {
                format!("Calque effacé - {}", layer_idx.saturating_add(1))
            }
            Self::Batch { actions } => match actions.first() {
                Some(first) => format!("{} calques - {}", actions.len(), first.label()),
                None => "Lot d'actions".to_string(),
            },
            Self::SelectionChanged { .. } => "Sélection de calques".to_string(),
        }
    }

    /// Icône existante de l'atlas procédural associée à l'action.
    pub fn icon(&self) -> Icon {
        match self {
            Self::PaintStroke { .. } => Icon::Brush,
            Self::MaskStroke { .. } => Icon::Eraser,
            Self::LayerAdded { .. } => Icon::AddLayer,
            Self::LayerRemoved { .. } => Icon::DeleteLayer,
            Self::LayerOpacityChanged { .. } => Icon::Layer,
            Self::LayerOrderChanged { .. } => Icon::LayerUp,
            Self::LayerBlendModeChanged { .. } => Icon::Layer,
            Self::LayerClippingChanged { .. } => Icon::SelectRect,
            Self::LayerVisibilityChanged { .. } => Icon::Eye,
            Self::LayerRenamed { .. } => Icon::Layer,
            Self::LayersMerged { .. } | Self::LayersFlattened { .. } => Icon::Layer,
            Self::CanvasResized { .. } => Icon::Resize,
            Self::LayerAlphaLockChanged { .. } => Icon::Layer,
            Self::LayerCleared { .. } => Icon::ClearLayer,
            Self::Batch { actions } => actions.first().map_or(Icon::Layer, UndoAction::icon),
            Self::SelectionChanged { .. } => Icon::Layer,
        }
    }
}

/// Entrée affichée dans le panneau d'historique : cliquer dessus amène le
/// document à `state_index` (nombre d'actions conservées dans undo_stack).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub state_index: usize,
    pub label: String,
    pub icon: Icon,
    pub is_redo: bool,
}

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
    pub transform_renderer: crate::transform::TransformRenderer,
    pub transform_session: crate::transform::TransformSession,

    pub needs_composite: bool,
}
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
        let atlas_data = crate::brush::generate_brush_atlas_data();
        let brush_atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Brush Atlas 2D Array Texture"),
            size: wgpu::Extent3d {
                width: crate::brush::BRUSH_ATLAS_WIDTH,
                height: crate::brush::BRUSH_ATLAS_HEIGHT,
                depth_or_array_layers: crate::brush::BRUSH_ATLAS_LAYERS,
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
                bytes_per_row: Some(crate::brush::BRUSH_ATLAS_WIDTH),
                rows_per_image: Some(crate::brush::BRUSH_ATLAS_HEIGHT),
            },
            wgpu::Extent3d {
                width: crate::brush::BRUSH_ATLAS_WIDTH,
                height: crate::brush::BRUSH_ATLAS_HEIGHT,
                depth_or_array_layers: crate::brush::BRUSH_ATLAS_LAYERS,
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
            transform_renderer: crate::transform::TransformRenderer::new(device),
            transform_session: crate::transform::TransformSession::new(),
            needs_composite: true,
        };

        canvas.composite(queue, device);
        canvas
    }

    pub const MAX_UNDO_ACTIONS: usize = 100;
    pub const UNDO_PIXEL_BUDGET: u64 = 512 * 1024 * 1024;

    fn undo_action_bytes(action: &UndoAction, width: u32, height: u32) -> u64 {
        match action {
            UndoAction::PaintStroke { dirty_rect, .. } => {
                u64::from(dirty_rect.width) * u64::from(dirty_rect.height) * 8
            }
            UndoAction::MaskStroke { dirty_rect, .. } => dirty_rect.area() * 2,
            UndoAction::LayerRemoved { .. }
            | UndoAction::LayerCleared { .. }
            | UndoAction::LayersMerged { .. } => u64::from(width) * u64::from(height) * 4,
            UndoAction::LayersFlattened { prev_layers, .. } => {
                (u64::from(width) * u64::from(height) * 4).saturating_mul(prev_layers.len() as u64)
            }
            UndoAction::CanvasResized {
                prev_width,
                prev_height,
                prev_layers,
                ..
            } => (u64::from(*prev_width) * u64::from(*prev_height) * 4)
                .saturating_mul(prev_layers.len() as u64),
            UndoAction::Batch { actions } => actions.iter().fold(0u64, |total, action| {
                total.saturating_add(Self::undo_action_bytes(action, width, height))
            }),
            UndoAction::SelectionChanged { prev_ids, next_ids } => {
                (prev_ids.len().saturating_add(next_ids.len()) as u64)
                    .saturating_mul(std::mem::size_of::<usize>() as u64)
            }
            _ => 256,
        }
    }

    /// Conserve les actions les plus récentes dans la limite 100 / 512 MiB.
    ///
    /// Le trimming précède toujours un push : on garde donc 99 actions pour
    /// que la pile atteigne exactement 100 après insertion, sans jamais purger
    /// tout l'historique lorsqu'elle est pleine.
    fn trim_undo_stack(stack: &mut Vec<UndoAction>, width: u32, height: u32) {
        let limit = Self::MAX_UNDO_ACTIONS.saturating_sub(1);
        let mut used = 0u64;
        let mut keep_from = stack.len();
        for (idx, action) in stack.iter().enumerate().rev() {
            if stack.len() - idx > limit {
                break;
            }
            let bytes = Self::undo_action_bytes(action, width, height);
            if used.saturating_add(bytes) > Self::UNDO_PIXEL_BUDGET {
                break;
            }
            used = used.saturating_add(bytes);
            keep_from = idx;
        }
        if keep_from > 0 {
            stack.drain(..keep_from);
        }
    }

    pub fn push_undo_action(&mut self, action: UndoAction) {
        Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
        self.undo_stack.push(action);
        self.redo_stack.clear();
    }

    /// Pousse un lot d'actions comme une seule entrée d'historique.
    ///
    /// Les actions doivent être fournies dans leur ordre d'application réel ;
    /// voir l'invariant documenté sur [`UndoAction::Batch`]. Un lot vide est
    /// ignoré (aucune entrée d'historique, redo non vidé).
    pub fn push_batch(&mut self, actions: Vec<UndoAction>) {
        if actions.is_empty() {
            return;
        }
        self.push_undo_action(UndoAction::Batch { actions });
    }

    /// Enregistre un changement de sélection de calques.
    ///
    /// `prev_ids` et `next_ids` sont des IDs stables (voir
    /// [`Self::selection_snapshot`]). La sélection courante est alignée sur
    /// `next_ids` avant l'enregistrement. Un changement vide est ignoré.
    pub fn push_layer_selection_change(&mut self, prev_ids: Vec<usize>, next_ids: Vec<usize>) {
        self.restore_layer_selection_ids(&next_ids);
        let applied_ids = self.selection_snapshot();
        if prev_ids == applied_ids {
            return;
        }
        self.push_undo_action(UndoAction::SelectionChanged {
            prev_ids,
            next_ids: applied_ids,
        });
    }

    /// Sélectionne uniquement le calque `layer_idx` et le rend actif.
    /// Un index invalide laisse la sélection inchangée.
    pub fn select_layer_only(&mut self, layer_idx: usize) {
        let Some(layer) = self.layers.get(layer_idx) else {
            return;
        };
        let id = layer.id;
        self.selected_layer_ids.clear();
        self.selected_layer_ids.insert(id);
        self.active_layer = layer_idx;
    }

    /// Ajoute ou retire `layer_idx` de la sélection multiple.
    ///
    /// L'ensemble n'est jamais vide : retirer le dernier calque sélectionné
    /// conserve ce calque. Retirer le calque actif alors que d'autres calques
    /// restent sélectionnés transfère l'activité au premier d'entre eux (dans
    /// l'ordre de la pile). Ajouter un calque le rend actif.
    pub fn toggle_layer_selection(&mut self, layer_idx: usize) {
        let Some(id) = self.layers.get(layer_idx).map(|layer| layer.id) else {
            return;
        };
        if self.selected_layer_ids.contains(&id) {
            if self.selected_layer_ids.len() > 1 {
                self.selected_layer_ids.remove(&id);
                if self.active_layer == layer_idx
                    && let Some(first_idx) = self.selected_layer_indices().first().copied()
                {
                    self.active_layer = first_idx;
                }
            } else {
                // Invariant : au moins un calque reste sélectionné.
                self.active_layer = layer_idx;
            }
        } else {
            self.selected_layer_ids.insert(id);
            self.active_layer = layer_idx;
        }
        self.reconcile_layer_selection();
    }

    pub fn is_layer_selected(&self, layer_idx: usize) -> bool {
        self.layers
            .get(layer_idx)
            .is_some_and(|layer| self.selected_layer_ids.contains(&layer.id))
    }

    /// Indices croissants (ordre de la pile) des calques sélectionnés.
    pub fn selected_layer_indices(&self) -> Vec<usize> {
        self.layers
            .iter()
            .enumerate()
            .filter(|(_, layer)| self.selected_layer_ids.contains(&layer.id))
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Retire les IDs absents de la pile, garantit que le calque actif est
    /// sélectionné, et sélectionne l'actif (ou le calque 0) si l'ensemble est
    /// vide. Clampe aussi `active_layer` dans les bornes de la pile.
    pub fn reconcile_layer_selection(&mut self) {
        if self.layers.is_empty() {
            self.selected_layer_ids.clear();
            self.active_layer = 0;
            return;
        }
        self.active_layer = self.active_layer.min(self.layers.len() - 1);
        let present: BTreeSet<usize> = self.layers.iter().map(|layer| layer.id).collect();
        self.selected_layer_ids.retain(|id| present.contains(id));
        if self.selected_layer_ids.is_empty() {
            self.selected_layer_ids
                .insert(self.layers[self.active_layer].id);
        } else {
            let active_id = self.layers[self.active_layer].id;
            if !self.selected_layer_ids.contains(&active_id) {
                self.selected_layer_ids.insert(active_id);
            }
        }
    }

    /// IDs triés des calques sélectionnés, pour l'historique d'annulation.
    pub fn selection_snapshot(&self) -> Vec<usize> {
        self.selected_layer_ids.iter().copied().collect()
    }

    /// Restaure une sélection à partir d'IDs stables. Le premier ID encore
    /// présent devient le calque actif ; sinon l'actif courant est conservé.
    fn restore_layer_selection_ids(&mut self, ids: &[usize]) {
        self.selected_layer_ids.clear();
        let mut first_present = None;
        for &id in ids {
            if let Some(idx) = self.layers.iter().position(|layer| layer.id == id) {
                self.selected_layer_ids.insert(id);
                if first_present.is_none() {
                    first_present = Some(idx);
                }
            }
        }
        if let Some(idx) = first_present {
            self.active_layer = idx;
        }
        self.reconcile_layer_selection();
    }

    /// Invalide le cache de bind groups de composition et demande un nouveau
    /// composite. À appeler pour toute mutation structurelle (liste, ordre,
    /// textures ou vues liées par les bind groups).
    fn invalidate_composition_cache(&mut self) {
        self.composition_generation = self.composition_generation.wrapping_add(1);
        self.needs_composite = true;
    }

    /// Index de l'état courant : 0 = document initial, N = N actions appliquées.
    pub fn history_current_index(&self) -> usize {
        self.undo_stack.len()
    }

    /// Nombre total d'états accessibles (annulables + rétablissables).
    pub fn history_state_count(&self) -> usize {
        self.undo_stack.len() + self.redo_stack.len()
    }

    /// Liste les `limit` dernières actions dans l'ordre chronologique.
    ///
    /// Les états sont calculés directement depuis les piles : un undo/redo
    /// externe est donc immédiatement reflété, sans état UI mis en cache.
    pub fn history_entries(&self, limit: usize) -> Vec<HistoryEntry> {
        let undo_len = self.undo_stack.len();
        let redo_len = self.redo_stack.len();
        let total = undo_len + redo_len;
        let start = total.saturating_sub(limit);
        (start..total)
            .filter_map(|state_index| {
                if state_index < undo_len {
                    let action = self.undo_stack.get(state_index)?;
                    Some(HistoryEntry {
                        state_index: state_index + 1,
                        label: action.label(),
                        icon: action.icon(),
                        is_redo: false,
                    })
                } else {
                    let offset = state_index - undo_len;
                    let action = self.redo_stack.get(redo_len - offset - 1)?;
                    Some(HistoryEntry {
                        state_index: state_index + 1,
                        label: action.label(),
                        icon: action.icon(),
                        is_redo: true,
                    })
                }
            })
            .collect()
    }

    /// Annule ou rétablit plusieurs actions d'un coup pour atteindre `target`.
    pub fn jump_to_history_state(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: usize,
    ) -> bool {
        let target = target.min(self.history_state_count());
        while self.undo_stack.len() > target {
            if !self.undo(device, queue) {
                return false;
            }
        }
        while self.undo_stack.len() < target {
            if !self.redo(device, queue) {
                return false;
            }
        }
        self.reconcile_layer_selection();
        self.needs_composite = true;
        true
    }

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

    /// Efface un calque en conservant son contenu dans la pile d'annulation.
    pub fn clear_layer_with_undo(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
    ) -> bool {
        let Some(snapshot) = self.snapshot_layer_texture(device, queue, layer_idx) else {
            return false;
        };
        let color = if layer_idx == 0 {
            wgpu::Color::WHITE
        } else {
            wgpu::Color::TRANSPARENT
        };
        self.layers[layer_idx].clear(queue, device, color);
        self.needs_composite = true;
        self.push_undo_action(UndoAction::LayerCleared {
            layer_idx,
            saved_texture: snapshot,
        });
        true
    }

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

    pub fn add_layer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, name: String) -> usize {
        let layer = Layer::new(
            device,
            queue,
            self.width,
            self.height,
            name,
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );
        self.layers.push(layer);
        let new_idx = self.layers.len() - 1;
        self.active_layer = new_idx;
        self.select_layer_only(new_idx);
        self.invalidate_composition_cache();
        new_idx
    }

    /// Verrouille ou déverrouille l'alpha d'un calque, avec action d'annulation.
    pub fn set_layer_alpha_lock(&mut self, layer_idx: usize, locked: bool) -> bool {
        let Some(layer) = self.layers.get_mut(layer_idx) else {
            return false;
        };
        if layer.alpha_locked == locked {
            return false;
        }
        layer.alpha_locked = locked;
        Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
        self.undo_stack.push(UndoAction::LayerAlphaLockChanged {
            layer_idx,
            old_locked: !locked,
            new_locked: locked,
        });
        true
    }

    /// Change l'écrêtage d'un calque et marque le composite à recalculer.
    /// L'action d'annulation est poussée séparément par l'appelant (UI).
    pub fn set_layer_clipping(
        &mut self,
        queue: &wgpu::Queue,
        layer_idx: usize,
        clipping: bool,
    ) -> bool {
        if let Some(layer) = self.layers.get_mut(layer_idx) {
            layer.set_clipping(queue, clipping);
            self.invalidate_composition_cache();
            true
        } else {
            false
        }
    }

    /// Crée (si nécessaire) un masque blanc neutre sur le calque visé.
    pub fn ensure_layer_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
    ) -> bool {
        if layer_idx >= self.layers.len() {
            return false;
        }
        let layout = self.layer_blit_bind_group_layout.clone();
        let sampler = self.layer_sampler.clone();
        let fallback = self.mask_fallback_view.clone();
        self.layers[layer_idx].ensure_mask(device, queue, &layout, &sampler, &fallback);
        self.invalidate_composition_cache();
        true
    }

    /// Remplace intégralement le masque 8 bits d'un calque.
    pub fn set_layer_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        mask: Vec<u8>,
    ) -> Result<(), String> {
        if layer_idx >= self.layers.len() {
            return Err("Index de calque invalide".to_string());
        }
        let layout = self.layer_blit_bind_group_layout.clone();
        let sampler = self.layer_sampler.clone();
        let fallback = self.mask_fallback_view.clone();
        self.layers[layer_idx]
            .set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, mask)?;
        self.invalidate_composition_cache();
        Ok(())
    }

    /// Octets CPU du masque d'un calque, s'il existe.
    pub fn layer_mask(&self, layer_idx: usize) -> Option<&[u8]> {
        self.layers.get(layer_idx)?.mask_cpu.as_deref()
    }

    pub fn mask_edit_target(&self) -> Option<usize> {
        self.mask_edit_layer
    }

    pub fn is_mask_editing(&self) -> bool {
        self.mask_edit_layer.is_some()
    }

    /// Active ou désactive l'édition du masque du calque visé.
    pub fn set_mask_editing(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        enabled: bool,
    ) -> bool {
        if !enabled {
            self.mask_edit_layer = None;
            self.clear_stroke_texture(queue, device);
            self.is_stroke_active = false;
            self.accumulated_dabs.clear();
            return true;
        }
        if !self.ensure_layer_mask(device, queue, layer_idx) {
            return false;
        }
        self.clear_stroke_texture(queue, device);
        self.is_stroke_active = false;
        self.accumulated_dabs.clear();
        self.mask_edit_layer = Some(layer_idx);
        true
    }

    pub fn duplicate_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
    ) -> Option<usize> {
        if index >= self.layers.len() {
            return None;
        }

        let src = &self.layers[index];
        let new_name = format!("{} (copie)", src.name);
        let opacity = src.opacity;
        let blend_mode = src.blend_mode;
        let visible = src.visible;
        let clipping = src.clipping;
        let alpha_locked = src.alpha_locked;
        let mask = src.mask_cpu.clone();

        let mut new_layer = Layer::new(
            device,
            queue,
            self.width,
            self.height,
            new_name,
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );

        new_layer.visible = visible;
        new_layer.set_opacity(queue, opacity);
        new_layer.set_blend_mode(queue, blend_mode);
        new_layer.set_clipping(queue, clipping);
        new_layer.alpha_locked = alpha_locked;
        if let Some(mask) = mask {
            let layout = self.layer_blit_bind_group_layout.clone();
            let sampler = self.layer_sampler.clone();
            let fallback = self.mask_fallback_view.clone();
            new_layer
                .set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, mask)
                .map_err(|_| ())
                .ok();
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Duplicate Layer Copy Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[index].texture,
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
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let insert_idx = index + 1;
        self.layers.insert(insert_idx, new_layer);
        self.active_layer = insert_idx;
        self.select_layer_only(insert_idx);
        self.invalidate_composition_cache();
        Some(insert_idx)
    }

    /// Recree un calque superieur a partir des donnees conservees dans l'undo
    /// d'une fusion, en restaurant sa texture et tous ses reglages.
    fn rebuild_layer_from_merge_data(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        name: &str,
        opacity: f32,
        blend_mode: BlendMode,
        visible: bool,
        clipping: bool,
        alpha_locked: bool,
        mask: &Option<Vec<u8>>,
        texture: &wgpu::Texture,
    ) -> Option<Layer> {
        let mut layer = Layer::new(
            device,
            queue,
            self.width,
            self.height,
            name.to_string(),
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );
        layer.visible = visible;
        layer.set_opacity(queue, opacity);
        layer.set_blend_mode(queue, blend_mode);
        layer.set_clipping(queue, clipping);
        layer.alpha_locked = alpha_locked;
        if let Some(mask) = mask {
            let layout = self.layer_blit_bind_group_layout.clone();
            let sampler = self.layer_sampler.clone();
            let fallback = self.mask_fallback_view.clone();
            layer
                .set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, mask.clone())
                .map_err(|_| ())
                .ok()?;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Merge Undo Restore Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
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
        Some(layer)
    }

    /// Applique un jeu complet de reglages a un calque, masque compris.
    fn apply_layer_appearance(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        opacity: f32,
        blend_mode: BlendMode,
        visible: bool,
        clipping: bool,
        alpha_locked: bool,
        mask: Option<&Vec<u8>>,
    ) -> bool {
        let Some(layer) = self.layers.get_mut(layer_idx) else {
            return false;
        };
        layer.visible = visible;
        layer.set_opacity(queue, opacity);
        layer.set_blend_mode(queue, blend_mode);
        layer.set_clipping(queue, clipping);
        layer.alpha_locked = alpha_locked;
        if let Some(mask) = mask {
            let layout = self.layer_blit_bind_group_layout.clone();
            let sampler = self.layer_sampler.clone();
            let fallback = self.mask_fallback_view.clone();
            if layer
                .set_mask_from_cpu(device, queue, &layout, &sampler, &fallback, mask.clone())
                .is_err()
            {
                return false;
            }
        } else {
            layer.clear_mask(
                device,
                queue,
                &self.layer_blit_bind_group_layout,
                &self.layer_sampler,
                &self.mask_fallback_view,
            );
        }
        self.invalidate_composition_cache();
        true
    }

    /// Compose deux calques sur un fond transparent avec le shader utilise par
    /// l'affichage. Le resultat est identique a la somme des deux passes de
    /// `composite()` pour ces calques, sans melange CPU prémultiplie/droit.
    fn composite_pair_on_transparent(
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

    /// Fuse le calque `index` dans le calque immediatement inferieur.
    /// Le resultat visuel est identique a l'affichage avant fusion ; les
    /// reglages effectifs sont cuits dans le calque inferieur puis normalises.
    pub fn merge_layer_down(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
    ) -> bool {
        if index == 0 || index >= self.layers.len() {
            return false;
        }
        let lower_idx = index - 1;
        let width = self.width;
        let height = self.height;
        let Some(saved_lower) = self.snapshot_layer_texture(device, queue, lower_idx) else {
            return false;
        };
        let Some(saved_upper_texture) = self.snapshot_layer_texture(device, queue, index) else {
            return false;
        };

        let lower = &self.layers[lower_idx];
        let lower_opacity = lower.opacity;
        let lower_blend_mode = lower.blend_mode;
        let lower_visible = lower.visible;
        let lower_clipping = lower.clipping;
        let lower_alpha_locked = lower.alpha_locked;
        let lower_mask = lower.mask_cpu.clone();
        let upper = &self.layers[index];
        let upper_blend_mode = upper.blend_mode;
        let upper_opacity = upper.opacity;
        let upper_clipping = upper.clipping;
        let upper_alpha_locked = upper.alpha_locked;
        let upper_name = upper.name.clone();
        let upper_visible = upper.visible;
        let upper_mask = upper.mask_cpu.clone();

        let Some((merged_texture, merged_visible)) =
            self.composite_pair_on_transparent(device, queue, lower_idx, index)
        else {
            return false;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Merge Result Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &merged_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &self.layers[lower_idx].texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        if !self.apply_layer_appearance(
            device,
            queue,
            lower_idx,
            1.0,
            BlendMode::Normal,
            merged_visible,
            false,
            lower_alpha_locked,
            None,
        ) {
            return false;
        }
        let Some(merged_lower) = self.snapshot_layer_texture(device, queue, lower_idx) else {
            return false;
        };
        self.layers.remove(index);
        self.active_layer = lower_idx;
        if self.mask_edit_layer == Some(index) {
            self.mask_edit_layer = Some(lower_idx);
        }
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();
        Self::trim_undo_stack(&mut self.undo_stack, width, height);
        self.undo_stack.push(UndoAction::LayersMerged {
            lower_idx,
            upper_idx: index,
            saved_lower,
            merged_lower,
            saved_upper_texture,
            lower_opacity,
            lower_blend_mode,
            lower_visible,
            lower_clipping,
            lower_alpha_locked,
            lower_mask,
            upper_name,
            upper_opacity,
            upper_blend_mode,
            upper_visible,
            upper_clipping,
            upper_alpha_locked,
            upper_mask,
        });
        true
    }

    /// Aplatit la pile en un seul calque, en une seule entree d'historique.
    pub fn flatten_layers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.layers.len() <= 1 {
            return false;
        }
        self.commit_stroke(queue, device);
        if self.needs_composite {
            self.composite(queue, device);
        }
        let name = self.layers[0].name.clone();
        let merged = Layer::new(
            device,
            queue,
            self.width,
            self.height,
            name,
            &self.layer_blit_bind_group_layout,
            &self.layer_sampler,
            &self.mask_fallback_view,
            wgpu::Color::TRANSPARENT,
        );
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Flatten Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.composite_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &merged.texture,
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

        let layer_count = self.layers.len();
        let prev_layers = std::mem::replace(&mut self.layers, vec![merged]);
        let prev_active = self.active_layer;
        self.active_layer = 0;
        self.mask_edit_layer = None;
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();
        Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
        self.undo_stack.push(UndoAction::LayersFlattened {
            prev_layers,
            prev_active,
            layer_count,
        });
        true
    }

    pub fn move_layer_up(&mut self, index: usize) -> bool {
        // Le calque d'arrière-plan (index 0) ne peut pas être déplacé, ni le calque tout en haut
        if index == 0 || index >= self.layers.len().saturating_sub(1) {
            return false;
        }

        self.layers.swap(index, index + 1);
        if self.active_layer == index {
            self.active_layer = index + 1;
        } else if self.active_layer == index + 1 {
            self.active_layer = index;
        }
        if self.mask_edit_layer == Some(index) {
            self.mask_edit_layer = Some(index + 1);
        } else if self.mask_edit_layer == Some(index + 1) {
            self.mask_edit_layer = Some(index);
        }
        self.invalidate_composition_cache();
        true
    }

    pub fn move_layer_down(&mut self, index: usize) -> bool {
        // Le calque 0 ne peut pas être déplacé, et un calque ne peut pas être descendu à ou sous l'index 0
        if index <= 1 || index >= self.layers.len() {
            return false;
        }

        self.layers.swap(index, index - 1);
        if self.active_layer == index {
            self.active_layer = index - 1;
        } else if self.active_layer == index - 1 {
            self.active_layer = index;
        }
        if self.mask_edit_layer == Some(index) {
            self.mask_edit_layer = Some(index - 1);
        } else if self.mask_edit_layer == Some(index - 1) {
            self.mask_edit_layer = Some(index);
        }
        self.invalidate_composition_cache();
        true
    }

    pub fn delete_layer_saved(&mut self, index: usize) -> Option<Box<Layer>> {
        // Le calque 0 (arrière-plan) est strictement protégé contre la suppression
        if index == 0 || index >= self.layers.len() || self.layers.len() <= 1 {
            return None;
        }

        let active_id = self.layers.get(self.active_layer).map(|layer| layer.id);
        let layer = self.layers.remove(index);
        if let Some(active_id) = active_id
            && let Some(pos) = self.layers.iter().position(|layer| layer.id == active_id)
        {
            self.active_layer = pos;
        } else if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len().saturating_sub(1);
        }
        self.mask_edit_layer = match self.mask_edit_layer {
            Some(idx) if idx == index => None,
            Some(idx) if idx > index => Some(idx - 1),
            other => other,
        };
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();
        Some(Box::new(layer))
    }

    pub fn delete_layer(&mut self, index: usize) -> bool {
        self.delete_layer_saved(index).is_some()
    }

    #[allow(dead_code)]
    pub fn remove_layer(&mut self, index: usize) {
        let _ = self.delete_layer(index);
    }

    /// Valide et clampe les dabs avant envoi GPU : rejette les valeurs non finies,
    /// clampe les positions et rayons aux limites du canvas, borne le rayon.
    fn sanitize_dabs(dabs: &[DabInstance], canvas_w: u32, canvas_h: u32) -> Vec<DabInstance> {
        let cw = canvas_w as f32;
        let ch = canvas_h as f32;
        let mut out = Vec::with_capacity(dabs.len());
        for d in dabs {
            if !d.position[0].is_finite()
                || !d.position[1].is_finite()
                || !d.radius.is_finite()
                || !d.hardness.is_finite()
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
            copy.tilt[0] = copy.tilt[0].clamp(-1.0, 1.0);
            copy.tilt[1] = copy.tilt[1].clamp(-1.0, 1.0);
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
        let dabs = Self::sanitize_dabs(dabs, self.width, self.height);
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

    fn new_mask_snapshot_texture(device: &wgpu::Device, dirty: DirtyRect) -> wgpu::Texture {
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

    fn mask_rect_from_cpu(&self, layer_idx: usize, dirty: DirtyRect) -> Vec<u8> {
        self.layers
            .get(layer_idx)
            .and_then(|l| l.mask_cpu.as_deref())
            .map(|mask| dirty.extract_mask_subtexture(mask, self.width, self.height))
            .unwrap_or_else(|| vec![255u8; (dirty.width * dirty.height) as usize])
    }

    fn sync_mask_rect_from_gpu(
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

    /// Construit un bind group de composition pour un calque donné, lié à une
    /// texture source precise (composite_view ou ping_pong_view).
    fn make_composite_bind_group(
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
                let tf_uniform = crate::transform::TransformUniform {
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

    #[allow(dead_code)]
    pub fn save_undo_state(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue) {
        // Remplacé par l'enregistrement automatique dirty-rect dans commit_stroke
    }

    fn snapshot_layer_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
    ) -> Option<wgpu::Texture> {
        let layer = self.layers.get(layer_idx)?;
        let snapshot = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Layer Undo Snapshot"),
            size: wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Layer Snapshot Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &snapshot,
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
        Some(snapshot)
    }

    fn restore_layer_texture(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        source: &wgpu::Texture,
    ) -> bool {
        let Some(layer) = self.layers.get(layer_idx) else {
            return false;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Layer Restore Encoder"),
        });
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: source,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: &layer.texture,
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
        true
    }

    /// Echange l'etat courant et l'etat conserve par une action de
    /// redimensionnement. Le meme code sert pour undo et redo.
    #[allow(clippy::too_many_arguments)]
    fn swap_canvas_resize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        prev_width: &mut u32,
        prev_height: &mut u32,
        prev_layers: &mut Vec<Layer>,
        prev_selection: &mut Vec<u8>,
        prev_has_selection: &mut bool,
    ) {
        std::mem::swap(prev_width, &mut self.width);
        std::mem::swap(prev_height, &mut self.height);
        std::mem::swap(prev_layers, &mut self.layers);
        std::mem::swap(prev_selection, &mut self.selection_cpu_mask);
        std::mem::swap(prev_has_selection, &mut self.has_selection);

        let restored_selection = std::mem::take(&mut self.selection_cpu_mask);
        let restored_has_selection = self.has_selection;
        self.reallocate_system_textures(device, queue, self.width, self.height);
        self.selection_cpu_mask = restored_selection;
        self.has_selection = restored_has_selection;
        self.reconcile_layer_selection();
        self.upload_selection_mask(queue);
        self.composite(queue, device);
        self.needs_composite = false;
    }

    pub fn undo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let action = match self.undo_stack.pop() {
            Some(a) => a,
            None => return false,
        };

        let result = match action {
            UndoAction::SelectionChanged { prev_ids, next_ids } => {
                let current_ids = self.selection_snapshot();
                self.restore_layer_selection_ids(&prev_ids);
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::SelectionChanged {
                    prev_ids: next_ids,
                    next_ids: current_ids,
                });
                true
            }
            UndoAction::Batch { actions } => {
                if actions.is_empty() {
                    false
                } else {
                    // Les actions sont empilées dans leur ordre d'application :
                    // chaque appel à `undo` dépile donc la dernière appliquée.
                    let count = actions.len();
                    self.undo_stack.extend(actions);
                    let mut redo_actions = Vec::with_capacity(count);
                    let mut all_ok = true;
                    for _ in 0..count {
                        if !self.undo(device, queue) {
                            all_ok = false;
                            break;
                        }
                        if let Some(redo) = self.redo_stack.pop() {
                            redo_actions.push(redo);
                        }
                    }
                    if all_ok {
                        // Les contreparties ont été collectées de la dernière
                        // action vers la première : le redo du lot doit les
                        // rejouer en ordre direct.
                        redo_actions.reverse();
                        Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                        self.redo_stack.push(UndoAction::Batch {
                            actions: redo_actions,
                        });
                        true
                    } else {
                        // Échec partiel : remettre les contreparties déjà
                        // produites dans la pile redo, sans les regrouper.
                        for action in redo_actions {
                            Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                            self.redo_stack.push(action);
                        }
                        false
                    }
                }
            }
            UndoAction::CanvasResized {
                mut prev_width,
                mut prev_height,
                mut prev_layers,
                mut prev_selection,
                mut prev_has_selection,
            } => {
                self.swap_canvas_resize(
                    device,
                    queue,
                    &mut prev_width,
                    &mut prev_height,
                    &mut prev_layers,
                    &mut prev_selection,
                    &mut prev_has_selection,
                );
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::CanvasResized {
                    prev_width,
                    prev_height,
                    prev_layers,
                    prev_selection,
                    prev_has_selection,
                });
                true
            }
            UndoAction::LayerAlphaLockChanged {
                layer_idx,
                old_locked,
                new_locked,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.alpha_locked = old_locked;
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerAlphaLockChanged {
                        layer_idx,
                        old_locked,
                        new_locked,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::PaintStroke {
                layer_idx,
                dirty_rect,
                sub_texture,
            } => {
                if layer_idx >= self.layers.len() {
                    return false;
                }

                let redo_sub = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Redo Sub-Texture"),
                    size: wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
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
                    label: Some("Undo PaintStroke Encoder"),
                });

                // 1. Sauvegarder l'état actuel sur redo_sub pour permettre Redo
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.layers[layer_idx].texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &redo_sub,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );

                // 2. Restaurer la sous-texture d'origine sur layer.texture
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &sub_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.layers[layer_idx].texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );

                queue.submit(std::iter::once(encoder.finish()));

                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::PaintStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: redo_sub,
                });
                true
            }
            UndoAction::MaskStroke {
                layer_idx,
                dirty_rect,
                sub_texture,
                sub_cpu,
            } => {
                let mask_texture = match self
                    .layers
                    .get(layer_idx)
                    .and_then(|l| l.mask_texture.clone())
                {
                    Some(texture) => texture,
                    None => return false,
                };
                let redo_cpu = read_mask_rect(device, queue, &mask_texture, dirty_rect)
                    .unwrap_or_else(|| self.mask_rect_from_cpu(layer_idx, dirty_rect));
                let redo_sub = Self::new_mask_snapshot_texture(device, dirty_rect);
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Undo MaskStroke Encoder"),
                });
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &mask_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &redo_sub,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &sub_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &mask_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );
                queue.submit(std::iter::once(encoder.finish()));
                if let Some(mask) = self
                    .layers
                    .get_mut(layer_idx)
                    .and_then(|l| l.mask_cpu.as_mut())
                {
                    dirty_rect.restore_mask_subtexture(mask, self.width, self.height, &sub_cpu);
                }
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::MaskStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: redo_sub,
                    sub_cpu: redo_cpu,
                });
                true
            }
            UndoAction::LayerAdded { layer_idx } => {
                if layer_idx < self.layers.len() && self.layers.len() > 1 {
                    let active_id = self.layers.get(self.active_layer).map(|layer| layer.id);
                    let removed = self.layers.remove(layer_idx);
                    if let Some(active_id) = active_id
                        && let Some(pos) =
                            self.layers.iter().position(|layer| layer.id == active_id)
                    {
                        self.active_layer = pos;
                    } else if self.active_layer >= self.layers.len() {
                        self.active_layer = self.layers.len().saturating_sub(1);
                    }
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerRemoved {
                        layer_idx,
                        saved_layer: Box::new(removed),
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerRemoved {
                layer_idx,
                saved_layer,
            } => {
                let insert_idx = layer_idx.min(self.layers.len());
                self.layers.insert(insert_idx, *saved_layer);
                self.active_layer = insert_idx;
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::LayerAdded {
                    layer_idx: insert_idx,
                });
                true
            }
            UndoAction::LayerOpacityChanged {
                layer_idx,
                old_opacity,
                new_opacity,
            } => {
                if layer_idx < self.layers.len() {
                    self.layers[layer_idx].set_opacity(queue, old_opacity);
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerOpacityChanged {
                        layer_idx,
                        old_opacity,
                        new_opacity,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerOrderChanged { from_idx, to_idx } => {
                if from_idx < self.layers.len() && to_idx < self.layers.len() {
                    self.layers.swap(from_idx, to_idx);
                    if self.active_layer == from_idx {
                        self.active_layer = to_idx;
                    } else if self.active_layer == to_idx {
                        self.active_layer = from_idx;
                    }
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack
                        .push(UndoAction::LayerOrderChanged { from_idx, to_idx });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerBlendModeChanged {
                layer_idx,
                old_mode,
                new_mode,
            } => {
                if layer_idx < self.layers.len() {
                    self.layers[layer_idx].set_blend_mode(queue, old_mode);
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerBlendModeChanged {
                        layer_idx,
                        old_mode,
                        new_mode,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerClippingChanged {
                layer_idx,
                old_clipping,
                new_clipping,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.set_clipping(queue, old_clipping);
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerClippingChanged {
                        layer_idx,
                        old_clipping,
                        new_clipping,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerVisibilityChanged {
                layer_idx,
                old_visible,
                new_visible,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.visible = old_visible;
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerVisibilityChanged {
                        layer_idx,
                        old_visible,
                        new_visible,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerRenamed {
                layer_idx,
                old_name,
                new_name,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.name = old_name.clone();
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerRenamed {
                        layer_idx,
                        old_name: old_name.clone(),
                        new_name: new_name.clone(),
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayersMerged {
                lower_idx,
                upper_idx,
                saved_lower,
                merged_lower,
                saved_upper_texture,
                lower_opacity,
                lower_blend_mode,
                lower_visible,
                lower_clipping,
                lower_alpha_locked,
                lower_mask,
                upper_name,
                upper_opacity,
                upper_blend_mode,
                upper_visible,
                upper_clipping,
                upper_alpha_locked,
                upper_mask,
            } => {
                if lower_idx >= self.layers.len() || upper_idx > self.layers.len() {
                    return false;
                }
                if !self.restore_layer_texture(device, queue, lower_idx, &saved_lower) {
                    return false;
                }
                if !self.apply_layer_appearance(
                    device,
                    queue,
                    lower_idx,
                    lower_opacity,
                    lower_blend_mode,
                    lower_visible,
                    lower_clipping,
                    lower_alpha_locked,
                    lower_mask.as_ref(),
                ) {
                    return false;
                }
                let Some(restored_upper) = self.rebuild_layer_from_merge_data(
                    device,
                    queue,
                    &upper_name,
                    upper_opacity,
                    upper_blend_mode,
                    upper_visible,
                    upper_clipping,
                    upper_alpha_locked,
                    &upper_mask,
                    &saved_upper_texture,
                ) else {
                    return false;
                };
                self.layers.insert(upper_idx, restored_upper);
                self.active_layer = upper_idx;
                self.needs_composite = true;
                let Some(redo_saved_lower) = self.snapshot_layer_texture(device, queue, lower_idx)
                else {
                    return false;
                };
                let Some(redo_upper_texture) =
                    self.snapshot_layer_texture(device, queue, upper_idx)
                else {
                    return false;
                };
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::LayersMerged {
                    lower_idx,
                    upper_idx,
                    saved_lower: redo_saved_lower,
                    merged_lower,
                    saved_upper_texture: redo_upper_texture,
                    lower_opacity,
                    lower_blend_mode,
                    lower_visible,
                    lower_clipping,
                    lower_alpha_locked,
                    lower_mask: lower_mask.clone(),
                    upper_name: upper_name.clone(),
                    upper_opacity,
                    upper_blend_mode,
                    upper_visible,
                    upper_clipping,
                    upper_alpha_locked,
                    upper_mask: upper_mask.clone(),
                });
                true
            }
            UndoAction::LayersFlattened {
                mut prev_layers,
                mut prev_active,
                layer_count,
            } => {
                std::mem::swap(&mut prev_layers, &mut self.layers);
                std::mem::swap(&mut prev_active, &mut self.active_layer);
                self.mask_edit_layer = None;
                self.needs_composite = true;
                Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                self.redo_stack.push(UndoAction::LayersFlattened {
                    prev_layers,
                    prev_active,
                    layer_count,
                });
                true
            }
            UndoAction::LayerCleared {
                layer_idx,
                saved_texture,
            } => {
                let redo_snapshot = self.snapshot_layer_texture(device, queue, layer_idx);
                let restored = self.restore_layer_texture(device, queue, layer_idx, &saved_texture);
                if restored && let Some(snapshot) = redo_snapshot {
                    Self::trim_undo_stack(&mut self.redo_stack, self.width, self.height);
                    self.redo_stack.push(UndoAction::LayerCleared {
                        layer_idx,
                        saved_texture: snapshot,
                    });
                }
                restored
            }
        };

        if result {
            self.reconcile_layer_selection();
            self.invalidate_composition_cache();
            self.composite(queue, device);
        }
        result
    }

    pub fn redo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let action = match self.redo_stack.pop() {
            Some(a) => a,
            None => return false,
        };

        let result = match action {
            UndoAction::SelectionChanged { next_ids, .. } => {
                let current_ids = self.selection_snapshot();
                self.restore_layer_selection_ids(&next_ids);
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::SelectionChanged {
                    prev_ids: current_ids,
                    next_ids,
                });
                true
            }
            UndoAction::Batch { actions } => {
                if actions.is_empty() {
                    false
                } else {
                    // `redo` dépile : empiler en ordre inverse restitue l'ordre
                    // d'application d'origine (première action d'abord).
                    let count = actions.len();
                    self.redo_stack.extend(actions.into_iter().rev());
                    let mut undo_actions = Vec::with_capacity(count);
                    let mut all_ok = true;
                    for _ in 0..count {
                        if !self.redo(device, queue) {
                            all_ok = false;
                            break;
                        }
                        if let Some(undo) = self.undo_stack.pop() {
                            undo_actions.push(undo);
                        }
                    }
                    if all_ok {
                        // Contreparties dans l'ordre d'application : le lot
                        // undo les rejouera en ordre inverse.
                        Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                        self.undo_stack.push(UndoAction::Batch {
                            actions: undo_actions,
                        });
                        true
                    } else {
                        for action in undo_actions {
                            Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                            self.undo_stack.push(action);
                        }
                        false
                    }
                }
            }
            UndoAction::CanvasResized {
                mut prev_width,
                mut prev_height,
                mut prev_layers,
                mut prev_selection,
                mut prev_has_selection,
            } => {
                self.swap_canvas_resize(
                    device,
                    queue,
                    &mut prev_width,
                    &mut prev_height,
                    &mut prev_layers,
                    &mut prev_selection,
                    &mut prev_has_selection,
                );
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::CanvasResized {
                    prev_width,
                    prev_height,
                    prev_layers,
                    prev_selection,
                    prev_has_selection,
                });
                true
            }
            UndoAction::LayerAlphaLockChanged {
                layer_idx,
                old_locked,
                new_locked,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.alpha_locked = new_locked;
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerAlphaLockChanged {
                        layer_idx,
                        old_locked,
                        new_locked,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::PaintStroke {
                layer_idx,
                dirty_rect,
                sub_texture,
            } => {
                if layer_idx >= self.layers.len() {
                    return false;
                }

                let undo_sub = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("Undo Sub-Texture from Redo"),
                    size: wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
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
                    label: Some("Redo PaintStroke Encoder"),
                });

                // 1. Sauvegarder l'état actuel sur undo_sub pour permettre Undo
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.layers[layer_idx].texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &undo_sub,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );

                // 2. Restaurer la sous-texture sur layer.texture
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &sub_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.layers[layer_idx].texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );

                queue.submit(std::iter::once(encoder.finish()));

                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::PaintStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: undo_sub,
                });
                true
            }
            UndoAction::MaskStroke {
                layer_idx,
                dirty_rect,
                sub_texture,
                sub_cpu,
            } => {
                let mask_texture = match self
                    .layers
                    .get(layer_idx)
                    .and_then(|l| l.mask_texture.clone())
                {
                    Some(texture) => texture,
                    None => return false,
                };
                let undo_cpu = read_mask_rect(device, queue, &mask_texture, dirty_rect)
                    .unwrap_or_else(|| self.mask_rect_from_cpu(layer_idx, dirty_rect));
                let undo_sub = Self::new_mask_snapshot_texture(device, dirty_rect);
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Redo MaskStroke Encoder"),
                });
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &mask_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &undo_sub,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &sub_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &mask_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: dirty_rect.x,
                            y: dirty_rect.y,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width: dirty_rect.width,
                        height: dirty_rect.height,
                        depth_or_array_layers: 1,
                    },
                );
                queue.submit(std::iter::once(encoder.finish()));
                if let Some(mask) = self
                    .layers
                    .get_mut(layer_idx)
                    .and_then(|l| l.mask_cpu.as_mut())
                {
                    dirty_rect.restore_mask_subtexture(mask, self.width, self.height, &sub_cpu);
                }
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::MaskStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: undo_sub,
                    sub_cpu: undo_cpu,
                });
                true
            }
            UndoAction::LayerAdded { layer_idx } => {
                if layer_idx < self.layers.len() && self.layers.len() > 1 {
                    let active_id = self.layers.get(self.active_layer).map(|layer| layer.id);
                    let removed = self.layers.remove(layer_idx);
                    if let Some(active_id) = active_id
                        && let Some(pos) =
                            self.layers.iter().position(|layer| layer.id == active_id)
                    {
                        self.active_layer = pos;
                    } else if self.active_layer >= self.layers.len() {
                        self.active_layer = self.layers.len().saturating_sub(1);
                    }
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerRemoved {
                        layer_idx,
                        saved_layer: Box::new(removed),
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerRemoved {
                layer_idx,
                saved_layer,
            } => {
                let insert_idx = layer_idx.min(self.layers.len());
                self.layers.insert(insert_idx, *saved_layer);
                self.active_layer = insert_idx;
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::LayerAdded {
                    layer_idx: insert_idx,
                });
                true
            }
            UndoAction::LayerOpacityChanged {
                layer_idx,
                old_opacity,
                new_opacity,
            } => {
                if layer_idx < self.layers.len() {
                    self.layers[layer_idx].set_opacity(queue, new_opacity);
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerOpacityChanged {
                        layer_idx,
                        old_opacity,
                        new_opacity,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerOrderChanged { from_idx, to_idx } => {
                if from_idx < self.layers.len() && to_idx < self.layers.len() {
                    self.layers.swap(from_idx, to_idx);
                    if self.active_layer == from_idx {
                        self.active_layer = to_idx;
                    } else if self.active_layer == to_idx {
                        self.active_layer = from_idx;
                    }
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack
                        .push(UndoAction::LayerOrderChanged { from_idx, to_idx });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerBlendModeChanged {
                layer_idx,
                old_mode,
                new_mode,
            } => {
                if layer_idx < self.layers.len() {
                    self.layers[layer_idx].set_blend_mode(queue, new_mode);
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerBlendModeChanged {
                        layer_idx,
                        old_mode,
                        new_mode,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerClippingChanged {
                layer_idx,
                old_clipping,
                new_clipping,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.set_clipping(queue, new_clipping);
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerClippingChanged {
                        layer_idx,
                        old_clipping,
                        new_clipping,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerVisibilityChanged {
                layer_idx,
                old_visible,
                new_visible,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.visible = new_visible;
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerVisibilityChanged {
                        layer_idx,
                        old_visible,
                        new_visible,
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayerRenamed {
                layer_idx,
                old_name,
                new_name,
            } => {
                if let Some(layer) = self.layers.get_mut(layer_idx) {
                    layer.name = new_name.clone();
                    Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                    self.undo_stack.push(UndoAction::LayerRenamed {
                        layer_idx,
                        old_name: old_name.clone(),
                        new_name: new_name.clone(),
                    });
                    true
                } else {
                    false
                }
            }
            UndoAction::LayersMerged {
                lower_idx,
                upper_idx,
                saved_lower: _,
                merged_lower,
                saved_upper_texture: _,
                lower_opacity,
                lower_blend_mode,
                lower_visible,
                lower_clipping,
                lower_alpha_locked,
                lower_mask,
                upper_name,
                upper_opacity,
                upper_blend_mode,
                upper_visible,
                upper_clipping,
                upper_alpha_locked,
                upper_mask,
            } => {
                if lower_idx >= self.layers.len() || upper_idx >= self.layers.len() {
                    return false;
                }
                let Some(undo_saved_lower) = self.snapshot_layer_texture(device, queue, lower_idx)
                else {
                    return false;
                };
                let Some(undo_upper_texture) =
                    self.snapshot_layer_texture(device, queue, upper_idx)
                else {
                    return false;
                };
                if !self.restore_layer_texture(device, queue, lower_idx, &merged_lower) {
                    return false;
                }
                if !self.apply_layer_appearance(
                    device,
                    queue,
                    lower_idx,
                    1.0,
                    BlendMode::Normal,
                    lower_visible || upper_visible,
                    false,
                    lower_alpha_locked,
                    None,
                ) {
                    return false;
                }
                self.layers.remove(upper_idx);
                self.active_layer = lower_idx;
                if self.mask_edit_layer == Some(upper_idx) {
                    self.mask_edit_layer = Some(lower_idx);
                }
                self.needs_composite = true;
                let Some(undo_merged_lower) = self.snapshot_layer_texture(device, queue, lower_idx)
                else {
                    return false;
                };
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::LayersMerged {
                    lower_idx,
                    upper_idx,
                    saved_lower: undo_saved_lower,
                    merged_lower: undo_merged_lower,
                    saved_upper_texture: undo_upper_texture,
                    lower_opacity,
                    lower_blend_mode,
                    lower_visible,
                    lower_clipping,
                    lower_alpha_locked,
                    lower_mask: lower_mask.clone(),
                    upper_name: upper_name.clone(),
                    upper_opacity,
                    upper_blend_mode,
                    upper_visible,
                    upper_clipping,
                    upper_alpha_locked,
                    upper_mask: upper_mask.clone(),
                });
                true
            }
            UndoAction::LayersFlattened {
                mut prev_layers,
                mut prev_active,
                layer_count,
            } => {
                std::mem::swap(&mut prev_layers, &mut self.layers);
                std::mem::swap(&mut prev_active, &mut self.active_layer);
                self.mask_edit_layer = None;
                self.needs_composite = true;
                Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                self.undo_stack.push(UndoAction::LayersFlattened {
                    prev_layers,
                    prev_active,
                    layer_count,
                });
                true
            }
            UndoAction::LayerCleared {
                layer_idx,
                saved_texture: _,
            } => {
                let undo_snapshot = self.snapshot_layer_texture(device, queue, layer_idx);
                if layer_idx >= self.layers.len() {
                    false
                } else {
                    let color = if layer_idx == 0 {
                        wgpu::Color::WHITE
                    } else {
                        wgpu::Color::TRANSPARENT
                    };
                    self.layers[layer_idx].clear(queue, device, color);
                    if let Some(snapshot) = undo_snapshot {
                        Self::trim_undo_stack(&mut self.undo_stack, self.width, self.height);
                        self.undo_stack.push(UndoAction::LayerCleared {
                            layer_idx,
                            saved_texture: snapshot,
                        });
                    }
                    true
                }
            }
        };

        if result {
            self.reconcile_layer_selection();
            self.invalidate_composition_cache();
            self.composite(queue, device);
        }
        result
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

        let path = path.as_ref();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let filename = path.display().to_string();

        image::save_buffer(
            path,
            &img_bytes,
            self.width,
            self.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;

        Ok(filename)
    }

    pub fn save_agd(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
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

        let project = project::AgdProject {
            width: self.width,
            height: self.height,
            layers: agd_layers,
        };

        project::save_to_path(&project, path)
    }

    pub fn load_agd(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<std::path::Path>,
    ) -> Result<(), String> {
        let project = project::load_from_path(path)?;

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

        // Si les dimensions changent, réallouer les textures système du Canvas
        if project.width != self.width || project.height != self.height {
            self.reallocate_system_textures(device, queue, project.width, project.height);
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
                self.width,
                self.height,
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
                    bytes_per_row: Some(self.width * 4),
                    rows_per_image: Some(self.height),
                },
                wgpu::Extent3d {
                    width: self.width,
                    height: self.height,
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

        self.layers = new_layers;
        self.mask_edit_layer = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.accumulated_dabs.clear();
        self.active_layer = if self.layers.len() > 1 { 1 } else { 0 };
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();

        self.composite(queue, device);
        Ok(())
    }

    /// Réalloue les textures système du Canvas lorsque les dimensions changent (chargement .agd, redimensionnement, etc.)
    pub fn reallocate_system_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        new_width: u32,
        new_height: u32,
    ) {
        self.transform_session = crate::transform::TransformSession::new();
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
        self.transform_session = crate::transform::TransformSession::new();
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
        self.undo_stack.clear();
        self.redo_stack.clear();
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

        self.transform_session = crate::transform::TransformSession::new();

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
        self.redo_stack.clear();
        self.accumulated_dabs.clear();
        // Les actions anterieures restent valables : elles ne sont atteintes
        // qu'apres avoir annule ce redimensionnement et retrouve leurs dimensions.
        Self::trim_undo_stack(
            &mut self.undo_stack,
            old_w.max(new_width),
            old_h.max(new_height),
        );
        self.undo_stack.push(UndoAction::CanvasResized {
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
        self.has_selection = crate::selection::invert_selection_mask(&mut self.selection_cpu_mask);
        self.upload_selection_mask(queue);
        self.needs_composite = true;
    }

    pub fn apply_rect_selection(
        &mut self,
        queue: &wgpu::Queue,
        rect: [f32; 4],
        mode: crate::selection::SelectionMode,
    ) {
        self.has_selection = crate::selection::rasterize_rectangle(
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
        mode: crate::selection::SelectionMode,
    ) {
        self.has_selection = crate::selection::rasterize_lasso(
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

        let bounds = match crate::selection::compute_selection_bounds(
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
        let bounds = crate::selection::compute_selection_bounds(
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

    pub fn start_transform(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.active_layer >= self.layers.len() {
            return false;
        }

        let bounds = if self.has_selection {
            crate::selection::compute_selection_bounds(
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

        let tf_uniform = crate::transform::TransformUniform {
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

    /// Exécute l'outil pot de peinture (Flood Fill) avec gestion de l'anti-aliasing, tolérance et expansion.
    pub fn flood_fill(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        canvas_x: f32,
        canvas_y: f32,
        color: [f32; 4],
        settings: &crate::flood_fill::FloodFillSettings,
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

        let dirty = match crate::flood_fill::execute_flood_fill(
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
