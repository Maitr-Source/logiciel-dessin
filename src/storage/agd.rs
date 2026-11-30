//! Format de projet multi-calques natif (.agd) avec compression zlib

use crate::drawing::document::{AGD_CLIPPING_FLAG, AgdLayer, AgdProject};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};

pub const AGD_MAGIC: &[u8; 4] = b"AGD1";
/// v1 : métadonnées de calque sans écrêtage ; v2 : + `clipping`, `mask_present`
/// et, si présent, un masque 8 bits zlib-compressé (1 octet par pixel).
pub const AGD_VERSION: u32 = 2;
pub const AGD_VERSION_MIN: u32 = 1;
/// Identifiant maximal de mode de fusion (Exclusion).
pub const AGD_MAX_BLEND_MODE: u32 = 12;
/// Borne compatible avec la limite wgpu par défaut (`max_texture_dimension_2d`).
pub const MAX_PROJECT_DIMENSION: u32 = 8192;
pub const MAX_OPACITY: f32 = 1.0;
/// Borne totale des pixels non compressés chargés ou sérialisés par projet.
pub const MAX_AGD_PIXEL_BYTES: u64 = 512 * 1024 * 1024;
#[inline]
fn read_u32(bytes: &[u8]) -> Option<u32> {
    let arr: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(u32::from_le_bytes(arr))
}

#[inline]
fn read_f32(bytes: &[u8]) -> Option<f32> {
    let arr: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(f32::from_le_bytes(arr))
}

/// Octets minimum par calque : 4 (longueur du nom) + 1 (visible) + 4
/// (opacité) + 4 (mode) + 4 (taille du payload), plus 2 en v2 pour
/// `clipping` et `mask_present`. Un masque éventuel ne fait qu'augmenter
/// cette taille minimale, donc la borne reste valide.
#[inline]
fn min_layer_bytes(version: u32) -> u64 {
    if version >= 2 { 19 } else { 17 }
}

#[inline]
fn is_supported_version(version: u32) -> bool {
    (AGD_VERSION_MIN..=AGD_VERSION).contains(&version)
}

fn zlib_compress(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .map_err(|e| format!("Échec d'écriture compression zlib : {}", e))?;
    encoder
        .finish()
        .map_err(|e| format!("Échec finalisation compression zlib : {}", e))
}

/// Métadonnées légères d'un projet .agd extraites sans décompression des calques
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgdMetadata {
    pub path: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    pub layer_count: u32,
    pub file_size_bytes: u64,
    pub modified: std::time::SystemTime,
}

/// Lit uniquement les 20 premiers octets de l'en-tête d'un fichier .agd et ses métadonnées système
/// sans charger ni décompresser les calques (ni leurs éventuels masques v2) en mémoire.
pub fn read_project_metadata(path: impl AsRef<std::path::Path>) -> Result<AgdMetadata, String> {
    let path_ref = path.as_ref();
    let fs_metadata = std::fs::metadata(path_ref).map_err(|e| {
        format!(
            "Impossible de lire les métadonnées de {:?} : {}",
            path_ref, e
        )
    })?;

    if !fs_metadata.is_file() {
        return Err(format!("{:?} n'est pas un fichier régulier", path_ref));
    }

    let file_size_bytes = fs_metadata.len();
    if file_size_bytes < 20 {
        return Err("Fichier trop court pour un en-tête AGD1 valide".to_string());
    }

    let modified = fs_metadata
        .modified()
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH);

    let mut file = std::fs::File::open(path_ref)
        .map_err(|e| format!("Impossible d'ouvrir le fichier {:?} : {}", path_ref, e))?;

    let mut header = [0u8; 20];
    file.read_exact(&mut header).map_err(|e| {
        format!(
            "Erreur lors de la lecture de l'en-tête de {:?} : {}",
            path_ref, e
        )
    })?;

    if &header[0..4] != AGD_MAGIC {
        return Err(format!(
            "Signature invalide : attendu {:?}, obtenu {:?}",
            AGD_MAGIC,
            &header[0..4]
        ));
    }

    let version = read_u32(&header[4..8]).ok_or_else(|| "En-tête .agd tronqué".to_string())?;
    if !is_supported_version(version) {
        return Err(format!("Version non supportée : {}", version));
    }

    let width = read_u32(&header[8..12]).ok_or_else(|| "En-tête .agd tronqué".to_string())?;
    let height = read_u32(&header[12..16]).ok_or_else(|| "En-tête .agd tronqué".to_string())?;
    if width == 0 || height == 0 {
        return Err(
            "Dimensions de calque invalides (largeur et hauteur doivent être >= 1)".to_string(),
        );
    }
    if width > MAX_PROJECT_DIMENSION || height > MAX_PROJECT_DIMENSION {
        return Err(format!(
            "Dimensions {} x {} au-delà de la limite supportée ({} px)",
            width, height, MAX_PROJECT_DIMENSION
        ));
    }

    let layer_count =
        read_u32(&header[16..20]).ok_or_else(|| "En-tête .agd tronqué".to_string())?;

    // Protection anti-OOM / corruption : métadonnées minimales dépendantes de la version
    let max_possible_layers = (file_size_bytes.saturating_sub(20)) / min_layer_bytes(version);
    if (layer_count as u64) > max_possible_layers {
        return Err(format!(
            "Stream tronqué ou invalide : nombre de calques annoncé ({}) dépasse la capacité du fichier ({})",
            layer_count, max_possible_layers
        ));
    }

    Ok(AgdMetadata {
        path: path_ref.to_path_buf(),
        width,
        height,
        layer_count,
        file_size_bytes,
        modified,
    })
}

