// Synchronous GameClient submission. All borrows end before scene feedback is committed.
struct NativeDraw<'a> {
    camera: DrawCamera,
    timing: DrawTiming,
    model_loading: crate::graphics::render_pipeline::ModelLoading,
    skip_world_scene: bool,
    use_shadow_decals: bool,
    decoupled_meta: Option<&'a super::tick_meta::PublishedTickMeta>,
    decoupled_view: Option<super::native_frame_receiver::DrawView>,
    #[cfg(gpui_menu_native)]
    capture_shell_backdrop: bool,
}

impl CnCGameEngine {
    fn draw_native_frame(&mut self, mut draw: NativeDraw<'_>) -> Result<()> {
        use super::native_frame_receiver::{DrawTerrain, DrawView, NativeFrameReceiver};
        use crate::graphics::render_pipeline::{ClientFrame, RenderFrame};

        let presentation_logic_frame = self
            .last_presentation_frame
            .as_ref()
            .map_or(0, |presentation| presentation.frame.0);
        let filter_scroll = {
            let (camera, target) = if let Some(view) = draw.decoupled_view.as_mut() {
                (&mut view.camera, view.target)
            } else {
                let view = &mut self.game_logic.view.session_view;
                (&mut view.camera, view.target)
            };
            super::camera_filter::update_filter_scroll(camera, target)
        };
        let native_radius_items = self.collect_draw_radius_items();
        let prepared_particles = self.project_native_scene(&mut draw);
        let (render_result, feedback) = {
            let world_bounds = self.presentation_world_bounds();
            // The frame supplies the camera attachment's identity. Only the
            // matching client binding is eligible to supply a current pose.
            let slave_source = self
                .last_presentation_frame
                .as_deref()
                .and_then(|frame| frame.scene.camera_attachment.as_ref())
                .map(|source| {
                    source
                        .as_ref()
                        .map_err(|reason| anyhow::Error::msg(*reason))
                })
                .transpose()?;
            let slave_binding_key = slave_source
                .filter(|_| !self.game_logic.is_simulating())
                .and_then(|source| {
                    self.control
                        .game_client
                        .presentation_direct_drawable_state(
                            self.render.host_direct_visual_world_epoch,
                            source.identity.object_id(),
                        )
                        .map(|state| state.binding_key)
                });
            let snow = self.control.game_client.snow_render_state();
            let receiving_power = self.receiving_power_observation();
            #[cfg(not(target_arch = "wasm32"))]
            let capture_preview = self.saves.save_capture.prepare(
                self.render.host_direct_visual_world_epoch,
                self.transition.current_state == GameState::InGame && !draw.skip_world_scene,
                self.pause.quit_menu_host_active,
            );
            #[cfg(not(target_arch = "wasm32"))]
            let viewport = self.render.render_pipeline.tactical_viewport();
            let text_scale = self.battlefield_text_scale();
            let caption_scale = match self.modern_setting("ModernCaptions", 0) {
                1 => Some(1.),
                2 => Some(1.35),
                _ => None,
            };
            let parts = self.control.game_client.borrow_native_frame();
            #[cfg(gpui_menu_native)]
            let menu_projected = draw.capture_shell_backdrop
                || self
                    .application
                    .gpui_menu
                    .as_ref()
                    .is_some_and(|menu| menu.renders_in_process_overlay());
            let filming = self
                .host
                .golden_capture
                .as_ref()
                .and_then(|g| g.movie.as_ref())
                .is_some_and(|m| m.rolling());
            let mut ui_draw = parts.ui.filter(|_| !filming).map(|ui| {
                let draw = crate::graphics::ui_render_pass::NativeUiDraw::for_scene(
                    ui,
                    self.application.is_windowed,
                    text_scale,
                    caption_scale,
                    receiving_power,
                );
                #[cfg(gpui_menu_native)]
                let draw = match self.application.gpui_menu.as_mut() {
                    Some(host) if host.hud_enabled && !menu_projected => {
                        draw.with_gpui_surface(&mut host.surface, &host.hud.delegated)
                    }
                    _ => draw,
                };
                draw
            });
            let mut ui_overlay =
                |frame: &mut ww3d_engine::RenderFrame,
                 radar: Option<&crate::graphics::ui_radar::NativeRadarFrame>| {
                    // Record the tactical scene before the control bar or WND overlays.
                    #[cfg(not(target_arch = "wasm32"))]
                    if capture_preview {
                        let rect = viewport.attachment_rect(frame.size());
                        self.saves.save_capture.record(frame, rect);
                    }
                    // The GPUI shell presents this scene underneath its own
                    // controls. Skip duplicate WND menu buttons when GPUI is
                    // rendering the active menu overlay (or capturing a frame).
                    #[cfg(gpui_menu_native)]
                    if menu_projected {
                        return Ok(());
                    }
                    if let Some(ui) = ui_draw.as_mut() {
                        ui.flush(frame, radar)
                    } else {
                        Ok(())
                    }
                };
            let terrain = match draw.decoupled_meta {
                Some(meta) => meta.terrain.as_ref().expect("validated render snapshot").for_draw(),
                None => DrawTerrain::capture(self.game_logic.services.world_services.terrain()),
            };
            let using_decoupled_view = draw.decoupled_view.is_some();
            let draw_view = draw
                .decoupled_view
                .unwrap_or_else(|| DrawView::take(&mut self.game_logic.view.session_view));
            let mut receiver = NativeFrameReceiver {
                ground: self.effects.world_environment.ground(),
                view: draw_view,
                terrain,
                shroud: self
                    .last_presentation_frame
                    .as_deref()
                    .map(|frame| frame.fow_grid()),
                feedback: Default::default(),
                drawables: parts.drawables,
                look_at_modes: &mut self.camera.look_at_modes,
                world_bounds,
                slave_source,
                slave_binding_key,
                host_epoch: self.render.host_direct_visual_world_epoch,
                logic_frame: presentation_logic_frame,
                use_shadow_decals: draw.use_shadow_decals,
            };
            let result = self.render.render_pipeline.execute(
                &mut self.render.graphics_system,
                RenderFrame {
                    view: &draw.camera.view_matrix,
                    projection: &draw.camera.projection_matrix,
                    eye: draw.camera.camera_position,
                    delta_seconds: draw.timing.render_time_delta,
                    model_loading: draw.model_loading,
                    skip_world_scene: draw.skip_world_scene,
                    client: ClientFrame {
                        bridge: parts.bridge,
                        receiver: &mut receiver,
                        radius_items: native_radius_items,
                        particles: prepared_particles,
                        snow: &snow,
                        filter_scroll,
                        logic_frame: presentation_logic_frame,
                    },
                },
                Some(&mut ui_overlay),
            );
            let feedback = receiver.feedback;
            if !using_decoupled_view {
                receiver.view.finish(&mut self.game_logic.view.session_view);
            }
            (result, feedback)
        };
        // A later GPU pass may fail after the draw has advanced. Consume feedback once.
        self.apply_native_frame_feedback(feedback);
        render_result?;
        if !draw.skip_world_scene {
            self.record_rendered_step(draw.timing);
        }
        Ok(())
    }

