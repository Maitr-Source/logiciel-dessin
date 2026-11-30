//! Table de raccourcis personnalisable, sérialisée en texte simple sans
//! dépendance externe. Les raccourcis fenêtre Alt/Tab restent définis dans
//! `main.rs` et ne sont pas représentés ici.

use egui::Modifiers;
use std::path::{Path, PathBuf};

/// Actions assignables depuis la table de raccourcis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShortcutAction {
    NewProject,
    OpenProject,
    Save,
    SaveAs,
    ExportPng,
    Undo,
    Redo,
    SelectAll,
    Deselect,
    InvertSelection,
    ToggleRulers,
    ToggleGrid,
    ResetView,
    Zoom100,
    Brush,
    Eraser,
    BucketFill,
    Pan,
    Pipette,
    RectSelection,
    LassoSelection,
    Transform,
    Line,
    Rectangle,
    Ellipse,
    DeleteSelection,
    CopySelection,
    CutSelection,
    PasteSelection,
    Cancel,
    CommitTransform,
    BrushSizeDown,
    BrushSizeUp,
    ToggleHud,
    CycleSymmetry,
    OpenShortcuts,
}

impl ShortcutAction {
    pub const ALL: [Self; 36] = [
        Self::NewProject,
        Self::OpenProject,
        Self::Save,
        Self::SaveAs,
        Self::ExportPng,
        Self::Undo,
        Self::Redo,
        Self::SelectAll,
        Self::Deselect,
        Self::InvertSelection,
        Self::ToggleRulers,
        Self::ToggleGrid,
        Self::ResetView,
        Self::Zoom100,
        Self::Brush,
        Self::Eraser,
        Self::BucketFill,
        Self::Pan,
        Self::Pipette,
        Self::RectSelection,
        Self::LassoSelection,
        Self::Transform,
        Self::Line,
        Self::Rectangle,
        Self::Ellipse,
        Self::DeleteSelection,
        Self::CopySelection,
        Self::CutSelection,
        Self::PasteSelection,
        Self::Cancel,
        Self::CommitTransform,
        Self::BrushSizeDown,
        Self::BrushSizeUp,
        Self::ToggleHud,
        Self::CycleSymmetry,
        Self::OpenShortcuts,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::NewProject => "NewProject",
            Self::OpenProject => "OpenProject",
            Self::Save => "Save",
            Self::SaveAs => "SaveAs",
            Self::ExportPng => "ExportPng",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::SelectAll => "SelectAll",
            Self::Deselect => "Deselect",
            Self::InvertSelection => "InvertSelection",
            Self::ToggleRulers => "ToggleRulers",
            Self::ToggleGrid => "ToggleGrid",
            Self::ResetView => "ResetView",
            Self::Zoom100 => "Zoom100",
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::BucketFill => "BucketFill",
            Self::Pan => "Pan",
            Self::Pipette => "Pipette",
            Self::RectSelection => "RectSelection",
            Self::LassoSelection => "LassoSelection",
            Self::Transform => "Transform",
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::DeleteSelection => "DeleteSelection",
            Self::CopySelection => "CopySelection",
            Self::CutSelection => "CutSelection",
            Self::PasteSelection => "PasteSelection",
            Self::Cancel => "Cancel",
            Self::CommitTransform => "CommitTransform",
            Self::BrushSizeDown => "BrushSizeDown",
            Self::BrushSizeUp => "BrushSizeUp",
            Self::ToggleHud => "ToggleHud",
            Self::CycleSymmetry => "CycleSymmetry",
            Self::OpenShortcuts => "OpenShortcuts",
        }
    }

    /// Libellé français affiché dans la modale de réassignation.
    pub fn label(self) -> &'static str {
        match self {
            Self::NewProject => "Nouveau projet",
            Self::OpenProject => "Ouvrir un projet",
            Self::Save => "Enregistrer",
            Self::SaveAs => "Enregistrer sous",
            Self::ExportPng => "Exporter en PNG",
            Self::Undo => "Annuler",
            Self::Redo => "Rétablir",
            Self::SelectAll => "Tout sélectionner",
            Self::Deselect => "Tout désélectionner",
            Self::InvertSelection => "Inverser la sélection",
            Self::ToggleRulers => "Afficher les règles",
            Self::ToggleGrid => "Grille de pixels",
            Self::ResetView => "Recentrer la vue",
            Self::Zoom100 => "Zoom 100 %",
            Self::Brush => "Pinceau",
            Self::Eraser => "Gomme",
            Self::BucketFill => "Pot de peinture",
            Self::Pan => "Déplacement",
            Self::Pipette => "Pipette",
            Self::RectSelection => "Sélection rectangle",
            Self::LassoSelection => "Sélection lasso",
            Self::Transform => "Transformation",
            Self::Line => "Outil ligne",
            Self::Rectangle => "Outil rectangle",
            Self::Ellipse => "Outil ellipse",
            Self::DeleteSelection => "Supprimer la sélection",
            Self::CopySelection => "Copier la sélection",
            Self::CutSelection => "Couper la sélection",
            Self::PasteSelection => "Coller",
            Self::Cancel => "Annuler l'action",
            Self::CommitTransform => "Valider la transformation",
            Self::BrushSizeDown => "Réduire le pinceau",
            Self::BrushSizeUp => "Agrandir le pinceau",
            Self::ToggleHud => "Afficher le HUD",
            Self::CycleSymmetry => "Changer de symétrie",
            Self::OpenShortcuts => "Raccourcis...",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|a| a.name() == name)
    }
}