/// Sérialise un projet au format binaire .agd avec compression zlib de chaque calque
pub fn save_agd(project: &AgdProject) -> Result<Vec<u8>, String> {
    if project.width == 0
        || project.height == 0
        || project.width > MAX_PROJECT_DIMENSION
        || project.height > MAX_PROJECT_DIMENSION
    {
        return Err("Dimensions de projet invalides".to_string());
    }
    if project.layers.len() > u32::MAX as usize {
        return Err("Trop de calques".to_string());
    }

    let pixel_count = (project.width as usize)
        .checked_mul(project.height as usize)
        .ok_or_else(|| "Dimensions trop grandes (dépassement arithmétique)".to_string())?;
    let expected_size = pixel_count
        .checked_mul(4)
        .ok_or_else(|| "Dimensions trop grandes (dépassement arithmétique)".to_string())?;
    let mut total_pixel_bytes = 0u64;

    let mut out = Vec::new();
    // En-tête : Magic (4o), Version (4o), Largeur (4o), Hauteur (4o), Nombre de calques (4o)
    out.extend_from_slice(AGD_MAGIC);
    out.extend_from_slice(&AGD_VERSION.to_le_bytes());
    out.extend_from_slice(&project.width.to_le_bytes());
    out.extend_from_slice(&project.height.to_le_bytes());
    out.extend_from_slice(&(project.layers.len() as u32).to_le_bytes());

    for layer in &project.layers {
        if layer.pixels.len() != expected_size {
            return Err(format!(
                "Taille pixels inattendue : attendu {}, obtenu {}",
                expected_size,
                layer.pixels.len()
            ));
        }
        if !layer.opacity.is_finite() || !(0.0..=MAX_OPACITY).contains(&layer.opacity) {
            return Err(format!("Opacité invalide : {}", layer.opacity));
        }
        if layer.blend_mode_id() > AGD_MAX_BLEND_MODE {
            return Err(format!(
                "Mode de fusion invalide : {}",
                layer.blend_mode_id()
            ));
        }
        if let Some(mask) = layer.mask.as_deref()
            && mask.len() != pixel_count
        {
            return Err(format!(
                "Taille masque inattendue : attendu {}, obtenu {}",
                pixel_count,
                mask.len()
            ));
        }

        total_pixel_bytes = total_pixel_bytes
            .checked_add(expected_size as u64)
            .and_then(|total| {
                if layer.mask.is_some() {
                    total.checked_add(pixel_count as u64)
                } else {
                    Some(total)
                }
            })
            .ok_or_else(|| "Budget mémoire du projet dépassé".to_string())?;
        if total_pixel_bytes > MAX_AGD_PIXEL_BYTES {
            return Err(format!(
                "Projet trop volumineux : budget de {} octets pixels dépassé",
                MAX_AGD_PIXEL_BYTES
            ));
        }

        let name_bytes = layer.name.as_bytes();
        out.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.push(if layer.visible { 1 } else { 0 });
        out.extend_from_slice(&layer.opacity.to_le_bytes());
        out.extend_from_slice(&layer.blend_mode_id().to_le_bytes());

        // Compression du tampon de pixels RGBA via zlib
        let compressed = zlib_compress(&layer.pixels)?;
        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&compressed);

        // v2 : écrêtage, puis présence du masque. Quand le masque existe, sa
        // longueur compressée (u32) précède les octets zlib du masque 8 bits.
        out.push(u8::from(layer.clipping()));
        match layer.mask.as_deref() {
            None => out.push(0),
            Some(mask) => {
                out.push(1);
                let mask_compressed = zlib_compress(mask)?;
                if mask_compressed.len() > u32::MAX as usize {
                    return Err("Masque compressé trop volumineux".to_string());
                }
                out.extend_from_slice(&(mask_compressed.len() as u32).to_le_bytes());
                out.extend_from_slice(&mask_compressed);
            }
        }
    }

    Ok(out)
}

