struct CutoutUniform {
    origin: vec2<f32>,
    size: vec2<f32>,
    has_selection: u32,
    _pad0: f32,
    _pad1: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u_cutout: CutoutUniform;

@group(1) @binding(0)
var t_layer: texture_2d<f32>;

@group(1) @binding(1)
var t_mask: texture_2d<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0)
    );
    out.position = vec4<f32>(pos[vertex_index], 0.0, 1.0);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let local_coord = vec2<i32>(i32(in.position.x), i32(in.position.y));
    let canvas_coord = vec2<i32>(i32(u_cutout.origin.x) + local_coord.x, i32(u_cutout.origin.y) + local_coord.y);

    let color = textureLoad(t_layer, canvas_coord, 0);

    if (u_cutout.has_selection != 0u) {
        let mask = textureLoad(t_mask, canvas_coord, 0).r;
        if (mask < 0.5) {
            discard;
        }
    }

    return color;
}
