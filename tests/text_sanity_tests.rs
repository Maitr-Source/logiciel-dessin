//! Garde-fou de propreté typographique.
//!
//! Tous les fichiers sources et documentaires du projet doivent rester lisibles
//! sans dépendre de glyphes décoratifs : ASCII plus accents français uniquement.
//! Les points de code sont écrits en échappements numériques pour que ce test
//! ne contienne lui-même aucun caractère interdit.

use std::fs;
use std::path::{Path, PathBuf};

const SKIPPED_DIRS: [&str; 3] = ["target", "vendor", ".git"];
const TEXT_EXTENSIONS: [&str; 13] = [
    "rs", "md", "txt", "toml", "json", "yml", "yaml", "sh", "ps1", "py", "ini", "cfg", "wgsl",
];

/// Accents francais autorises (lettres latines accentuees, ligature oe).
fn is_allowed(codepoint: u32) -> bool {
    codepoint <= 0x7F
        || matches!(
            codepoint,
            0x00C0
                | 0x00C2
                | 0x00C7
                | 0x00C8
                | 0x00C9
                | 0x00CA
                | 0x00CB
                | 0x00CE
                | 0x00CF
                | 0x00D4
                | 0x00D9
                | 0x00DB
                | 0x00E0
                | 0x00E2
                | 0x00E4
                | 0x00E7
                | 0x00E8
                | 0x00E9
                | 0x00EA
                | 0x00EB
                | 0x00EC
                | 0x00ED
                | 0x00EE
                | 0x00EF
                | 0x00F1
                | 0x00F2
                | 0x00F3
                | 0x00F4
                | 0x00F6
                | 0x00F9
                | 0x00FB
                | 0x00FC
                | 0x0152
                | 0x0153
        )
}

fn is_text_file(path: &Path) -> bool {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => TEXT_EXTENSIONS
            .iter()
            .any(|allowed| ext.eq_ignore_ascii_case(allowed)),
        None => true,
    }
}

fn scan_file(path: &Path, offenders: &mut Vec<String>) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        return;
    };
    for (index, line) in text.lines().enumerate() {
        for character in line.chars() {
            let codepoint = character as u32;
            if !is_allowed(codepoint) {
                offenders.push(format!(
                    "{}:{}: U+{:04X}",
                    path.display(),
                    index + 1,
                    codepoint
                ));
            }
        }
    }
}

fn scan_directory(directory: &Path, offenders: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let is_skipped = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| SKIPPED_DIRS.contains(&name));
            if !is_skipped {
                scan_directory(&path, offenders);
            }
        } else if is_text_file(&path) {
            scan_file(&path, offenders);
        }
    }
}

#[test]
fn project_files_use_ascii_or_french_accents_only() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut offenders = Vec::new();
    scan_directory(&root, &mut offenders);
    assert!(
        offenders.is_empty(),
        "caracteres decoratifs interdits:\n{}",
        offenders.join("\n")
    );
}
