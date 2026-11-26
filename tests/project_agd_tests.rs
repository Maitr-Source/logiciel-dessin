//! Tests unitaires et d'intégration pour Milestone 4 : Format de Projet Multi-Calques (.agd) (R6)
//! Command: cargo test --test project_agd_tests

#![allow(dead_code, unused_imports)]

use logiciel_dessin::{brush, canvas, layer, project, selection, transform};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use layer::BlendMode;
use project::{
    AGD_MAGIC, AGD_VERSION, AgdLayer, AgdMetadata, AgdProject, MAX_RECENT_PROJECTS,
    RecentProjectsStore, load_agd, load_from_path, read_project_metadata, save_agd, save_to_path,
};
use std::io::Write;

// =========================================================================
// 1. Tests de constantes et spécification d'en-tête
// =========================================================================

#[test]
fn test_agd_magic_and_version_constants() {
    assert_eq!(
        AGD_MAGIC, b"AGD1",
        "Le magic doit être exactement b\"AGD1\""
    );
    assert_eq!(AGD_VERSION, 2, "Le format courant doit être la v2");
}

// =========================================================================
// 2. Tests de sérialisation et désérialisation (Roundtrip)
// =========================================================================

#[test]
fn test_agd_roundtrip_single_layer() {
    let width = 64u32;
    let height = 64u32;
    let pixel_count = (width * height * 4) as usize;

    let mut pixels = Vec::with_capacity(pixel_count);
    for i in 0..(width * height) {
        pixels.push((i % 256) as u8); // R
        pixels.push(((i * 2) % 256) as u8); // G
        pixels.push(((i * 3) % 256) as u8); // B
        pixels.push(255); // A
    }

    let project = AgdProject {
        width,
        height,
        layers: vec![AgdLayer {
            name: "Calque Unique".to_string(),
            visible: true,
            opacity: 0.85,
            blend_mode: 1, // Multiply
            pixels: pixels.clone(),
            mask: None,
        }],
    };

    let bytes = save_agd(&project).expect("sérialisation");
    assert!(!bytes.is_empty());
    assert_eq!(&bytes[0..4], AGD_MAGIC);

    let loaded = load_agd(&bytes).expect("Chargement réussi");
    assert_eq!(loaded.width, width);
    assert_eq!(loaded.height, height);
    assert_eq!(loaded.layers.len(), 1);

    let layer = &loaded.layers[0];
    assert_eq!(layer.name, "Calque Unique");
    assert!(layer.visible);
    assert!((layer.opacity - 0.85).abs() < 1e-5);
    assert_eq!(layer.blend_mode, 1);
    assert_eq!(layer.pixels, pixels);
}

#[test]
fn test_agd_roundtrip_multi_layer() {
    let width = 128u32;
    let height = 128u32;
    let pixel_count = (width * height * 4) as usize;

    let layer1_pixels = vec![255u8; pixel_count];
    let layer2_pixels = vec![128u8; pixel_count];
    let layer3_pixels = vec![42u8; pixel_count];

    let project = AgdProject {
        width,
        height,
        layers: vec![
            AgdLayer {
                name: "Fond Blanc".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: 0, // Normal
                pixels: layer1_pixels.clone(),
                mask: None,
            },
            AgdLayer {
                name: "Esquisse".to_string(),
                visible: true,
                opacity: 0.75,
                blend_mode: 1, // Multiply
                pixels: layer2_pixels.clone(),
                mask: None,
            },
            AgdLayer {
                name: "Ombrage Inactif".to_string(),
                visible: false,
                opacity: 0.40,
                blend_mode: 3, // Overlay
                pixels: layer3_pixels.clone(),
                mask: None,
            },
        ],
    };

    let bytes = save_agd(&project).expect("sérialisation");
    let loaded = load_agd(&bytes).expect("Désérialisation multi-calques réussie");

    assert_eq!(loaded.width, width);
    assert_eq!(loaded.height, height);
    assert_eq!(loaded.layers.len(), 3);

    // Vérification du calque 1
    assert_eq!(loaded.layers[0].name, "Fond Blanc");
    assert!(loaded.layers[0].visible);
    assert!((loaded.layers[0].opacity - 1.0).abs() < 1e-5);
    assert_eq!(loaded.layers[0].blend_mode, 0);
    assert_eq!(loaded.layers[0].pixels, layer1_pixels);

    // Vérification du calque 2
    assert_eq!(loaded.layers[1].name, "Esquisse");
    assert!(loaded.layers[1].visible);
    assert!((loaded.layers[1].opacity - 0.75).abs() < 1e-5);
    assert_eq!(loaded.layers[1].blend_mode, 1);
    assert_eq!(loaded.layers[1].pixels, layer2_pixels);

    // Vérification du calque 3
    assert_eq!(loaded.layers[2].name, "Ombrage Inactif");
    assert!(!loaded.layers[2].visible);
    assert!((loaded.layers[2].opacity - 0.40).abs() < 1e-5);
    assert_eq!(loaded.layers[2].blend_mode, 3);
    assert_eq!(loaded.layers[2].pixels, layer3_pixels);
}