/// Désérialise un projet depuis un flux binaire .agd
pub fn load_agd(bytes: &[u8]) -> Result<AgdProject, String> {
    if bytes.len() < 20 {
        return Err("Fichier trop court pour un en-tête AGD1 valide".to_string());
    }

    if &bytes[0..4] != AGD_MAGIC {
        return Err(format!(
            "Signature invalide : attendu {:?}, obtenu {:?}",
            AGD_MAGIC,
            &bytes[0..4]
        ));
    }

    let version = read_u32(&bytes[4..8]).ok_or_else(|| "Stream .agd tronqué".to_string())?;
    if !is_supported_version(version) {
        return Err(format!("Version non supportée : {}", version));
    }

    let width = read_u32(&bytes[8..12]).ok_or_else(|| "Stream .agd tronqué".to_string())?;
    let height = read_u32(&bytes[12..16]).ok_or_else(|| "Stream .agd tronqué".to_string())?;
    if width == 0 || height == 0 {
        return Err(
            "Dimensions de calque invalides (largeur et hauteur doivent être >= 1)".to_string(),
        );
    }
    if width > MAX_PROJECT_DIMENSION || height > MAX_PROJECT_DIMENSION {
        return Err(format!(
            "Dimensions {} x {} au-delà de la limite supportée ({} px)",
            width, height, MAX_PROJECT_DIMENSION
        ));
    }
    let layer_count =
        read_u32(&bytes[16..20]).ok_or_else(|| "Stream .agd tronqué".to_string())? as usize;

    // Protection anti-OOM : métadonnées minimales dépendantes de la version
    let max_possible_layers = bytes.len().saturating_sub(20) / (min_layer_bytes(version) as usize);
    if layer_count > max_possible_layers {
        return Err(format!(
            "Stream tronqué ou invalide : nombre de calques annoncé ({}) dépasse la capacité du fichier ({})",
            layer_count, max_possible_layers
        ));
    }

    let mut cursor = 20;
    let mut layers = Vec::with_capacity(layer_count.min(256));
    let mut total_pixel_bytes = 0u64;

    for _ in 0..layer_count {
        if cursor + 4 > bytes.len() {
            return Err("Stream tronqué lors de la lecture du nom de calque".to_string());
        }
        let name_len = read_u32(&bytes[cursor..cursor + 4])
            .ok_or_else(|| "Stream .agd tronqué".to_string())? as usize;
        cursor += 4;

        if cursor + name_len > bytes.len() {
            return Err("Stream tronqué dans le corps du nom de calque".to_string());
        }
        let name = String::from_utf8(bytes[cursor..cursor + name_len].to_vec())
            .map_err(|e| format!("Encodage nom de calque invalide : {}", e))?;
        cursor += name_len;

        if cursor + 9 > bytes.len() {
            return Err("Stream tronqué dans les métadonnées de calque".to_string());
        }
        let visible = bytes[cursor] != 0;
        cursor += 1;
        let opacity = read_f32(&bytes[cursor..cursor + 4])
            .ok_or_else(|| "Stream .agd tronqué".to_string())?;
        cursor += 4;
        let blend_mode = read_u32(&bytes[cursor..cursor + 4])
            .ok_or_else(|| "Stream .agd tronqué".to_string())?;
        cursor += 4;

        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(format!("Opacité invalide : {}", opacity));
        }
        if blend_mode > AGD_MAX_BLEND_MODE {
            return Err(format!("Mode de fusion invalide : {}", blend_mode));
        }

        if cursor + 4 > bytes.len() {
            return Err("Stream tronqué lors de la taille du payload".to_string());
        }
        let comp_len = read_u32(&bytes[cursor..cursor + 4])
            .ok_or_else(|| "Stream .agd tronqué".to_string())? as usize;
        cursor += 4;

        if cursor + comp_len > bytes.len() {
            return Err("Stream tronqué dans le payload zlib".to_string());
        }
        let comp_data = &bytes[cursor..cursor + comp_len];
        cursor += comp_len;

        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| "Dimensions trop grandes (dépassement arithmétique)".to_string())?;
        let expected_size = pixel_count
            .checked_mul(4)
            .ok_or_else(|| "Dimensions trop grandes (dépassement arithmétique)".to_string())?;

        total_pixel_bytes = total_pixel_bytes
            .checked_add(expected_size as u64)
            .ok_or_else(|| "Budget mémoire du projet dépassé".to_string())?;
        if total_pixel_bytes > MAX_AGD_PIXEL_BYTES {
            return Err(format!(
                "Projet trop volumineux : budget de {} octets pixels dépassé",
                MAX_AGD_PIXEL_BYTES
            ));
        }

        let mut decoder = ZlibDecoder::new(comp_data);
        let mut pixels = Vec::with_capacity(expected_size.min(16 * 1024 * 1024));
        decoder
            .by_ref()
            .take(expected_size.saturating_add(1) as u64)
            .read_to_end(&mut pixels)
            .map_err(|e| format!("Erreur décompression zlib : {}", e))?;

        if pixels.len() != expected_size {
            return Err(format!(
                "Taille pixels inattendue : attendu {}, obtenu {}",
                expected_size,
                pixels.len()
            ));
        }

        let mut clipping = false;
        let mut mask = None;
        if version >= 2 {
            if cursor + 2 > bytes.len() {
                return Err("Stream tronqué lors de la lecture des attributs v2".to_string());
            }
            let clipping_byte = bytes[cursor];
            let mask_present = bytes[cursor + 1];
            cursor += 2;
            if clipping_byte > 1 {
                return Err(format!("Valeur d'écrêtage invalide : {}", clipping_byte));
            }
            if mask_present > 1 {
                return Err(format!("Drapeau de masque non supporté : {}", mask_present));
            }
            clipping = clipping_byte == 1;

            if mask_present == 1 {
                if cursor + 4 > bytes.len() {
                    return Err(
                        "Stream tronqué lors de la lecture de la taille du masque".to_string()
                    );
                }
                let mask_len = read_u32(&bytes[cursor..cursor + 4])
                    .ok_or_else(|| "Stream .agd tronqué".to_string())?
                    as usize;
                cursor += 4;

                // Une longueur annoncée ne peut dépasser ni les octets restants
                // du fichier ni le budget global de pixels non compressés.
                if mask_len as u64 > MAX_AGD_PIXEL_BYTES
                    || mask_len > bytes.len().saturating_sub(cursor)
                {
                    return Err(format!("Longueur de masque excessive : {}", mask_len));
                }
                total_pixel_bytes = total_pixel_bytes
                    .checked_add(pixel_count as u64)
                    .ok_or_else(|| "Budget mémoire du projet dépassé".to_string())?;
                if total_pixel_bytes > MAX_AGD_PIXEL_BYTES {
                    return Err(format!(
                        "Projet trop volumineux : budget de {} octets pixels dépassé",
                        MAX_AGD_PIXEL_BYTES
                    ));
                }

                let comp_data = &bytes[cursor..cursor + mask_len];
                cursor += mask_len;
                let mut decoder = ZlibDecoder::new(comp_data);
                let mut mask_bytes = Vec::with_capacity(pixel_count.min(16 * 1024 * 1024));
                decoder
                    .by_ref()
                    .take(pixel_count.saturating_add(1) as u64)
                    .read_to_end(&mut mask_bytes)
                    .map_err(|e| format!("Erreur décompression zlib du masque : {}", e))?;
                if mask_bytes.len() != pixel_count {
                    return Err(format!(
                        "Taille masque inattendue : attendu {}, obtenu {}",
                        pixel_count,
                        mask_bytes.len()
                    ));
                }
                mask = Some(mask_bytes);
            }
        }

        layers.push(AgdLayer {
            name,
            visible,
            opacity,
            blend_mode: blend_mode | if clipping { AGD_CLIPPING_FLAG } else { 0 },
            pixels,
            mask,
        });
    }

    Ok(AgdProject {
        width,
        height,
        layers,
    })
}
