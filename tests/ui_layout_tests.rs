//! Tests du modèle de disposition des panneaux et de sa persistance.
//! Commande : cargo test --test ui_layout_tests

use logiciel_dessin::ui_layout::{DockEdge, DockLayout, DockZone, PanelId};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn screen() -> egui::Rect {
    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0))
}

fn unique_temp_path(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("horloge système fiable")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "logiciel-dessin-ui-layout-{}-{nanos}-{tag}.txt",
        std::process::id()
    ))
}

#[test]
fn enums_serialisation_aller_retour() {
    for zone in DockZone::ALL {
        assert_eq!(DockZone::parse(zone.as_str()), Some(zone));
    }
    for panel in PanelId::ALL {
        assert_eq!(PanelId::parse(panel.as_str()), Some(panel));
        assert!(!panel.title().is_empty());
    }
    assert_eq!(DockZone::parse(" gauche "), Some(DockZone::Left));
    assert_eq!(PanelId::parse("Calques"), Some(PanelId::Layers));
    assert_eq!(DockZone::parse("inconnue"), None);
    assert_eq!(PanelId::parse("inconnu"), None);
}

#[test]
fn disposition_par_defaut() {
    let layout = DockLayout::default();

    assert_eq!(layout.left_width, 264.0);
    assert_eq!(layout.right_width, 272.0);
    assert_eq!(layout.bottom_height, 0.0);
    assert_eq!(layout.tool_dock_edge, DockEdge::Bottom);
    assert_eq!(layout.panels.len(), 4);

    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Color, PanelId::Settings]
    );
    assert_eq!(
        layout.panels_in_zone(DockZone::Right),
        vec![PanelId::Layers]
    );
    assert!(layout.panels_in_zone(DockZone::Bottom).is_empty());
    assert_eq!(
        layout.panels_in_zone(DockZone::Floating),
        vec![PanelId::Brush]
    );

    for panel in &layout.panels {
        assert!(panel.open, "tous les panneaux sont ouverts par défaut");
    }
    let color = layout.panel(PanelId::Color).unwrap();
    assert_eq!((color.zone, color.order), (DockZone::Left, 0));
    let settings = layout.panel(PanelId::Settings).unwrap();
    assert_eq!((settings.zone, settings.order), (DockZone::Left, 1));
    let layers = layout.panel(PanelId::Layers).unwrap();
    assert_eq!((layers.zone, layers.order), (DockZone::Right, 0));

    let brush = layout.panel(PanelId::Brush).unwrap();
    assert_eq!((brush.zone, brush.order), (DockZone::Floating, 0));
    assert_eq!(brush.floating_pos, Some([332.0, 100.0]));
    assert_eq!(brush.floating_size, Some([372.0, 500.0]));

    let rect = layout.floating_rect(PanelId::Brush, screen()).unwrap();
    assert_eq!(rect.min, egui::pos2(332.0, 100.0));
    assert_eq!(rect.size(), egui::vec2(372.0, 500.0));
    assert!(layout.floating_rect(PanelId::Layers, screen()).is_none());
}

#[test]
fn set_zone_et_ordres() {
    let mut layout = DockLayout::default();

    layout.set_zone(PanelId::Layers, DockZone::Left, Some(0));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Color, PanelId::Settings]
    );
    assert!(layout.panels_in_zone(DockZone::Right).is_empty());
    for (order, id) in layout.panels_in_zone(DockZone::Left).iter().enumerate() {
        assert_eq!(layout.panel(*id).unwrap().order, order);
    }

    layout.set_zone(PanelId::Color, DockZone::Right, None);
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Settings]
    );
    assert_eq!(layout.panels_in_zone(DockZone::Right), vec![PanelId::Color]);
    assert_eq!(layout.panel(PanelId::Color).unwrap().order, 0);

    layout.set_zone(PanelId::Settings, DockZone::Bottom, Some(99));
    assert_eq!(layout.panels_in_zone(DockZone::Left), vec![PanelId::Layers]);
    assert_eq!(
        layout.panels_in_zone(DockZone::Bottom),
        vec![PanelId::Settings]
    );
    assert_eq!(layout.panel(PanelId::Settings).unwrap().order, 0);

    // Les ordres de toutes les zones restent contigus.
    for zone in DockZone::ALL {
        for (order, id) in layout.panels_in_zone(zone).iter().enumerate() {
            assert_eq!(layout.panel(*id).unwrap().order, order);
        }
    }
}

