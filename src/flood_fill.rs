//! Module de remplissage par pot de peinture (Flood Fill)
//! Fournit un algorithme de balayage par lignes (Scanline Flood Fill) optimisé avec :
//! - Seuil de tolérance colorimétrique euclidienne 4D (RGBA)
//! - Gestion douce des bordures anti-aliasées (Feather / adoucissement d'alpha)
//! - Dilatation morphologique (Expansion) pour éliminer les halos blancs sous l'encrage
//! - Prise en charge des masques de sélection active

use crate::canvas::DirtyRect;

/// Paramètres de configuration de l'outil Pot de peinture
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloodFillSettings {
    /// Tolérance colorimétrique normalisée [0.0, 1.0] (0.0 = strict, 0.15 = 15%)
    pub tolerance: f32,
    /// Largeur de transition progressive d'opacité [0.0, 0.5]
    pub feather: f32,
    /// Nombre de pixels d'expansion sous les contours [0, 5]
    pub expansion: u32,
    /// Opacité globale appliquée lors du remplissage [0.01, 1.0]
    pub opacity: f32,
    /// Si vrai, échantillonne la vue composite aplatie au lieu du seul calque actif
    pub sample_all_layers: bool,
}

impl Default for FloodFillSettings {
    fn default() -> Self {
        Self {
            tolerance: 0.15,
            feather: 0.04,
            expansion: 1,
            opacity: 1.0,
            sample_all_layers: true,
        }
    }
}

/// Calcule la distance euclidienne normalisée [0.0, 1.0] entre deux pixels RGBA8
#[inline]
fn color_distance_norm(c1: [u8; 4], c2: [u8; 4]) -> f32 {
    let dr = (c1[0] as f32 - c2[0] as f32) / 255.0;
    let dg = (c1[1] as f32 - c2[1] as f32) / 255.0;
    let db = (c1[2] as f32 - c2[2] as f32) / 255.0;
    let da = (c1[3] as f32 - c2[3] as f32) / 255.0;
    // La distance maximale dans l'hypercube [0, 1]^4 est sqrt(4) = 2.0
    (dr * dr + dg * dg + db * db + da * da).sqrt() * 0.5
}

