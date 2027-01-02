// Included by `game_client/impl_update.rs`: presentation shell begin/finish lifecycle, dual-world drawables, FX/lights/decals, and visual time.

impl GameClient {
    /// The update half of a client frame, up to C++ `Display::draw`. The
    /// caller draws and then hands the result to `finish_presentation_shell`.
    pub fn begin_presentation_shell(
        &mut self,
        delta_time: f32,
        particle_frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        world: &mut dyn NativeClientWorld,
    ) -> GameClientResult<PreparedPresentationShell> {
        self.validate_material_observations(materials)?;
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
        self.create_frame_tick_message()?;
        self.drain_host_contained_flashes();

        self.update_pre_draw_ui()?;

        // C++ GameClient.cpp:621-630 looks at the clock after the pre-draw UI,
        // whose callbacks may change the camera or a script.
        let (freeze_time, visual_speed) = self.admit_visual_time(world.visual_time()?)?;
        let visual_delta = if freeze_time || visual_speed <= 0. {
            0.
        } else {
            delta_time * visual_speed
        };

        // GameClient.cpp:632-700 admits orphan and Drawable Client Update
        // only on an unfrozen Client frame. Zero delta still ticks the timers.
        if !freeze_time {
            world.update_orphaned_ghosts()?;
            let time_of_day = world.ambient_time_of_day();
            let mut locality = |object_id| world.ambient_locality(object_id);
            let mut ambient =
                crate::drawable::drawable::NativeAmbientUpdate::new(time_of_day, &mut locality);
            self.update_drawables_local_with_ambient(visual_delta, particle_frames, &mut ambient)?;
        }
        let prepared = PreparedPresentationShell {
            owner: std::sync::Arc::clone(&self.shell.shell_owner),
            generation: self.shell.shell_generation,
            frames: particle_frames,
            skip_draw: Self::no_draw_active(particle_frames.logic_frame),
        };
        if prepared.skip_draw {
            self.timing.rendered_object_count = 0;
            return Ok(prepared);
        }

        self.update_native_effects(visual_delta)?;
        // C++ GameClient.cpp:719-726: terrain, then the display's update.
        self.update_terrain_visual();
        self.update_display_only()?;
        Ok(prepared)
    }

    /// Draw the views, then the in-game HUD, and hand over the queued commands.
    pub fn finish_presentation_shell(
        &mut self,
        prepared: PreparedPresentationShell,
        draw: NativeDraw<'_, '_>,
        recorder: &game_engine::common::recorder::Recorder,
        receive: &mut dyn FnMut(Vec<GameMessage>) -> GameClientResult<()>,
    ) -> GameClientResult<()> {
        if !std::sync::Arc::ptr_eq(&prepared.owner, &self.shell.shell_owner)
            || prepared.generation != self.shell.shell_generation
            || prepared.frames.client_frame != self.frame
        {
            return Err(GameClientError::InvalidOperation(
                "prepared shell Client frame changed".into(),
            ));
        }
        if prepared.skip_draw {
            return Ok(());
        }
        self.draw_native_views(prepared.frames, draw)?;
        // C++ W3DView::drawablePostDraw: health bars and status icons.
        self.draw_drawable_icon_ui();
        // C++ InGameUI::preDraw/postDraw.
        let _ = self.draw_live_ingame_hud(prepared.frames.logic_frame);
        if let Some(renderer) = self.ui.ui_renderer.as_mut() {
            renderer.finish_client_presentation();
        }
        self.update_display_string_manager()?;
        self.pump_message_stream_to_receiving_owner(recorder, receive)?;
        self.timing.rendered_object_count = 0;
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
