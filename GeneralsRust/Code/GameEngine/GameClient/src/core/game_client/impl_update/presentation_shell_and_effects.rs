// Included by `game_client/impl_update.rs`: presentation shell begin/finish lifecycle, dual-world drawables, FX/lights/decals, and visual time.

impl GameClient {
    /// Shell/presentation client tick without dual-world OBJECT_REGISTRY drawable bind.
    ///
    /// Mirrors the safe subset of C++ `GameClient::update` ordering that Main does not
    /// already own as dual presenters. Includes frame tick, client input device poll,
    /// client audio subsystem drain, local drawable modules, FX/weather residual,
    /// post-draw UI, beacon notifications, and message pump.
    /// Main still owns OS WindowEvent→commands, GameLogic audio event requests, and
    /// sole RenderPipeline 3D draw. Shroud still comes from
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

        self.shell.shell_generation =
            self.shell.shell_generation.checked_add(1).ok_or_else(|| {
                GameClientError::InvalidOperation("Client presentation operation exhausted".into())
            })?;
        let current_time = Instant::now();
        self.timing.last_update_time = current_time;
        // GameLogic owns admission of the client frame (GameLogic.cpp:3593-3596).
        // Presenting or updating UI never advances simulation time.

        self.create_frame_tick_message()?;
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
                self.update_drawables_local(visual_delta, particle_frames)?;
            }
        }
        if Self::no_draw_active(particle_frames.logic_frame) {
            self.timing.rendered_object_count = 0;
            // Wave 876: Main owns frame pacing — no shell dual-sleep.
            return Ok(PreparedPresentationShell {
                owner: std::sync::Arc::clone(&self.shell.shell_owner),
                generation: self.shell.shell_generation,
                frames: particle_frames,
                frozen: freeze_time,
                skip_draw: true,
            });
        }

        self.update_native_effects(visual_delta)?;
        // C++ GameClient.cpp:719-722 — TheTerrainVisual->UPDATE().
        self.update_terrain_visual();
        // C++ line 726: display UPDATE (not DRAW). Main RenderPipeline remains sole
        // 3D present path.
        self.update_display_only()?;
        Ok(PreparedPresentationShell {
            owner: std::sync::Arc::clone(&self.shell.shell_owner),
            generation: self.shell.shell_generation,
            frames: particle_frames,
            frozen: freeze_time,
            skip_draw: false,
        })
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
        if !std::sync::Arc::ptr_eq(&prepared.owner, &self.shell.shell_owner)
            || prepared.generation != self.shell.shell_generation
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
        // C++ InGameUI::preDraw/postDraw + Drawable::drawIconUI submit.
        let _ = self.draw_live_ingame_hud(prepared.frames.logic_frame);
        if let Some(renderer) = self.ui.ui_renderer.as_mut() {
            renderer.finish_client_presentation();
        }

        // C++ DisplayStringManager after drawable/effects residual.
        self.update_display_string_manager()?;

        if let Some((recorder, receive)) = receive {
            self.pump_message_stream_to_receiving_owner(recorder, receive)?;
        } else {
            self.pump_message_stream()?;
        }

        self.timing.rendered_object_count = 0;
        // Wave 876: Main owns frame pacing — no shell dual-sleep.
        Ok(())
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

    fn consume_visual_frame(&mut self, frozen: bool) -> bool {
        let frozen = frozen || self.render.last_visual_time_frame == self.frame;
        self.render.last_visual_time_frame = self.frame;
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

    /// C++ `-noDraw <frame>`: internal builds skip drawing until that frame.
    fn no_draw_active(logic_frame: u32) -> bool {
        cfg!(any(debug_assertions, feature = "internal"))
            && logic_frame != 0
            && get_global_data()
                .is_some_and(|global| global.read().diagnostics.no_draw > logic_frame)
    }
}
