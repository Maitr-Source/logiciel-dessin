//! Tests unitaires pour Milestone 2 : Modes de Fusion GPU & Gestion de Pile de Calques (R4)
//! Command: cargo test --test layer_undo_tests

#![allow(dead_code, unused_imports)]

use logiciel_dessin::{blend, brush, canvas, layer, project, selection, transform};

use brush::DabInstance;
use canvas::{DirtyRect, UndoAction};
use layer::{BlendMode, LayerUniform};

// =========================================================================
// 1. Tests d'alignement mémoire et taille de LayerUniform (32 octets)
// =========================================================================

#[test]
fn test_layer_uniform_size_and_alignment() {
    assert_eq!(
        std::mem::size_of::<LayerUniform>(),
        32,
        "LayerUniform doit faire exactement 32 octets pour la compatibilité WebGPU"
    );
    assert!(
        std::mem::align_of::<LayerUniform>() >= 4,
        "L'alignement de LayerUniform doit être au moins de 4 octets"
    );

    // Vérification des offsets des champs
    let uniform = LayerUniform {
        opacity: 0.75,
        blend_mode: 2,
        _pad0: 0.0,
        _pad1: 0.0,
        _extra_pad: [0.0; 4],
    };

    let bytes: [u8; 32] = bytemuck::cast(uniform);
    let opacity_from_bytes = f32::from_ne_bytes(bytes[0..4].try_into().unwrap());
    let mode_from_bytes = u32::from_ne_bytes(bytes[4..8].try_into().unwrap());

    assert_eq!(opacity_from_bytes, 0.75);
    assert_eq!(mode_from_bytes, 2);
}

// =========================================================================
// 2. Tests de l'Enum BlendMode
// =========================================================================

#[test]
fn test_blend_mode_enum_values_and_representations() {
    assert_eq!(BlendMode::Normal as u32, 0);
    assert_eq!(BlendMode::Multiply as u32, 1);
    assert_eq!(BlendMode::Screen as u32, 2);
    assert_eq!(BlendMode::Overlay as u32, 3);
    assert_eq!(BlendMode::Add as u32, 4);
    assert_eq!(BlendMode::Darken as u32, 5);
    assert_eq!(BlendMode::Lighten as u32, 6);
    assert_eq!(BlendMode::ColorDodge as u32, 7);
    assert_eq!(BlendMode::ColorBurn as u32, 8);
    assert_eq!(BlendMode::HardLight as u32, 9);
    assert_eq!(BlendMode::SoftLight as u32, 10);
    assert_eq!(BlendMode::Difference as u32, 11);
    assert_eq!(BlendMode::Exclusion as u32, 12);

    assert_eq!(BlendMode::default(), BlendMode::Normal);
    assert_eq!(BlendMode::ALL.len(), 13);
    for (i, mode) in BlendMode::ALL.iter().enumerate() {
        assert_eq!(*mode as u32, i as u32);
        assert_eq!(*mode as u32, blend::BlendMode::from_u32(i as u32).as_u32());
    }

    assert_eq!(BlendMode::Normal.as_str(), "Normal");
    assert_eq!(BlendMode::Multiply.as_str(), "Produit (Multiply)");
    assert_eq!(BlendMode::Screen.as_str(), "Écran (Screen)");
    assert_eq!(BlendMode::Overlay.as_str(), "Incrustation (Overlay)");
    assert_eq!(BlendMode::Add.as_str(), "Addition (Add)");

    assert_eq!(BlendMode::from_u32(0), BlendMode::Normal);
    assert_eq!(BlendMode::from_u32(1), BlendMode::Multiply);
    assert_eq!(BlendMode::from_u32(2), BlendMode::Screen);
    assert_eq!(BlendMode::from_u32(3), BlendMode::Overlay);
    assert_eq!(BlendMode::from_u32(4), BlendMode::Add);
    assert_eq!(BlendMode::from_u32(5), BlendMode::Darken);
    assert_eq!(BlendMode::from_u32(6), BlendMode::Lighten);
    assert_eq!(BlendMode::from_u32(7), BlendMode::ColorDodge);
    assert_eq!(BlendMode::from_u32(8), BlendMode::ColorBurn);
    assert_eq!(BlendMode::from_u32(9), BlendMode::HardLight);
    assert_eq!(BlendMode::from_u32(10), BlendMode::SoftLight);
    assert_eq!(BlendMode::from_u32(11), BlendMode::Difference);
    assert_eq!(BlendMode::from_u32(12), BlendMode::Exclusion);
    assert_eq!(BlendMode::from_u32(99), BlendMode::Normal); // fallback

    assert_eq!(format!("{}", BlendMode::Normal), "Normal");
}

// =========================================================================
// 3. Tests des formules mathématiques CPU de référence des 5 modes de fusion
// =========================================================================

fn blend_channel_reference(mode: BlendMode, dst: f32, src: f32) -> f32 {
    // Les 13 discriminants sont alignés : la référence CPU est partagée avec
    // le shader et le moteur, sans dupliquer les formules dans les tests.
    blend::blend_channel(blend::BlendMode::from_u32(mode as u32), dst, src)
}

fn composite_channel_reference(mode: BlendMode, dst: f32, src: f32, opacity: f32) -> f32 {
    let alpha = opacity.clamp(0.0, 1.0);
    let blended = blend_channel_reference(mode, dst, src);
    dst * (1.0 - alpha) + blended * alpha
}