/// Exécute l'algorithme de remplissage par balayage (Scanline Fill)
/// Modifie `active_pixels` en place et retourne la zone modifiée (DirtyRect)
#[allow(clippy::too_many_arguments)]
pub fn execute_flood_fill(
    width: u32,
    height: u32,
    start_x: u32,
    start_y: u32,
    source_pixels: &[u8],
    active_pixels: &mut [u8],
    fill_color: [f32; 4],
    settings: &FloodFillSettings,
    selection_mask: Option<&[u8]>,
) -> Option<DirtyRect> {
    if start_x >= width || start_y >= height {
        return None;
    }

    let total_pixels = (width * height) as usize;
    if source_pixels.len() < total_pixels * 4 || active_pixels.len() < total_pixels * 4 {
        return None;
    }

    let seed_idx = ((start_y * width + start_x) * 4) as usize;
    let target_color = [
        source_pixels[seed_idx],
        source_pixels[seed_idx + 1],
        source_pixels[seed_idx + 2],
        source_pixels[seed_idx + 3],
    ];

    let mut visited = vec![false; total_pixels];
    let mut coverage = vec![0.0f32; total_pixels];

    let mut min_x = start_x;
    let mut max_x = start_x;
    let mut min_y = start_y;
    let mut max_y = start_y;
    let mut filled_any = false;

    // Pile de segments pour le balayage par lignes : (x_left, x_right, y, dy)
    let mut stack: Vec<(i32, i32, i32, i32)> = Vec::with_capacity(1024);
    stack.push((start_x as i32, start_x as i32, start_y as i32, 1));
    stack.push((start_x as i32, start_x as i32, start_y as i32 - 1, -1));

    let max_match_dist = settings.tolerance + settings.feather;

    while let Some((x1, x2, y, dy)) = stack.pop() {
        if y < 0 || y >= height as i32 {
            continue;
        }

        let uy = y as u32;
        let mut x = x1;

        // Étape 1 : expansion vers la gauche
        while x >= 0 {
            let px = x as u32;
            let p_idx = (uy * width + px) as usize;

            if visited[p_idx] {
                x -= 1;
                continue;
            }

            // Vérification de la sélection active si présente
            if selection_mask.is_some_and(|mask| mask[p_idx] == 0) {
                break;
            }

            let byte_idx = p_idx * 4;
            let cur_col = [
                source_pixels[byte_idx],
                source_pixels[byte_idx + 1],
                source_pixels[byte_idx + 2],
                source_pixels[byte_idx + 3],
            ];

            let dist = color_distance_norm(cur_col, target_color);
            if dist > max_match_dist {
                break;
            }

            visited[p_idx] = true;
            let cov = if dist <= settings.tolerance {
                1.0
            } else if settings.feather > 1e-5 {
                (1.0 - (dist - settings.tolerance) / settings.feather).clamp(0.0, 1.0)
            } else {
                0.0
            };

            if cov > 0.0 {
                coverage[p_idx] = cov;
                filled_any = true;
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(uy);
                max_y = max_y.max(uy);
            }

            x -= 1;
        }

        let left_bound = x + 1;
        let mut right_bound = x1;

        // Étape 2 : expansion vers la droite
        while right_bound < width as i32 {
            let px = right_bound as u32;
            let p_idx = (uy * width + px) as usize;

            if visited[p_idx] {
                right_bound += 1;
                continue;
            }

            if selection_mask.is_some_and(|mask| mask[p_idx] == 0) {
                break;
            }

            let byte_idx = p_idx * 4;
            let cur_col = [
                source_pixels[byte_idx],
                source_pixels[byte_idx + 1],
                source_pixels[byte_idx + 2],
                source_pixels[byte_idx + 3],
            ];

            let dist = color_distance_norm(cur_col, target_color);
            if dist > max_match_dist {
                break;
            }

            visited[p_idx] = true;
            let cov = if dist <= settings.tolerance {
                1.0
            } else if settings.feather > 1e-5 {
                (1.0 - (dist - settings.tolerance) / settings.feather).clamp(0.0, 1.0)
            } else {
                0.0
            };

            if cov > 0.0 {
                coverage[p_idx] = cov;
                filled_any = true;
                min_x = min_x.min(px);
                max_x = max_x.max(px);
                min_y = min_y.min(uy);
                max_y = max_y.max(uy);
            }

            right_bound += 1;
        }

        let actual_right = right_bound - 1;

        // Étape 3 : propagation des nouvelles lignes adjacentes
        if actual_right >= left_bound {
            // Ligne dans la direction dy
            stack.push((left_bound, actual_right, y + dy, dy));
            // Ligne dans la direction opposée pour les embranchements en U
            if x2 > actual_right + 1 {
                stack.push((actual_right + 2, x2, y, -dy));
            }
            if left_bound < x1 {
                stack.push((left_bound, x1 - 1, y, -dy));
            }
        }
    }

    if !filled_any {
        return None;
    }

    // Étape 4 : Dilatation morphologique (Expansion) pour combler les bordures sous le trait
    let final_coverage = if settings.expansion > 0 {
        let mut expanded = coverage.clone();
        let exp = settings.expansion as i32;

        for y in min_y as i32..=max_y as i32 {
            for x in min_x as i32..=max_x as i32 {
                let idx = (y as u32 * width + x as u32) as usize;
                let c = coverage[idx];
                if c > 0.05 {
                    // Dilate vers le voisinage de rayon `exp`
                    for dy in -exp..=exp {
                        let ny = y + dy;
                        if ny < 0 || ny >= height as i32 {
                            continue;
                        }
                        for dx in -exp..=exp {
                            let nx = x + dx;
                            if nx < 0 || nx >= width as i32 {
                                continue;
                            }
                            let n_idx = (ny as u32 * width + nx as u32) as usize;
                            if selection_mask.is_some_and(|mask| mask[n_idx] == 0) {
                                continue;
                            }
                            if c > expanded[n_idx] {
                                expanded[n_idx] = c;
                            }
                        }
                    }
                }
            }
        }

        // Élargissement de la boîte englobante
        min_x = min_x.saturating_sub(settings.expansion);
        max_x = (max_x + settings.expansion).min(width.saturating_sub(1));
        min_y = min_y.saturating_sub(settings.expansion);
        max_y = (max_y + settings.expansion).min(height.saturating_sub(1));

        expanded
    } else {
        coverage
    };

    // Étape 5 : Application de la couleur sur `active_pixels` avec composition alpha
    let src_r = fill_color[0];
    let src_g = fill_color[1];
    let src_b = fill_color[2];
    let base_alpha = fill_color[3] * settings.opacity.clamp(0.0, 1.0);

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p_idx = (y * width + x) as usize;
            let cov = final_coverage[p_idx];
            if cov <= 0.001 {
                continue;
            }

            let byte_idx = p_idx * 4;
            let dst_r = active_pixels[byte_idx] as f32 / 255.0;
            let dst_g = active_pixels[byte_idx + 1] as f32 / 255.0;
            let dst_b = active_pixels[byte_idx + 2] as f32 / 255.0;
            let dst_a = active_pixels[byte_idx + 3] as f32 / 255.0;

            let eff_src_a = base_alpha * cov;

            // Composition standard 'Over'
            let out_a = eff_src_a + dst_a * (1.0 - eff_src_a);
            if out_a > 1e-5 {
                let out_r = (src_r * eff_src_a + dst_r * dst_a * (1.0 - eff_src_a)) / out_a;
                let out_g = (src_g * eff_src_a + dst_g * dst_a * (1.0 - eff_src_a)) / out_a;
                let out_b = (src_b * eff_src_a + dst_b * dst_a * (1.0 - eff_src_a)) / out_a;

                active_pixels[byte_idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
                active_pixels[byte_idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
                active_pixels[byte_idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
                active_pixels[byte_idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Some(DirtyRect::new(min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flood_fill_simple_solid_rectangle() {
        let w = 10u32;
        let h = 10u32;
        let mut canvas = vec![0u8; (w * h * 4) as usize];
        let source = canvas.clone();

        let settings = FloodFillSettings {
            tolerance: 0.1,
            feather: 0.0,
            expansion: 0,
            opacity: 1.0,
            sample_all_layers: false,
        };

        let dirty = execute_flood_fill(
            w,
            h,
            5,
            5,
            &source,
            &mut canvas,
            [1.0, 0.0, 0.0, 1.0], // Rouge opaque
            &settings,
            None,
        );

        assert!(dirty.is_some());
        let d = dirty.unwrap();
        assert_eq!(d.x, 0);
        assert_eq!(d.y, 0);
        assert_eq!(d.width, 10);
        assert_eq!(d.height, 10);

        // Tous les pixels doivent être rouges opaques
        for i in 0..(w * h) as usize {
            assert_eq!(canvas[i * 4], 255);
            assert_eq!(canvas[i * 4 + 1], 0);
            assert_eq!(canvas[i * 4 + 2], 0);
            assert_eq!(canvas[i * 4 + 3], 255);
        }
    }

    #[test]
    fn test_flood_fill_bounded_by_lineart() {
        let w = 8u32;
        let h = 8u32;
        let mut canvas = vec![0u8; (w * h * 4) as usize];

        // Trace une bordure noire au milieu (colonne 4)
        for y in 0..h {
            let idx = ((y * w + 4) * 4) as usize;
            canvas[idx] = 0;
            canvas[idx + 1] = 0;
            canvas[idx + 2] = 0;
            canvas[idx + 3] = 255; // Noir opaque
        }

        let source = canvas.clone();
        let settings = FloodFillSettings {
            tolerance: 0.1,
            feather: 0.0,
            expansion: 0,
            opacity: 1.0,
            sample_all_layers: false,
        };

        // Remplissage à gauche de la barrière (x=1, y=1)
        let dirty = execute_flood_fill(
            w,
            h,
            1,
            1,
            &source,
            &mut canvas,
            [0.0, 1.0, 0.0, 1.0], // Vert
            &settings,
            None,
        );

        assert!(dirty.is_some());
        let d = dirty.unwrap();
        assert_eq!(d.x, 0);
        assert_eq!(d.width, 4); // Ne doit pas traverser la colonne 4 !

        // Vérifie qu'à droite de la bordure (x=5), les pixels sont restés transparents
        let right_idx = ((1 * w + 5) * 4) as usize;
        assert_eq!(canvas[right_idx + 3], 0);
    }

    #[test]
    fn test_flood_fill_with_feather_and_expansion() {
        let w = 6u32;
        let h = 6u32;
        let mut canvas = vec![255u8; (w * h * 4) as usize]; // Fond blanc

        // Place un pixel gris clair à (2, 2)
        let idx = ((2 * w + 2) * 4) as usize;
        canvas[idx] = 230;
        canvas[idx + 1] = 230;
        canvas[idx + 2] = 230;
        canvas[idx + 3] = 255;

        let source = canvas.clone();
        let settings = FloodFillSettings {
            tolerance: 0.05,
            feather: 0.10,
            expansion: 1,
            opacity: 1.0,
            sample_all_layers: false,
        };

        let dirty = execute_flood_fill(
            w,
            h,
            0,
            0,
            &source,
            &mut canvas,
            [0.0, 0.0, 1.0, 1.0], // Bleu
            &settings,
            None,
        );

        assert!(dirty.is_some());
    }
}
