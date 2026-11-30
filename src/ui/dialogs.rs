use super::*;

impl DrawingApp {
    pub(super) fn render_dialogs(
        &mut self,
        root_ui: &mut egui::Ui,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) {
        // Modal de configuration de la taille de la toile (R5)
        if self.canvas_dialog.is_open {
            let mut close_dialog = false;
            let mut confirm_dialog = false;
            let title = match self.canvas_dialog.context {
                CanvasDialogContext::NewProject => "Nouveau projet - Dimensions de la toile",
                CanvasDialogContext::ResizeCanvas => "Redimensionner la toile",
            };

            let modal_response =
                egui::Modal::new(egui::Id::unique("canvas_size_modal")).show(root_ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    ui.heading(title);
                    ui.add_space(8.0);

                    ui.label("Préconfigurations :");
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Fhd1080p,
                                "1080p (1920x1080)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Fhd1080p);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Uhd4k,
                                "4K (3840x2160)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Uhd4k);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Square1080,
                                "Carré (1080x1080)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Square1080);
                        }
                        if ui
                            .selectable_label(
                                self.canvas_dialog.selected_preset == CanvasPreset::Square2048,
                                "Carré 2K (2048x2048)",
                            )
                            .clicked()
                        {
                            self.canvas_dialog.set_preset(CanvasPreset::Square2048);
                        }
                    });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("Largeur :");
                        let w_resp = ui.text_edit_singleline(&mut self.canvas_dialog.width_input);
                        if w_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label("px");
                    });

                    ui.horizontal(|ui| {
                        ui.label("Hauteur :");
                        let h_resp = ui.text_edit_singleline(&mut self.canvas_dialog.height_input);
                        if h_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label("px");
                    });

                    if let Some(err) = &self.canvas_dialog.error_message {
                        ui.add_space(4.0);
                        ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err);
                    }

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .button(egui::RichText::new("Confirmer").strong())
                            .clicked()
                        {
                            confirm_dialog = true;
                        }
                        if ui.button("Annuler").clicked() {
                            close_dialog = true;
                        }
                    });
                });
            if modal_response.should_close() {
                close_dialog = true;
            }

            if confirm_dialog {
                let _ = self.confirm_canvas_dialog(device, queue);
            }
            if close_dialog {
                self.canvas_dialog.is_open = false;
            }
        }

        // Modale de personnalisation des raccourcis : capture de la prochaine touche.
        if self.shortcut_dialog.open {
            let capturing_action = self.shortcut_dialog.capturing;
            let events: Vec<(egui::Key, egui::Modifiers)> = if capturing_action.is_some() {
                root_ui.ctx().input(|i| {
                    i.events
                        .iter()
                        .filter_map(|event| match event {
                            egui::Event::Key {
                                key,
                                pressed: true,
                                repeat: false,
                                modifiers,
                                ..
                            } => Some((*key, *modifiers)),
                            _ => None,
                        })
                        .collect()
                })
            } else {
                Vec::new()
            };

            let mut close_shortcuts = false;
            let response =
                egui::Modal::new(egui::Id::unique("shortcuts_modal")).show(root_ui.ctx(), |ui| {
                    ui.set_width(520.0);
                    ui.set_max_height(
                        ui.input(|i| {
                            i.raw
                                .screen_rect
                                .map_or(ui.clip_rect().height(), |r| r.height())
                        }) - 80.0,
                    );
                    ui.heading("Raccourcis personnalisables");
                    ui.separator();

                    if let (Some(action), Some((key, modifiers))) =
                        (capturing_action, events.first())
                    {
                        if *key == egui::Key::Escape
                            && !modifiers.ctrl
                            && !modifiers.shift
                            && !modifiers.alt
                        {
                            self.shortcut_dialog.capturing = None;
                            self.shortcut_dialog.message = Some("Capture annulée.".to_string());
                        } else {
                            let shortcut = crate::shortcuts::Shortcut::from_egui(*key, modifiers);
                            let reserved = shortcut.is_reserved()
                                || ShortcutKey::from_egui(*key).as_str() == "Alt";
                            if reserved {
                                self.shortcut_dialog.message =
                                    Some("Tab et Alt sont réservés au niveau fenêtre.".to_string());
                            } else if let Some(conflict) =
                                self.shortcuts.conflict_with(action, &shortcut)
                            {
                                self.shortcut_dialog.message =
                                    Some(format!("Conflit avec \"{}\".", conflict.label()));
                            } else if let Err(conflict) = self.shortcuts.set(action, shortcut) {
                                self.shortcut_dialog.message =
                                    Some(format!("Conflit avec \"{}\".", conflict.label()));
                            } else {
                                match self.save_shortcuts() {
                                    Ok(()) => {
                                        self.shortcut_dialog.message = Some(format!(
                                            "Raccourci enregistré pour \"{}\".",
                                            action.label()
                                        ))
                                    }
                                    Err(error) => self.shortcut_dialog.message = Some(error),
                                }
                                self.shortcut_dialog.capturing = None;
                            }
                        }
                    }

                    if let Some(message) = &self.shortcut_dialog.message {
                        ui.label(
                            egui::RichText::new(message)
                                .color(egui::Color32::from_rgb(255, 205, 90)),
                        );
                    }

                    if let Some(action) = capturing_action {
                        ui.label(format!(
                            "Appuyez sur une touche pour \"{}\" (Échap pour annuler)...",
                            action.label()
                        ));
                    }

                    egui::ScrollArea::vertical()
                        .max_height(360.0)
                        .show(ui, |ui| {
                            egui::Grid::new("shortcut_bindings_grid")
                                .num_columns(2)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    for action in ShortcutAction::ALL {
                                        let binding = self
                                            .shortcuts
                                            .shortcut(action)
                                            .map_or_else(|| "-".to_string(), |s| s.label());
                                        ui.label(action.label());
                                        let button = egui::Button::new(binding).selected(
                                            self.shortcut_dialog.capturing == Some(action),
                                        );
                                        if ui.add(button).clicked() {
                                            self.shortcut_dialog.capturing = Some(action);
                                            self.shortcut_dialog.message = None;
                                        }
                                        ui.end_row();
                                    }
                                });
                        });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Réinitialiser").clicked() {
                            self.shortcuts.reset();
                            let _ = self.save_shortcuts();
                            self.shortcut_dialog.capturing = None;
                            self.shortcut_dialog.message =
                                Some("Valeurs par défaut restaurées.".to_string());
                        }
                        if ui.button("Fermer").clicked() {
                            close_shortcuts = true;
                        }
                    });
                });
            if response.should_close() {
                close_shortcuts = true;
            }
            if close_shortcuts {
                self.shortcut_dialog.open = false;
                self.shortcut_dialog.capturing = None;
                self.shortcut_dialog.message = None;
            }
        }

        // Écran d'accueil et historique des projets récents (R6)
        if self.show_welcome_screen {
            let mut close_welcome = false;
            let mut open_new = false;
            let mut load_path: Option<std::path::PathBuf> = None;

            let welcome_response = egui::Modal::new(egui::Id::unique("welcome_screen_modal")).show(
                root_ui.ctx(),
                |ui| {
                    ui.set_width(540.0);

                    ui.horizontal(|ui| {
                        if let Some(logo) = &self.logo_texture {
                            ui.add(
                                egui::Image::new(logo).fit_to_exact_size(egui::vec2(52.0, 52.0)),
                            );
                            ui.add_space(8.0);
                        }
                        ui.vertical(|ui| {
                            ui.heading("Logiciel de Dessin");
                            ui.label(
                                egui::RichText::new(
                                    "Atelier de création numérique professionnel en Rust",
                                )
                                .weak(),
                            );
                        });
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        if ui
                            .button(egui::RichText::new("Nouveau projet...").strong())
                            .clicked()
                        {
                            open_new = true;
                        }
                        if ui.button("Ouvrir un projet (.agd)").clicked() {
                            self.file_dialog.open(
                                FileDialogKind::OpenAgd,
                                self.current_project_path.as_deref(),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Continuer vers la toile").clicked() {
                                close_welcome = true;
                            }
                        });
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);

                    ui.heading("Projets récents");
                    ui.add_space(4.0);

                    let recent_list = self.recent_store.get_metadata_list();
                    if recent_list.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new("Aucun projet récent enregistré.")
                                .italics()
                                .weak(),
                        );
                        ui.add_space(10.0);
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                for meta in recent_list {
                                    ui.group(|ui| {
                                        ui.horizontal(|ui| {
                                            let filename = meta
                                                .path
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| meta.path.display().to_string());

                                            if ui.button(&filename).clicked() {
                                                load_path = Some(meta.path.clone());
                                            }

                                            ui.label(format!(
                                                "{} x {} px",
                                                meta.width, meta.height
                                            ));
                                            ui.label(format_file_size(meta.file_size_bytes));
                                            ui.label(format_modified(meta.modified));
                                        });
                                        ui.label(
                                            egui::RichText::new(meta.path.display().to_string())
                                                .small()
                                                .weak(),
                                        );
                                    });
                                }
                            });
                    }
                },
            );

            if welcome_response.should_close() {
                close_welcome = true;
            }

            if open_new {
                self.open_new_project_dialog();
            }
            if let Some(p) = load_path {
                self.pending_path = Some(p);
                self.request_open_project(device, queue);
            }
            if close_welcome {
                self.show_welcome_screen = false;
            }
        }

        if self.dirty_confirm_open {
            let mut discard = false;
            let mut save = false;
            let mut cancel = false;
            let response = egui::Modal::new(egui::Id::NULL.with("dirty_document_confirmation"))
                .show(root_ui.ctx(), |ui| {
                    ui.heading("Modifications non enregistrées");
                    ui.add_space(6.0);
                    ui.label("Le document courant contient des modifications. Que faire ?");
                    ui.add_space(10.0);
                    if ui.button("Enregistrer puis continuer").clicked() {
                        save = true;
                    }
                    if ui.button("Ignorer les modifications").clicked() {
                        discard = true;
                    }
                    if ui.button("Annuler").clicked() {
                        cancel = true;
                    }
                });
            if response.should_close() {
                cancel = true;
            }
            if cancel {
                self.dirty_confirm_open = false;
                self.pending_action = None;
                self.pending_path = None;
                self.save_follow_up = None;
            } else if save {
                self.dirty_confirm_open = false;
                self.save_follow_up = self.pending_action.take();
                self.file_dialog.open(
                    FileDialogKind::SaveAgd,
                    self.current_project_path.as_deref(),
                );
            } else if discard {
                self.dirty_confirm_open = false;
                if let Some(action) = self.pending_action.take() {
                    self.execute_pending_action(action, device, queue);
                }
            }
        }

        // Récupération d'un autosave plus récent que le dernier .agd (démarrage).
        if self.recovery_candidate.is_some() {
            let recovery_atlas = self.icon_texture.clone();
            let autosave_display = self
                .recovery_candidate
                .as_ref()
                .map(|c| c.autosave_path.display().to_string())
                .unwrap_or_default();
            let mut recover = false;
            let mut dismiss = false;
            let response =
                egui::Modal::new(egui::Id::unique("autosave_recovery_modal")).show(
                    root_ui.ctx(),
                    |ui| {
                        ui.set_width(460.0);
                        ui.horizontal(|ui| {
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Save.uv())
                                        .fit_to_exact_size(egui::vec2(26.0, 26.0))
                                        .tint(egui::Color32::from_rgb(95, 190, 255)),
                                );
                            }
                            ui.heading("Récupérer l'autosave ?");
                        });
                        ui.add_space(8.0);
                        ui.label(format!(
                            "Une sauvegarde de secours a été détectée : {autosave_display}"
                        ));
                        ui.label(
                            "Calques, masques et écrêtage seront restaurés. Le document restera à enregistrer explicitement.",
                        );
                        if self.recovery_candidate.as_ref().is_some_and(|candidate| candidate.project_path.is_none()) {
                            ui.label("Cette sauvegarde sera ouverte comme brouillon. Choisissez sa destination lors de l'enregistrement.");
                        }
                        if let Some(error) = &self.recovery_error {
                            ui.colored_label(egui::Color32::LIGHT_RED, error);
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Validate.uv())
                                        .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                        .tint(egui::Color32::from_rgb(80, 200, 120)),
                                );
                            }
                            if ui.button(egui::RichText::new("Récupérer").strong()).clicked() {
                                recover = true;
                            }
                            ui.add_space(8.0);
                            if let Some(atlas) = &recovery_atlas {
                                ui.add(
                                    egui::Image::new(atlas)
                                        .uv(Icon::Cancel.uv())
                                        .fit_to_exact_size(egui::vec2(18.0, 18.0))
                                        .tint(egui::Color32::from_rgb(200, 110, 110)),
                                );
                            }
                            if ui.button("Ignorer").clicked() {
                                dismiss = true;
                            }
                        });
                    },
                );
            if response.should_close() {
                dismiss = true;
            }
            if recover {
                self.accept_recovery(device, queue);
            } else if dismiss {
                self.dismiss_recovery();
            }
        }

        match self.file_dialog.show(root_ui.ctx()) {
            FileDialogAction::Open(path) => {
                let _ = self.load_agd(device, queue, &path);
            }
            FileDialogAction::Save(path) => self.save_agd(device, queue, &path),
            FileDialogAction::Export(path) => self.export_png(device, queue, &path),
            FileDialogAction::Cancel => {
                self.save_follow_up = None;
                self.pending_path = None;
            }
            FileDialogAction::None => {}
        }
    }
}

fn format_file_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} o", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1} Ko", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} Mo", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn format_modified(time: std::time::SystemTime) -> String {
    match time.elapsed() {
        Ok(d) => {
            let secs = d.as_secs();
            if secs < 60 {
                "à l'instant".to_string()
            } else if secs < 3600 {
                format!("il y a {} min", secs / 60)
            } else if secs < 86400 {
                format!("il y a {} h", secs / 3600)
            } else {
                format!("il y a {} j", secs / 86400)
            }
        }
        Err(_) => "récemment".to_string(),
    }
}