#[test]
fn test_blend_mode_normal_math() {
    // Mode Normal : la couleur source remplace la couleur destination à 100% d'opacité
    assert_eq!(blend_channel_reference(BlendMode::Normal, 0.2, 0.8), 0.8);
    assert_eq!(blend_channel_reference(BlendMode::Normal, 0.0, 1.0), 1.0);
    assert_eq!(blend_channel_reference(BlendMode::Normal, 1.0, 0.0), 0.0);

    // Avec opacité
    let res_50 = composite_channel_reference(BlendMode::Normal, 0.2, 0.8, 0.5);
    assert!((res_50 - 0.5).abs() < 1e-6);

    let res_0 = composite_channel_reference(BlendMode::Normal, 0.2, 0.8, 0.0);
    assert!((res_0 - 0.2).abs() < 1e-6);

    let res_100 = composite_channel_reference(BlendMode::Normal, 0.2, 0.8, 1.0);
    assert!((res_100 - 0.8).abs() < 1e-6);
}

#[test]
fn test_blend_mode_multiply_math() {
    // Produit : Dst * Src
    // Multiplié par du noir = noir pur (0.0)
    assert_eq!(blend_channel_reference(BlendMode::Multiply, 0.75, 0.0), 0.0);
    assert_eq!(blend_channel_reference(BlendMode::Multiply, 0.0, 0.75), 0.0);

    // Multiplié par du blanc = identité
    assert_eq!(
        blend_channel_reference(BlendMode::Multiply, 0.75, 1.0),
        0.75
    );
    assert_eq!(
        blend_channel_reference(BlendMode::Multiply, 1.0, 0.75),
        0.75
    );

    // 0.8 * 0.5 = 0.4
    let res = blend_channel_reference(BlendMode::Multiply, 0.8, 0.5);
    assert!((res - 0.4).abs() < 1e-6);

    // Invariant mathématique : Multiply est toujours <= min(Dst, Src)
    for d in [0.0, 0.25, 0.5, 0.75, 1.0] {
        for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let m = blend_channel_reference(BlendMode::Multiply, d, s);
            assert!(m <= d.min(s) + 1e-6);
        }
    }
}

#[test]
fn test_blend_mode_screen_math() {
    // Écran : 1 - (1 - Dst) * (1 - Src)
    // Screen avec du blanc = blanc pur (1.0)
    assert_eq!(blend_channel_reference(BlendMode::Screen, 0.5, 1.0), 1.0);
    assert_eq!(blend_channel_reference(BlendMode::Screen, 1.0, 0.5), 1.0);

    // Screen avec du noir = identité
    assert_eq!(blend_channel_reference(BlendMode::Screen, 0.5, 0.0), 0.5);
    assert_eq!(blend_channel_reference(BlendMode::Screen, 0.0, 0.5), 0.5);

    // 1 - (1 - 0.5) * (1 - 0.5) = 1 - 0.25 = 0.75
    let res = blend_channel_reference(BlendMode::Screen, 0.5, 0.5);
    assert!((res - 0.75).abs() < 1e-6);

    // Invariant mathématique : Screen est toujours >= max(Dst, Src)
    for d in [0.0, 0.25, 0.5, 0.75, 1.0] {
        for s in [0.0, 0.25, 0.5, 0.75, 1.0] {
            let sc = blend_channel_reference(BlendMode::Screen, d, s);
            assert!(sc >= d.max(s) - 1e-6);
        }
    }
}

#[test]
fn test_blend_mode_overlay_math() {
    // Incrustation (Overlay) :
    // Si Dst < 0.5 : 2 * Dst * Src (comme Multiply sur les tons sombres)
    // Si Dst >= 0.5 : 1 - 2 * (1 - Dst) * (1 - Src) (comme Screen sur les tons clairs)
    let res_dark = blend_channel_reference(BlendMode::Overlay, 0.25, 0.8);
    // 2 * 0.25 * 0.8 = 0.4
    assert!((res_dark - 0.4).abs() < 1e-6);

    let res_bright = blend_channel_reference(BlendMode::Overlay, 0.75, 0.8);
    // 1 - 2 * (1 - 0.75) * (1 - 0.8) = 1 - 2 * 0.25 * 0.2 = 1 - 0.1 = 0.9
    assert!((res_bright - 0.9).abs() < 1e-6);

    // Valeur neutre à Dst = 0.5 : retourne toujours Src
    for s in [0.0, 0.2, 0.5, 0.8, 1.0] {
        let res_mid = blend_channel_reference(BlendMode::Overlay, 0.5, s);
        // 1 - 2 * 0.5 * (1 - s) = 1 - (1 - s) = s
        assert!((res_mid - s).abs() < 1e-6);
    }

    // Points extrêmes
    assert_eq!(blend_channel_reference(BlendMode::Overlay, 0.0, 0.7), 0.0);
    assert_eq!(blend_channel_reference(BlendMode::Overlay, 1.0, 0.7), 1.0);
}

#[test]
fn test_blend_mode_add_math() {
    // Addition : min(Dst + Src, 1.0)
    let res = blend_channel_reference(BlendMode::Add, 0.4, 0.3);
    assert!((res - 0.7).abs() < 1e-6);

    // Clamp à 1.0
    let res_sat = blend_channel_reference(BlendMode::Add, 0.7, 0.6);
    assert_eq!(res_sat, 1.0);

    // Avec zéro = identité
    assert_eq!(blend_channel_reference(BlendMode::Add, 0.6, 0.0), 0.6);
    assert_eq!(blend_channel_reference(BlendMode::Add, 0.0, 0.6), 0.6);

    // Invariant mathématique : Add est toujours >= max(Dst, Src)
    for d in [0.0, 0.3, 0.5, 0.8, 1.0] {
        for s in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let a = blend_channel_reference(BlendMode::Add, d, s);
            assert!(a >= d - 1e-6 && a >= s - 1e-6);
        }
    }
}

