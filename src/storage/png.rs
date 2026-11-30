//! Écriture de l'image composite après lecture des pixels.

use std::path::Path;

pub(crate) fn save_rgba(
    path: &Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<String, String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image::save_buffer(path, pixels, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}
