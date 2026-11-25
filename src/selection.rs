//! Module de gestion vectorielle et bitmap des sélections (Lasso, Rectangle, Booléens)

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    #[default]
    Replace,
    Add,
    Subtract,
}

/// Remplit ou met à jour le masque R8 (width x height) avec un rectangle
pub fn rasterize_rectangle(
    width: u32,
    height: u32,
    rect: [f32; 4], // [x, y, w, h]
    mode: SelectionMode,
    mask: &mut [u8],
) -> bool {
    let w = width as usize;
    let h = height as usize;

    if width == 0 || height == 0 || mask.len() != w * h {
        return false;
    }

    if mode == SelectionMode::Replace {
        mask.fill(0);
    }

    let min_x = rect[0].max(0.0).floor() as usize;
    let max_x = ((rect[0] + rect[2].max(0.0)).ceil() as usize).min(width as usize);
    let min_y = rect[1].max(0.0).floor() as usize;
    let max_y = ((rect[1] + rect[3].max(0.0)).ceil() as usize).min(height as usize);

    if min_x >= max_x || min_y >= max_y {
        return mask.iter().any(|&b| b > 0);
    }

    let val = if mode == SelectionMode::Subtract {
        0u8
    } else {
        255u8
    };

    for y in min_y..max_y {
        let row_start = y * (width as usize);
        for x in min_x..max_x {
            mask[row_start + x] = val;
        }
    }

    mask.iter().any(|&b| b > 0)
}

/// Vérifie si l'ensemble des points est colinéaire (polygone dégénéré d'aire nulle)
fn is_collinear(points: &[[f32; 2]]) -> bool {
    if points.len() < 3 {
        return true;
    }
    let p0 = points[0];
    let mut base_vec = None;
    for &p in &points[1..] {
        let dx = p[0] - p0[0];
        let dy = p[1] - p0[1];
        if dx.abs() > 1e-6 || dy.abs() > 1e-6 {
            base_vec = Some((dx, dy));
            break;
        }
    }
    let (vx, vy) = match base_vec {
        Some(v) => v,
        None => return true,
    };

    for &p in &points[1..] {
        let dx = p[0] - p0[0];
        let dy = p[1] - p0[1];
        let cross = (vx * dy - vy * dx).abs();
        let len_sq = (vx * vx + vy * vy).max(dx * dx + dy * dy).max(1.0);
        if (cross * cross) / len_sq > 1e-6 {
            return false;
        }
    }
    true
}

/// Remplit ou met à jour le masque R8 avec un polygone de lasso fermé via l'algorithme scanline
pub fn rasterize_lasso(
    width: u32,
    height: u32,
    points: &[[f32; 2]],
    mode: SelectionMode,
    mask: &mut [u8],
) -> bool {
    let w = width as usize;
    let h = height as usize;

    // Check mask length and non-zero dimensions
    if width == 0 || height == 0 || mask.len() != w * h {
        return false;
    }

    // In SelectionMode::Replace, clear mask before any early returns to keep state synchronized
    if mode == SelectionMode::Replace {
        mask.fill(0);
    }

    // Filter out non-finite float points
    let valid_points: Vec<[f32; 2]> = points
        .iter()
        .copied()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .collect();

    if valid_points.len() < 3 {
        return false;
    }

    // Collinear points form a degenerate 0-area polygon
    if is_collinear(&valid_points) {
        return false;
    }

    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;

    for p in &valid_points {
        if p[1] < min_y {
            min_y = p[1];
        }
        if p[1] > max_y {
            max_y = p[1];
        }
    }

    // Check if the polygon is completely outside the canvas vertically
    if max_y < 0.0 || min_y >= height as f32 {
        return false;
    }

    let y_start = (min_y.floor() as usize).clamp(0, (height as usize).saturating_sub(1));
    let y_end = (max_y.ceil() as usize).clamp(0, height as usize);

    if y_start >= y_end {
        return false;
    }

    let n = valid_points.len();
    let mut intersections = Vec::with_capacity(16);

    for y_idx in y_start..y_end {
        let scan_y = y_idx as f32 + 0.5;
        intersections.clear();

        for i in 0..n {
            let j = (i + 1) % n;
            let p1 = valid_points[i];
            let p2 = valid_points[j];

            if (p1[1] <= scan_y && p2[1] > scan_y) || (p2[1] <= scan_y && p1[1] > scan_y) {
                let dy = p2[1] - p1[1];
                if dy.abs() > 1e-6 {
                    let t = (scan_y - p1[1]) / dy;
                    let inter_x = p1[0] + t * (p2[0] - p1[0]);
                    if inter_x.is_finite() {
                        intersections.push(inter_x);
                    }
                }
            }
        }

        intersections.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        for chunk in intersections.chunks(2) {
            if chunk.len() == 2 {
                if (chunk[1] - chunk[0]).abs() < 1e-4 {
                    continue;
                }
                let x0 = chunk[0].min(chunk[1]).max(0.0).floor() as usize;
                let x1 = chunk[0].max(chunk[1]).max(0.0).ceil() as usize;
                let x_start = x0.min(width as usize);
                let x_end = x1.min(width as usize);

                let row_offset = y_idx * w;
                match mode {
                    SelectionMode::Replace | SelectionMode::Add => {
                        for x in x_start..x_end {
                            mask[row_offset + x] = 255;
                        }
                    }
                    SelectionMode::Subtract => {
                        for x in x_start..x_end {
                            mask[row_offset + x] = 0;
                        }
                    }
                }
            }
        }
    }

    mask.iter().any(|&b| b > 0)
}

/// Calcule la boîte englobante minimale [x, y, w, h] des pixels sélectionnés
pub fn compute_selection_bounds(mask: &[u8], width: u32, height: u32) -> Option<[u32; 4]> {
    let w = width as usize;
    let h = height as usize;

    if width == 0 || height == 0 || mask.len() != w * h {
        return None;
    }
    let h = height as usize;

    let mut min_x = usize::MAX;
    let mut min_y = usize::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut found = false;

    for y in 0..h {
        let row_offset = y * w;
        for x in 0..w {
            if mask[row_offset + x] > 0 {
                found = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
    }

    if found {
        Some([
            min_x as u32,
            min_y as u32,
            (max_x - min_x + 1) as u32,
            (max_y - min_y + 1) as u32,
        ])
    } else {
        None
    }
}

/// Inverse le masque de sélection (255 -> 0, 0 -> 255)
pub fn invert_selection_mask(mask: &mut [u8]) -> bool {
    for b in mask.iter_mut() {
        *b = 255 - *b;
    }
    mask.iter().any(|&b| b > 0)
}
