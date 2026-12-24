use super::*;
use crate::ui::theme;
use egui::{CornerRadius, Margin, RichText, Stroke};

fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::white_alpha(26)))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .shadow(theme::soft_shadow())
        .inner_margin(Margin::same(20))
}

fn modal_backdrop() -> egui::Color32 {
    egui::Color32::from_black_alpha(130)
}

fn modal_title(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(17.0)
            .strong()
            .color(theme::TEXT_PRIMARY),
    );
}

fn body_text(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(theme::TEXT_SECONDARY));
}

fn section_card() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::white_alpha(8))
        .stroke(Stroke::new(1.0, theme::white_alpha(16)))
        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
        .inner_margin(Margin::same(10))
}

fn status_banner(ui: &mut egui::Ui, text: &str, color: egui::Color32) {
    egui::Frame::new()
        .fill(theme::white_alpha(10))
        .stroke(Stroke::new(1.0, theme::white_alpha(20)))
        .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(12.0).color(color));
        });
}

fn accent_banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(theme::accent_alpha(40))
        .stroke(Stroke::new(1.0, theme::accent_alpha(140)))
        .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(text)
                    .size(12.0)
                    .strong()
                    .color(theme::ACCENT_HOVER),
            );
        });
}

fn error_banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(255, 69, 58, 28))
        .stroke(Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(255, 69, 58, 96),
        ))
        .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(12.0).color(theme::RED));
        });
}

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

            let modal_response = egui::Modal::new(egui::Id::unique("canvas_size_modal"))
                .frame(modal_frame())
                .backdrop_color(modal_backdrop())
                .show(root_ui.ctx(), |ui| {
                    ui.set_width(380.0);
                    modal_title(ui, title);
                    ui.add_space(2.0);
                    body_text(
                        ui,
                        "Choisissez une préconfiguration ou saisissez vos dimensions en pixels.",
                    );
                    ui.add_space(10.0);

                    theme::section_label(ui, "PRÉCONFIGURATIONS");
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        let presets = [
                            (CanvasPreset::Fhd1080p, "1080p (1920x1080)"),
                            (CanvasPreset::Uhd4k, "4K (3840x2160)"),
                            (CanvasPreset::Square1080, "Carré (1080x1080)"),
                            (CanvasPreset::Square2048, "Carré 2K (2048x2048)"),
                        ];
                        for (preset, label) in presets {
                            let selected = self.canvas_dialog.selected_preset == preset;
                            if theme::pill_button(ui, label, selected, true).clicked() {
                                self.canvas_dialog.set_preset(preset);
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(10.0);

                    let largeur = 140.0;
                    let field_margin = Margin::symmetric(8, 4);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new("Largeur :")
                                .size(12.5)
                                .color(theme::TEXT_SECONDARY),
                        );
                        let w_resp = ui.add_sized(
                            [largeur, 26.0],
                            egui::TextEdit::singleline(&mut self.canvas_dialog.width_input)
                                .margin(field_margin),
                        );
                        if w_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label(RichText::new("px").size(12.0).color(theme::TEXT_TERTIARY));
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new("Hauteur :")
                                .size(12.5)
                                .color(theme::TEXT_SECONDARY),
                        );
                        let h_resp = ui.add_sized(
                            [largeur, 26.0],
                            egui::TextEdit::singleline(&mut self.canvas_dialog.height_input)
                                .margin(field_margin),
                        );
                        if h_resp.changed() {
                            self.canvas_dialog.selected_preset = CanvasPreset::Custom;
                            self.canvas_dialog.error_message = None;
                        }
                        ui.label(RichText::new("px").size(12.0).color(theme::TEXT_TERTIARY));
                    });

                    if let Some(err) = &self.canvas_dialog.error_message {
                        ui.add_space(8.0);
                        error_banner(ui, err);
                    }

                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if theme::pill_button(ui, "Confirmer", true, true).clicked() {
                            confirm_dialog = true;
                        }
                        if theme::pill_button(ui, "Annuler", false, true).clicked() {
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
            let response = egui::Modal::new(egui::Id::unique("shortcuts_modal"))
                .frame(modal_frame())
                .backdrop_color(modal_backdrop())
                .show(root_ui.ctx(), |ui| {
                    ui.set_width(520.0);
                    ui.set_max_height(
                        ui.input(|i| {
                            i.raw
                                .screen_rect
                                .map_or(ui.clip_rect().height(), |r| r.height())
                        }) - 80.0,
                    );
                    ui.horizontal(|ui| {
                        modal_title(ui, "Raccourcis personnalisables");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::close_circle(ui, "Fermer").clicked() {
                                close_shortcuts = true;
                            }
                        });
                    });
                    body_text(
                        ui,
                        "Cliquez sur un raccourci puis appuyez sur la combinaison de touches souhaitée.",
                    );
                    ui.add_space(6.0);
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
                        ui.add_space(8.0);
                        status_banner(ui, message, theme::ORANGE);
                    }

                    if let Some(action) = capturing_action {
                        ui.add_space(8.0);
                        accent_banner(
                            ui,
                            &format!(
                                "Appuyez sur une touche pour \"{}\" (Échap pour annuler)...",
                                action.label()
                            ),
                        );
                    }

                    ui.add_space(10.0);
                    theme::section_label(ui, "RACCOURCIS");
                    ui.add_space(2.0);
                    section_card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .max_height(330.0)
                            .show(ui, |ui| {
                                egui::Grid::new("shortcut_bindings_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 6.0])
                                    .show(ui, |ui| {
                                        for action in ShortcutAction::ALL {
                                            let binding = self
                                                .shortcuts
                                                .shortcut(action)
                                                .map_or_else(|| "-".to_string(), |s| s.label());
                                            ui.label(
                                                RichText::new(action.label())
                                                    .size(12.5)
                                                    .color(theme::TEXT_PRIMARY),
                                            );
                                            let capturing = self.shortcut_dialog.capturing
                                                == Some(action);
                                            if theme::pill_button(ui, &binding, capturing, true)
                                                .clicked()
                                            {
                                                self.shortcut_dialog.capturing = Some(action);
                                                self.shortcut_dialog.message = None;
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    });

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if theme::pill_button(ui, "Réinitialiser", false, true).clicked() {
                            self.shortcuts.reset();
                            let _ = self.save_shortcuts();
                            self.shortcut_dialog.capturing = None;
                            self.shortcut_dialog.message =
                                Some("Valeurs par défaut restaurées.".to_string());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::pill_button(ui, "Fermer", true, true).clicked() {
                                close_shortcuts = true;
                            }
                        });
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

            let welcome_response = egui::Modal::new(egui::Id::unique("welcome_screen_modal"))
                .frame(modal_frame())
                .backdrop_color(modal_backdrop())
                .show(root_ui.ctx(), |ui| {
                    ui.set_width(540.0);

                    ui.horizontal(|ui| {
                        if let Some(logo) = &self.logo_texture {
                            egui::Frame::new()
                                .fill(theme::white_alpha(14))
                                .stroke(Stroke::new(1.0, theme::white_alpha(18)))
                                .corner_radius(CornerRadius::same(14))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Image::new(logo)
                                            .fit_to_exact_size(egui::vec2(48.0, 48.0)),
                                    );
                                });
                            ui.add_space(10.0);
                        }
                        ui.vertical(|ui| {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Logiciel de Dessin")
                                    .size(21.0)
                                    .strong()
                                    .color(theme::TEXT_PRIMARY),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(
                                    "Atelier de création numérique professionnel en Rust",
                                )
                                .size(12.5)
                                .color(theme::TEXT_SECONDARY),
                            );
                        });
                    });
                    ui.add_space(12.0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if theme::pill_button(ui, "Nouveau projet...", true, true).clicked() {
                            open_new = true;
                        }
                        if theme::pill_button(ui, "Ouvrir un projet (.agd)", false, true).clicked()
                        {
                            self.file_dialog.open(
                                FileDialogKind::OpenAgd,
                                self.current_project_path.as_deref(),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::pill_button(ui, "Continuer vers la toile", false, true)
                                .clicked()
                            {
                                close_welcome = true;
                            }
                        });
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);

                    theme::section_label(ui, "PROJETS RÉCENTS");
                    ui.add_space(4.0);

                    let recent_list = self.recent_store.get_metadata_list();
                    if recent_list.is_empty() {
                        egui::Frame::new()
                            .fill(theme::white_alpha(10))
                            .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                            .inner_margin(Margin::symmetric(12, 16))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new("Aucun projet récent enregistré.")
                                            .italics()
                                            .size(12.0)
                                            .color(theme::TEXT_TERTIARY),
                                    );
                                });
                            });
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 6.0;
                                for meta in recent_list {
                                    let filename = meta
                                        .path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| meta.path.display().to_string());
                                    let display_name = theme::ellipsize(&filename, 28);
                                    egui::Frame::new()
                                        .fill(theme::white_alpha(14))
                                        .stroke(Stroke::new(1.0, theme::white_alpha(16)))
                                        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                                        .inner_margin(Margin::symmetric(12, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                if theme::pill_button(
                                                    ui,
                                                    &display_name,
                                                    false,
                                                    true,
                                                )
                                                .on_hover_text(meta.path.display().to_string())
                                                .clicked()
                                                {
                                                    load_path = Some(meta.path.clone());
                                                }
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 10.0;
                                                        ui.label(
                                                            RichText::new(format_modified(
                                                                meta.modified,
                                                            ))
                                                            .size(11.0)
                                                            .color(theme::TEXT_TERTIARY),
                                                        );
                                                        ui.label(
                                                            RichText::new(format_file_size(
                                                                meta.file_size_bytes,
                                                            ))
                                                            .size(11.0)
                                                            .color(theme::TEXT_TERTIARY),
                                                        );
                                                        ui.label(
                                                            RichText::new(format!(
                                                                "{} x {} px",
                                                                meta.width, meta.height
                                                            ))
                                                            .size(11.0)
                                                            .color(theme::TEXT_SECONDARY),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(2.0);
                                            ui.label(
                                                RichText::new(meta.path.display().to_string())
                                                    .size(11.0)
                                                    .color(theme::TEXT_TERTIARY),
                                            );
                                        });
                                }
                            });
                    }
                });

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
                .frame(modal_frame())
                .backdrop_color(modal_backdrop())
                .show(root_ui.ctx(), |ui| {
                    ui.set_width(480.0);
                    modal_title(ui, "Modifications non enregistrées");
                    ui.add_space(6.0);
                    body_text(
                        ui,
                        "Le document courant contient des modifications. Que faire ?",
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if theme::pill_button(ui, "Enregistrer puis continuer", true, true)
                            .clicked()
                        {
                            save = true;
                        }
                        if theme::pill_button(ui, "Ignorer les modifications", false, true)
                            .clicked()
                        {
                            discard = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::pill_button(ui, "Annuler", false, true).clicked() {
                                cancel = true;
                            }
                        });
                    });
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
            let response = egui::Modal::new(egui::Id::unique("autosave_recovery_modal"))
                .frame(modal_frame())
                .backdrop_color(modal_backdrop())
                .show(root_ui.ctx(), |ui| {
                    ui.set_width(460.0);
                    ui.horizontal(|ui| {
                        if let Some(atlas) = &recovery_atlas {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
                            let rounding = CornerRadius::same(10);
                            let painter = ui.painter();
                            painter.rect_filled(rect, rounding, theme::accent_alpha(44));
                            painter.rect_stroke(
                                rect,
                                rounding,
                                Stroke::new(1.0, theme::accent_alpha(120)),
                                egui::StrokeKind::Inside,
                            );
                            let icon_rect = egui::Rect::from_center_size(
                                rect.center(),
                                egui::vec2(20.0, 20.0),
                            );
                            egui::Image::new(atlas)
                                .uv(Icon::Save.uv())
                                .fit_to_exact_size(egui::vec2(20.0, 20.0))
                                .tint(theme::ACCENT_HOVER)
                                .paint_at(ui, icon_rect);
                        }
                        ui.add_space(4.0);
                        modal_title(ui, "Récupérer l'autosave ?");
                    });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!(
                            "Une sauvegarde de secours a été détectée : {autosave_display}"
                        ))
                        .size(12.5)
                        .color(theme::TEXT_PRIMARY),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "Calques, masques et écrêtage seront restaurés. Le document restera à enregistrer explicitement.",
                        )
                        .size(12.0)
                        .color(theme::TEXT_SECONDARY),
                    );
                    if self
                        .recovery_candidate
                        .as_ref()
                        .is_some_and(|candidate| candidate.project_path.is_none())
                    {
                        ui.add_space(8.0);
                        status_banner(
                            ui,
                            "Cette sauvegarde sera ouverte comme brouillon. Choisissez sa destination lors de l'enregistrement.",
                            theme::ORANGE,
                        );
                    }
                    if let Some(error) = &self.recovery_error {
                        ui.add_space(8.0);
                        error_banner(ui, error);
                    }
                    ui.add_space(14.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if theme::pill_button(ui, "Récupérer", true, true).clicked() {
                            recover = true;
                        }
                        if theme::pill_button(ui, "Ignorer", false, true).clicked() {
                            dismiss = true;
                        }
                    });
                });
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
