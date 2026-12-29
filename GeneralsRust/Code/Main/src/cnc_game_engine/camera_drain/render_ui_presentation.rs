use super::*;

impl CnCGameEngine {
    /// Render-path UI finalize (minimap/radar/victory/last_ui).
    ///
    /// After overlays + `process_ui_events`, stamps minimap texture/coords/viewport,
    /// radar pings/messages from presentation world bounds, match-over/victory
    /// summary, and retains `last_ui_state`.
    pub(in crate::cnc_game_engine) fn host_finalize_render_ui_state(
        &mut self,
        mut ui_state: crate::ui::GameUIState,
    ) {
        // Render UI finalize.
        ui_state.minimap_texture_id = self.render.render_pipeline.get_minimap_texture_id();
        ui_state.minimap_coordinates = self.render.render_pipeline.get_minimap_coordinates().cloned();
        self.update_minimap_viewport(&mut ui_state);
        // Prefer presentation world_env for radar/minimap when a frame is installed.
        let world_bounds = self.presentation_world_bounds();
        self.game_hud_mut().update_radar_pings(
            &ui_state.radar_pings,
            world_bounds.0,
            world_bounds.1,
        );
        // Frozen radar events are delivered by apply_presentation_to_huds.
        // The UI state's message/event lists describe those same events;
        // forwarding them here would enqueue each notification again.

        ui_state.match_over = self.outcome.match_over;
        if let Some(summary) = &self.outcome.victory_summary {
            ui_state.victory_summary = Some(summary.clone());
            ui_state.player_outcome = summary
                .player_results
                .iter()
                .find(|result| result.player_id == self.current_player_id)
                .map(|result| result.outcome);
        } else {
            ui_state.victory_summary = None;
            ui_state.player_outcome = None;
        }
        // Retain presentation-overlaid identity for consumers (was dropped each frame).
        self.control.last_ui_state = Some(ui_state);
    }

    pub(in crate::cnc_game_engine) fn host_apply_render_ui_presentation_overlays(
        &mut self,
        ui_state: &mut crate::ui::GameUIState,
    ) {
        // Presentation-or-boot script message residual via helper.
        let new_script_messages: Vec<String> = self.take_presentation_or_boot_new_script_messages();
        for msg in &new_script_messages {
            self.game_hud_mut().push_script_message(msg);
        }
        // Prefer pipeline/last presentation sim clock.
        // Via presentation_or_boot_total_play_time helper.
        ui_state.current_game_time = self.presentation_or_boot_total_play_time();
        ui_state.fps = self.clock.fps;
        ui_state.frame_time_ms = if self.clock.fps > 0.0 {
            1000.0 / self.clock.fps
        } else {
            0.0
        };
        ui_state.performance_score = (ui_state.fps / 60.0).clamp(0.0, 1.5);
        if let Some(diag) = &self.overlays.diagnostics_overlay {
            ui_state.diagnostics = Some(diag.clone());
        } else {
            ui_state.diagnostics = Some(DiagnosticsOverlayStats::from_overall(
                ui_state.performance_score * 100.0,
            ));
        }
        ui_state.show_debug_overlay = self.overlays.show_debug_info;
        if let Ok(manager) = self.application.application_assets.lock() {
            let stats = manager.get_statistics();
            ui_state.assets_loaded = stats.archive_stats.total_files as u64;
            ui_state.asset_memory_mb = 0.0;
            ui_state.asset_cache_usage = 0.0;
        }
    }

