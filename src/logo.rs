//! Module de génération du logo et de l'icône de l'application
//! Génère un visuel moderne, vectoriel et anti-aliasé représentant un studio d'art numérique

/// Génère les octets d'un fichier .ico multi-résolution complet (16, 24, 32, 48, 64, 128, 256)
/// Compatible nativement avec Windows Explorer, Taskbar, Alt+Tab et winit.
pub fn generate_multi_res_ico() -> Vec<u8> {
    let dib_sizes = [16u32, 24, 32, 48, 64];
    let png_sizes = [128u32, 256];

    let mut payloads: Vec<(u32, Vec<u8>)> = Vec::new();

    for &sz in &dib_sizes {
        let rgba = generate_app_logo(sz);
        let mut dib = Vec::new();
        let header_size: u32 = 40;
        let bi_width: i32 = sz as i32;
        let bi_height: i32 = (sz * 2) as i32;
        let bi_planes: u16 = 1;
        let bi_bit_count: u16 = 32;
        let bi_compression: u32 = 0;
        let and_stride = ((sz + 31) / 32) * 4;
        let bi_size_image: u32 = (sz * sz * 4) + (and_stride * sz);

        dib.extend_from_slice(&header_size.to_le_bytes());
        dib.extend_from_slice(&bi_width.to_le_bytes());
        dib.extend_from_slice(&bi_height.to_le_bytes());
        dib.extend_from_slice(&bi_planes.to_le_bytes());
        dib.extend_from_slice(&bi_bit_count.to_le_bytes());
        dib.extend_from_slice(&bi_compression.to_le_bytes());
        dib.extend_from_slice(&bi_size_image.to_le_bytes());
        dib.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
        dib.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
        dib.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
        dib.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

        // XOR mask: pixels BGRA stockés de bas en haut (standard DIB)
        for y in (0..sz).rev() {
            for x in 0..sz {
                let idx = ((y * sz + x) * 4) as usize;
                let r = rgba[idx];
                let g = rgba[idx + 1];
                let b = rgba[idx + 2];
                let a = rgba[idx + 3];
                dib.push(b);
                dib.push(g);
                dib.push(r);
                dib.push(a);
            }
        }

        // Masque AND 1-bit monochrome (0 = opaque géré par l'alpha 32 bits)
        let and_mask = vec![0u8; (and_stride * sz) as usize];
        dib.extend_from_slice(&and_mask);

        payloads.push((sz, dib));
    }

    for &sz in &png_sizes {
        let rgba = generate_app_logo(sz);
        let mut png_bytes = Vec::new();
        if let Some(img) = image::RgbaImage::from_raw(sz, sz, rgba) {
            let mut cursor = std::io::Cursor::new(&mut png_bytes);
            let _ = img.write_to(&mut cursor, image::ImageFormat::Png);
        }
        payloads.push((sz, png_bytes));
    }

    let mut ico = Vec::new();
    // En-tête ICONDIR (6 octets)
    ico.extend_from_slice(&0u16.to_le_bytes()); // Réservé (0)
    ico.extend_from_slice(&1u16.to_le_bytes()); // Type d'icône (1 = ICO)
    ico.extend_from_slice(&(payloads.len() as u16).to_le_bytes()); // Nombre d'images

    let mut offset = 6 + (payloads.len() * 16) as u32;

    // Entrées de répertoire ICONDIRENTRY (16 octets par entrée)
    for (sz, payload) in &payloads {
        let w = if *sz >= 256 { 0u8 } else { *sz as u8 };
        let h = if *sz >= 256 { 0u8 } else { *sz as u8 };
        let colors = 0u8;
        let reserved = 0u8;
        let planes = 1u16;
        let bpp = 32u16;
        let size = payload.len() as u32;

        ico.push(w);
        ico.push(h);
        ico.push(colors);
        ico.push(reserved);
        ico.extend_from_slice(&planes.to_le_bytes());
        ico.extend_from_slice(&bpp.to_le_bytes());
        ico.extend_from_slice(&size.to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());

        offset += size;
    }

    // Données des images
    for (_, payload) in &payloads {
        ico.extend_from_slice(payload);
    }

    ico
}

