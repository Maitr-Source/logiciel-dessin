use logiciel_dessin::brush;

use brush::*;
use std::f32::consts::FRAC_PI_2;

#[test]
fn test_dab_instance_memory_layout() {
    assert_eq!(
        std::mem::size_of::<DabInstance>(),
        64,
        "DabInstance doit mesurer exactement 64 octets alignés pour WebGPU/Vulkan/DX12"
    );
    assert_eq!(std::mem::align_of::<DabInstance>(), 4);

    // Vérification des offsets spécifiques
    let dab = DabInstance {
        position: [12.0, 34.0],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 0.5, 0.25, 0.9],
        angle: 1.57,
        brush_type: 2,
        tilt: [0.3, -0.4],
        erase: 0,
        _pad: [0, 0, 0],
    };

    let bytes = bytemuck::bytes_of(&dab);
    assert_eq!(bytes.len(), 64);
}

#[test]
fn test_catmull_rom_endpoints() {
    let p0 = [10.0, 20.0];
    let p1 = [30.0, 50.0];
    let p2 = [70.0, 90.0];
    let p3 = [100.0, 120.0];

    // Vérification rigoureuse : C(0.0) == P1 et C(1.0) == P2
    let c_start = catmull_rom(p0, p1, p2, p3, 0.0);
    let c_end = catmull_rom(p0, p1, p2, p3, 1.0);

    assert!(
        (c_start[0] - p1[0]).abs() < 1e-5,
        "C(0.0).x ({}) doit valoir P1.x ({})",
        c_start[0],
        p1[0]
    );
    assert!(
        (c_start[1] - p1[1]).abs() < 1e-5,
        "C(0.0).y ({}) doit valoir P1.y ({})",
        c_start[1],
        p1[1]
    );
    assert!(
        (c_end[0] - p2[0]).abs() < 1e-5,
        "C(1.0).x ({}) doit valoir P2.x ({})",
        c_end[0],
        p2[0]
    );
    assert!(
        (c_end[1] - p2[1]).abs() < 1e-5,
        "C(1.0).y ({}) doit valoir P2.y ({})",
        c_end[1],
        p2[1]
    );
}

#[test]
fn test_catmull_rom_tangents() {
    // 1. Trajectoire purement horizontale vers la droite : (0, 0) -> (100, 0)
    let p0 = [0.0, 0.0];
    let p1 = [0.0, 0.0];
    let p2 = [100.0, 0.0];
    let p3 = [100.0, 0.0];

    for step in 1..=10 {
        let t = step as f32 / 10.0;
        let deriv = catmull_rom_derivative(p0, p1, p2, p3, t);
        let theta = deriv[1].atan2(deriv[0]);
        assert!(
            theta.abs() < 1e-4,
            "L'angle theta le long de l'axe X doit valoir 0.0 rad, obtenu {}",
            theta
        );
    }

    // 2. Trajectoire purement verticale vers le bas : (0, 0) -> (0, 100)
    let p0 = [0.0, 0.0];
    let p1 = [0.0, 0.0];
    let p2 = [0.0, 100.0];
    let p3 = [0.0, 100.0];

    for step in 1..=10 {
        let t = step as f32 / 10.0;
        let deriv = catmull_rom_derivative(p0, p1, p2, p3, t);
        let theta = deriv[1].atan2(deriv[0]);
        let diff = (theta - FRAC_PI_2).abs();
        assert!(
            diff < 1e-4,
            "L'angle theta le long de l'axe Y doit valoir PI/2, obtenu {}",
            theta
        );
    }

    // 3. Vitesse quasi-nulle : maintien du dernier angle connu
    let mut interp = StrokeInterpolator::new();
    let settings = BrushSettings {
        stabilization: 0.0,
        ..Default::default()
    };

    let p_start = StrokePoint::new(0.0, 0.0, 1.0);
    interp.start(p_start, &settings);
    interp.set_last_angle(0.785); // 45 deg

    // Micro-mouvement < 0.0001
    let p_micro = StrokePoint::new(0.000001, 0.000001, 1.0);
    let dabs = interp.push_point(p_micro, &settings);
    assert!(
        dabs.is_empty(),
        "Mouvement sous le seuil ne doit générer aucun dab saccadé"
    );
    assert_eq!(
        interp.last_angle(),
        0.785,
        "Le dernier angle doit être préservé"
    );
}

