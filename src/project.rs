//! Format de projet multi-calques natif (.agd) avec compression zlib
#![allow(dead_code)]

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};

pub const AGD_MAGIC: &[u8; 4] = b"AGD1";
pub const AGD_VERSION: u32 = 1;
pub const MAX_RECENT_PROJECTS: usize = 15;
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
/// sans charger ni décompresser les calques en mémoire.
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
    if version != AGD_VERSION {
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

    // Protection anti-OOM / corruption : chaque calque nécessite au minimum 17 octets
    let max_possible_layers = (file_size_bytes.saturating_sub(20)) / 17;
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

/// Normalise un chemin en supprimant le préfixe Windows `\\?\` si présent
fn normalize_path(path: std::path::PathBuf) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
            return std::path::PathBuf::from(format!(r"\\{}", stripped));
        }
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return std::path::PathBuf::from(stripped);
        }
    }
    path
}

/// Gestionnaire persistant de la liste des projets récents
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentProjectsStore {
    pub file_path: std::path::PathBuf,
    pub projects: Vec<std::path::PathBuf>,
}

impl RecentProjectsStore {
    /// Construit une instance par défaut stockée dans `%APPDATA%/logiciel-dessin/recents.txt`
    /// (ou sous `$HOME/.config/logiciel-dessin/recents.txt` / `.recent_projects.txt`) et tente de charger l'historique.
    pub fn new_default() -> Self {
        let file_path = Self::default_persistence_path();
        let mut store = Self {
            file_path,
            projects: Vec::new(),
        };
        let _ = store.load();
        store
    }

    /// Construit une instance personnalisée pointant vers un chemin de persistance donné.
    pub fn new_with_path(file_path: impl Into<std::path::PathBuf>) -> Self {
        let mut store = Self {
            file_path: file_path.into(),
            projects: Vec::new(),
        };
        let _ = store.load();
        store
    }

    /// Calcule le chemin de stockage par défaut selon l'OS
    pub fn default_persistence_path() -> std::path::PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            std::path::PathBuf::from(appdata)
                .join("logiciel-dessin")
                .join("recents.txt")
        } else if let Some(home) = std::env::var_os("HOME") {
            std::path::PathBuf::from(home)
                .join(".config")
                .join("logiciel-dessin")
                .join("recents.txt")
        } else if let Some(userprofile) = std::env::var_os("USERPROFILE") {
            std::path::PathBuf::from(userprofile)
                .join(".config")
                .join("logiciel-dessin")
                .join("recents.txt")
        } else {
            std::path::PathBuf::from(".recent_projects.txt")
        }
    }

    /// Lit le fichier des récents, ignore les lignes vides, chemins inexistants ou corrompus,
    /// et conserve au maximum 15 entrées uniques.
    pub fn load(&mut self) -> Result<(), String> {
        if self.file_path.as_os_str().is_empty() || !self.file_path.exists() {
            self.projects.clear();
            return Ok(());
        }

        let content = std::fs::read_to_string(&self.file_path)
            .map_err(|e| format!("Erreur lors de la lecture du fichier de récents : {}", e))?;

        let mut valid_projects = Vec::new();
        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let path = std::path::PathBuf::from(trimmed);
            if !path.exists() {
                continue;
            }
            // Vérifier que le fichier .agd est valide et non corrompu
            if read_project_metadata(&path).is_err() {
                continue;
            }
            let canonical = std::fs::canonicalize(&path)
                .map(normalize_path)
                .unwrap_or(path);

            if !valid_projects.contains(&canonical) {
                valid_projects.push(canonical);
                if valid_projects.len() >= MAX_RECENT_PROJECTS {
                    break;
                }
            }
        }

        self.projects = valid_projects;
        Ok(())
    }

    /// Écrit les chemins valides canoniques dans le fichier de persistance, un par ligne.
    pub fn save(&self) -> Result<(), String> {
        if self.file_path.as_os_str().is_empty() {
            return Err("Chemin de persistance non spécifié".to_string());
        }

        if let Some(parent) = self.file_path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.exists()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Impossible de créer le répertoire parent : {}", e))?;
        }

        let mut lines = Vec::new();
        for p in &self.projects {
            if p.exists() {
                let canon = std::fs::canonicalize(p)
                    .map(normalize_path)
                    .unwrap_or_else(|_| p.clone());
                lines.push(canon.to_string_lossy().to_string());
            } else {
                lines.push(p.to_string_lossy().to_string());
            }
        }

        let content = if lines.is_empty() {
            String::new()
        } else {
            format!("{}\n", lines.join("\n"))
        };

        std::fs::write(&self.file_path, content)
            .map_err(|e| format!("Erreur lors de l'écriture du fichier de récents : {}", e))?;

        Ok(())
    }

    /// Ajoute un chemin ou le promeut en tête (MRU), élimine les doublons, tronque à 15 entrées max et sauvegarde.
    pub fn add(&mut self, path: impl AsRef<std::path::Path>) {
        let p = path.as_ref();
        let normalized = if p.exists() {
            std::fs::canonicalize(p)
                .map(normalize_path)
                .unwrap_or_else(|_| p.to_path_buf())
        } else {
            normalize_path(p.to_path_buf())
        };

        self.projects.retain(|item| item != &normalized);
        self.projects.insert(0, normalized);
        self.projects.truncate(MAX_RECENT_PROJECTS);

        let _ = self.save();
    }

    /// Itère sur les projets enregistrés et renvoie la liste des métadonnées valides.
    pub fn get_metadata_list(&self) -> Vec<AgdMetadata> {
        self.projects
            .iter()
            .filter_map(|p| read_project_metadata(p).ok())
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgdLayer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: u32,
    pub pixels: Vec<u8>, // RGBA8 décompressé
}