/// Génère les octets RGBA8 d'un logo carré de taille `size × size` avec super-échantillonnage 2×2
pub fn generate_app_logo(size: u32) -> Vec<u8> {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let ss = 2; // Super-échantillonnage 2x2 pour lissage anti-aliasing parfait

    for py in 0..size {
        for px in 0..size {
            let mut accum_r = 0.0f32;
            let mut accum_g = 0.0f32;
            let mut accum_b = 0.0f32;
            let mut accum_a = 0.0f32;

            for sy in 0..ss {
                for sx in 0..ss {
                    let sub_x = px as f32 + (sx as f32 + 0.5) / (ss as f32);
                    let sub_y = py as f32 + (sy as f32 + 0.5) / (ss as f32);

                    // Normalisation [-1.0, 1.0]
                    let nx = (sub_x / size as f32) * 2.0 - 1.0;
                    let ny = (sub_y / size as f32) * 2.0 - 1.0;

                    let (r, g, b, a) = sample_logo_pixel(nx, ny);
                    accum_r += r;
                    accum_g += g;
                    accum_b += b;
                    accum_a += a;
                }
            }

            let total_samples = (ss * ss) as f32;
            let final_r = (accum_r / total_samples).clamp(0.0, 1.0);
            let final_g = (accum_g / total_samples).clamp(0.0, 1.0);
            let final_b = (accum_b / total_samples).clamp(0.0, 1.0);
            let final_a = (accum_a / total_samples).clamp(0.0, 1.0);

            let idx = ((py * size + px) * 4) as usize;
            rgba[idx] = (final_r * 255.0).round() as u8;
            rgba[idx + 1] = (final_g * 255.0).round() as u8;
            rgba[idx + 2] = (final_b * 255.0).round() as u8;
            rgba[idx + 3] = (final_a * 255.0).round() as u8;
        }
    }

    rgba
}