/// Nom de touche indépendant de egui, sérialisable en texte.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ShortcutKey(String);

macro_rules! key_names {
    ($value:expr, $($name:literal => $variant:ident),+ $(,)?) => {
        match $value {
            $($name => Some(egui::Key::$variant),)+
            _ => None,
        }
    };
}

impl ShortcutKey {
    pub fn from_egui(key: egui::Key) -> Self {
        Self(format!("{key:?}"))
    }

    pub fn from_name(name: &str) -> Self {
        Self(name.to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn to_egui(&self) -> Option<egui::Key> {
        key_names! {
            self.0.as_str(),
            "ArrowDown" => ArrowDown, "ArrowLeft" => ArrowLeft, "ArrowRight" => ArrowRight,
            "ArrowUp" => ArrowUp, "Escape" => Escape, "Tab" => Tab, "Backspace" => Backspace,
            "Enter" => Enter, "Space" => Space, "Insert" => Insert, "Delete" => Delete,
            "Home" => Home, "End" => End, "PageUp" => PageUp, "PageDown" => PageDown,
            "Colon" => Colon, "Comma" => Comma, "Backslash" => Backslash, "Slash" => Slash,
            "Pipe" => Pipe, "Questionmark" => Questionmark, "Exclamationmark" => Exclamationmark,
            "OpenBracket" => OpenBracket, "CloseBracket" => CloseBracket,
            "OpenCurlyBracket" => OpenCurlyBracket, "CloseCurlyBracket" => CloseCurlyBracket,
            "Backtick" => Backtick, "Minus" => Minus, "Period" => Period, "Plus" => Plus,
            "Equals" => Equals, "Semicolon" => Semicolon, "Quote" => Quote,
            "Num0" => Num0, "Num1" => Num1, "Num2" => Num2, "Num3" => Num3, "Num4" => Num4,
            "Num5" => Num5, "Num6" => Num6, "Num7" => Num7, "Num8" => Num8, "Num9" => Num9,
            "A" => A, "B" => B, "C" => C, "D" => D, "E" => E, "F" => F, "G" => G, "H" => H,
            "I" => I, "J" => J, "K" => K, "L" => L, "M" => M, "N" => N, "O" => O, "P" => P,
            "Q" => Q, "R" => R, "S" => S, "T" => T, "U" => U, "V" => V, "W" => W, "X" => X,
            "Y" => Y, "Z" => Z,
            "F1" => F1, "F2" => F2, "F3" => F3, "F4" => F4, "F5" => F5, "F6" => F6,
            "F7" => F7, "F8" => F8, "F9" => F9, "F10" => F10, "F11" => F11, "F12" => F12,
        }
    }
}

/// Combinaison de touche et de modificateurs. Sérialisation : `Ctrl+Shift+Z`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub key: ShortcutKey,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Shortcut {
    pub fn new(key: ShortcutKey, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key,
            ctrl,
            shift,
            alt,
        }
    }

    pub fn plain(name: &str) -> Self {
        Self::new(ShortcutKey::from_name(name), false, false, false)
    }

    pub fn from_egui(key: egui::Key, modifiers: &Modifiers) -> Self {
        Self::new(
            ShortcutKey::from_egui(key),
            modifiers.command || modifiers.ctrl,
            modifiers.shift,
            modifiers.alt,
        )
    }

