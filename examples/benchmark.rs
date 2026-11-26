//! Harnais de benchmark autonome (PHASE 0).
//!
//! Usage :
//!   cargo run --release --example benchmark -j 1 -- \
//!       --scenario flood --size 512 --iterations 3 --out bench.csv \
//!       [--variant NAME] [--expansion N] [--tolerance F] [--selection on|off] \
//!       [--layers N] [--hovers N]
//!
//! Chaque invocation mesure un scenario, ajoute une ligne CSV et n'ecrit aucun
//! fichier source. Les operations GPU sont synchronisees via l'index de
//! soumission renvoye par `queue.submit` (avec repli sur un poll borne).

#![allow(dead_code)]

use logiciel_dessin::{
    app::DrawingApp,
    blend::{BlendMode, LayerStack},
    brush::{BrushSettings, StrokeInterpolator, StrokePoint, SymmetryMode, expand_symmetry},
    canvas::Canvas,
    flood_fill::FloodFillSettings,
    project::{AgdLayer, AgdProject, load_agd, save_agd},
    selection::{SelectionMode, compute_selection_bounds},
    shape::{ShapeKind, ShapeSettings, dabs_from_mask, rasterize_shape},
};
use std::{
    borrow::Cow,
    env,
    fs::{self, OpenOptions},
    hint::black_box,
    io::{self, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

const WARMUP_RUNS: usize = 3;
const ALL_BLEND_MODES: [BlendMode; 13] = [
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

const USAGE: &str = "options: --scenario <flood|stroke|frame|blend|composite|composite74|selection|loupe|agd|shape100|shape1000|invalid> --size <N> --iterations <N> --out <PATH> [--variant <NAME>] [--symmetry <none|horizontal|vertical|quad|r2|r4|r8>] [--expansion <0..5>] [--tolerance <0..1>] [--selection <on|off>] [--layers <N>] [--hovers <N>]";

#[derive(Debug, Clone)]
struct Config {
    scenario: String,
    size: u32,
    iterations: usize,
    out: PathBuf,
    variant: String,
    symmetry: SymmetryMode,
    expansion: u32,
    tolerance: f32,
    selection: bool,
    layers: usize,
    hovers: usize,
}

#[derive(Debug, Clone, Copy)]
struct Stats {
    median_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
}

mod headless {
    use std::sync::OnceLock;
    use wgpu::{Device, Queue};

    static GPU_CONTEXT: OnceLock<Option<(Device, Queue)>> = OnceLock::new();

    /// Contexte GPU headless identique a `tests/common/mod.rs`.
    pub fn get_headless_gpu() -> Option<(&'static Device, &'static Queue)> {
        GPU_CONTEXT
            .get_or_init(|| {
                let instance = wgpu::Instance::default();
                let adapter =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::default(),
                        compatible_surface: None,
                        force_fallback_adapter: false,
                        ..Default::default()
                    }))
                    .or_else(|_| {
                        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                            power_preference: wgpu::PowerPreference::default(),
                            compatible_surface: None,
                            force_fallback_adapter: true,
                            ..Default::default()
                        }))
                    })
                    .ok()?;

                let (device, queue) =
                    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                        label: Some("Benchmark Headless Device"),
                        required_features: wgpu::Features::empty(),
                        required_limits: wgpu::Limits::default(),
                        memory_hints: wgpu::MemoryHints::default(),
                        ..Default::default()
                    }))
                    .ok()?;

                Some((device, queue))
            })
            .as_ref()
            .map(|(device, queue)| (device, queue))
    }
}

