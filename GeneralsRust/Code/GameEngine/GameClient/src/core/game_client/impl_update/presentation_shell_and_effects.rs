// Included by `game_client/impl_update.rs`: presentation shell begin/finish lifecycle, dual-world drawables, FX/lights/decals, and visual time.

impl GameClient {
    /// Shell/presentation client tick without dual-world OBJECT_REGISTRY drawable bind.
    ///
    /// Mirrors the safe subset of C++ `GameClient::update` ordering that Main does not
    /// already own as dual presenters. Includes frame tick, client input device poll,
    /// client audio subsystem drain, local drawable modules, FX/weather residual,
    /// post-draw UI, beacon notifications, and message pump.
    /// Main still owns OS WindowEvent→commands, GameLogic audio event requests, and
    /// sole RenderPipeline 3D draw (`draw_display` stays off). Shroud still comes from
    /// PresentationFrame at render time — not live OBJECT_REGISTRY.
    pub fn update_presentation_shell(
        &mut self,
        delta_time: f32,
        logic_frame: u32,
        game_mode: i32,
    ) -> GameClientResult<()> {
        // Compatibility entry for the classic Core driver. Native Main passes
        // both actual owners explicitly through the operation below.
        let frames = NativeParticleFrames {
            logic_frame,
            client_frame: self.frame,
        };
        self.update_presentation_shell_with_particle_policy(
            delta_time,
            frames,
            OBJECT_REGISTRY.is_empty(),
            &[],
            game_mode,
        )
    }

    pub fn update_presentation_shell_with_particle_frames(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        game_mode: i32,
    ) -> GameClientResult<()> {
        self.update_presentation_shell_with_particle_policy(
            delta_time,
            particle_frames,
            true,
            &[],
            game_mode,
        )
    }

    /// Native Main passes operation-scoped facts from its driving world.
    pub fn update_presentation_shell_with_material_frames(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        game_mode: i32,
    ) -> GameClientResult<()> {
        self.validate_material_observations(materials)?;
        self.update_presentation_shell_with_particle_policy(
            delta_time,
            particle_frames,
            true,
            materials,
            game_mode,
        )
    }

    fn update_presentation_shell_with_particle_policy(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        advance_particles: bool,
        materials: &[NativeMaterialObservation],
        game_mode: i32,
    ) -> GameClientResult<()> {
        let prepared = self.begin_presentation_shell(delta_time, particle_frames, game_mode)?;
        if !prepared.skip_draw {
            self.update_native_draw_particle_phase_with_materials(
                prepared.frozen,
                prepared.frames,
                advance_particles,
                materials,
            )?;
        }
        self.finish_presentation_shell(prepared)
    }

    pub fn begin_presentation_shell_with_material_frames(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        game_mode: i32,
    ) -> GameClientResult<PreparedPresentationShell> {
        self.validate_material_observations(materials)?;
        self.begin_presentation_shell(delta_time, particle_frames, game_mode)
    }

    pub fn begin_presentation_shell_with_owned_visual_time(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        observe: impl FnOnce() -> NativeVisualTime,
        game_mode: i32,
    ) -> GameClientResult<PreparedPresentationShell> {
        self.try_begin_presentation_shell_with_owned_visual_time(
            delta_time,
            particle_frames,
            materials,
            || Ok(observe()),
            game_mode,
        )
    }
    /// Same late source observation point, with explicit owner failure.
    pub fn try_begin_presentation_shell_with_owned_visual_time(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        observe: impl FnOnce() -> GameClientResult<NativeVisualTime>,
        game_mode: i32,
    ) -> GameClientResult<PreparedPresentationShell> {
        self.validate_material_observations(materials)?;
        self.begin_presentation_shell_observing(
            delta_time,
            particle_frames,
            Some(observe),
            game_mode,
            None,
        )
    }

    /// Native Main supplies the receiving world's TOD and per-object audio
    /// locality for the final ambient phase of each Drawable update.
    pub fn try_begin_presentation_shell_with_owned_visual_time_and_ambient(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        game_mode: i32,
        world: &mut dyn NativeClientWorld,
    ) -> GameClientResult<PreparedPresentationShell> {
        self.validate_material_observations(materials)?;
        self.begin_presentation_shell_observing(
            delta_time,
            particle_frames,
            None::<fn() -> GameClientResult<NativeVisualTime>>,
            game_mode,
            Some(world),
        )
    }

