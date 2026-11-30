//! Fusion W3C Compositing and Blending Level 1 (modes séparables) et composition source-over.
//!
//! Espace colorimétrique : les textures et le framebuffer utilisent `Rgba8Unorm`.
//! Les composantes sont donc des valeurs non étiquetées, déjà encodées comme des
//! niveaux 8 bits (format sRGB-like), et la fusion est effectuée telles quelles,
//! sans conversion sRGB explicite, afin de préserver la compatibilité des fichiers `.agd`.
//! Les fonctions de perception (`delta_e_cie76`) effectuent, elles, une conversion
//! sRGB -> linéaire car la norme CIE Lab l'exige ; ce n'est pas le cas de la fusion.

/// Modes de fusion partagés par le shader WGSL et le format AGD.
/// Addition conserve l'identifiant historique 4.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendMode {
    #[default]
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Overlay = 3,
    /// Mode historique (`plus clair`) ; absent de la recommandation W3C.
    Add = 4,
    Darken = 5,
    Lighten = 6,
    ColorDodge = 7,
    ColorBurn = 8,
    HardLight = 9,
    SoftLight = 10,
    Difference = 11,
    Exclusion = 12,
}

impl BlendMode {
    pub const ALL: [BlendMode; 13] = [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Overlay,
        BlendMode::Add,
        BlendMode::Darken,
        BlendMode::Lighten,
        BlendMode::ColorDodge,
        BlendMode::ColorBurn,
        BlendMode::HardLight,
        BlendMode::SoftLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Multiply => "Produit (Multiply)",
            BlendMode::Screen => "Écran (Screen)",
            BlendMode::Overlay => "Incrustation (Overlay)",
            BlendMode::Add => "Addition (Add)",
            BlendMode::Darken => "Assombrir (Darken)",
            BlendMode::Lighten => "Éclaircir (Lighten)",
            BlendMode::ColorDodge => "Dodge de couleur (Color Dodge)",
            BlendMode::ColorBurn => "Brûler la couleur (Color Burn)",
            BlendMode::HardLight => "Lumière dure (Hard Light)",
            BlendMode::SoftLight => "Lumière douce (Soft Light)",
            BlendMode::Difference => "Différence (Difference)",
            BlendMode::Exclusion => "Exclusion (Exclusion)",
        }
    }

    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    pub const fn from_u32(value: u32) -> Self {
        match value {
            1 => Self::Multiply,
            2 => Self::Screen,
            3 => Self::Overlay,
            4 => Self::Add,
            5 => Self::Darken,
            6 => Self::Lighten,
            7 => Self::ColorDodge,
            8 => Self::ColorBurn,
            9 => Self::HardLight,
            10 => Self::SoftLight,
            11 => Self::Difference,
            12 => Self::Exclusion,
            _ => Self::Normal,
        }
    }
}

impl std::fmt::Display for BlendMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

const ALPHA_EPS: f32 = 0.00001;
const UNPREMUL_EPS: f32 = 0.0001;

fn clamp01(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Compense l'anti-aliasing du calque inférieur lors d'un écrêtage.
///
/// Un alpha de bord `c < 1` était appliqué deux fois : une fois pour composer
/// le calque inférieur, puis une seconde fois comme masque du calque supérieur.
/// La courbe `1 - (1 - c)^2` conserve `0 -> 0` et `1 -> 1` tout en restaurant
/// davantage de couverture sur les bords, ce qui supprime la frange sombre.
/// Doit rester identique à `clip_edge_coverage` dans `layer_blit.wgsl`.
pub fn clip_edge_coverage(clip_alpha: f32) -> f32 {
    let c = clamp01(clip_alpha);
    1.0 - (1.0 - c) * (1.0 - c)
}

fn hard_light(cb: f32, cs: f32) -> f32 {
    if cs <= 0.5 {
        2.0 * cb * cs
    } else {
        1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
    }
}

fn soft_light(cb: f32, cs: f32) -> f32 {
    let d = if cb <= 0.25 {
        ((16.0 * cb - 12.0) * cb + 4.0) * cb
    } else {
        cb.sqrt()
    };
    if cs <= 0.5 {
        cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
    } else {
        cb + (2.0 * cs - 1.0) * (d - cb)
    }
}

/// Fonction de mélange `B(Cb, Cs)` d'une seule composante, sur des couleurs
/// non prémultipliées (conformément à la spécification W3C).
pub fn blend_channel(mode: BlendMode, backdrop: f32, source: f32) -> f32 {
    let cb = clamp01(backdrop);
    let cs = clamp01(source);

    let result = match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => 1.0 - (1.0 - cb) * (1.0 - cs),
        // Overlay(Cb, Cs) = HardLight(Cs, Cb)
        BlendMode::Overlay => hard_light(cs, cb),
        BlendMode::Add => (cb + cs).min(1.0),
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cb == 0.0 {
                0.0
            } else if cs == 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cb == 1.0 {
                1.0
            } else if cs == 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => hard_light(cb, cs),
        BlendMode::SoftLight => soft_light(cb, cs),
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
    };

    clamp01(result)
}