fn main() {
    let config = match parse_args() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("[benchmark] arguments invalides : {message}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };

    if let Err(error) = run(&config) {
        eprintln!("[benchmark] echec : {error}");
        std::process::exit(1);
    }
}

fn run(config: &Config) -> Result<(), String> {
    let (stats, notes) = execute(config)?;
    write_result(config, stats.as_ref(), &notes)
        .map_err(|error| format!("impossible d'ecrire {:?} : {error}", config.out.as_os_str()))
}

fn execute(config: &Config) -> Result<(Option<Stats>, String), String> {
    let Some((device, queue)) = headless::get_headless_gpu() else {
        return Ok((
            None,
            format!(
                "SKIP aucun adaptateur wgpu headless; scenario={}; variant={}",
                config.scenario, config.variant
            ),
        ));
    };

    match config.scenario.as_str() {
        "flood" => run_flood(config, device, queue),
        "stroke" => run_stroke(config, device, queue),
        "frame" => run_frame(config, device, queue),
        "blend" => run_blend(config),
        "composite" => run_composite(config, device, queue),
        "composite74" => {
            let mut dedicated = config.clone();
            dedicated.layers = 74;
            run_composite(&dedicated, device, queue)
        }
        "selection" => run_selection(config, device, queue),
        "loupe" => run_loupe(config, device, queue),
        "agd" => run_agd(config),
        "shape100" => run_shapes(config, device, queue, 100),
        "shape1000" => run_shapes(config, device, queue, 1000),
        "invalid" => run_invalid(config),
        other => Err(format!("scenario inconnu : {other}")),
    }
}

// ---------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------

fn run_flood(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let mut canvas = Canvas::new(device, queue, size, size);
    let source = flood_source(size);
    let selection_rect = [0.0, 0.0, (size / 2).saturating_sub(8) as f32, size as f32];
    let seed = [(size / 8) as f32, (size / 2) as f32];
    let settings = FloodFillSettings {
        tolerance: config.tolerance,
        feather: 0.02,
        expansion: config.expansion.min(5),
        opacity: 1.0,
        sample_all_layers: false,
    };

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.undo_stack.clear();
            canvas.redo_stack.clear();
            upload_rgba(
                queue,
                &canvas.layers[canvas.active_layer].texture,
                size,
                size,
                &source,
            );
            if config.selection {
                canvas.apply_rect_selection(queue, selection_rect, SelectionMode::Replace);
            } else {
                canvas.clear_selection(queue);
            }
            sync_queue(device, queue);
            return;
        }

        let filled = canvas.flood_fill(
            device,
            queue,
            seed[0],
            seed[1],
            [1.0, 0.15, 0.2, 1.0],
            &settings,
        );
        black_box(filled);
    });

    let notes = format!(
        "path=Canvas::flood_fill;expansion={};tolerance={:.2};feather=0.02;selection={};seed={:.0},{:.0};sync=submission_index",
        settings.expansion,
        settings.tolerance,
        if config.selection { "on" } else { "off" },
        seed[0],
        seed[1]
    );
    Ok((Some(stats), notes))
}

fn run_stroke(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let erase = config.variant.eq_ignore_ascii_case("erase");
    let dabs = expand_symmetry(&build_stroke_dabs(size, erase), config.symmetry, size, size);
    let mut canvas = Canvas::new(device, queue, size, size);
    let transparent = vec![0u8; (size as usize) * (size as usize) * 4];

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.undo_stack.clear();
            canvas.redo_stack.clear();
            upload_rgba(
                queue,
                &canvas.layers[canvas.active_layer].texture,
                size,
                size,
                &transparent,
            );
            sync_queue(device, queue);
            return;
        }

        canvas.draw_dabs(queue, device, &dabs, erase);
        canvas.commit_stroke(queue, device);
        sync_queue(device, queue);
    });

    let notes = format!(
        "path=Canvas::draw_dabs+commit_stroke;dabs={};erase={};symmetry={};sync=submission_index",
        dabs.len(),
        erase,
        config.symmetry.name()
    );
    Ok((Some(stats), notes))
}

