//! Lecture et écriture de projets AGD sur disque.

use super::{
    agd::{load_agd, save_agd},
    replace::{PreparedFile, prepare_file},
};
use crate::drawing::document::AgdProject;

/// Sauvegarde un projet .agd directement dans un fichier.
///
/// Le contenu est écrit dans un fichier temporaire du même répertoire avant son installation.
pub fn save_to_path(project: &AgdProject, path: impl AsRef<std::path::Path>) -> Result<(), String> {
    prepare_project(project, path.as_ref())?.publish()
}

pub(crate) fn prepare_project(
    project: &AgdProject,
    path: &std::path::Path,
) -> Result<PreparedFile, String> {
    prepare_file(path, &save_agd(project)?)
}

/// Charge un projet .agd directement depuis un fichier.
pub fn load_from_path(path: impl AsRef<std::path::Path>) -> Result<AgdProject, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("Erreur de lecture du fichier .agd : {}", e))?;
    load_agd(&bytes)
}
