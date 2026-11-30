use super::*;

impl DrawingApp {
    pub(super) fn render_canvas_overlay(
        &mut self,
        root_ui: &mut egui::Ui,
        ppp: f32,
        physical_screen_size: [f32; 2],
        canvas_content_rect: egui::Rect,
        viewport_rect: egui::Rect,
    ) {
        // Rendu interactif du Gizmo de transformation et des tracés de sélection en cours (R3)
        let painter = root_ui.painter();

        // 0. Quadrillage mi-transparent lorsque le zoom s'approche des pixels (>= 3.0x)
        // Strictement clippé et borné à la zone centrale visible de la toile
        if self.show_pixel_grid {
            render_pixel_grid(
                painter,
                canvas_content_rect,
                &self.canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
        }

        let content_painter = painter.with_clip_rect(canvas_content_rect);

        // 0b. Guides de symetrie : axes d'invariance du mode courant.
        if self.show_symmetry_guides {
            let guide_color = egui::Color32::from_rgba_premultiplied(110, 190, 255, 130);
            for (start, end) in self
                .symmetry_settings
                .mode
                .guide_segments(self.canvas.width, self.canvas.height)
            {
                let p0 = self.canvas.canvas_to_egui_point(
                    start,
                    physical_screen_size,
                    self.pan,
                    self.zoom,
                    ppp,
                );
                let p1 = self.canvas.canvas_to_egui_point(
                    end,
                    physical_screen_size,
                    self.pan,
                    self.zoom,
                    ppp,
                );
                content_painter.line_segment([p0, p1], egui::Stroke::new(1.0, guide_color));
            }
        }

        // 1. Prévisualisation rectangle de sélection en cours
        if let (Some(start), Some(curr)) = (self.rect_select_start, self.rect_select_current) {
            let sc_start = self.canvas.canvas_to_egui_point(
                start,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let sc_curr = self.canvas.canvas_to_egui_point(
                curr,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
            content_painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                egui::StrokeKind::Inside,
            );
        }

        // 2. Prévisualisation lasso de sélection en cours
        if !self.lasso_points.is_empty() {
            let s_pts: Vec<egui::Pos2> = self
                .lasso_points
                .iter()
                .map(|p| {
                    self.canvas.canvas_to_egui_point(
                        *p,
                        physical_screen_size,
                        self.pan,
                        self.zoom,
                        ppp,
                    )
                })
                .collect();
            for i in 0..s_pts.len() - 1 {
                content_painter.line_segment(
                    [s_pts[i], s_pts[i + 1]],
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                );
            }
            // Ligne dynamique reliant le dernier point au curseur souris actuel pour éliminer tout retard perçu
            if let Some(last_egui_pos) = s_pts.last() {
                let cursor_egui_pos = root_ui
                    .ctx()
                    .input(|i| i.pointer.latest_pos())
                    .unwrap_or_else(|| {
                        egui::pos2(
                            self.cursor_screen_pos[0] / ppp,
                            self.cursor_screen_pos[1] / ppp,
                        )
                    });
                content_painter.line_segment(
                    [*last_egui_pos, cursor_egui_pos],
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(50, 150, 255)),
                );
            }
        }

        // 2b. Aperçu des formes géométriques en cours de clic-glisser.
        if let (Some(start), Some(curr)) = (self.shape_start, self.shape_current) {
            let (start, curr) =
                constrain_shape_endpoints(start, curr, self.input_modifiers.shape());
            let sc_start = self.canvas.canvas_to_egui_point(
                start,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let sc_curr = self.canvas.canvas_to_egui_point(
                curr,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let stroke = egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 205, 90));
            match self.active_shape_kind() {
                Some(ShapeKind::Line) => {
                    let preview_width =
                        (self.shape_settings.stroke_width * self.zoom).clamp(1.0, 64.0);
                    let preview_stroke =
                        egui::Stroke::new(preview_width, egui::Color32::from_rgb(255, 205, 90));
                    let mut points: Vec<egui::Pos2> = self
                        .polyline_points
                        .iter()
                        .map(|p| {
                            self.canvas.canvas_to_egui_point(
                                *p,
                                physical_screen_size,
                                self.pan,
                                self.zoom,
                                ppp,
                            )
                        })
                        .collect();
                    if points.is_empty() {
                        points.push(sc_start);
                    }
                    points.push(sc_curr);
                    for pair in points.windows(2) {
                        content_painter.line_segment([pair[0], pair[1]], preview_stroke);
                    }
                }
                Some(ShapeKind::Rectangle) => {
                    let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
                    if self.shape_settings.filled {
                        content_painter.rect_filled(
                            rect,
                            0.0,
                            egui::Color32::from_rgba_unmultiplied(255, 205, 90, 70),
                        );
                    }
                    content_painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
                }
                Some(ShapeKind::Ellipse) => {
                    let rect = egui::Rect::from_two_pos(sc_start, sc_curr);
                    let center = rect.center();
                    let rx = rect.width() * 0.5;
                    let ry = rect.height() * 0.5;
                    let points: Vec<egui::Pos2> = (0..=64)
                        .map(|i| {
                            let theta = std::f32::consts::TAU * i as f32 / 64.0;
                            egui::pos2(center.x + rx * theta.cos(), center.y + ry * theta.sin())
                        })
                        .collect();
                    for pair in points.windows(2) {
                        content_painter.line_segment([pair[0], pair[1]], stroke);
                    }
                }
                None => {}
            }
        }

        // 3. Rendu du Gizmo de transformation si active
        if self.canvas.transform_session.is_active {
            let corners = self.canvas.transform_session.get_corners();
            let s_corners: Vec<egui::Pos2> = corners
                .iter()
                .map(|c| {
                    self.canvas.canvas_to_egui_point(
                        *c,
                        physical_screen_size,
                        self.pan,
                        self.zoom,
                        ppp,
                    )
                })
                .collect();

            // Bordures orientées du rectangle
            content_painter.line_segment(
                [s_corners[0], s_corners[1]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[1], s_corners[2]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[2], s_corners[3]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.line_segment(
                [s_corners[3], s_corners[0]],
                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
            );

            // Poignées de coin (carrés blancs bordés de bleu)
            for sc in &s_corners {
                let r = egui::Rect::from_center_size(*sc, egui::vec2(10.0, 10.0));
                content_painter.rect_filled(r, 2.0, egui::Color32::WHITE);
                content_painter.rect_stroke(
                    r,
                    2.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
                    egui::StrokeKind::Inside,
                );
            }

            // Poignée de rotation (ligne + cercle au sommet)
            let rot_canvas = self.canvas.transform_session.get_rotate_handle_pos();
            let rot_pos = self.canvas.canvas_to_egui_point(
                rot_canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
            );
            let top_center = egui::pos2(
                (s_corners[0].x + s_corners[1].x) * 0.5,
                (s_corners[0].y + s_corners[1].y) * 0.5,
            );
            content_painter.line_segment(
                [top_center, rot_pos],
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
            );
            content_painter.circle_filled(rot_pos, 6.0, egui::Color32::WHITE);
            content_painter.circle_stroke(
                rot_pos,
                6.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(0, 150, 255)),
            );
        }

        // 4. Règles graduées sur les bords de la zone de dessin (Affichage)
        if self.show_rulers && viewport_rect.width() > 60.0 && viewport_rect.height() > 60.0 {
            render_rulers(
                painter,
                viewport_rect,
                &self.canvas,
                physical_screen_size,
                self.pan,
                self.zoom,
                ppp,
                self.cursor_screen_pos,
            );
        }

        // 5. Pilule HUD d'informations, de statut et de performance en bas du canevas
        if self.ui_visible && self.hud_visible && canvas_content_rect.width() > 320.0 {
            render_canvas_hud_pill(root_ui, canvas_content_rect, self);
        }
    }
}

/// Rendu de la loupe circulaire grossissante avec grille de pixels 9x9, réticule et badge hexadécimal
pub(super) fn render_circular_loupe(
    ui: &mut egui::Ui,
    cursor_pos: [f32; 2],
    center_rgb: [f32; 3],
    patch: &[[u8; 4]],
) {
    let screen_rect = ui
        .ctx()
        .input(|i| i.raw.screen_rect)
        .unwrap_or(ui.clip_rect());
    let r_lens = 46.0;

    // Décalage de la loupe par rapport au curseur pour ne pas masquer la zone sous la pointe
    let mut loupe_center = egui::pos2(cursor_pos[0] + 55.0, cursor_pos[1] - 55.0);

    // Maintien dans les limites de l'écran
    if loupe_center.x + r_lens + 10.0 > screen_rect.max.x {
        loupe_center.x = cursor_pos[0] - 55.0;
    }
    if loupe_center.y - r_lens - 10.0 < screen_rect.min.y {
        loupe_center.y = cursor_pos[1] + 55.0;
    }
    if loupe_center.y + r_lens + 40.0 > screen_rect.max.y {
        loupe_center.y = cursor_pos[1] - 55.0;
    }

    let painter = ui.painter();

    // 1. Ombre circulaire
    painter.circle_stroke(
        loupe_center,
        r_lens + 2.0,
        egui::Stroke::new(6.0, egui::Color32::from_black_alpha(100)),
    );

    // 2. Grille de pixels grossis (9x9)
    let cell_size = 10.0;
    let grid_half = 45.0;

    if patch.len() >= 81 {
        for row in 0..9 {
            for col in 0..9 {
                let idx = row * 9 + col;
                let p_min = egui::pos2(
                    loupe_center.x - grid_half + col as f32 * cell_size,
                    loupe_center.y - grid_half + row as f32 * cell_size,
                );
                let cell_rect = egui::Rect::from_min_size(p_min, egui::vec2(cell_size, cell_size));
                let cell_center = cell_rect.center();

                // N'affiche que les cellules dont le centre se situe dans le disque de la lentille
                if (cell_center - loupe_center).length() <= r_lens + 2.0 {
                    let rgba = patch[idx];
                    let col32 =
                        egui::Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
                    painter.rect_filled(cell_rect, 0.0, col32);
                    painter.rect_stroke(
                        cell_rect,
                        0.0,
                        egui::Stroke::new(0.5, egui::Color32::from_black_alpha(40)),
                        egui::StrokeKind::Middle,
                    );
                }
            }
        }
    }

    // 3. Réticule central à fort contraste autour du pixel central (row=4, col=4)
    let center_min = egui::pos2(loupe_center.x - 5.0, loupe_center.y - 5.0);
    let center_rect = egui::Rect::from_min_size(center_min, egui::vec2(cell_size, cell_size));
    painter.rect_stroke(
        center_rect,
        0.0,
        egui::Stroke::new(2.0, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );
    painter.rect_stroke(
        center_rect.expand(1.0),
        0.0,
        egui::Stroke::new(1.0, egui::Color32::BLACK),
        egui::StrokeKind::Outside,
    );

    // Repères en croix
    let tick_stroke_white = egui::Stroke::new(1.5, egui::Color32::WHITE);
    let tick_stroke_black = egui::Stroke::new(1.5, egui::Color32::BLACK);
    painter.line_segment(
        [
            egui::pos2(loupe_center.x - 16.0, loupe_center.y),
            egui::pos2(loupe_center.x - 6.0, loupe_center.y),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x - 15.0, loupe_center.y),
            egui::pos2(loupe_center.x - 6.0, loupe_center.y),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x + 6.0, loupe_center.y),
            egui::pos2(loupe_center.x + 16.0, loupe_center.y),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x + 6.0, loupe_center.y),
            egui::pos2(loupe_center.x + 15.0, loupe_center.y),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y - 16.0),
            egui::pos2(loupe_center.x, loupe_center.y - 6.0),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y - 15.0),
            egui::pos2(loupe_center.x, loupe_center.y - 6.0),
        ],
        tick_stroke_white,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y + 6.0),
            egui::pos2(loupe_center.x, loupe_center.y + 16.0),
        ],
        tick_stroke_black,
    );
    painter.line_segment(
        [
            egui::pos2(loupe_center.x, loupe_center.y + 6.0),
            egui::pos2(loupe_center.x, loupe_center.y + 15.0),
        ],
        tick_stroke_white,
    );

    // 4. Monture circulaire de la lentille (multi-anneaux blanc/gris)
    painter.circle_stroke(
        loupe_center,
        r_lens,
        egui::Stroke::new(3.0, egui::Color32::WHITE),
    );
    painter.circle_stroke(
        loupe_center,
        r_lens - 1.5,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
    );
    painter.circle_stroke(
        loupe_center,
        r_lens + 1.5,
        egui::Stroke::new(1.0, egui::Color32::from_gray(90)),
    );

    // 5. Badge sous la lentille affichant le code hexadécimal et l'échantillon de couleur
    let badge_rect = egui::Rect::from_center_size(
        egui::pos2(loupe_center.x, loupe_center.y + r_lens + 18.0),
        egui::vec2(110.0, 24.0),
    );
    painter.rect_filled(badge_rect, 6.0, egui::Color32::from_black_alpha(225));
    painter.rect_stroke(
        badge_rect,
        6.0,
        egui::Stroke::new(1.0, egui::Color32::from_gray(120)),
        egui::StrokeKind::Inside,
    );

    let r_u8 = (center_rgb[0] * 255.0).round().clamp(0.0, 255.0) as u8;
    let g_u8 = (center_rgb[1] * 255.0).round().clamp(0.0, 255.0) as u8;
    let b_u8 = (center_rgb[2] * 255.0).round().clamp(0.0, 255.0) as u8;

    let swatch_rect = egui::Rect::from_center_size(
        egui::pos2(badge_rect.min.x + 14.0, badge_rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    let center_color32 = egui::Color32::from_rgb(r_u8, g_u8, b_u8);
    painter.rect_filled(swatch_rect, 3.0, center_color32);
    painter.rect_stroke(
        swatch_rect,
        3.0,
        egui::Stroke::new(1.0, egui::Color32::WHITE),
        egui::StrokeKind::Inside,
    );

    let hex_text = format!("#{:02X}{:02X}{:02X}", r_u8, g_u8, b_u8);
    painter.text(
        egui::pos2(badge_rect.min.x + 28.0, badge_rect.center().y),
        egui::Align2::LEFT_CENTER,
        hex_text,
        egui::FontId::monospace(13.0),
        egui::Color32::WHITE,
    );
}

const RULER_THICKNESS: f32 = 20.0;

/// Rendu des règles de mesure graduées en pixels sur les bords supérieur et gauche
fn render_rulers(
    painter: &egui::Painter,
    viewport_rect: egui::Rect,
    canvas: &Canvas,
    physical_screen_size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    ppp: f32,
    cursor_screen_pos: [f32; 2],
) {
    let top_ruler_rect = egui::Rect::from_min_max(
        egui::pos2(viewport_rect.left() + RULER_THICKNESS, viewport_rect.top()),
        egui::pos2(viewport_rect.right(), viewport_rect.top() + RULER_THICKNESS),
    );
    let left_ruler_rect = egui::Rect::from_min_max(
        egui::pos2(viewport_rect.left(), viewport_rect.top() + RULER_THICKNESS),
        egui::pos2(
            viewport_rect.left() + RULER_THICKNESS,
            viewport_rect.bottom(),
        ),
    );
    let corner_rect = egui::Rect::from_min_max(
        viewport_rect.min,
        egui::pos2(
            viewport_rect.left() + RULER_THICKNESS,
            viewport_rect.top() + RULER_THICKNESS,
        ),
    );

    let top_painter = painter.with_clip_rect(top_ruler_rect);
    let left_painter = painter.with_clip_rect(left_ruler_rect);
    let corner_painter = painter.with_clip_rect(corner_rect);

    let ruler_bg = egui::Color32::from_rgb(24, 25, 29);
    let ruler_border = egui::Stroke::new(1.0, egui::Color32::from_rgb(46, 49, 57));
    let tick_major = egui::Stroke::new(1.0, egui::Color32::from_rgb(130, 135, 150));
    let tick_minor = egui::Stroke::new(1.0, egui::Color32::from_rgb(70, 75, 88));
    let text_color = egui::Color32::from_rgb(160, 165, 178);
    let font_id_h = egui::FontId::monospace(8.0);
    let font_id_v = egui::FontId::monospace(7.5);

    // Dessin des fonds des règles avec bordures discrètes
    top_painter.rect_filled(top_ruler_rect, 0.0, ruler_bg);
    top_painter.line_segment(
        [top_ruler_rect.left_bottom(), top_ruler_rect.right_bottom()],
        ruler_border,
    );

    left_painter.rect_filled(left_ruler_rect, 0.0, ruler_bg);
    left_painter.line_segment(
        [left_ruler_rect.right_top(), left_ruler_rect.right_bottom()],
        ruler_border,
    );

    corner_painter.rect_filled(corner_rect, 0.0, egui::Color32::from_rgb(28, 30, 35));
    corner_painter.rect_stroke(corner_rect, 0.0, ruler_border, egui::StrokeKind::Inside);
    corner_painter.text(
        corner_rect.center(),
        egui::Align2::CENTER_CENTER,
        "px",
        font_id_h.clone(),
        egui::Color32::from_rgb(130, 135, 145),
    );

    // Détermination de l'intervalle de graduation selon le zoom
    let (major_step, minor_step) = if zoom >= 8.0 {
        (10, 2)
    } else if zoom >= 4.0 {
        (25, 5)
    } else if zoom >= 1.5 {
        (50, 10)
    } else if zoom >= 0.7 {
        (100, 20)
    } else if zoom >= 0.3 {
        (250, 50)
    } else if zoom >= 0.15 {
        (500, 100)
    } else {
        (1000, 200)
    };

    // Coordonnées visibles de la toile sur l'écran
    let visible_canvas_min = canvas.screen_to_canvas(
        [viewport_rect.left() * ppp, viewport_rect.top() * ppp],
        physical_screen_size,
        pan,
        zoom,
    );
    let visible_canvas_max = canvas.screen_to_canvas(
        [viewport_rect.right() * ppp, viewport_rect.bottom() * ppp],
        physical_screen_size,
        pan,
        zoom,
    );

    let start_x = ((visible_canvas_min[0] / minor_step as f32).floor() as i32) * minor_step;
    let end_x = ((visible_canvas_max[0] / minor_step as f32).ceil() as i32) * minor_step;

    // Règle horizontale (Haut)
    for cx in (start_x..=end_x).step_by(minor_step as usize) {
        let sc_pt =
            canvas.canvas_to_egui_point([cx as f32, 0.0], physical_screen_size, pan, zoom, ppp);
        let screen_x = sc_pt.x;
        if screen_x < top_ruler_rect.left() || screen_x > top_ruler_rect.right() {
            continue;
        }

        let is_major = cx % major_step == 0;
        let tick_len = if is_major { 6.5 } else { 3.5 };
        let stroke = if is_major { tick_major } else { tick_minor };

        top_painter.line_segment(
            [
                egui::pos2(screen_x, top_ruler_rect.bottom() - tick_len),
                egui::pos2(screen_x, top_ruler_rect.bottom()),
            ],
            stroke,
        );

        if is_major {
            top_painter.text(
                egui::pos2(screen_x + 3.0, top_ruler_rect.top() + 1.0),
                egui::Align2::LEFT_TOP,
                format!("{}", cx),
                font_id_h.clone(),
                text_color,
            );
        }
    }

    let start_y = ((visible_canvas_min[1] / minor_step as f32).floor() as i32) * minor_step;
    let end_y = ((visible_canvas_max[1] / minor_step as f32).ceil() as i32) * minor_step;

    // Règle verticale (Gauche) - Affichage vertical empilé pour éliminer tout débordement
    for cy in (start_y..=end_y).step_by(minor_step as usize) {
        let sc_pt =
            canvas.canvas_to_egui_point([0.0, cy as f32], physical_screen_size, pan, zoom, ppp);
        let screen_y = sc_pt.y;
        if screen_y < left_ruler_rect.top() || screen_y > left_ruler_rect.bottom() {
            continue;
        }

        let is_major = cy % major_step == 0;
        let tick_len = if is_major { 6.0 } else { 3.5 };
        let stroke = if is_major { tick_major } else { tick_minor };

        left_painter.line_segment(
            [
                egui::pos2(left_ruler_rect.right() - tick_len, screen_y),
                egui::pos2(left_ruler_rect.right(), screen_y),
            ],
            stroke,
        );

        if is_major {
            let s = format!("{}", cy);
            let char_h = 7.5;
            let total_h = s.len() as f32 * char_h;
            let start_ty = screen_y - total_h * 0.5;
            for (ci, ch) in s.chars().enumerate() {
                let ty = start_ty + ci as f32 * char_h;
                if ty >= left_ruler_rect.top() && ty <= left_ruler_rect.bottom() - char_h {
                    left_painter.text(
                        egui::pos2(left_ruler_rect.left() + 5.5, ty),
                        egui::Align2::CENTER_TOP,
                        ch.to_string(),
                        font_id_v.clone(),
                        text_color,
                    );
                }
            }
        }
    }

    // Repères dynamiques du pointeur courant sur les règles
    let cursor_canvas = canvas.screen_to_canvas(cursor_screen_pos, physical_screen_size, pan, zoom);
    let cur_egui_pt =
        canvas.canvas_to_egui_point(cursor_canvas, physical_screen_size, pan, zoom, ppp);

    let indicator_color = egui::Color32::from_rgb(0, 180, 255);
    let ind_stroke = egui::Stroke::new(1.5, indicator_color);

    if cur_egui_pt.x >= top_ruler_rect.left() && cur_egui_pt.x <= top_ruler_rect.right() {
        top_painter.line_segment(
            [
                egui::pos2(cur_egui_pt.x, top_ruler_rect.top()),
                egui::pos2(cur_egui_pt.x, top_ruler_rect.bottom()),
            ],
            ind_stroke,
        );
    }

    if cur_egui_pt.y >= left_ruler_rect.top() && cur_egui_pt.y <= left_ruler_rect.bottom() {
        left_painter.line_segment(
            [
                egui::pos2(left_ruler_rect.left(), cur_egui_pt.y),
                egui::pos2(left_ruler_rect.right(), cur_egui_pt.y),
            ],
            ind_stroke,
        );
    }
}

/// Rendu du quadrillage mi-transparent lorsque le zoom s'approche des pixels individuels (>= 3.0x)
/// Strictement clippé et borné à la zone centrale visible de la toile
fn render_pixel_grid(
    painter: &egui::Painter,
    canvas_content_rect: egui::Rect,
    canvas: &Canvas,
    physical_screen_size: [f32; 2],
    pan: [f32; 2],
    zoom: f32,
    ppp: f32,
) {
    if zoom < 3.0 {
        return;
    }

    let grid_painter = painter.with_clip_rect(canvas_content_rect);

    let phys_min = [
        canvas_content_rect.min.x * ppp,
        canvas_content_rect.min.y * ppp,
    ];
    let phys_max = [
        canvas_content_rect.max.x * ppp,
        canvas_content_rect.max.y * ppp,
    ];

    let top_left = canvas.screen_to_canvas(phys_min, physical_screen_size, pan, zoom);
    let bottom_right = canvas.screen_to_canvas(phys_max, physical_screen_size, pan, zoom);

    let min_x = (top_left[0].floor() as i32).clamp(0, canvas.width as i32);
    let max_x = (bottom_right[0].ceil() as i32).clamp(0, canvas.width as i32);
    let min_y = (top_left[1].floor() as i32).clamp(0, canvas.height as i32);
    let max_y = (bottom_right[1].ceil() as i32).clamp(0, canvas.height as i32);

    let count_x = max_x - min_x;
    let count_y = max_y - min_y;

    // Ne dessine la grille que si le nombre de lignes à l'écran reste borné pour des performances optimales
    if count_x > 0 && count_y > 0 && count_x <= 400 && count_y <= 400 {
        // Fondu progressif entre 3.0x et 6.0x (semi-transparent)
        let alpha_factor = ((zoom - 3.0) / 3.0).clamp(0.0, 1.0);
        let alpha_u8 = (alpha_factor * 60.0) as u8;
        let grid_stroke = egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(200, 205, 220, alpha_u8),
        );

        for x in min_x..=max_x {
            let p_top = canvas.canvas_to_egui_point(
                [x as f32, min_y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            let p_bot = canvas.canvas_to_egui_point(
                [x as f32, max_y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            grid_painter.line_segment([p_top, p_bot], grid_stroke);
        }

        for y in min_y..=max_y {
            let p_left = canvas.canvas_to_egui_point(
                [min_x as f32, y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            let p_right = canvas.canvas_to_egui_point(
                [max_x as f32, y as f32],
                physical_screen_size,
                pan,
                zoom,
                ppp,
            );
            grid_painter.line_segment([p_left, p_right], grid_stroke);
        }
    }
}

/// Rendu d'une pilule HUD moderne et semi-transparente en bas du canevas.
///
/// Tous les pictogrammes proviennent de l'atlas procédural : aucune emoji,
/// aucun glyphe texte. Les métriques sont lues dans le ring buffer `PerfStats`.
fn render_canvas_hud_pill(
    root_ui: &mut egui::Ui,
    canvas_content_rect: egui::Rect,
    app: &DrawingApp,
) {
    let cur_canvas = app.canvas.screen_to_canvas(
        app.cursor_screen_pos,
        app.physical_screen_size,
        app.pan,
        app.zoom,
    );
    let is_inside_canvas = cur_canvas[0] >= 0.0
        && cur_canvas[0] < app.canvas.width as f32
        && cur_canvas[1] >= 0.0
        && cur_canvas[1] < app.canvas.height as f32;

    let (tool_icon, tool_name) = match app.active_tool {
        ActiveTool::Brush => (Icon::Brush, "Pinceau"),
        ActiveTool::Eraser => (Icon::Eraser, "Gomme"),
        ActiveTool::BucketFill => (Icon::PaintBucket, "Remplir"),
        ActiveTool::Pipette => (Icon::Pipette, "Pipette"),
        ActiveTool::Pan => (Icon::Pan, "Vue"),
        ActiveTool::RectSelection => (Icon::SelectRect, "Rectangle"),
        ActiveTool::LassoSelection => (Icon::Lasso, "Lasso"),
        ActiveTool::Transform => (Icon::Transform, "Transf."),
        ActiveTool::Line => (Icon::Line, "Ligne"),
        ActiveTool::Rectangle => (Icon::Rectangle, "Rectangle"),
        ActiveTool::Ellipse => (Icon::Ellipse, "Ellipse"),
    };

    let accent = egui::Color32::from_rgb(95, 175, 255);
    let muted = egui::Color32::from_rgb(176, 184, 200);
    let separator = egui::Color32::from_rgb(60, 65, 75);
    let icon_color = egui::Color32::from_rgb(120, 210, 255);

    let hud_pos = egui::pos2(
        canvas_content_rect.center().x,
        canvas_content_rect.bottom() - 16.0,
    );

    let hud_frame = egui::Frame::new()
        .fill(egui::Color32::from_rgba_unmultiplied(22, 24, 29, 215))
        .stroke(egui::Stroke::new(
            1.0,
            egui::Color32::from_rgba_unmultiplied(75, 80, 95, 170),
        ))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(12, 6));

    let paint_icon = |ui: &mut egui::Ui, icon: Icon, color: egui::Color32| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        app.draw_icon(ui, icon, rect, color);
    };

    egui::Area::new(egui::Id::unique("canvas_hud_pill"))
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(hud_pos)
        .show(root_ui.ctx(), |ui| {
            hud_frame.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 2.0);

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        paint_icon(ui, tool_icon, accent);
                        ui.colored_label(accent, tool_name);
                        ui.colored_label(separator, "|");

                        if is_inside_canvas {
                            ui.monospace(format!(
                                "X:{:<4.0} Y:{:<4.0}",
                                cur_canvas[0], cur_canvas[1]
                            ));
                        } else {
                            ui.label(format!("{} x {} px", app.canvas.width, app.canvas.height));
                        }
                        ui.colored_label(separator, "|");
                        ui.monospace(format!("{:.0}%", app.zoom * 100.0));

                        if app.last_pressure > 0.01 {
                            ui.colored_label(separator, "|");
                            ui.monospace(format!("Pen: {:.0}%", app.last_pressure * 100.0));
                        }
                        if let Some(idx) = app.canvas.mask_edit_target() {
                            ui.colored_label(separator, "|");
                            ui.colored_label(
                                egui::Color32::from_rgb(120, 210, 160),
                                format!("Masque C{idx}"),
                            );
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        paint_icon(ui, Icon::Performance, icon_color);
                        ui.monospace(format!(
                            "frame méd {:.1} ms | p95 {:.1} ms | poll GPU {:.2} ms",
                            app.perf.median_ms(),
                            app.perf.p95_ms(),
                            app.perf.gpu_poll_ms(),
                        ));
                        ui.colored_label(separator, "|");
                        paint_icon(ui, Icon::Brush, muted);
                        ui.monospace(format!("{} dabs/frame", app.perf.dabs_last_frame()));
                        ui.colored_label(separator, "|");
                        paint_icon(ui, Icon::Undo, muted);
                        ui.monospace(app.canvas.undo_stack.len().to_string());
                        paint_icon(ui, Icon::Redo, muted);
                        ui.monospace(app.canvas.redo_stack.len().to_string());
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 0.0);
                        ui.monospace(format!(
                            "p95 phases : dabs {:.2} | autosave {:.2} | composite {:.2} | ui {:.2} | rendu {:.2} | present {:.2} | poll {:.2} ms",
                            app.perf.dabs_p95_ms(),
                            app.perf.autosave_p95_ms(),
                            app.perf.composite_p95_ms(),
                            app.perf.ui_p95_ms(),
                            app.perf.render_p95_ms(),
                            app.perf.present_p95_ms(),
                            app.perf.poll_p95_ms(),
                        ));
                    });

                    if let Some((msg, time)) = &app.status_message
                        && time.elapsed().as_secs() < 4
                    {
                        ui.horizontal(|ui| {
                            paint_icon(ui, Icon::Validate, egui::Color32::from_rgb(80, 200, 120));
                            ui.colored_label(egui::Color32::from_rgb(80, 200, 120), msg);
                        });
                    }
                });
            });
        });
}