/// Mesure le travail CPU/GPU réellement effectué pendant une frame de tracé :
/// upload des nouveaux dabs, rendu du stroke et recomposition complète.
fn run_frame(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let mut canvas = Canvas::new(device, queue, size, size);
    for index in 2..config.layers.max(1) {
        canvas.add_layer(device, queue, format!("Bench Frame {index}"));
    }

    let source = build_stroke_dabs(size, false);
    let batch_len = source.len().clamp(1, 64);
    let dabs = expand_symmetry(&source[..batch_len], config.symmetry, size, size);
    let transparent = vec![0u8; (size as usize) * (size as usize) * 4];

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.undo_stack.clear();
            canvas.redo_stack.clear();
            canvas.accumulated_dabs.clear();
            canvas.clear_stroke_texture(queue, device);
            upload_rgba(
                queue,
                &canvas.layers[canvas.active_layer].texture,
                size,
                size,
                &transparent,
            );
            canvas.needs_composite = true;
            sync_queue(device, queue);
            return;
        }

        canvas.draw_dabs(queue, device, &dabs, false);
        canvas.composite(queue, device);
        sync_queue(device, queue);
    });

    let notes = format!(
        "path=Canvas::draw_dabs+Canvas::composite;dabs={};layers={};symmetry={};sync=submission_index",
        dabs.len(),
        canvas.layers.len(),
        config.symmetry.name()
    );
    Ok((Some(stats), notes))
}

fn run_shapes(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    count: usize,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let filled = config.variant.eq_ignore_ascii_case("fill");
    let settings = ShapeSettings {
        filled,
        ..ShapeSettings::default()
    };
    let kinds = [ShapeKind::Line, ShapeKind::Rectangle, ShapeKind::Ellipse];
    let mut source_dabs = Vec::new();
    for index in 0..count {
        let x = size as f32 * (0.08 + 0.42 * ((index % 7) as f32 / 7.0));
        let y = size as f32 * (0.08 + 0.42 * (((index * 3) % 11) as f32 / 11.0));
        let span = (size as f32 * 0.18).max(8.0);
        let start = [x, y];
        let end = [
            x + span,
            y + span * (0.4 + 0.5 * ((index % 5) as f32 / 5.0)),
        ];
        let mask = rasterize_shape(kinds[index % 3], start, end, size, size, settings);
        source_dabs.extend(dabs_from_mask(&mask, [0.15, 0.35, 0.85, 0.85]));
    }
    let dabs = expand_symmetry(&source_dabs, config.symmetry, size, size);

    let mut canvas = Canvas::new(device, queue, size, size);
    let transparent = vec![0u8; (size as usize) * (size as usize) * 4];

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.undo_stack.clear();
            canvas.redo_stack.clear();
            upload_rgba(
                queue,
                &canvas.layers[canvas.active_layer].texture,
                size,
                size,
                &transparent,
            );
            sync_queue(device, queue);
            return;
        }

        canvas.draw_dabs(queue, device, &dabs, false);
        canvas.commit_stroke(queue, device);
        sync_queue(device, queue);
    });

    let notes = format!(
        "path=shape.rs+Canvas::draw_dabs+commit_stroke;shapes={};dabs={};filled={};symmetry={};sync=submission_index",
        count,
        dabs.len(),
        filled,
        config.symmetry.name()
    );
    Ok((Some(stats), notes))
}

fn run_blend(config: &Config) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let mode = blend_mode_from_variant(&config.variant)
        .ok_or_else(|| format!("variant de fusion inconnu : {}", config.variant))?;
    let mode_name = blend_mode_name(mode);
    let layers = config.layers;
    let mut stack = LayerStack::new(size, size);
    for index in 0..layers {
        let layer_index = stack.add_layer(
            &format!("Bench {index}"),
            mode,
            if index == 0 { 1.0 } else { 0.75 },
        );
        fill_pattern(&mut stack.layers[layer_index].pixels, index as u32);
    }

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            return;
        }
        let output = stack.composite();
        black_box(output.len());
    });

    let notes = format!(
        "api=LayerStack::composite;formula=composite_straight;mode={mode_name};layers={layers};pixels={}",
        size as u64 * size as u64
    );
    Ok((Some(stats), notes))
}

fn run_composite(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let layers = config.layers.max(1);
    let mut canvas = Canvas::new(device, queue, size, size);
    for index in 2..layers {
        canvas.add_layer(device, queue, format!("Bench {index}"));
    }

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.needs_composite = true;
            sync_queue(device, queue);
            return;
        }

        canvas.composite(queue, device);
        sync_queue(device, queue);
    });

    let notes = format!(
        "path=Canvas::composite;layers={};including_background=true;sync=submission_index",
        canvas.layers.len()
    );
    Ok((Some(stats), notes))
}

