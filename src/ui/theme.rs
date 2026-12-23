//! Theme visuel "Atelier", inspire de macOS : palette graphite, cartes en
//! verre, controles arrondis et typographie systeme.
//!
//! Toutes les couleurs, rayons et espacements de l'interface passent par ce
//! module. Les caracteres restent limites a l'ASCII et aux accents francais
//! (voir `tests/text_sanity_tests.rs`).

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, Painter, Pos2, Rect, Response, RichText,
    Sense, Shadow, Stroke, StrokeKind, TextStyle, Ui, Vec2,
};
use std::sync::Arc;

// Palette graphite (inspiree du mode sombre de macOS).
pub const WINDOW_BG: Color32 = Color32::from_rgb(19, 20, 24);
pub const TOPBAR_BG: Color32 = Color32::from_rgb(27, 28, 33);
pub const SURFACE: Color32 = Color32::from_rgb(31, 32, 38);
pub const SURFACE_ELEVATED: Color32 = Color32::from_rgb(42, 44, 52);
pub const SURFACE_HOVER: Color32 = Color32::from_rgb(54, 57, 67);
pub const SURFACE_ACTIVE: Color32 = Color32::from_rgb(68, 72, 86);
pub const FIELD_BG: Color32 = Color32::from_rgb(22, 23, 28);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(245, 245, 247);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(166, 168, 176);
pub const TEXT_TERTIARY: Color32 = Color32::from_rgb(112, 115, 126);
pub const ACCENT: Color32 = Color32::from_rgb(10, 132, 255);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(64, 156, 255);
pub const GREEN: Color32 = Color32::from_rgb(48, 209, 88);
pub const ORANGE: Color32 = Color32::from_rgb(255, 159, 10);
pub const RED: Color32 = Color32::from_rgb(255, 69, 58);
pub const PURPLE: Color32 = Color32::from_rgb(191, 90, 242);

/// Rayons standard des cartes, controles et petits elements.
pub const RADIUS_CARD: u8 = 14;
pub const RADIUS_CONTROL: u8 = 9;
pub const RADIUS_SMALL: u8 = 7;

/// Couleur accent avec transparence (non premultipliee convertie par egui).
pub fn accent_alpha(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(10, 132, 255, alpha)
}

/// Blanc translucide pour les lisere et separateurs.
pub fn white_alpha(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, alpha)
}

/// Ombre portee douce commune aux cartes et aux barres flottantes.
pub fn soft_shadow() -> Shadow {
    Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, 120),
    }
}

/// Ombre plus marquee des elements flottants (Dock, popovers).
pub fn floating_shadow() -> Shadow {
    Shadow {
        offset: [0, 12],
        blur: 32,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
    }
}

/// Peint une carte arrondie avec ombre, remplissage et lisere.
pub fn paint_card(painter: &Painter, rect: Rect, radius: u8, fill: Color32) {
    let rounding = CornerRadius::same(radius);
    let offset_rect = rect.shrink(4.0);
    painter.add(soft_shadow().as_shape(offset_rect, rounding));
    painter.rect_filled(rect, rounding, fill);
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0, white_alpha(24)),
        StrokeKind::Inside,
    );
}

/// Carte de zone : fond arrondi derriere les panneaux attaches sur un cote,
/// en haut ou en bas, pour qu'ils reposent sur une carte comme une barre
/// laterale macOS.
pub fn paint_zone_card(painter: &Painter, rect: Rect) {
    let rounding = CornerRadius::same(18);
    painter.add(soft_shadow().as_shape(rect.shrink(2.0), rounding));
    painter.rect_filled(rect, rounding, Color32::from_rgb(21, 22, 27));
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0, white_alpha(20)),
        StrokeKind::Inside,
    );
}

/// Peint une capsule de verre (barre superieure, Dock, HUD).
pub fn paint_glass(painter: &Painter, rect: Rect, radius: u8, fill: Color32) {
    let rounding = CornerRadius::same(radius);
    painter.add(floating_shadow().as_shape(rect.shrink(2.0), rounding));
    painter.rect_filled(rect, rounding, fill);
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0, white_alpha(30)),
        StrokeKind::Inside,
    );
    // Reflet superieur discret, facon verre depoli.
    let gloss = Rect::from_min_max(
        Pos2::new(rect.left() + radius as f32, rect.top() + 1.0),
        Pos2::new(rect.right() - radius as f32, rect.top() + 2.0),
    );
    if gloss.width() > 0.0 {
        painter.line_segment(
            [gloss.left_center(), gloss.right_center()],
            Stroke::new(1.0, white_alpha(34)),
        );
    }
}

