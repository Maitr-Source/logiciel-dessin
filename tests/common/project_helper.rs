//! .agd Binary Format Serialization, PNG Export & UI State Helpers
#![allow(dead_code)]

use std::io::{Read, Write};
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

pub const AGD_MAGIC: &[u8; 4] = b"AGD1";
pub const AGD_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct AgdLayer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: u32,
    pub pixels: Vec<u8>, // RGBA8 uncompressed
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgdProject {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<AgdLayer>,
}

/// Serializes project to .agd binary format with zlib compression
pub fn save_agd(project: &AgdProject) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(AGD_MAGIC);
    out.extend_from_slice(&AGD_VERSION.to_le_bytes());
    out.extend_from_slice(&project.width.to_le_bytes());
    out.extend_from_slice(&project.height.to_le_bytes());
    out.extend_from_slice(&(project.layers.len() as u32).to_le_bytes());

    for layer in &project.layers {
        let name_bytes = layer.name.as_bytes();
        out.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.push(if layer.visible { 1 } else { 0 });
        out.extend_from_slice(&layer.opacity.to_le_bytes());
        out.extend_from_slice(&layer.blend_mode.to_le_bytes());

        // Compress pixel buffer with zlib
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&layer.pixels).expect("zlib compression write");
        let compressed = encoder.finish().expect("zlib compression finish");

        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&compressed);
    }

    out
}

/// Deserializes project from .agd binary stream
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

    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    if version != AGD_VERSION {
        return Err(format!("Version non supportée : {}", version));
    }

    let width = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let height = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    let layer_count = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;

    let max_possible_layers = (bytes.len().saturating_sub(20)) / 17;
    if layer_count > max_possible_layers {
        return Err(format!(
            "Stream tronqué ou invalide : nombre de calques annoncé ({}) dépasse la capacité du fichier ({})",
            layer_count, max_possible_layers
        ));
    }

    let mut cursor = 20;
    let mut layers = Vec::with_capacity(layer_count.min(256));

    for _ in 0..layer_count {
        if cursor + 4 > bytes.len() {
            return Err("Stream tronqué lors de la lecture du nom de calque".to_string());
        }
        let name_len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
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
        let opacity = f32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;
        let blend_mode = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;

        if cursor + 4 > bytes.len() {
            return Err("Stream tronqué lors de la taille du payload".to_string());
        }
        let comp_len = u32::from_le_bytes(bytes[cursor..cursor + 4].try_into().unwrap()) as usize;
        cursor += 4;

        if cursor + comp_len > bytes.len() {
            return Err("Stream tronqué dans le payload zlib".to_string());
        }
        let comp_data = &bytes[cursor..cursor + comp_len];
        cursor += comp_len;

        let mut decoder = ZlibDecoder::new(comp_data);
        let mut pixels = Vec::new();
        decoder
            .read_to_end(&mut pixels)
            .map_err(|e| format!("Erreur décompression zlib : {}", e))?;

        let expected_size = (width as usize)
            .checked_mul(height as usize)
            .and_then(|wh| wh.checked_mul(4))
            .ok_or_else(|| "Dimensions de calque trop grandes (dépassement arithmétique)".to_string())?;

        if pixels.len() != expected_size {
            return Err(format!(
                "Taille pixels inattendue : attendu {}, obtenu {}",
                expected_size,
                pixels.len()
            ));
        }

        layers.push(AgdLayer {
            name,
            visible,
            opacity,
            blend_mode,
            pixels,
        });
    }

    Ok(AgdProject {
        width,
        height,
        layers,
    })
}

/// Validates PNG magic byte signature
pub fn validate_png_header(bytes: &[u8]) -> bool {
    const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    bytes.len() >= 8 && &bytes[0..8] == &PNG_SIG
}

/// Encodes an RGBA pixel buffer to PNG bytes using the image crate
pub fn encode_png_buffer(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let img: image::ImageBuffer<image::Rgba<u8>, _> =
        image::ImageBuffer::from_raw(width, height, pixels.to_vec())
            .ok_or_else(|| "Taille de buffer incompatible avec dimensions".to_string())?;

    img.write_to(
        &mut std::io::Cursor::new(&mut out),
        image::ImageFormat::Png,
    )
    .map_err(|e| format!("Erreur d'encodage PNG : {}", e))?;

    Ok(out)
}

/// UI Fullscreen toggle simulation state
#[derive(Debug, Clone, Default)]
pub struct UiState {
    pub is_fullscreen: bool,
}

impl UiState {
    pub fn new() -> Self {
        Self {
            is_fullscreen: false,
        }
    }

    pub fn toggle_fullscreen(&mut self) {
        self.is_fullscreen = !self.is_fullscreen;
    }
}
