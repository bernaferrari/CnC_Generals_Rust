impl CnCGameEngine {
    /// Wave 542: mouse command classification is presentation-only when freeze installed.
    /// Wave 609: via `host_presentation_mouse_game_logic`.
    pub(super) fn presentation_mouse_game_logic(&self) -> Option<&crate::game_logic::GameLogic> {
        // Wave 609: thin wrapper — UI/presentation residual via host helper.
        // Wave 236: None when last_presentation_frame.is_some(); boot Some(&self.game_logic).
        if self.last_presentation_frame.is_some() {
            self.host_presentation_mouse_game_logic()
        } else {
            crate::game_logic::mouse_game_logic_for_process_mouse_input(false, &self.game_logic)
                .or(Some(&self.game_logic))
        }
    }

    /// Wave 542: mouse command classification is presentation-only when freeze installed.
    pub(super) fn host_presentation_mouse_game_logic(
        &self,
    ) -> Option<&crate::game_logic::GameLogic> {
        // Wave 609/841/906: always presentation-only mouse classification.
        // No live GameLogic dual-read for cursor/command classification.
        let _ = self;
        None
    }

    /// Last immutable presentation snapshot after the most recent logic step.
    pub fn last_presentation_frame(&self) -> Option<&crate::presentation_frame::PresentationFrame> {
        self.last_presentation_frame.as_deref()
    }

    /// Last presentation-overlaid UI state (selection health / minimap identity).
    pub fn last_ui_state(&self) -> Option<&GameUIState> {
        self.last_ui_state.as_ref()
    }

    /// Production HUD consumer: apply last presentation to GameHUD without re-reading live objects.
    pub fn apply_presentation_to_hud(&mut self) -> bool {
        let Some(pres) = self.last_presentation_frame.clone() else {
            return false;
        };
        let selection = pres.selected_unit_display_infos();
        self.apply_presentation_to_huds(&pres, selection.clone());
        self.sync_eva_messages_from_logic();
        #[cfg(feature = "game_client")]
        self.host_apply_presentation_control_bar(&pres, &selection);
        true
    }

    /// ControlBar selection panel health from last presentation (headless-safe).
    #[cfg(feature = "game_client")]
    pub fn control_bar_selection_health(&self) -> Option<(f32, f32)> {
        self.control_bar.selection_panel_health()
    }

    /// After map load / load-game / skirmish StartGame: seed PresentationFrame + HUD so
    /// the first InGame frame has units/minimap/selection identity without waiting for
    /// the next dual-tick. Does not advance logic frames.
    /// Wave 590: via `host_seed_presentation_after_match_start`.
    pub(super) fn seed_presentation_after_match_start(&mut self) -> Result<(), String> {
        self.host_seed_presentation_after_match_start()
    }

    /// Keep selection and terrain rays in the same view as the displayed scene.
    /// Commands and saves still read the unmodified simulation camera.
    pub(super) fn displayed_view_matrix(&self) -> glam::Mat4 {
        let camera = &self.game_logic.session_view.camera;
        let offset = camera.camera_position - self.render_limit.displayed_eye(camera.camera_position);
        if offset == glam::Vec3::ZERO {
            camera.view_matrix
        } else {
            camera.view_matrix * glam::Mat4::from_translation(offset)
        }
    }

    pub fn render(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.ww3d.lock().wait_for_window_submit();
        // One render sees one frozen frame: its per-frame derivations are
        // computed once for every consumer, never across renders.
        if let Some(frame) = self.render_pipeline.presentation_frame() {
            frame.arm_render_memo();
        }
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            frame.arm_render_memo();
        }
        let result = self.render_frozen_frame();
        if let Some(frame) = self.render_pipeline.presentation_frame() {
            frame.disarm_render_memo();
        }
        if let Some(frame) = self.last_presentation_frame.as_deref() {
            frame.disarm_render_memo();
        }
        result
    }

    fn render_frozen_frame(&mut self) -> Result<()> {
        self.present_wheel_zoom(Instant::now());
        self.render_pipeline.reset_surface_presented();
        let render_started = Instant::now();
        #[cfg(feature = "game_client")]
        {
            let size = self.window.inner_size();
            if size.width > 0 && size.height > 0 {
                let (logical_w, logical_h) =
                    logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
                if let Some(renderer) = self.game_client.ui_renderer_mut() {
                    renderer.set_screen_size(logical_w, logical_h);
                }
                self.game_client
                    .window_manager_owner()
                    .with_manager(|manager| {
                        manager.set_screen_size(logical_w as i32, logical_h as i32);
                    });
                self.apply_pending_display_mode();
            }
        }
        self.apply_live_draw_dynamic_lod();
        let render_call = self.render_call_count;
        self.render_call_count = self.render_call_count.wrapping_add(1);
        if render_call < 30 || render_call.is_multiple_of(300) {
            info!(
                "render() called #{}, state={:?}",
                render_call, self.current_state
            );
        }

        if !matches!(self.current_state, GameState::Loading | GameState::Menu) {
            // Production presentation consumer: when a post-logic snapshot exists,
            // GameUIState is built from PresentationFrame only (no live object walks).
            // Wave 591: render UI presentation consumer via host helper.
            let mut ui_state = self.host_build_render_ui_state_from_presentation();
            // Wave 592: radar/script/clock/diag overlays via host helper.
            self.host_apply_render_ui_presentation_overlays(&mut ui_state);
            self.process_ui_events().map_err(anyhow::Error::msg)?;
            // Wave 593: minimap/radar/victory UI residual via host helper.
            self.host_finalize_render_ui_state(ui_state);
        }

        // Execute the main game render pipeline using the WW3D frame.
        // Wave 250: prefer presentation freeze residual when a frame is installed.
        let time_frozen = self.presentation_or_boot_time_frozen();
        // Wave 251: prefer presentation visual speed residual when a frame is installed.
        let visual_speed = self.presentation_or_boot_visual_speed();
        let render_time_delta = if time_frozen {
            0.0
        } else {
            self.render_limit.draw_delta().map(|dt| dt.as_secs_f32())
                .or_else(|| self.last_frame_timing.map(|t| t.delta_seconds()))
                .unwrap_or(0.0) * visual_speed.max(0.0)
        };
        let startup_frame = self.shell_start_frame();
        let current_startup_logic_frame = self.current_startup_logic_frame();
        let deferred_startup_model_load_budget = Self::startup_deferred_model_load_budget(
            self.current_state,
            startup_frame,
            current_startup_logic_frame,
        );
        let allow_sync_model_loads = deferred_startup_model_load_budget == 0;
        let skip_world_scene = self.should_skip_world_scene_for_shell_menu();
        #[cfg(gpui_menu_native)]
        let capture_shell_backdrop = if self.current_state == GameState::Menu
            && !skip_world_scene
            && self.render_pipeline.debug_render_item_count() != 0
        {
            self.gpui_menu
                .as_mut()
                .and_then(|menu| menu.take_shell_backdrop_capture())
        } else {
            None
        };
        #[cfg(gpui_menu_native)]
        if let Some(path) = &capture_shell_backdrop {
            self.ww3d.lock().make_screenshot(path);
        }
        let (use_shadow_decals, occluded_luminance) = if skip_world_scene {
            (false, None)
        } else {
            let settings = self
                .game_logic
                .world_services
                .common()
                .system
                .runtime_global_data
                .read();
            (
                settings.writable.use_shadow_decals,
                (settings.enable_behind_building_markers
                    && self.game_logic.show_behind_building_markers())
                    .then_some(settings.occluded_luminance_scale),
            )
        };
        #[cfg(feature = "game_client")]
        {
            let waypoints = self.game_client.in_game_ui_subsystem()
                .filter(|_| !skip_world_scene)
                .map(|ui| {
                    let in_waypoint_mode = self.sticky_waypoint_mode
                        || self.keys_pressed.contains(&Key::Named(NamedKey::Alt));
                    // Main's receiving hover catalog stores a host ObjectId.
                    let hovered = ui.get_moused_over_drawable_id();
                    let hovered = (!in_waypoint_mode && hovered != 0)
                        .then(|| self.game_client.get_drawable_for_object(hovered))
                        .flatten()
                        .map(|_| ObjectId(hovered));
                    if self.look_at_modes.formation_drag.is_some()
                        && self.rmb_deselect_down_screen.is_none()
                    {
                        self.formation_drag_preview()
                    } else if self.modern_camera_enabled() && !in_waypoint_mode {
                        self.modern_order_paths(hovered)
                    } else {
                        crate::presentation_frame::waypoint_overlay::capture(
                            &self.game_logic,
                            in_waypoint_mode,
                            hovered,
                        )
                    }
                })
                .unwrap_or_default();
            self.render_pipeline.stage_native_waypoint_overlay(
                &mut self.graphics_system,
                waypoints,
            );
        }

        #[cfg(feature = "game_client")]
        {
            if !skip_world_scene && matches!(self.current_state, GameState::Menu) {
                let prev = self.menu_world_frames_rendered;
                self.menu_world_frames_rendered += 1;
                if prev < 3 {
                    info!(
                        "Menu world render frame {}/3 (skip=false for first time)",
                        self.menu_world_frames_rendered
                    );
                }
            }
        }

        #[cfg(feature = "game_client")]
        {
            // C++ has a single render path: W3DDisplay::draw() which does 3D scene + UI + mouse.
            // We use render_pipeline.execute() below as that unified path.
            // game_client.draw_display() was a second competing render path that acquired
            // its own surface frame and called present(), stomping the render_pipeline output.
        }

        let render_pipeline_started = Instant::now();
        if render_call < 30 || (render_call < 50 && matches!(self.current_state, GameState::Menu)) {
            info!(
                "render() #{}, calling render_pipeline.execute skip_world={} state={:?}",
                render_call, skip_world_scene, self.current_state
            );
        }
        // The display owner already committed camera/view/projection before
        // native CPU Draw. GPU collection consumes those exact matrices.
        // Full presentation snapshot for render collect (transforms/model/selection/health).
        // Boot/Menu residual: if no frame yet, freeze one from host logic so execute
        // never dual-reads live GameLogic (immutable presentation boundary).
        // Wave 590: boot/render presentation seed via helper.
        self.host_ensure_presentation_frame_for_render()
            .map_err(anyhow::Error::msg)?;
        #[cfg(feature = "game_client")]
        let frozen_direct_shroud_states = self
            .last_presentation_frame
            .as_ref()
            .map(|pres| {
                pres.direct_host_drawables
                    .iter()
                    .filter(|direct| direct.resident)
                    .filter_map(|direct| {
                        // Direct visual residency is host-object lifetime,
                        // not gameplay `destroyed`/HP.  The GameClient query
                        // returns a complete runtime association key, so this
                        // immutable sidecar cannot cull a replacement that
                        // reused the same raw ObjectID.
                        direct.object.drawable_shroud.direct_game_client_status()?;
                        let state = self.game_client.presentation_direct_drawable_state(
                            self.host_direct_visual_world_epoch,
                            direct.object.id.0,
                        )?;
                        Some(
                            crate::graphics::render_pipeline::FrozenDirectDrawableShroudState {
                                host_epoch: state.binding_key.host_epoch,
                                object_id: direct.object.id,
                                drawable_id: state.binding_key.drawable_id.0,
                                binding_generation: state.binding_key.binding_generation,
                                scene_effectively_hidden: state.scene_effectively_hidden,
                                fully_obscured: state.fully_obscured,
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.render_pipeline
            .set_presentation_frame(self.last_presentation_frame.clone());
        // Use the presentation deadline between fixed ticks. Legacy hosts
        // retain the explicit -interpolate accumulator path.
        let phase = self.render_limit.alpha();
        self.render_pipeline.set_render_interpolation_enabled(
            phase.is_some() || self.render_interpolation,
        );
        // The animated shell also owns fixed ticks. Only use its scheduled
        // phase, never a stale match accumulator during a menu transition.
        let live_shell = phase.is_some()
            && self.current_state == GameState::Menu
            && self.last_presentation_frame.as_ref().is_some_and(|frame| frame.game_mode == GameMode::Shell);
        let interpolation_alpha = if (phase.is_some() || self.render_interpolation)
            && (matches!(self.current_state, GameState::InGame) || live_shell)
            && !self.game_logic.is_paused()
            && !self.presentation_or_boot_time_frozen()
            && self.fixed_logic_step.is_none()
            && self
                .golden_capture
                .as_ref()
                .is_none_or(|golden| !golden.logic_frozen())
        {
            Some(phase.unwrap_or_else(|| self.game_logic.logic_interpolation_alpha()))
        } else {
            None
        };
        self.render_pipeline
            .set_interpolation_alpha(interpolation_alpha);
        self.render_pipeline.prepare_interpolation();
        let continuous = self.camera_tracking_selection
            || self.presentation_or_boot_camera_follow_active()
            || self.look_at_modes.look_at_host_is_scrolling();
        let camera = &self.game_logic.session_view.camera;
        let camera_position = self.render_limit.present_camera(
            camera.camera_position, interpolation_alpha, continuous,
        );
        let view_matrix = self.displayed_view_matrix();
        let projection_matrix = camera.projection_matrix;
        #[cfg(feature = "game_client")]
        {
            let ui = self.game_client.in_game_ui_subsystem();
            let camera = crate::graphics::radar_view::RadarCamera::capture(
                &self.game_logic.session_view,
                self.game_logic.radar().terrain_average_z(),
            );
            self.render_pipeline.set_native_radar_frame(
                crate::graphics::ui_radar::NativeRadarFrame::capture(
                    camera,
                    self.game_logic.radar(),
                    ui,
                ),
            );
        }
        #[cfg(feature = "game_client")]
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            self.render_pipeline.ensure_specialized_draw_inputs(
                frame,
                &self.game_client,
                self.host_direct_visual_world_epoch,
            );
            self.render_pipeline.capture_material_draw_inputs(
                frame,
                &self.game_client,
                self.host_direct_visual_world_epoch,
            );
        }
        #[cfg(feature = "game_client")]
        self.render_pipeline
            .set_presentation_direct_shroud_states(frozen_direct_shroud_states);
        if let Some(pres) = self.last_presentation_frame.as_ref() {
            self.render_pipeline
                .set_skybox_enabled(pres.world_env.skybox_enabled);
            if let Some(textures) = pres.world_env.skybox_textures.clone() {
                self.render_pipeline.set_skybox_hint(textures);
            }
        }

        // RTS3DScene::Flush draws projected shadows on every rendered world,
        // including the shell map, before the gameplay selection overlay.
        #[cfg(feature = "game_client")]
        let projected_shadow_ids = {
            let assets = &self.application_assets;
            self.render_pipeline.admit_native_projected_shadows(
                &self.game_logic,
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
        let projected_shadow_ids = std::collections::HashSet::new();

        // Screen-space health bars and drag marquee use the frozen presentation.
        if !skip_world_scene && matches!(self.current_state, GameState::InGame | GameState::Paused)
        {
            let (display_w, display_h) = super::types::logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
            let drag_rect = if self.host_is_selecting() {
                self.selection_start_screen.map(|start| {
                    crate::graphics::selection_renderer::DragSelectRect {
                        start: glam::Vec2::new(start.0.trunc(), start.1.trunc()),
                        end: glam::Vec2::new(
                            self.mouse_position.0.trunc(),
                            self.mouse_position.1.trunc(),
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
                    self.draw_rmb_scroll_anchor && !self.modern_camera_enabled(),
                    self.is_rmb_scrolling,
                    self.rmb_scroll_anchor,
                    (display_w as f32, display_h as f32),
                );
            let ground_markers = self.collect_ground_marker_circles();
            #[cfg(feature = "game_client")]
            let hovered_drawable = self
                .game_client
                .in_game_ui_subsystem()
                .map(|ui| ui.get_moused_over_drawable_id())
                .filter(|id| *id != 0);
            #[cfg(not(feature = "game_client"))]
            let hovered_drawable = None;
            crate::graphics::selection_renderer::enqueue_selection_render(
                &mut self.render_pipeline,
                &view_matrix,
                &projection_matrix,
                drag_rect,
                rmb_scroll_anchor,
                self.last_presentation_frame.as_deref(),
                &projected_shadow_ids,
                ground_markers,
                self.show_move_lines,
                self.show_attack_lines,
                (display_w as f32, display_h as f32),
                self.game_logic.session_view.camera.camera_zoom,
                hovered_drawable,
            );
            let outline_units = self.modern_camera_enabled();
            crate::graphics::occlusion_bridge::stage_occluded_player_color_pass(
                &mut self.render_pipeline,
                self.last_presentation_frame.as_deref(),
                camera_position,
                occluded_luminance,
                outline_units,
                hovered_drawable,
            );
        }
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
        {
            self.game_logic.session_view.camera.native_filter_scroll =
                self.native_filter_render_scroll();
        }
        #[cfg(feature = "game_client")]
        let native_radius_items = {
            let live_terrain_decals = self
                .last_presentation_frame
                .as_ref()
                .map(|frame| {
                    crate::presentation_frame::live_terrain_decal_specs(
                        &frame.objects,
                        frame.local_team,
                    )
                })
                .unwrap_or_default();
            let render_pipeline = &self.render_pipeline;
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
            self.game_client.collect_native_radius_render_items(native_specs)
        };
        #[cfg(feature = "game_client")]
        let reduced_surface_motion = self.modern_setting("ModernMotion", 0) != 0;
        #[cfg(feature = "game_client")]
        let projection_matrix = {
            use ww3d_renderer_3d::rendering::post_process::SceneEffects;
            #[cfg(gpui_menu_native)]
            let (detail, effects) = self.gpui_menu.as_ref().filter(|host| host.in_process_mode)
                .map_or((0, SceneEffects::default()), |host| {
                    let detail = host.play_value("SurfaceDetail");
                    (detail, SceneEffects::from_options(
                        detail, host.play_value("SceneAA"),
                        host.play_value("SceneOcclusion"), host.play_value("SceneBloom"),
                    ))
                });
            #[cfg(not(gpui_menu_native))]
            let (detail, effects) = (0, SceneEffects::default());
            let view_projection = projection_matrix * view_matrix;
            let scene = self.last_presentation_frame.as_ref();
            let surfaces = scene.filter(|_| detail != 0);
            let view = game_client::terrain::terrain_visual::SurfaceView::new(view_projection);
            let motion = surfaces.filter(|_| !reduced_surface_motion);
            let wakes = view.select(motion.into_iter().flat_map(|frame| frame.surface_sources())
                .map(|(id, [x, y, z, radius])| {
                    let p = self.render_pipeline.interpolate_object_point(id, glam::Vec3::new(x, y, z));
                    [p.x, p.y, p.z, radius]
                }));
            if let Some(terrain) = self.render_pipeline.native_terrain_mut() {
                terrain.set_surface_detail(detail != 0, reduced_surface_motion);
                terrain.set_ultra_surfaces(detail == 2);
                terrain.admit_coastal_rocks(surfaces.into_iter().flat_map(|f| f.visible_coastal_rocks(view_projection)));
                if let Some(frame) = motion {
                    // Seed initial and restored views before the next completed tick.
                    frame.observe_surface_motion(terrain);
                    terrain.present_surface_wakes(view, wakes, interpolation_alpha);
                    terrain.set_surface_cover(
                        view, frame.wing_wakes(),
                        frame.visible_shelters().filter_map(|id| self.game_logic.air_obstacle(id)),
                    );
                    if terrain.needs_wind_shelter()
                        && let Ok(world) = self.game_logic.world_services.terrain().read()
                    {
                        terrain.set_wind_shelter(world.geometry().bridges.iter().filter_map(|bridge| {
                            let b = bridge.get_bridge_info();
                            (b.cur_damage_state != generals_sim::object::BodyDamageType::Rubble)
                                .then_some([b.from_left, b.from_right, b.to_right, b.to_left])
                        }));
                    } else {
                        terrain.set_wind_shelter([]);
                    }
                } else {
                    terrain.clear_surface_motion();
                    if let Some(frame) = surfaces {
                        terrain.set_foundations(frame.world_env.terrain_motion.frame,
                            frame.visible_shelters().filter_map(|id| self.game_logic.air_obstacle(id)));
                    }
                }
                self.render_pipeline.scene_projection(effects, projection_matrix, view_matrix)
            } else {
                self.render_pipeline.scene_projection(SceneEffects::default(), projection_matrix, view_matrix)
            }
        };
        #[cfg(feature = "game_client")]
        let mut prepared_particles = self.render_pipeline.capture_native_particles(
            self.game_client.particle_systems_mut(),
            view_matrix,
            projection_matrix,
            camera_position,
            render_time_delta,
        );
        #[cfg(feature = "game_client")]
        if prepared_particles.is_none()
            && self.render_pipeline.native_terrain().is_some_and(|map| map.has_rotor_wash())
        {
            let min_height = self.last_presentation_frame.as_ref()
                .and_then(|scene| scene.world_env.runtime_heightmap.as_ref())
                .map_or(0., |map| map.min_height);
            prepared_particles = crate::graphics::render_pipeline::NativeParticleFrame::for_downwash(
                view_matrix, projection_matrix, camera_position, render_time_delta, min_height,
            );
        }
        #[cfg(feature = "game_client")]
        if let Some(frame) = prepared_particles.as_mut() {
            // The renderer already uses enhanced sprites when there is no
            // GPUI preferences host. Terrain intersection follows that same
            // choice, including WND matches and reflected particles.
            #[cfg(gpui_menu_native)]
            let style = self.gpui_menu.as_ref().filter(|host| host.in_process_mode)
                .map_or(2, |host| host.play_value("ParticleEffects"));
            #[cfg(not(gpui_menu_native))]
            let style = 2;
            frame.apply_sprite_preferences(style == 0, style == 1 || reduced_surface_motion);
            if style != 0 && let Ok(terrain) = self.game_logic.world_services.terrain().read() {
                let grid = &self.game_logic.pathfinding_system.grid;
                let contact = |pos| grid.particle_contact(&terrain, pos);
                if let Some(map) = self.render_pipeline.native_terrain() {
                    let surface = |pos: glam::Vec3| self.world_environment
                        .impact_surface(glam::Vec2::new(pos.x, pos.y), map.impact_surface_at(pos.x, pos.y));
                    frame.apply_impact_surfaces(|pos| {
                        let hit = contact(pos);
                        let material = hit.material(|| surface(pos));
                        (material, hit.plane.exposed_water())
                    });
                    if style == 2 && !reduced_surface_motion
                        && let Some(scene) = self.last_presentation_frame.as_ref()
                    {
                        let wind = scene.world_env.terrain_motion.wind();
                        let wall = |x, y| grid.is_point_on_wall(glam::Vec3::new(x, 0., y));
                        // Resolve every visible shelter hull once per frame;
                        // the per-particle probe then tests swept hulls
                        // directly instead of walking the partition manager.
                        let shelter_hulls = self.game_logic
                            .collect_visible_shelter_hulls(scene.visible_shelters());
                        let clear = |from: glam::Vec3, to: glam::Vec3| {
                            use glam::Vec3Swizzles;
                            grid.particle_drift_clear(&terrain, from, to)
                                && shelter_hulls.airflow_clear(from.xzy(), to.xzy())
                        };
                        let air = map.surface_airflow(wind).with_wings(scene.wing_wakes());
                        let thermal = |pos: glam::Vec3| {
                            use glam::Vec3Swizzles;
                            self.world_environment.ground().thermal_in_column(pos.xzy(), || {
                                let hit = contact(pos);
                                hit.plane.exposed_water().is_none()
                                    .then_some((hit.receiver(), hit.plane.height))
                            }, |floor| clear(pos.with_z(floor), pos))
                        };
                        frame.apply_airflow(&air, clear, thermal, |pos| {
                            if wall(pos.x, pos.y) { return None; }
                            contact(pos).rotor_pickup(|| surface(pos))
                        });
                        if self.game_logic.motion_rules.enhanced() {
                            let ground = self.world_environment.ground();
                            let sample = |p: glam::Vec3| ground.sample_on(contact(p).receiver(), p.truncate());
                            frame.apply_ground_memory(
                                &sample,
                                self.game_logic.weather_state().rain_intensity(),
                                &self.collapse_dust.sources(scene.frame.0),
                                &super::slide_spray::slide_spray_sources(scene, &self.game_logic),
                            );
                            let lag = interpolation_alpha.map_or(0., |a| 1. - a);
                            frame.add_crash_breakup(&self.crash_breakup.sources(scene.frame.0, lag), &sample);
                        }
                    }
                }
                frame.soften_surface_contacts(
                    |pos| contact(pos).plane,
                    |from, to| grid.particle_deck_crossing(&terrain, from, to),
                );
            }
        }
        #[cfg(feature = "game_client")]
        let render_result = {
            let world_bounds = self.presentation_world_bounds();
            // This operation owns GameLogic for its entire render continuation.
            // The only Client callback evaluates shroud outcomes; it cannot
            // create/remove/rebind a Drawable or change this camera's slave name.
            // Capture current source/association facts, never a previous pose.
            let slave_source = self
                .game_logic
                .session_view
                .camera
                .camera_slave_mode
                .as_ref()
                .map(|mode| {
                    self.game_logic
                        .owned_named_script_object(&mode.thing_template_name, None)
                        .map(|id| {
                            self.game_logic
                                .current_native_slave_source(id, self.current_player_id)
                        })
                        .transpose()
                })
                .transpose()
                .map_err(anyhow::Error::msg)?
                .flatten();
            let slave_binding_key = slave_source.as_ref().and_then(|source| {
                self.game_client
                    .presentation_direct_drawable_state(
                        self.host_direct_visual_world_epoch,
                        source.identity.object_id(),
                    )
                    .map(|state| state.binding_key)
            });
            let filter_scroll = self.game_logic.session_view.camera.native_filter_scroll;
            let snow = self.game_client.snow_render_state();
            let receiving_power = self.receiving_power_observation();
            #[cfg(not(target_arch = "wasm32"))]
            let capture_preview = self.save_capture.prepare(
                self.host_direct_visual_world_epoch,
                self.current_state == GameState::InGame && !skip_world_scene,
                self.quit_menu_host_active,
            );
            #[cfg(not(target_arch = "wasm32"))]
            let viewport = self.render_pipeline.tactical_viewport();
            let text_scale = self.battlefield_text_scale();
            let caption_scale = match self.modern_setting("ModernCaptions", 0) {
                1 => Some(1.),
                2 => Some(1.35),
                _ => None,
            };
            let (render_pipeline, graphics_system, game_client) = (
                &mut self.render_pipeline,
                &mut self.graphics_system,
                &mut self.game_client,
            );
            let display_facts = game_client.script_display_receiver().fx().draw_facts();
            let command_hints = game_client.command_hint_snapshot();
            let client_frame = game_client.get_frame();
            let (
                render_bridge,
                mut scene_drawables,
                ui_renderer,
                window_owner,
                ime,
                receiving_ui,
                mouse,
                display_overlay,
            ) = game_client.split_render_bridge_drawables_and_ui_renderer();
            #[cfg(gpui_menu_native)]
            let menu_projected = capture_shell_backdrop.is_some()
                || self.gpui_menu.as_ref().is_some_and(|menu| menu.renders_in_process_overlay());
            let mut ui_draw = ui_renderer.map(|renderer| {
                renderer.set_construction_text_scale(text_scale);
                let draw = crate::graphics::ui_render_pass::NativeUiDraw::new(
                    renderer,
                    window_owner,
                    display_facts,
                    mouse,
                    ime,
                )
                .with_display_overlay(display_overlay, self.is_windowed, caption_scale)
                .with_command_hints(command_hints, client_frame)
                .with_receiving_power_observation(receiving_power)
                .with_receiving_ui(receiving_ui);
                #[cfg(gpui_menu_native)]
                let draw = match self.gpui_menu.as_mut() {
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
                        self.save_capture.record(frame, rect);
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
            let mut receiver = super::native_frame_receiver::NativeFrameReceiver {
                ground: self.world_environment.ground(),
                audio: super::native_audio_effects::NativeAudioService::receiving(
                    &mut self.subsystem_manager,
                ),
                world: &mut self.game_logic,
                drawables: scene_drawables,
                look_at_modes: &mut self.look_at_modes,
                world_bounds,
                slave_source,
                slave_binding_key,
                host_epoch: self.host_direct_visual_world_epoch,
                local_player_id: self.current_player_id,
                assets: self.application_assets.as_ref(),
                logic_frame: presentation_logic_frame,
                use_shadow_decals,
            };
            let result = render_pipeline.execute(
                graphics_system,
                render_bridge,
                &view_matrix,
                &projection_matrix,
                camera_position,
                render_time_delta,
                allow_sync_model_loads,
                deferred_startup_model_load_budget,
                skip_world_scene,
                &mut receiver,
                native_radius_items,
                prepared_particles,
                &snow,
                filter_scroll,
                presentation_logic_frame,
                Some(&mut ui_overlay),
            );
            result
        };
        #[cfg(feature = "game_client")]
        {
            render_result?;
        }
        #[cfg(not(feature = "game_client"))]
        self.render_pipeline.execute(
            &mut self.graphics_system,
            &view_matrix,
            &projection_matrix,
            camera_position,
            render_time_delta,
            allow_sync_model_loads,
            deferred_startup_model_load_budget,
            skip_world_scene,
            None,
            None,
            None,
        )?;
        self.game_logic
            .admit_host_ghost_draws(self.render_pipeline.take_committed_host_ghost_draws());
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
                self.current_state,
                self.render_pipeline.debug_render_item_count(),
                self.render_pipeline.debug_last_model_missing(),
                self.render_pipeline.debug_last_deferred_model_loads(),
                self.render_pipeline.debug_last_deferred_model_load_budget(),
                self.startup_last_reported_progress * 100.0
            );
        }
        if render_call < 30 || (render_call < 50 && matches!(self.current_state, GameState::Menu)) {
            info!(
                "render() #{} done, pipeline={:?} total={:?} state={:?}",
                render_call,
                render_pipeline_elapsed,
                render_started.elapsed(),
                self.current_state
            );
        }
        #[cfg(feature = "game_client")]
        self.game_client.decrement_cinematic_overlay_frame();
        #[cfg(feature = "game_client")]
        self.flush_display_capture();
        Ok(())
    }

    #[cfg(feature = "game_client")]
    fn apply_pending_display_mode(&mut self) {
        let Some(mode) = self.game_client.take_pending_display_mode() else {
            return;
        };
        // C++ TheDisplay width/height is the logical client size; winit maps it
        // to the physical backbuffer via scale_factor, so request LogicalSize.
        let logical = winit::dpi::LogicalSize::new(f64::from(mode.xres), f64::from(mode.yres));
        let _ = self.window.request_inner_size(logical);
        if let Err(err) = self.set_fullscreen(!mode.windowed) {
            warn!("W3DDisplay setDisplayMode fullscreen failed: {err:?}");
        }
        let scale = self.window.scale_factor().max(0.0001);
        self.resize(logical.to_physical(scale));
        // Sync the logical client size (C++ TheDisplay width/height) immediately
        // so the UI renderer and window manager track the new mode this frame.
        let size = self.window.inner_size();
        if size.width > 0 && size.height > 0 {
            let (logical_w, logical_h) =
                logical_window_extent_for_mode(&self.window, self.runtime_host_headless);
            if let Some(renderer) = self.game_client.ui_renderer_mut() {
                renderer.set_screen_size(logical_w, logical_h);
            }
            self.game_client
                .window_manager_owner()
                .with_manager(|manager| {
                    manager.set_screen_size(logical_w as i32, logical_h as i32);
                });
        }
    }

    #[cfg(feature = "game_client")]
    fn flush_display_capture(&mut self) {
        // C++ W3DDisplay::takeScreenShot writes user-data sshotNNN.bmp of the backbuffer.
        if let Some(path) = self
            .game_client
            .script_display_receiver()
            .fx_mut()
            .take_pending_screenshot()
        {
            if !self
                .game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_screenshot(&path)
            {
                self.ww3d.lock().make_screenshot(&path);
            }
        }
        // C++ WW3D::Toggle_Movie_Capture("Movie", 30) dumps the presented framebuffer.
        if self
            .game_client
            .script_display_receiver()
            .fx_mut()
            .is_movie_capture_enabled()
        {
            if !self
                .game_client
                .script_display_receiver()
                .fx_mut()
                .write_backbuffer_movie_frame()
            {
                let dir = game_client::display::display_fx::movie_capture_dir();
                self.ww3d.lock().set_movie_capture_output(dir.clone(), "Movie".to_string());
                self.ww3d.lock().set_movie_capture_enabled(true);
            }
        } else {
            self.ww3d.lock().set_movie_capture_enabled(false);
        }
    }
}
