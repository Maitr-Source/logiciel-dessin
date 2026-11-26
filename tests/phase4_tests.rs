//! PHASE 4 : autosave incrémental non bloquant et historique visible avec saut d'état.

mod common;

use logiciel_dessin::app::{
    AutosaveFingerprint, AutosavePhase, AutosaveSession, AutosaveState, DrawingApp,
};
use logiciel_dessin::canvas::{Canvas, DirtyRect, UndoAction};
use logiciel_dessin::icons::Icon;
use logiciel_dessin::layer::BlendMode;
use logiciel_dessin::project::{self, AgdLayer, AgdProject};

#[test]
fn autosave_state_machine_start_resume_and_cancel() {
    let mut state = AutosaveState::start(3);
    assert_eq!(state.phase, AutosavePhase::ReadingLayer(0));
    assert_eq!(state.current_layer(), Some(0));
    assert!(state.is_active());

    // Une couche traitée par frame, puis écriture sur une frame distincte.
    state.layer_committed();
    assert_eq!(state.phase, AutosavePhase::ReadingLayer(1));
    state.layer_committed();
    assert_eq!(state.phase, AutosavePhase::ReadingLayer(2));
    state.layer_committed();
    assert_eq!(state.phase, AutosavePhase::Writing);
    assert_eq!(state.current_layer(), None);
    state.finish();
    assert_eq!(state.phase, AutosavePhase::Completed);
    assert!(!state.is_active());

    let mut cancelled = AutosaveState::start(2);
    cancelled.cancel();
    assert_eq!(cancelled, AutosaveState::idle());

    let mut failed = AutosaveState::start(1);
    failed.fail();
    assert_eq!(failed.phase, AutosavePhase::Failed);
}

#[test]
fn autosave_session_is_cancelled_when_document_changes() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("Aucun adaptateur WGPU disponible en CI, test GPU passé");
        return;
    };
    let mut app = DrawingApp::new(device, queue, 32, 32);
    let fingerprint: AutosaveFingerprint = app.autosave_fingerprint();

    // Session en attente d'une lecture : aucune écriture ne doit avoir lieu.
    app.autosave_session = Some(AutosaveSession {
        state: AutosaveState::start(app.canvas.layers.len()),
        fingerprint,
        target: std::env::temp_dir().join(format!("phase4_unused_{}.agd", std::process::id())),
        project: AgdProject {
            width: 32,
            height: 32,
            layers: Vec::new(),
        },
        read: None,
    });

    app.canvas.active_layer = 0; // modification du document pendant la sauvegarde
    app.tick_autosave(device, queue);

    assert!(app.autosave_session.is_none());
    assert!(app.autosave_error.is_some());
}

