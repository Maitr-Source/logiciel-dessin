//! Rendu des panneaux ancrables et flottants.
//!
//! Le rectangle transmis dans [`DockPanelSpec`] est la seule source de vérité :
//! il vient de `DockLayout`, y compris pendant un glisser. Les panneaux ancrés
//! sont dessinés directement dans ce rectangle, sans `egui::Window` ni état
//! interne. Le glisser est piloté par [`DockRenderer`] via une barre de titre
//! maison, et se termine par un [`DockEvent`] que l'application applique à la
//! disposition.

use crate::ui::dock::layout::{DockZone, PanelId};
use crate::ui::theme;
use egui::{Align, Color32, Id, Layout, Order, Pos2, Rect, RichText, StrokeKind, UiBuilder, Vec2};

/// Hauteur de la barre de titre maison, en points egui.
const TITLE_HEIGHT: f32 = 30.0;
/// Marge interieure horizontale du contenu d'un panneau.
const CONTENT_PADDING_X: f32 = 12.0;
/// Marge interieure inferieure du contenu d'un panneau.
const CONTENT_PADDING_BOTTOM: f32 = 10.0;
/// Espace entre la barre de titre et le contenu.
const CONTENT_PADDING_TOP: f32 = 6.0;
/// Taille minimale d'un panneau flottant redimensionnable.
const MIN_FLOATING_WIDTH: f32 = 180.0;
const MIN_FLOATING_HEIGHT: f32 = 120.0;

/// Paramètres de rendu d'un panneau pour une image.
#[derive(Debug, Clone, Copy)]
pub struct DockPanelSpec {
    pub id: PanelId,
    /// Rectangle occupé par le panneau dans cette image.
    pub rect: Rect,
    /// Zone d'ancrage ; `Floating` utilise une couche avant-plan.
    pub zone: DockZone,
}

/// Effets d'un geste, à appliquer par l'application à `DockLayout`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockEvent {
    /// Libération d'un panneau après un glisser de sa barre de titre.
    Dropped {
        id: PanelId,
        /// Position du pointeur au relâchement.
        pointer: Pos2,
        /// Coin haut-gauche souhaité si le panneau reste flottant.
        panel_pos: Pos2,
        /// Taille du panneau au moment du relâchement.
        size: Vec2,
    },
    /// Poignée de coin d'un panneau flottant.
    FloatingResized {
        id: PanelId,
        size: Vec2,
        /// `true` sur la dernière image du geste, quand la taille doit etre
        /// sauvegardee.
        commit: bool,
    },
    /// Bouton de fermeture de la barre de titre.
    OpenChanged { id: PanelId, open: bool },
}

/// Session de glisser unique, partagée par les quatre panneaux.
#[derive(Debug, Clone, Copy)]
struct DragSession {
    id: PanelId,
    /// Décalage entre le coin haut-gauche du panneau et le pointeur.
    grab_offset: Vec2,
    origin: Pos2,
    moved: bool,
    pointer: Pos2,
    size: Vec2,
}

/// État du glisser et file d'événements, indépendant de `DrawingApp`.
#[derive(Default)]
pub struct DockRenderer {
    drag: Option<DragSession>,
    events: Vec<DockEvent>,
    resize_origins: std::collections::HashMap<Id, Pos2>,
}

impl DockRenderer {
    /// Affiche un panneau ancré dans le `Ui` courant ou un panneau flottant
    /// dans une couche avant-plan. Le contenu est fourni par l'application.
    pub fn show_panel<F>(&mut self, ui: &mut egui::Ui, spec: DockPanelSpec, open: bool, content: F)
    where
        F: FnOnce(&mut egui::Ui),
    {
        if !open || !spec.rect.is_positive() {
            return;
        }
        if spec.zone == DockZone::Floating {
            self.show_floating(ui, spec, content);
        } else {
            self.show_docked(ui, spec, content);
        }
    }

    /// Panneau en cours de glisser, avec la position fantôme correspondante.
    pub fn active_drag(&self) -> Option<(PanelId, Pos2, Rect)> {
        self.drag.filter(|session| session.moved).map(|session| {
            let rect = Rect::from_min_size(session.pointer - session.grab_offset, session.size);
            (session.id, session.pointer, rect)
        })
    }