    /// La touche Tab est réservée au plein écran au niveau fenêtre.
    pub fn is_reserved(&self) -> bool {
        self.key.as_str() == "Tab"
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut shift = false;
        let mut alt = false;
        let mut key = None;
        for token in text.trim().split('+') {
            let token = token.trim();
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "cmd" => ctrl = true,
                "shift" => shift = true,
                "alt" => alt = true,
                "" => return None,
                _ if key.is_none() => key = Some(ShortcutKey::from_name(token)),
                _ => return None,
            }
        }
        let key = key?;
        key.to_egui()?;
        Some(Self::new(key, ctrl, shift, alt))
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        out.push_str(self.key.as_str());
        out
    }

    pub fn label(&self) -> String {
        self.serialize().replace('+', " + ")
    }

    pub fn matches(&self, key: egui::Key, modifiers: &Modifiers) -> bool {
        (self.ctrl == (modifiers.command || modifiers.ctrl))
            && (self.shift == modifiers.shift)
            && (self.alt == modifiers.alt)
            && ShortcutKey::from_egui(key) == self.key
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Binding {
    action: ShortcutAction,
    shortcut: Shortcut,
}

/// Table de raccourcis personnalisable. Les valeurs par défaut reproduisent
/// exactement les raccourcis historiques, hors Alt/Tab au niveau fenêtre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShortcutTable {
    bindings: Vec<Binding>,
}

impl Default for ShortcutTable {
    fn default() -> Self {
        let plain = |name: &str| Shortcut::plain(name);
        let ctrl = |name: &str| Shortcut::new(ShortcutKey::from_name(name), true, false, false);
        let ctrl_shift =
            |name: &str| Shortcut::new(ShortcutKey::from_name(name), true, true, false);

        let bindings = vec![
            Binding {
                action: ShortcutAction::NewProject,
                shortcut: ctrl("N"),
            },
            Binding {
                action: ShortcutAction::OpenProject,
                shortcut: ctrl("O"),
            },
            Binding {
                action: ShortcutAction::Save,
                shortcut: ctrl("S"),
            },
            Binding {
                action: ShortcutAction::ExportPng,
                shortcut: ctrl_shift("S"),
            },
            Binding {
                action: ShortcutAction::Undo,
                shortcut: ctrl("Z"),
            },
            Binding {
                action: ShortcutAction::Redo,
                shortcut: ctrl("Y"),
            },
            Binding {
                action: ShortcutAction::Redo,
                shortcut: ctrl_shift("Z"),
            },
            Binding {
                action: ShortcutAction::SelectAll,
                shortcut: ctrl("A"),
            },
            Binding {
                action: ShortcutAction::CopySelection,
                shortcut: ctrl("C"),
            },
            Binding {
                action: ShortcutAction::CutSelection,
                shortcut: ctrl("X"),
            },
            Binding {
                action: ShortcutAction::PasteSelection,
                shortcut: ctrl("V"),
            },
            Binding {
                action: ShortcutAction::Deselect,
                shortcut: ctrl("D"),
            },
            Binding {
                action: ShortcutAction::InvertSelection,
                shortcut: ctrl("I"),
            },
            Binding {
                action: ShortcutAction::ToggleRulers,
                shortcut: ctrl("R"),
            },
            Binding {
                action: ShortcutAction::ToggleGrid,
                shortcut: ctrl("G"),
            },
            Binding {
                action: ShortcutAction::ResetView,
                shortcut: ctrl("Num0"),
            },
            Binding {
                action: ShortcutAction::Zoom100,
                shortcut: ctrl("Num1"),
            },
            Binding {
                action: ShortcutAction::Brush,
                shortcut: plain("B"),
            },
            Binding {
                action: ShortcutAction::Eraser,
                shortcut: plain("E"),
            },
            Binding {
                action: ShortcutAction::BucketFill,
                shortcut: plain("F"),
            },
            Binding {
                action: ShortcutAction::Pan,
                shortcut: plain("H"),
            },
            Binding {
                action: ShortcutAction::Pipette,
                shortcut: plain("I"),
            },
            Binding {
                action: ShortcutAction::RectSelection,
                shortcut: plain("M"),
            },
            Binding {
                action: ShortcutAction::LassoSelection,
                shortcut: plain("L"),
            },
            Binding {
                action: ShortcutAction::Transform,
                shortcut: plain("T"),
            },
            Binding {
                action: ShortcutAction::Line,
                shortcut: plain("U"),
            },
            Binding {
                action: ShortcutAction::Rectangle,
                shortcut: plain("R"),
            },
            Binding {
                action: ShortcutAction::Ellipse,
                shortcut: plain("O"),
            },
            Binding {
                action: ShortcutAction::DeleteSelection,
                shortcut: plain("Delete"),
            },
            Binding {
                action: ShortcutAction::Cancel,
                shortcut: plain("Escape"),
            },
            Binding {
                action: ShortcutAction::CommitTransform,
                shortcut: plain("Enter"),
            },
            Binding {
                action: ShortcutAction::BrushSizeDown,
                shortcut: plain("OpenBracket"),
            },
            Binding {
                action: ShortcutAction::BrushSizeUp,
                shortcut: plain("CloseBracket"),
            },
            Binding {
                action: ShortcutAction::ToggleHud,
                shortcut: plain("F3"),
            },
            Binding {
                action: ShortcutAction::CycleSymmetry,
                shortcut: plain("S"),
            },
            Binding {
                action: ShortcutAction::OpenShortcuts,
                shortcut: ctrl("K"),
            },
        ];
        Self { bindings }
    }
}

