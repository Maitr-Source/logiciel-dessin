use crate::drawing::color::hsv_to_rgb;

/// Drag target state for the custom HSV widget
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HsvDragMode {
    HueRing,
    SvSquare,
}

/// Custom interactive egui HSV widget:
/// - Outer Hue circle/ring (0 deg to 360 deg)
/// - Inner Saturation/Value square (X=Saturation 0..1, Y=Value 0..1)
/// - Rendered via egui painter / meshes
/// - Smooth drag interaction for both Hue ring and SV square
pub fn hsv_color_picker(ui: &mut egui::Ui, hsv: &mut [f32; 3], size: f32) -> egui::Response {
    let desired_size = egui::vec2(size, size);
    let (rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click_and_drag());

    let center = rect.center();
    let r_outer = size * 0.48;
    let r_inner = size * 0.36;
    let r_mid = (r_outer + r_inner) * 0.5;

    // Inscribed center square half-width
    let square_half = r_inner * 0.65;
    let square_rect =
        egui::Rect::from_center_size(center, egui::vec2(square_half * 2.0, square_half * 2.0));

    let drag_id = response.id.with("hsv_drag_mode");

    // Handle user interaction
    if (response.drag_started() || (response.clicked() && !response.dragged()))
        && let Some(pointer_pos) = response.interact_pointer_pos()
    {
        let delta = pointer_pos - center;
        let dist = delta.length();

        let mode = if dist >= r_inner - 3.0 {
            HsvDragMode::HueRing
        } else {
            HsvDragMode::SvSquare
        };
        ui.data_mut(|d| d.insert_temp(drag_id, mode));
    }

    if response.drag_stopped() {
        ui.data_mut(|d| {
            d.remove::<HsvDragMode>(drag_id);
        });
    }

    let active_mode: Option<HsvDragMode> = ui.data(|d| d.get_temp(drag_id));

    if (response.dragged() || response.clicked())
        && let Some(pointer_pos) = response.interact_pointer_pos()
    {
        let mode = active_mode.unwrap_or_else(|| {
            let delta = pointer_pos - center;
            if delta.length() >= r_inner - 3.0 {
                HsvDragMode::HueRing
            } else {
                HsvDragMode::SvSquare
            }
        });

        match mode {
            HsvDragMode::HueRing => {
                let delta = pointer_pos - center;
                let mut angle = delta.y.atan2(delta.x);
                if angle < 0.0 {
                    angle += std::f32::consts::TAU;
                }
                let deg = angle.to_degrees() % 360.0;
                if (hsv[0] - deg).abs() > 0.01 {
                    hsv[0] = deg;
                    response.mark_changed();
                }
            }
            HsvDragMode::SvSquare => {
                let s = ((pointer_pos.x - square_rect.min.x) / square_rect.width()).clamp(0.0, 1.0);
                let v = (1.0 - (pointer_pos.y - square_rect.min.y) / square_rect.height())
                    .clamp(0.0, 1.0);
                if (hsv[1] - s).abs() > 0.001 || (hsv[2] - v).abs() > 0.001 {
                    hsv[1] = s;
                    hsv[2] = v;
                    response.mark_changed();
                }
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);

        // 1. Draw outer Hue ring with smooth angular mesh segments
        let segments = 64;
        let mut ring_mesh = egui::Mesh::default();

        for i in 0..segments {
            let theta0 = (i as f32 / segments as f32) * std::f32::consts::TAU;
            let theta1 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;

            let h0 = theta0.to_degrees();
            let h1 = theta1.to_degrees();

            let rgb0 = hsv_to_rgb(h0, 1.0, 1.0);
            let rgb1 = hsv_to_rgb(h1, 1.0, 1.0);

            let c0 = egui::Color32::from_rgb(
                (rgb0[0] * 255.0).round() as u8,
                (rgb0[1] * 255.0).round() as u8,
                (rgb0[2] * 255.0).round() as u8,
            );
            let c1 = egui::Color32::from_rgb(
                (rgb1[0] * 255.0).round() as u8,
                (rgb1[1] * 255.0).round() as u8,
                (rgb1[2] * 255.0).round() as u8,
            );

            let cos0 = theta0.cos();
            let sin0 = theta0.sin();
            let cos1 = theta1.cos();
            let sin1 = theta1.sin();

            let p_in0 = center + egui::vec2(cos0 * r_inner, sin0 * r_inner);
            let p_out0 = center + egui::vec2(cos0 * r_outer, sin0 * r_outer);
            let p_out1 = center + egui::vec2(cos1 * r_outer, sin1 * r_outer);
            let p_in1 = center + egui::vec2(cos1 * r_inner, sin1 * r_inner);

            let base_idx = ring_mesh.vertices.len() as u32;
            ring_mesh.vertices.push(egui::epaint::Vertex {
                pos: p_in0,
                uv: egui::epaint::WHITE_UV,
                color: c0,
            });
            ring_mesh.vertices.push(egui::epaint::Vertex {
                pos: p_out0,
                uv: egui::epaint::WHITE_UV,
                color: c0,
            });
            ring_mesh.vertices.push(egui::epaint::Vertex {
                pos: p_out1,
                uv: egui::epaint::WHITE_UV,
                color: c1,
            });
            ring_mesh.vertices.push(egui::epaint::Vertex {
                pos: p_in1,
                uv: egui::epaint::WHITE_UV,
                color: c1,
            });

            ring_mesh.indices.push(base_idx);
            ring_mesh.indices.push(base_idx + 1);
            ring_mesh.indices.push(base_idx + 2);

            ring_mesh.indices.push(base_idx);
            ring_mesh.indices.push(base_idx + 2);
            ring_mesh.indices.push(base_idx + 3);
        }

        painter.add(egui::Shape::mesh(ring_mesh));

        // Outer and inner borders for crisp separation
        painter.circle_stroke(
            center,
            r_outer,
            egui::Stroke::new(1.0, egui::Color32::from_gray(60)),
        );
        painter.circle_stroke(
            center,
            r_inner,
            egui::Stroke::new(1.0, egui::Color32::from_gray(60)),
        );

        // Hue indicator notch on ring
        let cur_hue_rad = hsv[0].to_radians();
        let hue_indicator_pos =
            center + egui::vec2(cur_hue_rad.cos() * r_mid, cur_hue_rad.sin() * r_mid);
        painter.circle_filled(hue_indicator_pos, 4.5, egui::Color32::WHITE);
        painter.circle_stroke(
            hue_indicator_pos,
            4.5,
            egui::Stroke::new(1.5, egui::Color32::BLACK),
        );

        // 2. Draw inner Saturation / Value square via bilinear mesh
        let grid_steps = 12;
        let mut square_mesh = egui::Mesh::default();

        let cur_hue = hsv[0];
        let x_min = square_rect.min.x;
        let y_min = square_rect.min.y;
        let w = square_rect.width();
        let h = square_rect.height();

        for iy in 0..grid_steps {
            for ix in 0..grid_steps {
                let u0 = ix as f32 / grid_steps as f32;
                let u1 = (ix + 1) as f32 / grid_steps as f32;
                let v_top = 1.0 - (iy as f32 / grid_steps as f32);
                let v_bot = 1.0 - ((iy + 1) as f32 / grid_steps as f32);

                let c_tl = hsv_to_rgb(cur_hue, u0, v_top);
                let c_tr = hsv_to_rgb(cur_hue, u1, v_top);
                let c_bl = hsv_to_rgb(cur_hue, u0, v_bot);
                let c_br = hsv_to_rgb(cur_hue, u1, v_bot);

                let col_tl = egui::Color32::from_rgb(
                    (c_tl[0] * 255.0) as u8,
                    (c_tl[1] * 255.0) as u8,
                    (c_tl[2] * 255.0) as u8,
                );
                let col_tr = egui::Color32::from_rgb(
                    (c_tr[0] * 255.0) as u8,
                    (c_tr[1] * 255.0) as u8,
                    (c_tr[2] * 255.0) as u8,
                );
                let col_bl = egui::Color32::from_rgb(
                    (c_bl[0] * 255.0) as u8,
                    (c_bl[1] * 255.0) as u8,
                    (c_bl[2] * 255.0) as u8,
                );
                let col_br = egui::Color32::from_rgb(
                    (c_br[0] * 255.0) as u8,
                    (c_br[1] * 255.0) as u8,
                    (c_br[2] * 255.0) as u8,
                );

                let p_tl = egui::pos2(x_min + u0 * w, y_min + (1.0 - v_top) * h);
                let p_tr = egui::pos2(x_min + u1 * w, y_min + (1.0 - v_top) * h);
                let p_bl = egui::pos2(x_min + u0 * w, y_min + (1.0 - v_bot) * h);
                let p_br = egui::pos2(x_min + u1 * w, y_min + (1.0 - v_bot) * h);

                let base = square_mesh.vertices.len() as u32;
                square_mesh.vertices.push(egui::epaint::Vertex {
                    pos: p_tl,
                    uv: egui::epaint::WHITE_UV,
                    color: col_tl,
                });
                square_mesh.vertices.push(egui::epaint::Vertex {
                    pos: p_tr,
                    uv: egui::epaint::WHITE_UV,
                    color: col_tr,
                });
                square_mesh.vertices.push(egui::epaint::Vertex {
                    pos: p_br,
                    uv: egui::epaint::WHITE_UV,
                    color: col_br,
                });
                square_mesh.vertices.push(egui::epaint::Vertex {
                    pos: p_bl,
                    uv: egui::epaint::WHITE_UV,
                    color: col_bl,
                });

                square_mesh.indices.push(base);
                square_mesh.indices.push(base + 1);
                square_mesh.indices.push(base + 2);

                square_mesh.indices.push(base);
                square_mesh.indices.push(base + 2);
                square_mesh.indices.push(base + 3);
            }
        }

        painter.add(egui::Shape::mesh(square_mesh));
        painter.rect_stroke(
            square_rect,
            0.0,
            egui::Stroke::new(1.0, egui::Color32::from_gray(80)),
            egui::StrokeKind::Middle,
        );

        // SV indicator inside square
        let sv_pos = egui::pos2(
            square_rect.min.x + hsv[1].clamp(0.0, 1.0) * square_rect.width(),
            square_rect.min.y + (1.0 - hsv[2].clamp(0.0, 1.0)) * square_rect.height(),
        );

        painter.circle_stroke(sv_pos, 4.5, egui::Stroke::new(1.5, egui::Color32::BLACK));
        painter.circle_stroke(sv_pos, 3.5, egui::Stroke::new(1.5, egui::Color32::WHITE));
    }

    response
}
