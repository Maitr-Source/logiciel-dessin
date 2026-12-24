use super::*;
use crate::ui::theme;
use egui::{
    Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Vec2,
};

fn hint(text: &str) -> RichText {
    RichText::new(text).size(11.5).color(theme::TEXT_SECONDARY)
}

fn slider_fit<'a>(ui: &mut egui::Ui, slider: egui::Slider<'a>) -> Response {
    let width = (theme::fitted_width(ui) - 60.0).max(64.0);
    ui.spacing_mut().slider_width = width;
    ui.add(slider.trailing_fill(true))
}

fn labeled_slider<'a>(ui: &mut egui::Ui, label: &str, slider: egui::Slider<'a>) -> Response {
    ui.label(RichText::new(label).size(11.5).color(theme::TEXT_SECONDARY));
    slider_fit(ui, slider)
}

fn full_width_button(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let size = Vec2::new(theme::fitted_width(ui), 28.0);
    ui.add_sized(
        size,
        egui::Button::new(RichText::new(text).size(12.5))
            .selected(selected)
            .corner_radius(CornerRadius::same(8)),
    )
}

fn pair_buttons(ui: &mut egui::Ui, left: &str, right: &str) -> (bool, bool) {
    let mut left_clicked = false;
    let mut right_clicked = false;
    let width = ((theme::fitted_width(ui) - 6.0) * 0.5).max(48.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .add_sized(
                Vec2::new(width, 26.0),
                egui::Button::new(RichText::new(left).size(12.0)),
            )
            .clicked()
        {
            left_clicked = true;
        }
        if ui
            .add_sized(
                Vec2::new(width, 26.0),
                egui::Button::new(RichText::new(right).size(12.0)),
            )
            .clicked()
        {
            right_clicked = true;
        }
    });
    (left_clicked, right_clicked)
}