#[test]
fn move_or_swap_avec_index() {
    let mut layout = DockLayout::default();
    layout.set_zone(PanelId::Layers, DockZone::Left, None);
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Color, PanelId::Settings, PanelId::Layers]
    );

    // Index de séparation 2 dans la liste actuelle : Color passe après Settings.
    layout.move_or_swap(PanelId::Color, DockZone::Left, Some(2));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Settings, PanelId::Color, PanelId::Layers]
    );

    // Layers remonte en tête.
    layout.move_or_swap(PanelId::Layers, DockZone::Left, Some(0));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Settings, PanelId::Color]
    );

    // Index égal à la position courante : aucun changement.
    layout.move_or_swap(PanelId::Color, DockZone::Left, Some(2));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Settings, PanelId::Color]
    );

    // Index de fin (3) : le décalage après retrait conserve la position.
    layout.move_or_swap(PanelId::Color, DockZone::Left, Some(3));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Settings, PanelId::Color]
    );

    // Settings glisse en dernière position.
    layout.move_or_swap(PanelId::Settings, DockZone::Left, Some(3));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Color, PanelId::Settings]
    );

    // Changement de zone : l'index est celui de la zone cible.
    layout.move_or_swap(PanelId::Color, DockZone::Right, Some(0));
    assert_eq!(
        layout.panels_in_zone(DockZone::Left),
        vec![PanelId::Layers, PanelId::Settings]
    );
    assert_eq!(layout.panels_in_zone(DockZone::Right), vec![PanelId::Color]);

    layout.move_or_swap(PanelId::Layers, DockZone::Bottom, None);
    assert_eq!(
        layout.panels_in_zone(DockZone::Bottom),
        vec![PanelId::Layers]
    );
}

#[test]
fn drop_zone_gauche_droite_bas_centre() {
    let mut layout = DockLayout::default();
    let screen = screen();
    let nav = 40.0;
    let dock = 52.0;

    assert_eq!(
        layout.drop_zone(egui::pos2(100.0, 300.0), screen, nav, dock),
        DockZone::Left
    );
    assert_eq!(
        layout.drop_zone(egui::pos2(900.0, 300.0), screen, nav, dock),
        DockZone::Right
    );
    // bottom_height vaut 0 : la bande d'accroche minimale reste active.
    assert_eq!(
        layout.drop_zone(egui::pos2(500.0, 780.0), screen, nav, dock),
        DockZone::Bottom
    );
    assert_eq!(
        layout.drop_zone(egui::pos2(500.0, 400.0), screen, nav, dock),
        DockZone::Floating
    );
    // Ni la barre de navigation ni le dock d'outils ne sont des zones.
    assert_eq!(
        layout.drop_zone(egui::pos2(500.0, 20.0), screen, nav, dock),
        DockZone::Floating
    );
    assert_eq!(
        layout.drop_zone(egui::pos2(20.0, 400.0), screen, nav, dock),
        DockZone::Floating
    );

    layout.resize_zone(DockZone::Bottom, 220.0);
    assert_eq!(
        layout.drop_zone(egui::pos2(500.0, 650.0), screen, nav, dock),
        DockZone::Bottom
    );
    assert_eq!(
        layout.drop_zone(egui::pos2(500.0, 500.0), screen, nav, dock),
        DockZone::Floating
    );
}

#[test]
fn zone_rects_laisse_le_centre() {
    let layout = DockLayout {
        left_width: 520.0,
        right_width: 520.0,
        bottom_height: 520.0,
        ..DockLayout::default()
    };

    let rects = layout.zone_rects(screen(), 40.0, 52.0, egui::vec2(300.0, 200.0));
    let [left, right, bottom] = rects;

    assert_eq!(left.left(), 52.0);
    assert_eq!(left.width(), 520.0);
    assert_eq!(right.right(), 1000.0);
    assert_eq!(right.width(), 128.0);
    assert_eq!(left.width() + right.width(), 648.0);
    assert_eq!(1000.0 - 52.0 - left.width() - right.width(), 300.0);

    assert_eq!(bottom.height(), 520.0);
    assert_eq!(bottom.width(), 300.0);
    assert_eq!(bottom.left(), 572.0);
    assert_eq!(bottom.right(), 872.0);
    assert_eq!(bottom.top(), 280.0);

    let center_width = 1000.0 - 52.0 - left.width() - right.width();
    let center_height = 800.0 - 40.0 - bottom.height();
    assert!(center_width >= 300.0);
    assert!(center_height >= 200.0);
}

#[test]
fn resize_zone_borne() {
    let mut layout = DockLayout::default();

    layout.resize_zone(DockZone::Left, 10.0);
    assert_eq!(layout.left_width, 160.0);
    layout.resize_zone(DockZone::Left, 9000.0);
    assert_eq!(layout.left_width, 520.0);
    layout.resize_zone(DockZone::Right, 300.0);
    assert_eq!(layout.right_width, 300.0);
    layout.resize_zone(DockZone::Bottom, 10.0);
    assert_eq!(layout.bottom_height, 100.0);
    layout.resize_zone(DockZone::Bottom, 9000.0);
    assert_eq!(layout.bottom_height, 520.0);
    layout.resize_zone(DockZone::Bottom, -20.0);
    assert_eq!(layout.bottom_height, 100.0);

    let before = layout.clone();
    layout.resize_zone(DockZone::Floating, 400.0);
    layout.resize_zone(DockZone::Left, f32::NAN);
    assert_eq!(layout, before);
}