fn run_selection(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let mut canvas = Canvas::new(device, queue, size, size);
    let pixels = solid_rgba(size, [210, 180, 120, 255]);
    let rect = [
        (size / 4) as f32,
        (size / 4) as f32,
        (size / 2) as f32,
        (size / 2) as f32,
    ];

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            canvas.undo_stack.clear();
            canvas.redo_stack.clear();
            upload_rgba(
                queue,
                &canvas.layers[canvas.active_layer].texture,
                size,
                size,
                &pixels,
            );
            canvas.apply_rect_selection(queue, rect, SelectionMode::Replace);
            sync_queue(device, queue);
            return;
        }

        let bounds = compute_selection_bounds(&canvas.selection_cpu_mask, size, size);
        black_box(bounds);
        let erased = canvas.delete_selected_pixels(queue, device);
        black_box(erased);
        let started = canvas.start_transform(device, queue);
        black_box(started);
        if started {
            canvas.commit_transform(device, queue);
        }
        sync_queue(device, queue);
    });

    let notes = format!(
        "path=compute_selection_bounds+delete_selected_pixels+start_transform+commit_transform;variant={};sync=submission_index",
        if config.variant.is_empty() {
            "bounds-erase-transform"
        } else {
            config.variant.as_str()
        }
    );
    Ok((Some(stats), notes))
}

fn run_loupe(
    config: &Config,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> Result<(Option<Stats>, String), String> {
    let size = config.size;
    let hovers = config.hovers;
    let mut app = DrawingApp::new(device, queue, size, size);

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            app.is_alt_pressed = false;
            app.last_canvas_pos = None;
            app.loupe_data = None;
            app.loupe_result_rx = None;
            app.loupe_pending_coord = None;
            app.last_loupe_canvas_coord = None;
            app.set_alt_pressed(true, device, queue);
            return;
        }

        for index in 0..hovers {
            let x = ((index as f32 * 7.0) % size as f32).floor() + 0.5;
            let y = ((index as f32 * 11.0) % size as f32).floor() + 0.5;
            app.update_cursor_hover([x, y], [size as f32, size as f32], device, queue);
        }
        app.wait_for_loupe_result(device);
        black_box(app.loupe_data.is_some());
    });

    let notes = format!(
        "api=DrawingApp::update_cursor_hover+wait_for_loupe_result;hovers={hovers};patch=9x9;wait=once"
    );
    Ok((Some(stats), notes))
}

fn run_agd(config: &Config) -> Result<(Option<Stats>, String), String> {
    let project = make_agd_project(config.size, config.layers);
    let stats = measure(config.iterations, |prepare| {
        if prepare {
            return;
        }
        let bytes = save_agd(&project);
        let _ = black_box(bytes.as_ref().map(Vec::len));
        if let Ok(bytes) = bytes {
            let loaded = load_agd(&bytes);
            let _ = black_box(loaded.map(|loaded| loaded.layers.len()));
        }
    });

    let notes = format!(
        "api=save_agd+load_agd;layers={};pixels_per_layer={}",
        config.layers,
        config.size as u64 * config.size as u64
    );
    Ok((Some(stats), notes))
}

fn run_invalid(config: &Config) -> Result<(Option<Stats>, String), String> {
    let valid = save_agd(&make_agd_project(config.size, 1))
        .map_err(|error| format!("generation AGD invalide : {error}"))?;
    let variant = config.variant.clone();
    let corrupted = corrupted_agd(&valid, &variant);

    let stats = measure(config.iterations, |prepare| {
        if prepare {
            return;
        }
        let result = load_agd(&corrupted);
        black_box(result.is_err());
    });

    let notes = format!(
        "api=load_agd;input=corrupted;variant={variant};bytes={}",
        corrupted.len()
    );
    Ok((Some(stats), notes))
}

// ---------------------------------------------------------------------------
// Mesure et synchronisation GPU
// ---------------------------------------------------------------------------