#[derive(Debug, Clone, PartialEq)]
pub struct AgdProject {
    pub width: u32,
    pub height: u32,
    pub layers: Vec<AgdLayer>,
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

    let expected_size = (project.width as usize)
        .checked_mul(project.height as usize)
        .and_then(|wh| wh.checked_mul(4))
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
        if layer.blend_mode > crate::layer::BlendMode::Add as u32 {
            return Err(format!("Mode de fusion invalide : {}", layer.blend_mode));
        }
        total_pixel_bytes = total_pixel_bytes
            .checked_add(expected_size as u64)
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
        out.extend_from_slice(&layer.blend_mode.to_le_bytes());

        // Compression du tampon de pixels RGBA via zlib
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&layer.pixels)
            .map_err(|e| format!("Échec d'écriture compression zlib : {}", e))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("Échec finalisation compression zlib : {}", e))?;

        out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
        out.extend_from_slice(&compressed);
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
    if version != AGD_VERSION {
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

    // Protection anti-OOM : chaque calque nécessite au minimum 17 octets de métadonnées
    let max_possible_layers = (bytes.len().saturating_sub(20)) / 17;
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
        if blend_mode > crate::layer::BlendMode::Add as u32 {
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

        let expected_size = (width as usize)
            .checked_mul(height as usize)
            .and_then(|wh| wh.checked_mul(4))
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

/// Sauvegarde un projet .agd directement dans un fichier.
///
/// Écriture dans un fichier temporaire du même répertoire puis renommage :
/// une interruption pendant l'écriture ne corrompt pas le fichier cible.
pub fn save_to_path(project: &AgdProject, path: impl AsRef<std::path::Path>) -> Result<(), String> {
    let bytes = save_agd(project)?;
    let path = path.as_ref();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Erreur de création du répertoire : {}", e))?;

    let name = path
        .file_name()
        .ok_or_else(|| "Chemin de fichier invalide".to_string())?
        .to_string_lossy();
    let temp = parent.join(format!(".{}.{}.tmp", name, std::process::id()));
    let backup = parent.join(format!(".{}.{}.bak", name, std::process::id()));

    std::fs::write(&temp, &bytes)
        .map_err(|e| format!("Erreur d'écriture du fichier .agd : {}", e))?;

    if path.exists() {
        let _ = std::fs::remove_file(&backup);
        std::fs::rename(path, &backup)
            .map_err(|e| format!("Erreur de sauvegarde du fichier existant : {}", e))?;
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, path);
        }
        let _ = std::fs::remove_file(&temp);
        return Err(format!("Erreur de renommage du fichier .agd : {}", err));
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

/// Charge un projet .agd directement depuis un fichier
pub fn load_from_path(path: impl AsRef<std::path::Path>) -> Result<AgdProject, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Erreur de lecture du fichier .agd : {}", e))?;
    load_agd(&bytes)
}