    /// Événements accumulés depuis le dernier appel, puis vidés.
    pub fn take_events(&mut self) -> Vec<DockEvent> {
        std::mem::take(&mut self.events)
    }

    fn show_docked<F>(&mut self, ui: &mut egui::Ui, spec: DockPanelSpec, content: F)
    where
        F: FnOnce(&mut egui::Ui),
    {
        let mut panel_ui = ui.new_child(
            UiBuilder::new()
                .scope_id(Id::unique(("dock_panel", spec.id.as_str())))
                .max_rect(spec.rect),
        );
        paint_frame(&panel_ui, spec.rect, false);
        self.paint_title(&mut panel_ui, spec);
        let content_rect = panel_content_rect(spec.rect);
        let mut content_ui =
            panel_ui.new_child(UiBuilder::new().id_salt("content").max_rect(content_rect));
        content_ui.set_clip_rect(content_ui.clip_rect().intersect(content_rect));
        content(&mut content_ui);
    }

    fn show_floating<F>(&mut self, ui: &mut egui::Ui, spec: DockPanelSpec, content: F)
    where
        F: FnOnce(&mut egui::Ui),
    {
        let ctx = ui.ctx();
        let _ = egui::Area::new(Id::unique(("dock_float_panel", spec.id.as_str())))
            .fixed_pos(spec.rect.min)
            .default_size(spec.rect.size())
            .movable(false)
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.set_min_size(spec.rect.size());
                ui.set_max_size(spec.rect.size());
                paint_frame(ui, spec.rect, true);
                self.paint_title(ui, spec);
                let content_rect = panel_content_rect(spec.rect);
                let mut content_ui =
                    ui.new_child(UiBuilder::new().id_salt("content").max_rect(content_rect));
                content_ui.set_clip_rect(content_ui.clip_rect().intersect(content_rect));
                content(&mut content_ui);
                self.paint_resize_handle(ui, spec);
            });
    }

    /// Barre de titre maison : un seul widget de glisser, aucun drag sur le
    /// contenu ni sur les widgets qu'il contient.
    fn paint_title(&mut self, ui: &mut egui::Ui, spec: DockPanelSpec) {
        let title_rect = Rect::from_min_max(
            spec.rect.min,
            Pos2::new(
                spec.rect.right(),
                (spec.rect.top() + TITLE_HEIGHT).min(spec.rect.bottom()),
            ),
        );
        if !title_rect.is_positive() {
            return;
        }

        // Filet separant l'en-tete du contenu, discret facon macOS.
        let separator_left = title_rect.left() + CONTENT_PADDING_X;
        let separator_right = title_rect.right() - CONTENT_PADDING_X;
        if separator_right > separator_left {
            ui.painter().line_segment(
                [
                    Pos2::new(separator_left, title_rect.bottom()),
                    Pos2::new(separator_right, title_rect.bottom()),
                ],
                egui::Stroke::new(1.0, theme::white_alpha(16)),
            );
        }

        let mut drag_rect = title_rect;
        drag_rect.max.x = (title_rect.right() - 38.0).max(title_rect.left());
        let ctx = ui.ctx();
        let events = ctx.input(|input| input.raw.events.clone());
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if self.drag.is_none()
                    && drag_rect.contains(pos)
                    && ctx.layer_id_at(pos) == Some(ui.layer_id()) =>
                {
                    self.drag = Some(DragSession {
                        id: spec.id,
                        origin: pos,
                        grab_offset: pos - spec.rect.min,
                        pointer: pos,
                        size: spec.rect.size(),
                        moved: false,
                    });
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some(session) = self.drag.as_mut().filter(|drag| drag.id == spec.id) {
                        session.pointer = pos;
                        session.moved |= session.origin.distance_sq(pos) > 36.0;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } if self.drag.is_some_and(|drag| drag.id == spec.id) => {
                    let session = self.drag.take().expect("drag du panneau");
                    if session.moved || session.origin.distance_sq(pos) > 36.0 {
                        self.events.push(DockEvent::Dropped {
                            id: spec.id,
                            pointer: pos,
                            panel_pos: pos - session.grab_offset,
                            size: session.size,
                        });
                    }
                }
                egui::Event::WindowFocused(false)
                | egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    self.drag = None;
                }
                _ => {}
            }
        }
        if let Some(session) = self
            .drag
            .as_ref()
            .filter(|drag| drag.id == spec.id && drag.moved)
        {
            draw_ghost(ctx, session);
        }

        let close_rect = Rect::from_min_size(
            Pos2::new(title_rect.right() - 32.0, title_rect.top() + 4.0),
            Vec2::splat(24.0),
        );
        if close_rect.is_positive() {
            let label_rect = Rect::from_min_max(
                title_rect.min,
                Pos2::new(close_rect.left() - 4.0, title_rect.bottom()),
            );
            let mut label_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt("title_label")
                    .max_rect(label_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            label_ui.add_space(CONTENT_PADDING_X);
            label_ui.label(
                RichText::new(spec.id.title())
                    .size(12.5)
                    .strong()
                    .color(theme::TEXT_PRIMARY),
            );

            let mut close_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt("title_close")
                    .max_rect(close_rect)
                    .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
            );
            if theme::close_circle(&mut close_ui, "Fermer le panneau").clicked() {
                self.events.push(DockEvent::OpenChanged {
                    id: spec.id,
                    open: false,
                });
            }
        } else {
            ui.put(title_rect, egui::Label::new(spec.id.title()));
        }
    }

    /// Coin inférieur droit des fenêtres flottantes : le redimensionnement
    /// est, lui aussi, une session explicite.
    fn paint_resize_handle(&mut self, ui: &mut egui::Ui, spec: DockPanelSpec) {
        let handle_rect = Rect::from_min_max(
            Pos2::new(spec.rect.right() - 18.0, spec.rect.bottom() - 18.0),
            spec.rect.max,
        );
        if !handle_rect.is_positive() {
            return;
        }
        // Poignee discrete : deux traits de coin, accentues au survol.
        let hovered = ui
            .ctx()
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| handle_rect.contains(pos));
        let grip = if hovered {
            theme::ACCENT_HOVER
        } else {
            theme::white_alpha(46)
        };
        let stroke = egui::Stroke::new(1.6, grip);
        let corner = Pos2::new(spec.rect.right() - 6.0, spec.rect.bottom() - 6.0);
        ui.painter()
            .line_segment([Pos2::new(corner.x - 8.0, corner.y), corner], stroke);
        ui.painter()
            .line_segment([Pos2::new(corner.x, corner.y - 8.0), corner], stroke);
        let id = Id::unique(("dock_resize", spec.id.as_str()));
        if let Some((pointer, commit)) =
            self.resize_pointer(ui.ctx(), ui.layer_id(), id, handle_rect)
        {
            let size = Vec2::new(
                (pointer.x - spec.rect.min.x).max(MIN_FLOATING_WIDTH),
                (pointer.y - spec.rect.min.y).max(MIN_FLOATING_HEIGHT),
            );
            self.events.push(DockEvent::FloatingResized {
                id: spec.id,
                size,
                commit,
            });
        }
    }

    /// Capture le point d'appui, même si le mouvement est déjà arrivé dans
    /// la même trame. Les coordonnées restent en points egui.
    pub(crate) fn resize_pointer(
        &mut self,
        ctx: &egui::Context,
        layer: egui::LayerId,
        id: Id,
        rect: Rect,
    ) -> Option<(Pos2, bool)> {
        let mut origin = self.resize_origins.remove(&id);
        let mut resize = None;
        let events = ctx.input(|input| input.raw.events.clone());
        for event in events {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if rect.contains(pos) && ctx.layer_id_at(pos) == Some(layer) => {
                    origin = Some(pos);
                }
                egui::Event::PointerMoved(pos)
                    if origin.is_some_and(|start| start.distance_sq(pos) > 4.0) =>
                {
                    resize = Some((pos, false));
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    let moved = origin
                        .take()
                        .is_some_and(|start| start.distance_sq(pos) > 4.0);
                    resize = (moved || resize.is_some()).then_some((pos, true));
                }
                egui::Event::WindowFocused(false)
                | egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    ..
                } => {
                    origin = None;
                    resize = None;
                }
                _ => {}
            }
        }
        if let Some(origin) = origin {
            self.resize_origins.insert(id, origin);
        }
        resize
    }
}

