#[derive(Clone, Copy)]
struct DrawCamera {
    camera_position: glam::Vec3,
    camera_zoom: f32,
    view_matrix: glam::Mat4,
    projection_matrix: glam::Mat4,
}

#[derive(Clone, Copy)]
struct DrawTiming {
    draw_tick: u32,
    interpolation_alpha: Option<f32>,
    render_time_delta: f32,
}

impl CnCGameEngine {
    /// Only boot can classify the mouse against a live world. The worker
    /// may own that world while the host displays a published snapshot.
    pub(super) fn presentation_mouse_game_logic(&self) -> Option<&crate::game_logic::GameLogic> {
        if self.last_presentation_frame.is_some() {
            return None;
        }
        self.game_logic.try_host()
    }

    /// Last immutable presentation snapshot after the most recent logic step.
    pub fn last_presentation_frame(&self) -> Option<&crate::presentation_frame::PresentationFrame> {
        self.last_presentation_frame.as_deref()
    }

    /// Last presentation-overlaid UI state (selection health / minimap identity).
    pub fn last_ui_state(&self) -> Option<&GameUIState> {
        self.control.last_ui_state.as_ref()
    }

    /// After map load / load-game / skirmish StartGame: seed PresentationFrame + HUD so
    /// the first InGame frame has units/minimap/selection identity without waiting for
    /// the next dual-tick. Does not advance logic frames.
    /// Via `host_seed_presentation_after_match_start`.
    pub(super) fn seed_presentation_after_match_start(&mut self) -> Result<(), String> {
        self.host_seed_presentation_after_match_start()
    }

    /// While the worker advances the match, the host displays its saved view.
    pub(super) fn displayed_camera(&self) -> &crate::presentation_frame::camera::SessionCamera {
        #[cfg(feature = "game_client")]
        if let Some(display) = self.game_logic.displayed() {
            return &display.view.camera;
        }
        &self.game_logic.view.session_view.camera
    }

    /// Keep selection and terrain rays in the same view as the displayed scene.
    /// Commands and saves still read the unmodified simulation camera.
    pub(super) fn displayed_view_matrix(&self) -> glam::Mat4 {
        if let Some(view) = self.pointer.host_input_view {
            return view;
        }
        let camera = self.displayed_camera();
        self.clock.render_limit.displayed_view(camera.camera_position, camera.view_matrix)
    }

    pub fn render(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.render.ww3d.lock().wait_for_window_submit();
        // A normal draw has one shared publication. During boot the pipeline
        // can still hold a previous frame. Retire exactly the frames we armed,
        // even if setup replaces one or a later GPU pass fails.
        let published = self.last_presentation_frame.clone();
        if let Some(frame) = &published {
            self.render.render_pipeline.prepare_published_units(frame);
        }
        let previous = self.render.render_pipeline.presentation_frame_handle().filter(|installed| {
            published.as_ref().is_none_or(|frame| !Arc::ptr_eq(installed, frame))
        });
        if let Some(frame) = &previous {
            frame.arm_render_memo();
        }
        // Sample every live pose on the same side of Metal drawable
        // acquisition. Waiting only on retained draws alternated a long
        // interval with a near-zero one at the full-scene handoff.
        #[cfg(all(target_os = "macos", feature = "game_client"))]
        let drawable_wait = (self.game_logic.is_simulating() || self.async_full_tick_eligible())
            .then(|| self.render.ww3d.lock().reserve_window_drawable());
        let result = self.render_frozen_frame();
        #[cfg(all(target_os = "macos", feature = "game_client"))]
        if let Some(wait) = drawable_wait {
            self.render.ww3d.lock().release_window_drawable();
            self.render.render_pipeline.include_drawable_wait(wait);
        }
        if let Some(frame) = &published {
            self.render.render_pipeline.finish_published_units(frame);
        }
        if let Some(frame) = &previous {
            frame.disarm_render_memo();
        }
        result
    }