/// Applique `B(Cb, Cs)` composante par composante sur des couleurs non prémultipliées.
pub fn blend_rgb(mode: BlendMode, backdrop: [f32; 3], source: [f32; 3]) -> [f32; 3] {
    [
        blend_channel(mode, backdrop[0], source[0]),
        blend_channel(mode, backdrop[1], source[1]),
        blend_channel(mode, backdrop[2], source[2]),
    ]
}

/// Composition source-over avec fusion, sur des RGBA non prémultipliés.
///
/// Séquence W3C : `Cr = (1 - Ab) * Cs + Ab * B(Cb, Cs)` puis
/// `Co = As * Cr + Ab * Cb * (1 - As)`, soit
/// `Co = (1 - Ab) * As * Cs + (1 - As) * Ab * Cb + As * Ab * B(Cb, Cs)`,
/// avec `Ao = As + Ab * (1 - As)`. Le résultat est non prémultiplié.
pub fn composite_straight(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
) -> [f32; 4] {
    composite_straight_clipped(mode, backdrop, source, layer_opacity, 1.0)
}

/// Variante avec écrêtage par l'alpha du calque immédiatement inférieur.
///
/// `clip_alpha` est l'alpha (0..=1) du calque du dessous au même pixel, tel que
/// stocké dans la texture, sans filtre de visibilité. Il multiplie `As`
/// exactement comme le fait `layer_blit.wgsl` lorsque `_pad0 = 1.0`. Pour un
/// calque de fond ou non écrêté, passer `1.0` (cf. [`composite_straight`]).
pub fn composite_straight_clipped(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
    clip_alpha: f32,
) -> [f32; 4] {
    composite_straight_masked(mode, backdrop, source, layer_opacity, 1.0, clip_alpha)
}

/// Variante avec masque 8 bits et écrêtage combinés.
///
/// `mask_alpha` (1 octet / 255) et `clip_alpha` multiplient l'alpha source
/// exactement comme `layer_blit.wgsl` : opacité x masque x écrêtage.
pub fn composite_straight_masked(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
    mask_alpha: f32,
    clip_alpha: f32,
) -> [f32; 4] {
    let ab = clamp01(backdrop[3]);
    let mut as_ = clamp01(source[3]) * clamp01(layer_opacity);
    if mask_alpha != 1.0 {
        as_ *= clamp01(mask_alpha);
    }
    if clip_alpha != 1.0 {
        as_ *= clamp01(clip_alpha);
    }

    if as_ <= ALPHA_EPS {
        return [
            clamp01(backdrop[0]),
            clamp01(backdrop[1]),
            clamp01(backdrop[2]),
            ab,
        ];
    }

    let cb = [
        clamp01(backdrop[0]),
        clamp01(backdrop[1]),
        clamp01(backdrop[2]),
    ];
    let cs = [clamp01(source[0]), clamp01(source[1]), clamp01(source[2])];
    let blended = blend_rgb(mode, cb, cs);
    let ao = clamp01(as_ + ab * (1.0 - as_));

    let mut out = [0.0; 4];
    for i in 0..3 {
        let premultiplied =
            cs[i] * as_ * (1.0 - ab) + cb[i] * ab * (1.0 - as_) + blended[i] * as_ * ab;
        out[i] = if ao > ALPHA_EPS {
            clamp01(premultiplied / ao)
        } else {
            0.0
        };
    }
    out[3] = ao;
    out
}

/// Dé-prémultiplie un pixel tel que stocké dans une texture `Rgba8Unorm`.
fn unpremultiply(pixel: [f32; 4]) -> [f32; 4] {
    let a = clamp01(pixel[3]);
    if a <= UNPREMUL_EPS {
        return [0.0, 0.0, 0.0, a];
    }
    [
        clamp01(pixel[0] / a),
        clamp01(pixel[1] / a),
        clamp01(pixel[2] / a),
        a,
    ]
}

/// Équivalent CPU exact du shader `layer_blit.wgsl` : entrées et sortie prémultipliées.
///
/// La couleur du calque est dé-prémultipliée avant `B(Cb, Cs)` ; l'opacité du
/// calque ne s'applique qu'à `As`, comme dans le shader.
pub fn composite_premultiplied(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
) -> [f32; 4] {
    composite_premultiplied_clipped(mode, backdrop, source, layer_opacity, 1.0)
}

/// Équivalent CPU du shader avec écrêtage : `clip_alpha` est l'alpha du calque
/// immédiatement inférieur (1.0 si aucun écrêtage).
pub fn composite_premultiplied_clipped(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
    clip_alpha: f32,
) -> [f32; 4] {
    composite_premultiplied_masked(mode, backdrop, source, layer_opacity, 1.0, clip_alpha)
}