fn measure<F>(iterations: usize, mut action: F) -> Stats
where
    F: FnMut(bool),
{
    for _ in 0..WARMUP_RUNS {
        action(true);
        action(false);
    }

    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        action(true);
        let started = Instant::now();
        action(false);
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|left, right| left.total_cmp(right));

    let count = samples.len();
    let median = if count % 2 == 1 {
        samples[count / 2]
    } else {
        (samples[count / 2 - 1] + samples[count / 2]) * 0.5
    };

    Stats {
        median_ms: median,
        p95_ms: percentile(&samples, 0.95),
        p99_ms: percentile(&samples, 0.99),
    }
}

fn percentile(sorted: &[f64], quantile: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() as f64 * quantile).ceil() as usize)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[index]
}

/// Soumet un command buffer vide : l'index obtenu couvre toutes les soumissions
/// precedentes sur la meme file (ordre garanti par wgpu).
fn drain_submission(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::SubmissionIndex {
    let encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Benchmark Sync Encoder"),
    });
    queue.submit(std::iter::once(encoder.finish()))
}

fn wait_for_submission(device: &wgpu::Device, index: Option<wgpu::SubmissionIndex>) {
    match index {
        Some(submission_index) => {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: Some(submission_index),
                timeout: None,
            });
        }
        None => {
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(2)),
            });
        }
    }
}

fn sync_queue(device: &wgpu::Device, queue: &wgpu::Queue) {
    let index = drain_submission(device, queue);
    wait_for_submission(device, Some(index));
}

// ---------------------------------------------------------------------------
// Donnees de test
// ---------------------------------------------------------------------------

fn flood_source(size: u32) -> Vec<u8> {
    let mut pixels = vec![255u8; (size as usize) * (size as usize) * 4];
    let barrier_x = (size / 2) as usize;
    let gray_x = (size / 4) as usize + 16;
    for y in 0..size as usize {
        for x in [barrier_x, gray_x] {
            let color = if x == barrier_x {
                [12u8, 12u8, 12u8, 255u8]
            } else {
                [245u8, 245u8, 245u8, 255u8]
            };
            let offset = (y * size as usize + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&color);
        }
    }
    pixels
}

fn solid_rgba(size: u32, color: [u8; 4]) -> Vec<u8> {
    let mut pixels = vec![0u8; (size as usize) * (size as usize) * 4];
    for chunk in pixels.chunks_exact_mut(4) {
        chunk.copy_from_slice(&color);
    }
    pixels
}

fn fill_pattern(pixels: &mut [u8], salt: u32) {
    for (index, chunk) in pixels.chunks_exact_mut(4).enumerate() {
        let value = (index as u32).wrapping_mul(37).wrapping_add(salt * 91);
        chunk[0] = (value & 0xff) as u8;
        chunk[1] = ((value >> 8) & 0xff) as u8;
        chunk[2] = ((value >> 16) & 0xff) as u8;
        chunk[3] = 255;
    }
}

fn build_stroke_dabs(size: u32, erase: bool) -> Vec<logiciel_dessin::brush::DabInstance> {
    let count = (size / 4).clamp(16, 256) as usize;
    let mut settings = BrushSettings {
        size: 16.0,
        spacing: 0.5,
        stabilization: 0.0,
        ..Default::default()
    };
    if erase {
        settings.mode = logiciel_dessin::brush::BrushMode::Erase;
    }

    let mut interpolator = StrokeInterpolator::new();
    let mut dabs = Vec::with_capacity(count + 1);
    let first = StrokePoint::new(size as f32 * 0.2, size as f32 * 0.2, 0.8);
    dabs.extend(interpolator.start(first, &settings));
    for index in 1..count {
        let progress = index as f32 / count as f32;
        let point = StrokePoint::new(
            size as f32 * (0.2 + 0.6 * progress),
            size as f32 * (0.2 + 0.5 * progress.sin().abs()),
            0.6 + 0.4 * progress,
        );
        dabs.extend(interpolator.push_point(point, &settings));
    }
    dabs
}

fn make_agd_project(size: u32, layers: usize) -> AgdProject {
    let mut project = AgdProject {
        width: size,
        height: size,
        layers: Vec::with_capacity(layers),
    };
    for index in 0..layers {
        let mut layer = AgdLayer {
            name: format!("Calque {index}"),
            visible: true,
            opacity: if index == 0 { 1.0 } else { 0.85 },
            blend_mode: (index % 5) as u32,
            pixels: vec![0u8; (size as usize) * (size as usize) * 4],
            ..Default::default()
        };
        fill_pattern(&mut layer.pixels, index as u32);
        project.layers.push(layer);
    }
    project
}