fn load_first_font(candidates: &[std::path::PathBuf]) -> Option<Vec<u8>> {
    candidates
        .iter()
        .find_map(|path| std::fs::read(path).ok().filter(|bytes| !bytes.is_empty()))
}

fn system_font_candidates() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
        let fonts = windir.join("Fonts");
        paths.push(fonts.join("segoeui.ttf"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            paths.push(
                std::path::PathBuf::from(local).join("Microsoft\\Windows\\Fonts\\segoeui.ttf"),
            );
        }
    } else if cfg!(target_os = "macos") {
        paths.push(std::path::PathBuf::from("/System/Library/Fonts/SFNS.ttf"));
        paths.push(std::path::PathBuf::from(
            "/System/Library/Fonts/Helvetica.ttc",
        ));
    } else {
        paths.push(std::path::PathBuf::from(
            "/usr/share/fonts/truetype/inter/Inter-Regular.ttf",
        ));
        paths.push(std::path::PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ));
        paths.push(std::path::PathBuf::from(
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        ));
    }
    paths
}

fn system_mono_candidates() -> Vec<std::path::PathBuf> {
    let mut paths = Vec::new();
    if cfg!(windows) {
        let windir = std::env::var_os("WINDIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("C:\\Windows"));
        paths.push(windir.join("Fonts\\consola.ttf"));
    } else if cfg!(target_os = "macos") {
        paths.push(std::path::PathBuf::from("/System/Library/Fonts/Menlo.ttc"));
    } else {
        paths.push(std::path::PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ));
    }
    paths
}

/// Installe la police systeme (Segoe UI, SF Pro ou equivalent) si elle est
/// disponible, en gardant les polices egui comme repli.
pub fn install_fonts(ctx: &egui::Context) {
    let Some(bytes) = load_first_font(&system_font_candidates()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "atelier_ui".to_owned(),
        Arc::new(egui::FontData::from_owned(bytes)),
    );
    if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
        family.insert(0, "atelier_ui".to_owned());
    }
    if let Some(mono) = load_first_font(&system_mono_candidates()) {
        fonts.font_data.insert(
            "atelier_mono".to_owned(),
            Arc::new(egui::FontData::from_owned(mono)),
        );
        if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
            family.insert(0, "atelier_mono".to_owned());
        }
    }
    ctx.set_fonts(fonts);
}

/// Applique le theme complet (palette, typographie, espacements) au contexte.
pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.weak_text_color = Some(TEXT_SECONDARY);
    visuals.panel_fill = WINDOW_BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, white_alpha(26));
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = soft_shadow();
    visuals.popup_shadow = floating_shadow();
    visuals.faint_bg_color = Color32::from_rgb(26, 27, 32);
    visuals.extreme_bg_color = FIELD_BG;
    visuals.text_edit_bg_color = Some(FIELD_BG);
    visuals.code_bg_color = Color32::from_rgb(24, 25, 30);
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = accent_alpha(96);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_HOVER);
    visuals.striped = false;
    visuals.slider_trailing_fill = true;
    visuals.window_highlight_topmost = false;

    let rounding = CornerRadius::same(RADIUS_CONTROL);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, white_alpha(18));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = rounding;
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = SURFACE_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, white_alpha(18));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = rounding;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, white_alpha(40));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = rounding;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = SURFACE_ACTIVE;
    visuals.widgets.active.weak_bg_fill = SURFACE_ACTIVE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, accent_alpha(160));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = rounding;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = SURFACE_HOVER;
    visuals.widgets.open.weak_bg_fill = SURFACE_HOVER;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, white_alpha(30));
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.open.corner_radius = rounding;

    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals = visuals;
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.5));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(13.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(17.0));
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(11.5, FontFamily::Monospace),
        );
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.interact_size = Vec2::new(30.0, 24.0);
        style.spacing.window_margin = Margin::same(14);
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.slider_width = 132.0;
        style.spacing.slider_rail_height = 6.0;
        style.spacing.text_edit_width = 120.0;
        style.spacing.icon_width = 16.0;
        style.spacing.icon_width_inner = 12.0;
        // Barres de defilement fines toujours visibles quand le contenu depasse.
        style.spacing.scroll.floating = false;
        style.spacing.scroll.bar_width = 6.0;
        style.animation_time = 0.12;
    });
}