#[test]
fn test_agd_zlib_compression_efficiency() {
    let width = 256u32;
    let height = 256u32;
    let raw_size = (width * height * 4) as usize; // 262 144 octets
    let uniform_pixels = vec![200u8; raw_size];

    let project = AgdProject {
        width,
        height,
        layers: vec![AgdLayer {
            name: "Calque Uniforme".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: uniform_pixels,
            mask: None,
        }],
    };

    let bytes = save_agd(&project).expect("sérialisation");
    // 256KB de pixels uniformes compressés avec zlib doivent faire bien moins de 2KB
    assert!(
        bytes.len() < 2500,
        "La charge compressée ({}) doit être nettement inférieure aux 262KB bruts",
        bytes.len()
    );
}

// =========================================================================
// 3. Tests de cas limites (Corner cases)
// =========================================================================

#[test]
fn test_agd_empty_layers_corner_case() {
    let project = AgdProject {
        width: 100,
        height: 100,
        layers: Vec::new(),
    };

    let bytes = save_agd(&project).expect("sérialisation");
    assert_eq!(bytes.len(), 20, "En-tête seul pour 0 calques = 20 octets");

    let loaded = load_agd(&bytes).expect("0 calques est valide");
    assert_eq!(loaded.width, 100);
    assert_eq!(loaded.height, 100);
    assert_eq!(loaded.layers.len(), 0);
}

#[test]
fn test_agd_large_canvas_dimensions() {
    let project = AgdProject {
        width: 8192,
        height: 4096,
        layers: Vec::new(),
    };

    let bytes = save_agd(&project).expect("sérialisation");
    let loaded = load_agd(&bytes).expect("Dimensions 8192x4096 valides");
    assert_eq!(loaded.width, 8192);
    assert_eq!(loaded.height, 4096);
}

// =========================================================================
// 4. Tests de robustesse et détection de corruption
// =========================================================================

#[test]
fn test_corrupted_magic() {
    // Mauvais magic
    let mut data = b"AGD2".to_vec();
    data.extend_from_slice(&[0u8; 32]);
    let err = load_agd(&data).expect_err("Magic b'AGD2' doit être rejeté");
    assert!(
        err.contains("Signature invalide"),
        "Message attendu : {}",
        err
    );

    // Magic complètement arbitraire
    let data_png = b"\x89PNG\r\n\x1a\n123456789012";
    assert!(load_agd(data_png).is_err());
}

#[test]
fn test_unsupported_version() {
    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&99u32.to_le_bytes()); // Version non supportée
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());

    let err = load_agd(&data).expect_err("Version 99 doit être rejetée");
    assert!(
        err.contains("Version non supportée"),
        "Message attendu : {}",
        err
    );
}

#[test]
fn test_header_too_short() {
    assert!(load_agd(&[]).is_err());
    assert!(load_agd(b"AGD").is_err());
    assert!(load_agd(b"AGD1").is_err());
    assert!(load_agd(&[0u8; 19]).is_err());
}

#[test]
fn test_truncated_stream_at_layer_name() {
    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes()); // 1 calque annoncé
    // Nom longueur 50 octets mais stream arrêté
    data.extend_from_slice(&50u32.to_le_bytes());
    data.extend_from_slice(b"Calque Incomplet");

    let err = load_agd(&data).expect_err("Stream tronqué dans le nom doit échouer");
    assert!(err.contains("tronqué"), "Message attendu : {}", err);
}

#[test]
fn test_truncated_stream_inside_metadata() {
    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&100u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&3u32.to_le_bytes());
    data.extend_from_slice(b"ABC");
    // Manque les 9 octets de métadonnées
    data.push(1); // visible seul

    let err = load_agd(&data).expect_err("Stream tronqué dans les métadonnées");
    assert!(err.contains("tronqué"), "Message attendu : {}", err);
}

#[test]
fn test_truncated_stream_inside_zlib_payload() {
    let project = AgdProject {
        width: 16,
        height: 16,
        layers: vec![AgdLayer {
            name: "L".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: vec![255; 16 * 16 * 4],
            mask: None,
        }],
    };
    let mut bytes = save_agd(&project).expect("sérialisation");
    bytes.truncate(bytes.len() - 15); // Tronquer les derniers octets du payload zlib

    let err = load_agd(&bytes).expect_err("Payload zlib tronqué doit échouer");
    assert!(
        err.contains("tronqué") || err.contains("zlib"),
        "Message attendu : {}",
        err
    );
}

#[test]
fn test_corrupted_zlib_payload() {
    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&10u32.to_le_bytes());
    data.extend_from_slice(&10u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&4u32.to_le_bytes());
    data.extend_from_slice(b"Test");
    data.push(1); // visible
    data.extend_from_slice(&1.0f32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&10u32.to_le_bytes()); // comp_len = 10
    data.extend_from_slice(b"corrompu!!"); // données zlib invalides

    let err = load_agd(&data).expect_err("Données zlib invalides doivent renvoyer Err");
    assert!(err.contains("zlib"), "Message attendu : {}", err);
}

