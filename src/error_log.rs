//! Journal d'erreurs sur disque pour les builds sans console.
//!
//! Le fichier `atelier-dessin.log` est cree a cote de l'executable. Toutes les
//! erreurs demarrent par une date et un niveau, afin de pouvoir diagnostiquer
//! un crash sans fenetre de terminal.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

static LOG_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

fn default_path() -> PathBuf {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|parent| parent.to_path_buf()))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("atelier-dessin.log")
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
    let path = default_path();
    let installed = match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut file) => {
            let _ = writeln!(file, "{} INFO demarrage", timestamp());
            true
        }
        Err(_) => false,
    };
    let _ = LOG_PATH.set(if installed { Some(path) } else { None });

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
}