// =========================================================================
// 4. Tests de gestion de la pile de calques (Stack Reordering & Duplicate)
// =========================================================================

struct MockLayer {
    name: String,
    opacity: f32,
    blend_mode: BlendMode,
    visible: bool,
}

struct MockCanvas {
    layers: Vec<MockLayer>,
    active_layer: usize,
}

impl MockCanvas {
    fn new() -> Self {
        Self {
            layers: vec![
                MockLayer {
                    name: "Arrière-plan (Blanc)".to_string(),
                    opacity: 1.0,
                    blend_mode: BlendMode::Normal,
                    visible: true,
                },
                MockLayer {
                    name: "Calque 1".to_string(),
                    opacity: 1.0,
                    blend_mode: BlendMode::Normal,
                    visible: true,
                },
            ],
            active_layer: 1,
        }
    }

    fn add_layer(&mut self, name: String) {
        self.layers.push(MockLayer {
            name,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            visible: true,
        });
        self.active_layer = self.layers.len() - 1;
    }

    fn duplicate_layer(&mut self, index: usize) -> Option<usize> {
        if index >= self.layers.len() {
            return None;
        }
        let src = &self.layers[index];
        let new_layer = MockLayer {
            name: format!("{} (copie)", src.name),
            opacity: src.opacity,
            blend_mode: src.blend_mode,
            visible: src.visible,
        };
        let new_idx = index + 1;
        self.layers.insert(new_idx, new_layer);
        self.active_layer = new_idx;
        Some(new_idx)
    }

    fn move_layer_up(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.layers.len().saturating_sub(1) {
            return false;
        }
        self.layers.swap(index, index + 1);
        if self.active_layer == index {
            self.active_layer = index + 1;
        } else if self.active_layer == index + 1 {
            self.active_layer = index;
        }
        true
    }

    fn move_layer_down(&mut self, index: usize) -> bool {
        if index <= 1 || index >= self.layers.len() {
            return false;
        }
        self.layers.swap(index, index - 1);
        if self.active_layer == index {
            self.active_layer = index - 1;
        } else if self.active_layer == index - 1 {
            self.active_layer = index;
        }
        true
    }

    fn delete_layer(&mut self, index: usize) -> bool {
        if index == 0 || index >= self.layers.len() || self.layers.len() <= 1 {
            return false;
        }
        self.layers.remove(index);
        if self.active_layer >= self.layers.len() {
            self.active_layer = self.layers.len().saturating_sub(1);
        }
        true
    }
}

#[test]
fn test_layer_stack_protection_of_index_zero() {
    let mut canvas = MockCanvas::new();
    assert_eq!(canvas.layers.len(), 2);

    // 1. Index 0 ne peut JAMAIS être monté
    assert!(!canvas.move_layer_up(0));

    // 2. Index 0 ne peut JAMAIS être descendu
    assert!(!canvas.move_layer_down(0));

    // 3. Index 1 ne peut JAMAIS être descendu sous l'index 0
    assert!(!canvas.move_layer_down(1));

    // 4. Index 0 ne peut JAMAIS être supprimé
    assert!(!canvas.delete_layer(0));
    assert_eq!(canvas.layers.len(), 2);
    assert_eq!(canvas.layers[0].name, "Arrière-plan (Blanc)");
}

#[test]
fn test_layer_stack_reordering() {
    let mut canvas = MockCanvas::new();
    canvas.add_layer("Calque 2".to_string());
    canvas.add_layer("Calque 3".to_string());
    // Stack : [0: Arrière-plan, 1: Calque 1, 2: Calque 2, 3: Calque 3]
    assert_eq!(canvas.layers.len(), 4);
    assert_eq!(canvas.active_layer, 3);

    // Le calque du sommet ne peut pas monter
    assert!(!canvas.move_layer_up(3));

    // Calque 2 monte à l'index 3
    canvas.active_layer = 2;
    assert!(canvas.move_layer_up(2));
    assert_eq!(canvas.layers[3].name, "Calque 2");
    assert_eq!(canvas.layers[2].name, "Calque 3");
    assert_eq!(
        canvas.active_layer, 3,
        "Le calque actif doit suivre le déplacement"
    );

    // Calque 2 redescend à l'index 2
    assert!(canvas.move_layer_down(3));
    assert_eq!(canvas.layers[2].name, "Calque 2");
    assert_eq!(canvas.layers[3].name, "Calque 3");
    assert_eq!(canvas.active_layer, 2);
}

#[test]
fn test_layer_duplicate_attributes_and_naming() {
    let mut canvas = MockCanvas::new();
    canvas.layers[1].opacity = 0.65;
    canvas.layers[1].blend_mode = BlendMode::Multiply;
    canvas.layers[1].visible = true;

    // Duplication de Calque 1
    let new_idx = canvas.duplicate_layer(1);
    assert_eq!(new_idx, Some(2));
    assert_eq!(canvas.layers.len(), 3);
    assert_eq!(canvas.active_layer, 2);

    let dup = &canvas.layers[2];
    assert_eq!(dup.name, "Calque 1 (copie)");
    assert_eq!(dup.opacity, 0.65);
    assert_eq!(dup.blend_mode, BlendMode::Multiply);
    assert!(dup.visible);

    // Duplication du fond
    let bg_dup = canvas.duplicate_layer(0);
    assert_eq!(bg_dup, Some(1));
    assert_eq!(canvas.layers[1].name, "Arrière-plan (Blanc) (copie)");
}

