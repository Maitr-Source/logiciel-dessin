//! Modèle de disposition des panneaux ancrables (gauche, droite, bas, flottant)
//! et persistance en texte simple, sans dépendance externe.
//!
//! Ce module ne fait aucune intégration egui : il décrit l'état de la
//! disposition, calcule les rectangles des zones et sérialise le tout.
//! L'application reste libre d'afficher les panneaux comme elle le souhaite.

use egui::{Pos2, Rect, Vec2};
use std::path::{Path, PathBuf};

/// Largeur minimale d'une zone latérale.
pub const MIN_SIDE_WIDTH: f32 = 160.0;
/// Largeur maximale d'une zone latérale.
pub const MAX_SIDE_WIDTH: f32 = 520.0;
/// Hauteur minimale d'une zone basse.
pub const MIN_BOTTOM_HEIGHT: f32 = 100.0;
/// Hauteur maximale d'une zone basse.
pub const MAX_BOTTOM_HEIGHT: f32 = 520.0;
/// Position par défaut d'une fenêtre flottante nouvellement créée.
pub const DEFAULT_FLOATING_POS: [f32; 2] = [340.0, 160.0];
/// Taille par défaut d'une fenêtre flottante nouvellement créée.
pub const DEFAULT_FLOATING_SIZE: [f32; 2] = [380.0, 300.0];
/// Épaisseur minimale d'une bande d'accroche lors d'un dépôt.
const DROP_EDGE: f32 = 72.0;

/// Zone d'ancrage d'un panneau.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DockZone {
    Left,
    Right,
    Bottom,
    Floating,
}

impl DockZone {
    pub const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Bottom, Self::Floating];

    /// Nom canonique utilisé par la persistance.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Bottom => "Bottom",
            Self::Floating => "Floating",
        }
    }

    /// Analyse insensible à la casse. Les alias français sont acceptés.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "left" | "gauche" => Some(Self::Left),
            "right" | "droite" => Some(Self::Right),
            "bottom" | "bas" => Some(Self::Bottom),
            "floating" | "flottant" | "float" => Some(Self::Floating),
            _ => None,
        }
    }
}

/// Panneau de contenu pouvant être déplacé entre les zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    Color,
    Settings,
    Layers,
    Brush,
}

impl PanelId {
    pub const ALL: [Self; 4] = [Self::Color, Self::Settings, Self::Layers, Self::Brush];

    /// Titre français affiché dans l'interface.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Color => "Couleur",
            Self::Settings => "Réglages",
            Self::Layers => "Calques",
            Self::Brush => "Pinceau",
        }
    }

    /// Nom canonique utilisé par la persistance.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Settings => "Settings",
            Self::Layers => "Layers",
            Self::Brush => "Brush",
        }
    }

    /// Analyse insensible à la casse. Les titres français sont acceptés.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "color" | "couleur" => Some(Self::Color),
            "settings" | "reglages" | "réglages" => Some(Self::Settings),
            "layers" | "calques" => Some(Self::Layers),
            "brush" | "pinceau" => Some(Self::Brush),
            _ => None,
        }
    }
}

/// État d'un panneau dans la disposition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelWindow {
    pub id: PanelId,
    pub zone: DockZone,
    /// Position dans sa zone (0 = premier).
    pub order: usize,
    pub open: bool,
    /// Position écran demandée lorsque le panneau est flottant.
    pub floating_pos: Option<[f32; 2]>,
    /// Taille demandée lorsque le panneau est flottant.
    pub floating_size: Option<[f32; 2]>,
}

/// Disposition complète des panneaux.
#[derive(Debug, Clone, PartialEq)]
pub struct DockLayout {
    pub panels: Vec<PanelWindow>,
    pub left_width: f32,
    pub right_width: f32,
    /// Hauteur de la zone basse ; 0 signifie zone fermée.
    pub bottom_height: f32,
}

fn new_panel(id: PanelId, zone: DockZone, order: usize) -> PanelWindow {
    let (floating_pos, floating_size) = if id == PanelId::Brush {
        (Some(DEFAULT_FLOATING_POS), Some(DEFAULT_FLOATING_SIZE))
    } else {
        (None, None)
    };
    PanelWindow {
        id,
        zone,
        order,
        open: true,
        floating_pos,
        floating_size,
    }
}

