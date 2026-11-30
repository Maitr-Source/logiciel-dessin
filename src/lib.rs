//! Bibliothèque de l'atelier de dessin (moteur, interface, persistance).
//!
//! Les modules `drawing`, `engine`, `storage`, `application` (inclus par
//! `app`), `ui` et `desktop` (binaire) suivent `docs/architecture.md`. Le code
//! de la bibliothèque importe ses chemins réels. Les réexports plus bas
//! conservent les chemins historiques utilisés par les tests d'intégration et
//! le benchmark.

pub mod app;
pub mod build_info;
pub mod drawing;
pub mod error_log;
pub mod file_browser;
pub mod icons;
pub mod logo;
pub mod project;
pub mod shortcuts;
pub mod storage;

pub mod engine;
mod ui;

// Chemins historiques conservés pour `tests/` et `examples/benchmark.rs`.
pub use ui::dock::layout as ui_layout;

pub use drawing::{blend, brush, flood_fill, selection, shape};
pub use engine::{layer, transform, viewport};

pub mod canvas {
    pub use crate::engine::{
        Canvas, CanvasUniform, Clipboard, DirtyRect, LayerReadStatus, LayerReadback, UndoAction,
    };
    pub use crate::ui::history::HistoryEntry;
}

pub mod color {
    pub use crate::drawing::color::*;
    pub use crate::ui::color_picker::hsv_color_picker;
}
