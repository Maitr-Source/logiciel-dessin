use super::*;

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
    LayerMaskChanged {
        layer_idx: usize,
        previous_mask: Option<Vec<u8>>,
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
        upper_id: usize,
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

impl Canvas {
    pub const MAX_UNDO_ACTIONS: usize = 100;
    pub const UNDO_PIXEL_BUDGET: u64 = 512 * 1024 * 1024;

    fn undo_action_bytes(action: &UndoAction) -> u64 {
        fn texture_bytes(texture: &wgpu::Texture, bytes_per_pixel: u64) -> u64 {
            u64::from(texture.width()) * u64::from(texture.height()) * bytes_per_pixel
        }

        fn mask_bytes(mask: &Option<Vec<u8>>) -> u64 {
            mask.as_ref().map_or(0, |mask| mask.len() as u64)
        }

        fn layer_bytes(layer: &Layer) -> u64 {
            texture_bytes(&layer.texture, 4)
                + layer
                    .mask_texture
                    .as_ref()
                    .map_or(0, |texture| texture_bytes(texture, 1))
                + mask_bytes(&layer.mask_cpu)
        }

        match action {
            UndoAction::PaintStroke { sub_texture, .. } => texture_bytes(sub_texture, 4),
            UndoAction::MaskStroke {
                sub_texture,
                sub_cpu,
                ..
            } => texture_bytes(sub_texture, 1) + sub_cpu.len() as u64,
            UndoAction::LayerMaskChanged { previous_mask, .. } => mask_bytes(previous_mask),
            UndoAction::LayerRemoved { saved_layer, .. } => layer_bytes(saved_layer),
            UndoAction::LayerCleared { saved_texture, .. } => texture_bytes(saved_texture, 4),
            UndoAction::LayersMerged {
                saved_lower,
                merged_lower,
                saved_upper_texture,
                lower_mask,
                upper_mask,
                ..
            } => {
                texture_bytes(saved_lower, 4)
                    + texture_bytes(merged_lower, 4)
                    + texture_bytes(saved_upper_texture, 4)
                    + mask_bytes(lower_mask)
                    + mask_bytes(upper_mask)
            }
            UndoAction::LayersFlattened { prev_layers, .. } => {
                prev_layers.iter().map(layer_bytes).sum()
            }
            UndoAction::CanvasResized {
                prev_layers,
                prev_selection,
                ..
            } => prev_layers.iter().map(layer_bytes).sum::<u64>() + prev_selection.len() as u64,
            UndoAction::Batch { actions } => actions.iter().fold(0u64, |total, action| {
                total.saturating_add(Self::undo_action_bytes(action))
            }),
            UndoAction::SelectionChanged { prev_ids, next_ids } => {
                (prev_ids.len().saturating_add(next_ids.len()) as u64)
                    .saturating_mul(std::mem::size_of::<usize>() as u64)
            }
            _ => 256,
        }
    }

    /// Une action trop grande reste seule dans la pile pour pouvoir être annulée.
    fn trim_history(stack: &mut Vec<UndoAction>, budget: u64) {
        let mut used = 0u64;
        let mut keep_from = stack.len();
        for (offset, action) in stack.iter().rev().take(Self::MAX_UNDO_ACTIONS).enumerate() {
            used = used.saturating_add(Self::undo_action_bytes(action));
            if offset > 0 && used > budget {
                break;
            }
            keep_from -= 1;
        }
        stack.drain(..keep_from);
    }

    pub(crate) fn document_revision(&self) -> u64 {
        self.document_revision
    }

    fn advance_document_revision(&mut self) {
        self.document_revision = self.next_document_revision;
        self.next_document_revision += 1;
    }

    fn changes_document(action: &UndoAction) -> bool {
        match action {
            UndoAction::SelectionChanged { .. } | UndoAction::LayerAlphaLockChanged { .. } => false,
            UndoAction::Batch { actions } => actions.iter().any(Self::changes_document),
            _ => true,
        }
    }

    pub fn push_undo_action(&mut self, action: UndoAction) {
        self.undo_revisions.push(self.document_revision);
        if Self::changes_document(&action) {
            self.advance_document_revision();
        }
        self.undo_stack.push(action);
        Self::trim_history(&mut self.undo_stack, Self::UNDO_PIXEL_BUDGET);
        Self::keep_revision_tail(&mut self.undo_revisions, self.undo_stack.len());
        self.redo_stack.clear();
        self.redo_revisions.clear();
    }

    fn keep_revision_tail(revisions: &mut Vec<u64>, len: usize) {
        revisions.drain(..revisions.len().saturating_sub(len));
    }

    pub(super) fn reset_document_history(&mut self) {
        self.advance_document_revision();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_revisions.clear();
        self.redo_revisions.clear();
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

    /// Index de l'état courant dans la pile des actions appliquées.
    pub fn history_current_index(&self) -> usize {
        self.undo_stack.len()
    }

    /// Nombre total d'états accessibles (annulables + rétablissables).
    pub fn history_state_count(&self) -> usize {
        self.undo_stack.len() + self.redo_stack.len()
    }

    /// Annule ou rétablit plusieurs actions d'un coup pour atteindre `target`.
    pub fn jump_to_history_state(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: usize,
    ) -> bool {
        let target = target.min(self.history_state_count());
        let current = self.undo_stack.len();
        for _ in target..current {
            if !self.undo(device, queue) {
                return false;
            }
        }
        for _ in current..target {
            if !self.redo(device, queue) {
                return false;
            }
        }
        self.reconcile_layer_selection();
        self.needs_composite = true;
        true
    }

    #[allow(dead_code)]
    pub fn save_undo_state(&mut self, _device: &wgpu::Device, _queue: &wgpu::Queue) {
        // Remplacé par l'enregistrement automatique dirty-rect dans commit_stroke
    }

    pub(super) fn snapshot_layer_texture(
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

    pub(super) fn restore_layer_texture(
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
        if self.undo_stack.is_empty() {
            return false;
        }
        let revision = self.undo_revisions.pop();
        let previous = self.document_revision;
        let success = self.apply_undo(device, queue);
        Self::trim_history(&mut self.redo_stack, Self::UNDO_PIXEL_BUDGET);
        if let (true, Some(revision)) = (success, revision) {
            self.document_revision = revision;
            Self::keep_revision_tail(&mut self.redo_revisions, self.redo_stack.len() - 1);
            self.redo_revisions.push(previous);
        } else {
            // Une action invalide ou un lot partiellement appliqué ne permet
            // plus de retrouver avec certitude les révisions de ses voisins.
            self.advance_document_revision();
            self.undo_revisions.clear();
            self.redo_revisions.clear();
        }
        success
    }

    fn apply_undo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let action = match self.undo_stack.pop() {
            Some(a) => a,
            None => return false,
        };

        let result = match action {
            UndoAction::SelectionChanged { prev_ids, next_ids } => {
                let current_ids = self.selection_snapshot();
                self.restore_layer_selection_ids(&prev_ids);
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
                        if !self.apply_undo(device, queue) {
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
                        self.redo_stack.push(UndoAction::Batch {
                            actions: redo_actions,
                        });
                        true
                    } else {
                        // Échec partiel : remettre les contreparties déjà
                        // produites dans la pile redo, sans les regrouper.
                        for action in redo_actions {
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
                self.redo_stack.push(UndoAction::MaskStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: redo_sub,
                    sub_cpu: redo_cpu,
                });
                true
            }
            UndoAction::LayerMaskChanged {
                layer_idx,
                previous_mask,
            } => {
                let Ok(previous_mask) =
                    self.swap_layer_mask(device, queue, layer_idx, previous_mask)
                else {
                    return false;
                };
                self.redo_stack.push(UndoAction::LayerMaskChanged {
                    layer_idx,
                    previous_mask,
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
                upper_id,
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
                let Some(mut restored_upper) = self.rebuild_layer_from_merge_data(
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
                restored_upper.id = upper_id;
                self.layers.insert(upper_idx, restored_upper);
                self.active_layer = upper_idx;
                self.needs_composite = true;
                self.redo_stack.push(UndoAction::LayersMerged {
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
                    upper_id,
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
            UndoAction::LayersFlattened {
                mut prev_layers,
                mut prev_active,
                layer_count,
            } => {
                std::mem::swap(&mut prev_layers, &mut self.layers);
                std::mem::swap(&mut prev_active, &mut self.active_layer);
                self.mask_edit_layer = None;
                self.needs_composite = true;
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
        if self.redo_stack.is_empty() {
            return false;
        }
        let revision = self.redo_revisions.pop();
        let previous = self.document_revision;
        let success = self.apply_redo(device, queue);
        Self::trim_history(&mut self.undo_stack, Self::UNDO_PIXEL_BUDGET);
        if let (true, Some(revision)) = (success, revision) {
            self.document_revision = revision;
            Self::keep_revision_tail(&mut self.undo_revisions, self.undo_stack.len() - 1);
            self.undo_revisions.push(previous);
        } else {
            // Une action invalide ou un lot partiellement appliqué ne permet
            // plus de retrouver avec certitude les révisions de ses voisins.
            self.advance_document_revision();
            self.undo_revisions.clear();
            self.redo_revisions.clear();
        }
        success
    }

    fn apply_redo(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let action = match self.redo_stack.pop() {
            Some(a) => a,
            None => return false,
        };

        let result = match action {
            UndoAction::SelectionChanged { next_ids, .. } => {
                let current_ids = self.selection_snapshot();
                self.restore_layer_selection_ids(&next_ids);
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
                        if !self.apply_redo(device, queue) {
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
                        self.undo_stack.push(UndoAction::Batch {
                            actions: undo_actions,
                        });
                        true
                    } else {
                        for action in undo_actions {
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
                self.undo_stack.push(UndoAction::MaskStroke {
                    layer_idx,
                    dirty_rect,
                    sub_texture: undo_sub,
                    sub_cpu: undo_cpu,
                });
                true
            }
            UndoAction::LayerMaskChanged {
                layer_idx,
                previous_mask,
            } => {
                let Ok(previous_mask) =
                    self.swap_layer_mask(device, queue, layer_idx, previous_mask)
                else {
                    return false;
                };
                self.undo_stack.push(UndoAction::LayerMaskChanged {
                    layer_idx,
                    previous_mask,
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
                upper_id,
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
                    lower_mask,
                    upper_id,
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
            UndoAction::LayersFlattened {
                mut prev_layers,
                mut prev_active,
                layer_count,
            } => {
                std::mem::swap(&mut prev_layers, &mut self.layers);
                std::mem::swap(&mut prev_active, &mut self.active_layer);
                self.mask_edit_layer = None;
                self.needs_composite = true;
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_budget_counts_new_action_and_keeps_an_oversized_action_alone() {
        let mask_action = |len| UndoAction::LayerMaskChanged {
            layer_idx: 0,
            previous_mask: Some(vec![255; len]),
        };
        let mut stack = vec![mask_action(4), mask_action(6), mask_action(5)];
        Canvas::trim_history(&mut stack, 11);
        assert_eq!(
            stack
                .iter()
                .map(Canvas::undo_action_bytes)
                .collect::<Vec<_>>(),
            [6, 5]
        );

        stack.push(mask_action(12));
        Canvas::trim_history(&mut stack, 11);
        assert_eq!(stack.len(), 1);
        assert_eq!(Canvas::undo_action_bytes(&stack[0]), 12);
    }
}