/// Largeur reellement visible depuis le curseur courant : bornee par le
/// rectangle maximal ET par la zone de decoupe (contenu de panneau). Evite
/// qu'un controle pleine largeur depasse sous la marge droite d'un panneau.
pub fn fitted_width(ui: &Ui) -> f32 {
    let limit = ui.max_rect().right().min(ui.clip_rect().right());
    (limit - ui.next_widget_position().x).max(24.0)
}

/// Petit titre de section en majuscules adoucies.
pub fn section_label(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).size(11.0).color(TEXT_TERTIARY).strong());
}

/// Bouton pilule facon macOS (menu, actions secondaires, filtres).
pub fn pill_button(ui: &mut Ui, label: &str, selected: bool, enabled: bool) -> Response {
    let font = FontId::proportional(12.5);
    let text_color = if !enabled {
        TEXT_TERTIARY
    } else if selected {
        Color32::WHITE
    } else {
        TEXT_PRIMARY
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), text_color);
    let size = Vec2::new((galley.size().x + 24.0).max(40.0), 26.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && response.hovered();
    let fill = if selected {
        if hovered { ACCENT_HOVER } else { ACCENT }
    } else if hovered {
        SURFACE_HOVER
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(13), fill);
    } else if enabled {
        painter.rect_stroke(
            rect,
            CornerRadius::same(13),
            Stroke::new(1.0, white_alpha(18)),
            StrokeKind::Inside,
        );
    }
    let text_pos = rect.center() - galley.size() * 0.5;
    painter.galley(text_pos, galley, text_color);
    if !enabled {
        response.on_hover_text("Indisponible")
    } else {
        response
    }
}

/// Bouton d'icone arrondi (atlas procedural) avec survol, etat actif et
/// infobulle. Utilise dans les barres et les panneaux.
pub fn icon_button(
    ui: &mut Ui,
    atlas: &egui::TextureHandle,
    icon: crate::icons::Icon,
    tooltip: &str,
    active: bool,
    enabled: bool,
    size: Vec2,
) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && response.hovered();
    let rounding = CornerRadius::same(RADIUS_SMALL);
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, rounding, accent_alpha(70));
        painter.rect_stroke(
            rect,
            rounding,
            Stroke::new(1.0, accent_alpha(150)),
            StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, rounding, SURFACE_HOVER);
    }
    let tint = if !enabled {
        Color32::from_rgba_unmultiplied(120, 124, 134, 110)
    } else if active {
        ACCENT_HOVER
    } else {
        TEXT_SECONDARY
    };
    let icon_size = Vec2::splat((size.x.min(size.y) * 0.58).clamp(14.0, 22.0));
    let icon_rect = Rect::from_center_size(rect.center(), icon_size);
    egui::Image::new(atlas)
        .uv(icon.uv())
        .fit_to_exact_size(icon_size)
        .tint(tint)
        .paint_at(ui, icon_rect);
    response.on_hover_text(tooltip)
}

/// Controle segmente facon macOS. Renvoie l'index clique s'il change.
pub fn segmented(ui: &mut Ui, labels: &[&str], selected: usize) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    let font = FontId::proportional(12.0);
    let seg_width = ((fitted_width(ui) - 4.0) / labels.len() as f32).max(44.0);
    let size = Vec2::new(seg_width * labels.len() as f32 + 4.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), FIELD_BG);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, white_alpha(16)),
        StrokeKind::Inside,
    );
    let mut clicked = None;
    for (index, label) in labels.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + 2.0 + index as f32 * seg_width,
                rect.top() + 2.0,
            ),
            Vec2::new(seg_width, rect.height() - 4.0),
        );
        let id = ui.scope_id().with(("segmented", labels[0], index));
        let response = ui.interact(seg_rect, id, Sense::click());
        let is_selected = index == selected;
        let hovered = response.hovered();
        if is_selected {
            painter.rect_filled(
                seg_rect,
                CornerRadius::same(7),
                if hovered {
                    SURFACE_ACTIVE
                } else {
                    SURFACE_ELEVATED
                },
            );
            painter.rect_stroke(
                seg_rect,
                CornerRadius::same(7),
                Stroke::new(1.0, white_alpha(34)),
                StrokeKind::Inside,
            );
        } else if hovered {
            painter.rect_filled(seg_rect, CornerRadius::same(7), white_alpha(10));
        }
        let color = if is_selected {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        };
        let galley = painter.layout_no_wrap(label.to_string(), font.clone(), color);
        painter.galley(seg_rect.center() - galley.size() * 0.5, galley, color);
        if response.clicked() && !is_selected {
            clicked = Some(index);
        }
    }
    clicked
}