#[test]
fn test_stabilization_filter() {
    let mut interp = StrokeInterpolator::new();

    // 1. Stabilization = 0.0 : réponse immédiate 1:1 sans aucune latence
    let p_direct = interp.filter_position([15.0, 25.0], 0.0);
    assert_eq!(
        p_direct,
        [15.0, 25.0],
        "A 0% de stabilisation, la position cible doit être rendue immédiatement 1:1"
    );

    // 2. Stabilization = 0.5 : avec P0=(0, 0) et cible=(10, 20), premier pas = exactement (5, 10)
    let mut interp_half = StrokeInterpolator::new();
    let _ = interp_half.filter_position([0.0, 0.0], 0.0);
    let p_step1 = interp_half.filter_position([10.0, 20.0], 0.5);
    assert!(
        (p_step1[0] - 5.0).abs() < 1e-5,
        "Premier pas filtre x doit valoir 5.0, obtenu {}",
        p_step1[0]
    );
    assert!(
        (p_step1[1] - 10.0).abs() < 1e-5,
        "Premier pas filtre y doit valoir 10.0, obtenu {}",
        p_step1[1]
    );

    // 3. Convergence asymptotique vers la cible sans dépassement (overshoot) ni oscillation
    let mut p_curr = p_step1;
    for _ in 0..60 {
        p_curr = interp_half.filter_position([10.0, 20.0], 0.5);
    }
    assert!(
        (p_curr[0] - 10.0).abs() < 1e-4,
        "Convergence x incomplète : {}",
        p_curr[0]
    );
    assert!(
        (p_curr[1] - 20.0).abs() < 1e-4,
        "Convergence y incomplète : {}",
        p_curr[1]
    );

    // 4. Stabilization = 1.0 (100%) : borne de sécurité à 0.02 (pas de blocage du tracé)
    let mut interp_full = StrokeInterpolator::new();
    let _ = interp_full.filter_position([0.0, 0.0], 0.0);
    let p_step_full = interp_full.filter_position([100.0, 100.0], 1.0);
    assert!(
        p_step_full[0] > 0.5,
        "A 100% de stabilisation, le filtre doit continuer d'avancer doucement (non nul)"
    );
}

#[test]
fn test_dab_spacing_preservation() {
    let mut interp = StrokeInterpolator::new();
    let settings = BrushSettings {
        size: 20.0,
        spacing: 0.10, // step = 20 * 0.10 = 2.0 px
        stabilization: 0.0,
        ..Default::default()
    };

    let p0 = StrokePoint::new(0.0, 0.0, 1.0);
    let mut dabs = interp.start(p0, &settings);
    assert_eq!(
        dabs.len(),
        1,
        "start() doit émettre exactement 1 dab initial"
    );

    let p1 = StrokePoint::new(100.0, 0.0, 1.0);
    let seg_dabs = interp.push_point(p1, &settings);
    dabs.extend(seg_dabs);

    // Distance = 100.0, step = 2.0 -> 50 dabs sur le segment + 1 initial = 51 dabs
    let expected = (100.0 / 2.0) as usize + 1;
    assert_eq!(
        dabs.len(),
        expected,
        "Nombre de dabs incorrect : attendu {}, obtenu {}",
        expected,
        dabs.len()
    );

    // Vérification de la régularité du pas entre chaque dab consécutif
    for i in 1..dabs.len() {
        let dx = dabs[i].position[0] - dabs[i - 1].position[0];
        let dy = dabs[i].position[1] - dabs[i - 1].position[1];
        let dist = (dx * dx + dy * dy).sqrt();
        assert!(
            (dist - 2.0).abs() < 0.15,
            "Espacement irrégulier entre dabs {} et {} : dist = {}",
            i - 1,
            i,
            dist
        );
    }
}