/// Ligne pleine largeur facon liste macOS (historique, actions).
fn list_row(
    ui: &mut egui::Ui,
    text: &str,
    selected: bool,
    enabled: bool,
    icon: Option<Icon>,
    atlas: Option<&egui::TextureHandle>,
) -> Response {
    let width = theme::fitted_width(ui);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 24.0), sense);
    let hovered = enabled && response.hovered();
    let rounding = CornerRadius::same(7);
    let fill = if selected {
        theme::accent_alpha(88)
    } else if hovered {
        theme::white_alpha(16)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, rounding, fill);
    }
    if selected {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(1.0, theme::accent_alpha(130)),
            StrokeKind::Inside,
        );
    }
    let mut text_left = rect.left() + 8.0;
    if let (Some(icon), Some(atlas)) = (icon, atlas) {
        let tint = if !enabled {
            theme::TEXT_TERTIARY
        } else if selected {
            theme::ACCENT_HOVER
        } else {
            theme::TEXT_SECONDARY
        };
        let icon_rect = Rect::from_min_size(
            Pos2::new(text_left, rect.center().y - 7.0),
            Vec2::splat(14.0),
        );
        egui::Image::new(atlas)
            .uv(icon.uv())
            .fit_to_exact_size(Vec2::splat(14.0))
            .tint(tint)
            .paint_at(ui, icon_rect);
        text_left += 20.0;
    }
    let color = if !enabled {
        theme::TEXT_TERTIARY
    } else if selected {
        Color32::WHITE
    } else {
        theme::TEXT_PRIMARY
    };
    let available_chars = (((rect.right() - 8.0 - text_left) / 6.9).floor() as usize).max(4);
    let label = theme::ellipsize(text, available_chars);
    let clipped = ui
        .painter()
        .with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)));
    let galley = clipped.layout_no_wrap(label, FontId::proportional(12.0), color);
    clipped.galley(
        Pos2::new(text_left, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    response
}

/// Bouton de nom de calque, aligne a gauche, largeur fixe et texte tronque.
fn layer_name_button(
    ui: &mut egui::Ui,
    width: f32,
    text: &str,
    selected: bool,
    enabled: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click_and_drag());
    let hovered = response.hovered();
    let rounding = CornerRadius::same(7);
    let fill = if selected {
        theme::accent_alpha(96)
    } else if hovered {
        theme::white_alpha(16)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, rounding, fill);
    }
    if selected {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(1.0, theme::accent_alpha(140)),
            StrokeKind::Inside,
        );
    }
    let color = if selected {
        Color32::WHITE
    } else {
        theme::TEXT_PRIMARY
    };
    let available_chars = (((width - 14.0) / 6.9).floor() as usize).max(3);
    let label = theme::ellipsize(text, available_chars);
    let clipped = ui
        .painter()
        .with_clip_rect(rect.shrink2(Vec2::new(2.0, 0.0)));
    let galley = clipped.layout_no_wrap(label, FontId::proportional(12.0), color);
    clipped.galley(
        Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    let _ = enabled;
    response
}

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
        // Fond de carte derriere les panneaux attaches (gauche, droite, bas) :
        // les widgets ancres reposent ainsi sur une carte de zone.
        {
            let painter = root_ui.painter().with_clip_rect(screen_rect);
            for (index, zone) in [DockZone::Left, DockZone::Right, DockZone::Bottom]
                .into_iter()
                .enumerate()
            {
                let has_open = self.ui_layout.panels_in_zone(zone).iter().any(|id| {
                    self.ui_layout
                        .panel(*id)
                        .is_some_and(|panel| panel.open && panel.zone == zone)
                });
                if !has_open {
                    continue;
                }
                let base = zone_rects[index];
                let card = egui::Rect::from_min_max(
                    egui::pos2(base.left() + 4.0, base.top() + 4.0),
                    egui::pos2(
                        base.right() - 4.0,
                        (base.bottom() - 4.0).min(screen_rect.bottom() - 4.0),
                    ),
                );
                if card.is_positive() {
                    theme::paint_zone_card(&painter, card);
                }
            }
        }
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
                |ui| self.settings_panel(ui, device, queue),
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
                |ui| self.brush_panel(ui),
            );
        }

        // Calques et historique.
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
                |ui| self.layers_panel(ui, device, queue),
            );
        }

        // Aperçu de la zone cible pendant un glisser : teinte accent arrondie.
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
            painter.rect_filled(preview_rect, 12.0, theme::accent_alpha(28));
            painter.rect_stroke(
                preview_rect,
                12.0,
                Stroke::new(1.5, theme::ACCENT_HOVER),
                StrokeKind::Inside,
            );
        }

        let events = dock_renderer.take_events();
        self.dock_renderer = dock_renderer;
        self.apply_dock_events(events, screen_rect, nav_height, TOOL_DOCK_WIDTH);

        // Poignées de redimensionnement des zones ancrées : zone sensible de
        // 6 px centre sur la bordure, poignee fine et discrete qui s'eclaire
        // au survol (plus de barre bleue permanente).
        let pointer = ctx.input(|input| input.pointer.hover_pos());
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
            let hovered = pointer.is_some_and(|pos| handle.expand(2.0).contains(pos));
            let response = egui::Area::new(id)
                .fixed_pos(handle.min)
                .movable(false)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(handle.size(), egui::Sense::click_and_drag());
                    let color = if hovered {
                        theme::ACCENT_HOVER
                    } else {
                        theme::white_alpha(30)
                    };
                    if zone == DockZone::Bottom {
                        let pill = egui::Rect::from_center_size(
                            rect.center(),
                            egui::vec2(rect.width() * 0.35, 3.0),
                        );
                        ui.painter().rect_filled(pill, 2.0, color);
                    } else {
                        let pill = egui::Rect::from_center_size(
                            rect.center(),
                            egui::vec2(3.0, (rect.height() * 0.18).clamp(24.0, 64.0)),
                        );
                        ui.painter().rect_filled(pill, 2.0, color);
                    }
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

    /// Panneau Réglages : symétrie, aides de vue et options de l'outil actif.
    fn settings_panel(&mut self, ui: &mut egui::Ui, device: &wgpu::Device, queue: &wgpu::Queue) {
        // Le pied de statut (outil, dimensions ou coordonnees, zoom) vit en bas
        // du panneau Réglages : on lui reserve sa hauteur sous la zone defilante.
        let footer_height = if self.hud_visible { 66.0 } else { 0.0 };
        let scroll_height = (ui.available_height() - footer_height).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("settings_panel_scroll")
            .auto_shrink([false, false])
            .max_height(scroll_height)
            .show(ui, |ui| {
                theme::section_label(ui, "SYMÉTRIE");
                let mut symmetry_changed = false;
                egui::ComboBox::from_id_salt("symmetry_mode")
                    .width(ui.available_width())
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
                if symmetry_changed {
                    self.status_message = Some((
                        format!("Symétrie : {}", self.symmetry_settings.mode.name()),
                        Instant::now(),
                    ));
                }
                theme::toggle_row(ui, "Guides de symétrie", &mut self.show_symmetry_guides);
                theme::toggle_row(ui, "Aimanter la grille", &mut self.grid_snap_enabled);
                ui.horizontal(|ui| {
                    ui.label(hint("Pas de aimantation"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.grid_snap_size)
                                .range(1..=256)
                                .speed(0.5)
                                .suffix(" px"),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                match self.active_tool {
                    ActiveTool::Brush => {
                        ui.label(
                            RichText::new("Réglages du pinceau")
                                .size(13.0)
                                .color(theme::TEXT_PRIMARY)
                                .strong(),
                        );
                        ui.label(hint(
                            "Type, taille, opacité, dureté et stabilisation se règlent dans le panneau Pinceau.",
                        ));
                        ui.add_space(4.0);
                        if full_width_button(ui, "Ouvrir le panneau Pinceau", false).clicked()
                            && let Some(panel) = self.ui_layout.panel_mut(PanelId::Brush)
                        {
                            panel.open = true;
                            self.save_layout();
                        }
                    }
                    ActiveTool::Eraser => {
                        theme::section_label(ui, "GOMME");
                        labeled_slider(
                            ui,
                            "Dureté du contour",
                            egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
                        );
                        ui.add_space(4.0);
                        theme::toggle_row(
                            ui,
                            "Pression -> Taille",
                            &mut self.brush_settings.pressure_size,
                        );
                        ui.add_space(4.0);
                        ui.label(hint(
                            "La gomme efface la matière du calque actif sans altérer le fond. Clic droit sur la toile : taille rapide.",
                        ));
                    }
                    ActiveTool::Pan => {
                        theme::section_label(ui, "DÉPLACEMENT");
                        ui.label(hint(
                            "Cliquez et glissez sur la toile pour déplacer la vue. Molette : zoom. Ctrl + molette ou clic molette : déplacement.",
                        ));
                        ui.add_space(6.0);
                        if full_width_button(ui, "Recentrer la vue", false).clicked() {
                            self.pan = [0.0, 0.0];
                            self.zoom = 0.65;
                        }
                    }
                    ActiveTool::Pipette => {
                        theme::section_label(ui, "PIPETTE");
                        ui.label(hint(
                            "Cliquez sur la toile pour prélever une couleur exacte. Le pinceau est réactivé après le prélèvement.",
                        ));
                    }
                    ActiveTool::BucketFill => {
                        theme::section_label(ui, "POT DE PEINTURE");
                        let mut tol_pct = self.flood_fill_settings.tolerance * 100.0;
                        if labeled_slider(
                            ui,
                            "Tolérance de couleur",
                            egui::Slider::new(&mut tol_pct, 0.0..=100.0).suffix(" %"),
                        )
                        .changed()
                        {
                            self.flood_fill_settings.tolerance = tol_pct / 100.0;
                        }
                        let mut feat_pct = self.flood_fill_settings.feather * 100.0;
                        if labeled_slider(
                            ui,
                            "Adoucissement des bords",
                            egui::Slider::new(&mut feat_pct, 0.0..=20.0).suffix(" %"),
                        )
                        .changed()
                        {
                            self.flood_fill_settings.feather = feat_pct / 100.0;
                        }
                        labeled_slider(
                            ui,
                            "Expansion sous le trait",
                            egui::Slider::new(&mut self.flood_fill_settings.expansion, 0..=5)
                                .suffix(" px"),
                        );
                        let mut opac_pct = self.flood_fill_settings.opacity * 100.0;
                        if labeled_slider(
                            ui,
                            "Opacité du remplissage",
                            egui::Slider::new(&mut opac_pct, 1.0..=100.0).suffix(" %"),
                        )
                        .changed()
                        {
                            self.flood_fill_settings.opacity = opac_pct / 100.0;
                        }
                        theme::toggle_row(
                            ui,
                            "Échantillonner tous les calques",
                            &mut self.flood_fill_settings.sample_all_layers,
                        );
                        ui.add_space(4.0);
                        ui.label(hint(
                            "Une expansion de 1 à 2 px évite les contours blancs. Une sélection active confine le remplissage.",
                        ));
                    }
                    ActiveTool::RectSelection | ActiveTool::LassoSelection => {
                        let title = if self.active_tool == ActiveTool::RectSelection {
                            "SÉLECTION RECTANGLE"
                        } else {
                            "SÉLECTION LASSO"
                        };
                        theme::section_label(ui, title);
                        ui.label(hint("Mode d'opération"));
                        let current = match self.selection_mode {
                            crate::drawing::selection::SelectionMode::Replace => 0,
                            crate::drawing::selection::SelectionMode::Add => 1,
                            crate::drawing::selection::SelectionMode::Subtract => 2,
                        };
                        if let Some(index) = theme::segmented(
                            ui,
                            &["Remplacer", "+ Ajouter", "- Soustraire"],
                            current,
                        ) {
                            self.selection_mode = match index {
                                0 => crate::drawing::selection::SelectionMode::Replace,
                                1 => crate::drawing::selection::SelectionMode::Add,
                                _ => crate::drawing::selection::SelectionMode::Subtract,
                            };
                        }
                        ui.add_space(6.0);
                        theme::section_label(ui, "ACTIONS");
                        if full_width_button(ui, "Tout sélectionner (Ctrl+A)", false).clicked() {
                            self.execute_command(ShortcutAction::SelectAll, device, queue);
                        }
                        if full_width_button(ui, "Tout désélectionner (Ctrl+D)", false).clicked() {
                            self.execute_command(ShortcutAction::Deselect, device, queue);
                        }
                        if full_width_button(ui, "Inverser la sélection (Ctrl+I)", false).clicked() {
                            self.execute_command(ShortcutAction::InvertSelection, device, queue);
                        }
                        if full_width_button(ui, "Supprimer pixels (Suppr)", false).clicked() {
                            self.execute_command(ShortcutAction::DeleteSelection, device, queue);
                        }
                        if full_width_button(ui, "Transformer la sélection (T)", false).clicked() {
                            self.execute_command(ShortcutAction::Transform, device, queue);
                        }
                    }
                    ActiveTool::Transform => {
                        theme::section_label(ui, "TRANSFORMATION LIBRE");
                        if self.canvas.transform_session.is_active {
                            if full_width_button(ui, "Valider (Entrée)", true).clicked() {
                                self.execute_command(ShortcutAction::CommitTransform, device, queue);
                            }
                            if full_width_button(ui, "Annuler (Échap)", false).clicked() {
                                self.cancel_transform(device, queue);
                            }
                            ui.add_space(6.0);
                            theme::section_label(ui, "ORIENTATION");
                            let (flip_h, flip_v) = pair_buttons(ui, "Miroir H", "Miroir V");
                            if flip_h {
                                self.flip_transform(true);
                            }
                            if flip_v {
                                self.flip_transform(false);
                            }
                            let (rot_left, rot_right) = pair_buttons(ui, "-90 deg", "+90 deg");
                            if rot_left {
                                self.rotate_transform(-std::f32::consts::FRAC_PI_2);
                            }
                            if rot_right {
                                self.rotate_transform(std::f32::consts::FRAC_PI_2);
                            }
                            let mut deg = self.canvas.transform_session.angle.to_degrees();
                            if labeled_slider(
                                ui,
                                "Angle précis",
                                egui::Slider::new(&mut deg, -180.0..=180.0).suffix(" deg"),
                            )
                            .changed()
                            {
                                self.set_transform_angle(deg.to_radians());
                            }
                        } else {
                            ui.label(hint("Aucune transformation en cours."));
                            if full_width_button(ui, "Commencer la transformation", false).clicked()
                            {
                                self.execute_command(ShortcutAction::Transform, device, queue);
                            }
                        }
                    }
                    ActiveTool::Line | ActiveTool::Rectangle | ActiveTool::Ellipse => {
                        let title = format!(
                            "OUTIL {}",
                            self.active_shape_kind()
                                .map_or("?", |k| k.name())
                                .to_uppercase()
                        );
                        theme::section_label(ui, &title);
                        ui.label(hint(if self.active_tool == ActiveTool::Line {
                            "Clic : ajouter un sommet. Glisser : premier segment. Double-clic ou Entrée : valider. Échap : annuler."
                        } else {
                            "Cliquez et glissez sur la toile pour tracer la forme. Le tracé est validé au relâchement."
                        }));
                        ui.label(hint(
                            "Maj : carré ou cercle. Alt : depuis le centre. Maj+Alt : les deux.",
                        ));
                        ui.add_space(4.0);
                        let filled_index = usize::from(self.shape_settings.filled);
                        if let Some(index) = theme::segmented(ui, &["Contour", "Plein"], filled_index)
                        {
                            self.shape_settings.filled = index == 1;
                        }
                        if !self.shape_settings.filled {
                            labeled_slider(
                                ui,
                                "Épaisseur du contour",
                                egui::Slider::new(&mut self.shape_settings.stroke_width, 0.5..=64.0)
                                    .suffix(" px"),
                            );
                            if self.active_tool == ActiveTool::Line {
                                ui.label(hint("Extrémité"));
                                egui::ComboBox::from_id_salt("line_cap")
                                    .width(ui.available_width())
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
                                ui.label(hint("Jonction"));
                                egui::ComboBox::from_id_salt("line_join")
                                    .width(ui.available_width())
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
                            }
                        }
                        ui.add_space(4.0);
                        ui.label(hint("Touche S : faire défiler les modes de symétrie."));
                    }
                }

            });
        // Pied de statut compact ancre en bas du panneau (bascule F3).
        if self.hud_visible {
            self.status_footer(ui);
        }
    }

    /// Réglages du pinceau (type, taille, opacité, dureté, stabilisation,
    /// dynamique stylet) du panneau Pinceau.
    fn brush_controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 5.0;
        theme::section_label(ui, "PINCEAU");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
            let presets = [
                BrushType::Standard,
                BrushType::Pencil,
                BrushType::InkPen,
                BrushType::Airbrush,
                BrushType::Marker,
            ];
            for preset in presets {
                let selected = self.brush_settings.brush_type == preset;
                if theme::pill_button(ui, preset.name(), selected, true).clicked() {
                    preset.apply_preset(&mut self.brush_settings);
                    self.status_message = Some((
                        format!("Pinceau sélectionné : {}", preset.name()),
                        Instant::now(),
                    ));
                }
            }
        });
        labeled_slider(
            ui,
            "Taille (diamètre)",
            egui::Slider::new(&mut self.brush_settings.size, 1.0..=150.0)
                .logarithmic(true)
                .suffix(" px"),
        );
        labeled_slider(
            ui,
            "Opacité",
            egui::Slider::new(&mut self.brush_settings.opacity, 0.01..=1.0)
                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
        );
        labeled_slider(
            ui,
            "Dureté du contour",
            egui::Slider::new(&mut self.brush_settings.hardness, 0.0..=1.0)
                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
        );
        labeled_slider(
            ui,
            "Stabilisation du tracé",
            egui::Slider::new(&mut self.brush_settings.stabilization, 0.0..=1.0)
                .custom_formatter(|n, _| format!("{:.0} %", n * 100.0)),
        );
        ui.add_space(2.0);
        theme::section_label(ui, "DYNAMIQUE STYLET");
        theme::toggle_row(
            ui,
            "Pression -> Taille",
            &mut self.brush_settings.pressure_size,
        );
        theme::toggle_row(
            ui,
            "Pression -> Opacité",
            &mut self.brush_settings.pressure_opacity,
        );
        ui.collapsing("Inclinaison Stylet (Tilt S-Pen)", |ui| {
            labeled_slider(
                ui,
                "Tilt X",
                egui::Slider::new(&mut self.current_tilt[0], -1.0..=1.0),
            );
            labeled_slider(
                ui,
                "Tilt Y",
                egui::Slider::new(&mut self.current_tilt[1], -1.0..=1.0),
            );
        });
        ui.label(hint("Clic droit sur la toile : réglages rapides."));
    }

    /// Panneau Pinceau distinct (optionnel, fermé par défaut) : mêmes
    /// réglages que la section en bas du panneau Réglages.
    fn brush_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("brush_panel_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.brush_controls(ui);
            });
    }

    /// Panneau Calques (actions, réglages du calque actif) et historique.
    fn layers_panel(&mut self, ui: &mut egui::Ui, device: &wgpu::Device, queue: &wgpu::Queue) {
        let active = self.canvas.active_layer;
        let num_layers = self.canvas.layers.len();
        let icon_atlas = self.icon_texture.clone();
        let thumbnails = self.thumbnails.textures.clone();
        let selected_indices = self.canvas.selected_layer_indices();
        let can_delete = num_layers > 1 && selected_indices.iter().any(|idx| *idx > 0);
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

        // En-tete compact : compteur a droite.
        theme::header_row(ui, "CALQUES", &format!("{num_layers}"));
        ui.label(
            RichText::new("Double-clic : renommer. Maj+clic : sélection multiple.")
                .size(11.0)
                .color(theme::TEXT_TERTIARY),
        );
        ui.add_space(2.0);

        // Rangee 1 : icones d'action des calques.
        if let Some(atlas) = &icon_atlas {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                let tile = Vec2::new(30.0, 28.0);
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::AddLayer,
                    "Nouveau calque",
                    false,
                    true,
                    tile,
                )
                .clicked()
                {
                    self.add_new_layer(device, queue);
                }
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::DuplicateLayer,
                    "Dupliquer le calque actif",
                    false,
                    true,
                    tile,
                )
                .clicked()
                {
                    self.duplicate_active_layer(device, queue);
                }
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::DeleteLayer,
                    "Supprimer les calques sélectionnés",
                    false,
                    can_delete,
                    tile,
                )
                .clicked()
                {
                    self.remove_selected_layers();
                }
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::ClearLayer,
                    "Effacer les calques sélectionnés",
                    false,
                    true,
                    tile,
                )
                .clicked()
                {
                    clear_active = true;
                }
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::LayerUp,
                    "Monter les calques sélectionnés",
                    false,
                    can_up,
                    tile,
                )
                .clicked()
                {
                    move_up_idx = Some(active);
                }
                if theme::icon_button(
                    ui,
                    atlas,
                    Icon::LayerDown,
                    "Descendre les calques sélectionnés",
                    false,
                    can_down,
                    tile,
                )
                .clicked()
                {
                    move_down_idx = Some(active);
                }
            });
        }

        // Rangee 2 : fusion et aplatissement, deux boutons de largeur egale.
        let (merge_clicked, flatten_clicked) = pair_buttons(ui, "Fusionner", "Aplatir");
        if merge_clicked {
            merge_down = true;
        }
        if flatten_clicked {
            flatten = true;
        }

        if let Some(layer) = self.layer_controls(active) {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Mode de fusion")
                    .size(11.5)
                    .color(theme::TEXT_SECONDARY),
            );
            let mut current_mode = layer.blend_mode;
            egui::ComboBox::from_id_salt(format!("blend_mode_{}", layer.id))
                .width(ui.available_width())
                .selected_text(current_mode.as_str())
                .show_ui(ui, |ui| {
                    for mode in BlendMode::ALL {
                        if ui
                            .selectable_value(&mut current_mode, mode, mode.as_str())
                            .changed()
                        {
                            blend_mode_change = Some((active, layer.blend_mode, current_mode));
                        }
                    }
                });
            let mut op = layer.opacity;
            let slider_resp = labeled_slider(
                ui,
                "Opacité",
                egui::Slider::new(&mut op, 0.0..=1.0)
                    .custom_formatter(|value, _| format!("{:.0} %", value * 100.0)),
            );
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
            let committed =
                slider_resp.drag_stopped() || (slider_resp.changed() && !slider_resp.dragged());
            if committed
                && let Some((idx, old_op)) = self.slider_initial_opacity.take()
                && idx == active
                && (old_op - op).abs() > 1e-4
            {
                opacity_change = Some((idx, old_op, op));
            }

            // Visibilite et badges A (alpha), C (ecretage), M (masque).
            let visible = layer.visible;
            let locked = layer.alpha_locked;
            let clipping = layer.clipping;
            let has_mask = layer.has_mask;
            let is_editing = mask_editing_idx == Some(active);
            let badge = Vec2::new(30.0, 24.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                if let Some(atlas) = &icon_atlas {
                    let icon = if visible { Icon::Eye } else { Icon::EyeOff };
                    if theme::icon_button(
                        ui,
                        atlas,
                        icon,
                        "Afficher ou masquer le calque",
                        visible,
                        true,
                        badge,
                    )
                    .clicked()
                    {
                        visibility_change.push((active, visible, !visible));
                    }
                }
                if ui
                    .add_sized(
                        badge,
                        egui::Button::new(RichText::new("A").size(12.0)).selected(locked),
                    )
                    .on_hover_text("Verrouiller l'alpha existant")
                    .clicked()
                {
                    alpha_lock_change = Some((active, !locked));
                }
                if ui
                    .add_sized(
                        badge,
                        egui::Button::new(RichText::new("C").size(12.0)).selected(clipping),
                    )
                    .on_hover_text("Écrêter avec le calque inférieur direct")
                    .clicked()
                {
                    clip_toggle_idx = Some(active);
                }
                if theme::pill_button(ui, "Masque", is_editing, has_mask || !is_editing)
                    .on_hover_text("Ajouter ou éditer le masque 8 bits")
                    .clicked()
                {
                    mask_edit_change = Some((active, !is_editing));
                }
            });
        }
        ui.add_space(4.0);

        // Liste des calques : lignes compactes, vignette 34 px, oeil, nom, badges.
        let list_height = (ui.available_height() - 240.0).clamp(96.0, 300.0);
        egui::ScrollArea::vertical()
            .id_salt("layers_list_scroll")
            .auto_shrink([false, false])
            .max_height(list_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for idx in (0..num_layers).rev() {
                    let is_selected = self.canvas.is_layer_selected(idx);
                    let is_background = idx == 0;
                    let layer = &self.canvas.layers[idx];

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        paint_thumbnail_sized(ui, thumbnails.get(&layer.id), 34.0);

                        if let Some(atlas) = &icon_atlas {
                            let icon = if layer.visible {
                                Icon::Eye
                            } else {
                                Icon::EyeOff
                            };
                            if theme::icon_button(
                                ui,
                                atlas,
                                icon,
                                "Afficher ou masquer le calque",
                                layer.visible,
                                true,
                                Vec2::new(22.0, 24.0),
                            )
                            .clicked()
                            {
                                if self.canvas.is_layer_selected(idx) {
                                    for other in self.canvas.selected_layer_indices() {
                                        let old = self.canvas.layers[other].visible;
                                        visibility_change.push((other, old, !old));
                                    }
                                } else {
                                    visibility_change.push((idx, layer.visible, !layer.visible));
                                }
                            }
                        }

                        // Largeur restante pour le nom apres les badges eventuels.
                        let mut badges_width = 0.0;
                        if layer.alpha_locked {
                            badges_width += 12.0;
                        }
                        if layer.clipping {
                            badges_width += 12.0;
                        }
                        if layer.mask_cpu.is_some() {
                            badges_width += 16.0;
                        }
                        let right_limit = ui.max_rect().right().min(ui.clip_rect().right());
                        let name_width =
                            (right_limit - ui.next_widget_position().x - badges_width - 2.0)
                                .max(40.0);

                        let is_renaming =
                            renaming.as_ref().is_some_and(|(target, _)| *target == idx);
                        if is_renaming {
                            if let Some((_, name)) = renaming.as_mut() {
                                let response = ui.add_sized(
                                    Vec2::new(name_width, 24.0),
                                    egui::TextEdit::singleline(name)
                                        .font(FontId::proportional(12.0)),
                                );
                                let commit = is_committed(&response, ui);
                                let cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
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
                            let (shift_held, alt_held) =
                                ui.input(|input| (input.modifiers.shift, input.modifiers.alt));
                            let response = layer_name_button(
                                ui,
                                name_width,
                                &display_title,
                                is_selected,
                                true,
                            )
                            .on_hover_text(
                                "Maj+clic : ajouter/retirer de la sélection. Alt+clic : écrêtage.",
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
                            ui.label(RichText::new("A").size(10.5).color(theme::ORANGE))
                                .on_hover_text("Alpha verrouillé");
                        }
                        if layer.clipping {
                            ui.label(RichText::new("C").size(10.5).color(theme::ACCENT_HOVER))
                                .on_hover_text("Écrêtage vers le bas");
                        }
                        if layer.mask_cpu.is_some() {
                            let badge = if mask_editing_idx == Some(idx) {
                                RichText::new("M*").size(10.5).color(theme::PURPLE)
                            } else {
                                RichText::new("M").size(10.5).color(theme::TEXT_TERTIARY)
                            };
                            ui.label(badge).on_hover_text("Masque 8 bits");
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

        ui.add_space(6.0);
        ui.separator();

        // Historique : liste des etats, cliquable pour sauter a un etat.
        let current_state = self.canvas.history_current_index();
        let entries = self.canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
        let total_states = self.canvas.history_state_count();
        let history_atlas = self.icon_texture.clone();
        let mut jump_target = None;
        theme::header_row(
            ui,
            "HISTORIQUE",
            &format!("État {current_state} / {total_states}"),
        );
        let history_height = (ui.available_height() - 6.0).clamp(80.0, 190.0);
        egui::ScrollArea::vertical()
            .id_salt("history_scroll")
            .auto_shrink([false, false])
            .max_height(history_height)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                if list_row(
                    ui,
                    "État initial",
                    current_state == 0,
                    current_state != 0,
                    Some(Icon::NewFile),
                    history_atlas.as_ref(),
                )
                .clicked()
                    && current_state != 0
                {
                    jump_target = Some(0);
                }
                for entry in entries {
                    let prefix = if entry.is_redo { "R : " } else { "U : " };
                    let label = format!("{prefix}{}", entry.label);
                    if list_row(
                        ui,
                        &label,
                        entry.state_index == current_state,
                        entry.state_index != current_state,
                        Some(entry.icon),
                        history_atlas.as_ref(),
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
                }
            });
        if let Some(target) = jump_target {
            self.jump_history(device, queue, target);
        }
    }
}