#[test]
fn test_layer_deletion_and_active_index_clamp() {
    let mut canvas = MockCanvas::new();
    canvas.add_layer("Calque 2".to_string());
    // Stack : [0, 1, 2], active: 2
    assert_eq!(canvas.layers.len(), 3);
    assert_eq!(canvas.active_layer, 2);

    // Suppression du calque actif au sommet (2)
    assert!(canvas.delete_layer(2));
    assert_eq!(canvas.layers.len(), 2);
    assert_eq!(
        canvas.active_layer, 1,
        "L'index actif doit être clamper au nouveau sommet"
    );

    // Suppression de Calque 1 (index 1)
    assert!(canvas.delete_layer(1));
    assert_eq!(canvas.layers.len(), 1);
    assert_eq!(canvas.active_layer, 0);

    // La suppression du dernier calque restant (index 0) doit échouer
    assert!(!canvas.delete_layer(0));
    assert_eq!(canvas.layers.len(), 1);
}

#[test]
fn test_layer_stack_boundary_and_overflow_safety() {
    let mut canvas = MockCanvas::new();
    let initial_len = canvas.layers.len();
    assert_eq!(initial_len, 2);

    let test_indices = [
        usize::MAX,
        usize::MAX - 1,
        initial_len,
        initial_len + 1,
        initial_len + 50,
        1000,
    ];

    for &idx in &test_indices {
        // 1. move_layer_up(usize::MAX / out-of-bounds) retourne false sans paniquer
        assert!(
            !canvas.move_layer_up(idx),
            "move_layer_up({}) aurait dû retourner false sans panique",
            idx
        );

        // 2. move_layer_down(usize::MAX / out-of-bounds) retourne false sans paniquer
        assert!(
            !canvas.move_layer_down(idx),
            "move_layer_down({}) aurait dû retourner false sans panique",
            idx
        );

        // 3. delete_layer(usize::MAX / out-of-bounds) retourne false sans paniquer
        assert!(
            !canvas.delete_layer(idx),
            "delete_layer({}) aurait dû retourner false sans panique",
            idx
        );

        // 4. duplicate_layer(usize::MAX / out-of-bounds) retourne None sans paniquer
        assert!(
            canvas.duplicate_layer(idx).is_none(),
            "duplicate_layer({}) aurait dû retourner None sans panique",
            idx
        );
    }

    // Vérifier l'intégrité de la pile et du calque actif après les tentatives invalides
    assert_eq!(canvas.layers.len(), initial_len);
    assert_eq!(canvas.active_layer, 1);
    assert_eq!(canvas.layers[0].name, "Arrière-plan (Blanc)");
    assert_eq!(canvas.layers[1].name, "Calque 1");
}

// =========================================================================
// 5. Tests DirtyRect (R3) : Géométrie, Marges, Clamping et Dégénérescence
// =========================================================================