#[test]
fn test_texture_atlas_generation() {
    let atlas = generate_brush_atlas_data();
    let expected_len = (BRUSH_ATLAS_LAYERS * BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize;
    assert_eq!(
        atlas.len(),
        expected_len,
        "Taille mémoire du tampon d'atlas incorrecte"
    );

    let w = BRUSH_ATLAS_WIDTH as usize;
    let h = BRUSH_ATLAS_HEIGHT as usize;
    let layer_size = w * h;

    for layer in 0..BRUSH_ATLAS_LAYERS as usize {
        let offset = layer * layer_size;
        let layer_slice = &atlas[offset..offset + layer_size];

        // 1. Pixel central (128, 128) non nul (opacité > 0.5 soit > 128)
        let center_pixel = layer_slice[128 * w + 128];
        assert!(
            center_pixel > 128,
            "Couche {} : le pixel central doit être > 128, trouvé {}",
            layer,
            center_pixel
        );

        // 2. Bords extérieurs strictement nuls (0, y), (255, y), (x, 0), (x, 255)
        for y in 0..h {
            assert_eq!(
                layer_slice[y * w],
                0,
                "Couche {} : bord gauche non nul à y={}",
                layer,
                y
            );
            assert_eq!(
                layer_slice[y * w + (w - 1)],
                0,
                "Couche {} : bord droit non nul à y={}",
                layer,
                y
            );
        }
        for x in 0..w {
            assert_eq!(
                layer_slice[x], 0,
                "Couche {} : bord haut non nul à x={}",
                layer, x
            );
            assert_eq!(
                layer_slice[(h - 1) * w + x],
                0,
                "Couche {} : bord bas non nul à x={}",
                layer,
                x
            );
        }
    }
}

#[test]
fn test_stroke_interpolator_non_finite_coordinates_recovery() {
    let mut interp = StrokeInterpolator::new();
    let settings = BrushSettings {
        size: 20.0,
        spacing: 0.10, // step = 2.0 px
        stabilization: 0.0,
        ..BrushSettings::default()
    };

    // 1. Initial push with non-finite points (NaN, +Inf, -Inf) must not panic and produce 0 dabs
    let nan_start = StrokePoint::new(f32::NAN, f32::NAN, 1.0);
    let dabs_nan0 = interp.push_point(nan_start, &settings);
    assert!(
        dabs_nan0.is_empty(),
        "NaN initial point must return empty dabs"
    );

    let inf_start = StrokePoint::new(f32::INFINITY, 0.0, 1.0);
    let dabs_inf0 = interp.push_point(inf_start, &settings);
    assert!(
        dabs_inf0.is_empty(),
        "Infinity initial point must return empty dabs"
    );

    let neg_inf_start = StrokePoint::new(0.0, f32::NEG_INFINITY, 1.0);
    let dabs_neginf0 = interp.push_point(neg_inf_start, &settings);
    assert!(
        dabs_neginf0.is_empty(),
        "-Infinity initial point must return empty dabs"
    );

    // 2. Recovery: starting a stroke with valid point after non-finite points
    let p0 = StrokePoint::new(0.0, 0.0, 1.0);
    let dabs_start = interp.push_point(p0, &settings);
    assert_eq!(
        dabs_start.len(),
        1,
        "First valid point should initialize stroke and emit 1 dab"
    );

    // 3. Interleaving non-finite points mid-stroke must not corrupt state
    let nan_mid = StrokePoint::new(f32::NAN, 50.0, 1.0);
    let dabs_nan_mid = interp.push_point(nan_mid, &settings);
    assert!(
        dabs_nan_mid.is_empty(),
        "Mid-stroke NaN point must return empty dabs without corrupting state"
    );

    let inf_mid = StrokePoint::new(50.0, f32::INFINITY, 1.0);
    let dabs_inf_mid = interp.push_point(inf_mid, &settings);
    assert!(
        dabs_inf_mid.is_empty(),
        "Mid-stroke Infinity point must return empty dabs without corrupting state"
    );

    // 4. Subsequent valid point pushes normally from p0 (0,0) to p1 (100,0)
    let p1 = StrokePoint::new(100.0, 0.0, 1.0);
    let dabs_valid = interp.push_point(p1, &settings);
    assert!(
        !dabs_valid.is_empty(),
        "Subsequent valid point must generate dabs normally"
    );
    // With step = 2.0 over distance 100.0, expect 50 dabs
    assert_eq!(
        dabs_valid.len(),
        50,
        "Expected 50 dabs over 100px with step 2.0"
    );

    // All dabs should have finite coordinates
    for dab in &dabs_valid {
        assert!(dab.position[0].is_finite());
        assert!(dab.position[1].is_finite());
    }
}

#[test]
fn test_inkpen_preset_properties() {
    let mut settings = BrushSettings::default();
    BrushType::InkPen.apply_preset(&mut settings);

    assert_eq!(
        settings.hardness, 1.0,
        "InkPen preset must have hardness 1.0 for sharp, crisp contours"
    );
    assert_eq!(settings.opacity, 1.0);
    assert_eq!(settings.spacing, 0.025);
    assert!(settings.pressure_size);
    assert!(!settings.pressure_opacity);
}

#[test]
fn test_inkpen_make_dab_hardness_range() {
    let mut settings = BrushSettings::default();
    BrushType::InkPen.apply_preset(&mut settings);

    let pt = StrokePoint::new(10.0, 20.0, 1.0);
    let dab = StrokeInterpolator::make_dab(&pt, &settings, 0.0);
    assert_eq!(
        dab.hardness, 1.0,
        "make_dab must preserve hardness = 1.0 without truncating to 0.999"
    );

    // Over-clamping test
    settings.hardness = 1.5;
    let dab_over = StrokeInterpolator::make_dab(&pt, &settings, 0.0);
    assert_eq!(
        dab_over.hardness, 1.0,
        "make_dab must clamp hardness <= 1.0"
    );

    // Under-clamping test
    settings.hardness = -0.5;
    let dab_under = StrokeInterpolator::make_dab(&pt, &settings, 0.0);
    assert_eq!(
        dab_under.hardness, 0.0,
        "make_dab must clamp hardness >= 0.0"
    );
}

#[test]
fn test_inkpen_mask_binarization() {
    let layer2 = generate_brush_mask_layer(2);
    let expected_len = (BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize;
    assert_eq!(layer2.len(), expected_len);

    let mut count_zero = 0usize;
    let mut count_255 = 0usize;

    for (idx, &val) in layer2.iter().enumerate() {
        assert!(
            val == 0 || val == 255,
            "InkPen mask (layer 2) must be strictly binarized: found value {} at index {}",
            val,
            idx
        );
        if val == 0 {
            count_zero += 1;
        } else {
            count_255 += 1;
        }
    }

    assert!(
        count_255 > 0,
        "InkPen mask must contain non-zero pixels (chisel stamp body)"
    );
    assert!(
        count_zero > 0,
        "InkPen mask must contain zero pixels outside chisel contour"
    );

    // Center pixel check
    let w = BRUSH_ATLAS_WIDTH as usize;
    let center_val = layer2[128 * w + 128];
    assert_eq!(
        center_val, 255,
        "Center pixel of InkPen mask must be fully opaque (255)"
    );
}

#[test]
fn test_atlas_layer2_binarization() {
    let atlas = generate_brush_atlas_data();
    let layer_size = (BRUSH_ATLAS_WIDTH * BRUSH_ATLAS_HEIGHT) as usize;
    let offset = 2 * layer_size;
    let layer2 = &atlas[offset..offset + layer_size];

    for (idx, &val) in layer2.iter().enumerate() {
        assert!(
            val == 0 || val == 255,
            "Layer 2 in atlas must be strictly 0 or 255, found {} at index {}",
            val,
            idx
        );
    }
}
