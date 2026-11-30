use crate::engine::{Canvas, UndoAction};
use crate::icons::Icon;

impl UndoAction {
    /// Libellé lisible affiché par le panneau d'historique.
    pub fn label(&self) -> String {
        match self {
            Self::PaintStroke { layer_idx, .. } => {
                format!("Tracé - calque {}", layer_idx.saturating_add(1))
            }
            Self::MaskStroke { layer_idx, .. } | Self::LayerMaskChanged { layer_idx, .. } => {
                format!("Masque - calque {}", layer_idx.saturating_add(1))
            }
            Self::LayerAdded { layer_idx } => {
                format!("Calque ajouté - {}", layer_idx.saturating_add(1))
            }
            Self::LayerRemoved { saved_layer, .. } => {
                format!("Calque supprimé - {}", saved_layer.name)
            }
            Self::LayerOpacityChanged { layer_idx, .. } => {
                format!("Opacité - calque {}", layer_idx.saturating_add(1))
            }
            Self::LayerOrderChanged { from_idx, to_idx } => {
                format!(
                    "Ordre des calques - {} -> {}",
                    from_idx.saturating_add(1),
                    to_idx.saturating_add(1)
                )
            }
            Self::LayerBlendModeChanged {
                old_mode, new_mode, ..
            } => format!(
                "Mode de fusion - {} -> {}",
                old_mode.as_str(),
                new_mode.as_str()
            ),
            Self::LayerClippingChanged { new_clipping, .. } => {
                if *new_clipping {
                    "Écrêtage activé".to_string()
                } else {
                    "Écrêtage désactivé".to_string()
                }
            }
            Self::LayerVisibilityChanged { new_visible, .. } => {
                if *new_visible {
                    "Calque affiché".to_string()
                } else {
                    "Calque masqué".to_string()
                }
            }
            Self::LayerRenamed {
                old_name, new_name, ..
            } => format!("Renommer - {} -> {}", old_name, new_name),
            Self::LayersMerged {
                upper_name,
                lower_idx,
                ..
            } => format!(
                "Fusionner - {} dans {}",
                upper_name,
                lower_idx.saturating_add(1)
            ),
            Self::LayersFlattened { layer_count, .. } => {
                format!("Aplatir - {} calques", layer_count)
            }
            Self::CanvasResized {
                prev_width,
                prev_height,
                ..
            } => format!("Redimensionnement - {}x{}", prev_width, prev_height),
            Self::LayerAlphaLockChanged { new_locked, .. } => {
                if *new_locked {
                    "Verrouillage alpha active".to_string()
                } else {
                    "Verrouillage alpha desactive".to_string()
                }
            }
            Self::LayerCleared { layer_idx, .. } => {
                format!("Calque effacé - {}", layer_idx.saturating_add(1))
            }
            Self::Batch { actions } => match actions.first() {
                Some(first) => format!("{} calques - {}", actions.len(), first.label()),
                None => "Lot d'actions".to_string(),
            },
            Self::SelectionChanged { .. } => "Sélection de calques".to_string(),
        }
    }

    /// Icône existante de l'atlas procédural associée à l'action.
    pub fn icon(&self) -> Icon {
        match self {
            Self::PaintStroke { .. } => Icon::Brush,
            Self::MaskStroke { .. } | Self::LayerMaskChanged { .. } => Icon::Eraser,
            Self::LayerAdded { .. } => Icon::AddLayer,
            Self::LayerRemoved { .. } => Icon::DeleteLayer,
            Self::LayerOpacityChanged { .. } => Icon::Layer,
            Self::LayerOrderChanged { .. } => Icon::LayerUp,
            Self::LayerBlendModeChanged { .. } => Icon::Layer,
            Self::LayerClippingChanged { .. } => Icon::SelectRect,
            Self::LayerVisibilityChanged { .. } => Icon::Eye,
            Self::LayerRenamed { .. } => Icon::Layer,
            Self::LayersMerged { .. } | Self::LayersFlattened { .. } => Icon::Layer,
            Self::CanvasResized { .. } => Icon::Resize,
            Self::LayerAlphaLockChanged { .. } => Icon::Layer,
            Self::LayerCleared { .. } => Icon::ClearLayer,
            Self::Batch { actions } => actions.first().map_or(Icon::Layer, UndoAction::icon),
            Self::SelectionChanged { .. } => Icon::Layer,
        }
    }
}

/// Entrée affichée dans le panneau d'historique : cliquer dessus amène le
/// document à `state_index` (nombre d'actions conservées dans undo_stack).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub state_index: usize,
    pub label: String,
    pub icon: Icon,
    pub is_redo: bool,
}

impl Canvas {
    /// Liste les `limit` dernières actions dans l'ordre chronologique.
    ///
    /// Les états sont calculés directement depuis les piles : un undo/redo
    /// externe est donc immédiatement reflété, sans état UI mis en cache.
    pub fn history_entries(&self, limit: usize) -> Vec<HistoryEntry> {
        let undo_len = self.undo_stack.len();
        let redo_len = self.redo_stack.len();
        let total = undo_len + redo_len;
        let start = total.saturating_sub(limit);
        (start..total)
            .filter_map(|state_index| {
                if state_index < undo_len {
                    let action = self.undo_stack.get(state_index)?;
                    Some(HistoryEntry {
                        state_index: state_index + 1,
                        label: action.label(),
                        icon: action.icon(),
                        is_redo: false,
                    })
                } else {
                    let offset = state_index - undo_len;
                    let action = self.redo_stack.get(redo_len - offset - 1)?;
                    Some(HistoryEntry {
                        state_index: state_index + 1,
                        label: action.label(),
                        icon: action.icon(),
                        is_redo: true,
                    })
                }
            })
            .collect()
    }
}