fn corrupted_agd(valid: &[u8], variant: &str) -> Vec<u8> {
    match variant.to_ascii_lowercase().as_str() {
        "header" => valid[..valid.len().min(19)].to_vec(),
        "payload" => {
            let keep = valid.len().saturating_sub(valid.len() / 8).max(20);
            valid[..keep.min(valid.len())].to_vec()
        }
        "layer_count" => {
            let mut bytes = valid[..valid.len().min(20)].to_vec();
            if bytes.len() >= 20 {
                bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
            }
            bytes
        }
        "magic" | "" => {
            let mut bytes = valid.to_vec();
            if bytes.len() >= 4 {
                bytes[..4].copy_from_slice(b"BAD1");
            }
            bytes
        }
        other => {
            let mut bytes = valid.to_vec();
            let byte_count = bytes.len();
            let marker = other.as_bytes();
            for (index, byte) in marker.iter().take(byte_count).enumerate() {
                bytes[byte_count - 1 - index] ^= byte;
            }
            bytes
        }
    }
}

fn upload_rgba(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    pixels: &[u8],
) {
    let unpadded = width as usize * 4;
    let aligned = unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
    let upload: Cow<'_, [u8]> = if aligned == unpadded {
        Cow::Borrowed(pixels)
    } else {
        let mut padded = vec![0u8; aligned * height as usize];
        for row in 0..height as usize {
            let from = row * unpadded;
            let to = row * aligned;
            padded[to..to + unpadded].copy_from_slice(&pixels[from..from + unpadded]);
        }
        Cow::Owned(padded)
    };

    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        upload.as_ref(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(aligned as u32),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

// ---------------------------------------------------------------------------
// CSV et CLI
// ---------------------------------------------------------------------------

fn write_result(config: &Config, stats: Option<&Stats>, notes: &str) -> io::Result<()> {
    if let Some(parent) = config
        .out
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }

    let needs_header = !config.out.exists() || fs::metadata(&config.out)?.len() == 0;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&config.out)?;
    if needs_header {
        writeln!(
            file,
            "scenario,size,iterations,median_ms,p95_ms,p99_ms,notes"
        )?;
    }

    let safe_notes = notes.replace(',', ";").replace('\n', " ");
    match stats {
        Some(stats) => writeln!(
            file,
            "{},{},{},{:.4},{:.4},{:.4},{}",
            config.scenario,
            config.size,
            config.iterations,
            stats.median_ms,
            stats.p95_ms,
            stats.p99_ms,
            safe_notes
        ),
        None => writeln!(
            file,
            "{},{},{},SKIP,SKIP,SKIP,{}",
            config.scenario, config.size, config.iterations, safe_notes
        ),
    }
}

