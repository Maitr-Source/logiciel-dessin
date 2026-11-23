struct TransformUniform {
    canvas_size: vec2<f32>,
    dest_pos: vec2<f32>,     // Centre de la boîte sur le canevas
    dest_size: vec2<f32>,    // Dimensions mises à l'échelle
    src_size: vec2<f32>,     // Dimensions d'origine de la texture
    angle: f32,              // Angle de rotation en radians
    flip_h: u32,             // 1 = Miroir Horizontal
    flip_v: u32,             // 1 = Miroir Vertical
    opacity: f32,
};

@group(0) @binding(0)
var<uniform> u_transform: TransformUniform;

@group(1) @binding(0)
var t_floating: texture_2d<f32>;
@group(1) @binding(1)
var s_floating: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;

    var base_quad = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5),
        vec2<f32>( 0.5, -0.5),
        vec2<f32>( 0.5,  0.5),
        vec2<f32>(-0.5, -0.5),
        vec2<f32>( 0.5,  0.5),
        vec2<f32>(-0.5,  0.5),
    );

    let local_pt = base_quad[vertex_index];

    // Calcul UV avec inversion miroir optionnelle
    var u = local_pt.x + 0.5;
    var v = local_pt.y + 0.5;
    if (u_transform.flip_h == 1u) {
        u = 1.0 - u;
    }
    if (u_transform.flip_v == 1u) {
        v = 1.0 - v;
    }
    out.uv = vec2<f32>(u, v);

    // Mise à l'échelle
    let scaled = local_pt * u_transform.dest_size;

    // Rotation
    let cos_a = cos(u_transform.angle);
    let sin_a = sin(u_transform.angle);
    let rotated = vec2<f32>(
        scaled.x * cos_a - scaled.y * sin_a,
        scaled.x * sin_a + scaled.y * cos_a
    );

    // Translation au centre cible
    let world_pos = u_transform.dest_pos + rotated;

    // Projection NDC [-1.0, 1.0]
    let ndc_x = (world_pos.x / u_transform.canvas_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (world_pos.y / u_transform.canvas_size.y) * 2.0;

    out.position = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.uv.x < 0.0 || in.uv.x > 1.0 || in.uv.y < 0.0 || in.uv.y > 1.0) {
        discard;
    }

    let color = textureSample(t_floating, s_floating, in.uv);
    if (color.a <= 0.001) {
        discard;
    }

    return color * u_transform.opacity;
}
