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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var dst_col = textureSample(t_dst, s_layer, in.uv);
    var src_col = textureSample(t_src, s_layer, in.uv);
    let src_alpha = clamp(src_col.a * u_layer.opacity, 0.0, 1.0);
    let dst_alpha = clamp(dst_col.a, 0.0, 1.0);

    // Si le calque est totalement transparent à cet endroit, conserver l'accumulateur
    if (src_alpha <= 0.00001) {
        return dst_col;
    }

    // Dé-prémultiplication des couleurs pour appliquer les formules de fusion dans l'espace RGB [0, 1]
    let src_rgb = select(vec3<f32>(0.0), src_col.rgb / src_col.a, src_col.a > 0.0001);
    let dst_rgb = select(vec3<f32>(0.0), dst_col.rgb / dst_col.a, dst_col.a > 0.0001);

    // Si la destination est entièrement transparente, le résultat est directement la source
    if (dst_alpha <= 0.00001) {
        return vec4<f32>(src_rgb * src_alpha, src_alpha);
    }

    var blended: vec3<f32>;
    switch (u_layer.blend_mode) {
        case 0u: { // Normal
            blended = src_rgb;
        }
        case 1u: { // Produit (Multiply)
            blended = dst_rgb * src_rgb;
        }
        case 2u: { // Écran (Screen)
            blended = vec3<f32>(1.0) - (vec3<f32>(1.0) - dst_rgb) * (vec3<f32>(1.0) - src_rgb);
        }
        case 3u: { // Incrustation (Overlay)
            var res = vec3<f32>(0.0);
            for (var c = 0; c < 3; c = c + 1) {
                let d = dst_rgb[c];
                let s = src_rgb[c];
                if (d < 0.5) {
                    res[c] = 2.0 * d * s;
                } else {
                    res[c] = 1.0 - 2.0 * (1.0 - d) * (1.0 - s);
                }
            }
            blended = res;
        }
        case 4u: { // Addition (Add)
            blended = min(dst_rgb + src_rgb, vec3<f32>(1.0));
        }
        default: {
            blended = src_rgb;
        }
    }

    // Modulation par l'opacité du calque (interpolation entre destination et couleur fusionnée)
    let mixed_rgb = mix(dst_rgb, blended, src_alpha);

    // Composition alpha Porter-Duff Over
    let out_a = clamp(src_alpha + dst_alpha * (1.0 - src_alpha), 0.0, 1.0);

    // Prémultiplication pour le stockage dans l'accumulateur
    let out_rgb = clamp(mixed_rgb * out_a, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out_rgb, out_a);
}
