//! PHASE 4 : autosave incrémental non bloquant et historique visible avec saut d'état.

mod common;

use logiciel_dessin::app::{AutosaveFingerprint, AutosavePhase, AutosaveSession, AutosaveState};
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
#[ignore = "GPU headless requis"]
fn autosave_session_is_cancelled_when_document_changes() {
    let (device, queue) = common::require_headless_gpu();
    let (_profile, mut app) = common::app_with_temp_profile(device, queue, 32, 32);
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

    app.canvas.clear_layer_with_undo(device, queue, 0);
    app.tick_autosave(device, queue);

    assert!(app.autosave_session.is_none());
    assert!(app.autosave_error.is_some());
}

#[test]
fn autosave_truncated_file_is_not_recoverable() {
    let profile = common::TempProfile::new();
    let project_path = profile.path().join("work.agd");
    let autosave = project::autosave_path_for(Some(&project_path));
    std::fs::create_dir_all(autosave.parent().unwrap()).unwrap();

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
#[ignore = "GPU headless requis"]
fn undo_actions_have_labels_and_icons() {
    let (device, queue) = common::require_headless_gpu();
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
#[ignore = "GPU headless requis"]
fn history_entries_reflect_external_undo_redo_and_support_jumps() {
    let (device, queue) = common::require_headless_gpu();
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
#[ignore = "GPU headless requis"]
fn history_panel_is_bounded_to_last_hundred_actions() {
    let (device, queue) = common::require_headless_gpu();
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

fn recovery_project(value: u8) -> AgdProject {
    AgdProject {
        width: 2,
        height: 2,
        layers: vec![AgdLayer {
            name: "Dessin".into(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: [value, 0, 0, 255].repeat(4),
            mask: None,
        }],
    }
}

#[test]
fn neighbouring_projects_have_distinct_recovery_files() {
    let profile = common::TempProfile::new();
    let first = profile.path().join("first.agd");
    let second = profile.path().join("second.agd");
    for (path, value) in [(&first, 17), (&second, 231)] {
        project::save_to_path(&recovery_project(0), path).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(
                std::fs::FileTimes::new().set_modified(
                    std::time::SystemTime::now() - std::time::Duration::from_secs(60),
                ),
            )
            .unwrap();
        let backup = project::autosave_path_for(Some(path));
        project::save_to_path(&recovery_project(value), &backup).unwrap();
    }
    for (path, value) in [(&first, 17), (&second, 231)] {
        let info = project::detect_autosave(Some(path)).unwrap();
        assert_eq!(info.project_path.as_ref(), Some(path));
        assert_eq!(
            project::load_from_path(info.path).unwrap().layers[0].pixels[0],
            value
        );
    }
}

#[cfg(windows)]
#[test]
fn locked_destination_preserves_agd_and_layout() {
    use std::os::windows::fs::OpenOptionsExt;
    let profile = common::TempProfile::new();
    let path = profile.path().join("locked.agd");
    project::save_to_path(&recovery_project(17), &path).unwrap();
    let lock_against_replacement = |path: &std::path::Path| {
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(path)
            .unwrap()
    };
    let project_lock = lock_against_replacement(&path);
    assert!(project::save_to_path(&recovery_project(231), &path).is_err());
    assert_eq!(
        project::load_from_path(&path).unwrap().layers[0].pixels[0],
        17
    );
    drop(project_lock);
    project::save_to_path(&recovery_project(231), &path).unwrap();
    assert_eq!(
        project::load_from_path(&path).unwrap().layers[0].pixels[0],
        231
    );

    let layout_path = profile.path().join("layout.txt");
    let layout = logiciel_dessin::ui_layout::DockLayout::default();
    layout.save_to_path(&layout_path).unwrap();
    let original = std::fs::read(&layout_path).unwrap();
    let layout_lock = lock_against_replacement(&layout_path);
    assert!(layout.save_to_path(&layout_path).is_err());
    assert_eq!(std::fs::read(&layout_path).unwrap(), original);
    drop(layout_lock);
    layout.save_to_path(&layout_path).unwrap();
    assert_eq!(std::fs::read_dir(profile.path()).unwrap().count(), 2);
}

#[test]
#[ignore = "GPU headless requis"]
fn dirty_state_survives_history_limit_and_follows_undo_redo() {
    use logiciel_dessin::brush::DabInstance;
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 8, 8);
    for _ in 0..Canvas::MAX_UNDO_ACTIONS {
        assert!(app.canvas.clear_layer_with_undo(device, queue, 1));
    }
    app.save_agd(device, queue, profile.path().join("drawing.agd"));
    assert!(!app.is_dirty());
    app.canvas.select_layer_only(0);
    assert!(!app.is_dirty());
    app.canvas.select_layer_only(1);

    let paint = |app: &mut logiciel_dessin::app::DrawingApp, color| {
        app.canvas.draw_dabs(
            queue,
            device,
            &[DabInstance {
                position: [4.0, 4.0],
                radius: 2.0,
                hardness: 1.0,
                color,
                angle: 0.0,
                brush_type: 0,
                tilt: [0.0; 2],
                erase: 0,
                _pad: [0; 3],
            }],
            false,
        );
        app.canvas.commit_stroke(queue, device);
    };
    paint(&mut app, [1.0, 0.0, 0.0, 1.0]);
    assert_eq!(app.canvas.undo_stack.len(), Canvas::MAX_UNDO_ACTIONS);
    app.request_quit();
    assert!(app.dirty_confirm_open);
    assert!(app.canvas.undo(device, queue));
    assert!(!app.is_dirty());
    assert!(app.canvas.redo(device, queue));
    assert!(app.is_dirty());
    assert!(app.canvas.undo(device, queue));
    paint(&mut app, [0.0, 0.0, 1.0, 1.0]);
    assert!(app.is_dirty());
    assert!(!app.canvas.redo(device, queue));

    app.save_agd(device, queue, profile.path().join("drawing.agd"));
    app.canvas
        .set_layer_mask(device, queue, 1, vec![64; 64])
        .unwrap();
    assert!(app.is_dirty());
    assert!(app.canvas.undo(device, queue));
    assert!(!app.is_dirty());
    assert!(app.canvas.redo(device, queue));
    assert_eq!(app.canvas.layer_mask(1), Some([64; 64].as_slice()));
    assert!(app.is_dirty());
    assert!(app.canvas.undo(device, queue));
    app.canvas.resize_canvas(device, queue, 16, 16);
    assert!(app.is_dirty());
    assert!(app.canvas.undo(device, queue));
    assert!(!app.is_dirty());
}

#[test]
#[ignore = "GPU headless requis"]
fn project_transition_cancels_readback_and_recovery_is_transactional() {
    use logiciel_dessin::app::AutosaveCandidate;
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 8, 8);
    let original = profile.path().join("drawing.agd");
    app.save_agd(device, queue, &original);
    app.canvas.clear_layer_with_undo(device, queue, 1);
    app.autosave_interval = std::time::Duration::ZERO;
    app.tick_autosave(device, queue);
    assert!(app.autosave_session.as_ref().unwrap().read.is_some());

    let autosave_path = project::autosave_path_for(Some(&original));
    let candidate = AutosaveCandidate {
        autosave_path: autosave_path.clone(),
        project_path: Some(original.clone()),
    };
    app.recovery_candidate = Some(candidate);
    app.accept_recovery(device, queue);
    assert_eq!(app.current_project_path.as_ref(), Some(&original));
    assert_eq!(app.canvas.width, 8);
    assert!(app.is_dirty());
    assert!(app.autosave_session.is_some());
    assert!(app.status_message.as_ref().unwrap().0.contains("Erreur"));

    project::save_to_path(&recovery_project(17), &autosave_path).unwrap();
    app.accept_recovery(device, queue);
    assert_eq!(app.current_project_path.as_ref(), Some(&original));
    assert!(app.autosave_session.is_none());
    assert!(app.is_dirty());
    assert_eq!(app.recent_store.projects.len(), 1);
    let inspection = profile.path().join("inspection.agd");
    app.canvas.save_agd(device, queue, &inspection).unwrap();
    assert_eq!(
        project::load_from_path(&inspection).unwrap().layers[0].pixels[0],
        17
    );

    app.canvas.clear_layer_with_undo(device, queue, 0);
    app.tick_autosave(device, queue);
    assert!(app.autosave_session.is_some());
    app.new_project(device, queue, 8, 8);
    assert!(app.current_project_path.is_none());
    assert!(app.autosave_session.is_none());
    assert!(!app.is_dirty());
    assert_eq!(
        project::load_from_path(&autosave_path).unwrap().layers[0].pixels[0],
        17
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn pending_write_is_discarded_after_document_changes() {
    use std::time::{Duration, Instant};

    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 8, 8);
    let path = profile.path().join("drawing.agd");
    app.save_agd(device, queue, &path);
    let target = project::autosave_path_for(Some(&path));
    let old_backup = recovery_project(17);
    project::save_to_path(&old_backup, &target).unwrap();

    app.canvas.clear_layer_with_undo(device, queue, 1);
    app.autosave_session = Some(AutosaveSession {
        state: AutosaveState::start(0),
        fingerprint: app.autosave_fingerprint(),
        target: target.clone(),
        project: recovery_project(42),
        read: None,
    });
    app.tick_autosave(device, queue);
    assert!(app.autosave_in_progress());
    app.new_project(device, queue, 8, 8);

    let deadline = Instant::now() + Duration::from_secs(5);
    while app.autosave_in_progress() && Instant::now() < deadline {
        app.tick_autosave(device, queue);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!app.autosave_in_progress());
    assert_eq!(project::load_from_path(&target).unwrap(), old_backup);
    assert_eq!(
        std::fs::read_dir(target.parent().unwrap()).unwrap().count(),
        1
    );
    assert!(app.autosave_due_at().is_none());
}

#[test]
#[ignore = "GPU headless requis"]
fn drafts_keep_separate_paths_and_legacy_recovery_has_no_attribution() {
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 8, 8);
    app.autosave_interval = std::time::Duration::ZERO;
    let draft_paths: Vec<_> = (0..2)
        .map(|_| {
            app.new_project(device, queue, 8, 8);
            app.canvas.clear_layer_with_undo(device, queue, 1);
            app.tick_autosave(device, queue);
            let path = app.autosave_session.as_ref().unwrap().target.clone();
            for _ in 0..200 {
                app.tick_autosave(device, queue);
                if app.autosave_session.is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(project::load_from_path(&path).is_ok());
            assert!(app.autosave_due_at().is_none());
            path
        })
        .collect();
    assert_ne!(draft_paths[0], draft_paths[1]);
    assert!(draft_paths[0].is_file());
    assert!(draft_paths[1].is_file());

    let named_path = profile.path().join("drawing.agd");
    app.save_agd(device, queue, &named_path);
    assert!(!draft_paths[1].exists());
    let legacy = profile.path().join(project::AUTOSAVE_FILE_NAME);
    std::fs::remove_file(&draft_paths[0]).unwrap();
    project::save_to_path(&recovery_project(231), &legacy).unwrap();
    let mut restarted =
        logiciel_dessin::app::DrawingApp::new_with_profile(device, queue, 8, 8, profile.path());
    assert_eq!(
        restarted
            .recovery_candidate
            .as_ref()
            .unwrap()
            .autosave_path
            .canonicalize()
            .unwrap(),
        legacy.canonicalize().unwrap()
    );
    restarted.accept_recovery(device, queue);
    assert!(restarted.current_project_path.is_none());
    assert!(restarted.is_dirty());
    assert_eq!(restarted.recent_store.projects.len(), 1);
    let inspection = profile.path().join("inspection.agd");
    restarted
        .canvas
        .save_agd(device, queue, &inspection)
        .unwrap();
    assert_eq!(
        project::load_from_path(&inspection).unwrap().layers[0].pixels[0],
        231
    );
}

#[test]
#[ignore = "GPU headless requis"]
fn cancelling_save_as_preserves_original_path_and_saved_state() {
    use logiciel_dessin::shortcuts::{Shortcut, ShortcutAction};
    let (device, queue) = common::require_headless_gpu();
    let (profile, mut app) = common::app_with_temp_profile(device, queue, 8, 8);
    let path = profile.path().join("original.agd");
    app.save_agd(device, queue, &path);
    app.show_welcome_screen = false;
    app.shortcuts
        .set(ShortcutAction::SaveAs, Shortcut::plain("F8"))
        .unwrap();
    let ctx = egui::Context::default();
    let mut frame = |key| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400.0, 900.0),
                )),
                events: vec![egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| app.render_ui(ui, device, queue),
        );
        output.textures_delta.clear();
        (
            app.file_dialog.open,
            app.current_project_path.clone(),
            app.is_dirty(),
        )
    };
    assert_eq!(frame(egui::Key::F8), (true, Some(path.clone()), false));
    assert_eq!(frame(egui::Key::Escape), (false, Some(path.clone()), false));

    // Un répertoire ne peut pas être remplacé par le fichier AGD.
    let blocked = profile.path().join("unwritable.agd");
    std::fs::create_dir(&blocked).unwrap();
    app.canvas.clear_layer_with_undo(device, queue, 1);
    app.save_agd(device, queue, blocked);
    assert_eq!(app.current_project_path, Some(path.clone()));
    assert!(app.is_dirty());
    let new_path = profile.path().join("copy.agd");
    app.save_agd(device, queue, &new_path);
    assert_eq!(app.current_project_path, Some(new_path));
    assert!(!app.is_dirty());
    assert!(path.is_file());
}