fn panel_content_rect(rect: Rect) -> Rect {
    let top = (rect.min.y + TITLE_HEIGHT + CONTENT_PADDING_TOP).min(rect.bottom());
    let left = rect.min.x + CONTENT_PADDING_X;
    let right = (rect.right() - CONTENT_PADDING_X).max(left);
    let bottom = (rect.bottom() - CONTENT_PADDING_BOTTOM).max(top);
    Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom))
}

fn paint_frame(ui: &egui::Ui, rect: Rect, floating: bool) {
    // Remplissage opaque : le contraste des textes ne depend pas de la toile
    // blanche ou coloree qui passe derriere le panneau. Un panneau attache
    // repose sur la carte de zone (peinte par `render_panels`) : il garde sa
    // propre carte, plus sobre, sans ombre portee.
    if floating {
        theme::paint_card(
            ui.painter(),
            rect,
            theme::RADIUS_CARD,
            Color32::from_rgb(31, 32, 38),
        );
    } else {
        let rounding = egui::CornerRadius::same(12);
        ui.painter()
            .rect_filled(rect, rounding, Color32::from_rgb(31, 32, 38));
        ui.painter().rect_stroke(
            rect,
            rounding,
            egui::Stroke::new(1.0, theme::white_alpha(22)),
            StrokeKind::Inside,
        );
    }
}