/// Équivalent CPU exact du shader avec masque 8 bits et écrêtage cumulés.
pub fn composite_premultiplied_masked(
    mode: BlendMode,
    backdrop: [f32; 4],
    source: [f32; 4],
    layer_opacity: f32,
    mask_alpha: f32,
    clip_alpha: f32,
) -> [f32; 4] {
    let mut as_ = clamp01(source[3]) * clamp01(layer_opacity);
    if mask_alpha != 1.0 {
        as_ *= clamp01(mask_alpha);
    }
    if clip_alpha != 1.0 {
        as_ *= clamp01(clip_alpha);
    }
    if as_ <= ALPHA_EPS {
        return [
            clamp01(backdrop[0]),
            clamp01(backdrop[1]),
            clamp01(backdrop[2]),
            clamp01(backdrop[3]),
        ];
    }

    let out = composite_straight_masked(
        mode,
        unpremultiply(backdrop),
        unpremultiply(source),
        layer_opacity,
        mask_alpha,
        clip_alpha,
    );
    [
        clamp01(out[0] * out[3]),
        clamp01(out[1] * out[3]),
        clamp01(out[2] * out[3]),
        out[3],
    ]
}

/// Calque RGBA8 utilisé par le compositeur CPU.
#[derive(Debug, Clone)]
pub struct LayerData {
    pub id: usize,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    /// Même sémantique que `layer::Layer::clipping` : alpha du calque du dessous.
    pub clipping: bool,
    pub pixels: Vec<u8>,
    /// Masque 8 bits optionnel (1 octet par pixel, 255 = neutre).
    pub mask: Option<Vec<u8>>,
}

/// Pile de calques composing sur CPU avec les mêmes règles W3C que le shader
/// `layer_blit.wgsl`. Utile pour les aperçus, outils hors-GPU et validations.
#[derive(Debug, Clone)]
pub struct LayerStack {
    pub layers: Vec<LayerData>,
    pub width: u32,
    pub height: u32,
}

impl LayerStack {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            layers: Vec::new(),
            width,
            height,
        }
    }

    pub fn add_layer(&mut self, name: &str, blend_mode: BlendMode, opacity: f32) -> usize {
        let id = self.layers.len() + 1;
        let pixel_count = (self.width * self.height * 4) as usize;
        self.layers.push(LayerData {
            id,
            name: name.to_string(),
            visible: true,
            opacity,
            blend_mode,
            clipping: false,
            pixels: vec![0u8; pixel_count],
            mask: None,
        });
        self.layers.len() - 1
    }

    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx < self.layers.len().saturating_sub(1) {
            self.layers.swap(idx, idx + 1);
            true
        } else {
            false
        }
    }

    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx > 0 && idx < self.layers.len() {
            self.layers.swap(idx, idx - 1);
            true
        } else {
            false
        }
    }

    pub fn duplicate(&mut self, idx: usize) -> Option<usize> {
        if idx >= self.layers.len() {
            return None;
        }
        let mut clone = self.layers[idx].clone();
        clone.id = self.layers.len() + 1;
        clone.name = format!("{} (copie)", clone.name);
        self.layers.insert(idx + 1, clone);
        Some(idx + 1)
    }

    /// Composition source-over sur fond blanc opaque, dans l'ordre des calques.
    pub fn composite(&self) -> Vec<u8> {
        let pixel_count = (self.width * self.height) as usize;
        let mut final_buf = vec![255u8; pixel_count * 4];
        for (layer_idx, layer) in self.layers.iter().enumerate() {
            if !layer.visible || layer.opacity <= 0.0 {
                continue;
            }
            // Ces choix sont invariants sur tout le calque : les tester dans
            // la boucle de pixels coûterait deux branches par pixel.
            let clip_pixels = if layer.clipping && layer_idx > 0 {
                Some(self.layers[layer_idx - 1].pixels.as_slice())
            } else {
                None
            };
            let mask_pixels = layer.mask.as_deref();
            for i in 0..pixel_count {
                let base = i * 4;
                // Écrêtage : alpha compensé du calque immédiatement inférieur,
                // sans test de visibilité (identique au shader).
                let clip_alpha = match clip_pixels {
                    Some(pixels) => clip_edge_coverage(pixels[base + 3] as f32 / 255.0),
                    None => 1.0,
                };
                let mask_alpha = match mask_pixels {
                    Some(mask) => mask[i] as f32 / 255.0,
                    None => 1.0,
                };
                let dst = [
                    final_buf[base] as f32 / 255.0,
                    final_buf[base + 1] as f32 / 255.0,
                    final_buf[base + 2] as f32 / 255.0,
                    final_buf[base + 3] as f32 / 255.0,
                ];
                let src = [
                    layer.pixels[base] as f32 / 255.0,
                    layer.pixels[base + 1] as f32 / 255.0,
                    layer.pixels[base + 2] as f32 / 255.0,
                    layer.pixels[base + 3] as f32 / 255.0,
                ];
                let out = composite_straight_masked(
                    layer.blend_mode,
                    dst,
                    src,
                    layer.opacity,
                    mask_alpha,
                    clip_alpha,
                );
                final_buf[base] = (out[0] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 1] = (out[1] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 2] = (out[2] * 255.0).round().clamp(0.0, 255.0) as u8;
                final_buf[base + 3] = (out[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        final_buf
    }
}