    fn render_frozen_frame(&mut self) -> Result<()> {
        self.present_wheel_zoom(Instant::now());
        self.render.render_pipeline.reset_surface_presented();
        let render_started = Instant::now();
        #[cfg(feature = "game_client")]
        if self.sync_ui_screen_size() {
            self.apply_pending_display_mode();
        }
        if !self.game_logic.is_simulating() {
            self.apply_live_draw_dynamic_lod();
        }
        let render_call = self.clock.render_call_count;
        self.clock.render_call_count = self.clock.render_call_count.wrapping_add(1);
        if render_call < 30 || render_call.is_multiple_of(300) {
            info!(
                "render() called #{}, state={:?}",
                render_call, self.transition.current_state
            );
        }

        self.refresh_render_hud()?;

        // Execute the main game render pipeline using the WW3D frame.
        // Prefer presentation freeze residual when a frame is installed.
        let time_frozen = self.presentation_or_boot_time_frozen();
        // Prefer presentation visual speed residual when a frame is installed.
        let visual_speed = self.presentation_or_boot_visual_speed();
        let render_time_delta = if time_frozen {
            0.0
        } else {
            self.clock.render_limit.draw_delta().map(|dt| dt.as_secs_f32())
                .or_else(|| self.clock.last_frame_timing.map(|t| t.delta_seconds()))
                .unwrap_or(0.0) * visual_speed.max(0.0)
        };
        let startup_frame = self.shell_start_frame();
        let current_startup_logic_frame = self.current_startup_logic_frame();
        let deferred_startup_model_load_budget = Self::startup_deferred_model_load_budget(
            self.transition.current_state,
            startup_frame,
            current_startup_logic_frame,
        );
        use crate::graphics::render_pipeline::ModelLoading;
        let model_loading = match deferred_startup_model_load_budget {
            0 => ModelLoading::Synchronous,
            budget => ModelLoading::Deferred(budget),
        };
        let skip_world_scene = self.should_skip_world_scene_for_shell_menu();
        #[cfg(gpui_menu_native)]
        let capture_shell_backdrop = if self.transition.current_state == GameState::Menu
            && !skip_world_scene
            && self.render.render_pipeline.debug_render_item_count() != 0
        {
            self.application.gpui_menu
                .as_mut()
                .and_then(|menu| menu.take_shell_backdrop_capture())
        } else {
            None
        };
        #[cfg(gpui_menu_native)]
        if let Some(path) = &capture_shell_backdrop {
            self.render.ww3d.lock().make_screenshot(path);
        }
        if !self.game_logic.is_simulating() {
            self.host_ensure_presentation_frame_for_render()
                .map_err(anyhow::Error::msg)?;
        }
        let (use_shadow_decals, occluded_luminance) = self.last_presentation_frame.as_deref()
            .filter(|_| !skip_world_scene)
            .map_or((false, None), |frame| (frame.scene.use_shadow_decals, frame.scene.occluded_luminance));
        #[cfg(feature = "game_client")]
        let decoupled_meta = self.published_render_meta().cloned();
        #[cfg(not(feature = "game_client"))]
        let decoupled_meta: Option<Arc<super::tick_meta::PublishedTickMeta>> = None;
        #[cfg(feature = "game_client")]
        let mut decoupled_view = self.game_logic.displayed().map(|display| display.view.clone());
        #[cfg(feature = "game_client")]
        if self.game_logic.is_simulating() {
            anyhow::ensure!(
                decoupled_meta.is_some(),
                "Retained draw requires a published frame and matching terrain"
            );
        }
        #[cfg(feature = "game_client")]
        self.stage_waypoint_overlay(skip_world_scene, decoupled_meta.as_deref());

        #[cfg(feature = "game_client")]
        {
            if !skip_world_scene && matches!(self.transition.current_state, GameState::Menu) {
                let prev = self.shell.menu_world_frames_rendered;
                self.shell.menu_world_frames_rendered += 1;
                if prev < 3 {
                    info!(
                        "Menu world render frame {}/3 (skip=false for first time)",
                        self.shell.menu_world_frames_rendered
                    );
                }
            }
        }

        let render_pipeline_started = Instant::now();
        if render_call < 30 || (render_call < 50 && matches!(self.transition.current_state, GameState::Menu)) {
            info!(
                "render() #{}, calling render_pipeline.execute skip_world={} state={:?}",
                render_call, skip_world_scene, self.transition.current_state
            );
        }
        let timing = self.prepare_draw_timing(decoupled_meta.as_deref(), render_time_delta);
        let DrawTiming { draw_tick, interpolation_alpha, .. } = timing;
        let camera = self.prepare_draw_camera(
            timing,
            #[cfg(feature = "game_client")]
            decoupled_view.as_ref(),
            #[cfg(feature = "game_client")]
            decoupled_meta.as_deref(),
        );
        self.stage_scene_inputs();
        self.stage_selection_overlay(camera, skip_world_scene, use_shadow_decals, occluded_luminance);
        // C++ only refreshes Drawable::m_shroudClearFrame after the current
        // W3D view accepted a direct RenderObj and it produced real source
        // geometry. RenderPipeline exposes that frozen candidate ledger before
        // forward submission, but remains independent of GameClient/live
        // logic. Resolve its full binding keys here at the Main boundary.
        let presentation_logic_frame = self
            .last_presentation_frame
            .as_ref()
            .map_or(0, |presentation| presentation.frame.0);
        #[cfg(feature = "game_client")]
        let filter_scroll = {
            let (camera, target) = if let Some(view) = decoupled_view.as_mut() {
                (&mut view.camera, view.target)
            } else {
                let view = &mut self.game_logic.view.session_view;
                (&mut view.camera, view.target)
            };
            super::camera_filter::update_filter_scroll(camera, target)
        };
        #[cfg(feature = "game_client")]
        let native_radius_items = self.collect_draw_radius_items();
        #[cfg(feature = "game_client")]
        let display = self.scene_options();
        #[cfg(feature = "game_client")]
        let reduced_surface_motion = self.modern_setting("ModernMotion", 0) != 0;
        #[cfg(feature = "game_client")]
        let camera = DrawCamera {
            projection_matrix: self.prepare_scene_projection(
                camera, interpolation_alpha, display, reduced_surface_motion,
            ),
            ..camera
        };
        let DrawCamera { camera_position, view_matrix, projection_matrix, .. } = camera;
        #[cfg(feature = "game_client")]
        let prepared_particles = self.prepare_draw_particles(
            camera,
            timing,
            decoupled_meta.as_deref(),
            display.particles,
            reduced_surface_motion,
        );
        #[cfg(feature = "game_client")]
        let (render_result, feedback) = {
            let world_bounds = self.presentation_world_bounds();
            // The frame supplies the camera attachment's identity. Only the
            // matching client binding is eligible to supply a current pose.
            let slave_source = self.last_presentation_frame.as_deref()
                .and_then(|frame| frame.scene.camera_attachment.as_ref())
                .map(|source| source.as_ref().map_err(|reason| anyhow::Error::msg(*reason)))
                .transpose()?;
            let slave_binding_key = slave_source.filter(|_| !self.game_logic.is_simulating()).and_then(|source| {
                self.control.game_client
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
                self.transition.current_state == GameState::InGame && !skip_world_scene,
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
            let (render_pipeline, graphics_system, game_client) = (
                &mut self.render.render_pipeline,
                &mut self.render.graphics_system,
                &mut self.control.game_client,
            );
            let display_facts = game_client.script_display_receiver().fx().draw_facts();
            let command_hints = game_client.command_hint_snapshot();
            let client_frame = game_client.get_frame();
            let (
                render_bridge,
                scene_drawables,
                ui_renderer,
                window_owner,
                ime,
                receiving_ui,
                mouse,
                display_overlay,
            ) = game_client.split_render_bridge_drawables_and_ui_renderer();
            #[cfg(gpui_menu_native)]
            let menu_projected = capture_shell_backdrop.is_some()
                || self.application.gpui_menu.as_ref().is_some_and(|menu| menu.renders_in_process_overlay());
            let filming = self.host.golden_capture.as_ref().and_then(|g| g.movie.as_ref()).is_some_and(|m| m.rolling());
            let mut ui_draw = ui_renderer.filter(|_| !filming).map(|renderer| {
                renderer.set_construction_text_scale(text_scale);
                let draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                    renderer,
                    window_owner,
                    display_facts,
                    mouse,
                    ime,
                )
                .with_display_overlay(display_overlay, self.application.is_windowed, caption_scale)
                .with_command_hints(command_hints, client_frame)
                .with_receiving_power_observation(receiving_power)
                .with_receiving_ui(receiving_ui);
                #[cfg(gpui_menu_native)]
                let draw = match self.application.gpui_menu.as_mut() {
                    Some(host) if host.hud_enabled && !menu_projected => draw.with_gpui_surface(
                        &mut host.surface, &host.hud.delegated,
                    ),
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
            let terrain_owner = decoupled_meta
                .as_deref()
                .map(|meta| &meta.terrain_logic)
                .unwrap_or_else(|| self.game_logic.services.world_services.terrain());
            let terrain = super::native_frame_receiver::DrawTerrain::capture(terrain_owner);
            let using_decoupled_view = decoupled_view.is_some();
            let draw_view = match decoupled_view.take() {
                Some(snapshot) => super::native_frame_receiver::DrawView::from_snapshot(snapshot),
                None => super::native_frame_receiver::DrawView::take(&mut self.game_logic.view.session_view),
            };
            let mut receiver = super::native_frame_receiver::NativeFrameReceiver {
                ground: self.effects.world_environment.ground(),
                view: draw_view,
                terrain,
                shroud: self.last_presentation_frame.as_deref().map(|frame| frame.fow_grid()),
                feedback: Default::default(),
                drawables: scene_drawables,
                look_at_modes: &mut self.camera.look_at_modes,
                world_bounds,
                slave_source,
                slave_binding_key,
                host_epoch: self.render.host_direct_visual_world_epoch,
                logic_frame: presentation_logic_frame,
                use_shadow_decals,
            };
            let result = render_pipeline.execute(
                graphics_system,
                crate::graphics::render_pipeline::RenderFrame {
                    view: &view_matrix,
                    projection: &projection_matrix,
                    eye: camera_position,
                    delta_seconds: render_time_delta,
                    model_loading,
                    skip_world_scene,
                    client: crate::graphics::render_pipeline::ClientFrame {
                        bridge: render_bridge,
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
            } else {
                let _ = receiver.view.into_snapshot();
            }
            (result, feedback)
        };
        #[cfg(feature = "game_client")]
        {
            // Consume exactly once, even if a later GPU pass failed after the draw advanced.
            self.apply_native_frame_feedback(feedback);
            render_result?;
            // An occluded Metal window can produce GPU color without a
            // surface present. Track the two independently, once per step.
            if !skip_world_scene && let Some(output) = self.render.render_pipeline.last_window_frame_output()
                && let Some(worker) = self.simulation.sim_worker.as_mut()
                && let Some(frame) = self.last_presentation_frame.as_ref()
            {
                let epoch = frame.poses.host_physics_visuals.world_epoch;
                let visible = output == ww3d_renderer_3d::rendering::wgpu_main_renderer::WindowFrameOutput::Surface;
                worker.record_rendered_step(epoch, draw_tick, visible);
                if draw_tick != frame.frame.0 {
                    worker.record_motion_draw(epoch, draw_tick, self.render.render_pipeline.moved_retained_items());
                }
            }
        }
        #[cfg(not(feature = "game_client"))]
        self.render_pipeline.execute(
            &mut self.graphics_system,
            crate::graphics::render_pipeline::RenderFrame {
                view: &view_matrix,
                projection: &projection_matrix,
                eye: camera_position,
                delta_seconds: render_time_delta,
                model_loading,
                skip_world_scene,
                callbacks: Default::default(),
            },
            None,
        )?;
        self.commit_scene_feedback();
        log::trace!(target: "presentation_clock",
            "scene draw={} epoch={} tick={} worker={} scheduled={:.5} blend={:.5} eye={:.4},{:.4},{:.4} items={} terrain={} {}",
            render_call, self.render.host_direct_visual_world_epoch,
            draw_tick, self.game_logic.is_simulating(), self.clock.render_limit.alpha().unwrap_or(1.),
            interpolation_alpha.unwrap_or(1.), camera_position.x, camera_position.y, camera_position.z,
            self.render.render_pipeline.debug_render_item_count(),
            self.render.render_pipeline.debug_last_terrain_visible_chunks(),
            self.render.render_pipeline.trace_unit_draws(self.last_presentation_frame.as_deref()));
        let render_pipeline_elapsed = render_pipeline_started.elapsed();

        let attachments_started = Instant::now();
        self.drain_renderer_attachments();
        let attachments_elapsed = attachments_started.elapsed();
        let total_elapsed = render_started.elapsed();
        if total_elapsed >= Duration::from_millis(200) {
            warn!(
                "Render breakdown: total={:?} pipeline={:?} attachments={:?} state={:?} render_items={} model_missing={} deferred_loads={}/{} startup_progress={:.0}%",
                total_elapsed,
                render_pipeline_elapsed,
                attachments_elapsed,
                self.transition.current_state,
                self.render.render_pipeline.debug_render_item_count(),
                self.render.render_pipeline.debug_last_model_missing(),
                self.render.render_pipeline.debug_last_deferred_model_loads(),
                self.render.render_pipeline.debug_last_deferred_model_load_budget(),
                self.startup.last_reported_progress * 100.0
            );
        }
        if render_call < 30 || (render_call < 50 && matches!(self.transition.current_state, GameState::Menu)) {
            info!(
                "render() #{} done, pipeline={:?} total={:?} state={:?}",
                render_call,
                render_pipeline_elapsed,
                render_started.elapsed(),
                self.transition.current_state
            );
        }
        #[cfg(feature = "game_client")]
        self.control.game_client.decrement_cinematic_overlay_frame();
        #[cfg(feature = "game_client")]
        self.flush_display_capture();
        Ok(())
    }

    fn stage_scene_inputs(&mut self) {
        #[cfg(feature = "game_client")]
        if !self.game_logic.is_simulating()
            && let Some(frame) = self.last_presentation_frame.as_ref()
        {
            self.render.render_pipeline.ensure_specialized_draw_inputs(
                frame,
                &self.control.game_client,
                self.render.host_direct_visual_world_epoch,
            );
            self.render.render_pipeline.capture_direct_draw_inputs(
                frame,
                &self.control.game_client,
                self.render.host_direct_visual_world_epoch,
            );
        }
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.render.render_pipeline
                .set_skybox_enabled(pres.world_env.skybox_enabled);
            if let Some(textures) = pres.world_env.skybox_textures.clone() {
                self.render.render_pipeline.set_skybox_hint(textures);
            }
        }
    }

    #[cfg(feature = "game_client")]
    fn collect_draw_radius_items(&mut self) -> Vec<game_client::effects::decals::DecalRenderItem> {
        let live_terrain_decals = self
            .last_presentation_frame
            .as_ref()
            .map(|frame| {
                crate::presentation_frame::live_terrain_decal_specs(
                    &frame.objects,
                    frame.local.team,
                )
            })
            .unwrap_or_default();
        let render_pipeline = &self.render.render_pipeline;
        let native_specs = live_terrain_decals.into_iter().map(|spec| {
            // `-interpolate`: the decal center rides the blended pose of
            // the object it is anchored to; identity otherwise.
            let position = render_pipeline.interpolate_object_point(
                spec.object_id,
                glam::Vec3::from(spec.position),
            );
            game_client::radius_decal::LiveTerrainDecalSpec {
                texture: spec.texture,
                radius: spec.radius,
                position: [position.x, position.y, position.z],
                color: spec.color,
                opacity: spec.opacity,
            }
        });
        self.control.game_client.collect_native_radius_render_items(native_specs)
    }

    fn commit_scene_feedback(&mut self) {
        let ghost_draws = self.render.render_pipeline.take_committed_host_ghost_draws();
        if !ghost_draws.is_empty() {
            self.push_sim_feedback(super::tick_meta::SimFeedback::AdmitHostGhostDraws(
                ghost_draws,
            ));
            if !self.game_logic.is_simulating() {
                self.drain_sim_feedback();
            }
        }
        if !self.game_logic.is_simulating() {
            self.render.needs_scene_recollect = false;
        }
    }

    fn refresh_render_hud(&mut self) -> Result<()> {
        // Keep the completed HUD and leave queued UI events for the match
        // owner. Rebinding the control bar requires the live action catalogue.
        if !self.game_logic.is_simulating()
            && !matches!(self.transition.current_state, GameState::Loading | GameState::Menu)
        {
            // Production presentation consumer: when a post-logic snapshot exists,
            // GameUIState is built from PresentationFrame only (no live object walks).
            // Render UI presentation consumer via host helper.
            let mut ui_state = self.host_build_render_ui_state_from_presentation();
            // radar/script/clock/diag overlays via host helper.
            self.host_apply_render_ui_presentation_overlays(&mut ui_state);
            self.process_ui_events().map_err(anyhow::Error::msg)?;
            // minimap/radar/victory UI residual via host helper.
            self.host_finalize_render_ui_state(ui_state);
        }

        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn stage_waypoint_overlay(
        &mut self,
        skip_world_scene: bool,
        decoupled_meta: Option<&super::tick_meta::PublishedTickMeta>,
    ) {
        if !self.game_logic.is_simulating() {
            let waypoints = self.control.game_client.in_game_ui_subsystem()
                .filter(|_| !skip_world_scene)
                .map(|ui| {
                    let in_waypoint_mode = self.orders.sticky_waypoint_mode
                        || self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt));
                    // Main's receiving hover catalog stores a host ObjectId.
                    let hovered = ui.get_moused_over_drawable_id();
                    let hovered = (!in_waypoint_mode && hovered != 0)
                        .then(|| self.control.game_client.get_drawable_for_object(hovered))
                        .flatten()
                        .map(|_| ObjectId(hovered));
                    if self.camera.look_at_modes.formation_drag.is_some()
                        && self.pointer.rmb_deselect_down_screen.is_none()
                    {
                        self.formation_drag_preview()
                    } else if self.modern_camera_enabled() && !in_waypoint_mode {
                        self.modern_order_paths(hovered)
                    } else if let Some(meta) = decoupled_meta {
                        if in_waypoint_mode {
                            meta.waypoint_paths_selected.clone()
                        } else {
                            Vec::new()
                        }
                    } else {
                        crate::presentation_frame::waypoint_overlay::capture(
                            &self.game_logic,
                            in_waypoint_mode,
                            hovered,
                        )
                    }
                })
                .unwrap_or_default();
            self.render.render_pipeline.stage_native_waypoint_overlay(
                &mut self.render.graphics_system,
                waypoints,
            );
        }

    }

    fn prepare_draw_timing(
        &mut self,
        decoupled_meta: Option<&super::tick_meta::PublishedTickMeta>,
        render_time_delta: f32,
    ) -> DrawTiming {
        self.render.render_pipeline.begin_presentation_draw(self.last_presentation_frame.as_ref());
        #[cfg(feature = "game_client")]
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            self.render.render_pipeline.hear_falls(&self.effects.gunfire.falls, &self.effects.gunfire.charges, &self.effects.gunfire.knocks, frame.frame.0);
        }
        #[cfg(feature = "game_client")]
        if self.game_logic.is_simulating() && let Some(worker) = self.simulation.sim_worker.as_ref()
            && let Some(step) = worker.next_world_step()
        {
            self.render.render_pipeline.advance_world_step(&step);
            worker.recycle_step(step);
        }
        // Use the presentation deadline between fixed ticks. Legacy hosts
        // retain the explicit -interpolate accumulator path.
        // A retained step advances independently of its full scene anchor.
        // Use one tick for interpolation, successful draw accounting and traces.
        let (draw_tick, phase) = if let Some(frame) = &self.last_presentation_frame {
            let completed = decoupled_meta
                .filter(|meta| meta.frame == frame.frame.0)
                .map(|meta| meta.completed_at);
            let (tick, time) = self.render.render_pipeline.retained_step(frame.frame.0)
                .map_or((frame.frame.0, completed), |(tick, time)| (tick, Some(time)));
            // The client owns the full publication for one draw before
            // resubmission. Its last retained pose still has to bridge
            // that draw and the beginning of the next worker step.
            let streaming = self.game_logic.is_simulating() || self.async_full_tick_eligible();
            (tick, self.clock.render_limit.published_alpha(tick, time, Instant::now(), streaming))
        } else {
            (0, self.clock.render_limit.alpha())
        };
        let phase = self.host.golden_capture.as_ref().filter(|g| !g.logic_frozen())
            .and_then(|g| g.movie.as_ref()).map(|m| m.alpha()).or(phase);
        self.render.render_pipeline.set_render_interpolation_enabled(
            phase.is_some() || self.render.render_interpolation,
        );
        // The animated shell also owns fixed ticks. Only use its scheduled
        // phase, never a stale match accumulator during a menu transition.
        let live_shell = phase.is_some()
            && self.transition.current_state == GameState::Menu
            && self.last_presentation_frame.as_ref().is_some_and(|frame| frame.match_info.game_mode == GameMode::Shell);
        let is_paused = decoupled_meta
            .map_or_else(|| self.game_logic.is_paused(), |meta| meta.paused);
        let interpolation_alpha = if (phase.is_some() || self.render.render_interpolation)
            && (matches!(self.transition.current_state, GameState::InGame) || live_shell)
            && !is_paused
            && !self.presentation_or_boot_time_frozen()
            && self.clock.fixed_logic_step.is_none()
            && self
                .host.golden_capture
                .as_ref()
                .is_none_or(|golden| !golden.logic_frozen())
        {
            Some(phase.unwrap_or_else(|| {
                if let Some(meta) = decoupled_meta {
                    let step = f64::from(game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL);
                    (meta.completed_at.elapsed().as_secs_f64() / step).clamp(0.0, 1.0) as f32
                } else {
                    self.game_logic.logic_interpolation_alpha()
                }
            }))
        } else {
            None
        };
        self.render.render_pipeline
            .set_interpolation_alpha(interpolation_alpha);
        self.render.render_pipeline.prepare_interpolation();
        DrawTiming { draw_tick, interpolation_alpha, render_time_delta }
    }

    fn prepare_draw_camera(
        &mut self,
        timing: DrawTiming,
        #[cfg(feature = "game_client")] decoupled_view: Option<&super::native_frame_receiver::DrawViewSnapshot>,
        #[cfg(feature = "game_client")] decoupled_meta: Option<&super::tick_meta::PublishedTickMeta>,
    ) -> DrawCamera {
        let DrawTiming { draw_tick, interpolation_alpha, .. } = timing;
        let following = if self.game_logic.is_simulating() {
            self.last_presentation_frame.as_deref()
                .is_some_and(|frame| frame.camera_follow_object_id.is_some())
        } else {
            self.presentation_or_boot_camera_follow_active()
        };
        let continuous = self.camera.tracking_selection
            || following
            || self.camera.look_at_modes.look_at_host_is_scrolling();
        #[cfg(feature = "game_client")]
        let (camera, camera_target) = if let Some(view) = decoupled_view {
            (&view.camera, view.target)
        } else {
            let view = &self.game_logic.view.session_view;
            (&view.camera, view.target)
        };
        #[cfg(not(feature = "game_client"))]
        let (camera, camera_target) = (&self.game_logic.session_view.camera, self.game_logic.session_view.target);
        let camera_base_pos = camera.camera_position;
        let camera_zoom = camera.camera_zoom;
        let raw_view_matrix = camera.view_matrix;
        let projection_matrix = camera.projection_matrix;
        #[cfg(feature = "game_client")]
        let camera_viewport = camera.viewport;
        // The worker can advance the selected unit before the host runs
        // LookAt again. Sample its actual mesh displacement in that case.
        // Applying the new phase to the old eye pair moves the view backwards.
        let tracking = self.last_presentation_frame.as_deref()
            .filter(|_| self.camera.tracking_selection && interpolation_alpha.is_some())
            .and_then(|frame| {
                let id = *frame.selected.first()?;
                let anchor = frame.objects.by_id(id)?.position;
                let shown = self.render.render_pipeline.interpolate_object_point(id, anchor);
                let camera = self.displayed_camera();
                Some(camera.constrain_target_if_cached(shown) - camera.constrain_target_if_cached(anchor))
            });
        // A borrowed camera is already at the end of the earlier segment.
        let advanced = self.last_presentation_frame.as_ref().is_some_and(|f| draw_tick > f.frame.0);
        let (camera_position, camera_zoom) = if let Some(offset) = tracking {
            (self.clock.render_limit.track_drawable(camera_base_pos, offset), camera_zoom)
        } else if let Some(alpha) = interpolation_alpha
            && let Some(shown) = self.clock.render_limit.present_keyboard(super::render_limit::KeyboardView {
                eye: camera_base_pos,
                target: camera_target,
                view: raw_view_matrix,
                zoom: camera_zoom,
            }, alpha)
        {
            shown
        } else {
            (self.clock.render_limit.present_camera(camera_base_pos, interpolation_alpha, continuous && !advanced), camera_zoom)
        };
        let view_matrix = self.clock.render_limit.displayed_view(camera_base_pos, raw_view_matrix);
        #[cfg(feature = "game_client")]
        {
            let ui = self.control.game_client.in_game_ui_subsystem();
            let camera = crate::graphics::radar_view::RadarCamera::capture_from_parts(
                camera_viewport,
                view_matrix,
                projection_matrix,
                camera_target.y,
                decoupled_meta.map_or_else(
                    || self.game_logic.radar().terrain_average_z(),
                    |meta| meta.radar_terrain_average_z,
                ),
            );
            let radar_frame = if let Some(meta) = decoupled_meta {
                crate::graphics::ui_radar::NativeRadarFrame::capture_with_owner(
                    camera,
                    &meta.radar_owner_identity,
                    ui,
                )
            } else {
                crate::graphics::ui_radar::NativeRadarFrame::capture(
                    camera,
                    self.game_logic.radar(),
                    ui,
                )
            };
            self.render.render_pipeline.set_native_radar_frame(radar_frame);
        }
        DrawCamera { camera_position, camera_zoom, view_matrix, projection_matrix }
    }

    fn stage_selection_overlay(
        &mut self,
        camera: DrawCamera,
        skip_world_scene: bool,
        use_shadow_decals: bool,
        occluded_luminance: Option<f32>,
    ) {
        let DrawCamera { camera_position, camera_zoom, view_matrix, projection_matrix } = camera;
        // RTS3DScene::Flush draws projected shadows on every rendered world,
        // including the shell map, before the gameplay selection overlay.
        #[cfg(feature = "game_client")]
        let native_shadows = {
            self.render.render_pipeline.set_reuse_collected_items(self.game_logic.is_simulating());
            let assets = &self.application.application_assets;
            self.render.render_pipeline.admit_native_projected_shadows(
                use_shadow_decals,
                |path| {
                    crate::lock_or_recover(assets)
                        .archive_file_system_mut()
                        .open_file_sync(path)
                        .ok()
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let native_shadows = false;

        // Screen-space health bars and drag marquee use the frozen presentation.
        if !skip_world_scene && matches!(self.transition.current_state, GameState::InGame | GameState::Paused)
        {
            let (display_w, display_h) = super::types::logical_window_extent_for_mode(&self.application.window, self.host.headless);
            let drag_rect = if self.host_is_selecting() {
                self.selection.selection_start_screen.map(|start| {
                    crate::graphics::selection_renderer::DragSelectRect {
                        mode: self.marquee_mode(),
                        start: glam::Vec2::new(start.0.trunc(), start.1.trunc()),
                        end: glam::Vec2::new(
                            self.pointer.mouse_position.0.trunc(),
                            self.pointer.mouse_position.1.trunc(),
                        ),
                        window_width: display_w as f32,
                        window_height: display_h as f32,
                    }
                })
            } else {
                None
            };
            // C++ InGameUI::postDraw renders this only while LookAtXlat has a
            // live RMB scroll anchor. Main owns that gesture in AuthorityOnly,
            // so derive the visual residual from Main input rather than the
            // legacy GameClient singleton.
            let rmb_scroll_anchor =
                crate::cnc_game_engine::options_bridge::active_rmb_scroll_anchor_overlay(
                    self.pointer.draw_rmb_scroll_anchor && !self.modern_camera_enabled(),
                    self.pointer.is_rmb_scrolling,
                    self.pointer.rmb_scroll_anchor,
                    (display_w as f32, display_h as f32),
                );
            let ground_markers = self.collect_ground_marker_circles();
            #[cfg(feature = "game_client")]
            let hovered_drawable = self
                .control.game_client
                .in_game_ui_subsystem()
                .map(|ui| ui.get_moused_over_drawable_id())
                .filter(|id| *id != 0);
            #[cfg(not(feature = "game_client"))]
            let hovered_drawable = None;
            crate::graphics::selection_renderer::enqueue_selection_render(
                &mut self.render.render_pipeline,
                &view_matrix,
                &projection_matrix,
                drag_rect,
                rmb_scroll_anchor,
                self.last_presentation_frame.as_deref(),
                native_shadows,
                use_shadow_decals,
                ground_markers,
                self.overlays.show_move_lines,
                self.overlays.show_attack_lines,
                (display_w as f32, display_h as f32),
                camera_zoom,
                hovered_drawable,
            );
            let outline_units = self.modern_camera_enabled();
            crate::graphics::occlusion_bridge::stage_occluded_player_color_pass(
                &mut self.render.render_pipeline,
                self.last_presentation_frame.as_deref(),
                camera_position,
                occluded_luminance,
                outline_units,
                hovered_drawable,
            );
        }
    }

    #[cfg(feature = "game_client")]
    fn prepare_scene_projection(
        &mut self,
        camera: DrawCamera,
        interpolation_alpha: Option<f32>,
        display: super::scene_options::SceneOptions,
        reduced_surface_motion: bool,
    ) -> glam::Mat4 {
        let DrawCamera { projection_matrix, view_matrix, .. } = camera;
        use ww3d_renderer_3d::rendering::post_process::SceneEffects;
        let effects = SceneEffects::for_quality(display.quality, display.aa, display.occlusion, display.bloom);
        let view_projection = projection_matrix * view_matrix;
        let scene = self.last_presentation_frame.as_ref();
        let view = game_client::terrain::terrain_visual::SurfaceView::new(view_projection);
        let motion = scene.filter(|_| !reduced_surface_motion);
        let wakes = view.select(motion.into_iter().flat_map(|frame| frame.poses.surface_motion.live.iter().copied())
            .map(|(id, [x, y, z, radius])| {
                let p = self.render.render_pipeline.interpolate_object_point(id, glam::Vec3::new(x, y, z));
                [p.x, p.y, p.z, radius]
            }));
        if let Some(terrain) = self.render.render_pipeline.native_terrain_mut() {
            terrain.hold_still(reduced_surface_motion);
            terrain.set_scene_quality(display.quality);
            terrain.set_grass_enabled(display.grass);
            terrain.admit_coastal_rocks(scene.into_iter().flat_map(|f| f.visible_coastal_rocks(view_projection)));
            if let Some(frame) = motion {
                let flow = &frame.poses.surface_motion;
                terrain.present_surface_wakes(view, wakes, interpolation_alpha, &flow.deposits);
                let wings = flow.wings.iter().copied();
                if self.game_logic.is_simulating() {
                    terrain.project_surface_cover(view, wings);
                } else {
                    terrain.set_surface_cover(view, wings, self.effects.world_environment.surfaces.shelters.obstacles());
                }
                if terrain.needs_wind_shelter() {
                    terrain.set_wind_shelter(self.effects.world_environment.surfaces.decks.iter().copied());
                } else {
                    terrain.set_wind_shelter([]);
                }
            } else {
                terrain.clear_surface_motion();
                if !self.game_logic.is_simulating()
                    && let Some(frame) = scene
                {
                    terrain.set_foundations(frame.world_env.terrain_motion.frame,
                        self.effects.world_environment.surfaces.shelters.obstacles());
                }
            }
            self.render.render_pipeline.scene_projection(effects, projection_matrix, view_matrix)
        } else {
            self.render.render_pipeline.scene_projection(SceneEffects::default(), projection_matrix, view_matrix)
        }
    }

    #[cfg(feature = "game_client")]
    fn capture_draw_particles(
        &mut self,
        camera: DrawCamera,
        render_time_delta: f32,
        min_height: f32,
    ) -> Option<crate::graphics::render_pipeline::NativeParticleFrame> {
        let DrawCamera { camera_position, view_matrix, projection_matrix, .. } = camera;
        if self.game_logic.is_simulating() {
            let mut cached = self.render.last_prepared_particles.clone();
            if let Some(frame) = cached.as_mut() {
                frame.refresh_camera(
                    view_matrix,
                    projection_matrix,
                    camera_position,
                    render_time_delta,
                    min_height,
                );
            }
            cached
        } else {
            let captured = self.render.render_pipeline.capture_native_particles(
                self.control.game_client.particle_systems_mut(),
                view_matrix,
                projection_matrix,
                camera_position,
                render_time_delta,
            );
            self.render.last_prepared_particles = if self.async_full_tick_eligible() {
                captured.clone()
            } else {
                None
            };
            captured
        }
    }

    #[cfg(feature = "game_client")]
    fn prepare_draw_particles(
        &mut self,
        camera: DrawCamera,
        timing: DrawTiming,
        decoupled_meta: Option<&super::tick_meta::PublishedTickMeta>,
        style: i32,
        reduced_surface_motion: bool,
    ) -> Option<crate::graphics::render_pipeline::NativeParticleFrame> {
        let DrawCamera { camera_position, view_matrix, projection_matrix, .. } = camera;
        let DrawTiming { draw_tick, interpolation_alpha, render_time_delta } = timing;
        let min_height = self.last_presentation_frame.as_ref()
            .and_then(|scene| scene.world_env.runtime_heightmap.as_ref())
            .map_or(0., |map| map.lowest_ground);
        let mut prepared_particles =
            self.capture_draw_particles(camera, render_time_delta, min_height);
        let step_fx = self.last_presentation_frame.as_ref()
            .and_then(|base| self.render.render_pipeline.retained_effects(base.frame.0, draw_tick));
        if let Some(fx) = &step_fx {
            self.effects.world_environment.surfaces.observe_clouds(draw_tick, &fx.bursts);
        }
        let surface_fx = step_fx.as_deref().map_or(&self.effects.world_environment.surface_fx, |s| &s.surface);
        let has_air = step_fx.as_deref().map_or_else(
            || self.last_presentation_frame.as_ref().is_some_and(|s| s.has_airborne_effects()),
            |s| !s.bursts.is_empty() || s.airborne.as_ref().is_some_and(|air| air.parcels().iter().any(|p| p.visible_cloud())),
        );
        if style != 0 && let Some(scene) = self.last_presentation_frame.as_deref() {
            // Poison is only seen where the player can see.
            self.effects.gunfire.banks.rise_from(draw_tick as f32 * generals_sim::time::LOGIC_FRAME_TIMESTEP, || surface_fx.ground_effects.iter()
                .filter(|(p, c)| c.gas + c.dissolved + c.fallout > 0.05
                    && scene.fow_grid().state_at_world_xy(p.x, p.y) == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE)
                .map(|(p, c)| (glam::Vec3::new(p.x, p.y, c.height), c.gas + c.dissolved, c.fallout)));
        }
        if prepared_particles.is_none()
            && (self.render.render_pipeline.native_terrain().is_some_and(|map| map.has_rotor_wash())
                || !surface_fx.patches.is_empty()
                || !surface_fx.attached_fires.is_empty()
                || !surface_fx.ground_effects.is_empty()
                || !self.effects.world_environment.surfaces.replaced_clouds.is_empty()
                || !self.effects.world_environment.blasts.is_empty()
                || self.effects.gunfire.active()
                || has_air)
        {
            prepared_particles = crate::graphics::render_pipeline::NativeParticleFrame::for_environment(
                view_matrix, projection_matrix, camera_position, render_time_delta, min_height,
            );
        }
        let terrain_ref = decoupled_meta
            .map(|meta| &meta.terrain_logic)
            .unwrap_or_else(|| self.game_logic.services.world_services.terrain());
        let grid_ref = decoupled_meta
            .and_then(|meta| meta.particle_grid.as_deref())
            .unwrap_or_else(|| &self.game_logic.pathfinding_system.grid);
        if let Some(map) = self.render.render_pipeline.native_terrain_mut() {
            let bursts = self.last_presentation_frame.as_deref()
                .map(|scene| step_fx.as_deref().map_or(&scene.effects.nuclear_bursts, |s| &s.bursts))
                .filter(|b| !reduced_surface_motion && !b.is_empty());
            if let Some(bursts) = bursts && let Ok(terrain) = terrain_ref.read() {
                let grid = grid_ref;
                let lag = interpolation_alpha.map_or(0., |a| 1. - a);
                map.admit_water_bursts(bursts.iter().filter_map(|b| {
                    let water = grid.particle_contact(&terrain, b.center).plane.exposed_water()?;
                    let time = (b.elapsed_ticks as f32 - lag).max(0.) / generals_sim::special_power_strikes::NEUTRON_LOGIC_FPS;
                    ((water - b.center.z).abs() <= 6. && time < 3.15)
                        .then_some((glam::Vec3::new(b.center.x, water, b.center.y), time))
                }));
            } else {
                map.admit_water_bursts([]);
            }
        }
        if let Some(frame) = prepared_particles.as_mut() {
            frame.apply_sprite_preferences(style == 0, style == 1 || reduced_surface_motion);
            if style != 0 && let Some(map) = self.render.render_pipeline.native_terrain() {
                use glam::Vec3Swizzles;
                let (to_sun, time, _) = map.sky_state();
                frame.use_gas(game_client::effects::particle_renderer::GasLight {
                    to_sun: to_sun.xzy(), time, night: map.night(),
                });
            }
            if style != 0 && let Ok(terrain) = terrain_ref.read() {
                let grid = grid_ref;
                let contact = |pos| grid.particle_contact(&terrain, pos);
                let map = self.render.render_pipeline.native_terrain();
                let surface = |pos: glam::Vec3| self.effects.world_environment.impact_surface(
                    pos.truncate(), map.map_or_else(Default::default, |m| m.impact_surface_at(pos.x, pos.y)),
                );
                let replaced = &self.effects.world_environment.surfaces.replaced_clouds;
                let blasts = &self.effects.world_environment.blasts;
                let transmission = |from, to, reach| {
                    let ridge = crate::game_logic::GameLogic::pressure_over_ground_with_grid(
                        grid, terrain.geometry(), from, to,
                    );
                    let barriers = self.effects.world_environment.surfaces.shelters.pressure_barriers(from, to);
                    ridge * crate::game_logic::GameLogic::wall_transmission(reach, barriers)
                };
                if let Some(scene) = self.last_presentation_frame.as_deref().filter(|_| has_air || !replaced.is_empty() || !blasts.is_empty() || frame.has_bursts() || self.effects.gunfire.active()) {
                    let lag = interpolation_alpha.map_or(0., |a| 1. - a);
                    let seconds = (draw_tick as f32 - lag) * generals_sim::time::LOGIC_FRAME_TIMESTEP;
                    let wind = step_fx.as_deref().map_or(scene.world_env.terrain_motion, |s| s.motion).wind();
                    frame.weigh(&self.effects.gunfire.charges, &self.effects.gunfire.hulls, &self.effects.gunfire.wakes(draw_tick, lag), draw_tick, lag, wind);
                    frame.hang_banks(&mut self.effects.gunfire.banks, seconds, wind);
                    frame.add_worksites(
                        &self.effects.gunfire.sites(draw_tick),
                        seconds,
                        wind,
                        |pos| contact(pos).pickup(|| map.map_or_else(Default::default, |m| m.impact_surface_at(pos.x, pos.y))).1,
                    );
                    frame.add_spouts(self.effects.gunfire.hoses(), seconds);
                    frame.add_zones(
                        &self.effects.gunfire.zones(draw_tick, lag),
                        seconds,
                        wind,
                        |pos| contact(pos).pickup(|| Default::default()).0,
                    );
                    frame.add_sky_beams(
                        &self.effects.gunfire.beams(draw_tick, lag),
                        seconds,
                        wind,
                        |pos| contact(pos).pickup(|| map.map_or_else(Default::default, |m| m.impact_surface_at(pos.x, pos.y))).1,
                    );
                    let reach = crate::game_logic::GameLogic::neutron_reach();
                    frame.add_airborne_effects(
                        scene, step_fx.as_deref(), draw_tick, replaced, blasts, lag, style == 1 || reduced_surface_motion,
                        |pos| contact(pos).pickup(|| surface(pos)),
                        // A blast throws up what was there before it, not its own crater.
                        |pos| contact(pos).pickup(|| map.map_or_else(Default::default, |m| m.impact_surface_at(pos.x, pos.y))),
                        |origin, pos| {
                            use glam::Vec3Swizzles;
                            transmission(origin.xzy() + glam::Vec3::Y, pos.xzy() + glam::Vec3::Y, reach)
                        },
                    );
                }
                if let Some(map) = map {
                    frame.apply_impact_surfaces(|pos| {
                        let hit = contact(pos);
                        let material = hit.material(|| surface(pos));
                        (material, hit.plane.exposed_water())
                    });
                    if style == 2 && !reduced_surface_motion
                        && let Some(scene) = self.last_presentation_frame.as_ref()
                    {
                        let wind = step_fx.as_deref().map_or(scene.world_env.terrain_motion, |s| s.motion).wind();
                        let wall = |x, y| grid.is_point_on_wall(glam::Vec3::new(x, 0., y));
                        // Resolve every visible shelter hull once per frame;
                        // the per-particle probe then tests swept hulls
                        // directly instead of walking the partition manager.
                        let surfaces = &self.effects.world_environment.surfaces;
                        let clear = |from: glam::Vec3, to: glam::Vec3| {
                            use glam::Vec3Swizzles;
                            grid.particle_drift_clear(&terrain, from, to)
                                && surfaces.shelters.airflow_clear(from.xzy(), to.xzy())
                        };
                        let air = map
                            .surface_airflow(wind)
                            .with_wings(scene.poses.surface_motion.wings.iter().copied());
                        let thermal = |pos: glam::Vec3| {
                            use glam::Vec3Swizzles;
                            let mut sample = self.effects.world_environment.ground().thermal_in_column(pos.xzy(), || {
                                let hit = contact(pos);
                                Some((hit.receiver(), hit.plane.exposed_water().unwrap_or(hit.plane.height)))
                            }, |floor| clear(pos.with_z(floor), pos));
                            if let Some(field) = step_fx.as_deref().map_or(&scene.effects.airborne, |s| &s.airborne) {
                                use generals_sim::environment::atmosphere::Atmosphere;
                                let point = pos.xzy();
                                let (heat, vapor, _) = Atmosphere::sample_exposed::<false>(
                                    field.parcels(), point, |from| clear(from.xzy(), pos),
                                );
                                let kick = field.pressure_at(point, |f| transmission(f.origin, point, f.reach())).xz();
                                if heat > 0. || vapor > 0. || kick != glam::Vec2::ZERO {
                                    let air = sample.get_or_insert_with(Default::default);
                                    air.heat = air.heat.max(heat);
                                    air.wetness = air.wetness.max(vapor);
                                    // The floor can remember this same wave. Do not add it twice.
                                    if kick.length_squared() > air.wind_impulse.length_squared() {
                                        air.wind_impulse = kick;
                                    }
                                }
                            }
                            sample
                        };
                        frame.add_surface_transport(
                            scene,
                            &surface_fx.patches,
                            &surface_fx.attached_fires,
                            &surface_fx.ground_effects,
                        );
                        frame.stir_gas(&air);
                        frame.apply_airflow(&air, clear, thermal, |pos| {
                            if wall(pos.x, pos.y) { return None; }
                            // Broken masonry is a bed of loose dust.
                            if let Some(top) = self.render.render_pipeline.rubble_at(pos.x, pos.y) {
                                return Some((top, game_client::effects::particle_renderer::RotorSurface::Ground(game_client::terrain::scorch_mesh::ImpactSurface::Sand)));
                            }
                            contact(pos).rotor_pickup(|| surface(pos))
                        });
                        if let Some(rain) = surfaces.rain {
                            let ground = self.effects.world_environment.ground();
                            let sample = |p: glam::Vec3| ground.sample_on(contact(p).receiver(), p.truncate());
                            frame.apply_ground_memory(
                                &sample,
                                rain,
                                &self.effects.collapse_dust.sources(draw_tick).into_iter().chain(self.render.render_pipeline.crumbling(draw_tick)).collect::<Vec<_>>(),
                                &surfaces.spray,
                            );
                            let lag = interpolation_alpha.map_or(0., |a| 1. - a);
                            frame.add_crash_breakup(&self.effects.crash_breakup.sources(draw_tick, lag), &sample);
                            frame.add_gunfire(
                                &self.effects.gunfire.sources(draw_tick, lag), &self.effects.gunfire.motors(lag),
                                (draw_tick as f32 - lag) * generals_sim::time::LOGIC_FRAME_TIMESTEP, &sample,
                            );
                        }
                    }
                }
                frame.soften_surface_contacts(
                    |pos| contact(pos).plane,
                    |from, to| grid.particle_deck_crossing(&terrain, from, to),
                );
                frame.settle_gas();
            }
        }
        prepared_particles
    }

    #[cfg(feature = "game_client")]
    fn apply_pending_display_mode(&mut self) {
        let Some(mode) = self.control.game_client.take_pending_display_mode() else {
            return;
        };
        // C++ TheDisplay width/height is the logical client size; winit maps it
        // to the physical backbuffer via scale_factor, so request LogicalSize.
        let logical = winit::dpi::LogicalSize::new(f64::from(mode.xres), f64::from(mode.yres));
        let _ = self.application.window.request_inner_size(logical);
        if let Err(err) = self.set_fullscreen(!mode.windowed) {
            warn!("W3DDisplay setDisplayMode fullscreen failed: {err:?}");
        }
        let scale = self.application.window.scale_factor().max(0.0001);
        self.resize(logical.to_physical(scale));
        // Sync the logical client size (C++ TheDisplay width/height) immediately
        // so the UI renderer and window manager track the new mode this frame.
        self.sync_ui_screen_size();
    }

    #[cfg(feature = "game_client")]
    fn sync_ui_screen_size(&mut self) -> bool {
        let size = self.application.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return false;
        }
        let (width, height) = logical_window_extent_for_mode(&self.application.window, self.host.headless);
        if let Some(renderer) = self.control.game_client.ui_renderer_mut() {
            renderer.set_screen_size(width, height);
        }
        self.control.game_client.window_manager_owner().with_manager(|manager| {
            manager.set_screen_size(width as i32, height as i32);
        });
        true
    }

    #[cfg(feature = "game_client")]
    fn flush_display_capture(&mut self) {
        // C++ W3DDisplay::takeScreenShot writes user-data sshotNNN.bmp of the backbuffer.
        if let Some(path) = self
            .control.game_client
            .script_display_receiver()
            .fx_mut()
            .take_pending_screenshot()
        {
            if !self
                .control.game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_screenshot(&path)
            {
                self.render.ww3d.lock().make_screenshot(&path);
            }
        }
        // C++ WW3D::Toggle_Movie_Capture("Movie", 30) dumps the presented framebuffer.
        if self
            .control.game_client
            .script_display_receiver()
            .fx_mut()
            .is_movie_capture_enabled()
        {
            if !self
                .control.game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_movie_frame()
            {
                let dir = game_client::display::display_fx::movie_capture_dir();
                self.render.ww3d.lock().set_movie_capture_output(dir.clone(), "Movie".to_string());
                self.render.ww3d.lock().set_movie_capture_enabled(true);
            }
        } else {
            self.render.ww3d.lock().set_movie_capture_enabled(false);
        }
    }
}
