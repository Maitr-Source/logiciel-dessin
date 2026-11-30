#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GizmoHandle {
    None,
    Translate,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Rotate,
}

/// Calcule les 4 coins du gizmo orienté en coordonnées canevas
pub(crate) fn corners(center: [f32; 2], size: [f32; 2], angle: f32) -> [[f32; 2]; 4] {
    let hw = size[0] * 0.5;
    let hh = size[1] * 0.5;
    let cos_a = angle.cos();
    let sin_a = angle.sin();

    let local_corners = [
        [-hw, -hh], // Top-Left
        [hw, -hh],  // Top-Right
        [hw, hh],   // Bottom-Right
        [-hw, hh],  // Bottom-Left
    ];

    let mut res = [[0.0, 0.0]; 4];
    for (i, lc) in local_corners.iter().enumerate() {
        let rx = lc[0] * cos_a - lc[1] * sin_a;
        let ry = lc[0] * sin_a + lc[1] * cos_a;
        res[i] = [center[0] + rx, center[1] + ry];
    }
    res
}

/// Calcule la position de la poignée de rotation
pub(crate) fn rotate_handle_pos(center: [f32; 2], size: [f32; 2], angle: f32) -> [f32; 2] {
    let hh = size[1] * 0.5 + 24.0;
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let rx = -sin_a * -hh;
    let ry = cos_a * -hh;
    [center[0] + rx, center[1] + ry]
}

/// Détecte la poignée survolée ou cliquée
pub(crate) fn hit_test(
    center: [f32; 2],
    size: [f32; 2],
    angle: f32,
    canvas_pt: [f32; 2],
    hit_radius: f32,
) -> GizmoHandle {
    // Test poignée de rotation
    let rot_pos = rotate_handle_pos(center, size, angle);
    let rdx = canvas_pt[0] - rot_pos[0];
    let rdy = canvas_pt[1] - rot_pos[1];
    if (rdx * rdx + rdy * rdy).sqrt() <= hit_radius * 1.5 {
        return GizmoHandle::Rotate;
    }

    // Test des 4 coins
    let corners = corners(center, size, angle);
    let corner_handles = [
        GizmoHandle::TopLeft,
        GizmoHandle::TopRight,
        GizmoHandle::BottomRight,
        GizmoHandle::BottomLeft,
    ];

    for (i, c) in corners.iter().enumerate() {
        let dx = canvas_pt[0] - c[0];
        let dy = canvas_pt[1] - c[1];
        if (dx * dx + dy * dy).sqrt() <= hit_radius {
            return corner_handles[i];
        }
    }

    // Test intérieur de la boîte (translation)
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let dx = canvas_pt[0] - center[0];
    let dy = canvas_pt[1] - center[1];
    let local_x = dx * cos_a + dy * sin_a;
    let local_y = -dx * sin_a + dy * cos_a;

    let hw = size[0] * 0.5;
    let hh = size[1] * 0.5;
    if local_x.abs() <= hw && local_y.abs() <= hh {
        return GizmoHandle::Translate;
    }

    GizmoHandle::None
}
