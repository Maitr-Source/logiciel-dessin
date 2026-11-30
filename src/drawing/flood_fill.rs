//! Module de remplissage par pot de peinture (Flood Fill)
//! Fournit un algorithme de balayage par lignes (Scanline Flood Fill) optimisé avec :
//! - Seuil de tolérance colorimétrique euclidienne 4D (RGBA)
//! - Gestion douce des bordures anti-aliasées (Feather / adoucissement d'alpha)
//! - Dilatation morphologique (Expansion) pour éliminer les halos blancs sous l'encrage
//! - Prise en charge des masques de sélection active

use super::geometry::DirtyRect;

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

#[inline]
fn pixel_index(x: u32, y: u32, width: u32) -> usize {
    (u64::from(y) * u64::from(width) + u64::from(x)) as usize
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

    if width == 0 || height == 0 || start_x >= width || start_y >= height {
        return None;
    }

    // Calcul en 64 bits puis conversion sûre : `width * height` déborde en u32
    // dès 65536 x 65536, ce qui doit être rejeté sans paniquer.
    let pixel_count = u64::from(width) * u64::from(height);
    let Ok(total_pixels) = usize::try_from(pixel_count) else {
        return None;
    };
    let byte_count = total_pixels.checked_mul(4)?;
    if source_pixels.len() < byte_count || active_pixels.len() < byte_count {
        return None;
    }

    // Toutes les valeurs de configuration doivent être finies : un NaN
    // provenant de l'UI transformerait la couverture en NaN et rendrait le
    // remplissage non déterministe. On borne également les plages utiles.
    if !settings.tolerance.is_finite()
        || !settings.feather.is_finite()
        || !settings.opacity.is_finite()
        || fill_color.iter().any(|c| !c.is_finite())
    {
        return None;
    }
    let tolerance = settings.tolerance.clamp(0.0, 1.0);
    let feather = settings.feather.clamp(0.0, 0.5);
    let opacity = settings.opacity.clamp(0.0, 1.0);
    let fill_color = [
        fill_color[0].clamp(0.0, 1.0),
        fill_color[1].clamp(0.0, 1.0),
        fill_color[2].clamp(0.0, 1.0),
        fill_color[3].clamp(0.0, 1.0),
    ];

    // Un masque de sélection trop court est ignoré plutôt que indexé hors
    // limites : cela peut arriver lorsqu'une toile est redimensionnée alors
    // qu'une sélection était active.
    let selection_mask = selection_mask.filter(|sel| sel.len() >= total_pixels);
    let selected = |mask: Option<&[u8]>, idx: usize| -> bool {
        mask.is_none_or(|m| m.get(idx).copied().unwrap_or(0) != 0)
    };

    let seed_pixel = u64::from(start_y) * u64::from(width) + u64::from(start_x);
    let seed_idx = usize::try_from(seed_pixel)
        .ok()
        .and_then(|v| v.checked_mul(4))?;
    let target_color = [
        source_pixels[seed_idx],
        source_pixels[seed_idx + 1],
        source_pixels[seed_idx + 2],
        source_pixels[seed_idx + 3],
    ];

    // Un seul masque d'occupation/couverture remplace les deux tableaux
    // pleine toile (booléen + f32). La valeur est la couverture quantifiée.
    let mut mask = vec![0u8; total_pixels];

    let mut min_x = start_x;
    let mut max_x = start_x;
    let mut min_y = start_y;
    let mut max_y = start_y;
    let mut filled_any = false;

    let max_match_dist = tolerance + feather;

    // Couverture d'un pixel du calque source, ou `None` s'il est exclu par la
    // sélection ou trop éloigné de la couleur de départ.
    let coverage_at = |idx: usize| -> Option<u8> {
        if !selected(selection_mask, idx) {
            return None;
        }
        let byte_idx = idx * 4;
        let cur_col = [
            source_pixels[byte_idx],
            source_pixels[byte_idx + 1],
            source_pixels[byte_idx + 2],
            source_pixels[byte_idx + 3],
        ];
        let dist = color_distance_norm(cur_col, target_color);
        if dist > max_match_dist {
            return None;
        }
        let cov = if dist <= tolerance {
            1.0
        } else if feather > 1e-5 {
            (1.0 - (dist - tolerance) / feather).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (cov > 0.0).then(|| ((cov * 255.0).round() as u8).max(1))
    };

    // Pile de segments à visiter : (x_left, x_right_inclus, y).
    // Chaque segment peut contenir plusieurs plages contiguës (forme en U,
    // anneau, etc.) : toutes sont traitées, puis propagées aux deux lignes
    // voisines. Le masque garantit qu'un pixel n'est traité qu'une fois, donc
    // la terminaison.
    let mut stack: Vec<(i32, i32, i32)> = Vec::with_capacity(1024);
    stack.push((start_x as i32, start_x as i32, start_y as i32));

    let last_x = width as i32 - 1;
    while let Some((x1, x2, y)) = stack.pop() {
        if y < 0 || y >= height as i32 {
            continue;
        }

        let uy = y as u32;
        let mut scan = x1.clamp(0, last_x);
        let end = x2.clamp(0, last_x);

        while scan <= end {
            let seed = scan as u32;
            let seed_idx = pixel_index(seed, uy, width);
            // Une plage déjà visitée ou hors sélection n'est pas une graine :
            // on continue le balayage au lieu d'arrêter la ligne entière.
            let cov = match coverage_at(seed_idx) {
                Some(cov) if mask[seed_idx] == 0 => cov,
                _ => {
                    scan += 1;
                    continue;
                }
            };
            mask[seed_idx] = cov;
            filled_any = true;

            // Expansion vers la gauche puis vers la droite, sans jamais
            // franchir un pixel déjà couvert (sinon on "traverserait" une
            // autre région).
            let mut left = seed;
            while left > 0 {
                let idx = pixel_index(left - 1, uy, width);
                if mask[idx] != 0 {
                    break;
                }
                let Some(cov) = coverage_at(idx) else {
                    break;
                };
                mask[idx] = cov;
                left -= 1;
            }

            let mut right = seed + 1;
            while right < width {
                let idx = pixel_index(right, uy, width);
                if mask[idx] != 0 {
                    break;
                }
                let Some(cov) = coverage_at(idx) else {
                    break;
                };
                mask[idx] = cov;
                right += 1;
            }

            min_x = min_x.min(left);
            max_x = max_x.max(right - 1);
            min_y = min_y.min(uy);
            max_y = max_y.max(uy);

            // Propagation vers les deux lignes voisines : la forme peut être
            // plus étroite ou plus large que la ligne d'origine.
            if uy > 0 {
                stack.push((left as i32, (right - 1) as i32, y - 1));
            }
            if uy + 1 < height {
                stack.push((left as i32, (right - 1) as i32, y + 1));
            }

            scan = right as i32;
        }
    }

    if !filled_any {
        return None;
    }

    // Étape 4 : dilatation séparable (horizontale puis verticale). Le coût est
    // O(aire x rayon) au lieu de O(aire x rayon^2), avec deux petits tampons
    // limités à la boîte englobante au lieu d'une copie pleine toile.
    let expansion = settings.expansion.min(5);
    if expansion > 0 {
        let radius = expansion as usize;
        let src_x0 = min_x;
        let src_y0 = min_y;
        let src_x1 = max_x;
        let src_y1 = max_y;
        min_x = src_x0.saturating_sub(expansion);
        max_x = src_x1.saturating_add(expansion).min(width - 1);
        min_y = src_y0.saturating_sub(expansion);
        max_y = src_y1.saturating_add(expansion).min(height - 1);

        let row_len = (max_x - min_x + 1) as usize;
        let mut row_buf = vec![0u8; row_len];
        for y in src_y0..=src_y1 {
            for x in min_x..=max_x {
                let x0 = x.saturating_sub(expansion).max(min_x);
                let x1 = x.saturating_add(expansion).min(max_x);
                let mut best = 0u8;
                for nx in x0..=x1 {
                    best = best.max(mask[pixel_index(nx, y, width)]);
                }
                row_buf[(x - min_x) as usize] = best;
            }
            for x in min_x..=max_x {
                let idx = pixel_index(x, y, width);
                let allowed = selected(selection_mask, idx);
                mask[idx] = if allowed {
                    row_buf[(x - min_x) as usize]
                } else {
                    0
                };
            }
        }

        let col_len = (max_y - min_y + 1) as usize;
        let mut col_buf = vec![0u8; col_len];
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                col_buf[(y - min_y) as usize] = mask[pixel_index(x, y, width)];
            }
            for y in min_y..=max_y {
                let y0 = y.saturating_sub(expansion).max(min_y);
                let y1 = y.saturating_add(expansion).min(max_y);
                let mut best = 0u8;
                for ny in y0..=y1 {
                    best = best.max(col_buf[(ny - min_y) as usize]);
                }
                let idx = pixel_index(x, y, width);
                let allowed = selected(selection_mask, idx);
                mask[idx] = if allowed { best } else { 0 };
            }
        }
        debug_assert!(radius <= 5);
    }

    // Étape 5 : Application de la couleur sur `active_pixels` avec composition alpha
    let src_r = fill_color[0];
    let src_g = fill_color[1];
    let src_b = fill_color[2];
    let base_alpha = fill_color[3] * opacity;

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p_idx = pixel_index(x, y, width);
            let cov = mask[p_idx] as f32 / 255.0;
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

    Some(DirtyRect::new(
        min_x,
        min_y,
        max_x - min_x + 1,
        max_y - min_y + 1,
    ))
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
        let right_idx = ((w + 5) * 4) as usize;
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

    #[test]
    fn test_expansion_near_interior_seed_does_not_underflow() {
        let w = 12u32;
        let h = 12u32;
        let mut canvas = vec![255u8; (w * h * 4) as usize];
        canvas[((6 * w + 6) * 4) as usize] = 0;
        let source = canvas.clone();
        let settings = FloodFillSettings {
            tolerance: 0.05,
            feather: 0.0,
            expansion: 3,
            opacity: 1.0,
            sample_all_layers: false,
        };

        let dirty = execute_flood_fill(
            w,
            h,
            6,
            6,
            &source,
            &mut canvas,
            [1.0, 0.0, 0.0, 1.0],
            &settings,
            None,
        );
        let dirty = dirty.expect("Remplissage avec expansion valide");

        assert_eq!(dirty.x, 3);
        assert_eq!(dirty.y, 3);
        assert_eq!(dirty.width, 7);
        assert_eq!(dirty.height, 7);
    }
}