impl Default for DockLayout {
    fn default() -> Self {
        Self {
            panels: vec![
                new_panel(PanelId::Color, DockZone::Left, 0),
                new_panel(PanelId::Settings, DockZone::Left, 1),
                new_panel(PanelId::Layers, DockZone::Right, 0),
                new_panel(PanelId::Brush, DockZone::Floating, 0),
            ],
            left_width: 240.0,
            right_width: 240.0,
            bottom_height: 0.0,
        }
    }
}

impl DockLayout {
    /// Accès au premier panneau portant cet identifiant.
    pub fn panel(&self, id: PanelId) -> Option<&PanelWindow> {
        self.panels.iter().find(|panel| panel.id == id)
    }

    pub fn panel_mut(&mut self, id: PanelId) -> Option<&mut PanelWindow> {
        self.panels.iter_mut().find(|panel| panel.id == id)
    }

    /// Rectangles des zones gauche, droite et basse, dans cet ordre.
    ///
    /// La zone basse occupe l'espace compris entre les zones latérales. Les
    /// largeurs et la hauteur sont réduites si nécessaire pour laisser au
    /// moins `min_center` au canevas.
    pub fn zone_rects(
        &self,
        screen: Rect,
        nav_height: f32,
        tool_dock_width: f32,
        min_center: Vec2,
    ) -> [Rect; 3] {
        let content = content_rect(screen, nav_height, tool_dock_width);
        let min_width = sanitize(min_center.x);
        let min_height = sanitize(min_center.y);

        let available_width = (content.width() - min_width).max(0.0);
        let left_width = sanitize(self.left_width).min(available_width);
        let right_width = sanitize(self.right_width).min((available_width - left_width).max(0.0));

        let available_height = (content.height() - min_height).max(0.0);
        let bottom_height = sanitize(self.bottom_height).min(available_height);

        let left = Rect::from_min_max(
            content.min,
            Pos2::new(content.left() + left_width, content.bottom()),
        );
        let right = Rect::from_min_max(
            Pos2::new(content.right() - right_width, content.top()),
            content.max,
        );
        let bottom = Rect::from_min_max(
            Pos2::new(
                content.left() + left_width,
                content.bottom() - bottom_height,
            ),
            Pos2::new(content.right() - right_width, content.bottom()),
        );

        [left, right, bottom]
    }

    /// Identifiants des panneaux d'une zone, triés par ordre d'affichage.
    ///
    /// Les panneaux fermés restent listés : `open` ne concerne que l'affichage.
    pub fn panels_in_zone(&self, zone: DockZone) -> Vec<PanelId> {
        self.zone_ids(zone, None)
    }

    /// Déplace un panneau vers une zone, à l'index demandé (ou en fin de zone).
    ///
    /// `target_index` est un index dans la liste de la zone cible **sans** le
    /// panneau déplacé. Les ordres de toutes les zones sont réindexés.
    pub fn set_zone(&mut self, id: PanelId, zone: DockZone, target_index: Option<usize>) {
        self.ensure_panel(id);

        let mut ordered = self.zone_ids(zone, Some(id));
        let index = target_index.unwrap_or(ordered.len()).min(ordered.len());
        ordered.insert(index, id);

        for (order, panel_id) in ordered.into_iter().enumerate() {
            if let Some(panel) = self.panel_mut(panel_id) {
                panel.zone = zone;
                panel.order = order;
            }
        }
        self.reindex_zones();
    }

    /// Déplacement avec gestion de l'index d'insertion issu d'un glisser-déposer.
    ///
    /// Pour une même zone, `target_index` est interprété comme un index de
    /// séparation dans la liste **actuelle** (panneau déplacé compris). Si la
    /// cible est la position courante du panneau, aucun déplacement n'a lieu ;
    /// si elle est après lui, l'index est décalé d'un cran pour compenser son
    /// retrait. Pour une autre zone, l'index est celui de `set_zone`.
    pub fn move_or_swap(
        &mut self,
        dragged: PanelId,
        target_zone: DockZone,
        target_index: Option<usize>,
    ) {
        self.ensure_panel(dragged);
        let current_zone = self.panel(dragged).map(|panel| panel.zone);

        let adjusted = match target_index {
            Some(target) if current_zone == Some(target_zone) => {
                let current_index = self
                    .panels_in_zone(target_zone)
                    .iter()
                    .position(|panel| *panel == dragged);
                match current_index {
                    Some(current) if target == current => return,
                    Some(current) if target > current => Some(target - 1),
                    _ => Some(target),
                }
            }
            other => other,
        };

        self.set_zone(dragged, target_zone, adjusted);
    }