fn paint_switch(painter: &Painter, rect: Rect, on: bool, hovered: bool) {
    let track = if on {
        if hovered { ACCENT_HOVER } else { ACCENT }
    } else if hovered {
        SURFACE_HOVER
    } else {
        Color32::from_rgb(58, 60, 70)
    };
    painter.rect_filled(rect, CornerRadius::same(11), track);
    painter.rect_stroke(
        rect,
        CornerRadius::same(11),
        Stroke::new(1.0, white_alpha(22)),
        StrokeKind::Inside,
    );
    let knob_x = if on {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    let center = Pos2::new(knob_x, rect.center().y);
    painter.circle_filled(center, 8.0, Color32::WHITE);
    painter.circle_stroke(
        center,
        8.0,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(0, 0, 0, 40)),
    );
}

/// Ligne "libelle + interrupteur" facon macOS, cliquable sur toute sa largeur.
/// Le texte est
/// tronque proprement et l'interrupteur reste toujours dans la largeur offerte.
pub fn toggle_row(ui: &mut Ui, label: &str, on: &mut bool) -> bool {
    let width = fitted_width(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let mut changed = false;
    if response.clicked() {
        *on = !*on;
        changed = true;
    }
    let painter = ui.painter();
    let track = Rect::from_min_size(
        Pos2::new(rect.right() - 38.0, rect.center().y - 11.0),
        Vec2::new(38.0, 22.0),
    );
    paint_switch(painter, track, *on, response.hovered());
    let max_chars = (((track.left() - 8.0 - rect.left()) / 6.9).floor() as usize).max(4);
    let text = ellipsize(label, max_chars);
    let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), TEXT_PRIMARY);
    painter.galley(
        Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        TEXT_PRIMARY,
    );
    changed
}

/// En-tete de section : titre a gauche, valeur secondaire alignee a droite.
/// Peint directement pour rester dans la largeur exacte du panneau.
pub fn header_row(ui: &mut Ui, title: &str, right_text: &str) {
    let width = fitted_width(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
    let painter = ui.painter();
    let left = painter.layout_no_wrap(title.to_owned(), FontId::proportional(11.0), TEXT_TERTIARY);
    let right = painter.layout_no_wrap(
        right_text.to_owned(),
        FontId::proportional(11.0),
        TEXT_TERTIARY,
    );
    let clip = painter.with_clip_rect(rect);
    clip.galley(
        Pos2::new(rect.left(), rect.center().y - left.size().y * 0.5),
        left,
        TEXT_TERTIARY,
    );
    let right_x = (rect.right() - right.size().x).max(rect.left());
    clip.galley(
        Pos2::new(right_x, rect.center().y - right.size().y * 0.5),
        right,
        TEXT_TERTIARY,
    );
}

/// Bouton de fermeture circulaire facon macOS.
pub fn close_circle(ui: &mut Ui, tooltip: &str) -> Response {
    let size = Vec2::splat(20.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let center = rect.center();
    let painter = ui.painter();
    let hovered = response.hovered();
    let fill = if hovered {
        RED
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
    };
    painter.circle_filled(center, 8.0, fill);
    let x_color = if hovered {
        Color32::WHITE
    } else {
        TEXT_SECONDARY
    };
    let arm = 3.2;
    let stroke = Stroke::new(1.5, x_color);
    painter.line_segment(
        [center + Vec2::new(-arm, -arm), center + Vec2::new(arm, arm)],
        stroke,
    );
    painter.line_segment(
        [center + Vec2::new(-arm, arm), center + Vec2::new(arm, -arm)],
        stroke,
    );
    response.on_hover_text(tooltip)
}

/// Texte tronque proprement avec ellipse (sans glyphe decoratif).
pub fn ellipsize(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}