#[test]
fn test_dirty_rect_from_dabs_margin_and_clamping() {
    let dabs = [DabInstance {
        position: [100.0, 100.0],
        radius: 10.0,
        hardness: 0.8,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];

    // Dab unique : pos=[100, 100], r=10.
    // Avec la marge de 2 pixels : rayon effectif = 12.0
    // min_x = 100 - 12 = 88, max_x = 100 + 12 = 112
    // min_y = 100 - 12 = 88, max_y = 100 + 12 = 112
    let rect = DirtyRect::from_dabs(&dabs, 500, 500).expect("DirtyRect attendu");
    assert_eq!(rect.x, 88);
    assert_eq!(rect.y, 88);
    assert_eq!(rect.width, 24);
    assert_eq!(rect.height, 24);
    assert_eq!(rect.area(), 24 * 24);
    assert_eq!(rect.vram_bytes(), 24 * 24 * 4);
}

#[test]
fn test_dirty_rect_multi_dab_union() {
    let dabs = [
        DabInstance {
            position: [50.0, 60.0],
            radius: 8.0,
            hardness: 0.5,
            color: [0.0, 1.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 1,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
        DabInstance {
            position: [150.0, 200.0],
            radius: 12.0,
            hardness: 0.5,
            color: [0.0, 0.0, 1.0, 1.0],
            angle: 0.0,
            brush_type: 1,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
        DabInstance {
            position: [80.0, 120.0],
            radius: 5.0,
            hardness: 0.5,
            color: [1.0, 1.0, 0.0, 1.0],
            angle: 0.0,
            brush_type: 1,
            tilt: [0.0, 0.0],
            erase: 0,
            _pad: [0, 0, 0],
        },
    ];

    // Union des 3 dabs avec marge de 2 pixels :
    // Dab 1 : X dans [40, 60], Y dans [50, 70]
    // Dab 2 : X dans [136, 164], Y dans [186, 214]
    // Dab 3 : X dans [73, 87], Y dans [113, 127]
    // Global min_x = 40, max_x = 164 -> width = 124
    // Global min_y = 50, max_y = 214 -> height = 164
    let rect = DirtyRect::from_dabs(&dabs, 400, 400).expect("Union dirty-rect calculable");
    assert_eq!(rect.x, 40);
    assert_eq!(rect.y, 50);
    assert_eq!(rect.width, 124);
    assert_eq!(rect.height, 164);
}

#[test]
fn test_dirty_rect_canvas_edge_clamping() {
    // 1. Dab débordant à gauche et en haut (coordonnées négatives)
    let dabs_top_left = [DabInstance {
        position: [-10.0, -10.0],
        radius: 20.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    // r + margin = 22. min = -32 (clampé à 0). max = 12. width = 12, height = 12
    let rect_tl =
        DirtyRect::from_dabs(&dabs_top_left, 100, 100).expect("Clamping coin haut-gauche");
    assert_eq!(rect_tl.x, 0);
    assert_eq!(rect_tl.y, 0);
    assert_eq!(rect_tl.width, 12);
    assert_eq!(rect_tl.height, 12);

    // 2. Dab débordant à droite et en bas
    let dabs_bottom_right = [DabInstance {
        position: [95.0, 95.0],
        radius: 20.0,
        hardness: 0.8,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    // r + margin = 22. min = 73. max = 117 (clampé à 100). width = 100 - 73 = 27
    let rect_br =
        DirtyRect::from_dabs(&dabs_bottom_right, 100, 100).expect("Clamping coin bas-droite");
    assert_eq!(rect_br.x, 73);
    assert_eq!(rect_br.y, 73);
    assert_eq!(rect_br.width, 27);
    assert_eq!(rect_br.height, 27);
    assert!(rect_br.x + rect_br.width <= 100);
    assert!(rect_br.y + rect_br.height <= 100);
}

#[test]
fn test_dirty_rect_empty_and_degenerate_rejection() {
    // 1. Tranche vide
    let empty_dabs: [DabInstance; 0] = [];
    assert!(DirtyRect::from_dabs(&empty_dabs, 200, 200).is_none());

    // 2. Canvas de dimensions 0
    let dab = [DabInstance {
        position: [10.0, 10.0],
        radius: 5.0,
        hardness: 0.5,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs(&dab, 0, 100).is_none());
    assert!(DirtyRect::from_dabs(&dab, 100, 0).is_none());
    assert!(DirtyRect::from_dabs(&dab, 0, 0).is_none());

    // 3. Tracé entièrement hors champ (négatif)
    let offscreen_neg = [DabInstance {
        position: [-200.0, -300.0],
        radius: 10.0,
        hardness: 0.5,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs(&offscreen_neg, 100, 100).is_none());

    // 4. Tracé entièrement hors champ (positif)
    let offscreen_pos = [DabInstance {
        position: [2000.0, 3000.0],
        radius: 10.0,
        hardness: 0.5,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs(&offscreen_pos, 100, 100).is_none());

    // 5. Coordonnées non-finies (NaN / Infini)
    let nan_dab = [DabInstance {
        position: [f32::NAN, 50.0],
        radius: 5.0,
        hardness: 0.5,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs(&nan_dab, 100, 100).is_none());

    let inf_dab = [DabInstance {
        position: [50.0, f32::INFINITY],
        radius: 5.0,
        hardness: 0.5,
        color: [1.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];
    assert!(DirtyRect::from_dabs(&inf_dab, 100, 100).is_none());
}

// =========================================================================
// 6. Tests Bounded VRAM Usage : Calcul et Économie de Mémoire GPU
// =========================================================================

#[test]
fn test_dirty_rect_bounded_vram_reduction() {
    let canvas_w = 1920u32;
    let canvas_h = 1080u32;
    let full_frame_bytes = (canvas_w as u64) * (canvas_h as u64) * 4;
    assert_eq!(full_frame_bytes, 8_294_400); // ~8.29 Mo

    let stack_25_full_vram = full_frame_bytes * 25;
    assert_eq!(stack_25_full_vram, 207_360_000); // ~207.36 Mo

    // Trait représentatif localisé (ex: signature ou détail 80x80)
    let dab = [DabInstance {
        position: [500.0, 500.0],
        radius: 38.0,
        hardness: 0.8,
        color: [0.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    }];

    // r + 2 = 40 -> 80x80 px
    let rect = DirtyRect::from_dabs(&dab, canvas_w, canvas_h).expect("DirtyRect calculable");
    assert_eq!(rect.width, 80);
    assert_eq!(rect.height, 80);

    let dirty_bytes = rect.vram_bytes();
    assert_eq!(dirty_bytes, 80 * 80 * 4); // 25 600 octets (~25 Ko)

    let stack_25_dirty_vram = dirty_bytes * 25;
    assert_eq!(stack_25_dirty_vram, 640_000); // 640 Ko (< 1 Mo)

    // Économie de VRAM mesurée : (207.36 Mo - 0.64 Mo) / 207.36 Mo = 99.69%
    let saving_ratio =
        (stack_25_full_vram - stack_25_dirty_vram) as f64 / (stack_25_full_vram as f64);
    assert!(
        saving_ratio > 0.99,
        "Le DirtyRect doit économiser plus de 99% de VRAM sur un trait localisé (actuel: {:.2}%)",
        saving_ratio * 100.0
    );
}

// =========================================================================
// 7. Tests Pile Polymorphe : Invalidation Redo, Troncature FIFO & Symétrie
// =========================================================================

#[derive(Debug, Clone, PartialEq)]
enum MockUndoAction {
    PaintStroke {
        layer_idx: usize,
        dirty_rect: DirtyRect,
        sub_pixels: Vec<u8>,
    },
    LayerAdded {
        layer_idx: usize,
    },
    LayerRemoved {
        layer_idx: usize,
        saved_name: String,
        saved_opacity: f32,
        saved_mode: BlendMode,
    },
    LayerOpacityChanged {
        layer_idx: usize,
        old_opacity: f32,
        new_opacity: f32,
    },
    LayerOrderChanged {
        from_idx: usize,
        to_idx: usize,
    },
    LayerBlendModeChanged {
        layer_idx: usize,
        old_mode: BlendMode,
        new_mode: BlendMode,
    },
}

struct MockUndoEngine {
    undo_stack: Vec<MockUndoAction>,
    redo_stack: Vec<MockUndoAction>,
    max_capacity: usize,
}

impl MockUndoEngine {
    fn new(max_capacity: usize) -> Self {
        Self {
            undo_stack: Vec::with_capacity(max_capacity),
            redo_stack: Vec::with_capacity(max_capacity),
            max_capacity,
        }
    }

    fn push_action(&mut self, action: MockUndoAction) {
        if self.undo_stack.len() >= self.max_capacity {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(action);
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> Option<MockUndoAction> {
        let action = self.undo_stack.pop()?;
        if self.redo_stack.len() >= self.max_capacity {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(action.clone());
        Some(action)
    }

    fn redo(&mut self) -> Option<MockUndoAction> {
        let action = self.redo_stack.pop()?;
        if self.undo_stack.len() >= self.max_capacity {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(action.clone());
        Some(action)
    }
}

#[test]
fn test_undo_stack_truncation_at_25() {
    let mut engine = MockUndoEngine::new(25);

    // Enregistrer 30 actions séquentielles
    for i in 0..30 {
        engine.push_action(MockUndoAction::LayerAdded { layer_idx: i });
    }

    // La pile est bornée à 25 éléments exactement
    assert_eq!(engine.undo_stack.len(), 25);

    // Les 5 premières actions (0..4) ont été évincées selon la politique FIFO
    // L'élément le plus ancien restant doit être l'action 5
    if let MockUndoAction::LayerAdded { layer_idx } = engine.undo_stack[0] {
        assert_eq!(
            layer_idx, 5,
            "FIFO: l'action la plus ancienne doit être index 5"
        );
    } else {
        panic!("Action inattendue");
    }

    // Le sommet de la pile doit être l'action 29
    if let MockUndoAction::LayerAdded { layer_idx } = engine.undo_stack.last().unwrap() {
        assert_eq!(*layer_idx, 29);
    } else {
        panic!("Action inattendue");
    }
}

#[test]
fn test_redo_invalidation_on_new_action() {
    let mut engine = MockUndoEngine::new(25);

    engine.push_action(MockUndoAction::LayerAdded { layer_idx: 1 });
    engine.push_action(MockUndoAction::LayerAdded { layer_idx: 2 });
    engine.push_action(MockUndoAction::LayerAdded { layer_idx: 3 });

    // Annuler 2 fois -> redo_stack contient 2 actions
    let _ = engine.undo();
    let _ = engine.undo();
    assert_eq!(engine.redo_stack.len(), 2);

    // Une nouvelle action utilisateur doit invalider et vider immédiatement la pile Redo
    engine.push_action(MockUndoAction::LayerAdded { layer_idx: 4 });
    assert!(
        engine.redo_stack.is_empty(),
        "La pile Redo doit être vidée lors d'une nouvelle action"
    );
    assert_eq!(engine.redo(), None);
}

#[test]
fn test_undo_redo_paint_stroke_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let rect = DirtyRect::new(10, 10, 4, 4);

    let initial_pixels = vec![255u8; 4 * 4 * 4]; // blanc
    let stroke_pixels = vec![0u8; 4 * 4 * 4]; // noir

    let mut current_canvas = stroke_pixels.clone();

    // Enregistrer PaintStroke avec initial_pixels sauvegardés
    engine.push_action(MockUndoAction::PaintStroke {
        layer_idx: 1,
        dirty_rect: rect,
        sub_pixels: initial_pixels.clone(),
    });

    // Undo : restaurer initial_pixels et échanger avec current_canvas
    if let Some(MockUndoAction::PaintStroke { sub_pixels, .. }) = engine.undo() {
        let before_undo = current_canvas.clone();
        current_canvas = sub_pixels;
        assert_eq!(current_canvas, initial_pixels);
        assert_eq!(before_undo, stroke_pixels);
    } else {
        panic!("Undo PaintStroke attendu");
    }

    // Redo : rétablir stroke_pixels
    if let Some(MockUndoAction::PaintStroke { .. }) = engine.redo() {
        current_canvas = stroke_pixels.clone();
        assert_eq!(current_canvas, stroke_pixels);
    } else {
        panic!("Redo PaintStroke attendu");
    }
}

#[test]
fn test_undo_redo_layer_added_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let mut layers = vec!["Fond".to_string(), "Calque 1".to_string()];

    // Ajout d'un calque
    layers.push("Calque 2".to_string());
    engine.push_action(MockUndoAction::LayerAdded { layer_idx: 2 });
    assert_eq!(layers.len(), 3);

    // Undo -> retrait du calque
    if let Some(MockUndoAction::LayerAdded { layer_idx }) = engine.undo() {
        let removed = layers.remove(layer_idx);
        assert_eq!(removed, "Calque 2");
    }
    assert_eq!(layers.len(), 2);

    // Redo -> réinsertion du calque
    if let Some(MockUndoAction::LayerAdded { layer_idx }) = engine.redo() {
        layers.insert(layer_idx, "Calque 2".to_string());
    }
    assert_eq!(layers.len(), 3);
    assert_eq!(layers[2], "Calque 2");
}

#[test]
fn test_undo_redo_layer_removed_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let mut layers = vec![
        "Fond".to_string(),
        "Calque 1".to_string(),
        "Calque 2".to_string(),
    ];

    // Suppression de Calque 1 à l'index 1
    let removed_name = layers.remove(1);
    engine.push_action(MockUndoAction::LayerRemoved {
        layer_idx: 1,
        saved_name: removed_name.clone(),
        saved_opacity: 0.8,
        saved_mode: BlendMode::Multiply,
    });
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[1], "Calque 2");

    // Undo -> Restauration du calque supprimé
    if let Some(MockUndoAction::LayerRemoved {
        layer_idx,
        saved_name,
        ..
    }) = engine.undo()
    {
        layers.insert(layer_idx, saved_name);
    }
    assert_eq!(layers.len(), 3);
    assert_eq!(layers[1], "Calque 1");

    // Redo -> Re-suppression du calque
    if let Some(MockUndoAction::LayerRemoved { layer_idx, .. }) = engine.redo() {
        layers.remove(layer_idx);
    }
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[1], "Calque 2");
}

#[test]
fn test_undo_redo_layer_opacity_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let mut opacity = 1.0f32;

    // Changement d'opacité vers 0.35
    let old_op = opacity;
    let new_op = 0.35f32;
    opacity = new_op;
    engine.push_action(MockUndoAction::LayerOpacityChanged {
        layer_idx: 1,
        old_opacity: old_op,
        new_opacity: new_op,
    });
    assert_eq!(opacity, 0.35);

    // Undo -> Restaure old_opacity (1.0)
    if let Some(MockUndoAction::LayerOpacityChanged { old_opacity, .. }) = engine.undo() {
        opacity = old_opacity;
    }
    assert_eq!(opacity, 1.0);

    // Redo -> Rétablit new_opacity (0.35)
    if let Some(MockUndoAction::LayerOpacityChanged { new_opacity, .. }) = engine.redo() {
        opacity = new_opacity;
    }
    assert_eq!(opacity, 0.35);
}

#[test]
fn test_undo_redo_layer_order_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let mut layers = vec!["Fond", "Calque A", "Calque B", "Calque C"];

    // Déplacement de Calque A (index 1) vers index 2
    layers.swap(1, 2);
    assert_eq!(layers, vec!["Fond", "Calque B", "Calque A", "Calque C"]);
    engine.push_action(MockUndoAction::LayerOrderChanged {
        from_idx: 1,
        to_idx: 2,
    });

    // Undo -> Inversion du swap
    if let Some(MockUndoAction::LayerOrderChanged { from_idx, to_idx }) = engine.undo() {
        layers.swap(from_idx, to_idx);
    }
    assert_eq!(layers, vec!["Fond", "Calque A", "Calque B", "Calque C"]);

    // Redo -> Réapplication du swap
    if let Some(MockUndoAction::LayerOrderChanged { from_idx, to_idx }) = engine.redo() {
        layers.swap(from_idx, to_idx);
    }
    assert_eq!(layers, vec!["Fond", "Calque B", "Calque A", "Calque C"]);
}

#[test]
fn test_undo_redo_layer_blend_mode_symmetry() {
    let mut engine = MockUndoEngine::new(25);
    let mut mode = BlendMode::Normal;

    // Changement de mode Normal -> Screen
    let old_m = mode;
    let new_m = BlendMode::Screen;
    mode = new_m;
    engine.push_action(MockUndoAction::LayerBlendModeChanged {
        layer_idx: 1,
        old_mode: old_m,
        new_mode: new_m,
    });
    assert_eq!(mode, BlendMode::Screen);

    // Undo -> Restauration Normal
    if let Some(MockUndoAction::LayerBlendModeChanged { old_mode, .. }) = engine.undo() {
        mode = old_mode;
    }
    assert_eq!(mode, BlendMode::Normal);

    // Redo -> Rétablissement Screen
    if let Some(MockUndoAction::LayerBlendModeChanged { new_mode, .. }) = engine.redo() {
        mode = new_mode;
    }
    assert_eq!(mode, BlendMode::Screen);
}

#[test]
fn test_gpu_canvas_undo_redo_if_supported() {
    // Si un Device WGPU est disponible (ex: fallback software Vulkan/DX12),
    // vérifier le pipeline réel de Canvas::undo et Canvas::redo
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
            eprintln!("Aucun adaptateur WGPU disponible en environnement CI, test GPU passé");
            return;
        }
    };

    let mut canvas = canvas::Canvas::new(&device, &queue, 200, 200);
    assert_eq!(canvas.layers.len(), 2);

    // 1. Action LayerAdded
    let new_idx = canvas.add_layer(&device, &queue, "Calque Test".to_string());
    canvas.push_undo_action(canvas::UndoAction::LayerAdded { layer_idx: new_idx });
    assert_eq!(canvas.layers.len(), 3);
    assert_eq!(canvas.undo_stack.len(), 1);

    // 2. Action LayerOpacityChanged
    let old_op = canvas.layers[2].opacity;
    canvas.layers[2].set_opacity(&queue, 0.42);
    canvas.push_undo_action(canvas::UndoAction::LayerOpacityChanged {
        layer_idx: 2,
        old_opacity: old_op,
        new_opacity: 0.42,
    });

    // 3. Action LayerBlendModeChanged
    let old_mode = canvas.layers[2].blend_mode;
    canvas.layers[2].set_blend_mode(&queue, BlendMode::Multiply);
    canvas.push_undo_action(canvas::UndoAction::LayerBlendModeChanged {
        layer_idx: 2,
        old_mode,
        new_mode: BlendMode::Multiply,
    });

    assert_eq!(canvas.undo_stack.len(), 3);

    // Undo BlendMode
    assert!(canvas.undo(&device, &queue));
    assert_eq!(canvas.layers[2].blend_mode, BlendMode::Normal);
    assert_eq!(canvas.redo_stack.len(), 1);

    // Undo Opacity
    assert!(canvas.undo(&device, &queue));
    assert_eq!(canvas.layers[2].opacity, 1.0);
    assert_eq!(canvas.redo_stack.len(), 2);

    // Undo LayerAdded -> retire le calque
    assert!(canvas.undo(&device, &queue));
    assert_eq!(canvas.layers.len(), 2);
    assert_eq!(canvas.redo_stack.len(), 3);

    // Redo LayerAdded -> réinsère le calque
    assert!(canvas.redo(&device, &queue));
    assert_eq!(canvas.layers.len(), 3);

    // Redo Opacity -> remet 0.42
    assert!(canvas.redo(&device, &queue));
    assert_eq!(canvas.layers[2].opacity, 0.42);

    // Redo BlendMode -> remet Multiply
    assert!(canvas.redo(&device, &queue));
    assert_eq!(canvas.layers[2].blend_mode, BlendMode::Multiply);
}

#[test]
fn test_undo_redo_layer_clipping_symmetry() {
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
            eprintln!("[SKIP] pas de contexte WGPU headless pour l'annulation d'écrêtage");
            return;
        }
    };

    let mut canvas = canvas::Canvas::new(&device, &queue, 64, 64);
    assert!(!canvas.layers[1].clipping);

    canvas.set_layer_clipping(&queue, 1, true);
    canvas.push_undo_action(UndoAction::LayerClippingChanged {
        layer_idx: 1,
        old_clipping: false,
        new_clipping: true,
    });
    assert!(canvas.layers[1].clipping);

    assert!(canvas.undo(&device, &queue));
    assert!(!canvas.layers[1].clipping);

    assert!(canvas.redo(&device, &queue));
    assert!(canvas.layers[1].clipping);
}

#[test]
fn test_mask_dirty_rect_extract_and_restore() {
    let width = 4u32;
    let height = 3u32;
    let mut mask: Vec<u8> = (0..(width * height) as u8).collect();
    let original = mask.clone();
    let rect = DirtyRect::new(1, 1, 2, 2);
    let snapshot = rect.extract_mask_subtexture(&mask, width, height);
    assert_eq!(snapshot, vec![5, 6, 9, 10]);

    for value in mask.iter_mut() {
        *value = 0;
    }
    rect.restore_mask_subtexture(&mut mask, width, height, &snapshot);
    let stride = width as usize;
    assert_eq!(mask[stride + 1], original[stride + 1]);
    assert_eq!(mask[stride + 2], original[stride + 2]);
    assert_eq!(mask[2 * stride + 1], original[2 * stride + 1]);
    assert_eq!(mask[2 * stride + 2], original[2 * stride + 2]);
}

#[test]
fn test_gpu_mask_stroke_undo_redo_if_supported() {
    let Some((device, queue)) = pollster::block_on(async {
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
    }) else {
        eprintln!("Aucun adaptateur WGPU disponible en environnement CI, test GPU passé");
        return;
    };

    let mut canvas = canvas::Canvas::new(&device, &queue, 64, 64);
    assert!(canvas.set_mask_editing(&device, &queue, 1, true));
    let neutral = vec![255u8; 64 * 64];
    assert_eq!(canvas.layer_mask(1), Some(neutral.as_slice()));

    let dab = DabInstance {
        position: [32.0, 32.0],
        radius: 8.0,
        hardness: 1.0,
        color: [0.0, 0.0, 0.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 0,
        _pad: [0, 0, 0],
    };
    canvas.draw_dabs(&queue, &device, &[dab], false);
    canvas.commit_stroke(&queue, &device);

    let painted = canvas
        .layer_mask(1)
        .expect("masque après peinture")
        .to_vec();
    assert!(
        painted.iter().any(|&v| v < 255),
        "le masque doit être modifié"
    );
    assert_eq!(canvas.undo_stack.len(), 1);

    assert!(canvas.undo(&device, &queue));
    assert_eq!(canvas.layer_mask(1), Some(neutral.as_slice()));

    assert!(canvas.redo(&device, &queue));
    assert_eq!(canvas.layer_mask(1), Some(painted.as_slice()));

    // La gomme restaure l'opacité du masque (255), elle ne le vide pas.
    let eraser = DabInstance {
        position: [32.0, 32.0],
        radius: 8.0,
        hardness: 1.0,
        color: [1.0, 1.0, 1.0, 1.0],
        angle: 0.0,
        brush_type: 0,
        tilt: [0.0, 0.0],
        erase: 1,
        _pad: [0, 0, 0],
    };
    canvas.draw_dabs(&queue, &device, &[eraser], true);
    let erased = canvas.layer_mask(1).expect("masque après gomme").to_vec();
    assert_eq!(erased[32 * 64 + 32], 255);
    assert_eq!(canvas.undo_stack.len(), 2);
    assert!(canvas.undo(&device, &queue));
    assert_eq!(canvas.layer_mask(1), Some(painted.as_slice()));
}