fn parse_args() -> Result<Config, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut scenario: Option<String> = None;
    let mut size: Option<u32> = None;
    let mut iterations: Option<usize> = None;
    let mut out: Option<PathBuf> = None;
    let mut variant = String::new();
    let mut symmetry = SymmetryMode::None;
    let mut expansion = 1u32;
    let mut tolerance = 0.15f32;
    let mut selection = false;
    let mut layers = 1usize;
    let mut hovers = 100usize;

    let mut index = 0usize;
    while index < args.len() {
        let (flag, inline) = split_flag(&args[index]);
        let value = match inline {
            Some(value) => value.to_string(),
            None => {
                index += 1;
                args.get(index)
                    .cloned()
                    .ok_or_else(|| format!("valeur manquante pour {flag}"))?
            }
        };

        match flag.as_str() {
            "--scenario" => scenario = Some(value),
            "--size" => size = Some(parse_u32(&value, "--size")?),
            "--iterations" => iterations = Some(parse_usize(&value, "--iterations")?),
            "--out" => out = Some(PathBuf::from(value)),
            "--variant" => variant = value,
            "--symmetry" => {
                symmetry = SymmetryMode::parse(&value)
                    .ok_or_else(|| format!("symétrie inconnue : {value}"))?;
            }
            "--expansion" => expansion = parse_u32(&value, "--expansion")?.min(5),
            "--tolerance" => tolerance = value.parse::<f32>().unwrap_or(0.15).clamp(0.0, 1.0),
            "--selection" => selection = parse_bool(&value)?,
            "--layers" => layers = parse_usize(&value, "--layers")?.clamp(1, 128),
            "--hovers" => hovers = parse_usize(&value, "--hovers")?.clamp(1, 1000),
            "--help" | "-h" => return Err(USAGE.to_string()),
            other => return Err(format!("option inconnue : {other}")),
        }
        index += 1;
    }

    let scenario = scenario.ok_or_else(|| "--scenario est obligatoire".to_string())?;
    const SCENARIOS: [&str; 12] = [
        "flood",
        "stroke",
        "frame",
        "blend",
        "composite",
        "composite74",
        "selection",
        "loupe",
        "agd",
        "shape100",
        "shape1000",
        "invalid",
    ];
    if !SCENARIOS.contains(&scenario.as_str()) {
        return Err(format!("scenario inconnu : {scenario}"));
    }

    Ok(Config {
        scenario,
        size: size
            .ok_or_else(|| "--size est obligatoire".to_string())?
            .clamp(1, 4096),
        iterations: iterations
            .ok_or_else(|| "--iterations est obligatoire".to_string())?
            .clamp(1, 100),
        out: out.ok_or_else(|| "--out est obligatoire".to_string())?,
        variant,
        symmetry,
        expansion,
        tolerance,
        selection,
        layers,
        hovers,
    })
}

fn split_flag(argument: &str) -> (String, Option<&str>) {
    if let Some((flag, value)) = argument.split_once('=') {
        (flag.to_string(), Some(value))
    } else {
        (argument.to_string(), None)
    }
}

fn parse_u32(value: &str, flag: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| format!("{flag} attend un entier positif : {value}"))
}

fn parse_usize(value: &str, flag: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|_| format!("{flag} attend un entier positif : {value}"))
}

fn parse_bool(value: &str) -> Result<bool, String> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Ok(true),
        "0" | "off" | "false" | "no" => Ok(false),
        other => Err(format!("valeur booleenne invalide : {other}")),
    }
}

fn blend_mode_from_variant(variant: &str) -> Option<BlendMode> {
    let normalized = variant.to_ascii_lowercase().replace(['-', '_'], " ");
    match normalized.trim() {
        "" | "normal" => Some(BlendMode::Normal),
        "multiply" => Some(BlendMode::Multiply),
        "screen" => Some(BlendMode::Screen),
        "overlay" => Some(BlendMode::Overlay),
        "add" => Some(BlendMode::Add),
        "darken" => Some(BlendMode::Darken),
        "lighten" => Some(BlendMode::Lighten),
        "color dodge" | "colordodge" | "dodge" => Some(BlendMode::ColorDodge),
        "color burn" | "colorburn" | "burn" => Some(BlendMode::ColorBurn),
        "hard light" | "hardlight" => Some(BlendMode::HardLight),
        "soft light" | "softlight" => Some(BlendMode::SoftLight),
        "difference" => Some(BlendMode::Difference),
        "exclusion" => Some(BlendMode::Exclusion),
        _ => None,
    }
}

fn blend_mode_name(mode: BlendMode) -> &'static str {
    if ALL_BLEND_MODES.contains(&mode) {
        match mode {
            BlendMode::Normal => "normal",
            BlendMode::Multiply => "multiply",
            BlendMode::Screen => "screen",
            BlendMode::Overlay => "overlay",
            BlendMode::Add => "add",
            BlendMode::Darken => "darken",
            BlendMode::Lighten => "lighten",
            BlendMode::ColorDodge => "color-dodge",
            BlendMode::ColorBurn => "color-burn",
            BlendMode::HardLight => "hard-light",
            BlendMode::SoftLight => "soft-light",
            BlendMode::Difference => "difference",
            BlendMode::Exclusion => "exclusion",
        }
    } else {
        "unknown"
    }
}