impl ShortcutTable {
    pub fn bindings(&self) -> impl Iterator<Item = (ShortcutAction, &Shortcut)> {
        self.bindings.iter().map(|b| (b.action, &b.shortcut))
    }

    pub fn shortcut(&self, action: ShortcutAction) -> Option<&Shortcut> {
        self.bindings
            .iter()
            .find(|b| b.action == action)
            .map(|b| &b.shortcut)
    }

    /// Toutes les actions déclenchées par cette touche (Redo a deux alias).
    pub fn pressed_actions(&self, key: egui::Key, modifiers: &Modifiers) -> Vec<ShortcutAction> {
        self.bindings
            .iter()
            .filter(|b| b.shortcut.matches(key, modifiers))
            .map(|b| b.action)
            .collect()
    }

    /// Renvoie l'action déjà associée à `shortcut`, hors action réassignée.
    pub fn conflict_with(
        &self,
        action: ShortcutAction,
        shortcut: &Shortcut,
    ) -> Option<ShortcutAction> {
        self.bindings
            .iter()
            .find(|b| b.action != action && b.shortcut == *shortcut)
            .map(|b| b.action)
    }

    /// Réassigne une action. Tous ses alias existants sont remplacés.
    pub fn set(
        &mut self,
        action: ShortcutAction,
        shortcut: Shortcut,
    ) -> Result<(), ShortcutAction> {
        if let Some(conflict) = self.conflict_with(action, &shortcut) {
            return Err(conflict);
        }
        self.bindings.retain(|b| b.action != action);
        let insert_at = self
            .bindings
            .iter()
            .position(|b| b.action as usize > action as usize)
            .unwrap_or(self.bindings.len());
        self.bindings
            .insert(insert_at, Binding { action, shortcut });
        Ok(())
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn serialize(&self) -> String {
        let mut lines = String::from("# raccourcis logiciel-dessin\n");
        for binding in &self.bindings {
            lines.push_str(&format!(
                "{}={}\n",
                binding.action.name(),
                binding.shortcut.serialize()
            ));
        }
        lines
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let mut bindings = Vec::new();
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .ok_or_else(|| format!("ligne {} : '=' manquant", index + 1))?;
            let action = ShortcutAction::parse(name.trim())
                .ok_or_else(|| format!("ligne {} : action inconnue '{name}'", index + 1))?;
            let shortcut = Shortcut::parse(value.trim())
                .ok_or_else(|| format!("ligne {} : touche invalide '{value}'", index + 1))?;
            bindings.push(Binding { action, shortcut });
        }
        Ok(Self { bindings })
    }

    /// APPDATA sous Windows, HOME ailleurs. Aucune dépendance externe.
    pub fn config_path() -> Option<PathBuf> {
        if let Ok(appdata) = std::env::var("APPDATA")
            && !appdata.is_empty()
        {
            return Some(
                PathBuf::from(appdata)
                    .join("logiciel-dessin")
                    .join("shortcuts.txt"),
            );
        }
        std::env::var("HOME")
            .ok()
            .filter(|home| !home.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".logiciel-dessin")
                    .join("shortcuts.txt")
            })
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    pub(crate) fn load_from_path(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let path =
            Self::config_path().ok_or_else(|| "répertoire utilisateur introuvable".to_string())?;
        self.save_to_path(&path)
    }

    pub(crate) fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("impossible de créer {:?} : {e}", parent))?;
        }
        std::fs::write(path, self.serialize())
            .map_err(|e| format!("impossible d'écrire {:?} : {e}", path))
    }
}