    /// Zone visée par un point de dépôt.
    ///
    /// Les bandes d'accroche gauche, droite et basse ont au moins
    /// [`DROP_EDGE`] pixels d'épaisseur, même si la zone est actuellement
    /// vide. Les coins appartiennent aux zones latérales ; tout le reste de
    /// l'écran (centre, barre de navigation, dock d'outils) renvoie
    /// [`DockZone::Floating`].
    pub fn drop_zone(
        &self,
        pos: Pos2,
        screen: Rect,
        nav_height: f32,
        tool_dock_width: f32,
    ) -> DockZone {
        let content = content_rect(screen, nav_height, tool_dock_width);
        if !content.contains(pos) {
            return DockZone::Floating;
        }

        let left_limit =
            (content.left() + sanitize(self.left_width).max(DROP_EDGE)).min(content.right());
        if pos.x <= left_limit {
            return DockZone::Left;
        }

        let right_limit =
            (content.right() - sanitize(self.right_width).max(DROP_EDGE)).max(content.left());
        if pos.x >= right_limit {
            return DockZone::Right;
        }

        let bottom_limit =
            (content.bottom() - sanitize(self.bottom_height).max(DROP_EDGE)).max(content.top());
        if pos.y >= bottom_limit {
            return DockZone::Bottom;
        }

        DockZone::Floating
    }

    /// Redimensionne une zone. Les valeurs hors bornes sont écrêtées.
    /// `Floating` est ignoré.
    pub fn resize_zone(&mut self, zone: DockZone, size: f32) {
        if !size.is_finite() {
            return;
        }
        match zone {
            DockZone::Left => {
                self.left_width = size.clamp(MIN_SIDE_WIDTH, MAX_SIDE_WIDTH);
            }
            DockZone::Right => {
                self.right_width = size.clamp(MIN_SIDE_WIDTH, MAX_SIDE_WIDTH);
            }
            DockZone::Bottom => {
                self.bottom_height = size.clamp(MIN_BOTTOM_HEIGHT, MAX_BOTTOM_HEIGHT);
            }
            DockZone::Floating => {}
        }
    }

    /// Rectangle d'une fenêtre flottante, borné à l'intérieur de l'écran.
    ///
    /// Renvoie `None` si le panneau est inconnu ou n'est pas en mode flottant.
    pub fn floating_rect(&self, id: PanelId, screen: Rect) -> Option<Rect> {
        let panel = self.panel(id)?;
        if panel.zone != DockZone::Floating {
            return None;
        }

        let requested_size = panel
            .floating_size
            .map(|size| Vec2::new(size[0], size[1]))
            .unwrap_or(Vec2::new(
                DEFAULT_FLOATING_SIZE[0],
                DEFAULT_FLOATING_SIZE[1],
            ));
        let width =
            sanitize_size(requested_size.x, DEFAULT_FLOATING_SIZE[0]).min(screen.width().max(0.0));
        let height =
            sanitize_size(requested_size.y, DEFAULT_FLOATING_SIZE[1]).min(screen.height().max(0.0));

        let requested_pos = panel
            .floating_pos
            .map(|pos| Pos2::new(pos[0], pos[1]))
            .unwrap_or(Pos2::new(
                screen.left() + DEFAULT_FLOATING_POS[0],
                screen.top() + DEFAULT_FLOATING_POS[1],
            ));
        let x = sanitize_position(requested_pos.x, screen.left());
        let y = sanitize_position(requested_pos.y, screen.top());
        let max_x = (screen.right() - width).max(screen.left());
        let max_y = (screen.bottom() - height).max(screen.top());

        Some(Rect::from_min_size(
            Pos2::new(x.clamp(screen.left(), max_x), y.clamp(screen.top(), max_y)),
            Vec2::new(width, height),
        ))
    }