    pub(in crate::cnc_game_engine) fn host_build_render_ui_state_from_presentation(
        &mut self,
    ) -> crate::ui::GameUIState {
        // Render UI presentation consumer.
        // Prefer pipeline freeze, then last_presentation_frame.
        // Boot residual: update_ui_state only when no frame is installed yet.
        // ControlBar selection panel health is presentation-owned.
        // GameUIState is built from PresentationFrame only (no live object walks).
        if let Some(pres) = self
            .render.render_pipeline
            .presentation_frame_handle()
            .or_else(|| self.last_presentation_frame.clone())
        {
            let mut ui = crate::ui::GameUIState::default();
            pres.apply_to_ui_state(&mut ui);
            self.apply_presentation_to_huds(&pres, ui.selected_unit_infos.clone());
            // Presentation audio already dispatched; SFX dual-path retired.
            self.sync_eva_messages_from_presentation(&pres);
            #[cfg(feature = "game_client")]
            self.host_apply_presentation_control_bar(&pres, &ui.selected_unit_infos);
            // Keep last_presentation aligned with pipeline freeze when it was the source.
            self.last_presentation_frame = Some(pres.into());
            ui
        } else {
            // Boot/loading residual only.
            self.host_update_ui_state(self.current_player_id)
        }
    }

    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_apply_presentation_control_bar(
        &mut self,
        frame: &crate::presentation_frame::PresentationFrame,
        selection: &[crate::ui::UnitDisplayInfo],
    ) {
        // Neither the shell map nor a pending deployment has an interactive
        // HUD. Binding the faction during loading would leave its shortcut
        // windows behind when a peer times out before the first playable frame.
        if self.control.game_client.host_presents_startup()
            && (frame.match_info.game_mode == GameMode::Shell
                || self.transition.current_state == crate::cnc_game_engine::GameState::Loading)
        {
            return;
        }
        self.update_owned_control_bar_animations();
        // InGameUI.cpp:1821 updates the ControlBar once, with selection,
        // observer roster, and video state all delivered to the same bar.
        if let Err(error) = self.apply_receiving_control_bar_frame(frame, selection) {
            log::warn!("Receiving ControlBar update failed: {error}");
        }
    }

    /// Pure simulation-side presentation snapshot build.
    ///
    /// Does not touch `game_client`, `render_pipeline`, `application_assets`,
    /// or `ww3d` so it can execute independently on the future simulation thread.
    pub(in crate::cnc_game_engine) fn host_build_sim_presentation(
        &mut self,
        with_victory: bool,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        // Validate the interpreter before advancing presentation animations.
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        self.game_logic.advance_world_animations_for_presentation();
        let timed = self.host.update_timings.is_some();
        let runtime_heightmap = self.presentation_runtime_heightmap_for_frame();
        let local_id = self.current_player_id;
        let started = timed.then(Instant::now);
        let mut frame = crate::presentation_frame::PresentationFrame::try_publish_into(
            &mut self.game_logic,
            local_id,
            runtime_heightmap,
            with_victory,
            self.render.render_pipeline.vacant_snapshot_storage(),
            self.last_presentation_frame.as_deref(),
        )?;
        frame.apply_display_preferences(
            self.displayed_health_bar_mode(),
            self.modern_setting("ModernContrast", 0) != 0,
            self.modern_setting("ModernMotion", 0) != 0,
        );
        if let Some((timings, started)) = self.host.update_timings.as_mut().zip(started) {
            timings.snapshot_build = started.elapsed();
        }
        #[cfg(feature = "game_client")]
        {
            self.effects.collapse_dust.observe(&frame, &self.game_logic);
            self.effects.crash_breakup.observe(&frame, &self.game_logic);
            self.effects.gunfire.observe(&frame, &self.game_logic);
            // Initial observation or a rewind can reset the environment.
            let surfaces = &mut self.effects.world_environment.surfaces;
            surfaces.capture(&frame, &self.game_logic);
            crate::cnc_game_engine::slide_spray::capture(
                &frame,
                &self.game_logic,
                &mut surfaces.spray,
            );
        }
        Ok(frame)
    }

