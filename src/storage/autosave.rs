//! Recherche des sauvegardes de secours.

use super::{agd_file::load_from_path, recent_projects::RecentProjectsStore};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Nom historique de l'autosauvegarde partagée.
pub const AUTOSAVE_FILE_NAME: &str = ".autosave.agd";

/// Informations minimales sur un autosave récupérable au démarrage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutosaveInfo {
    pub path: std::path::PathBuf,
    /// Projet .agd auquel l'autosave se rapporte, lorsqu'il est connu.
    pub project_path: Option<std::path::PathBuf>,
    pub modified: std::time::SystemTime,
}

/// Répertoire par défaut utilisé lorsqu'aucun projet n'a encore de chemin.
pub fn default_autosave_path() -> std::path::PathBuf {
    RecentProjectsStore::default_persistence_path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join(AUTOSAVE_FILE_NAME)
}

/// Destination réservée au projet nommé. Sans projet, renvoie le chemin historique.
pub fn autosave_path_for(project: Option<&std::path::Path>) -> std::path::PathBuf {
    autosave_path_with_default(project, &default_autosave_path())
}

pub(crate) fn autosave_path_with_default(
    project: Option<&std::path::Path>,
    default_path: &std::path::Path,
) -> std::path::PathBuf {
    project
        .and_then(|path| {
            Some(
                path.parent()?
                    .join(".agd-autosaves")
                    .join(path.file_name()?)
                    .join("recovery.agd"),
            )
        })
        .unwrap_or_else(|| default_path.to_path_buf())
}

fn drafts_directory(default_path: &Path) -> PathBuf {
    default_path.with_file_name(".agd-drafts")
}

pub(crate) fn new_draft_path(default_path: &Path) -> PathBuf {
    static NEXT_DRAFT: AtomicU64 = AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sequence = NEXT_DRAFT.fetch_add(1, Ordering::Relaxed);
    drafts_directory(default_path).join(format!("{time}-{}-{sequence}.agd", std::process::id()))
}

pub(crate) fn is_draft_path(path: &Path, default_path: &Path) -> bool {
    path.parent() == Some(drafts_directory(default_path).as_path())
        && path.extension().is_some_and(|extension| extension == "agd")
}

/// Détecte l'autosauvegarde d'un projet, ou le brouillon valide le plus récent.
pub fn detect_autosave(project: Option<&Path>) -> Option<AutosaveInfo> {
    let default_path = default_autosave_path();
    match project {
        Some(path) => detect_file(
            autosave_path_with_default(Some(path), &default_path),
            Some(path),
        ),
        None => find_recoverable_with_default(&[], &default_path),
    }
}

fn detect_file(path: PathBuf, project: Option<&Path>) -> Option<AutosaveInfo> {
    let fs_meta = std::fs::metadata(&path).ok()?;
    if !fs_meta.is_file() {
        return None;
    }
    let modified = fs_meta.modified().ok()?;
    if let Some(project_modified) = project
        .and_then(|project| std::fs::metadata(project).ok())
        .and_then(|metadata| metadata.modified().ok())
        && modified <= project_modified
    {
        return None;
    }
    load_from_path(&path).ok()?;
    Some(AutosaveInfo {
        path,
        project_path: project.map(Path::to_path_buf),
        modified,
    })
}

/// Cherche la sauvegarde valide la plus récente dans le profil et près des projets récents.
pub fn find_recoverable_autosave(projects: &[PathBuf]) -> Option<AutosaveInfo> {
    find_recoverable_with_default(projects, &default_autosave_path())
}

pub(crate) fn find_recoverable_with_default(
    projects: &[PathBuf],
    default_path: &Path,
) -> Option<AutosaveInfo> {
    let named = projects.iter().filter_map(|project| {
        detect_file(
            autosave_path_with_default(Some(project), default_path),
            Some(project),
        )
    });
    let drafts = std::fs::read_dir(drafts_directory(default_path))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| is_draft_path(path, default_path));
    // Un fichier portant le nom historique peut aussi être un projet choisi
    // par l'utilisateur. Comparer les chemins résolus, notamment sous Windows.
    let known_legacy_names: Vec<_> = projects
        .iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(AUTOSAVE_FILE_NAME))
        })
        .filter_map(|path| path.canonicalize().ok())
        .collect();
    let legacy = std::iter::once(default_path.to_path_buf())
        .chain(
            projects
                .iter()
                .map(|path| path.with_file_name(AUTOSAVE_FILE_NAME)),
        )
        .filter_map(|path| {
            let canonical = path.canonicalize().ok()?;
            (!known_legacy_names.contains(&canonical)).then_some(path)
        });
    named
        .chain(
            drafts
                .chain(legacy)
                .filter_map(|path| detect_file(path, None)),
        )
        .max_by_key(|info| info.modified)
}
