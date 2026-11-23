struct CanvasUniform {
    canvas_size: vec2<f32>,
    has_selection: u32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> canvas_info: CanvasUniform;

@group(1) @binding(0)
var t_atlas: texture_2d_array<f32>;
@group(1) @binding(1)
var s_atlas: sampler;

@group(2) @binding(0)
var t_selection: texture_2d<f32>;
@group(2) @binding(1)
var s_selection: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_index: u32,
    // Instance attributes (alignés sur 64 octets dans DabInstance)
    @location(0) dab_pos: vec2<f32>,
    @location(1) dab_radius: f32,
    @location(2) dab_hardness: f32,
    @location(3) dab_color: vec4<f32>,
    @location(4) dab_angle: f32,
    @location(5) dab_type: u32,
    @location(6) dab_tilt: vec2<f32>,
    @location(7) dab_erase: u32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) hardness: f32,
    @location(2) color: vec4<f32>,
    @location(3) @interpolate(flat) brush_type: u32,
    @location(4) @interpolate(flat) erase: u32,
    @location(5) world_pos: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;

    var offsets = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );

    let base_offset = offsets[in.vertex_index];

    // Modulation de l'ellipticité et de l'étalement selon l'inclinaison S-Pen (tiltX, tiltY)
    let tilt_scale = vec2<f32>(
        1.0 + abs(in.dab_tilt.x) * 0.75,
        1.0 + abs(in.dab_tilt.y) * 0.75,
    );
    let scaled_offset = base_offset * tilt_scale;

    // Pour les brosses isotropes (Pinceau rond 0, Crayon 1, Aérographe 3), rotation nulle
    // pour garantir une stabilité physique parfaite sans crénelage ni chevrons
    var angle = in.dab_angle;
    if (in.dab_type == 0u || in.dab_type == 1u || in.dab_type == 3u) {
        angle = 0.0;
    }

    // Matrice de rotation 2D selon l'angle theta lissé de la trajectoire
    let cos_t = cos(angle);
    let sin_t = sin(angle);
    let rot_mat = mat2x2<f32>(
        vec2<f32>(cos_t, sin_t),
        vec2<f32>(-sin_t, cos_t),
    );

    let rotated_offset = rot_mat * scaled_offset;
    let world_pos = in.dab_pos + rotated_offset * in.dab_radius;

    let ndc_x = (world_pos.x / canvas_info.canvas_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (world_pos.y / canvas_info.canvas_size.y) * 2.0;

    out.position = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = base_offset;
    out.hardness = in.dab_hardness;
    out.color = in.dab_color;
    out.brush_type = in.dab_type;
    out.erase = in.dab_erase;
    out.world_pos = world_pos;
    return out;
}

fn hash12(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let p3_mod = p3 + dot(p3, p3.yzx + 33.33);
    return fract((p3_mod.x + p3_mod.y) * p3_mod.z);
}

fn smooth_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);

    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));

    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

/// Simulation multi-échelle réaliste du grain de papier pour crayon graphite / fusain
/// Combine grandes fibres de cellulose, micro-reliefs rugueux et granulation cristalline stochastique
fn graphite_paper_tooth(pos: vec2<f32>) -> f32 {
    // 1. Grandes fibres de papier croquis (orientation et ondulation)
    let n1 = smooth_noise(pos * 0.22);
    // 2. Grain de papier moyen (crêtes et creux où le graphite s'accroche)
    let n2 = smooth_noise(pos * 0.65);
    // 3. Rugosité fine et micropores
    let n3 = smooth_noise(pos * 1.85);
    // 4. Particules et cristaux de graphite stochastiques à haute fréquence
    let n4 = hash12(floor(pos * 1.4));

    return 0.35 * n1 + 0.30 * n2 + 0.20 * n3 + 0.15 * n4;
}

