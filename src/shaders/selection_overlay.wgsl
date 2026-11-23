struct ViewportUniform {
    screen_size: vec2<f32>,
    canvas_size: vec2<f32>,
    pan: vec2<f32>,
    zoom: f32,
    anim_time: f32,
    has_selection: u32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0)
var<uniform> u_view: ViewportUniform;

@group(1) @binding(0)
var t_selection: texture_2d<f32>;
@group(1) @binding(1)
var s_selection: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) screen_pos: vec2<f32>,
};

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
    if (u_view.has_selection == 0u) {
        discard;
    }

    let screen_center = u_view.screen_size * 0.5;
    let canvas_pos = (in.screen_pos - screen_center - u_view.pan) / u_view.zoom + u_view.canvas_size * 0.5;
    let uv = canvas_pos / u_view.canvas_size;

    // En dehors de la toile
    if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        discard;
    }

    let center = textureSample(t_selection, s_selection, uv).r;

    // Détection de l'arête de sélection pour le chenillard (marching ants)
    let px = 1.0 / (u_view.canvas_size.x * u_view.zoom);
    let py = 1.0 / (u_view.canvas_size.y * u_view.zoom);

    let left = textureSample(t_selection, s_selection, uv - vec2<f32>(px, 0.0)).r;
    let right = textureSample(t_selection, s_selection, uv + vec2<f32>(px, 0.0)).r;
    let up = textureSample(t_selection, s_selection, uv - vec2<f32>(0.0, py)).r;
    let down = textureSample(t_selection, s_selection, uv + vec2<f32>(0.0, py)).r;

    let d_max = max(max(abs(center - left), abs(center - right)), max(abs(center - up), abs(center - down)));

    if (d_max > 0.15) {
        // Animation du chenillard en pointillés diagonaux noir et blanc
        let march = in.screen_pos.x + in.screen_pos.y + u_view.anim_time * 40.0;
        let bit = floor(fract(march / 10.0) * 2.0);
        if (bit == 0.0) {
            return vec4<f32>(0.0, 0.0, 0.0, 0.95);
        } else {
            return vec4<f32>(1.0, 1.0, 1.0, 0.95);
        }
    }

    // Zone non sélectionnée : léger estompage semi-transparent pour détacher la sélection
    if (center < 0.2) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.08);
    }

    discard;
}
