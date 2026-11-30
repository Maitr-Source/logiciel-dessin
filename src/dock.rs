//! Rendu des panneaux ancrables et flottants.
//!
//! Le rectangle transmis dans [`DockPanelSpec`] est la seule source de vérité :
//! il vient de `DockLayout`, y compris pendant un glisser. Les panneaux ancrés
//! sont dessinés directement dans ce rectangle, sans `egui::Window` ni état
//! interne. Le glisser est piloté par [`DockRenderer`] via une barre de titre
//! maison, et se termine par un [`DockEvent`] que l'application applique à la
//! disposition.

use crate::ui_layout::{DockZone, PanelId};
use egui::{
    Align, Color32, CornerRadius, Id, Layout, Order, Pos2, Rect, RichText, Sense, StrokeKind,
    UiBuilder, Vec2,
};

/// Hauteur de la barre de titre maison, en points egui.
const TITLE_HEIGHT: f32 = 24.0;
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
    pointer: Pos2,
    size: Vec2,
}

/// État du glisser et file d'événements, indépendant de `DrawingApp`.
#[derive(Default)]
pub struct DockRenderer {
    drag: Option<DragSession>,
    /// Position du pointeur sur l'image du bouton enfoncé, avant que egui ne
    /// décide qu'il s'agit d'un glisser.
    pending_press: Option<(PanelId, Pos2)>,
    events: Vec<DockEvent>,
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
        self.drag.map(|session| {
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
        // Avance le curseur du parent une seule fois, sans widget interactif :
        // le rectangle est déjà calculé par `DockLayout`.
        let _ = ui.advance_cursor_after_rect(spec.rect);
        let mut panel_ui = ui.new_child(
            UiBuilder::new()
                .scope_id(Id::unique(("dock_panel", spec.id.as_str())))
                .max_rect(spec.rect),
        );
        paint_frame(&panel_ui, spec.rect);
        self.paint_title(&mut panel_ui, spec);
        let content_rect = panel_content_rect(spec.rect);
        let mut content_ui =
            panel_ui.new_child(UiBuilder::new().id_salt("content").max_rect(content_rect));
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
                paint_frame(ui, spec.rect);
                self.paint_title(ui, spec);
                let content_rect = panel_content_rect(spec.rect);
                let mut content_ui =
                    ui.new_child(UiBuilder::new().id_salt("content").max_rect(content_rect));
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

        ui.painter().rect_filled(
            title_rect,
            CornerRadius::same(8),
            Color32::from_rgb(32, 35, 42),
        );
        ui.painter().line_segment(
            [
                Pos2::new(title_rect.left(), title_rect.bottom()),
                Pos2::new(title_rect.right(), title_rect.bottom()),
            ],
            ui.visuals().window_stroke,
        );

        let response = ui.interact(
            title_rect,
            Id::unique(("dock_title", spec.id.as_str())),
            Sense::click_and_drag(),
        );
        let pointer = ui
            .ctx()
            .input(|input| input.pointer.latest_pos())
            .unwrap_or_else(|| title_rect.center());

        if response.is_pointer_button_down_on() && self.drag.is_none() {
            if self.pending_press.is_none() {
                self.pending_press = Some((spec.id, pointer));
            }
        } else if !response.is_pointer_button_down_on() && self.drag.is_none() {
            self.pending_press = None;
        }

        if response.drag_started() {
            // Le décalage de prise vient de l'image du bouton enfoncé, pas de
            // la premiere image de deplacement : il doit rester stable.
            let grab_pointer = self
                .pending_press
                .take()
                .filter(|(id, _)| *id == spec.id)
                .map(|(_, pos)| pos)
                .or_else(|| response.interact_pointer_pos())
                .unwrap_or(pointer);
            self.drag = Some(DragSession {
                id: spec.id,
                grab_offset: grab_pointer - spec.rect.min,
                pointer,
                size: spec.rect.size(),
            });
        }
        if response.dragged() {
            let matches = self
                .drag
                .as_ref()
                .is_some_and(|session| session.id == spec.id);
            if matches && let Some(session) = self.drag.as_mut() {
                session.pointer = pointer;
                draw_ghost(ui.ctx(), session);
            }
        }
        if response.drag_stopped() {
            let matches = self
                .drag
                .as_ref()
                .is_some_and(|session| session.id == spec.id);
            if matches && let Some(session) = self.drag.take() {
                self.events.push(DockEvent::Dropped {
                    id: spec.id,
                    pointer,
                    panel_pos: pointer - session.grab_offset,
                    size: session.size,
                });
            }
        }

        let close_rect = Rect::from_min_max(
            Pos2::new(title_rect.right() - 22.0, title_rect.top() + 3.0),
            Pos2::new(title_rect.right() - 4.0, title_rect.bottom() - 3.0),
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
            label_ui.add_space(6.0);
            label_ui.label(RichText::new(spec.id.title()).strong());

            let mut close_ui = ui.new_child(
                UiBuilder::new()
                    .id_salt("title_close")
                    .max_rect(close_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            if close_ui
                .add_sized(close_rect.size(), egui::Button::new("X").small())
                .clicked()
            {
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
            Pos2::new(spec.rect.right() - 16.0, spec.rect.bottom() - 16.0),
            spec.rect.max,
        );
        if !handle_rect.is_positive() {
            return;
        }
        ui.painter().rect_filled(
            handle_rect,
            CornerRadius::same(2),
            Color32::from_rgba_premultiplied(90, 150, 235, 120),
        );
        let response = ui.interact(
            handle_rect,
            Id::unique(("dock_resize", spec.id.as_str())),
            Sense::drag(),
        );
        if response.dragged() || response.drag_stopped() {
            let pointer = ui
                .ctx()
                .input(|input| input.pointer.latest_pos())
                .unwrap_or_else(|| handle_rect.center());
            let size = Vec2::new(
                (pointer.x - spec.rect.min.x).max(MIN_FLOATING_WIDTH),
                (pointer.y - spec.rect.min.y).max(MIN_FLOATING_HEIGHT),
            );
            self.events.push(DockEvent::FloatingResized {
                id: spec.id,
                size,
                commit: response.drag_stopped(),
            });
        }
    }
}

fn panel_content_rect(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.min.x, (rect.min.y + TITLE_HEIGHT).min(rect.bottom())),
        rect.max,
    )
}

fn paint_frame(ui: &egui::Ui, rect: Rect) {
    let visuals = ui.visuals();
    let fill = visuals.window_fill;
    let stroke = visuals.window_stroke;
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter()
        .rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);
}

fn draw_ghost(ctx: &egui::Context, session: &DragSession) {
    let rect = Rect::from_min_size(session.pointer - session.grab_offset, session.size);
    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Foreground,
        Id::unique("dock_drag_ghost"),
    ));
    painter.rect_filled(
        rect,
        6.0,
        Color32::from_rgba_premultiplied(70, 130, 230, 45),
    );
    painter.rect_stroke(
        rect,
        6.0,
        egui::Stroke::new(2.0, Color32::from_rgb(90, 160, 255)),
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
