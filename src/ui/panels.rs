use super::*;

impl DrawingApp {
    pub(super) fn render_panels(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        zone_rects: [egui::Rect; 3],
        nav_height: f32,
        screen_rect: egui::Rect,
    ) -> [egui::Rect; 3] {
        let ctx = root_ui.ctx().clone();
        // Fenêtres ancrables : leur disposition est entièrement pilotée
        // par `DockLayout` (voir Affichage / Panneaux et aides).
        let mut panel_rects = self.docked_panel_rects(zone_rects);
        // Les panneaux passés en flottant ne sont plus dans les zones :
        // leur rectangle vient de `DockLayout::floating_rect`.
        for id in PanelId::ALL {
            if self
                .ui_layout
                .panel(id)
                .is_some_and(|panel| panel.zone == DockZone::Floating)
                && let Some(rect) = self.ui_layout.floating_rect(id, screen_rect)
            {
                panel_rects.insert(id, rect);
            }
        }
        for (id, rect) in &panel_rects {
            self.panel_rects.insert(*id, *rect);
        }

        // Le rendu des panneaux utilise une session de glisser explicite.
        // On la sort de `self` pour laisser les closures de contenu
        // emprunter `&mut self` sans conflit d'emprunt.
        let mut dock_renderer = std::mem::take(&mut self.dock_renderer);

        // Couleur : sélecteur HSV, saisies texte et nuancier dynamique.
        if let Some(rect) = panel_rects.get(&PanelId::Color).copied() {
            let zone = self
                .ui_layout
                .panel(PanelId::Color)
                .map(|panel| panel.zone)
                .unwrap_or(DockZone::Floating);
            let open = self
                .ui_layout
                .panel(PanelId::Color)
                .is_some_and(|panel| panel.open);
            dock_renderer.show_panel(
                root_ui,
                DockPanelSpec {
                    id: PanelId::Color,
                    rect,
                    zone,
                },
                open,
                |ui| self.color_panel(ui),
            );
        }

        // Réglages : symétrie, guides et options de l'outil actif.
        if let Some(rect) = panel_rects.get(&PanelId::Settings).copied() {
            let zone = self
                .ui_layout
                .panel(PanelId::Settings)
                .map(|panel| panel.zone)
                .unwrap_or(DockZone::Floating);
            let open = self
                .ui_layout
                .panel(PanelId::Settings)
                .is_some_and(|panel| panel.open);
            dock_renderer.show_panel(
                root_ui,
                DockPanelSpec {
                    id: PanelId::Settings,
                    rect,
                    zone,
                },
                open,
                |ui| {
                    ui.add_space(6.0);

                    // Symétrie : une seule liste déroulante, disponible quel que
                    // soit l'outil actif (le raccourci S reste opérationnel).
                    let mut symmetry_changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Symétrie :");
                        egui::ComboBox::from_id_salt("symmetry_mode")
                            .selected_text(self.symmetry_settings.mode.name())
                            .show_ui(ui, |ui| {
                                for mode in SymmetryMode::ALL {
                                    symmetry_changed |= ui
                                        .selectable_value(
                                            &mut self.symmetry_settings.mode,
                                            mode,
                                            mode.name(),
                                        )
                                        .clicked();
                                }
                            });
                    });
                    if symmetry_changed {
                        self.status_message = Some((
                            format!("Symétrie : {}", self.symmetry_settings.mode.name()),
                            Instant::now(),
                        ));
                    }
                    ui.checkbox(&mut self.show_symmetry_guides, "Guides de symetrie");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.grid_snap_enabled, "Aimanter grille");
                        ui.add(
                            egui::DragValue::new(&mut self.grid_snap_size)
                                .range(1..=256)
                                .speed(0.5)
                                .prefix("pas "),
                        );
                    });
                    ui.separator();

                    match self.active_tool {
                        ActiveTool::Brush => {
                            ui.label("Réglages complets du pinceau : fenêtre Pinceau.");
                            if ui.button("Ouvrir le panneau Pinceau").clicked()
                                && let Some(panel) = self.ui_layout.panel_mut(PanelId::Brush)
                            {
                                panel.open = true;
                                self.save_layout();
                            }
                        }
                        ActiveTool::Eraser => {
                            ui.heading("Réglages de la gomme");
                            ui.separator();

                            ui.label("Clic droit : taille du pinceau/gomme.");
                            ui.label("Dureté du contour :");
                            ui.add(
                                egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                    .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                            );

                            ui.add_space(8.0);
                            ui.label("Dynamique stylet S-Pen :");
                            ui.checkbox(
                                &mut self.brush_settings.pressure_size,
                                "Pression -> Taille",
                            );

                            ui.add_space(14.0);
                            ui.separator();
                            ui.label("La gomme efface directement la matière du calque actif sans altérer le fond.");
                        }
                        ActiveTool::Pan => {
                            ui.heading("Mode Déplacement");
                            ui.separator();

                            ui.label("Navigation active sur la toile.");
                            ui.add_space(8.0);
                            ui.label("- Cliquez et glissez sur la toile pour déplacer la vue.");
                            ui.label("- Utilisez la molette pour zoomer, Ctrl + molette pour déplacer la vue.");
                            ui.label(
                                "- Le clic molette permet aussi de naviguer à tout moment.",
                            );
                            ui.add_space(14.0);
                            if ui.button("Recentrer la vue").clicked() {
                                self.pan = [0.0, 0.0];
                                self.zoom = 0.65;
                            }
                        }
                        ActiveTool::Pipette => {
                            ui.heading("Outil Pipette");
                            ui.separator();

                            ui.label("Échantillonnage de couleur.");
                            ui.add_space(8.0);
                            ui.label("- Cliquez sur n'importe quelle zone de la toile pour prélever sa couleur exacte.");
                            ui.label(
                                "- Après prélèvement, le pinceau est automatiquement réactivé.",
                            );
                        }
                        ActiveTool::BucketFill => {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(18.0, 18.0),
                                    egui::Sense::hover(),
                                );
                                self.draw_icon(
                                    ui,
                                    Icon::PaintBucket,
                                    rect,
                                    egui::Color32::from_rgb(95, 175, 255),
                                );
                                ui.heading("Pot de peinture");
                            });
                            ui.separator();

                            ui.label("Tolérance de couleur :");
                            let mut tol_pct = self.flood_fill_settings.tolerance * 100.0;
                            if ui
                                .add(egui::Slider::new(&mut tol_pct, 0.0..=100.0).suffix("%"))
                                .changed()
                            {
                                self.flood_fill_settings.tolerance = tol_pct / 100.0;
                            }

                            ui.add_space(8.0);
                            ui.label("Adoucissement des bords (Feather) :");
                            let mut feat_pct = self.flood_fill_settings.feather * 100.0;
                            if ui
                                .add(egui::Slider::new(&mut feat_pct, 0.0..=20.0).suffix("%"))
                                .changed()
                            {
                                self.flood_fill_settings.feather = feat_pct / 100.0;
                            }

                            ui.add_space(8.0);
                            ui.label("Dilatation sous le trait (Expansion) :");
                            ui.add(
                                egui::Slider::new(
                                    &mut self.flood_fill_settings.expansion,
                                    0..=5,
                                )
                                .suffix(" px"),
                            );

                            ui.add_space(8.0);
                            ui.label("Opacité du remplissage :");
                            let mut opac_pct = self.flood_fill_settings.opacity * 100.0;
                            if ui
                                .add(egui::Slider::new(&mut opac_pct, 1.0..=100.0).suffix("%"))
                                .changed()
                            {
                                self.flood_fill_settings.opacity = opac_pct / 100.0;
                            }

                            ui.add_space(8.0);
                            ui.checkbox(
                                &mut self.flood_fill_settings.sample_all_layers,
                                "Échantillonner tous les calques",
                            );

                            ui.add_space(14.0);
                            ui.separator();
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(14.0, 14.0),
                                    egui::Sense::hover(),
                                );
                                self.draw_icon(
                                    ui,
                                    Icon::Settings,
                                    rect,
                                    egui::Color32::from_rgb(180, 190, 205),
                                );
                                ui.label("Astuces :");
                            });
                            ui.label("- L'expansion (1-2 px) évite les contours blancs autour du trait.");
                            ui.label("- L'adoucissement fusionne avec l'anti-aliasing.");
                            ui.label("- Si une sélection est active, le remplissage reste confiné à celle-ci.");
                        }
                        ActiveTool::RectSelection | ActiveTool::LassoSelection => {
                            let title = if self.active_tool == ActiveTool::RectSelection {
                                "Sélection Rectangle"
                            } else {
                                "Sélection Lasso"
                            };
                            ui.heading(title);
                            ui.separator();

                            ui.label("Mode d'opération booléenne :");
                            let is_replace =
                                self.selection_mode == crate::drawing::selection::SelectionMode::Replace;
                            let is_add =
                                self.selection_mode == crate::drawing::selection::SelectionMode::Add;
                            let is_sub = self.selection_mode
                                == crate::drawing::selection::SelectionMode::Subtract;

                            if ui
                                .selectable_label(is_replace, "Remplacer (Nouveau)")
                                .clicked()
                            {
                                self.selection_mode = crate::drawing::selection::SelectionMode::Replace;
                            }
                            if ui.selectable_label(is_add, "+ Ajouter (Union)").clicked() {
                                self.selection_mode = crate::drawing::selection::SelectionMode::Add;
                            }
                            if ui
                                .selectable_label(is_sub, "- Soustraire (Différence)")
                                .clicked()
                            {
                                self.selection_mode = crate::drawing::selection::SelectionMode::Subtract;
                            }

                            ui.add_space(12.0);
                            ui.separator();
                            ui.heading("Actions rapides");

                            if ui.button("Tout sélectionner (Ctrl+A)").clicked() {
                                self.execute_command(ShortcutAction::SelectAll, device, queue);
                            }
                            if ui.button("Tout désélectionner (Ctrl+D)").clicked() {
                                self.execute_command(ShortcutAction::Deselect, device, queue);
                            }
                            if ui.button("Inverser la sélection (Ctrl+I)").clicked() {
                                self.execute_command(ShortcutAction::InvertSelection, device, queue);
                            }
                            if ui.button("Supprimer pixels (Suppr)").clicked() {
                                self.execute_command(ShortcutAction::DeleteSelection, device, queue);
                            }

                            ui.add_space(8.0);
                            if ui.button("Transformer la sélection (T)").clicked() {
                                self.execute_command(ShortcutAction::Transform, device, queue);
                            }
                        }
                        ActiveTool::Transform => {
                            ui.heading("Transformation libre");
                            ui.separator();

                            if self.canvas.transform_session.is_active {
                                ui.label("Contrôles :");
                                if ui.button("Valider la transformation (Entrée)").clicked() {
                                    self.execute_command(ShortcutAction::CommitTransform, device, queue);
                                }
                                if ui.button("Annuler la transformation (Échap)").clicked() {
                                    self.cancel_transform(device, queue);
                                }

                                ui.add_space(10.0);
                                ui.separator();
                                ui.label("Symétries & Orientations :");
                                ui.horizontal(|ui| {
                                    if ui.button("Miroir H").clicked() {
                                        self.flip_transform(true);
                                    }
                                    if ui.button("Miroir V").clicked() {
                                        self.flip_transform(false);
                                    }
                                });
                                ui.horizontal(|ui| {
                                    if ui.button("-90 deg").clicked() {
                                        self.rotate_transform(-std::f32::consts::FRAC_PI_2);
                                    }
                                    if ui.button("+90 deg").clicked() {
                                        self.rotate_transform(std::f32::consts::FRAC_PI_2);
                                    }
                                });

                                ui.add_space(8.0);
                                let mut deg = self.canvas.transform_session.angle.to_degrees();
                                ui.label("Angle précis :");
                                if ui
                                    .add(
                                        egui::Slider::new(&mut deg, -180.0..=180.0)
                                            .suffix(" deg"),
                                    )
                                    .changed()
                                {
                                    self.set_transform_angle(deg.to_radians());
                                }
                            } else {
                                ui.label("Aucune transformation en cours.");
                                ui.add_space(8.0);
                                if ui.button("Commencer la transformation").clicked() {
                                    self.execute_command(ShortcutAction::Transform, device, queue);
                                }
                            }
                        }
                        ActiveTool::Line | ActiveTool::Rectangle | ActiveTool::Ellipse => {
                            ui.heading(format!(
                                "Outil {}",
                                self.active_shape_kind()
                                    .map_or("?", |k| k.name())
                                    .to_lowercase()
                            ));
                            ui.separator();

                            if self.active_tool == ActiveTool::Line {
                                ui.label("Clic : ajouter un sommet. Glisser : tracer le premier segment.");
                                ui.label("Double-clic ou Entrée : valider. Échap : annuler.");
                            } else {
                                ui.label(
                                    "Cliquez et glissez sur la toile pour tracer la forme.",
                                );
                                ui.label(
                                    "Le tracé est validé au relâchement et annulable (Ctrl+Z).",
                                );
                            }
                            ui.label("Maj : carré/cercle. Alt : tracer depuis le centre. Maj+Alt : les deux.");
                            ui.add_space(8.0);

                            ui.checkbox(&mut self.shape_settings.filled, "Remplir la forme");
                            if !self.shape_settings.filled {
                                ui.label("Épaisseur du contour :");
                                ui.add(
                                    egui::Slider::new(
                                        &mut self.shape_settings.stroke_width,
                                        0.5..=64.0,
                                    )
                                    .suffix(" px"),
                                );
                                if self.active_tool == ActiveTool::Line {
                                    ui.horizontal(|ui| {
                                        ui.label("Extrémité :");
                                        egui::ComboBox::from_id_salt("line_cap")
                                            .selected_text(self.shape_settings.line_cap.name())
                                            .show_ui(ui, |ui| {
                                                for cap in LineCap::ALL {
                                                    ui.selectable_value(
                                                        &mut self.shape_settings.line_cap,
                                                        cap,
                                                        cap.name(),
                                                    );
                                                }
                                            });
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label("Jonction :");
                                        egui::ComboBox::from_id_salt("line_join")
                                            .selected_text(self.shape_settings.line_join.name())
                                            .show_ui(ui, |ui| {
                                                for join in LineJoin::ALL {
                                                    ui.selectable_value(
                                                        &mut self.shape_settings.line_join,
                                                        join,
                                                        join.name(),
                                                    );
                                                }
                                            });
                                    });
                                }
                            }

                            ui.add_space(8.0);
                            ui.label("Touche S : faire défiler les modes de symétrie.");
                        }
                    }
                },
            );
        }

        // Pinceau : fenêtre ancrable distincte du popup rapide (clic droit).
        if let Some(rect) = panel_rects.get(&PanelId::Brush).copied() {
            let zone = self
                .ui_layout
                .panel(PanelId::Brush)
                .map(|panel| panel.zone)
                .unwrap_or(DockZone::Floating);
            let open = self
                .ui_layout
                .panel(PanelId::Brush)
                .is_some_and(|panel| panel.open);
            dock_renderer.show_panel(
                root_ui,
                DockPanelSpec {
                    id: PanelId::Brush,
                    rect,
                    zone,
                },
                open,
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("brush_panel_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.label("Type de pinceau :");
                            ui.horizontal_wrapped(|ui| {
                                let presets = [
                                    BrushType::Standard,
                                    BrushType::Pencil,
                                    BrushType::InkPen,
                                    BrushType::Airbrush,
                                    BrushType::Marker,
                                ];
                                for preset in presets {
                                    let selected = self.brush_settings.brush_type == preset;
                                    if ui.selectable_label(selected, preset.name()).clicked() {
                                        preset.apply_preset(&mut self.brush_settings);
                                        self.status_message = Some((
                                            format!("Pinceau sélectionné : {}", preset.name()),
                                            Instant::now(),
                                        ));
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.label("Taille (diamètre) :");
                            ui.add(
                                egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                                    .logarithmic(true)
                                    .suffix(" px"),
                            );
                            ui.separator();
                            ui.label("Opacité :");
                            ui.add(
                                egui::Slider::new(&mut self.brush_settings.opacity, 0.01..=1.0)
                                    .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                            );
                            ui.label("Dureté du contour :");
                            ui.add(
                                egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                    .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                            );
                            ui.label("Stabilisation du tracé :");
                            ui.add(
                                egui::Slider::new(
                                    &mut self.brush_settings.stabilization,
                                    0.0..=1.0,
                                )
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                            );
                            ui.add_space(8.0);
                            ui.label("Dynamique stylet S-Pen :");
                            ui.checkbox(
                                &mut self.brush_settings.pressure_size,
                                "Pression -> Taille",
                            );
                            ui.checkbox(
                                &mut self.brush_settings.pressure_opacity,
                                "Pression -> Opacité",
                            );
                            ui.collapsing("Inclinaison Stylet (Tilt S-Pen)", |ui| {
                                ui.horizontal(|ui| {
                                    ui.label("Tilt X :");
                                    ui.add(egui::Slider::new(
                                        &mut self.current_tilt[0],
                                        -1.0..=1.0,
                                    ));
                                });
                                ui.horizontal(|ui| {
                                    ui.label("Tilt Y :");
                                    ui.add(egui::Slider::new(
                                        &mut self.current_tilt[1],
                                        -1.0..=1.0,
                                    ));
                                });
                            });
                            ui.label("Clic droit sur la toile : réglages rapides.");
                        });
                },
            );
        }

        // Calques : panneau ancrable, flottant ou dans une zone latérale/basse.
        if let Some(rect) = panel_rects.get(&PanelId::Layers).copied() {
            let zone = self
                .ui_layout
                .panel(PanelId::Layers)
                .map(|panel| panel.zone)
                .unwrap_or(DockZone::Floating);
            let open = self
                .ui_layout
                .panel(PanelId::Layers)
                .is_some_and(|panel| panel.open);
            dock_renderer.show_panel(
                root_ui,
                DockPanelSpec {
                    id: PanelId::Layers,
                    rect,
                    zone,
                },
                open,
                |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.heading("Calques");
                        ui.label(format!("{}", self.canvas.layers.len()));
                    });
                    ui.label("Double-clic sur un nom pour le renommer.");
                    ui.separator();

                    let active = self.canvas.active_layer;
                    let num_layers = self.canvas.layers.len();
                    let icon_atlas = self.icon_texture.clone();
                    let thumbnails = self.thumbnails.textures.clone();
                    let selected_indices = self.canvas.selected_layer_indices();
                    let can_delete =
                        num_layers > 1 && selected_indices.iter().any(|idx| *idx > 0);
                    let can_up = selected_indices
                        .iter()
                        .any(|idx| *idx > 0 && *idx + 1 < num_layers);
                    let can_down = selected_indices.iter().any(|idx| *idx > 1);
                    let mut merge_down = false;
                    let mut flatten = false;
                    let mut clear_active = false;
                    let mut move_up_idx = None;
                    let mut move_down_idx = None;
                    let mut blend_mode_change = None;
                    let mut opacity_change = None;
                    let mut visibility_change = Vec::new();
                    let mut layer_selection_change = None;
                    let mut clip_toggle_idx = None;
                    let mut alpha_lock_change = None;
                    let mut mask_edit_change = None;
                    let mut rename_change = None;
                    let mut renaming = self.renaming_layer.take();
                    let mask_editing_idx = self.canvas.mask_edit_target();

                    ui.horizontal(|ui| {
                        if let Some(atlas) = &icon_atlas {
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::AddLayer,
                                "Nouveau calque",
                                false,
                                true,
                            ) {
                                self.add_new_layer(device, queue);
                            }
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::DuplicateLayer,
                                "Dupliquer le calque actif",
                                false,
                                true,
                            ) {
                                self.duplicate_active_layer(device, queue);
                            }
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::DeleteLayer,
                                "Supprimer les calques selectionnés",
                                false,
                                can_delete,
                            ) {
                                self.remove_selected_layers();
                            }
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::ClearLayer,
                                "Effacer les calques selectionnés",
                                false,
                                true,
                            ) {
                                clear_active = true;
                            }
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::LayerUp,
                                "Monter les calques selectionnés",
                                false,
                                can_up,
                            ) {
                                move_up_idx = Some(active);
                            }
                            if icon_button_from_atlas(
                                ui,
                                atlas,
                                Icon::LayerDown,
                                "Descendre les calques selectionnés",
                                false,
                                can_down,
                            ) {
                                move_down_idx = Some(active);
                            }
                        }
                        if ui
                            .button("Fusionner")
                            .on_hover_text("Fusionner vers le calque inferieur")
                            .clicked()
                        {
                            merge_down = true;
                        }
                        if ui.button("Aplatir").clicked() {
                            flatten = true;
                        }
                    });

                    if let Some(layer) = self.layer_controls(active) {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Mode");
                            let mut current_mode = layer.blend_mode;
                            egui::ComboBox::from_id_salt(format!("blend_mode_{}", layer.id))
                                .selected_text(current_mode.as_str())
                                .show_ui(ui, |ui| {
                                    for mode in BlendMode::ALL {
                                        if ui
                                            .selectable_value(
                                                &mut current_mode,
                                                mode,
                                                mode.as_str(),
                                            )
                                            .changed()
                                        {
                                            blend_mode_change =
                                                Some((active, layer.blend_mode, current_mode));
                                        }
                                    }
                                });
                            ui.label("Opacite");
                            let mut op = layer.opacity;
                            let slider_resp =
                                ui.add(egui::Slider::new(&mut op, 0.0..=1.0).custom_formatter(
                                    |value, _| format!("{:.0} %", value * 100.0),
                                ));
                            if slider_resp.drag_started() {
                                self.slider_initial_opacity = Some((active, layer.opacity));
                            }
                            if slider_resp.changed() {
                                let old_op = self
                                    .slider_initial_opacity
                                    .filter(|(idx, _)| *idx == active)
                                    .map(|(_, value)| value)
                                    .unwrap_or(layer.opacity);
                                self.slider_initial_opacity = Some((active, old_op));
                                self.preview_layer_opacity(queue, active, op);
                            }
                            let committed = slider_resp.drag_stopped()
                                || (slider_resp.changed() && !slider_resp.dragged());
                            if committed
                                && let Some((idx, old_op)) = self.slider_initial_opacity.take()
                                && idx == active
                                && (old_op - op).abs() > 1e-4
                            {
                                opacity_change = Some((idx, old_op, op));
                            }
                        });
                        ui.horizontal(|ui| {
                            let visible = layer.visible;
                            if let Some(atlas) = &icon_atlas {
                                let icon = if visible { Icon::Eye } else { Icon::EyeOff };
                                if icon_button_from_atlas(
                                    ui,
                                    atlas,
                                    icon,
                                    "Afficher ou masquer le calque",
                                    false,
                                    true,
                                ) {
                                    visibility_change.push((active, visible, !visible));
                                }
                            }

                            let locked = layer.alpha_locked;
                            if ui
                                .add(egui::Button::new("A").selected(locked))
                                .on_hover_text("Verrouiller l'alpha existant")
                                .clicked()
                            {
                                alpha_lock_change = Some((active, !locked));
                            }
                            let clipping = layer.clipping;
                            if ui
                                .add(egui::Button::new("C").selected(clipping))
                                .on_hover_text("Ecreter avec le calque inferieur direct")
                                .clicked()
                            {
                                clip_toggle_idx = Some(active);
                            }
                            let has_mask = layer.has_mask;
                            let is_editing = mask_editing_idx == Some(active);
                            if ui
                                .add_enabled(
                                    has_mask || !is_editing,
                                    egui::Button::new("M").selected(is_editing),
                                )
                                .on_hover_text("Ajouter ou editer le masque 8 bits")
                                .clicked()
                            {
                                mask_edit_change = Some((active, !is_editing));
                            }
                        });
                    }
                    ui.separator();

                    let list_height = (ui.available_height() - 160.0).clamp(120.0, 360.0);
                    egui::ScrollArea::vertical()
                    .id_salt("layers_list_scroll")
                    .auto_shrink([false, false])
                    .max_height(list_height)
                    .show(ui, |ui| {
                        for idx in (0..num_layers).rev() {
                            let is_selected = self.canvas.is_layer_selected(idx);
                            let is_background = idx == 0;
                            let layer = &self.canvas.layers[idx];

                            ui.horizontal(|ui| {
                                paint_thumbnail(ui, thumbnails.get(&layer.id));

                                if let Some(atlas) = &icon_atlas {
                                    let icon = if layer.visible {
                                        Icon::Eye
                                    } else {
                                        Icon::EyeOff
                                    };
                                    if icon_button_from_atlas(
                                        ui,
                                        atlas,
                                        icon,
                                        "Afficher ou masquer le calque",
                                        false,
                                        true,
                                    ) {
                                        if self.canvas.is_layer_selected(idx) {
                                            for other in self.canvas.selected_layer_indices() {
                                                let old = self.canvas.layers[other].visible;
                                                visibility_change.push((other, old, !old));
                                            }
                                        } else {
                                            visibility_change
                                                .push((idx, layer.visible, !layer.visible));
                                        }
                                    }
                                }

                                let is_renaming =
                                    renaming.as_ref().is_some_and(|(target, _)| *target == idx);
                                if is_renaming {
                                    if let Some((_, name)) = renaming.as_mut() {
                                        let response = ui.text_edit_singleline(name);
                                        let commit = is_committed(&response, ui);
                                        let cancel = ui.input(|input| {
                                            input.key_pressed(egui::Key::Escape)
                                        });
                                        if commit {
                                            rename_change = Some((idx, name.clone()));
                                        }
                                        if commit || cancel {
                                            renaming = None;
                                        }
                                    }
                                } else {
                                    let display_title = if is_background {
                                        format!("{} (Fond)", layer.name)
                                    } else {
                                        layer.name.clone()
                                    };
                                    let (shift_held, alt_held) = ui.input(|input| {
                                        (input.modifiers.shift, input.modifiers.alt)
                                    });
                                    let response = ui
                                        .selectable_label(is_selected, display_title)
                                        .on_hover_text(
                                            "Maj+clic : ajouter/retirer de la selection. Alt+clic : ecretrage",
                                        );
                                    if response.clicked() {
                                        if alt_held && !is_background {
                                            clip_toggle_idx = Some(idx);
                                        } else {
                                            layer_selection_change = Some((idx, shift_held));
                                        }
                                    }
                                    if response.double_clicked() {
                                        renaming = Some((idx, layer.name.clone()));
                                    }
                                }

                                if layer.alpha_locked {
                                    ui.label(
                                        egui::RichText::new("A")
                                            .small()
                                            .color(egui::Color32::from_rgb(255, 192, 92)),
                                    )
                                    .on_hover_text("Alpha verrouille");
                                }
                                if layer.clipping {
                                    ui.label(
                                        egui::RichText::new("C")
                                            .small()
                                            .color(egui::Color32::from_rgb(120, 200, 255)),
                                    )
                                    .on_hover_text("Ecritage vers le bas");
                                }
                                if layer.mask_cpu.is_some() {
                                    let badge = if mask_editing_idx == Some(idx) {
                                        egui::RichText::new("M*")
                                            .small()
                                            .color(egui::Color32::from_rgb(180, 140, 255))
                                    } else {
                                        egui::RichText::new("M")
                                            .small()
                                            .color(egui::Color32::from_rgb(150, 150, 170))
                                    };
                                    ui.label(badge).on_hover_text("Masque 8 bits");
                                }

                                if !is_background && let Some(atlas) = &icon_atlas {
                                    if icon_button_from_atlas(
                                        ui,
                                        atlas,
                                        Icon::LayerUp,
                                        "Monter le calque",
                                        false,
                                        idx + 1 < num_layers,
                                    ) {
                                        move_up_idx = Some(idx);
                                    }
                                    if icon_button_from_atlas(
                                        ui,
                                        atlas,
                                        Icon::LayerDown,
                                        "Descendre le calque",
                                        false,
                                        idx > 1,
                                    ) {
                                        move_down_idx = Some(idx);
                                    }
                                }
                            });
                        }
                    });

                    if let Some((idx, additive)) = layer_selection_change {
                        self.select_layer(idx, additive);
                    }
                    self.apply_layer_visibility(visibility_change);
                    if move_up_idx.is_some() {
                        self.move_selected_layers(true);
                    }
                    if move_down_idx.is_some() {
                        self.move_selected_layers(false);
                    }
                    self.renaming_layer = renaming;
                    if let Some((idx, new_name)) = rename_change {
                        self.rename_layer(idx, new_name);
                    }
                    if let Some((idx, old_mode, new_mode)) = blend_mode_change {
                        self.change_layer_blend(queue, idx, old_mode, new_mode);
                    }
                    if let Some((idx, old_op, new_op)) = opacity_change {
                        self.commit_layer_opacity(idx, old_op, new_op);
                    }
                    if let Some(idx) = clip_toggle_idx {
                        self.toggle_clipping_for_selected(queue, idx);
                    }
                    if let Some((_, locked)) = alpha_lock_change {
                        self.set_alpha_lock_for_selected(locked);
                    }
                    if let Some((idx, enabled)) = mask_edit_change {
                        self.edit_layer_mask(device, queue, idx, enabled);
                    }
                    if merge_down {
                        self.merge_active_layer_down(device, queue);
                    }
                    if flatten {
                        self.flatten_layers(device, queue);
                    }
                    if clear_active {
                        self.clear_selected_layers(device, queue);
                    }

                    ui.add_space(10.0);
                    ui.separator();

                    // Historique visible : 100 actions max, cliquables pour sauter
                    // directement à l'état correspondant (undo ou redo). La zone
                    // de défilement occupe toute la hauteur restante du panneau.
                    ui.add_space(14.0);
                    ui.separator();
                    ui.heading("Historique");
                    let current_state = self.canvas.history_current_index();
                    let entries = self.canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
                    let total_states = self.canvas.history_state_count();
                    let history_atlas = self.icon_texture.clone();
                    let mut jump_target = None;
                    ui.label(format!("État {current_state} / {total_states}"));
                    egui::ScrollArea::vertical()
                        .id_salt("history_scroll")
                        .auto_shrink([false, false])
                        .min_scrolled_height(120.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if let Some(atlas) = &history_atlas {
                                    ui.add(
                                        egui::Image::new(atlas)
                                            .uv(Icon::NewFile.uv())
                                            .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                            .tint(egui::Color32::from_rgb(176, 184, 200)),
                                    );
                                }
                                if ui
                                    .add(
                                        egui::Button::new("État initial")
                                            .selected(current_state == 0)
                                            .min_size(egui::vec2(160.0, 22.0)),
                                    )
                                    .clicked()
                                    && current_state != 0
                                {
                                    jump_target = Some(0);
                                }
                            });
                            for entry in entries {
                                ui.horizontal(|ui| {
                                    if let Some(atlas) = &history_atlas {
                                        ui.add(
                                            egui::Image::new(atlas)
                                                .uv(entry.icon.uv())
                                                .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                                .tint(egui::Color32::from_rgb(176, 184, 200)),
                                        );
                                    }
                                    let prefix = if entry.is_redo { "R: " } else { "U: " };
                                    let label = format!("{prefix}{}", entry.label);
                                    if ui
                                        .add(
                                            egui::Button::new(label)
                                                .selected(entry.state_index == current_state)
                                                .min_size(egui::vec2(160.0, 22.0)),
                                        )
                                        .on_hover_text(format!(
                                            "Aller à l'état {} ({} action{})",
                                            entry.state_index,
                                            entry.state_index,
                                            if entry.state_index > 1 { "s" } else { "" }
                                        ))
                                        .clicked()
                                        && entry.state_index != current_state
                                    {
                                        jump_target = Some(entry.state_index);
                                    }
                                });
                            }
                        });
                    if let Some(target) = jump_target {
                        self.jump_history(device, queue, target);
                    }
                },
            );
        }

        // Glisser-déposer : une fenêtre déplacée change de zone à la
        // libération du bouton. L'aperçu suit le pointeur pendant le drag.
        // Aperçu de la zone cible pendant un glisser. Le rectangle fantôme
        // est dessiné par `DockRenderer`; seule la zone est surlignée ici,
        // avec les rectangles de l'image courante.
        if let Some((_, pointer, _)) = dock_renderer.active_drag() {
            let zone = self
                .ui_layout
                .drop_zone(pointer, screen_rect, nav_height, TOOL_DOCK_WIDTH);
            let preview_rect = match zone {
                DockZone::Left => zone_rects[0],
                DockZone::Right => zone_rects[1],
                DockZone::Bottom => zone_rects[2],
                DockZone::Floating => screen_rect,
            };
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("dock_drop_preview"),
            ));
            painter.rect_filled(
                preview_rect,
                4.0,
                egui::Color32::from_rgba_premultiplied(70, 130, 230, 45),
            );
            painter.rect_stroke(
                preview_rect,
                4.0,
                egui::Stroke::new(2.0, egui::Color32::from_rgb(90, 160, 255)),
                egui::StrokeKind::Inside,
            );
        }

        let events = dock_renderer.take_events();
        self.dock_renderer = dock_renderer;
        self.apply_dock_events(events, screen_rect, nav_height, TOOL_DOCK_WIDTH);

        // Poignées de redimensionnement des zones ancrées.
        let mut pending_resize = Vec::new();
        for (zone, handle_rect) in [
            (DockZone::Left, zone_rects[0]),
            (DockZone::Right, zone_rects[1]),
            (DockZone::Bottom, zone_rects[2]),
        ] {
            let has_panel = self
                .ui_layout
                .panels_in_zone(zone)
                .iter()
                .any(|id| self.ui_layout.panel(*id).is_some_and(|p| p.open));
            if !has_panel || !handle_rect.is_positive() {
                continue;
            }
            let handle = if zone == DockZone::Bottom {
                egui::Rect::from_min_max(
                    egui::pos2(handle_rect.left(), handle_rect.top() - 4.0),
                    egui::pos2(handle_rect.right(), handle_rect.top() + 2.0),
                )
            } else {
                let edge = if zone == DockZone::Left {
                    handle_rect.right()
                } else {
                    handle_rect.left()
                };
                egui::Rect::from_min_max(
                    egui::pos2(edge - 3.0, handle_rect.top()),
                    egui::pos2(edge + 3.0, handle_rect.bottom()),
                )
            };
            let id = egui::Id::unique(("dock_resize", zone.as_str()));
            let response = egui::Area::new(id)
                .fixed_pos(handle.min)
                .movable(false)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    let (rect, _) = ui.allocate_exact_size(handle.size(), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        2.0,
                        egui::Color32::from_rgba_premultiplied(90, 150, 235, 120),
                    );
                });
            if let Some((pos, _)) =
                self.dock_renderer
                    .resize_pointer(&ctx, response.response.layer_id, id, handle)
            {
                let size = match zone {
                    DockZone::Left => pos.x - handle_rect.left(),
                    DockZone::Right => handle_rect.right() - pos.x,
                    DockZone::Bottom => handle_rect.bottom() - pos.y,
                    DockZone::Floating => 0.0,
                };
                pending_resize.push((zone, size));
            }
        }
        if !pending_resize.is_empty() {
            for (zone, size) in pending_resize {
                self.ui_layout.resize_zone(zone, size);
            }
            self.save_layout();
        }

        // Rafraîchit les zones après un éventuel dépôt/redimensionnement.
        self.ui_layout.zone_rects(
            screen_rect,
            nav_height,
            TOOL_DOCK_WIDTH,
            egui::vec2(320.0, 240.0),
        )
    }
}
