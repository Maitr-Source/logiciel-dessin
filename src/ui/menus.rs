use super::*;
use crate::ui::theme;
use egui::{Align, Color32, FontId, Layout, RichText, Stroke, Vec2};

fn info_chip(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::white_alpha(16))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(9, 4))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(theme::TEXT_SECONDARY));
        });
}

impl DrawingApp {
    pub(super) fn render_menus(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Barre superieure unifiee facon macOS : logo, menus discrets, titre
        // du document centre et informations compactes a droite. Le Dock
        // d'outils vit desormais en bas de la fenetre (`tool_dock`).
        egui::containers::Panel::top("nav_bar")
            .exact_size(36.0)
            .frame(
                egui::Frame::new()
                    .fill(theme::TOPBAR_BG)
                    .inner_margin(egui::Margin::symmetric(10, 0)),
            )
            .show(root_ui, |ui| {
                ui.set_height(36.0);
                // Filet inferieur tres discret pour separer la barre du canevas.
                ui.painter().line_segment(
                    [
                        egui::pos2(ui.max_rect().left(), ui.max_rect().bottom()),
                        egui::pos2(ui.max_rect().right(), ui.max_rect().bottom()),
                    ],
                    Stroke::new(1.0, theme::white_alpha(16)),
                );
                ui.horizontal_centered(|ui| {
                    if let Some(logo) = &self.logo_texture {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
                        egui::Image::new(logo)
                            .fit_to_exact_size(rect.size())
                            .paint_at(ui, rect);
                    }
                    ui.add_space(2.0);
                    ui.scope(|ui| {
                        {
                            let widgets = &mut ui.visuals_mut().widgets;
                            widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            widgets.inactive.bg_fill = Color32::TRANSPARENT;
                            widgets.inactive.bg_stroke = Stroke::NONE;
                            widgets.inactive.fg_stroke = Stroke::new(1.0, theme::TEXT_PRIMARY);
                        }
                        ui.spacing_mut().button_padding = Vec2::new(10.0, 5.0);
                        ui.spacing_mut().item_spacing.x = 2.0;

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
                                        let label = format!(
                                            "{} ({} x {})",
                                            filename, meta.width, meta.height
                                        );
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
                                self.execute_command(
                                    ShortcutAction::InvertSelection,
                                    device,
                                    queue,
                                );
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
                                    let mut open =
                                        self.ui_layout.panel(id).is_some_and(|panel| panel.open);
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

                    // Informations compactes a droite de la barre.
                    let (tool_icon, tool_name) = match self.active_tool {
                        ActiveTool::Brush => (Icon::Brush, "Pinceau"),
                        ActiveTool::Eraser => (Icon::Eraser, "Gomme"),
                        ActiveTool::BucketFill => (Icon::PaintBucket, "Remplir"),
                        ActiveTool::Pipette => (Icon::Pipette, "Pipette"),
                        ActiveTool::Pan => (Icon::Pan, "Vue"),
                        ActiveTool::RectSelection => (Icon::SelectRect, "Sélection"),
                        ActiveTool::LassoSelection => (Icon::Lasso, "Lasso"),
                        ActiveTool::Transform => (Icon::Transform, "Transformation"),
                        ActiveTool::Line => (Icon::Line, "Ligne"),
                        ActiveTool::Rectangle => (Icon::Rectangle, "Rectangle"),
                        ActiveTool::Ellipse => (Icon::Ellipse, "Ellipse"),
                    };
                    let atlas = self.icon_texture.clone();
                    let zoom_text = format!("{:.0} %", self.zoom * 100.0);
                    let size_text = format!("{} x {} px", self.canvas.width, self.canvas.height);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if theme::pill_button(ui, "Perf", self.perf_popover_open, true)
                            .on_hover_text("Métriques de performance détaillées")
                            .clicked()
                        {
                            self.perf_popover_open = !self.perf_popover_open;
                            if self.perf_popover_open {
                                self.hud_visible = true;
                            }
                        }
                        info_chip(ui, &zoom_text);
                        info_chip(ui, &size_text);
                        // En disposition de droite a gauche, le libelle ajoute en
                        // premier se place a droite : on obtient "icone + nom".
                        ui.label(
                            RichText::new(tool_name)
                                .size(12.0)
                                .color(theme::TEXT_PRIMARY),
                        );
                        if let Some(atlas) = &atlas {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                            egui::Image::new(atlas)
                                .uv(tool_icon.uv())
                                .fit_to_exact_size(rect.size())
                                .tint(theme::ACCENT_HOVER)
                                .paint_at(ui, rect);
                        }
                    });

                    // Titre du document centre, uniquement si la place le permet.
                    let panel = ui.max_rect();
                    if panel.width() > 1020.0 {
                        let doc_name = self
                            .current_project_path
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Sans titre".to_string());
                        let full_title = if self.is_dirty() {
                            format!("{doc_name} - modifié")
                        } else {
                            doc_name
                        };
                        let title = theme::ellipsize(&full_title, 38);
                        let galley = ui.painter().layout_no_wrap(
                            title,
                            FontId::proportional(12.5),
                            theme::TEXT_SECONDARY,
                        );
                        let pos = egui::pos2(
                            panel.center().x - galley.size().x * 0.5,
                            panel.center().y - galley.size().y * 0.5,
                        );
                        ui.painter().galley(pos, galley, theme::TEXT_SECONDARY);
                    }
                });
            });

        // Barre contextuelle Sélection / Transformation, style pilules.
        if self.ui_visible
            && (self.canvas.has_selection
                || self.canvas.transform_session.is_active
                || self.active_tool == ActiveTool::RectSelection
                || self.active_tool == ActiveTool::LassoSelection
                || self.active_tool == ActiveTool::Transform)
        {
            egui::containers::Panel::top("selection_context_panel")
                .exact_size(32.0)
                .frame(
                    egui::Frame::new()
                        .fill(theme::TOPBAR_BG)
                        .inner_margin(egui::Margin::symmetric(10, 0)),
                )
                .show(root_ui, |ui| {
                    ui.set_height(32.0);
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if self.canvas.transform_session.is_active {
                            ui.label(
                                RichText::new("Transformation")
                                    .size(12.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                            if theme::pill_button(ui, "Valider (Entrée)", true, true).clicked() {
                                self.execute_command(
                                    ShortcutAction::CommitTransform,
                                    device,
                                    queue,
                                );
                            }
                            if theme::pill_button(ui, "Annuler (Échap)", false, true).clicked() {
                                self.cancel_transform(device, queue);
                            }
                            ui.separator();
                            if theme::pill_button(ui, "Miroir H", false, true).clicked() {
                                self.flip_transform(true);
                            }
                            if theme::pill_button(ui, "Miroir V", false, true).clicked() {
                                self.flip_transform(false);
                            }
                            if theme::pill_button(ui, "-90 deg", false, true).clicked() {
                                self.rotate_transform(-std::f32::consts::FRAC_PI_2);
                            }
                            if theme::pill_button(ui, "+90 deg", false, true).clicked() {
                                self.rotate_transform(std::f32::consts::FRAC_PI_2);
                            }
                        } else {
                            ui.label(
                                RichText::new("Sélection")
                                    .size(12.0)
                                    .color(theme::TEXT_SECONDARY),
                            );
                            ui.add_space(4.0);
                            let is_replace = self.selection_mode
                                == crate::drawing::selection::SelectionMode::Replace;
                            let is_add = self.selection_mode
                                == crate::drawing::selection::SelectionMode::Add;
                            let is_sub = self.selection_mode
                                == crate::drawing::selection::SelectionMode::Subtract;
                            if theme::pill_button(ui, "Remplacer", is_replace, true).clicked() {
                                self.selection_mode =
                                    crate::drawing::selection::SelectionMode::Replace;
                            }
                            if theme::pill_button(ui, "+ Ajouter", is_add, true).clicked() {
                                self.selection_mode = crate::drawing::selection::SelectionMode::Add;
                            }
                            if theme::pill_button(ui, "- Soustraire", is_sub, true).clicked() {
                                self.selection_mode =
                                    crate::drawing::selection::SelectionMode::Subtract;
                            }
                            ui.separator();
                            if theme::pill_button(ui, "Tout désélectionner (Ctrl+D)", false, true)
                                .clicked()
                            {
                                self.execute_command(ShortcutAction::Deselect, device, queue);
                            }
                            if theme::pill_button(ui, "Inverser (Ctrl+I)", false, true).clicked() {
                                self.execute_command(
                                    ShortcutAction::InvertSelection,
                                    device,
                                    queue,
                                );
                            }
                            if theme::pill_button(ui, "Supprimer pixels (Suppr)", false, true)
                                .clicked()
                            {
                                self.execute_command(
                                    ShortcutAction::DeleteSelection,
                                    device,
                                    queue,
                                );
                            }
                            if theme::pill_button(ui, "Transformer (T)", false, true).clicked() {
                                self.execute_command(ShortcutAction::Transform, device, queue);
                            }
                        }
                    });
                });
        }
    }
}