fn eval_hardness(dist: f32, hardness: f32) -> f32 {
    let d = clamp(dist, 0.0, 1.0);
    if (hardness >= 0.98) {
        if (d <= 1.0) {
            return 1.0;
        } else {
            return 0.0;
        }
    }
    let h = clamp(hardness, 0.0, 0.98);
    if (d <= h) {
        return 1.0;
    }
    let t = (d - h) / (1.0 - h);
    let s = t * t * (3.0 - 2.0 * t);
    return 1.0 - s;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let dist = length(in.uv);
    if (dist > 1.414) {
        discard;
    }

    // Coordonnées de texture centrées [0.0, 1.0]
    let tex_coords = in.uv * 0.5 + vec2<f32>(0.5, 0.5);
    let mask_val = textureSample(t_atlas, s_atlas, tex_coords, i32(in.brush_type)).r;

    var alpha: f32;
    if (in.brush_type == 0u) {
        // Pinceau standard rond : disque géométrique analytique précis
        // À dureté >= 0.98 (100%), découpe franche au pixel sans dégradé ni flou
        if (dist > 1.0) {
            discard;
        }
        if (in.hardness >= 0.98) {
            alpha = in.color.a;
        } else {
            let falloff = eval_hardness(dist, in.hardness);
            alpha = in.color.a * falloff;
        }
    } else if (in.brush_type == 1u) {
        // Crayon graphite : texture organique réaliste avec grain de papier, porosité et rugosité
        let tooth = graphite_paper_tooth(in.world_pos);

        // Micro-rugosité du contour de la mine pour briser l'aspect circulaire artificiel
        let micro_jitter = (hash12(floor(in.world_pos * 0.8)) - 0.5) * 0.12;
        let effective_dist = dist + micro_jitter;
        if (effective_dist > 1.0) {
            discard;
        }

        // Profil d'atténuation de la mine selon la dureté
        let tip_profile = eval_hardness(effective_dist, in.hardness);

        // Seuil d'accroche du graphite selon la pression (color.a) :
        // À faible pression, le graphite n'accroche que sur les crêtes du papier (hachures aérées)
        // À forte pression, il remplit les creux tout en préservant le grain authentique
        let pressure = in.color.a;
        let threshold = mix(0.70, 0.20, pressure * tip_profile);
        let coverage = smoothstep(threshold - 0.22, threshold + 0.22, tooth);

        if (coverage <= 0.01) {
            discard;
        }

        alpha = pressure * tip_profile * coverage;
    } else if (in.brush_type == 2u) {
        // Plume à encre (2) : binarisation stricte pour éliminer le banding et le flou
        if (mask_val < 0.5) {
            discard;
        }
        alpha = in.color.a;
    } else if (in.brush_type == 3u) {
        // Aérographe doux : la dureté module la concentration du jet
        if (dist > 1.0) {
            discard;
        }
        if (in.hardness >= 0.98) {
            alpha = in.color.a;
        } else {
            let gamma = mix(2.5, 0.6, in.hardness);
            let d = clamp(dist, 0.0, 1.0);
            let air_falloff = pow(max(1.0 - d * d, 0.0), gamma);
            alpha = in.color.a * air_falloff;
        }
    } else {
        // Feutre (4) : masque vectoriel binarisé à 100% de dureté
        if (in.hardness >= 0.98) {
            if (mask_val < 0.5) {
                discard;
            }
            alpha = in.color.a;
        } else {
            if (mask_val <= 0.001) {
                discard;
            }
            let falloff = eval_hardness(dist, in.hardness);
            alpha = in.color.a * mask_val * falloff;
        }
    }

    // Restriction stricte de la peinture et de la gomme à l'intérieur de la sélection active
    if (canvas_info.has_selection == 1u) {
        let sel_uv = in.world_pos / canvas_info.canvas_size;
        if (sel_uv.x >= 0.0 && sel_uv.x <= 1.0 && sel_uv.y >= 0.0 && sel_uv.y <= 1.0) {
            let sel_val = textureSample(t_selection, s_selection, sel_uv).r;
            alpha = alpha * sel_val;
        } else {
            alpha = 0.0;
        }
    }

    if (alpha <= 0.001) {
        discard;
    }

    // Pour la gomme : masque d'effacement pur
    if (in.erase == 1u) {
        return vec4<f32>(alpha, alpha, alpha, alpha);
    }

    // Couleurs pré-multipliées pour que l'opération Max conserve une opacité uniforme sans sur-accumulation
    return vec4<f32>(in.color.rgb * alpha, alpha);
}