fn draw_ghost(ctx: &egui::Context, session: &DragSession) {
    let rect = Rect::from_min_size(session.pointer - session.grab_offset, session.size);
    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::unique("dock_drag_ghost"),
    ));
    painter.rect_filled(rect, 12.0, theme::accent_alpha(34));
    painter.rect_stroke(
        rect,
        12.0,
        egui::Stroke::new(1.5, theme::ACCENT_HOVER),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(screen: Rect, events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        }
    }

    fn press(pos: Pos2) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        }
    }

    fn release(pos: Pos2) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        }
    }

    fn drag_steps(start: Pos2, delta: Vec2, count: i32) -> Vec<Vec<egui::Event>> {
        let mut steps = vec![vec![egui::Event::PointerMoved(start)]];
        steps.push(vec![press(start)]);
        for step in 1..=count {
            steps.push(vec![egui::Event::PointerMoved(start + delta * step as f32)]);
        }
        steps.push(vec![release(start + delta * count as f32)]);
        steps
    }

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(1200.0, 800.0))
    }

    #[test]
    fn docked_title_bar_drag_emits_one_drop_event() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(60.0, 40.0), egui::vec2(220.0, 300.0));
        let title = Pos2::new(rect.min.x + 80.0, rect.min.y + 12.0);
        let mut renderer = DockRenderer::default();
        let spec = DockPanelSpec {
            id: PanelId::Color,
            rect,
            zone: DockZone::Left,
        };

        let mut saw_drag = false;
        for events in drag_steps(title, egui::vec2(30.0, 0.0), 4) {
            let mut output = ctx.run_ui(input(screen(), events), |ui| {
                renderer.show_panel(ui, spec, true, |ui| {
                    ui.label("contenu de test");
                });
            });
            output.textures_delta.clear();
            saw_drag |= renderer.active_drag().is_some();
        }

        assert!(saw_drag, "le glisser de titre doit etre visible");
        let events = renderer.take_events();
        let drop = events
            .iter()
            .find(|event| matches!(event, DockEvent::Dropped { .. }))
            .expect("un evenement de depot");
        match drop {
            DockEvent::Dropped {
                id,
                pointer,
                panel_pos,
                size,
            } => {
                assert_eq!(*id, PanelId::Color);
                assert!(
                    (pointer.x - (title.x + 120.0)).abs() < 1.0,
                    "pointeur final : {pointer:?}"
                );
                assert!(
                    (panel_pos.x - (rect.min.x + 120.0)).abs() < 1.0,
                    "position calculee : {panel_pos:?}, pointeur : {pointer:?}"
                );
                assert!((*size - rect.size()).length() < 1.0);
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn fast_title_drag_emits_one_drop_event() {
        let ctx = egui::Context::default();
        let mut renderer = DockRenderer::default();
        let spec = DockPanelSpec {
            id: PanelId::Color,
            rect: Rect::from_min_size(Pos2::new(60.0, 40.0), egui::vec2(220.0, 300.0)),
            zone: DockZone::Left,
        };
        let start = Pos2::new(90.0, 52.0);
        let end = Pos2::new(900.0, 100.0);
        for events in [
            vec![],
            vec![press(start), egui::Event::PointerMoved(end), release(end)],
        ] {
            let mut output = ctx.run_ui(input(screen(), events), |ui| {
                renderer.show_panel(ui, spec, true, |_| {});
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            renderer.take_events(),
            vec![DockEvent::Dropped {
                id: spec.id,
                pointer: end,
                panel_pos: end - (start - spec.rect.min),
                size: spec.rect.size(),
            }]
        );
    }

    #[test]
    fn title_drag_captures_press_before_first_frame_ends() {
        let ctx = egui::Context::default();
        let mut renderer = DockRenderer::default();
        let spec = DockPanelSpec {
            id: PanelId::Color,
            rect: Rect::from_min_size(Pos2::new(60.0, 40.0), egui::vec2(220.0, 300.0)),
            zone: DockZone::Left,
        };
        let start = Pos2::new(90.0, 52.0);
        let end = Pos2::new(900.0, 100.0);
        for events in [
            vec![],
            vec![press(start), egui::Event::PointerMoved(end)],
            vec![release(end)],
        ] {
            let mut output = ctx.run_ui(input(screen(), events), |ui| {
                renderer.show_panel(ui, spec, true, |_| {});
            });
            output.textures_delta.clear();
        }
        assert_eq!(
            renderer.take_events(),
            vec![DockEvent::Dropped {
                id: spec.id,
                pointer: end,
                panel_pos: end - (start - spec.rect.min),
                size: spec.rect.size(),
            }]
        );
    }

    #[test]
    fn floating_drag_follows_pointer_without_acceleration() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(340.0, 160.0), egui::vec2(380.0, 300.0));
        let title = Pos2::new(rect.min.x + 80.0, rect.min.y + 12.0);
        let mut renderer = DockRenderer::default();
        let spec = DockPanelSpec {
            id: PanelId::Brush,
            rect,
            zone: DockZone::Floating,
        };

        // La premiere image d'une Area est une passe de dimensionnement.
        for _ in 0..2 {
            let mut output = ctx.run_ui(input(screen(), Vec::new()), |ui| {
                renderer.show_panel(ui, spec, true, |ui| {
                    ui.label("pinceau");
                });
            });
            output.textures_delta.clear();
        }
        for events in drag_steps(title, egui::vec2(30.0, 0.0), 4) {
            let mut output = ctx.run_ui(input(screen(), events), |ui| {
                renderer.show_panel(ui, spec, true, |ui| {
                    ui.label("pinceau");
                });
            });
            output.textures_delta.clear();
        }

        let drop = renderer
            .take_events()
            .into_iter()
            .find_map(|event| match event {
                DockEvent::Dropped {
                    panel_pos, size, ..
                } => Some((panel_pos, size)),
                _ => None,
            })
            .expect("un evenement de depot flottant");
        assert!(
            (drop.0.x - (rect.min.x + 120.0)).abs() < 12.0,
            "la fenetre flottante suit le pointeur sans accelerer : {:?}",
            drop.0
        );
        assert!((drop.1 - rect.size()).length() < 1.0);
    }

    #[test]
    fn title_bar_does_not_steal_content_clicks() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(60.0, 40.0), egui::vec2(220.0, 300.0));
        let mut renderer = DockRenderer::default();
        let spec = DockPanelSpec {
            id: PanelId::Color,
            rect,
            zone: DockZone::Left,
        };
        let mut button_rect = rect;
        let mut clicks = 0;

        for _ in 0..2 {
            let mut output = ctx.run_ui(input(screen(), Vec::new()), |ui| {
                renderer.show_panel(ui, spec, true, |ui| {
                    button_rect = ui.button("bouton").rect;
                });
            });
            output.textures_delta.clear();
        }
        let button = button_rect.center();
        for events in [
            vec![egui::Event::PointerMoved(button)],
            vec![press(button)],
            vec![release(button)],
        ] {
            let mut output = ctx.run_ui(input(screen(), events), |ui| {
                renderer.show_panel(ui, spec, true, |ui| {
                    if ui.button("bouton").clicked() {
                        clicks += 1;
                    }
                });
            });
            output.textures_delta.clear();
        }

        assert_eq!(clicks, 1, "un bouton du panneau doit rester cliquable");
        assert!(renderer.active_drag().is_none());
        assert!(renderer.take_events().is_empty());
    }
}