#[test]
fn test_oom_prevention_huge_layer_count() {
    let mut oom_bytes = Vec::new();
    oom_bytes.extend_from_slice(b"AGD1");
    oom_bytes.extend_from_slice(&1u32.to_le_bytes());
    oom_bytes.extend_from_slice(&100u32.to_le_bytes());
    oom_bytes.extend_from_slice(&100u32.to_le_bytes());
    oom_bytes.extend_from_slice(&u32::MAX.to_le_bytes()); // 4.29 milliards de calques annoncés

    let err = load_agd(&oom_bytes).expect_err("Nombre de calques démesuré doit être rejeté");
    assert!(
        err.contains("dépasse la capacité du fichier"),
        "Message attendu : {}",
        err
    );
}

#[test]
fn test_dimension_arithmetic_overflow() {
    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&u32::MAX.to_le_bytes()); // width astronomique
    data.extend_from_slice(&u32::MAX.to_le_bytes()); // height astronomique
    data.extend_from_slice(&1u32.to_le_bytes()); // 1 calque
    data.extend_from_slice(&1u32.to_le_bytes());
    data.push(b'A');
    data.push(1);
    data.extend_from_slice(&1.0f32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());

    // Payload zlib valide pour 0 octets
    let encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    let comp = encoder.finish().unwrap();
    data.extend_from_slice(&(comp.len() as u32).to_le_bytes());
    data.extend_from_slice(&comp);

    let err =
        load_agd(&data).expect_err("Dépassement arithmétique de dimensions doit renvoyer Err");
    assert!(
        err.contains("au-delà de la limite supportée"),
        "Message attendu : {}",
        err
    );
}

#[test]
fn test_decompressed_pixel_size_mismatch() {
    let width = 10u32;
    let height = 10u32;
    let _expected_len = (width * height * 4) as usize; // 400 octets

    // Compresser seulement 100 octets
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&[0u8; 100]).unwrap();
    let comp = encoder.finish().unwrap();

    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes());
    data.push(b'L');
    data.push(1);
    data.extend_from_slice(&1.0f32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&(comp.len() as u32).to_le_bytes());
    data.extend_from_slice(&comp);

    let err = load_agd(&data).expect_err("Taille pixels inattendue");
    assert!(
        err.contains("Taille pixels inattendue"),
        "Message attendu : {}",
        err
    );
}

#[test]
fn test_agd_zero_dimensions_rejected() {
    // 1. width == 0, height == 100
    let mut data_w0 = Vec::new();
    data_w0.extend_from_slice(b"AGD1");
    data_w0.extend_from_slice(&1u32.to_le_bytes());
    data_w0.extend_from_slice(&0u32.to_le_bytes()); // width = 0
    data_w0.extend_from_slice(&100u32.to_le_bytes()); // height = 100
    data_w0.extend_from_slice(&0u32.to_le_bytes()); // layer_count = 0

    let err_w0 = load_agd(&data_w0).expect_err("width == 0 doit être rejeté");
    assert!(
        err_w0.contains("Dimensions de calque invalides"),
        "Message inattendu : {}",
        err_w0
    );

    // 2. width == 100, height == 0
    let mut data_h0 = Vec::new();
    data_h0.extend_from_slice(b"AGD1");
    data_h0.extend_from_slice(&1u32.to_le_bytes());
    data_h0.extend_from_slice(&100u32.to_le_bytes()); // width = 100
    data_h0.extend_from_slice(&0u32.to_le_bytes()); // height = 0
    data_h0.extend_from_slice(&0u32.to_le_bytes()); // layer_count = 0

    let err_h0 = load_agd(&data_h0).expect_err("height == 0 doit être rejeté");
    assert!(
        err_h0.contains("Dimensions de calque invalides"),
        "Message inattendu : {}",
        err_h0
    );

    // 3. width == 0, height == 0
    let mut data_both0 = Vec::new();
    data_both0.extend_from_slice(b"AGD1");
    data_both0.extend_from_slice(&1u32.to_le_bytes());
    data_both0.extend_from_slice(&0u32.to_le_bytes());
    data_both0.extend_from_slice(&0u32.to_le_bytes());
    data_both0.extend_from_slice(&0u32.to_le_bytes());

    let err_both0 = load_agd(&data_both0).expect_err("both dimensions == 0 doit être rejeté");
    assert!(
        err_both0.contains("Dimensions de calque invalides"),
        "Message inattendu : {}",
        err_both0
    );
}

