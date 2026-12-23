//! Navigateur de fichiers intégré à egui, sans dépendance supplémentaire.
//!
//! Il fournit les opérations Ouvrir / Enregistrer / Exporter avec un filtre
//! d'extension et une confirmation d'écrasement.

use crate::ui::theme;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke, StrokeKind};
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

fn modal_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::SURFACE)
        .stroke(Stroke::new(1.0, theme::white_alpha(26)))
        .corner_radius(CornerRadius::same(theme::RADIUS_CARD))
        .shadow(theme::soft_shadow())
        .inner_margin(Margin::same(20))
}

fn error_banner(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(255, 69, 58, 28))
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(255, 69, 58, 96),
        ))
        .corner_radius(CornerRadius::same(theme::RADIUS_SMALL))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).size(12.0).color(theme::RED));
        });
}

fn paint_folder_icon(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let tab = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * 0.45, 3.0));
    painter.rect_filled(tab, CornerRadius::same(1), color);
    let body = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 2.0), rect.max);
    painter.rect_filled(body, CornerRadius::same(2), color);
}

fn paint_file_icon(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    painter.rect_stroke(
        rect,
        CornerRadius::same(2),
        Stroke::new(1.2, color),
        StrokeKind::Inside,
    );
    let line_y1 = rect.top() + rect.height() * 0.42;
    let line_y2 = rect.top() + rect.height() * 0.68;
    painter.line_segment(
        [
            egui::pos2(rect.left() + 3.0, line_y1),
            egui::pos2(rect.right() - 3.0, line_y1),
        ],
        Stroke::new(1.0, color),
    );
    painter.line_segment(
        [
            egui::pos2(rect.left() + 3.0, line_y2),
            egui::pos2(rect.right() - 3.0, line_y2),
        ],
        Stroke::new(1.0, color),
    );
}

/// Ligne de liste arrondie (dossier ou fichier) avec survol et sélection.
fn browser_row(ui: &mut egui::Ui, name: &str, is_dir: bool, selected: bool) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::click());
    let hovered = response.hovered();
    let rounding = CornerRadius::same(theme::RADIUS_SMALL);
    let fill = if selected {
        theme::accent_alpha(84)
    } else if hovered {
        theme::white_alpha(16)
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, rounding, fill);
    }
    if selected {
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(1.0, theme::accent_alpha(130)),
            StrokeKind::Inside,
        );
    }
    let icon_tint = if is_dir {
        if hovered || selected {
            theme::ACCENT_HOVER
        } else {
            theme::ACCENT
        }
    } else if hovered || selected {
        theme::TEXT_PRIMARY
    } else {
        theme::TEXT_SECONDARY
    };
    if is_dir {
        let folder_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 10.0, rect.center().y - 6.0),
            egui::vec2(15.0, 12.0),
        );
        paint_folder_icon(painter, folder_rect, icon_tint);
    } else {
        let file_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 11.0, rect.center().y - 7.0),
            egui::vec2(12.0, 14.0),
        );
        paint_file_icon(painter, file_rect, icon_tint);
    }
    let text_left = rect.left() + 32.0;
    let color = if selected {
        Color32::WHITE
    } else {
        theme::TEXT_PRIMARY
    };
    let right_pad = if is_dir { 66.0 } else { 10.0 };
    let available_chars = (((rect.right() - right_pad - text_left) / 6.9).floor() as usize).max(4);
    let label = theme::ellipsize(name, available_chars);
    let clipped = painter.with_clip_rect(rect);
    let galley = clipped.layout_no_wrap(label, egui::FontId::proportional(12.5), color);
    clipped.galley(
        egui::pos2(text_left, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
    if is_dir {
        painter.text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "Dossier",
            egui::FontId::proportional(10.5),
            theme::TEXT_TERTIARY,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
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
        let subtitle = match self.kind {
            FileDialogKind::OpenAgd => "Choisissez un projet .agd à ouvrir.",
            FileDialogKind::SaveAgd => "Choisissez le dossier et le nom du projet à enregistrer.",
            FileDialogKind::ExportPng => "Choisissez le dossier et le nom de l'image à exporter.",
        };

        let response = egui::Modal::new(egui::Id::NULL.with("logiciel_dessin_file_dialog"))
            .frame(modal_frame())
            .backdrop_color(Color32::from_black_alpha(130))
            .show(ctx, |ui| {
                ui.set_width(620.0);
                ui.label(
                    RichText::new(title)
                        .size(17.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new(subtitle)
                        .size(12.0)
                        .color(theme::TEXT_SECONDARY),
                );
                ui.add_space(10.0);

                theme::section_label(ui, "EMPLACEMENT");
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if theme::pill_button(ui, "..", false, true).clicked() {
                        navigate = self.current_dir.parent().map(|p| p.to_path_buf());
                    }
                    egui::Frame::new()
                        .fill(theme::FIELD_BG)
                        .stroke(Stroke::new(1.0, theme::white_alpha(16)))
                        .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(self.current_dir.display().to_string())
                                        .size(12.0)
                                        .color(theme::TEXT_SECONDARY),
                                )
                                .truncate(),
                            );
                        });
                });

                ui.add_space(10.0);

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

                theme::section_label(
                    ui,
                    &format!("DOSSIERS ET FICHIERS .{}", self.extension().to_uppercase()),
                );
                ui.add_space(2.0);
                egui::Frame::new()
                    .fill(theme::white_alpha(8))
                    .stroke(Stroke::new(1.0, theme::white_alpha(16)))
                    .corner_radius(CornerRadius::same(theme::RADIUS_CONTROL))
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .max_height(240.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if entries.is_empty() {
                                    ui.add_space(8.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new(
                                                "Aucun élément compatible dans ce dossier.",
                                            )
                                            .italics()
                                            .size(12.0)
                                            .color(theme::TEXT_TERTIARY),
                                        );
                                    });
                                    ui.add_space(8.0);
                                }
                                for (is_dir, name) in entries {
                                    let selected =
                                        !is_dir && self.with_extension(&self.name_input) == name;
                                    if browser_row(ui, &name, is_dir, selected).clicked() {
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
                    });

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("Fichier :")
                            .size(12.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    let field_width = (ui.available_width() - 4.0).max(160.0);
                    let resp = ui.add_sized(
                        [field_width, 28.0],
                        egui::TextEdit::singleline(&mut self.name_input)
                            .hint_text("Nom du fichier")
                            .margin(Margin::symmetric(8, 4)),
                    );
                    if resp.changed() {
                        self.error = None;
                        self.overwrite_confirmed = false;
                    }
                });

                if let Some(err) = &self.error {
                    ui.add_space(8.0);
                    error_banner(ui, err);
                }

                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let validate_label = match self.kind {
                        FileDialogKind::OpenAgd => "Ouvrir",
                        FileDialogKind::SaveAgd => "Enregistrer",
                        FileDialogKind::ExportPng => "Exporter",
                    };
                    if theme::pill_button(ui, validate_label, true, true).clicked() {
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
                    if theme::pill_button(ui, "Annuler", false, true).clicked() {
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
