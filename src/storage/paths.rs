//! Chemins de persistance d'une instance de l'application.

use super::{autosave, recent_projects::RecentProjectsStore};
use crate::{shortcuts::ShortcutTable, ui::dock::layout::DockLayout};
use std::path::{Path, PathBuf};

pub(crate) struct ProfilePaths {
    pub layout: PathBuf,
    pub shortcuts: Option<PathBuf>,
    pub recents: PathBuf,
    pub autosave: PathBuf,
}

impl Default for ProfilePaths {
    fn default() -> Self {
        Self {
            layout: DockLayout::default_persistence_path(),
            shortcuts: ShortcutTable::config_path(),
            recents: RecentProjectsStore::default_persistence_path(),
            autosave: autosave::default_autosave_path(),
        }
    }
}

impl ProfilePaths {
    pub fn in_directory(root: &Path) -> Self {
        Self {
            layout: root.join("layout.txt"),
            shortcuts: Some(root.join("shortcuts.txt")),
            recents: root.join("recents.txt"),
            autosave: root.join(autosave::AUTOSAVE_FILE_NAME),
        }
    }
}
