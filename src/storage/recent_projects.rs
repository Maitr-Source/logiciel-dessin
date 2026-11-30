//! Liste persistante des projets récents.

use super::agd::{AgdMetadata, read_project_metadata};

pub const MAX_RECENT_PROJECTS: usize = 15;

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
