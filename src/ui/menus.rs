use super::*;

impl DrawingApp {
    pub(super) fn render_menus(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Dock latéral : grille une colonne x n lignes, boutons icône uniquement.
        egui::containers::Panel::left("tool_dock")
            .resizable(false)
            .exact_size(52.0)
            .show(root_ui, |ui| {
                ui.vertical_centered(|ui| {
                    if let Some(logo) = &self.logo_texture {
                        ui.add(egui::Image::new(logo).fit_to_exact_size(egui::vec2(24.0, 24.0)));
                    }
                });
                ui.add_space(4.0);
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("tool_dock_grid")
                        .num_columns(1)
                        .show(ui, |ui| {
                            // Outils de dessin
                            if self.icon_button(
                                ui,
                                Icon::Brush,
                                "Pinceau (B)",
                                self.active_tool == ActiveTool::Brush,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Brush;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Eraser,
                                "Gomme (E)",
                                self.active_tool == ActiveTool::Eraser,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Eraser;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::PaintBucket,
                                "Pot de peinture (F)",
                                self.active_tool == ActiveTool::BucketFill,
                                true,
                            ) {
                                self.active_tool = ActiveTool::BucketFill;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Pan,
                                "Déplacement (H)",
                                self.active_tool == ActiveTool::Pan,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Pan;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Pipette,
                                "Pipette (I)",
                                self.active_tool == ActiveTool::Pipette,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Pipette;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::SelectRect,
                                "Sélection rectangle (M)",
                                self.active_tool == ActiveTool::RectSelection,
                                true,
                            ) {
                                self.active_tool = ActiveTool::RectSelection;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Lasso,
                                "Lasso (L)",
                                self.active_tool == ActiveTool::LassoSelection,
                                true,
                            ) {
                                self.active_tool = ActiveTool::LassoSelection;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Transform,
                                "Transformation (T)",
                                self.active_tool == ActiveTool::Transform,
                                true,
                            ) {
                                self.execute_command(ShortcutAction::Transform, device, queue);
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Line,
                                "Ligne (U)",
                                self.active_tool == ActiveTool::Line,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Line;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Rectangle,
                                "Rectangle (R)",
                                self.active_tool == ActiveTool::Rectangle,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Rectangle;
                            }
                            ui.end_row();

                            if self.icon_button(
                                ui,
                                Icon::Ellipse,
                                "Ellipse (O)",
                                self.active_tool == ActiveTool::Ellipse,
                                true,
                            ) {
                                self.active_tool = ActiveTool::Ellipse;
                            }
                            ui.end_row();

                            let symmetry_tooltip =
                                format!("Symétrie : {} (S)", self.symmetry_settings.mode.name());
                            if self.icon_button(
                                ui,
                                Icon::Symmetry,
                                &symmetry_tooltip,
                                self.symmetry_settings.mode != SymmetryMode::None,
                                true,
                            ) {
                                self.cycle_symmetry();
                            }
                            ui.end_row();
                        });
                });
            });

        // Barre de navigation : trois catégories de 3 à 4 options,
        // menus non scrollables. Le dock latéral ne garde que les outils
        // de dessin ; les actions de projet/affichage vivent ici.
        egui::containers::Panel::top("nav_bar").show(root_ui, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("Fichier", |ui| {
                    if ui.button("Nouveau projet (Ctrl+N)").clicked() {
                        self.request_new_project(device, queue);
                        ui.close();
                    }
                    if ui.button("Ouvrir un projet (Ctrl+O)").clicked() {
                        self.request_open_project(device, queue);
                        ui.close();
                    }
                    let _ = ui.menu_button("Projets récents", |ui| {
                        let recent_list = self.recent_store.get_metadata_list();
                        if recent_list.is_empty() {
                            ui.label("Aucun projet récent");
                        } else {
                            for meta in recent_list {
                                let filename = meta
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| meta.path.display().to_string());
                                let label =
                                    format!("{} ({} x {})", filename, meta.width, meta.height);
                                if ui.button(label).clicked() && meta.path.exists() {
                                    self.pending_path = Some(meta.path.clone());
                                    self.request_open_project(device, queue);
                                    ui.close();
                                }
                            }
                        }
                    });

                    let _ = ui.menu_button("Enregistrer / Exporter", |ui| {
                        if ui.button("Enregistrer (Ctrl+S)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::SaveAgd,
                                self.current_project_path.as_deref(),
                            );
                            ui.close();
                        }
                        if ui.button("Enregistrer sous...").clicked() {
                            self.file_dialog.open(FileDialogKind::SaveAgd, None);
                            ui.close();
                        }
                        if ui.button("Exporter PNG (Ctrl+Shift+S)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::ExportPng,
                                self.current_project_path.as_deref(),
                            );
                            ui.close();
                        }
                        if ui.button("Redimensionner la toile").clicked() {
                            self.request_resize_canvas(device, queue);
                            ui.close();
                        }
                    });
                });

                ui.menu_button("Édition", |ui| {
                    let has_undo = !self.canvas.undo_stack.is_empty();
                    if ui
                        .add_enabled(has_undo, egui::Button::new("Annuler (Ctrl+Z)"))
                        .clicked()
                    {
                        self.undo(device, queue);
                        ui.close();
                    }
                    let has_redo = !self.canvas.redo_stack.is_empty();
                    if ui
                        .add_enabled(has_redo, egui::Button::new("Rétablir (Ctrl+Y)"))
                        .clicked()
                    {
                        self.redo(device, queue);
                        ui.close();
                    }
                    if ui.button("Inverser la sélection (Ctrl+I)").clicked() {
                        self.execute_command(ShortcutAction::InvertSelection, device, queue);
                        ui.close();
                    }
                    if ui.button("Tout sélectionner (Ctrl+A)").clicked() {
                        self.execute_command(ShortcutAction::SelectAll, device, queue);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Copier (Ctrl+C)").clicked() {
                        self.copy_selection(device, queue);
                        ui.close();
                    }
                    if ui.button("Couper (Ctrl+X)").clicked() {
                        self.cut_selection(device, queue);
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            self.clipboard.is_some(),
                            egui::Button::new("Coller (Ctrl+V)"),
                        )
                        .clicked()
                    {
                        self.paste_selection(device, queue);
                        ui.close();
                    }
                });

                ui.menu_button("Affichage", |ui| {
                    if ui.button("Accueil").clicked() {
                        self.show_welcome_screen = true;
                        ui.close();
                    }
                    if ui.button("Recentrer la vue (Ctrl+0)").clicked() {
                        self.pan = [0.0, 0.0];
                        self.zoom = 0.65;
                        ui.close();
                    }
                    if ui.button("Zoom 100 % (Ctrl+1)").clicked() {
                        self.zoom = 1.0;
                        ui.close();
                    }
                    if ui.button("Ajuster a la fenetre").clicked() {
                        let ctx = ui.ctx().clone();
                        self.fit_view_to_window(&ctx);
                        ui.close();
                    }
                    let _ = ui.menu_button("Panneaux et aides", |ui| {
                        if ui.button("Plein écran (Tab)").clicked() {
                            self.ui_visible = !self.ui_visible;
                            ui.close();
                        }
                        if ui.button("HUD (F3)").clicked() {
                            self.hud_visible = !self.hud_visible;
                            ui.close();
                        }
                        if ui.button("Règles (Ctrl+R)").clicked() {
                            self.show_rulers = !self.show_rulers;
                            ui.close();
                        }
                        if ui.button("Grille de pixels (Ctrl+G)").clicked() {
                            self.show_pixel_grid = !self.show_pixel_grid;
                            ui.close();
                        }
                        if ui.button("Guides de symetrie").clicked() {
                            self.show_symmetry_guides = !self.show_symmetry_guides;
                            ui.close();
                        }
                        if ui.button("Aimantation grille").clicked() {
                            self.grid_snap_enabled = !self.grid_snap_enabled;
                            ui.close();
                        }
                        ui.separator();
                        ui.label("Panneaux ancrables :");
                        let mut layout_changed = false;
                        for id in PanelId::ALL {
                            let mut open = self.ui_layout.panel(id).is_some_and(|panel| panel.open);
                            if ui.checkbox(&mut open, id.title()).changed() {
                                if let Some(panel) = self.ui_layout.panel_mut(id) {
                                    panel.open = open;
                                }
                                layout_changed = true;
                            }
                        }
                        if ui.button("Réinitialiser la disposition").clicked() {
                            self.ui_layout = DockLayout::default();
                            layout_changed = true;
                        }
                        if layout_changed {
                            self.save_layout();
                        }
                    });
                });
            });
        });

        // Barre contextuelle Sélection / Transformation
        if self.ui_visible
            && (self.canvas.has_selection
                || self.canvas.transform_session.is_active
                || self.active_tool == ActiveTool::RectSelection
                || self.active_tool == ActiveTool::LassoSelection
                || self.active_tool == ActiveTool::Transform)
        {
            egui::containers::Panel::top("selection_context_panel").show(root_ui, |ui| {
                ui.horizontal(|ui| {
                    if self.canvas.transform_session.is_active {
                        ui.strong("Transformation :");
                        if ui.button("Valider (Entrée)").clicked() {
                            self.execute_command(ShortcutAction::CommitTransform, device, queue);
                        }
                        if ui.button("Annuler (Échap)").clicked() {
                            self.cancel_transform(device, queue);
                        }
                        ui.separator();
                        if ui.button("Miroir H").clicked() {
                            self.flip_transform(true);
                        }
                        if ui.button("Miroir V").clicked() {
                            self.flip_transform(false);
                        }
                        if ui.button("-90 deg").clicked() {
                            self.rotate_transform(-std::f32::consts::FRAC_PI_2);
                        }
                        if ui.button("+90 deg").clicked() {
                            self.rotate_transform(std::f32::consts::FRAC_PI_2);
                        }
                    } else {
                        ui.strong("Sélection :");
                        ui.label("Mode :");
                        let is_replace = self.selection_mode
                            == crate::drawing::selection::SelectionMode::Replace;
                        let is_add =
                            self.selection_mode == crate::drawing::selection::SelectionMode::Add;
                        let is_sub = self.selection_mode
                            == crate::drawing::selection::SelectionMode::Subtract;
                        if ui.selectable_label(is_replace, "Remplacer").clicked() {
                            self.selection_mode = crate::drawing::selection::SelectionMode::Replace;
                        }
                        if ui.selectable_label(is_add, "+ Ajouter").clicked() {
                            self.selection_mode = crate::drawing::selection::SelectionMode::Add;
                        }
                        if ui.selectable_label(is_sub, "- Soustraire").clicked() {
                            self.selection_mode =
                                crate::drawing::selection::SelectionMode::Subtract;
                        }
                        ui.separator();
                        if ui.button("Tout désélectionner (Ctrl+D)").clicked() {
                            self.execute_command(ShortcutAction::Deselect, device, queue);
                        }
                        if ui.button("Inverser (Ctrl+I)").clicked() {
                            self.execute_command(ShortcutAction::InvertSelection, device, queue);
                        }
                        if ui.button("Supprimer pixels (Suppr)").clicked() {
                            self.execute_command(ShortcutAction::DeleteSelection, device, queue);
                        }
                        if ui.button("Transformer (T)").clicked() {
                            self.execute_command(ShortcutAction::Transform, device, queue);
                        }
                    }
                });
            });
        }
    }
}
