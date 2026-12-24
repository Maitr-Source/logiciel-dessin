//! Capture hors ecran de l'interface complete, pour la recette visuelle.
//!
//! Usage : `cargo run --release --example ui_capture -- <sortie.png> [scenario]`
//! Scenarios : `default` (Dock survole), `perf` (popover de performance),
//! `select` (barre contextuelle de selection), `plain` (sans survol).

use logiciel_dessin::app::{ActiveTool, DrawingApp, PerfPhases, PerfStats};
use logiciel_dessin::ui_layout::DockEdge;
use logiciel_dessin::viewport::ViewportRenderer;
use std::time::Instant;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .unwrap_or_else(|| "target/ui_preview.png".into());
    let scenario = args.next().unwrap_or_else(|| "default".into());

    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .expect("adaptateur wgpu disponible");
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("UI Capture Device"),
        ..Default::default()
    }))
    .expect("peripherique wgpu");

    let profile = std::env::temp_dir().join(format!("atelier-ui-capture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    std::fs::create_dir_all(&profile).expect("profil temporaire");

    let mut app = DrawingApp::new_with_profile(&device, &queue, 1920, 1080, &profile);
    app.show_welcome_screen = false;
    app.recovery_candidate = None;
    app.canvas.add_layer(&device, &queue, "Croquis".to_string());
    app.canvas.select_layer_only(1);
    app.status_message = Some((
        "Projet enregistré avec succès : demo.agd".to_string(),
        Instant::now(),
    ));

    let mut perf = PerfStats::default();
    for i in 0..24 {
        perf.record_frame_with_phases(
            8.0 + (i % 5) as f32 * 0.4,
            0.03,
            120 + i,
            PerfPhases {
                dabs_ms: 0.25,
                autosave_ms: 0.0,
                composite_ms: 0.42,
                ui_ms: 2.1,
                render_ms: 4.8,
                present_ms: 0.31,
                poll_ms: 0.03,
            },
        );
    }
    app.perf = perf;

    let screen =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(WIDTH as f32, HEIGHT as f32));
    let zones = app
        .ui_layout
        .zone_rects(screen, 36.0, 0.0, egui::vec2(320.0, 240.0));
    let base = egui::Rect::from_min_max(
        egui::pos2(zones[0].right(), 36.0),
        egui::pos2(zones[1].left(), HEIGHT as f32),
    );
    // Dock horizontal : 618 px de long (poignee 16 px + 12 entrees). L'icone
    // Rectangle (index 8) est a 16 + 422 = 438 px du debut, la Selection
    // rectangle (index 4) a 16 + 226 = 242 px.
    let dock_pointer = |edge: DockEdge, item: f32| match edge {
        DockEdge::Bottom => egui::pos2(base.center().x - 309.0 + item, base.bottom() - 12.0 - 30.0),
        DockEdge::Top => egui::pos2(base.center().x - 309.0 + item, base.top() + 12.0 + 30.0),
        DockEdge::Left => egui::pos2(base.left() + 12.0 + 30.0, base.center().y - 309.0 + item),
        DockEdge::Right => egui::pos2(base.right() - 12.0 - 30.0, base.center().y - 309.0 + item),
    };
    let edge = match scenario.as_str() {
        "dock_top" => DockEdge::Top,
        "dock_left" => DockEdge::Left,
        "dock_right" => DockEdge::Right,
        _ => DockEdge::Bottom,
    };
    app.ui_layout.tool_dock_edge = edge;
    let pointer = match scenario.as_str() {
        "select" => {
            app.active_tool = ActiveTool::RectSelection;
            dock_pointer(edge, 242.0)
        }
        "perf" => {
            app.perf_popover_open = true;
            dock_pointer(edge, 242.0)
        }
        "popup" => {
            app.brush_popup_open = true;
            app.brush_popup_anchor = Some(egui::pos2(560.0, 190.0));
            dock_pointer(edge, 438.0)
        }
        "welcome" => {
            app.show_welcome_screen = true;
            egui::pos2(WIDTH as f32 * 0.5, HEIGHT as f32 * 0.5)
        }
        "loupe" => {
            // Alt maintenu sur la toile : la lentille suit le curseur.
            app.is_alt_pressed = true;
            app.cursor_screen_pos = [700.0, 320.0];
            egui::pos2(700.0, 320.0)
        }
        "plain" => egui::pos2(WIDTH as f32 * 0.5, HEIGHT as f32 * 0.5),
        "dock_end" => dock_pointer(edge, 588.0),
        "dock_top" | "dock_left" | "dock_right" | "default" => dock_pointer(edge, 438.0),
        _ => dock_pointer(edge, 438.0),
    };
    if scenario == "select" {
        app.canvas.select_all(&queue);
    }
    app.canvas.composite(&queue, &device);

    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(1.0);
    let mut renderer = egui_wgpu::Renderer::new(
        &device,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        egui_wgpu::RendererOptions::default(),
    );
    let mut last_output = None;
    for frame in 0..14 {
        let mut events = vec![egui::Event::PointerMoved(pointer)];
        if frame == 0 {
            events.push(egui::Event::PointerMoved(pointer));
        }
        let raw = egui::RawInput {
            screen_rect: Some(screen),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| app.render_ui(ui, &device, &queue));
        for (id, deltas) in &output.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(&device, &queue, *id, delta);
            }
        }
        for id in &output.textures_delta.free {
            renderer.free_texture(id);
        }
        output.textures_delta.clear();
        last_output = Some(output);
    }
    let output = last_output.expect("au moins une image");
    let tris = ctx.tessellate(output.shapes, 1.0);

    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("UI Capture Target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let screen_desc = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [WIDTH, HEIGHT],
        pixels_per_point: 1.0,
    };
    let viewport = ViewportRenderer::new(&device, wgpu::TextureFormat::Rgba8UnormSrgb);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("UI Capture Encoder"),
    });
    viewport.render(
        &mut encoder,
        &view,
        &app.canvas.composite_view,
        &device,
        &queue,
        [WIDTH as f32, HEIGHT as f32],
        [app.canvas.width as f32, app.canvas.height as f32],
        app.pan,
        app.zoom,
    );
    renderer.update_buffers(&device, &queue, &mut encoder, &tris, &screen_desc);
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("UI Capture Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        renderer.render(&mut pass, &tris, &screen_desc);
    }
    queue.submit(std::iter::once(encoder.finish()));

    let padded = (WIDTH * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("UI Capture Readback"),
        size: u64::from(padded) * u64::from(HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("UI Capture Readback Encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(HEIGHT),
            },
        },
        wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    queue.submit(std::iter::once(encoder.finish()));
    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(5)),
    });
    rx.recv()
        .expect("callback de lecture")
        .expect("lecture GPU");
    let data = slice.get_mapped_range().expect("buffer mappe");
    let mut pixels = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);
    for row in 0..HEIGHT {
        let start = (row * padded) as usize;
        pixels.extend_from_slice(&data[start..start + (WIDTH * 4) as usize]);
    }
    drop(data);
    staging.unmap();

    if let Some(parent) = std::path::Path::new(&out).parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut rgb = Vec::with_capacity((WIDTH * HEIGHT * 3) as usize);
    for pixel in pixels.chunks_exact(4) {
        rgb.extend_from_slice(&pixel[..3]);
    }
    image::save_buffer(&out, &rgb, WIDTH, HEIGHT, image::ExtendedColorType::Rgb8)
        .expect("ecriture PNG");
    let _ = std::fs::remove_dir_all(&profile);
    println!("capture ecrite : {out} (scenario {scenario})");
}