#[test]
fn test_agd_zip_bomb_bounded_rejection() {
    // Declared dimensions 1x1 -> expected_size = 4 bytes
    let width = 1u32;
    let height = 1u32;
    let expected_len = (width * height * 4) as usize; // 4 bytes

    // Create a payload of 100,000 bytes (which compresses very small via zlib)
    let uncompressed_payload = vec![0xABu8; 100_000];
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&uncompressed_payload).unwrap();
    let comp_bomb = encoder.finish().unwrap();

    let mut data = Vec::new();
    data.extend_from_slice(b"AGD1");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&1u32.to_le_bytes()); // 1 layer

    let name = b"ZipBombAttack";
    data.extend_from_slice(&(name.len() as u32).to_le_bytes());
    data.extend_from_slice(name);
    data.push(1); // visible
    data.extend_from_slice(&1.0f32.to_le_bytes());
    data.extend_from_slice(&0u32.to_le_bytes());
    data.extend_from_slice(&(comp_bomb.len() as u32).to_le_bytes());
    data.extend_from_slice(&comp_bomb);

    // Decompression reader is bounded to (expected_size + 1 = 5) bytes,
    // so it must quickly reject with a size mismatch error without allocating 100,000 bytes.
    let err = load_agd(&data).expect_err("Zip bomb payload doit être borné et rejeté");
    assert!(
        err.contains("Taille pixels inattendue"),
        "Message attendu : {}",
        err
    );
    assert!(
        err.contains(&format!("attendu {}", expected_len)),
        "Doit mentionner la taille attendue : {}",
        err
    );
}

// =========================================================================
// 5. Tests de persistance sur disque (save_to_path / load_from_path)
// =========================================================================

#[test]
fn test_file_io_save_and_load_from_path() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_proj_{}.agd", std::process::id()));

    let width = 32u32;
    let height = 32u32;
    let pixels = vec![170u8; (width * height * 4) as usize];

    let project = AgdProject {
        width,
        height,
        layers: vec![AgdLayer {
            name: "Fichier Disque".to_string(),
            visible: true,
            opacity: 0.95,
            blend_mode: 2, // Screen
            pixels: pixels.clone(),
            mask: None,
        }],
    };

    save_to_path(&project, &test_file).expect("Écriture sur disque");
    assert!(test_file.exists());

    let loaded = load_from_path(&test_file).expect("Lecture depuis le disque");
    assert_eq!(loaded.width, width);
    assert_eq!(loaded.height, height);
    assert_eq!(loaded.layers.len(), 1);
    assert_eq!(loaded.layers[0].name, "Fichier Disque");
    assert_eq!(loaded.layers[0].blend_mode, 2);
    assert_eq!(loaded.layers[0].pixels, pixels);

    let _ = std::fs::remove_file(&test_file);
}

// =========================================================================
// 6. Test d'intégration Canvas GPU (si adaptateur disponible)
// =========================================================================

#[test]
fn test_gpu_canvas_save_and_load_agd() {
    let (device, queue) = match pollster::block_on(async {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .ok()?;
        adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()
    }) {
        Some(pair) => pair,
        None => {
            eprintln!("Aucun adaptateur WGPU disponible en CI, test GPU passé");
            return;
        }
    };

    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_gpu_canvas_{}.agd", std::process::id()));

    let mut canvas = canvas::Canvas::new(&device, &queue, 64, 64);
    assert_eq!(canvas.layers.len(), 2);

    // Modifier le calque 1
    canvas.layers[1].set_opacity(&queue, 0.65);
    canvas.layers[1].set_blend_mode(&queue, BlendMode::Multiply);
    let mask: Vec<u8> = (0..(64u32 * 64u32))
        .map(|i| if i % 2 == 0 { 255 } else { 0 })
        .collect();
    canvas
        .set_layer_mask(&device, &queue, 1, mask.clone())
        .expect("set_layer_mask");

    // Sauvegarder via canvas.save_agd
    canvas
        .save_agd(&device, &queue, &test_file)
        .expect("canvas.save_agd réussi");
    assert!(test_file.exists());

    // Créer un nouveau canvas et charger le projet
    let mut reloaded_canvas = canvas::Canvas::new(&device, &queue, 64, 64);
    reloaded_canvas
        .load_agd(&device, &queue, &test_file)
        .expect("reloaded_canvas.load_agd réussi");

    assert_eq!(reloaded_canvas.layers.len(), 2);
    assert_eq!(reloaded_canvas.layers[0].name, "Arrière-plan (Blanc)");
    assert_eq!(reloaded_canvas.layers[1].name, "Calque 1");
    assert!((reloaded_canvas.layers[1].opacity - 0.65).abs() < 1e-5);
    assert_eq!(reloaded_canvas.layers[1].blend_mode, BlendMode::Multiply);
    assert_eq!(reloaded_canvas.layer_mask(1), Some(mask.as_slice()));
    assert!(reloaded_canvas.undo_stack.is_empty());
    assert!(reloaded_canvas.redo_stack.is_empty());

    let _ = std::fs::remove_file(&test_file);
}

// =========================================================================
// 7. Tests pour Milestone 3 : Métadonnées légères et Projets Récents (R6)
// =========================================================================

