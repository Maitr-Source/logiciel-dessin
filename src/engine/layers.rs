use super::*;

impl Canvas {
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
    pub(super) fn restore_layer_selection_ids(&mut self, ids: &[usize]) {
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
        self.push_undo_action(UndoAction::LayerAlphaLockChanged {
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
        let Some(layer) = self.layers.get(layer_idx) else {
            return false;
        };
        layer.mask_cpu.is_some()
            || self
                .set_layer_mask(
                    device,
                    queue,
                    layer_idx,
                    vec![255; self.width as usize * self.height as usize],
                )
                .is_ok()
    }

    /// Remplace intégralement le masque 8 bits d'un calque.
    pub fn set_layer_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        mask: Vec<u8>,
    ) -> Result<(), String> {
        let layer = self
            .layers
            .get(layer_idx)
            .ok_or("Index de calque invalide")?;
        if layer.mask_cpu.as_ref() == Some(&mask) {
            return Ok(());
        }
        let previous_mask = self.swap_layer_mask(device, queue, layer_idx, Some(mask))?;
        self.push_undo_action(UndoAction::LayerMaskChanged {
            layer_idx,
            previous_mask,
        });
        Ok(())
    }

    pub(super) fn swap_layer_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer_idx: usize,
        mask: Option<Vec<u8>>,
    ) -> Result<Option<Vec<u8>>, String> {
        let layer = self
            .layers
            .get_mut(layer_idx)
            .ok_or("Index de calque invalide")?;
        let previous_mask = layer.mask_cpu.take();
        let layout = &self.layer_blit_bind_group_layout;
        let sampler = &self.layer_sampler;
        let fallback = &self.mask_fallback_view;
        if let Some(mask) = mask {
            if let Err(error) =
                layer.set_mask_from_cpu(device, queue, layout, sampler, fallback, mask)
            {
                layer.mask_cpu = previous_mask;
                return Err(error);
            }
        } else {
            layer.clear_mask(device, queue, layout, sampler, fallback);
            if self.mask_edit_layer == Some(layer_idx) {
                self.mask_edit_layer = None;
            }
        }
        self.invalidate_composition_cache();
        Ok(previous_mask)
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
    pub(super) fn rebuild_layer_from_merge_data(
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
    pub(super) fn apply_layer_appearance(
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

    pub(crate) fn merge_down_block_reason(&self, index: usize) -> Option<&'static str> {
        if index == 0 || index >= self.layers.len() {
            return Some("Aucun calque inférieur à fusionner.");
        }

        let lower_idx = index - 1;
        let lower = &self.layers[lower_idx];
        let upper = &self.layers[index];
        if lower.visible && lower.clipping && lower_idx > 0 {
            return Some("Le calque inférieur est écrêté par un calque extérieur à la fusion.");
        }
        if self
            .layers
            .get(index + 1)
            .is_some_and(|layer| layer.clipping)
        {
            return Some("Le calque au-dessus utilise l'alpha du calque qui serait fusionné.");
        }

        let non_normal = |layer: &Layer| layer.visible && layer.blend_mode != BlendMode::Normal;
        if (non_normal(lower) || non_normal(upper))
            && self.layers[..lower_idx].iter().any(|layer| layer.visible)
        {
            return Some("Un mode de fusion dépend des calques visibles sous la paire.");
        }
        None
    }

    /// Fusionne deux calques adjacents si la paire peut être composée sur un fond transparent.
    pub fn merge_layer_down(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
    ) -> bool {
        if self.merge_down_block_reason(index).is_some() {
            return false;
        }
        self.commit_stroke(queue, device);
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
        let upper_id = upper.id;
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
        self.layers.remove(index);
        self.active_layer = lower_idx;
        if self.mask_edit_layer == Some(index) {
            self.mask_edit_layer = Some(lower_idx);
        }
        self.reconcile_layer_selection();
        self.invalidate_composition_cache();
        self.push_undo_action(UndoAction::LayersMerged {
            lower_idx,
            upper_idx: index,
            saved_lower,
            merged_lower: merged_texture,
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

    /// Aplatit la pile en un seul calque, en une seule entree d'historique.
    pub fn flatten_layers(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.layers.len() <= 1 {
            return false;
        }
        self.commit_stroke(queue, device);
        self.composite(queue, device);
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
        self.push_undo_action(UndoAction::LayersFlattened {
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
}
