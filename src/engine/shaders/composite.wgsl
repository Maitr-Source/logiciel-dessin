struct ViewportUniform {
    screen_size: vec2<f32>,
    canvas_size: vec2<f32>,
    pan: vec2<f32>,
    zoom: f32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> u_view: ViewportUniform;

@group(1) @binding(0)
var t_canvas: texture_2d<f32>;
@group(1) @binding(1)
var s_canvas: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) screen_pos: vec2<f32>,
};

// Conversion sRGB vers Linear (évite la double correction gamma sur les surfaces _Srgb)
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let higher = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    let lower = c / 12.92;
    let cutoff = step(vec3<f32>(0.04045), c);
    return mix(lower, higher, cutoff);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index << 1u) & 2) * 2.0 - 1.0;
    let y = f32(i32(vertex_index & 2u) * -2) + 1.0;
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.screen_pos = vec2<f32>((x + 1.0) * 0.5 * u_view.screen_size.x, (1.0 - y) * 0.5 * u_view.screen_size.y);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let screen_center = u_view.screen_size * 0.5;
    let canvas_pos = (in.screen_pos - screen_center - u_view.pan) / u_view.zoom + u_view.canvas_size * 0.5;
    let uv = canvas_pos / u_view.canvas_size;

    let app_bg = vec3<f32>(0.12, 0.12, 0.13);

    // En dehors de la toile
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        let dist_x = max(0.0 - canvas_pos.x, canvas_pos.x - u_view.canvas_size.x) * u_view.zoom;
        let dist_y = max(0.0 - canvas_pos.y, canvas_pos.y - u_view.canvas_size.y) * u_view.zoom;
        let shadow_dist = max(dist_x, dist_y);
        if (shadow_dist < 8.0) {
            let shadow_alpha = (1.0 - shadow_dist / 8.0) * 0.35;
            let final_bg = mix(app_bg, vec3<f32>(0.0, 0.0, 0.0), shadow_alpha);
            return vec4<f32>(srgb_to_linear(final_bg), 1.0);
        }
        return vec4<f32>(srgb_to_linear(app_bg), 1.0);
    }

    // Damier de transparence (checkerboard)
    let check_size = 16.0;
    let cx = i32(floor(canvas_pos.x / check_size));
    let cy = i32(floor(canvas_pos.y / check_size));
    let is_light = ((cx + cy) & 1) == 0;
    let check_color = select(vec3<f32>(0.86, 0.86, 0.88), vec3<f32>(0.96, 0.96, 0.98), is_light);

    let canvas_tex_color = textureSample(t_canvas, s_canvas, uv);

    // Fusion en sRGB avec gestion de la transparence
    let final_srgb = check_color * (1.0 - canvas_tex_color.a) + canvas_tex_color.rgb;

    // Conversion en linéaire pour la surface cible sRGB matérielle
    return vec4<f32>(srgb_to_linear(clamp(final_srgb, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0);
}
