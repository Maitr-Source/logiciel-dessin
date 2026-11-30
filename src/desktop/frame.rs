use super::*;
use logiciel_dessin::app::PerfPhases;

impl App {
    pub(super) fn draw_frame(&mut self) {
        let (Some(wgpu_ctx), Some(app_state), Some(egui_state)) = (
            &mut self.wgpu_ctx,
            &mut self.app_state,
            &mut self.egui_state,
        ) else {
            return;
        };

        let screen_size = [
            wgpu_ctx.surface_config.width as f32,
            wgpu_ctx.surface_config.height as f32,
        ];

        let frame_start = std::time::Instant::now();
        let mut dabs_this_frame = 0usize;

        if !self.device_lost_reported
            && let Some(Ok((reason, _message))) =
                self.device_lost_rx.as_ref().map(|rx| rx.try_recv())
        {
            logiciel_dessin::error_log::log(
                "ERREUR",
                &format!("Peripherique GPU perdu : {:?}", reason),
            );
            app_state.report_device_lost(reason);
            self.device_lost_reported = true;
            wgpu_ctx.window.request_redraw();
            return;
        }
        if self.device_lost_reported {
            return;
        }

        let mut phases = PerfPhases::default();
        let mut mark = std::time::Instant::now();

        // 1. Soumettre tous les dabs accumulés en une SEULE passe GPU fluide
        if !app_state.pending_dabs.is_empty() {
            dabs_this_frame = app_state.pending_dabs.len();
            let is_erase = app_state.pending_erase;
            app_state.canvas.draw_dabs(
                &wgpu_ctx.queue,
                &wgpu_ctx.device,
                &app_state.pending_dabs,
                is_erase,
            );
            app_state.pending_dabs.clear();
        }
        phases.dabs_ms = mark.elapsed().as_secs_f32() * 1000.0;
        mark = std::time::Instant::now();

        // 2. Composition unique par trame
        if app_state.canvas.needs_composite {
            app_state
                .canvas
                .composite(&wgpu_ctx.queue, &wgpu_ctx.device);
        }
        phases.composite_ms = mark.elapsed().as_secs_f32() * 1000.0;
        mark = std::time::Instant::now();

        // 2.5 Autosave : lecture GPU progressive et publication du résultat prêt.
        // Le sondage GPU est non bloquant et ne retarde pas le rendu.
        app_state.tick_autosave(&wgpu_ctx.device, &wgpu_ctx.queue);
        self.next_autosave_poll = std::time::Instant::now() + std::time::Duration::from_millis(16);
        phases.autosave_ms = mark.elapsed().as_secs_f32() * 1000.0;
        mark = std::time::Instant::now();

        let surface_texture = match wgpu_ctx.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                wgpu_ctx
                    .surface
                    .configure(&wgpu_ctx.device, &wgpu_ctx.surface_config);
                return;
            }
            _ => return,
        };

        let surface_view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last_frame_instant).as_secs_f32();
        self.last_frame_instant = now;
        self.anim_time += dt;

        let mut encoder = wgpu_ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Main Render Encoder"),
            });

        // 3. Rendu du Canvas
        if let Some(viewport) = &self.viewport_renderer {
            viewport.render(
                &mut encoder,
                &surface_view,
                &app_state.canvas.composite_view,
                &wgpu_ctx.device,
                &wgpu_ctx.queue,
                screen_size,
                [
                    app_state.canvas.width as f32,
                    app_state.canvas.height as f32,
                ],
                app_state.pan,
                app_state.zoom,
            );
        }

        // 3.5 Incrustation de la sélection animée (marching ants)
        if app_state.canvas.has_selection {
            if let Some(overlay) = &self.selection_overlay_renderer {
                overlay.render(
                    &mut encoder,
                    &surface_view,
                    &app_state.canvas.selection_mask_view,
                    &wgpu_ctx.device,
                    &wgpu_ctx.queue,
                    screen_size,
                    [
                        app_state.canvas.width as f32,
                        app_state.canvas.height as f32,
                    ],
                    app_state.pan,
                    app_state.zoom,
                    self.anim_time,
                    app_state.canvas.has_selection,
                );
            }
            if self.last_animated_redraw.elapsed() >= std::time::Duration::from_millis(33) {
                self.last_animated_redraw = std::time::Instant::now();
                wgpu_ctx.window.request_redraw();
            }
        }

        // 4. Rendu de l'UI egui
        let raw_input = egui_state.take_egui_input(&wgpu_ctx.window);
        let ui_start = std::time::Instant::now();
        let mut egui_output = self.egui_ctx.run_ui(raw_input, |ui| {
            app_state.render_ui(ui, &wgpu_ctx.device, &wgpu_ctx.queue);
        });
        phases.ui_ms = ui_start.elapsed().as_secs_f32() * 1000.0;

        egui_state.handle_platform_output(&wgpu_ctx.window, egui_output.platform_output);

        let tris = self
            .egui_ctx
            .tessellate(egui_output.shapes, egui_output.pixels_per_point);

        if let Some(egui_renderer) = &mut self.egui_renderer {
            for (id, deltas) in &egui_output.textures_delta.set {
                for delta in deltas {
                    egui_renderer.update_texture(&wgpu_ctx.device, &wgpu_ctx.queue, *id, delta);
                }
            }

            let screen_desc = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [
                    wgpu_ctx.surface_config.width,
                    wgpu_ctx.surface_config.height,
                ],
                pixels_per_point: egui_output.pixels_per_point,
            };

            egui_renderer.update_buffers(
                &wgpu_ctx.device,
                &wgpu_ctx.queue,
                &mut encoder,
                &tris,
                &screen_desc,
            );

            {
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("egui Render Pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &surface_view,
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
                    })
                    .forget_lifetime();

                egui_renderer.render(&mut pass, &tris, &screen_desc);
            }

            for id in &egui_output.textures_delta.free {
                egui_renderer.free_texture(id);
            }
        }
        egui_output.textures_delta.clear();

        phases.render_ms = mark.elapsed().as_secs_f32() * 1000.0;
        mark = std::time::Instant::now();

        wgpu_ctx.queue.submit(std::iter::once(encoder.finish()));
        wgpu_ctx.queue.present(surface_texture);
        phases.present_ms = mark.elapsed().as_secs_f32() * 1000.0;

        // Métriques après rendu : frame complète et poll GPU non bloquant.
        let poll_start = std::time::Instant::now();
        let _ = wgpu_ctx.device.poll(wgpu::PollType::Poll);
        let gpu_poll_ms = poll_start.elapsed().as_secs_f32() * 1000.0;
        phases.poll_ms = gpu_poll_ms;
        let frame_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        app_state
            .perf
            .record_frame_with_phases(frame_ms, gpu_poll_ms, dabs_this_frame, phases);

        if app_state.loupe_pending_coord.is_some()
            && self.last_animated_redraw.elapsed() >= std::time::Duration::from_millis(33)
        {
            self.last_animated_redraw = std::time::Instant::now();
            wgpu_ctx.window.request_redraw();
        }
    }
}