    /// Attach client-owned dynamic lights, scene lines, and drained projectile
    /// streams onto a frozen presentation frame before rendering.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_attach_client_bridge_state(
        &mut self,
        frame: &mut crate::presentation_frame::PresentationFrame,
        include_dynamic_lights: bool,
        drain_projectile_streams: bool,
    ) {
        if include_dynamic_lights {
            frame.dynamic_lights = self.control.game_client.dynamic_lights().to_vec();
        }
        frame.effects.scene_lines.extend(
            self.control.game_client
                .render_bridge()
                .snapshot_visible_scene_lines()
                .into_iter()
                .map(crate::presentation_frame::PresentationSceneLine::from),
        );
        if drain_projectile_streams {
            let bridge_streams = self
                .control.game_client
                .render_bridge_mut()
                .drain_projectile_stream_submissions();
            for submission in bridge_streams {
                frame.effects.projectile_streams.extend(
                    crate::presentation_frame::PresentationProjectileStream::from_bridge_submission(
                        submission,
                    ),
                );
            }
        }
    }

    /// Consumer-side attachment of `game_client`, `render_pipeline.native_terrain`,
    /// and `application_assets` presentation artifacts onto a completed sim snapshot.
    pub(in crate::cnc_game_engine) fn host_attach_client_presentation_state(
        &mut self,
        frame: &mut crate::presentation_frame::PresentationFrame,
    ) {
        #[cfg(feature = "game_client")]
        {
            frame.dynamic_lights = self.control.game_client.dynamic_lights().to_vec();
            if let Some(map) = self.render.render_pipeline.native_terrain() {
                self.effects.world_environment.observe(frame, &self.game_logic, |p| {
                    self.game_logic
                        .battle.environment.ground_surface
                        .as_ref()
                        .and_then(|surface| surface.at(p.x, p.y))
                        .unwrap_or_else(|| {
                            crate::presentation_frame::material_of(
                                map.impact_surface_at(p.x, p.y),
                            )
                        })
                });
            }
            frame.effects.scene_lines.extend(
                self.control.game_client
                    .owned_tracer_geometry(frame.frame.0)
                    .into_iter()
                    .filter_map(crate::presentation_frame::PresentationSceneLine::from_cpp_desc),
            );
            self.host_attach_client_bridge_state(frame, false, true);
            // The asset cache is a native service shared with loader workers;
            // only immutable authored texture dimensions cross this boundary.
            let texture_store = self.application.application_assets.as_ref();
            let texture_aspect = |name: &str| -> Result<f32, String> {
                let mut manager = texture_store
                    .lock()
                    .map_err(|_| "laser texture service poisoned".to_string())?;
                if manager.get_raw_texture(name).is_none() {
                    manager.prime_texture_raw_blocking(name);
                }
                let texture = manager
                    .get_raw_texture(name)
                    .filter(|texture| texture.width > 0 && texture.height > 0)
                    .ok_or_else(|| format!("authored laser texture not resident: {name}"))?;
                Ok(texture.width as f32 / texture.height as f32)
            };
            let logic = &self.game_logic;
            match crate::presentation_frame::freeze_owned_laser_scene_lines(
                &mut self.control.game_client,
                &texture_aspect,
                &mut |x, y| logic.terrain_height_at(glam::Vec3::new(x, 0.0, y)),
            ) {
                Ok(lines) => frame.effects.scene_lines.extend(lines),
                Err(error) => log::warn!("receiving laser geometry unavailable: {error}"),
            }
        }
        #[cfg(not(feature = "game_client"))]
        let _ = frame;
    }

    pub(in crate::cnc_game_engine) fn host_build_presentation(
        &mut self,
        with_victory: bool,
    ) -> Result<crate::presentation_frame::PresentationFrame, String> {
        let mut frame = self.host_build_sim_presentation(with_victory)?;
        self.host_attach_client_presentation_state(&mut frame);
        Ok(frame)
    }

    pub(in crate::cnc_game_engine) fn host_seed_presentation_after_match_start(
        &mut self,
    ) -> Result<(), String> {
        self.game_logic.script_interpreter().ok_or(
            "Cannot freeze native camera fade: receiving interpreter is unavailable or lent",
        )?;
        // Match-start presentation seed.
        self.outcome.match_damage_applied = 0.0;
        self.outcome.match_kills = 0;
        self.game_logic.feedback.health_events.reset_cumulative();

        let runtime_heightmap = self.presentation_runtime_heightmap_for_frame();
        let mut pres =
            crate::presentation_frame::PresentationFrame::try_publish(
                &mut self.game_logic,
                self.current_player_id,
                runtime_heightmap,
                false,
            )?;
        #[cfg(feature = "game_client")]
        self.host_attach_client_bridge_state(&mut pres, false, false);
        // Seed the same instance HUD used by input and ordinary frame updates.
        let selection = pres.selected_unit_display_infos();
        self.apply_presentation_to_huds(&pres, selection.clone());
        #[cfg(feature = "game_client")]
        self.host_apply_presentation_control_bar(&pres, &selection);
        let mut ui = GameUIState::default();
        pres.apply_to_ui_state_with_selection(&mut ui, selection);
        self.control.last_ui_state = Some(ui);
        self.last_presentation_frame = Some(pres.into());
        // C++ does not evaluate victory on the load frame. A just-seeded
        // alpine/empty world would otherwise stamp match_over and jump to Defeat.
        if let Some(pres) = self
            .last_presentation_frame
            .as_mut()
            .map(std::sync::Arc::make_mut)
        {
            pres.match_info.match_over = false;
        }
        self.match_view.over = Some(false);
        self.match_view.boot_victory_condition = Some(None);
        self.outcome.match_over = false;
        #[cfg(feature = "game_client")]
        {
            // A map/load seed can transition directly to InGame before the
            // next logic tick reaches `host_tick_game_client_presentation_shell`.
            // Establish the exact direct bindings now so the first W3D
            // candidate ledger has a current key/status/pose rather than
            // silently skipping its C++ clear-frame boundary for one render.
            let presentation_time_frozen =
                self.presentation_or_boot_time_frozen() || self.pause.game_paused;
            match self.host_sync_presentation_direct_drawables(presentation_time_frozen) {
                Ok(()) => {
                    if let Err(error) = self.host_prepare_presentation_materials() {
                        log::trace!("Initial Drawable material admission failed: {error}");
                    }
                }
                Err(error) => log::trace!("Initial Drawable association failed: {error}"),
            }
        }
        // Stamp host sim residuals after match-start seed.
        self.host_refresh_match_sim_from_logic();
        Ok(())
    }

    pub(super) fn presentation_kind_names(
        cache: &std::cell::RefCell<HashMap<u128, std::sync::Arc<Vec<String>>>>,
        kinds: &[crate::game_logic::KindOf],
    ) -> std::sync::Arc<Vec<String>> {
        let mut key = 0u128;
        for kind in kinds {
            let bit = *kind as u32;
            if bit < 128 {
                key |= 1u128 << bit;
            }
        }
        if let Ok(guard) = cache.try_borrow() {
            if let Some(hit) = guard.get(&key) {
                return std::sync::Arc::clone(hit);
            }
        }
        let names = std::sync::Arc::new(kinds.iter().map(|kind| kind.name().to_string()).collect());
        if let Ok(mut guard) = cache.try_borrow_mut() {
            guard.insert(key, std::sync::Arc::clone(&names));
        }
        names
    }

    #[cfg(feature = "game_client")]
    pub(super) fn presentation_draw_module_names_from_template(
        cache: &std::cell::RefCell<HashMap<String, std::sync::Arc<Vec<String>>>>,
        template: &str,
        receiving: Option<&crate::game_logic::thing::ReceivingDrawModels>,
        application_assets: Option<&std::sync::Mutex<crate::assets::manager::AssetManager>>,
    ) -> std::sync::Arc<Vec<String>> {
        if let Some(receiving) = receiving {
            // An admitted empty Draw list is also authoritative. Neither an
            // application cache hit nor a same-name peer may replace it.
            return receiving.module_class_names();
        }
        if let Ok(guard) = cache.try_borrow() {
            if let Some(hit) = guard.get(template) {
                return std::sync::Arc::clone(hit);
            }
        }
        let Some(manager) = application_assets else {
            return std::sync::Arc::new(Vec::new());
        };
        let Ok(manager) = manager.lock() else {
            return std::sync::Arc::new(Vec::new());
        };
        let Some(definition) = manager.get_object_definition(template) else {
            return std::sync::Arc::new(Vec::new());
        };
        let names = std::sync::Arc::new(
            definition
                .draw_modules
                .iter()
                .filter_map(|module| {
                    module
                        .declaration
                        .split_whitespace()
                        .next()
                        .map(str::to_string)
                })
                .collect::<Vec<_>>(),
        );
        drop(manager);
        if let Ok(mut guard) = cache.try_borrow_mut() {
            guard.insert(template.to_string(), std::sync::Arc::clone(&names));
        }
        names
    }

    /// Freeze-to-GameClient direct Drawable association boundary shared by the
    /// ordinary presentation shell tick and the initial match/load seed.
    ///
    /// This is deliberately narrower than `host_tick_game_client_presentation_shell`:
    /// it does not consume input, update UI/effects, or advance client visual
    /// time. It only establishes the C++ Object-backed Drawable association,
    /// status, and pose from one immutable presentation frame, so the first
    /// InGame W3D candidate can validate and write its clear-frame state.
    #[cfg(feature = "game_client")]
    pub(in crate::cnc_game_engine) fn host_sync_presentation_direct_drawables(
        &mut self,
        presentation_time_frozen: bool,
    ) -> Result<(), String> {
        let Some(pres) = self.last_presentation_frame.as_ref() else {
            return Ok(());
        };
        let logic_frame = pres.frame.0;
        let host_epoch = self.render.host_direct_visual_world_epoch;
        let draw_module_cache = &self.render.draw_module_name_cache;
        let mut audio_locality = game_engine::common::fast_hash::FxHashMap::default();
        let meta_locality = self
            .simulation.last_tick_meta
            .as_deref()
            .filter(|meta| meta.epoch == host_epoch)
            .map(|meta| &meta.audio_locality_by_player);
        // Validate every authored association before mutating GameClient.
        for direct in &pres.poses.direct_host_drawables {
            if direct.resident
                && direct.authored_client_template_required
                && direct.receiving_client_template.is_none()
            {
                return Err(format!(
                    "Authored visual template '{}' has no admitted receiving module data",
                    direct.visual_template_name
                ));
            }
            let player = direct.object.owner_player_id.map(|owner| owner as i32).unwrap_or(-1);
            audio_locality.entry(player).or_insert_with(|| {
                meta_locality
                    .and_then(|map| map.get(&player).copied())
                    .unwrap_or_else(|| self.game_logic.receiving_audio_locality_for_player(player))
            });
        }
        let draw_policy =
            super::native_view_effects::receiving_native_drawable_policy_for(&self.game_logic);
        let cache = &mut self.render.settled_drawables;
        let can_retain = self.game_logic.definitions.object_content.receiving_module_content.is_some()
            && cache.viewer == pres.local.player_id
            && cache.time == draw_policy.time_of_day
            && cache.sciences == pres.local.receiving_science_player
            && cache.audio == audio_locality;
        let mut retained = Vec::new();
        let mut dirty = Vec::new();
        for (index, direct) in pres.poses.direct_host_drawables.iter().enumerate() {
            if can_retain
                && direct.resident
                && let Some(Some((key, old))) = cache.rows.get(index)
                && old.shares_payload_with(&direct.object)
                && self
                    .control.game_client
                    .presentation_direct_drawable_state(host_epoch, direct.object.id.0)
                    .is_some_and(|state| state.binding_key == *key)
            {
                retained.push(*key);
            } else {
                dirty.push(direct);
            }
        }
        // Failed admissions must force a full refresh next time.
        cache.rows.clear();
        let sync_entries = dirty.iter().copied().map(|direct| {
                let o = &direct.object;
                // A partly visible footprint or a retained building mesh
                // does not reveal progress at a hidden construction site.
                // Only filter the HUD facts, never the model condition bits.
                let show_progress = o.construction.under_construction
                    && (pres.is_owned_by_local(o)
                        || (!pres.box_pick_hides_non_local(o)
                            && pres.fow_grid().state_at_world_xy(o.position.x, o.position.z)
                                == crate::fow_rendering::PresentationFowGrid::CELL_VISIBLE));
                let audio_player = o.owner_player_id.map(|owner| owner as i32).unwrap_or(-1);
                let locality = audio_locality[&audio_player];
                game_client::core::game_client::PresentationDrawableSync {
                    receiving_science_player: pres.local.receiving_science_player.clone(),
                    object_id: o.id.0,
                    ambient_audio_locality: Some(locality),
                    host_epoch,
                    // The direct-host roster was frozen from actual host
                    // ownership. It deliberately remains resident through
                    // gameplay death/slow death/rubble until that host entry
                    // is removed, matching C++ Drawable lifetime.
                    resident: direct.resident,
                    visual_template_name: direct.visual_template_name.clone(),
                    template_name: o.template_name.clone(),
                    position: [o.position.x, o.position.y, o.position.z],
                    orientation: o.orientation,
                    float_yaw: o.motion.buoyancy.yaw,
                    float_pitch: o.motion.buoyancy.pitch,
                    destroyed: o.destroyed,
                    model_condition_bits: o.visual.model_condition_bits,
                    body_damage_state: o.damage.body_damage_state,
                    // Overlay residual (vet/construct) on Wave 965 kind/stealth/color/health.
                    kind_names: Self::presentation_kind_names(&self.render.kind_name_cache, &o.kind_of),
                    team_color: o.visual.team_color,
                    effectively_stealthed: o.stealth.effectively_stealthed,
                    // C++ StealthUpdate resolves the look for this viewer:
                    // undetected enemy stealth is invisible, while allied
                    // stealth remains a translucent visible look. Dead
                    // drawables are source-visible even if old status bits
                    // still say stealthed.
                    scene_hidden_by_stealth: pres.local_viewer_hides_stealthed(o),
                    health_current: o.health_current,
                    health_max: o.health_max,
                    selected: o.selected,
                    veterancy_level: match o.experience.veterancy {
                        crate::presentation_frame::PresentationVeterancy::Rookie => 0,
                        crate::presentation_frame::PresentationVeterancy::Veteran => 1,
                        crate::presentation_frame::PresentationVeterancy::Elite => 2,
                        crate::presentation_frame::PresentationVeterancy::Heroic => 3,
                    },
                    under_construction: show_progress,
                    construction_percent: if o.construction.under_construction && !show_progress {
                        0.0
                    } else {
                        o.construction.construction_percent.clamp(0.0, 1.0)
                    },
                    // Sold residual for construct-percent fail-closed.
                    sold: o.construction.sold,
                    // Icon-pip residual.
                    ammo_pip_total: o.weapon.ammo_pip_total.min(255) as u8,
                    ammo_pip_full: o.weapon.ammo_pip_full.min(255) as u8,
                    occupant_count: (o.occupants.occupant_count as u32).min(255) as u8,
                    max_garrison: (o.occupants.max_garrison as u32).min(255) as u8,
                    // C++ Drawable.cpp:3614-3629 drawDisabled checks only these five types
                    // (not under_construction or DISABLED_HELD).
                    disabled: o.disables.hacked
                        || o.disables.paralyzed
                        || o.disables.emp
                        || o.disables.subdued
                        || o.disables.underpowered,
                    // C++ ICON_CARBOMB only when WEAPONSET_CARBOMB && local owner.
                    is_carbomb: o.weapon.set.carbomb
                        && o.owner_player_id == Some(pres.local.player_id),
                    bomb_type: o.explosives.bomb_type,
                    bomb_timer_seconds: o.explosives.bomb_timer_seconds,
                    weapon_bonus_enthusiastic: o.weapon.bonuses.enthusiastic,
                    // Healing icon.
                    show_healing: o.indicators.show_healing,
                    healing_icon_type: o.indicators.healing_icon_type,
                    // Garrisoned unit ids for contained-flash.
                    garrisoned_ids: o.occupants.garrisoned_units.iter().map(|id| id.0).collect(),
                    // Emoticon residual for dual icon UI.
                    emoticon_name: o.indicators.emoticon_name.clone(),
                    emoticon_frames_left: o.indicators.emoticon_frames_left,
                    // Formation residual for dual formation letter.
                    formation_id: o.motion.formation_id,
                    // C++ Drawable captions are explicit beacon text; authored
                    // Object names are not captions.
                    caption: o.indicators.beacon_caption.clone().unwrap_or_default(),
                    module_admission: direct
                        .receiving_client_template
                        .as_deref()
                        .map(crate::game_logic::thing::ReceivingClientTemplate::client_admission)
                        .unwrap_or(game_client::core::game_client::PresentationModuleAdmission::Compatibility),
                    draw_logic_frame: logic_frame,
                    draw_indicator_color: direct.draw_indicator_color,
                    draw_physics: direct.draw_physics,
                    draw_velocity_magnitude_squared: direct.draw_velocity_magnitude_squared,
                    draw_module_names: Self::presentation_draw_module_names_from_template(
                        draw_module_cache,
                        if direct.visual_template_name.trim().is_empty() {
                            o.template_name.as_str()
                        } else {
                            direct.visual_template_name.as_str()
                        },
                        direct.receiving_visual_draw_models.as_deref(),
                        Some(self.application.application_assets.as_ref()),
                    ),
                    health_box_width: o.bounds.health_box_width,
                    health_box_z_offset: o.bounds.health_box_z_offset,
                }
            });
        let mut native_sources: game_engine::common::fast_hash::FxHashMap<_, _> = dirty.iter().copied()
            .filter(|direct| direct.resident)
            .map(|direct| (
                direct.object.id.0,
                crate::graphics::render_pipeline::NativeDrawSource::display_resident(direct),
            ))
            .collect();
        let sync_ms = self.render.render_pipeline.current_animation_sync_ms();
        let native_owner = &mut self.render.render_pipeline;
        native_owner.bind_native_prop_epoch(host_epoch);
        let graphics = &mut self.render.graphics_system;
        let (created, updated, pruned) = if let Some(content) =
            &mut self.game_logic.definitions.object_content.receiving_module_content
        {
            self.control.game_client
                .sync_presentation_delta(
                    sync_entries,
                    &retained,
                    sync_ms,
                    content.module_factory_mut(),
                    draw_policy,
                    |mutation| {
                        let source = native_sources.get(&mutation.object_id()).copied();
                        native_owner.receive_native_display_mutation(mutation, source, graphics);
                    },
                )
                .map_err(|error| error.to_string())?
        } else {
            self.control.game_client
                .sync_presentation_drawables_observed(sync_entries, sync_ms, |mutation| {
                    let source = native_sources.get(&mutation.object_id()).copied();
                    native_owner.receive_native_display_mutation(mutation, source, graphics);
                })
                .map_err(|error| error.to_string())?
        };
        if created + updated + pruned > 0 {
            log::trace!(
                "presentation drawable sync created={created} updated={updated} pruned={pruned}"
            );
        }
        // Creating precedes allocation of the real Client association. Only
        // now bind that exact lifetime to the already constructed Draw owner.
        // A changed key without Destroy/Creating is rejected, never relabeled.
        // Resolve each current binding once after sync. Both model admission
        // and shroud use it. The sync above already installed the position
        // and base transform for new and retained Drawables.
        let direct_bindings = pres
            .poses.direct_host_drawables
            .iter()
            .filter(|direct| direct.resident)
            .filter_map(|direct| {
                let object = &direct.object;
                let binding_key = self
                    .control.game_client
                    .presentation_direct_drawable_state(host_epoch, object.id.0)?
                    .binding_key;
                self.control.game_client.admit_drawable_icon_geometry(
                    binding_key,
                    direct.health_box_position,
                    direct.construction_center_height,
                );
                Some((
                    object.id.0,
                    binding_key,
                    object.vision.drawable_shroud.direct_game_client_status(),
                ))
            })
            .collect::<Vec<_>>();
        self.render.render_pipeline
            .admit_native_drawable_bindings(direct_bindings.iter().filter_map(
                |(object_id, binding_key, _)| {
                    Some((native_sources.remove(object_id)?.identity?, *binding_key))
                },
            ))
            .map_err(str::to_owned)?;
        cache.viewer = pres.local.player_id;
        cache.time = draw_policy.time_of_day;
        cache.sciences.clone_from(&pres.local.receiving_science_player);
        cache.audio = audio_locality;
        // Retain only quiescent gameplay rows. The shroud, client animation
        // and specialized draw passes still advance on every displayed tick.
        let objects = self.game_logic.host_objects();
        let mut keys = direct_bindings.iter().peekable();
        for direct in &pres.poses.direct_host_drawables {
            let o = &direct.object;
            let key = keys.next_if(|(id, _, _)| *id == o.id.0);
            cache.rows.push(key.and_then(|(_, key, _)| {
                (objects.is_resting(&o.id) && !o.selected && !o.destroyed)
                    .then(|| (*key, o.clone()))
            }));
        }
        // C++ `GameClient::update` does not recompute bound Drawable shroud
        // state while visual time is frozen. The view/scene phase still runs
        // later against this retained client state, where a real eligible
        // Clear candidate may refresh its clear frame.
        if !presentation_time_frozen {
            let shroud_entries = direct_bindings.iter().filter_map(
                |(_, binding_key, status)| {
                    let (raw_status, effectively_dead) = (*status)?;
                    Some(game_client::core::game_client::FrozenDirectShroudStatus {
                        binding_key: *binding_key,
                        raw_status,
                        effectively_dead,
                    })
                },
            );
            let _ = self
                .control.game_client
                .apply_frozen_direct_shroud_statuses(logic_frame, shroud_entries);
        }
        // Freeze specialized state after sync and shroud application. Sharing
        // this small completed bundle never mutates/copies the shared frame.
        if let Some(frame) = self.last_presentation_frame.as_ref() {
            self.render.render_pipeline.capture_specialized_draw_inputs(
                frame,
                &self.control.game_client,
                self.render.host_direct_visual_world_epoch,
            );
        }
        Ok(())
    }
}