    /// Chemin de persistance par défaut.
    ///
    /// `%APPDATA%/logiciel-dessin/layout.txt` sous Windows, sinon
    /// `$HOME/.config/logiciel-dessin/layout.txt`, puis `layout.txt` dans le
    /// répertoire courant.
    pub fn default_persistence_path() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            return PathBuf::from(appdata)
                .join("logiciel-dessin")
                .join("layout.txt");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|value| !value.is_empty()) {
            return PathBuf::from(home)
                .join(".config")
                .join("logiciel-dessin")
                .join("layout.txt");
        }
        if let Some(userprofile) = std::env::var_os("USERPROFILE").filter(|value| !value.is_empty())
        {
            return PathBuf::from(userprofile)
                .join(".config")
                .join("logiciel-dessin")
                .join("layout.txt");
        }
        PathBuf::from("layout.txt")
    }

    /// Charge la disposition par défaut, ou celle du fichier utilisateur.
    pub fn load() -> Self {
        Self::load_from_path(&Self::default_persistence_path())
    }

    /// Sauvegarde la disposition à l'emplacement par défaut.
    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::default_persistence_path())
    }

    /// Charge une disposition depuis un fichier.
    ///
    /// Un fichier absent, illisible ou corrompu renvoie la disposition par
    /// défaut ; les lignes invalides sont ignorées individuellement.
    pub fn load_from_path(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    /// Sauvegarde atomique : fichier temporaire puis renommage (avec copie de
    /// secours si la cible existe déjà, notamment sous Windows).
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        write_atomic(path, &self.serialize())
    }

    fn ensure_panel(&mut self, id: PanelId) {
        if self.panel(id).is_none() {
            let order = self.panels.len();
            self.panels.push(new_panel(id, DockZone::Floating, order));
        }
    }

    fn zone_ids(&self, zone: DockZone, exclude: Option<PanelId>) -> Vec<PanelId> {
        let mut entries: Vec<(usize, usize, PanelId)> = self
            .panels
            .iter()
            .enumerate()
            .filter(|(_, panel)| panel.zone == zone && Some(panel.id) != exclude)
            .map(|(index, panel)| (panel.order, index, panel.id))
            .collect();
        entries.sort_by_key(|&(order, index, _)| (order, index));
        entries
            .into_iter()
            .map(|(_, _, panel_id)| panel_id)
            .collect()
    }

    fn reindex_zones(&mut self) {
        for zone in DockZone::ALL {
            for (order, panel_id) in self.zone_ids(zone, None).into_iter().enumerate() {
                if let Some(panel) = self.panel_mut(panel_id) {
                    panel.order = order;
                }
            }
        }
    }

    fn parse(text: &str) -> Self {
        let mut layout = Self::default();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let value = value.trim();

            match key {
                "left_width" => {
                    if let Some(width) = parse_clamped(value, MIN_SIDE_WIDTH, MAX_SIDE_WIDTH) {
                        layout.left_width = width;
                    }
                    continue;
                }
                "right_width" => {
                    if let Some(width) = parse_clamped(value, MIN_SIDE_WIDTH, MAX_SIDE_WIDTH) {
                        layout.right_width = width;
                    }
                    continue;
                }
                "bottom_height" => {
                    if let Some(height) = parse_number(value) {
                        layout.bottom_height = if height <= 0.0 {
                            0.0
                        } else {
                            height.clamp(MIN_BOTTOM_HEIGHT, MAX_BOTTOM_HEIGHT)
                        };
                    }
                    continue;
                }
                _ => {}
            }

            let Some(rest) = key.strip_prefix("panel.") else {
                continue;
            };
            let mut parts = rest.split('.');
            let Some(panel_id) = parts.next().and_then(PanelId::parse) else {
                continue;
            };
            let Some(field) = parts.next() else {
                continue;
            };
            if parts.next().is_some() {
                continue;
            }
            let Some(panel) = layout.panel_mut(panel_id) else {
                continue;
            };

            match field {
                "zone" => {
                    if let Some(zone) = DockZone::parse(value) {
                        panel.zone = zone;
                    }
                }
                "order" => {
                    if let Ok(order) = value.parse::<usize>() {
                        panel.order = order;
                    }
                }
                "open" => {
                    if let Some(open) = parse_bool(value) {
                        panel.open = open;
                    }
                }
                "floating_pos" => {
                    if value.eq_ignore_ascii_case("none") {
                        panel.floating_pos = None;
                    } else if let Some(pos) = parse_pair(value) {
                        panel.floating_pos = Some(pos);
                    }
                }
                "floating_size" => {
                    if value.eq_ignore_ascii_case("none") {
                        panel.floating_size = None;
                    } else if let Some(size) = parse_pair(value) {
                        panel.floating_size = Some(size);
                    }
                }
                _ => {}
            }
        }

        layout.reindex_zones();
        layout
    }

    fn serialize(&self) -> String {
        let mut out = String::from("# disposition logiciel-dessin\nversion=2\n");
        out.push_str(&format!("left_width={}\n", self.left_width));
        out.push_str(&format!("right_width={}\n", self.right_width));
        out.push_str(&format!("bottom_height={}\n", self.bottom_height));

        for id in PanelId::ALL {
            let Some(panel) = self.panel(id) else {
                continue;
            };
            let prefix = format!("panel.{}", id.as_str());
            out.push_str(&format!("{prefix}.zone={}\n", panel.zone.as_str()));
            out.push_str(&format!("{prefix}.order={}\n", panel.order));
            out.push_str(&format!(
                "{prefix}.open={}\n",
                if panel.open { 1 } else { 0 }
            ));
            out.push_str(&format!(
                "{prefix}.floating_pos={}\n",
                format_optional_pair(panel.floating_pos)
            ));
            out.push_str(&format!(
                "{prefix}.floating_size={}\n",
                format_optional_pair(panel.floating_size)
            ));
        }

        out
    }
}

