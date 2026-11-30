//! Journal d'erreurs sur disque pour les builds sans console.
//!
//! Le fichier `atelier-dessin.log` est cree a cote de l'executable. Si ce
//! dossier refuse l'ecriture, par exemple dans une installation en lecture
//! seule, le journal est cree dans le dossier du profil
//! (`%APPDATA%\logiciel-dessin` sous Windows). Toutes les lignes demarrent
//! par une date et un niveau, afin de pouvoir diagnostiquer un crash sans
//! fenetre de terminal.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Nom du fichier journal.
pub const LOG_FILE_NAME: &str = "atelier-dessin.log";

static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

fn executable_directory() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.to_path_buf()))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn profile_directory() -> Option<PathBuf> {
    crate::storage::recent_projects::RecentProjectsStore::default_persistence_path()
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// Emplacements essayes dans l'ordre : dossier de l'executable, puis profil.
pub fn candidate_paths() -> Vec<PathBuf> {
    let mut paths = vec![executable_directory().join(LOG_FILE_NAME)];
    if let Some(profile) = profile_directory() {
        let path = profile.join(LOG_FILE_NAME);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// Ouvre le premier emplacement accessible en ajout et y ecrit `first_line`.
/// Le dossier parent est cree au besoin, sauf pour le premier candidat qui
/// doit deja exister. Retourne le chemin retenu.
pub fn open_first_writable(candidates: &[PathBuf], first_line: &str) -> Option<PathBuf> {
    candidates.iter().enumerate().find_map(|(index, path)| {
        if index > 0
            && let Some(parent) = path.parent()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()?;
        writeln!(file, "{first_line}").ok()?;
        Some(path.clone())
    })
}

fn timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    // Conversion jours depuis l'epoch en date civile (algorithme de Howard Hinnant).
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        year, month, day, hour, minute, second
    )
}

/// Installe le journal et un gestionnaire de panique qui y ecrit.
/// Sans appel a cette fonction, [log] reste silencieux.
pub fn install() {
    let first_line = format!(
        "{} INFO demarrage version {} commit {}",
        timestamp(),
        crate::build_info::VERSION,
        crate::build_info::COMMIT
    );
    let _ = LOG_PATH.set(open_first_writable(&candidate_paths(), &first_line));

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log("PANIQUE", &format!("{}", info));
        previous(info);
    }));
}

/// Chemin du journal, s'il a pu etre ouvert.
pub fn path() -> Option<&'static PathBuf> {
    LOG_PATH.get().and_then(|slot| slot.as_ref())
}

/// Ajoute une ligne au journal. Les erreurs d'ecriture sont ignorees : le
/// journal ne doit jamais faire echouer l'application.
pub fn log(level: &str, message: &str) {
    let Some(Some(path)) = LOG_PATH.get() else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{} {} {}", timestamp(), level, message);
        let _ = file.flush();
    }
}

/// Variante pratique pour les resultats `Result<T, E>`.
pub fn log_error(context: &str, error: &dyn std::fmt::Display) {
    log("ERREUR", &format!("{} : {}", context, error));
}

/// Ecrit un avertissement non fatal.
pub fn warn(message: &str) {
    log("AVERTISSEMENT", message);
}

/// Verifie que le journal est accessible (utile pour les tests).
pub fn is_available() -> bool {
    path().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_uses_iso_layout() {
        let stamp = timestamp();
        assert_eq!(stamp.len(), 19);
        assert_eq!(&stamp[4..5], "-");
        assert_eq!(&stamp[7..8], "-");
        assert_eq!(&stamp[10..11], " ");
        assert_eq!(&stamp[13..14], ":");
        assert_eq!(&stamp[16..17], ":");
    }

    #[test]
    fn install_then_log_do_not_fail() {
        install();
        assert!(is_available());
        log("TEST", "message de verification");
    }

    #[test]
    fn unwritable_first_candidate_falls_back_to_profile() {
        let root = std::env::temp_dir().join(format!(
            "atelier-journal-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        // Un fichier ordinaire a la place du dossier rend le premier chemin
        // impossible a ouvrir, comme un dossier d'installation protege.
        let blocked_directory = root.join("installation");
        std::fs::write(&blocked_directory, b"").unwrap();
        let blocked = blocked_directory.join(LOG_FILE_NAME);
        let profile = root
            .join("profil")
            .join("logiciel-dessin")
            .join(LOG_FILE_NAME);

        let chosen = open_first_writable(&[blocked.clone(), profile.clone()], "ligne");

        assert_eq!(chosen.as_deref(), Some(profile.as_path()));
        assert_eq!(
            std::fs::read_to_string(&profile).unwrap(),
            "ligne
"
        );
        assert!(!blocked.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn candidates_start_next_to_executable() {
        let candidates = candidate_paths();
        assert_eq!(candidates[0], executable_directory().join(LOG_FILE_NAME));
        assert!(candidates.iter().all(|path| path.ends_with(LOG_FILE_NAME)));
    }
}