    /// Both particles and geometry must see the final, filtered projection.
    fn project_native_scene(
        &mut self,
        draw: &mut NativeDraw<'_>,
    ) -> Option<crate::graphics::render_pipeline::NativeParticleFrame> {
        let display = self.scene_options();
        let reduced_motion = self.modern_setting("ModernMotion", 0) != 0;
        draw.camera.projection_matrix = self.prepare_scene_projection(
            draw.camera,
            draw.timing.interpolation_alpha,
            display,
            reduced_motion,
        );
        self.prepare_draw_particles(
            draw.camera,
            draw.timing,
            draw.decoupled_meta,
            display.particles,
            reduced_motion,
        )
    }

    fn record_rendered_step(&mut self, timing: DrawTiming) {
        if let Some(output) = self.render.render_pipeline.last_window_frame_output()
            && let Some(worker) = self.simulation.sim_worker.as_mut()
            && let Some(frame) = self.last_presentation_frame.as_ref()
        {
            let epoch = frame.poses.host_physics_visuals.world_epoch;
            let visible = output
                == ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput::Surface;
            let draw_tick = timing.draw_tick;
            let surface_blend = visible.then_some(timing.interpolation_alpha.unwrap_or(1.0));
            worker.draws.record(epoch, draw_tick, surface_blend);
            if draw_tick != frame.frame.0 {
                worker.record_motion_draw(
                    epoch,
                    draw_tick,
                    self.render.render_pipeline.moved_retained_items(),
                );
            }
        }
    }
}