#[test]
fn test_read_project_metadata_valid_project() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_valid_{}.agd", std::process::id()));

    let width = 1920u32;
    let height = 1080u32;
    let project = AgdProject {
        width,
        height,
        layers: vec![
            AgdLayer {
                name: "Fond".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: 0,
                pixels: vec![255; (width * height * 4) as usize],
                mask: None,
            },
            AgdLayer {
                name: "Lineart".to_string(),
                visible: true,
                opacity: 0.9,
                blend_mode: 1,
                pixels: vec![0; (width * height * 4) as usize],
                mask: None,
            },
            AgdLayer {
                name: "Couleur".to_string(),
                visible: false,
                opacity: 0.5,
                blend_mode: 0,
                pixels: vec![128; (width * height * 4) as usize],
                mask: None,
            },
        ],
    };

    save_to_path(&project, &test_file).expect("Écriture du projet .agd");

    let meta = read_project_metadata(&test_file).expect("Lecture métadonnées réussie");
    assert_eq!(meta.width, 1920);
    assert_eq!(meta.height, 1080);
    assert_eq!(meta.layer_count, 3);
    assert!(meta.file_size_bytes >= 20);
    assert_eq!(meta.path, test_file);
    assert!(meta.modified <= std::time::SystemTime::now());

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_read_project_metadata_truncated_header() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_trunc_{}.agd", std::process::id()));

    // Écrire un fichier de moins de 20 octets (12 octets)
    std::fs::write(&test_file, b"AGD1\x01\x00\x00\x00\x10\x00\x00\x00").unwrap();

    let err =
        read_project_metadata(&test_file).expect_err("En-tête tronqué doit renvoyer une erreur");
    assert!(err.contains("trop court"), "Erreur inattendue : {}", err);

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_read_project_metadata_corrupted_magic() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_bad_magic_{}.agd", std::process::id()));

    // 20 octets avec un magic invalide
    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(b"BAD!");
    std::fs::write(&test_file, header).unwrap();

    let err =
        read_project_metadata(&test_file).expect_err("Magic corrompu doit renvoyer une erreur");
    assert!(
        err.contains("Signature invalide"),
        "Erreur inattendue : {}",
        err
    );

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_read_project_metadata_non_existent_file() {
    let non_existent = std::path::PathBuf::from("unlikely_to_exist_agd_file_987654321.agd");
    let err = read_project_metadata(&non_existent)
        .expect_err("Fichier inexistant doit renvoyer une erreur");
    assert!(
        err.contains("Impossible de lire les métadonnées"),
        "Erreur inattendue : {}",
        err
    );
}

#[test]
fn test_read_project_metadata_unsupported_version() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_bad_ver_{}.agd", std::process::id()));

    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(b"AGD1");
    header[4..8].copy_from_slice(&99u32.to_le_bytes()); // Version non supportée
    header[8..12].copy_from_slice(&100u32.to_le_bytes());
    header[12..16].copy_from_slice(&100u32.to_le_bytes());
    header[16..20].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&test_file, header).unwrap();

    let err = read_project_metadata(&test_file).expect_err("Version 99 doit être rejetée");
    assert!(
        err.contains("Version non supportée"),
        "Erreur inattendue : {}",
        err
    );

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_read_project_metadata_zero_dimensions() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_zero_dim_{}.agd", std::process::id()));

    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(b"AGD1");
    header[4..8].copy_from_slice(&1u32.to_le_bytes());
    header[8..12].copy_from_slice(&0u32.to_le_bytes()); // width 0
    header[12..16].copy_from_slice(&100u32.to_le_bytes());
    header[16..20].copy_from_slice(&0u32.to_le_bytes());
    std::fs::write(&test_file, header).unwrap();

    let err = read_project_metadata(&test_file).expect_err("Width 0 doit renvoyer une erreur");
    assert!(
        err.contains("Dimensions de calque invalides"),
        "Erreur inattendue : {}",
        err
    );

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_read_project_metadata_layer_count_exceeds_capacity() {
    let temp_dir = std::env::temp_dir();
    let test_file = temp_dir.join(format!("test_meta_huge_layers_{}.agd", std::process::id()));

    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(b"AGD1");
    header[4..8].copy_from_slice(&1u32.to_le_bytes());
    header[8..12].copy_from_slice(&100u32.to_le_bytes());
    header[12..16].copy_from_slice(&100u32.to_le_bytes());
    header[16..20].copy_from_slice(&10_000u32.to_le_bytes()); // 10 000 calques pour 20 octets
    std::fs::write(&test_file, header).unwrap();

    let err = read_project_metadata(&test_file)
        .expect_err("Nombre de calques disproportionné doit échouer");
    assert!(
        err.contains("dépasse la capacité du fichier"),
        "Erreur inattendue : {}",
        err
    );

    let _ = std::fs::remove_file(&test_file);
}

