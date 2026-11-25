//! Navigateur de fichiers intégré à egui, sans dépendance supplémentaire.
//!
//! Il fournit les opérations Ouvrir / Enregistrer / Exporter avec un filtre
//! d'extension et une confirmation d'écrasement.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialogKind {
    OpenAgd,
    SaveAgd,
    ExportPng,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDialogAction {
    None,
    Open(PathBuf),
    Save(PathBuf),
    Export(PathBuf),
    Cancel,
}

#[derive(Debug)]
pub struct FileDialogState {
    pub open: bool,
    pub kind: FileDialogKind,
    pub current_dir: PathBuf,
    pub name_input: String,
    pub error: Option<String>,
    overwrite_confirmed: bool,
}

impl Default for FileDialogState {
    fn default() -> Self {
        Self {
            open: false,
            kind: FileDialogKind::OpenAgd,
            current_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            name_input: String::new(),
            error: None,
            overwrite_confirmed: false,
        }
    }
}

impl FileDialogState {
    pub fn open(&mut self, kind: FileDialogKind, default_path: Option<&Path>) {
        self.kind = kind;
        self.error = None;
        self.overwrite_confirmed = false;
        if let Some(path) = default_path {
            if path.is_file() {
                self.current_dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
                self.name_input = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
            } else if path.is_dir() {
                self.current_dir = path.to_path_buf();
                self.name_input.clear();
            } else if let Some(parent) = path.parent() {
                self.current_dir = if parent.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    parent.to_path_buf()
                };
                self.name_input = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
            }
        } else {
            self.name_input = match kind {
                FileDialogKind::OpenAgd => String::new(),
                FileDialogKind::SaveAgd => "projet.agd".to_string(),
                FileDialogKind::ExportPng => "dessin.png".to_string(),
            };
        }
        self.name_input = self.with_extension(&self.name_input.clone());
        self.open = true;
    }

    fn extension(&self) -> &'static str {
        match self.kind {
            FileDialogKind::OpenAgd | FileDialogKind::SaveAgd => "agd",
            FileDialogKind::ExportPng => "png",
        }
    }

    fn with_extension(&self, name: &str) -> String {
        let name = name.trim();
        if name.is_empty() {
            return String::new();
        }
        if Path::new(name).extension().is_some() {
            name.to_string()
        } else {
            format!("{}.{}", name, self.extension())
        }
    }

    fn resolved_path(&self) -> Result<PathBuf, String> {
        if self.name_input.trim().is_empty() {
            return Err("Saisissez un nom de fichier.".to_string());
        }
        let name = self.with_extension(&self.name_input);
        let path = self.current_dir.join(name);
        if path.is_dir() {
            return Err("Le nom désigne un répertoire.".to_string());
        }
        Ok(path)
    }

    pub fn show(&mut self, ctx: &egui::Context) -> FileDialogAction {
        if !self.open {
            return FileDialogAction::None;
        }

        let mut action = FileDialogAction::None;
        let mut close = false;
        let mut navigate: Option<PathBuf> = None;

        let title = match self.kind {
            FileDialogKind::OpenAgd => "Ouvrir un projet (.agd)",
            FileDialogKind::SaveAgd => "Enregistrer le projet (.agd)",
            FileDialogKind::ExportPng => "Exporter l'image (.png)",
        };

        let response =
            egui::Modal::new(egui::Id::NULL.with("logiciel_dessin_file_dialog")).show(ctx, |ui| {
                ui.set_width(620.0);
                ui.heading(title);
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    if ui.button("..").clicked() {
                        navigate = self.current_dir.parent().map(|p| p.to_path_buf());
                    }
                    ui.label(format!(" {}", self.current_dir.display()));
                });

                ui.add_space(6.0);
                ui.separator();

                let mut entries: Vec<(bool, String)> = Vec::with_capacity(256);
                if let Ok(read_dir) = std::fs::read_dir(&self.current_dir) {
                    for entry in read_dir.flatten().take(400) {
                        if let Ok(file_type) = entry.file_type() {
                            if file_type.is_dir() {
                                entries
                                    .push((true, entry.file_name().to_string_lossy().into_owned()));
                            } else if file_type.is_file()
                                && entry.path().extension().and_then(|e| e.to_str())
                                    == Some(self.extension())
                            {
                                entries.push((
                                    false,
                                    entry.file_name().to_string_lossy().into_owned(),
                                ));
                            }
                        }
                    }
                }
                entries.sort_by(|a, b| a.0.cmp(&b.0).reverse().then_with(|| a.1.cmp(&b.1)));

                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for (is_dir, name) in entries {
                            let icon = if is_dir { "[+] " } else { "    " };
                            let label = format!("{}{}", icon, name);
                            if ui.selectable_label(false, label).clicked() {
                                if is_dir {
                                    navigate = Some(self.current_dir.join(&name));
                                } else {
                                    self.name_input = name;
                                    self.error = None;
                                    self.overwrite_confirmed = false;
                                }
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Fichier :");
                    let resp = ui.text_edit_singleline(&mut self.name_input);
                    if resp.changed() {
                        self.error = None;
                        self.overwrite_confirmed = false;
                    }
                });

                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 130, 130), err);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let validate_label = match self.kind {
                        FileDialogKind::OpenAgd => "Ouvrir",
                        FileDialogKind::SaveAgd => "Enregistrer",
                        FileDialogKind::ExportPng => "Exporter",
                    };
                    if ui.button(validate_label).clicked() {
                        match self.resolved_path() {
                            Ok(path) => {
                                let needs_confirm = path.exists()
                                    && matches!(
                                        self.kind,
                                        FileDialogKind::SaveAgd | FileDialogKind::ExportPng
                                    );
                                if needs_confirm && !self.overwrite_confirmed {
                                    self.error = Some(format!(
                                        "Le fichier {} existe. Cliquez à nouveau pour l'écraser.",
                                        path.file_name().unwrap_or_default().to_string_lossy()
                                    ));
                                    self.overwrite_confirmed = true;
                                } else {
                                    action = match self.kind {
                                        FileDialogKind::OpenAgd => FileDialogAction::Open(path),
                                        FileDialogKind::SaveAgd => FileDialogAction::Save(path),
                                        FileDialogKind::ExportPng => FileDialogAction::Export(path),
                                    };
                                    close = true;
                                }
                            }
                            Err(err) => self.error = Some(err),
                        }
                    }
                    if ui.button("Annuler").clicked() {
                        action = FileDialogAction::Cancel;
                        close = true;
                    }
                });
            });

        if response.should_close() {
            action = FileDialogAction::Cancel;
            close = true;
        }
        if let Some(path) = navigate
            && path.is_dir()
        {
            self.current_dir = path;
            self.error = None;
        }
        if close {
            self.open = false;
        }
        action
    }
}
