use super::*;

impl DrawingApp {
    /// Exécute une commande commune aux menus et aux raccourcis.
    pub(super) fn execute_command(
        &mut self,
        action: ShortcutAction,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        match action {
            ShortcutAction::NewProject => self.request_new_project(device, queue),
            ShortcutAction::OpenProject => self.request_open_project(device, queue),
            ShortcutAction::Save => self.file_dialog.open(
                FileDialogKind::SaveAgd,
                self.current_project_path.as_deref(),
            ),
            ShortcutAction::SaveAs => {
                self.file_dialog.open(FileDialogKind::SaveAgd, None);
            }
            ShortcutAction::ExportPng => self.file_dialog.open(
                FileDialogKind::ExportPng,
                self.current_project_path.as_deref(),
            ),
            ShortcutAction::Undo => self.undo(device, queue),
            ShortcutAction::Redo => self.redo(device, queue),
            ShortcutAction::SelectAll => self.canvas.select_all(queue),
            ShortcutAction::Deselect => self.canvas.clear_selection(queue),
            ShortcutAction::InvertSelection => self.canvas.invert_selection(queue),
            ShortcutAction::ToggleRulers => self.show_rulers = !self.show_rulers,
            ShortcutAction::ToggleGrid => self.show_pixel_grid = !self.show_pixel_grid,
            ShortcutAction::ResetView => {
                self.pan = [0.0, 0.0];
                self.zoom = 0.65;
            }
            ShortcutAction::Zoom100 => self.zoom = 1.0,
            ShortcutAction::Brush => self.active_tool = ActiveTool::Brush,
            ShortcutAction::Eraser => self.active_tool = ActiveTool::Eraser,
            ShortcutAction::BucketFill => self.active_tool = ActiveTool::BucketFill,
            ShortcutAction::Pan => self.active_tool = ActiveTool::Pan,
            ShortcutAction::Pipette => self.active_tool = ActiveTool::Pipette,
            ShortcutAction::RectSelection => self.active_tool = ActiveTool::RectSelection,
            ShortcutAction::LassoSelection => self.active_tool = ActiveTool::LassoSelection,
            ShortcutAction::Transform => {
                self.active_tool = ActiveTool::Transform;
                if !self.canvas.transform_session.is_active {
                    self.canvas.start_transform(device, queue);
                }
            }
            ShortcutAction::Line => self.active_tool = ActiveTool::Line,
            ShortcutAction::Rectangle => self.active_tool = ActiveTool::Rectangle,
            ShortcutAction::Ellipse => self.active_tool = ActiveTool::Ellipse,
            ShortcutAction::DeleteSelection => {
                let _ = self.canvas.delete_selected_pixels(queue, device);
            }
            ShortcutAction::CopySelection => self.copy_selection(device, queue),
            ShortcutAction::CutSelection => self.cut_selection(device, queue),
            ShortcutAction::PasteSelection => self.paste_selection(device, queue),
            ShortcutAction::Cancel => {
                if self.shape_start.take().is_some() {
                    self.shape_current = None;
                } else if self.canvas.transform_session.is_active {
                    self.canvas.cancel_transform(device, queue);
                } else {
                    self.canvas.clear_selection(queue);
                }
            }
            ShortcutAction::CommitTransform => {
                if self.canvas.transform_session.is_active {
                    self.canvas.commit_transform(device, queue);
                }
            }
            ShortcutAction::BrushSizeDown => {
                self.brush_settings.size = (self.brush_settings.size * 0.8).max(1.0);
            }
            ShortcutAction::BrushSizeUp => {
                self.brush_settings.size = (self.brush_settings.size * 1.25).min(150.0);
            }
            ShortcutAction::ToggleHud => self.hud_visible = !self.hud_visible,
            ShortcutAction::CycleSymmetry => self.cycle_symmetry(),
            ShortcutAction::OpenShortcuts => {
                self.shortcut_dialog.open = true;
                self.shortcut_dialog.capturing = None;
                self.shortcut_dialog.message = None;
            }
        }
    }
    pub(super) fn flip_transform(&mut self, horizontal: bool) {
        let session = &mut self.canvas.transform_session;
        if horizontal {
            session.flip_h = !session.flip_h;
        } else {
            session.flip_v = !session.flip_v;
        }
        self.canvas.needs_composite = true;
    }

    pub(super) fn rotate_transform(&mut self, delta: f32) {
        self.set_transform_angle(self.canvas.transform_session.angle + delta);
    }

    pub(super) fn set_transform_angle(&mut self, angle: f32) {
        self.canvas.transform_session.angle = angle;
        self.canvas.needs_composite = true;
    }

    pub(super) fn cancel_transform(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.canvas.cancel_transform(device, queue);
    }

    pub(super) fn select_layer(&mut self, idx: usize, additive: bool) {
        let prev = self.canvas.selection_snapshot();
        if additive {
            self.canvas.toggle_layer_selection(idx);
        } else {
            self.canvas.select_layer_only(idx);
        }
        let next = self.canvas.selection_snapshot();
        self.canvas.push_layer_selection_change(prev, next);
        // Le calque cliqué reste actif tant qu'il fait partie de la sélection.
        if self.canvas.is_layer_selected(idx) {
            self.canvas.active_layer = idx;
        }
    }

    pub(super) fn apply_layer_visibility(&mut self, changes: Vec<(usize, bool, bool)>) {
        let mut actions = Vec::new();
        for (idx, old_visible, new_visible) in changes {
            if old_visible == new_visible {
                continue;
            }
            if let Some(layer) = self.canvas.layers.get_mut(idx) {
                layer.visible = new_visible;
            }
            self.canvas.needs_composite = true;
            actions.push(crate::engine::UndoAction::LayerVisibilityChanged {
                layer_idx: idx,
                old_visible,
                new_visible,
            });
        }
        self.canvas.push_batch(actions);
    }

    pub(super) fn change_layer_blend(
        &mut self,
        queue: &wgpu::Queue,
        idx: usize,
        old_mode: BlendMode,
        new_mode: BlendMode,
    ) {
        self.canvas.layers[idx].set_blend_mode(queue, new_mode);
        self.canvas.needs_composite = true;
        self.canvas
            .push_undo_action(crate::engine::UndoAction::LayerBlendModeChanged {
                layer_idx: idx,
                old_mode,
                new_mode,
            });
    }

    pub(super) fn preview_layer_opacity(&mut self, queue: &wgpu::Queue, idx: usize, opacity: f32) {
        self.canvas.layers[idx].set_opacity(queue, opacity);
        self.canvas.needs_composite = true;
    }

    pub(super) fn commit_layer_opacity(&mut self, idx: usize, old_opacity: f32, new_opacity: f32) {
        self.canvas
            .push_undo_action(crate::engine::UndoAction::LayerOpacityChanged {
                layer_idx: idx,
                old_opacity,
                new_opacity,
            });
    }

    pub(super) fn edit_layer_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        idx: usize,
        enabled: bool,
    ) {
        self.canvas.set_mask_editing(device, queue, idx, enabled);
    }
}