#[test]
fn test_recent_projects_store_add_deduplicate_and_mru_order() {
    let temp_dir = std::env::temp_dir();
    let storage_file = temp_dir.join(format!("recents_test_mru_{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&storage_file);

    let mut store = RecentProjectsStore::new_with_path(&storage_file);
    assert_eq!(store.projects.len(), 0);

    let path_a = std::path::PathBuf::from("proj_a.agd");
    let path_b = std::path::PathBuf::from("proj_b.agd");
    let path_c = std::path::PathBuf::from("proj_c.agd");

    store.add(&path_a);
    store.add(&path_b);
    store.add(&path_c);

    // Ordre MRU attendu : le plus récent en premier
    assert_eq!(store.projects.len(), 3);
    assert_eq!(store.projects[0], path_c);
    assert_eq!(store.projects[1], path_b);
    assert_eq!(store.projects[2], path_a);

    // Ré-ajouter path_a : il doit être promu en tête sans duplication
    store.add(&path_a);
    assert_eq!(store.projects.len(), 3);
    assert_eq!(store.projects[0], path_a);
    assert_eq!(store.projects[1], path_c);
    assert_eq!(store.projects[2], path_b);

    // Ré-ajouter path_c : il doit redevenir premier
    store.add(&path_c);
    assert_eq!(store.projects.len(), 3);
    assert_eq!(store.projects[0], path_c);
    assert_eq!(store.projects[1], path_a);
    assert_eq!(store.projects[2], path_b);

    let _ = std::fs::remove_file(&storage_file);
}

#[test]
fn test_recent_projects_store_max_capacity_15() {
    let temp_dir = std::env::temp_dir();
    let storage_file = temp_dir.join(format!("recents_test_cap_{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&storage_file);

    let mut store = RecentProjectsStore::new_with_path(&storage_file);

    // Ajouter 25 projets distincts
    for i in 0..25 {
        let p = std::path::PathBuf::from(format!("project_{:02}.agd", i));
        store.add(&p);
    }

    assert_eq!(store.projects.len(), MAX_RECENT_PROJECTS);
    assert_eq!(store.projects.len(), 15);

    // Le plus récemment ajouté (24) doit être en tête
    assert_eq!(
        store.projects[0],
        std::path::PathBuf::from("project_24.agd")
    );
    // Le 15ème plus récent (10) doit être le dernier conservé
    assert_eq!(
        store.projects[14],
        std::path::PathBuf::from("project_10.agd")
    );

    let _ = std::fs::remove_file(&storage_file);
}

#[test]
fn test_recent_projects_store_save_and_load_roundtrip() {
    let temp_dir = std::env::temp_dir();
    let storage_file = temp_dir.join(format!("recents_test_roundtrip_{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&storage_file);

    // Créer 3 projets .agd valides réels sur disque
    let file1 = temp_dir.join(format!("rt_proj1_{}.agd", std::process::id()));
    let file2 = temp_dir.join(format!("rt_proj2_{}.agd", std::process::id()));
    let file3 = temp_dir.join(format!("rt_proj3_{}.agd", std::process::id()));

    for (f, w, h) in [
        (&file1, 100u32, 100u32),
        (&file2, 200u32, 150u32),
        (&file3, 300u32, 200u32),
    ] {
        let p = AgdProject {
            width: w,
            height: h,
            layers: Vec::new(),
        };
        save_to_path(&p, f).expect("Sauvegarde fichier test");
    }

    let mut store = RecentProjectsStore::new_with_path(&storage_file);
    store.add(&file1);
    store.add(&file2);
    store.add(&file3);

    assert_eq!(store.projects.len(), 3);
    assert!(storage_file.exists());

    // Charger dans un nouveau store depuis le fichier sur disque
    let mut loaded_store = RecentProjectsStore::new_with_path(&storage_file);
    loaded_store.load().expect("Chargement de la persistance");

    assert_eq!(loaded_store.projects.len(), 3);
    // Ordre MRU : file3, file2, file1
    let meta_list = loaded_store.get_metadata_list();
    assert_eq!(meta_list.len(), 3);
    assert_eq!(meta_list[0].width, 300);
    assert_eq!(meta_list[0].height, 200);
    assert_eq!(meta_list[1].width, 200);
    assert_eq!(meta_list[1].height, 150);
    assert_eq!(meta_list[2].width, 100);
    assert_eq!(meta_list[2].height, 100);

    let _ = std::fs::remove_file(&file1);
    let _ = std::fs::remove_file(&file2);
    let _ = std::fs::remove_file(&file3);
    let _ = std::fs::remove_file(&storage_file);
}

#[test]
fn test_recent_projects_store_load_skips_invalid_entries() {
    let temp_dir = std::env::temp_dir();
    let storage_file = temp_dir.join(format!("recents_test_invalid_{}.txt", std::process::id()));

    // 1 fichier valide
    let valid_file = temp_dir.join(format!("valid_proj_{}.agd", std::process::id()));
    let p = AgdProject {
        width: 64,
        height: 64,
        layers: Vec::new(),
    };
    save_to_path(&p, &valid_file).unwrap();

    // 1 fichier corrompu (texte arbitraire)
    let corrupt_file = temp_dir.join(format!("corrupt_proj_{}.agd", std::process::id()));
    std::fs::write(&corrupt_file, b"ceci n'est pas un fichier agd valide").unwrap();

    // Chemin inexistant
    let nonexistent_file = temp_dir.join("fichier_introuvable_xyz.agd");

    // Écrire un fichier recents avec des lignes blanches, inexistantes et corrompues
    let lines = format!(
        "\n   \n{}\n{}\n{}\n\n{}\n",
        valid_file.to_string_lossy(),
        nonexistent_file.to_string_lossy(),
        corrupt_file.to_string_lossy(),
        valid_file.to_string_lossy(), // doublon
    );
    std::fs::write(&storage_file, lines).unwrap();

    let mut store = RecentProjectsStore::new_with_path(&storage_file);
    store.load().expect("Chargement réussi");

    // Seul le fichier valide unique doit être conservé
    assert_eq!(store.projects.len(), 1);
    let meta_list = store.get_metadata_list();
    assert_eq!(meta_list.len(), 1);
    assert_eq!(meta_list[0].width, 64);
    assert_eq!(meta_list[0].height, 64);

    let _ = std::fs::remove_file(&valid_file);
    let _ = std::fs::remove_file(&corrupt_file);
    let _ = std::fs::remove_file(&storage_file);
}

#[test]
fn test_recent_projects_store_default_persistence_path() {
    let path = RecentProjectsStore::default_persistence_path();
    let s = path.to_string_lossy();
    assert!(
        s.ends_with("recents.txt") || s.ends_with(".recent_projects.txt"),
        "Le chemin par défaut doit pointer vers recents.txt : {}",
        s
    );
}

// =========================================================================
// 8. Format .agd v2 : modes W3C 5..=12, écrêtage et compatibilité v1
// =========================================================================

fn little_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// Retire les deux octets v2 (`clipping`, `mask_present`) de chaque calque et
/// réécrit l'en-tête en version 1, afin de tester la compatibilité ascendante.
fn downgrade_v2_to_v1(bytes: &[u8]) -> Vec<u8> {
    assert_eq!(little_u32(bytes, 4), 2);
    let mut out = bytes[..20].to_vec();
    out[4..8].copy_from_slice(&1u32.to_le_bytes());

    let layer_count = little_u32(bytes, 16) as usize;
    let mut cursor = 20;
    for _ in 0..layer_count {
        let name_len = little_u32(bytes, cursor) as usize;
        let comp_len_at = cursor + 4 + name_len + 1 + 4 + 4;
        let comp_len = little_u32(bytes, comp_len_at) as usize;
        let payload_end = comp_len_at + 4 + comp_len;
        out.extend_from_slice(&bytes[cursor..payload_end]);
        cursor = payload_end + 2; // clipping + mask_present
    }
    assert_eq!(cursor, bytes.len());
    out
}

#[test]
fn test_agd_v2_roundtrip_all_w3c_modes_and_clipping() {
    let width = 16u32;
    let height = 16u32;
    let pixels = vec![90u8, 120, 150, 200];
    let mut full_pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        full_pixels.extend_from_slice(&pixels);
    }

    let layers: Vec<AgdLayer> = (0..=12u32)
        .map(|mode| {
            AgdLayer {
                name: format!("Mode {}", mode),
                visible: true,
                opacity: 0.8,
                blend_mode: mode,
                pixels: full_pixels.clone(),
                mask: None,
            }
            .with_clipping(mode >= 5)
        })
        .collect();
    let project = AgdProject {
        width,
        height,
        layers,
    };

    let bytes = save_agd(&project).expect("sérialisation v2");
    assert_eq!(little_u32(&bytes, 4), 2);
    // Dernier calque (Exclusion) : clipping=1 puis masque réservé=0.
    assert_eq!(&bytes[bytes.len() - 2..], &[1, 0]);

    let loaded = load_agd(&bytes).expect("désérialisation v2");
    assert_eq!(loaded.layers.len(), 13);
    for (mode, layer) in loaded.layers.iter().enumerate() {
        assert_eq!(layer.blend_mode_id(), mode as u32);
        assert_eq!(layer.clipping(), mode >= 5);
        assert_eq!(layer.pixels, full_pixels);
        assert!((layer.opacity - 0.8).abs() < 1e-6);
    }

    let temp_dir = std::env::temp_dir();
    let file = temp_dir.join(format!("test_agd_v2_meta_{}.agd", std::process::id()));
    std::fs::write(&file, &bytes).unwrap();
    let meta = read_project_metadata(&file).expect("métadonnées v2");
    assert_eq!(meta.layer_count, 13);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn test_agd_v1_compatibility_defaults_to_no_clipping() {
    let width = 8u32;
    let height = 8u32;
    let pixels = vec![255u8; (width * height * 4) as usize];
    let project = AgdProject {
        width,
        height,
        layers: vec![
            AgdLayer {
                name: "L0".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: 0,
                pixels: pixels.clone(),
                mask: None,
            },
            AgdLayer {
                name: "L1".to_string(),
                visible: true,
                opacity: 0.5,
                blend_mode: 9, // Hard Light
                pixels,
                mask: None,
            }
            .with_clipping(true),
        ],
    };

    let v2 = save_agd(&project).expect("sérialisation v2");
    let v1 = downgrade_v2_to_v1(&v2);
    assert_eq!(little_u32(&v1, 4), 1);

    let loaded = load_agd(&v1).expect("compatibilité v1");
    assert_eq!(loaded.layers.len(), 2);
    assert_eq!(loaded.layers[1].blend_mode_id(), 9);
    assert!(!loaded.layers[0].clipping());
    assert!(!loaded.layers[1].clipping());
    assert!(loaded.layers[1].visible);

    let temp_dir = std::env::temp_dir();
    let file = temp_dir.join(format!("test_agd_v1_meta_{}.agd", std::process::id()));
    std::fs::write(&file, &v1).unwrap();
    let meta = read_project_metadata(&file).expect("métadonnées v1");
    assert_eq!(meta.layer_count, 2);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn test_agd_v2_rejects_invalid_modes_and_flags() {
    let pixels = vec![0u8; 16]; // 2x2 RGBA
    let base = AgdProject {
        width: 2,
        height: 2,
        layers: vec![AgdLayer {
            name: "L".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: pixels.clone(),
            mask: None,
        }],
    };

    let mut bad_save = base.clone();
    bad_save.layers[0].blend_mode = 13;
    assert!(save_agd(&bad_save).is_err());

    let valid = save_agd(&base).expect("sérialisation de référence");
    // 20 en-tête + 4 longueur + 1 nom = 25 ; visible(1)+opacité(4) => mode à 30.
    let blend_at = 20 + 4 + 1 + 1 + 4;
    let mut bad_mode = valid.clone();
    bad_mode[blend_at..blend_at + 4].copy_from_slice(&13u32.to_le_bytes());
    assert!(load_agd(&bad_mode).is_err());

    let mut bad_mask = valid.clone();
    let len = bad_mask.len();
    bad_mask[len - 1] = 1;
    assert!(load_agd(&bad_mask).is_err());

    let mut bad_clipping = valid.clone();
    let len = bad_clipping.len();
    bad_clipping[len - 2] = 2;
    assert!(load_agd(&bad_clipping).is_err());

    // Troncature des deux attributs v2 en fin de flux.
    assert!(load_agd(&valid[..valid.len() - 1]).is_err());
    assert!(load_agd(&valid[..valid.len() - 2]).is_err());
}

#[test]
fn test_agd_v2_mask_roundtrip_with_clipping() {
    let width = 4u32;
    let height = 3u32;
    let pixel_count = (width * height) as usize;
    let pixels: Vec<u8> = (0..pixel_count)
        .flat_map(|i| [i as u8, 40, 80, 255])
        .collect();
    let mask: Vec<u8> = (0..pixel_count).map(|i| (i * 37) as u8).collect();

    let project = AgdProject {
        width,
        height,
        layers: vec![
            AgdLayer {
                name: "Fond".to_string(),
                visible: true,
                opacity: 1.0,
                blend_mode: 0,
                pixels: pixels.clone(),
                mask: None,
            },
            AgdLayer {
                name: "Dessin".to_string(),
                visible: true,
                opacity: 0.75,
                blend_mode: 6, // Soft Light
                pixels,
                mask: Some(mask.clone()),
            }
            .with_clipping(true),
        ],
    };

    let bytes = save_agd(&project).expect("sérialisation avec masque");
    let loaded = load_agd(&bytes).expect("désérialisation avec masque");
    assert_eq!(loaded.layers[0].mask, None);
    assert_eq!(loaded.layers[1].mask.as_deref(), Some(mask.as_slice()));
    assert!(loaded.layers[1].clipping());
    assert_eq!(loaded.layers[1].blend_mode_id(), 6);
}

#[test]
fn test_agd_v2_mask_length_validation_and_truncation() {
    let width = 3u32;
    let height = 2u32;
    let pixels = vec![128u8; (width * height * 4) as usize];
    let mut project = AgdProject {
        width,
        height,
        layers: vec![AgdLayer {
            name: "L".to_string(),
            visible: true,
            opacity: 1.0,
            blend_mode: 0,
            pixels: pixels.clone(),
            mask: Some(vec![255u8; (width * height) as usize]),
        }],
    };

    project.layers[0].mask = Some(vec![255u8; 5]);
    assert!(save_agd(&project).is_err());

    project.layers[0].mask = Some(vec![255u8; (width * height) as usize]);
    let bytes = save_agd(&project).expect("sérialisation valide");
    assert!(load_agd(&bytes[..bytes.len() - 1]).is_err());
}

#[test]
fn test_agd_v2_mask_excessive_compressed_length_rejected() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(AGD_MAGIC);
    bytes.extend_from_slice(&AGD_VERSION.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes()); // longueur du nom
    bytes.push(b'L');
    bytes.push(1); // visible
    bytes.extend_from_slice(&1.0f32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&[0u8; 16]).unwrap();
    let compressed = encoder.finish().unwrap();
    bytes.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&compressed);
    bytes.push(0); // pas d'écrêtage
    bytes.push(1); // masque présent
    bytes.extend_from_slice(&u32::MAX.to_le_bytes()); // longueur impossible

    assert!(
        load_agd(&bytes)
            .unwrap_err()
            .contains("Longueur de masque excessive")
    );
}