#[test]
fn sauvegarde_chargement_aller_retour() {
    let path = unique_temp_path("roundtrip");
    let mut layout = DockLayout::default();

    layout.resize_zone(DockZone::Left, 333.0);
    layout.resize_zone(DockZone::Right, 410.0);
    layout.resize_zone(DockZone::Bottom, 220.0);
    layout.tool_dock_edge = DockEdge::Left;
    layout.set_zone(PanelId::Settings, DockZone::Bottom, Some(0));
    layout.set_zone(PanelId::Layers, DockZone::Left, None);
    layout.set_zone(PanelId::Brush, DockZone::Right, Some(0));
    if let Some(brush) = layout.panel_mut(PanelId::Brush) {
        brush.open = false;
        brush.floating_pos = Some([12.5, -40.0]);
        brush.floating_size = Some([275.25, 140.75]);
    }

    layout
        .save_to_path(&path)
        .expect("première sauvegarde de la disposition");
    // Deuxième sauvegarde : la cible existe déjà (remplacement atomique).
    layout.resize_zone(DockZone::Left, 400.0);
    layout
        .save_to_path(&path)
        .expect("remplacement de la disposition");

    let loaded = DockLayout::load_from_path(&path);
    assert_eq!(loaded, layout);
    assert_eq!(loaded.left_width, 400.0);
    assert_eq!(loaded.right_width, 410.0);
    assert_eq!(loaded.bottom_height, 220.0);
    assert_eq!(loaded.tool_dock_edge, DockEdge::Left);
    assert!(!loaded.panel(PanelId::Brush).unwrap().open);
    assert_eq!(
        loaded.panel(PanelId::Brush).unwrap().floating_pos,
        Some([12.5, -40.0])
    );
    assert_eq!(
        loaded.panel(PanelId::Brush).unwrap().floating_size,
        Some([275.25, 140.75])
    );

    let _ = std::fs::remove_file(&path);
}

#[test]
fn fichier_corrompu_tolere() {
    let path = unique_temp_path("corrompu");
    let content = "\
version=1
left_width=pas-un-nombre
right_width=300
bottom_height=-5
cle_inconnue=42
ligne sans signe egal
panel.Color.zone=Nowhere
panel.Settings.zone=Bottom
panel.Settings.order=oops
panel.Layers.open=peut-etre
panel.Brush.floating_pos=1,2
panel.Brush.floating_size=oops
panel.Inconnu.zone=Left
panel.Brush.extra.champ=ignore
";
    std::fs::write(&path, content).expect("écriture du fichier corrompu");

    let layout = DockLayout::load_from_path(&path);
    assert_eq!(layout.left_width, 264.0);
    assert_eq!(layout.right_width, 300.0);
    assert_eq!(layout.bottom_height, 0.0);
    assert_eq!(layout.panels_in_zone(DockZone::Left), vec![PanelId::Color]);
    assert_eq!(
        layout.panels_in_zone(DockZone::Bottom),
        vec![PanelId::Settings]
    );
    assert_eq!(
        layout.panels_in_zone(DockZone::Floating),
        vec![PanelId::Brush]
    );
    assert!(layout.panel(PanelId::Layers).unwrap().open);
    assert_eq!(
        layout.panel(PanelId::Brush).unwrap().floating_pos,
        Some([1.0, 2.0])
    );
    assert_eq!(
        layout.panel(PanelId::Brush).unwrap().floating_size,
        Some([372.0, 500.0])
    );

    std::fs::write(&path, [0xFFu8, 0xFE, 0x00]).expect("écriture binaire invalide");
    assert_eq!(DockLayout::load_from_path(&path), DockLayout::default());

    let _ = std::fs::remove_file(&path);
}

#[test]
fn bord_du_dock_serialisation_aller_retour() {
    for edge in DockEdge::ALL {
        assert_eq!(DockEdge::parse(edge.as_str()), Some(edge));
        assert_eq!(
            edge.is_horizontal(),
            matches!(edge, DockEdge::Top | DockEdge::Bottom)
        );
    }
    assert_eq!(DockEdge::parse(" haut "), Some(DockEdge::Top));
    assert_eq!(DockEdge::parse("gauche"), Some(DockEdge::Left));
    assert_eq!(DockEdge::parse("inconnu"), None);

    // Un ancien fichier sans cle tool_dock reste au bord bas par defaut.
    let path = unique_temp_path("dock-edge");
    std::fs::write(&path, "version=2\nleft_width=300\ntool_dock=inconnu\n")
        .expect("écriture du fichier");
    let layout = DockLayout::load_from_path(&path);
    assert_eq!(layout.left_width, 300.0);
    assert_eq!(layout.tool_dock_edge, DockEdge::Bottom);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn fichier_absent_renvoie_defaut() {
    let path = unique_temp_path("absent");
    assert!(!path.exists());
    assert_eq!(DockLayout::load_from_path(&path), DockLayout::default());
}
