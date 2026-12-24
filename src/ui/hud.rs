//! HUD compact, notifications (toasts) et panneau de performance.
//!
//! Le HUD de statut (outil, dimensions ou coordonnees, zoom) n'est plus une
//! pastille flottante sur la toile : c'est le pied du panneau Réglages. Les
//! metriques detaillees vivent dans un popover ouvert depuis la barre
//! superieure, et les messages de statut en toasts.

use super::*;
use crate::ui::theme;
use egui::{Align2, Color32, FontId, Pos2, RichText, Vec2};

fn tool_presentation(tool: ActiveTool) -> (Icon, &'static str) {
    match tool {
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
    }
}

fn glass_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(30, 31, 38, 238))
        .stroke(egui::Stroke::new(1.0, theme::white_alpha(28)))
        .corner_radius(egui::CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(12, 6))
        .shadow(theme::floating_shadow())
}

impl DrawingApp {
    /// Pied de statut compact ancre en bas du panneau Réglages (bascule F3) :
    /// outil actif, coordonnees ou dimensions de la toile, zoom, pression et
    /// calque en edition de masque. Le texte se replie sur plusieurs lignes
    /// dans la largeur du panneau, sans jamais deborder.
    pub(super) fn status_footer(&mut self, ui: &mut egui::Ui) {
        let (tool_icon, tool_name) = tool_presentation(self.active_tool);
        let cur_canvas = self.canvas.screen_to_canvas(
            self.cursor_screen_pos,
            self.physical_screen_size,
            self.pan,
            self.zoom,
        );
        let is_inside_canvas = cur_canvas[0] >= 0.0
            && cur_canvas[0] < self.canvas.width as f32
            && cur_canvas[1] >= 0.0
            && cur_canvas[1] < self.canvas.height as f32;
        let atlas = self.icon_texture.clone();
        let muted = theme::TEXT_TERTIARY;
        let value_color = theme::TEXT_SECONDARY;
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 3.0);
            if let Some(atlas) = &atlas {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(13.0), egui::Sense::hover());
                egui::Image::new(atlas)
                    .uv(tool_icon.uv())
                    .fit_to_exact_size(rect.size())
                    .tint(theme::ACCENT_HOVER)
                    .paint_at(ui, rect);
            }
            ui.label(
                RichText::new(tool_name)
                    .size(11.5)
                    .color(theme::ACCENT_HOVER),
            );
            ui.label(RichText::new("|").size(11.0).color(muted));
            if is_inside_canvas {
                ui.label(
                    RichText::new(format!("X:{:<4.0} Y:{:<4.0}", cur_canvas[0], cur_canvas[1]))
                        .monospace()
                        .size(10.5)
                        .color(value_color),
                );
            } else {
                ui.label(
                    RichText::new(format!("{} x {} px", self.canvas.width, self.canvas.height))
                        .monospace()
                        .size(10.5)
                        .color(value_color),
                );
            }
            ui.label(RichText::new("|").size(11.0).color(muted));
            ui.label(
                RichText::new(format!("{:.0} %", self.zoom * 100.0))
                    .monospace()
                    .size(10.5)
                    .color(value_color),
            );
            if self.last_pressure > 0.01 {
                ui.label(RichText::new("|").size(11.0).color(muted));
                ui.label(
                    RichText::new(format!("Pen {:.0} %", self.last_pressure * 100.0))
                        .monospace()
                        .size(10.5)
                        .color(value_color),
                );
            }
            if let Some(idx) = self.canvas.mask_edit_target() {
                ui.label(RichText::new("|").size(11.0).color(muted));
                ui.label(
                    RichText::new(format!("Masque C{idx}"))
                        .size(11.0)
                        .color(theme::GREEN),
                );
            }
        });
    }

    /// Popover de performance detaille, ancre sous la barre superieure.
    pub(super) fn render_perf_popover(&mut self, ctx: &egui::Context, screen_rect: egui::Rect) {
        if !self.ui_visible || !self.perf_popover_open {
            return;
        }
        let width = 252.0_f32;
        let pos = Pos2::new(screen_rect.right() - 14.0, screen_rect.top() + 44.0);
        let mut close = false;
        egui::Area::new(egui::Id::unique("atelier_perf_popover"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .stroke(egui::Stroke::new(1.0, theme::white_alpha(26)))
                    .corner_radius(egui::CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(14))
                    .shadow(theme::soft_shadow())
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Performance")
                                    .size(13.5)
                                    .color(theme::TEXT_PRIMARY)
                                    .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::close_circle(ui, "Fermer").clicked() {
                                        close = true;
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        let rows = [
                            (
                                "Frame médiane".to_string(),
                                format!("{:.2} ms", self.perf.median_ms()),
                            ),
                            (
                                "Frame p95".to_string(),
                                format!("{:.2} ms", self.perf.p95_ms()),
                            ),
                            (
                                "Poll GPU".to_string(),
                                format!("{:.2} ms", self.perf.gpu_poll_ms()),
                            ),
                            (
                                "Dabs / frame".to_string(),
                                format!("{}", self.perf.dabs_last_frame()),
                            ),
                            (
                                "Annuler / Rétablir".to_string(),
                                format!(
                                    "{} / {}",
                                    self.canvas.undo_stack.len(),
                                    self.canvas.redo_stack.len()
                                ),
                            ),
                        ];
                        for (label, value) in rows {
                            perf_row(ui, &label, &value, theme::TEXT_SECONDARY);
                        }
                        ui.add_space(6.0);
                        theme::section_label(ui, "PHASES P95");
                        ui.add_space(2.0);
                        let phases = [
                            ("Dabs", self.perf.dabs_p95_ms()),
                            ("Autosave", self.perf.autosave_p95_ms()),
                            ("Composite", self.perf.composite_p95_ms()),
                            ("Interface", self.perf.ui_p95_ms()),
                            ("Rendu", self.perf.render_p95_ms()),
                            ("Present", self.perf.present_p95_ms()),
                            ("Poll", self.perf.poll_p95_ms()),
                        ];
                        for (label, value) in phases {
                            perf_row(ui, label, &format!("{value:.2} ms"), theme::TEXT_SECONDARY);
                        }
                    });
            });
        if close {
            self.perf_popover_open = false;
        }
    }

    /// Notification (toast) en bas de la zone de toile, au-dessus du Dock.
    pub(super) fn render_toast(&mut self, ctx: &egui::Context, viewport_rect: egui::Rect) {
        if !self.ui_visible {
            return;
        }
        let Some((message, time)) = &self.status_message else {
            return;
        };
        if time.elapsed().as_secs_f32() >= 4.0 {
            return;
        }
        let message = message.clone();
        let atlas = self.icon_texture.clone();
        let anchor = Pos2::new(viewport_rect.center().x, viewport_rect.bottom() - 40.0);
        let max_width = (viewport_rect.width() * 0.55).clamp(220.0, 560.0);
        egui::Area::new(egui::Id::unique("atelier_status_toast"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(anchor)
            .show(ctx, |ui| {
                glass_frame().show(ui, |ui| {
                    ui.set_max_width(max_width);
                    ui.horizontal(|ui| {
                        if let Some(atlas) = &atlas {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(15.0), egui::Sense::hover());
                            egui::Image::new(atlas)
                                .uv(Icon::Validate.uv())
                                .fit_to_exact_size(rect.size())
                                .tint(theme::GREEN)
                                .paint_at(ui, rect);
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(message).size(12.5).color(theme::TEXT_PRIMARY),
                            )
                            .wrap(),
                        );
                    });
                });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

fn perf_row(ui: &mut egui::Ui, label: &str, value: &str, value_color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.0).color(theme::TEXT_SECONDARY));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(value)
                    .font(FontId::monospace(11.5))
                    .color(value_color),
            );
        });
    });
}
