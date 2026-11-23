//! Brush, Spline, and Geometric Tracing Test Helpers
#![allow(dead_code)]

#[path = "../../src/brush.rs"]
pub mod brush_src;

pub use brush_src::{
    catmull_rom, catmull_rom_derivative, generate_brush_mask_layer, BrushMode, BrushSettings,
    BrushType, DabInstance, StrokeInterpolator, StrokePoint, BRUSH_ATLAS_HEIGHT,
    BRUSH_ATLAS_LAYERS, BRUSH_ATLAS_WIDTH,
};

/// Computes trajectory angular tangent theta = atan2(dy, dx)
/// Falls back to `prev_angle` when displacement is zero (dx == 0 && dy == 0)
pub fn compute_tangent_angle(dx: f32, dy: f32, prev_angle: f32) -> f32 {
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        prev_angle
    } else {
        dy.atan2(dx)
    }
}

/// Applies 2D rotation matrix:
/// [x'] = [cos(theta) -sin(theta)] [x]
/// [y']   [sin(theta)  cos(theta)] [y]
pub fn rotate_2d(point: [f32; 2], theta: f32) -> [f32; 2] {
    let cos_t = theta.cos();
    let sin_t = theta.sin();
    [
        point[0] * cos_t - point[1] * sin_t,
        point[0] * sin_t + point[1] * cos_t,
    ]
}

/// Calculates tilt modulation factor from S-Pen tilt vector (tiltX, tiltY)
/// Clamps inputs to [-1.0, 1.0] and computes deformation magnitude
pub fn tilt_modulation_factor(tilt: [f32; 2]) -> f32 {
    let tx = tilt[0].clamp(-1.0, 1.0);
    let ty = tilt[1].clamp(-1.0, 1.0);
    (1.0 + tx * tx + ty * ty).sqrt()
}

/// Radial hardness profile evaluation for dabs
pub fn evaluate_radial_hardness(dist_norm: f32, hardness: f32) -> f32 {
    let d = dist_norm.clamp(0.0, 1.0);
    let h = hardness.clamp(0.0, 1.0);
    if d <= h {
        1.0
    } else if h >= 1.0 {
        0.0
    } else {
        let t = (d - h) / (1.0 - h);
        (1.0 - t).clamp(0.0, 1.0)
    }
}
