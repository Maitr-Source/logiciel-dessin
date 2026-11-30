//! Publication d'un fichier complet par renommage dans le même répertoire.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    prepare_file(path, bytes)?.publish()
}

pub(crate) struct PreparedFile {
    temp: PathBuf,
    target: PathBuf,
}

impl PreparedFile {
    pub(crate) fn publish(self) -> Result<(), String> {
        // Le temporaire est sur le même volume que la cible. Un verrou sur
        // la destination laisse le fichier précédent en place.
        fs::rename(&self.temp, &self.target)
            .map_err(|error| format!("Remplacement de {:?} : {error}", self.target))
    }
}

impl Drop for PreparedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}

pub(crate) fn prepare_file(path: &Path, bytes: &[u8]) -> Result<PreparedFile, String> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|error| format!("Création du répertoire {parent:?} : {error}"))?;
    let (temp, mut file) = loop {
        let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(".agd-write-{}-{sequence}.tmp", std::process::id()));
        if path.file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case(temp.file_name().expect("nom du temporaire"))
        }) {
            continue;
        }
        match OpenOptions::new().create_new(true).write(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Création du temporaire {temp:?} : {error}")),
        }
    };

    let prepared = PreparedFile {
        temp,
        target: path.to_path_buf(),
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    written.map_err(|error| format!("Écriture de {path:?} : {error}"))?;
    Ok(prepared)
}