    fn begin_presentation_shell(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        game_mode: i32,
    ) -> GameClientResult<PreparedPresentationShell> {
        let observation = self.legacy_visual_time_observation();
        self.begin_presentation_shell_observing(
            delta_time,
            particle_frames,
            Some(move || Ok(observation)),
            game_mode,
            None,
        )
    }

    fn begin_presentation_shell_observing(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        observe: Option<impl FnOnce() -> GameClientResult<NativeVisualTime>>,
        game_mode: i32,
        mut world: Option<&mut dyn NativeClientWorld>,
    ) -> GameClientResult<PreparedPresentationShell> {
        if particle_frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "native particle Client frame does not match receiving owner".into(),
            ));
        }
        if !self.initialized {
            return Err(GameClientError::InvalidOperation(
                "GameClient not initialized".to_string(),
            ));
        }

        self.presentation_shell_generation = self
            .presentation_shell_generation
            .checked_add(1)
            .ok_or_else(|| {
                GameClientError::InvalidOperation("Client presentation operation exhausted".into())
            })?;
        let current_time = Instant::now();
        self.last_update_time = current_time;
        // GameLogic owns admission of the client frame (GameLogic.cpp:3593-3596).
        // Presenting or updating UI never advances simulation time.

        self.create_frame_tick_message()?;
        // Meta TOD changes are queued on this receiving client's UI owner.
        let pending_tod = self
            .subsystem_manager
            .in_game_ui
            .as_mut()
            .and_then(|ui| ui.pending_drawable_time_of_day.take());
        if let Some(ini_tod) = pending_tod {
            let client_tod = match ini_tod {
                game_engine::common::ini::TimeOfDay::Morning => TimeOfDay::Morning,
                game_engine::common::ini::TimeOfDay::Afternoon => TimeOfDay::Afternoon,
                game_engine::common::ini::TimeOfDay::Evening => TimeOfDay::Evening,
                game_engine::common::ini::TimeOfDay::Night => TimeOfDay::Night,
                game_engine::common::ini::TimeOfDay::Invalid => TimeOfDay::Afternoon,
            };
            let _ = self.set_time_of_day(client_tod);
        }

        // Weather/time model flags are drained from this receiving client's owner.
        let pending_model_conditions = self
            .subsystem_manager
            .in_game_ui
            .as_mut()
            .and_then(|ui| ui.pending_model_condition_weather.take());
        if let Some((is_night, is_snow)) = pending_model_conditions {
            use game_engine::common::bit_flags::{
                ModelConditionFlags, create_model_condition_flags,
            };
            let mut clear = create_model_condition_flags();
            let mut set = create_model_condition_flags();
            if let Some(is_night) = is_night {
                clear.set(ModelConditionFlags::NIGHT, true);
                set.set(ModelConditionFlags::NIGHT, is_night);
            }
            if let Some(is_snow) = is_snow {
                clear.set(ModelConditionFlags::SNOW, true);
                set.set(ModelConditionFlags::SNOW, is_snow);
            }
            for drawable in self.drawables.drawable_map.values_mut() {
                use crate::drawable::drawable::DrawableExt;
                if let Some(basic) =
                    drawable.downcast_mut::<crate::drawable::drawable::BasicDrawable>()
                {
                    basic.clear_and_set_model_condition_flags(&clear, &set);
                }
            }
        }

        self.drain_host_contained_flashes();

        // Native Main owns Menu admission and startup movie completion.
        // A hidden shell during a match must stay hidden: showing its map
        // here would enqueue GAME_SHELL and replace the receiving game.
        // Snow/Anim2D: C++ runs every GameClient::update. Live host ticks
        // them from cnc_game_engine residuals in every state (including when
        // this shell is skipped). Dual-world `update()` still ticks above.
        // Main owns selected-object tracking through its receiving SessionView.
        // Standalone update retains the Core drawable tracking adapter.
        self.update_pre_draw_ui()?;

        // C++ visual freeze + script visual-speed residual (same as full update),
        // without Main-owned input/audio or Display DRAW dual-ownership.
        // Device state is shared THE_MOUSE/THE_KEYBOARD (Main inject; no second OS poll).
        // C++ GameClient.cpp621-630 observes after pre-draw UI, including
        // synchronous camera/script changes made by those callbacks.
        let observation = match world.as_deref_mut() {
            Some(world) => world.visual_time()?,
            None => observe.expect("client visual observation owner is required")()?,
        };
        let (freeze_time, visual_speed) = self.admit_visual_time(observation)?;
        let visual_delta = if freeze_time || visual_speed <= 0. {
            0.
        } else {
            delta_time * visual_speed
        };

        // Main owns OS event intake and shared THE_MOUSE/THE_KEYBOARD (no shell
        // update_input dual-tick). Audio/SFX dispatched by Main before shell tick (no update_audio dual-drain).
        // Presentation gameplay SFX is dispatched by Main via
        // PresentationFrame::dispatch_audio_events_direct before this shell tick.

        // GameClient.cpp:632-700 admits orphan and Drawable Client Update
        // only on an unfrozen Client frame. Zero delta still ticks the timers.
        if !freeze_time {
            if let Some(world) = world {
                world.update_orphaned_ghosts()?;
                let time_of_day = world.ambient_time_of_day();
                let mut locality = |object_id| world.ambient_locality(object_id);
                let mut ambient = crate::drawable::drawable::NativeAmbientUpdate::new(
                    time_of_day,
                    &mut locality,
                );
                self.update_drawables_local_with_ambient(
                    visual_delta,
                    particle_frames,
                    &mut ambient,
                )?;
            } else {
                self.update_orphaned_w3d_ghosts_if_unfrozen(false);
                self.update_drawables_local(visual_delta, particle_frames)?;
            }
        }
        if self.should_skip_visual_updates_for_no_draw() {
            self.rendered_object_count = 0;
            // Wave 876: Main owns frame pacing — no shell dual-sleep.
            return Ok(PreparedPresentationShell {
                owner: std::sync::Arc::clone(&self.presentation_shell_owner),
                generation: self.presentation_shell_generation,
                frames: particle_frames,
                game_mode,
                frozen: freeze_time,
                skip_draw: true,
            });
        }

        self.update_native_effects(visual_delta)?;
        self.apply_core_script_display_state();
        // C++ GameClient.cpp:719-722 — TheTerrainVisual->UPDATE().
        self.update_terrain_visual();
        // C++ line 726: display UPDATE (not DRAW). Main RenderPipeline remains sole
        // 3D present path; skip draw_display to avoid dual surface present.
        self.update_display_only()?;
        Ok(PreparedPresentationShell {
            owner: std::sync::Arc::clone(&self.presentation_shell_owner),
            generation: self.presentation_shell_generation,
            frames: particle_frames,
            game_mode,
            frozen: freeze_time,
            skip_draw: false,
        })
    }

    pub fn finish_presentation_shell_with_native_views(
        &mut self,
        prepared: PreparedPresentationShell,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
    ) -> GameClientResult<()> {
        self.finish_presentation_shell_with_native_views_routed(
            prepared, materials, views, phase, None, None, None, None, None,
        )
    }

    pub fn finish_presentation_shell_with_receiving_commands(
        &mut self,
        prepared: PreparedPresentationShell,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        recorder: &game_engine::common::recorder::Recorder,
        receive: &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        menu_world: crate::gui::campaign_launch_host_bridge::MenuWorldFacts,
    ) -> GameClientResult<()> {
        self.finish_presentation_shell_with_native_views_routed(
            prepared,
            materials,
            views,
            phase,
            Some((recorder, receive)),
            None,
            None,
            None,
            Some(menu_world),
        )
    }

    pub fn finish_presentation_shell_with_receiving_draw(
        &mut self,
        prepared: PreparedPresentationShell,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        recorder: &game_engine::common::recorder::Recorder,
        receive: &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        lifecycle: &mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>,
        content: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        physics: &mut NativeDrawPhysics<'_>,
        menu_world: crate::gui::campaign_launch_host_bridge::MenuWorldFacts,
    ) -> GameClientResult<()> {
        self.finish_presentation_shell_with_native_views_routed(
            prepared,
            materials,
            views,
            phase,
            Some((recorder, receive)),
            Some(lifecycle),
            content,
            Some(physics),
            Some(menu_world),
        )
    }

    fn finish_presentation_shell_with_native_views_routed(
        &mut self,
        prepared: PreparedPresentationShell,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        receive: Option<(
            &game_engine::common::recorder::Recorder,
            &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        )>,
        lifecycle: Option<&mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>>,
        content: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        physics: Option<&mut NativeDrawPhysics<'_>>,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
    ) -> GameClientResult<()> {
        if !std::sync::Arc::ptr_eq(&prepared.owner, &self.presentation_shell_owner)
            || prepared.generation != self.presentation_shell_generation
            || prepared.frames.client_frame != self.frame
        {
            return Err(GameClientError::InvalidOperation(
                "prepared shell Client frame changed".into(),
            ));
        }
        if !prepared.skip_draw {
            self.draw_native_views_with_receiving_state(
                prepared.frames,
                materials,
                views,
                phase,
                lifecycle,
                content,
                physics,
            )?;
        }
        self.finish_presentation_shell_routed(prepared, receive, menu_world)
    }

    fn finish_presentation_shell(
        &mut self,
        prepared: PreparedPresentationShell,
    ) -> GameClientResult<()> {
        self.finish_presentation_shell_routed(prepared, None, None)
    }

    fn finish_presentation_shell_routed(
        &mut self,
        prepared: PreparedPresentationShell,
        receive: Option<(
            &game_engine::common::recorder::Recorder,
            &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
        )>,
        menu_world: Option<crate::gui::campaign_launch_host_bridge::MenuWorldFacts>,
    ) -> GameClientResult<()> {
        if prepared.skip_draw {
            return Ok(());
        }
        // C++ W3DView::drawablePostDraw icon UI residual (health/status icons).
        self.draw_drawable_icon_ui();
        // Wave 980: weapon/UI residual peels companion.
        // Wave 978/980: presentation selection residual HUD (host empty dual-world InGameUI).
        self.draw_presentation_selection_residual();
        // C++ TheInGameUI->update message/superweapon drains before postDraw.
        self.drain_logic_hud_messages(prepared.frames.logic_frame);
        self.sync_superweapon_strip_from_logic();
        // C++ InGameUI::preDraw/postDraw + Drawable::drawIconUI submit.
        let _ = self.draw_live_ingame_hud(prepared.frames.logic_frame);
        if let Some(renderer) = self.ui_renderer.as_mut() {
            renderer.finish_client_presentation();
        }

        // C++ DisplayStringManager after drawable/effects residual.
        self.update_display_string_manager()?;

        self.update_post_draw_ui(menu_world, None, None)?;
        self.process_beacon_notifications(prepared.frames.logic_frame)?;
        if let Some((recorder, receive)) = receive {
            self.pump_message_stream_to_receiving_owner(
                recorder,
                receive,
                prepared.frames.logic_frame,
                prepared.game_mode,
            )?;
        } else {
            self.pump_message_stream(prepared.frames.logic_frame, prepared.game_mode, None)?;
        }

        self.rendered_object_count = 0;
        // Wave 876: Main owns frame pacing — no shell dual-sleep.
        Ok(())
    }

    fn update_orphaned_w3d_ghosts_if_unfrozen(&self, freeze_time: bool) {
        if freeze_time {
            return;
        }
        if let Ok(mut logic) = gamelogic::system::game_logic::get_game_logic().lock() {
            logic.update_orphaned_w3d_ghosts();
            return;
        }
        let __w3d_ghosts = gamelogic::object::the_w3d_ghost_object_manager();
        let mut manager = __w3d_ghosts.write();
        manager.update_orphaned_objects(&[]);
    }

    pub fn update_drawables(
        &mut self,
        delta_time: f32,
        frames: NativeParticleFrames,
    ) -> GameClientResult<()> {
        if frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "Drawable Client frame does not match receiving owner".into(),
            ));
        }
        let frame = frames.client_frame;
        let local_player_index = self.local_player_id();

        self.tick_mapped_drawables(frames, delta_time)?;

        // Host/presentation path: Wave 1020/1021 peels catalog shroud onto drawable_map
        // when dual-world registry is empty (PresentationFrame apply_* still primary).
        if OBJECT_REGISTRY.is_empty() {
            self.update_drawable_visibility(local_player_index)?;
            let _ = frame;
            return Ok(());
        }
        let mut expired_logic_drawables = Vec::new();
        self.iterate_objects_with_drawables(|obj_ref| {
            let Ok(mut obj) = obj_ref.write() else {
                return;
            };
            let object_id = obj.get_id();
            let shroud = obj.get_shrouded_status(local_player_index);
            let is_effectively_dead = obj.is_effectively_dead();
            let fully_obscured = matches!(
                shroud,
                generals_sim::object::ObjectShroudStatus::Fogged
                    | generals_sim::object::ObjectShroudStatus::Shrouded
                    | generals_sim::object::ObjectShroudStatus::InvalidButPreviousValid
            );

            if let Some(drawable_arc) = obj.get_drawable() {
                if let Ok(mut drawable_guard) = drawable_arc.write() {
                    drawable_guard.set_fully_obscured_by_shroud(fully_obscured);
                    let _ = drawable_guard.update(delta_time, frame, frames.logic_frame);
                    let expiration = drawable_guard.expiration_date();
                    if expiration != 0 && frames.logic_frame >= expiration {
                        expired_logic_drawables.push(drawable_guard.get_drawable_id());
                    }
                }
            }

            let _ = (object_id, is_effectively_dead);
        })?;
        if let Some(client) = TheGameClient::get() {
            for id in expired_logic_drawables {
                client.destroy_drawable(id);
            }
        }
        Ok(())
    }

    fn update_effects(&mut self, delta_time: f32) -> GameClientResult<()> {
        self.update_scene_lights(delta_time);
        if delta_time > 0.0 {
            crate::display::view::with_tactical_view(|view| view.tick_impulse_shake());
        }
        self.update_effect_decals(delta_time)
    }

    // Main advances its receiving SessionView impulse at the admitted view phase.
    // Native scene effects must not advance an unrelated standalone Core View.
    fn update_native_effects(&mut self, delta_time: f32) -> GameClientResult<()> {
        self.update_scene_lights(delta_time);
        self.update_effect_decals(delta_time)
    }

    /// Flush light pulses and particle systems queued through the per-world
    /// `FXListManagerInterface` bridge into this client's live `FxClientState`
    /// (`DisplayLightScene`) and `ParticleSystemManager`.
    pub fn flush_bridge_fx_effects(&mut self) -> (usize, usize) {
        let drawables = &mut *self.drawables;
        let Some(visual_world) = self.visual_world.as_ref() else {
            return (0, 0);
        };
        crate::fx_list::flush_bridge_fx_effects_for_world(
            visual_world.world_services(),
            &mut drawables.state.fx,
            drawables.particles.as_mut(),
        )
    }

    fn update_scene_lights(&mut self, delta_time: f32) {
        let _ = self.flush_bridge_fx_effects();
        if delta_time > 0.0 {
            self.drawables.fx.scene.update();
        }
    }

    fn update_effect_decals(&mut self, delta_time: f32) -> GameClientResult<()> {
        if let Some(ref decals) = self.subsystem_manager.decal_manager {
            if let Ok(mut guard) = decals.lock() {
                let config = EffectsConfig::default();
                guard.update(delta_time, &config);
            }
        }
        Ok(())
    }

    fn should_freeze_visual_time(&mut self) -> bool {
        // Full standalone update samples speed later at its original point.
        self.consume_visual_frame(self.legacy_visual_time_observation().frozen)
    }

    fn consume_visual_frame(&mut self, frozen: bool) -> bool {
        let frozen = frozen || self.last_visual_time_frame == self.frame;
        self.last_visual_time_frame = self.frame;
        frozen
    }

    fn admit_visual_time(
        &mut self,
        observation: NativeVisualTime,
    ) -> GameClientResult<(bool, f32)> {
        if !observation.visual_speed.is_finite() {
            return Err(GameClientError::InvalidOperation(
                "nonfinite native visual speed".into(),
            ));
        }
        Ok((
            self.consume_visual_frame(observation.frozen),
            observation.visual_speed,
        ))
    }

    #[inline]
    fn should_skip_visual_updates_for_no_draw(&self) -> bool {
        #[cfg(any(debug_assertions, feature = "internal"))]
        {
            let logic_frame = TheGameLogic::get_frame();
            if logic_frame == 0 {
                return false;
            }
            get_global_data()
                .map(|global| global.read().no_draw > logic_frame)
                .unwrap_or(false)
        }

        #[cfg(not(any(debug_assertions, feature = "internal")))]
        {
            false
        }
    }
}
