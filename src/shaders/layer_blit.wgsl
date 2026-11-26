struct LayerUniform {
    opacity: f32,
    blend_mode: u32,
    _pad0: f32,
    _pad1: f32,
    _extra_pad: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u_layer: LayerUniform;
@group(0) @binding(1) var t_dst: texture_2d<f32>;
@group(0) @binding(2) var t_src: texture_2d<f32>;
@group(0) @binding(3) var s_layer: sampler;
// Alpha du calque immédiatement inférieur, utilisé uniquement si _pad0 = 1.0.
@group(0) @binding(4) var t_clip: texture_2d<f32>;
// Masque 8 bits du calque (R8Unorm, 1.0 = neutre). L'absence de masque est
// représentée par une texture 1x1 blanche.
@group(0) @binding(5) var t_mask: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index << 1u) & 2) * 2.0 - 1.0;
    let y = f32(i32(vertex_index & 2u) * -2) + 1.0;
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

// B(Cb, Cs) pour les modes séparables W3C Compositing and Blending Level 1.
// Cb et Cs sont des couleurs NON prémultipliées dans [0, 1].
// Identifiants 0..=4 : compatibilité avec layer::BlendMode (Add = 4).
// 5..=12 : Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight,
//          Difference, Exclusion.
fn blend_channel(mode: u32, cb_in: f32, cs_in: f32) -> f32 {
    let cb = clamp(cb_in, 0.0, 1.0);
    let cs = clamp(cs_in, 0.0, 1.0);
    var b: f32 = cs;

    switch (mode) {
        case 0u: { // Normal
            b = cs;
            break;
        }
        case 1u: { // Multiply
            b = cb * cs;
            break;
        }
        case 2u: { // Screen
            b = 1.0 - (1.0 - cb) * (1.0 - cs);
            break;
        }
        case 3u: { // Overlay = HardLight(Cs, Cb)
            if (cb <= 0.5) {
                b = 2.0 * cb * cs;
            } else {
                b = 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs);
            }
            break;
        }
        case 4u: { // Add (mode historique, hors W3C)
            b = min(cb + cs, 1.0);
            break;
        }
        case 5u: { // Darken
            b = min(cb, cs);
            break;
        }
        case 6u: { // Lighten
            b = max(cb, cs);
            break;
        }
        case 7u: { // Color-dodge
            if (cb == 0.0) {
                b = 0.0;
            } else if (cs == 1.0) {
                b = 1.0;
            } else {
                b = min(cb / max(1.0 - cs, 0.000001), 1.0);
            }
            break;
        }
        case 8u: { // Color-burn
            if (cb == 1.0) {
                b = 1.0;
            } else if (cs == 0.0) {
                b = 0.0;
            } else {
                b = 1.0 - min((1.0 - cb) / max(cs, 0.000001), 1.0);
            }
            break;
        }
        case 9u: { // Hard-light
            if (cs <= 0.5) {
                b = 2.0 * cb * cs;
            } else {
                b = 1.0 - 2.0 * (1.0 - cb) * (1.0 - cs);
            }
            break;
        }
        case 10u: { // Soft-light
            let d = select(sqrt(cb), ((16.0 * cb - 12.0) * cb + 4.0) * cb, cb <= 0.25);
            if (cs <= 0.5) {
                b = cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb);
            } else {
                b = cb + (2.0 * cs - 1.0) * (d - cb);
            }
            break;
        }
        case 11u: { // Difference
            b = abs(cb - cs);
            break;
        }
        case 12u: { // Exclusion
            b = cb + cs - 2.0 * cb * cs;
            break;
        }
        default: { // Mode inconnu : Normal
            b = cs;
            break;
        }
    }

    return clamp(b, 0.0, 1.0);
}

// Compensation du bord écrêté, strictement identique à
// `blend::clip_edge_coverage` côté CPU. Sans cela l'alpha anti-aliasé du
// calque inférieur est appliqué deux fois et assombrit la frange du calque
// supérieur.
fn clip_edge_coverage(clip_in: f32) -> f32 {
    let c = clamp(clip_in, 0.0, 1.0);
    return 1.0 - (1.0 - c) * (1.0 - c);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dst_col = textureSample(t_dst, s_layer, in.uv);
    let src_col = textureSample(t_src, s_layer, in.uv);
    // Écrêtage : multiplier l'alpha source effectif par l'alpha compensé du
    // backdrop (calque du dessous) quand _pad0 est positionné. La courbe évite
    // la double atténuation des bords anti-aliasés. Aucun filtre de visibilité
    // n'est appliqué : c'est le compositeur qui fournit la vue.
    var clip_alpha = 1.0;
    if (u_layer._pad0 >= 0.5) {
        clip_alpha = clip_edge_coverage(textureSample(t_clip, s_layer, in.uv).a);
    }
    // Ordre effectif : opacité x masque x écrêtage (produit commutatif).
    // Le masque n'est échantillonné que lorsqu'il existe (_pad1 = 1).
    var mask_alpha = 1.0;
    if (u_layer._pad1 >= 0.5) {
        mask_alpha = clamp(textureSample(t_mask, s_layer, in.uv).r, 0.0, 1.0);
    }
    let src_alpha = clamp(
        src_col.a * u_layer.opacity * mask_alpha * clip_alpha,
        0.0,
        1.0
    );
    let dst_alpha = clamp(dst_col.a, 0.0, 1.0);

    // Un calque totalement transparent ne modifie pas l'accumulateur.
    if (src_alpha <= 0.00001) {
        return dst_col;
    }

    // Les textures sont prémultipliées : on restaure les couleurs non
    // prémultipliées exigées par la spécification avant d'appliquer B(Cb, Cs).
    let src_rgb = clamp(
        src_col.rgb / max(src_col.a, 0.0001),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    let dst_rgb = clamp(
        dst_col.rgb / max(dst_col.a, 0.0001),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );

    let blended = vec3<f32>(
        blend_channel(u_layer.blend_mode, dst_rgb.r, src_rgb.r),
        blend_channel(u_layer.blend_mode, dst_rgb.g, src_rgb.g),
        blend_channel(u_layer.blend_mode, dst_rgb.b, src_rgb.b),
    );

    // Co = (1 - Ab) * As * Cs + (1 - As) * Ab * Cb + As * Ab * B(Cb, Cs)
    let out_rgb = src_rgb * src_alpha * (1.0 - dst_alpha)
        + dst_rgb * dst_alpha * (1.0 - src_alpha)
        + blended * src_alpha * dst_alpha;

    // Ao = As + Ab * (1 - As), puis stockage prémultiplié dans Rgba8Unorm.
    let out_a = clamp(src_alpha + dst_alpha * (1.0 - src_alpha), 0.0, 1.0);
    return vec4<f32>(
        clamp(out_rgb, vec3<f32>(0.0), vec3<f32>(1.0)),
        out_a,
    );
}