/// Échantillonne la couleur analytique du logo en coordonnées normalisées [-1.0, 1.0]
fn sample_logo_pixel(x: f32, y: f32) -> (f32, f32, f32, f32) {
    // 1. Fond : Écusson aux coins arrondis (squircle)
    let squircle_dist = (x.abs().powf(3.5) + y.abs().powf(3.5)).powf(1.0 / 3.5);
    if squircle_dist > 0.94 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    // Dégradé de fond sombre et moderne (Bleu nuit profond à violet impérial)
    let bg_t = (y * 0.5 + 0.5).clamp(0.0, 1.0);
    let mut bg_r = 0.08 + 0.05 * bg_t;
    let mut bg_g = 0.09 + 0.03 * bg_t;
    let mut bg_b = 0.16 + 0.12 * bg_t;
    let bg_a = 1.0;

    // Bordure lumineuse subtile de l'écusson
    if squircle_dist > 0.88 {
        let rim_t = (squircle_dist - 0.88) / 0.06;
        let rim_alpha = (1.0 - rim_t) * 0.45;
        bg_r = bg_r * (1.0 - rim_alpha) + 0.35 * rim_alpha;
        bg_g = bg_g * (1.0 - rim_alpha) + 0.55 * rim_alpha;
        bg_b = bg_b * (1.0 - rim_alpha) + 0.95 * rim_alpha;
    }

    // 2. Palette d'artiste stylisée (forme d'ellipse inclinée avec découpe)
    let pal_cx = -0.05;
    let pal_cy = 0.05;
    let px = (x - pal_cx) * 1.15;
    let py = (y - pal_cy) * 1.25;
    let pal_dist = (px * px + py * py).sqrt();

    // Trou pour le pouce
    let thumb_x = px - 0.35;
    let thumb_y = py + 0.25;
    let thumb_dist = (thumb_x * thumb_x * 1.5 + thumb_y * thumb_y * 1.5).sqrt();

    let is_palette = pal_dist < 0.65 && thumb_dist > 0.16;

    if is_palette {
        // Dégradé vibrant sur la palette : Cyan néon vers Magenta électrique
        let pal_t = ((px + py) * 0.7 + 0.5).clamp(0.0, 1.0);
        let pr = 0.05 + 0.75 * pal_t;
        let pg = 0.70 - 0.45 * pal_t;
        let pb = 0.95 + 0.05 * pal_t;

        // Ombrage interne et reflet de bordure
        let pal_rim = if pal_dist > 0.58 { 0.35 } else { 0.0 };
        bg_r = pr + pal_rim;
        bg_g = pg + pal_rim;
        bg_b = pb + pal_rim;
    }

    // 3. Pastilles de couleurs sur la palette (Cyan, Or, Corail)
    let wells = [
        (-0.25, -0.20, 0.08, 0.0, 0.95, 1.0),   // Cyan néon
        (-0.40,  0.05, 0.08, 1.0, 0.75, 0.1),   // Or vibrant
        (-0.28,  0.32, 0.08, 1.0, 0.25, 0.4),   // Rose corail
    ];

    for (wx, wy, wr, cr, cg, cb) in wells {
        let d = ((x - wx).powi(2) + (y - wy).powi(2)).sqrt();
        if d < wr {
            let dot_t = (d / wr).clamp(0.0, 1.0);
            let intensity = 1.0 - dot_t * 0.4;
            bg_r = cr * intensity;
            bg_g = cg * intensity;
            bg_b = cb * intensity;
        }
    }

    // 4. Stylet numérique stylisé en diagonale (de (0.45, -0.45) vers (-0.15, 0.15))
    // Transformation dans le repère orienté du stylet à 45 degrés
    let cos_45 = std::f32::consts::FRAC_1_SQRT_2;
    let sin_45 = std::f32::consts::FRAC_1_SQRT_2;
    let pen_cx = 0.15;
    let pen_cy = -0.15;
    let rx = (x - pen_cx) * cos_45 - (y - pen_cy) * sin_45; // Axe perpendiculaire
    let ry = (x - pen_cx) * sin_45 + (y - pen_cy) * cos_45; // Axe le long du corps

    // Corps du stylet : rx in [-0.07, 0.07], ry in [-0.55, 0.35]
    if rx.abs() < 0.065 && ry > -0.50 && ry < 0.35 {
        // Corps métallique bicolore
        let metal_shade = 0.85 - rx.abs() * 5.0;
        let is_grip = ry > 0.05 && ry < 0.30;
        if is_grip {
            bg_r = 0.18 * metal_shade;
            bg_g = 0.22 * metal_shade;
            bg_b = 0.32 * metal_shade;
        } else {
            bg_r = 0.85 * metal_shade;
            bg_g = 0.88 * metal_shade;
            bg_b = 0.95 * metal_shade;
        }
    }

    // Pointe conique du stylet : ry in [0.35, 0.52]
    if ry >= 0.35 && ry <= 0.52 {
        let cone_w = (1.0 - (ry - 0.35) / 0.17) * 0.065;
        if rx.abs() < cone_w {
            let is_nib = ry > 0.46;
            if is_nib {
                // Mine blanche luminescente
                bg_r = 1.0;
                bg_g = 1.0;
                bg_b = 1.0;
            } else {
                bg_r = 0.3;
                bg_g = 0.35;
                bg_b = 0.45;
            }
        }
    }

    // Halo lumineux à la pointe du stylet
    let tip_dx = x - (pen_cx - 0.52 * cos_45);
    let tip_dy = y - (pen_cy + 0.52 * sin_45);
    let glow_dist = (tip_dx * tip_dx + tip_dy * tip_dy).sqrt();
    if glow_dist < 0.18 {
        let glow = ((1.0 - glow_dist / 0.18) * 0.6).clamp(0.0, 1.0);
        bg_r = bg_r * (1.0 - glow) + 0.2 * glow;
        bg_g = bg_g * (1.0 - glow) + 0.9 * glow;
        bg_b = bg_b * (1.0 - glow) + 1.0 * glow;
    }

    (bg_r, bg_g, bg_b, bg_a)
}