fn content_rect(screen: Rect, nav_height: f32, tool_dock_width: f32) -> Rect {
    let left = (screen.left() + sanitize(tool_dock_width)).min(screen.right());
    let top = (screen.top() + sanitize(nav_height)).min(screen.bottom());
    Rect::from_min_max(Pos2::new(left, top), screen.max)
}

fn sanitize(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

fn sanitize_size(value: f32, fallback: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        sanitize(fallback)
    }
}

fn sanitize_position(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn parse_number(text: &str) -> Option<f32> {
    let value = text.trim().parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

fn parse_clamped(text: &str, min: f32, max: f32) -> Option<f32> {
    parse_number(text).map(|value| value.clamp(min, max))
}

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "oui" => Some(true),
        "0" | "false" | "no" | "non" => Some(false),
        _ => None,
    }
}

fn parse_pair(text: &str) -> Option<[f32; 2]> {
    let (first, second) = text.trim().split_once(',')?;
    let x = parse_number(first)?;
    let y = parse_number(second)?;
    Some([x, y])
}

fn format_optional_pair(pair: Option<[f32; 2]>) -> String {
    match pair {
        Some([x, y]) => format!("{x},{y}"),
        None => "none".to_string(),
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| {
        format!(
            "Impossible de créer le répertoire de disposition {:?} : {}",
            parent, e
        )
    })?;

    let name = path
        .file_name()
        .ok_or_else(|| "Chemin de disposition invalide".to_string())?
        .to_string_lossy();
    let unique = format!(
        "{}.{}",
        std::process::id(),
        NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed)
    );
    let temp = parent.join(format!(".{name}.{unique}.tmp"));
    let backup = parent.join(format!(".{name}.{unique}.bak"));

    std::fs::write(&temp, content)
        .map_err(|e| format!("Impossible d'écrire la disposition : {}", e))?;

    if path.exists() {
        let _ = std::fs::remove_file(&backup);
        if let Err(error) = std::fs::rename(path, &backup) {
            let _ = std::fs::remove_file(&temp);
            return Err(format!(
                "Impossible de sauvegarder la disposition existante : {}",
                error
            ));
        }
    }

    if let Err(error) = std::fs::rename(&temp, path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, path);
        }
        let _ = std::fs::remove_file(&temp);
        return Err(format!(
            "Impossible de remplacer le fichier de disposition : {}",
            error
        ));
    }

    let _ = std::fs::remove_file(&backup);
    Ok(())
}