#[test]
fn autosave_truncated_file_is_not_recoverable() {
    let dir = std::env::temp_dir().join(format!("phase4_autosave_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let project_path = dir.join("work.agd");
    let autosave = project::autosave_path_for(Some(&project_path));
    assert_eq!(autosave, dir.join(project::AUTOSAVE_FILE_NAME));

    let small = AgdProject {
        width: 2,
        height: 2,
        layers: vec![AgdLayer {
            name: "Test".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: vec![255; 16],
            mask: Some(vec![255; 4]),
        }],
    };
    project::save_to_path(&small, &project_path).expect("projet de référence");

    // Écriture interrompue : l'en-tête est valide mais le flux est tronqué.
    std::fs::write(&autosave, b"AGD1\x02\x00\x00\x00").expect("autosave tronqué");
    assert!(project::detect_autosave(Some(&project_path)).is_none());

    std::thread::sleep(std::time::Duration::from_millis(20));
    project::save_to_path(&small, &autosave).expect("autosave atomique");
    let found = project::detect_autosave(Some(&project_path)).expect("autosave récupérable");
    assert_eq!(found.path, autosave);
    assert_eq!(found.project_path.as_deref(), Some(project_path.as_path()));

    let _ = std::fs::remove_file(&autosave);
    let _ = std::fs::remove_file(&project_path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn autosave_agd_roundtrip_preserves_clipping_and_mask() {
    let mask = vec![255, 0, 128, 255];
    let project = AgdProject {
        width: 2,
        height: 2,
        layers: vec![
            AgdLayer {
                name: "Fond".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: 0,
                pixels: vec![255; 16],
                mask: None,
            },
            AgdLayer {
                name: "Dessin écrêté".to_string(),
                visible: true,
                opacity: 0.5,
                blend_mode: BlendMode::Multiply as u32,
                pixels: (0..16).map(|v| v * 16).collect(),
                mask: Some(mask.clone()),
            }
            .with_clipping(true),
        ],
    };

    let bytes = project::save_agd(&project).expect("save_agd");
    let loaded = project::load_agd(&bytes).expect("load_agd");
    assert_eq!(loaded, project);
    assert!(loaded.layers[1].clipping());
    assert_eq!(loaded.layers[1].blend_mode_id(), BlendMode::Multiply as u32);
    assert_eq!(loaded.layers[1].mask, Some(mask));
}

#[test]
fn undo_actions_have_labels_and_icons() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("Aucun adaptateur WGPU disponible en CI, test GPU passé");
        return;
    };
    let mut canvas = Canvas::new(device, queue, 8, 8);
    let removed = canvas.layers.pop().expect("calque à retirer");
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Phase4 Label Test Texture"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let rect = DirtyRect::new(0, 0, 1, 1);

    let actions = [
        UndoAction::PaintStroke {
            layer_idx: 0,
            dirty_rect: rect,
            sub_texture: texture.clone(),
        },
        UndoAction::MaskStroke {
            layer_idx: 0,
            dirty_rect: rect,
            sub_texture: texture.clone(),
            sub_cpu: vec![255],
        },
        UndoAction::LayerAdded { layer_idx: 1 },
        UndoAction::LayerRemoved {
            layer_idx: 1,
            saved_layer: Box::new(removed),
        },
        UndoAction::LayerOpacityChanged {
            layer_idx: 1,
            old_opacity: 1.0,
            new_opacity: 0.5,
        },
        UndoAction::LayerOrderChanged {
            from_idx: 1,
            to_idx: 2,
        },
        UndoAction::LayerBlendModeChanged {
            layer_idx: 1,
            old_mode: BlendMode::Normal,
            new_mode: BlendMode::Multiply,
        },
        UndoAction::LayerClippingChanged {
            layer_idx: 1,
            old_clipping: false,
            new_clipping: true,
        },
        UndoAction::LayerVisibilityChanged {
            layer_idx: 1,
            old_visible: true,
            new_visible: false,
        },
        UndoAction::LayerCleared {
            layer_idx: 1,
            saved_texture: texture,
        },
    ];

    let labels: Vec<String> = actions.iter().map(UndoAction::label).collect();
    assert!(labels.iter().all(|label| !label.is_empty()));
    assert_eq!(labels[0], "Tracé - calque 1");
    assert_eq!(labels[1], "Masque - calque 1");
    assert_eq!(labels[7], "Écrêtage activé");
    assert_eq!(labels[8], "Calque masqué");

    let icons: Vec<Icon> = actions.iter().map(UndoAction::icon).collect();
    assert_eq!(icons[0], Icon::Brush);
    assert_eq!(icons[1], Icon::Eraser);
    assert_eq!(icons[3], Icon::DeleteLayer);
    assert_eq!(icons[9], Icon::ClearLayer);
}

#[test]
fn history_entries_reflect_external_undo_redo_and_support_jumps() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("Aucun adaptateur WGPU disponible en CI, test GPU passé");
        return;
    };
    let mut canvas = Canvas::new(device, queue, 8, 8);
    let first = canvas.add_layer(device, queue, "A".to_string());
    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: first });
    let second = canvas.add_layer(device, queue, "B".to_string());
    canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: second });

    assert_eq!(canvas.history_state_count(), 2);
    assert_eq!(canvas.history_current_index(), 2);
    let entries = canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].state_index, 1);
    assert_eq!(entries[1].state_index, 2);
    assert!(entries.iter().all(|entry| !entry.is_redo));

    // Saut vers l'arrière : deux actions annulées en une seule opération.
    assert!(canvas.jump_to_history_state(device, queue, 0));
    assert_eq!(canvas.history_current_index(), 0);
    assert_eq!(canvas.layers.len(), 2);
    let redo_entries = canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
    assert_eq!(redo_entries.len(), 2);
    assert!(redo_entries.iter().all(|entry| entry.is_redo));

    // Saut vers l'avant, puis undo externe : l'affichage suit les piles.
    assert!(canvas.jump_to_history_state(device, queue, 2));
    assert_eq!(canvas.layers.len(), 4);
    assert!(canvas.undo(device, queue));
    assert_eq!(canvas.history_current_index(), 1);
    let mixed = canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
    assert!(!mixed[0].is_redo);
    assert!(mixed[1].is_redo);
    assert!(canvas.jump_to_history_state(device, queue, 2));
    assert_eq!(canvas.layers.len(), 4);
}

#[test]
fn history_panel_is_bounded_to_last_hundred_actions() {
    let Some((device, queue)) = common::get_headless_gpu() else {
        eprintln!("Aucun adaptateur WGPU disponible en CI, test GPU passé");
        return;
    };
    let mut canvas = Canvas::new(device, queue, 8, 8);
    for i in 0..(Canvas::MAX_UNDO_ACTIONS + 5) {
        let idx = canvas.add_layer(device, queue, format!("Calque {i}"));
        canvas.push_undo_action(UndoAction::LayerAdded { layer_idx: idx });
    }
    assert_eq!(canvas.undo_stack.len(), Canvas::MAX_UNDO_ACTIONS);
    let entries = canvas.history_entries(Canvas::MAX_UNDO_ACTIONS);
    assert_eq!(entries.len(), Canvas::MAX_UNDO_ACTIONS);
    assert_eq!(entries[0].state_index, 1);
    assert_eq!(
        entries.last().expect("entrées").state_index,
        Canvas::MAX_UNDO_ACTIONS
    );
}
