// Included by `game_client/impl_update.rs`: input injection, snow/anim2d, camera tracking, audio, and local drawable ticks.

impl GameClient {
    /// Deliver host input to the same instance-owned device updated below.
    pub fn inject_keyboard_key(&mut self, key: crate::input::KeyCode, pressed: bool) -> bool {
        self.subsystem_manager
            .input_keyboard
            .as_mut()
            .is_some_and(|keyboard| keyboard.handle_key_simple(key, pressed))
    }

    /// WinMain WM_SETFOCUS / WM_KILLFOCUS reset keys, not the input clock.
    pub fn reset_keyboard_keys(&mut self) {
        if let Some(keyboard) = self.subsystem_manager.input_keyboard.as_mut() {
            keyboard.reset_pressed_keys();
        }
    }

    pub fn update_input(&mut self) -> GameClientResult<()> {
        if let Some(ref mut keyboard) = self.subsystem_manager.input_keyboard {
            keyboard.update();
        }

        if let Some(ref mut mouse) = self.subsystem_manager.input_mouse {
            mouse.update();
        }

        Ok(())
    }

    /// C++ `TheSnowManager->UPDATE()` + `TheAnim2DCollection->UPDATE()`.
    pub fn update_cpp_snow_and_anim2d(&mut self, delta_seconds: f32, logic_frame: u32) {
        self.effects.snow.update(delta_seconds);
        self.drawables.anim2d.lock().update_at(logic_frame);
    }

    /// C++ `TheTerrainVisual->UPDATE()` (GameClient.cpp:719-722). Fail-soft.
    pub fn update_terrain_visual(&self) {
        if let Some(tv) = &self.subsystem_manager.terrain_visual {
            let _ = lock_or_recover(tv).update();
        }
    }

    /// Tick drawable client modules without GameLogic OBJECT_REGISTRY binding.
    /// Used when Main presentation snapshot owns unit visuals (default host path).
    pub fn update_drawables_local(
        &mut self,
        delta_time: f32,
        frames: NativeParticleFrames,
    ) -> GameClientResult<()> {
        if frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "Drawable Client frame does not match receiving owner".into(),
            ));
        }
        // C++ Drawable.cpp:1219 — `TheGameClient->getFrame() % DRAWABLE_FRAMES_PER_FLASH`.
        // BasicDrawable::update consumes `flash_count` from `self.current_frame`;
        // leaving it at 0 makes `0 % 15 == 0` fire every tick.
        self.tick_mapped_drawables(frames, delta_time)?;
        Ok(())
    }

    /// Native hosted shell tick with receiving TOD/locality supplied by Main.
    /// The already-bound client audio device remains the only playback owner.
    pub fn update_drawables_local_with_ambient(
        &mut self,
        delta_time: f32,
        frames: NativeParticleFrames,
        ambient: &mut crate::drawable::drawable::NativeAmbientUpdate<'_>,
    ) -> GameClientResult<()> {
        if frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "Drawable Client frame does not match receiving owner".into(),
            ));
        }
        self.tick_mapped_drawables_with_ambient(frames, delta_time, Some(ambient))
    }

    /// C++ `GameClient` drawable walk: stamp the client frame, `updateDrawable`,
    /// then `destroyDrawable` when the expiration date is reached this frame.
    fn tick_mapped_drawables(
        &mut self,
        frames: NativeParticleFrames,
        delta_time: f32,
    ) -> GameClientResult<()> {
        self.tick_mapped_drawables_with_ambient(frames, delta_time, None)
    }

    fn tick_mapped_drawables_with_ambient(
        &mut self,
        frames: NativeParticleFrames,
        delta_time: f32,
        ambient: Option<&mut crate::drawable::drawable::NativeAmbientUpdate<'_>>,
    ) -> GameClientResult<()> {
        // This is the existing native manager boundary, borrowed once. Installed
        // CU/bone callbacks receive the receiver and never relock this parent.
        // Flush any bridge-dispatched FX particles/lights from the bound world
        // before drawables and particle systems advance this frame.
        let _ = self.flush_bridge_fx_effects();
        {
            let assets = self.render.render_bridge.asset_manager();
            self.drawables
                .particles
                .as_mut()
                .expect("particle manager")
                .admit_effective_definitions()
                .map_err(|error| GameClientError::SubsystemError(error.to_string()))?;
            let local_player_id = self.local_player_id();
            let drawables = &mut *self.drawables;
            let (state, particles) = (
                &mut drawables.state,
                drawables.particles.as_mut().expect("particle manager"),
            );
            let ui = self.subsystem_manager.in_game_ui.as_mut();
            if let Some(ambient) = ambient {
                NativeRenderReceiver::new_with_ambient(
                    state,
                    &mut self.render.native_particle_capability_gaps,
                    self.audio.native_audio_device.as_ref(),
                    ui,
                    self.frame,
                    local_player_id,
                    self.input.authority,
                    ambient,
                    &self.audio.native_audio_instance,
                )
                .tick_mapped_drawables_with_particles(
                    frames,
                    delta_time,
                    Some(particles),
                    Some(assets),
                )?
            } else {
                NativeRenderReceiver::new(
                    state,
                    &mut self.render.native_particle_capability_gaps,
                    self.audio.native_audio_device.as_ref(),
                    ui,
                    self.frame,
                    local_player_id,
                    self.input.authority,
                )
                .tick_mapped_drawables_with_particles(
                    frames,
                    delta_time,
                    Some(particles),
                    Some(assets),
                )?
            }
        };
        Ok(())
    }

    #[cfg(test)]
    fn tick_mapped_drawables_with_particles(
        &mut self,
        frames: NativeParticleFrames,
        delta_time: f32,
        mut particles: Option<&mut crate::effects::particle_manager::ParticleSystemManager>,
        assets: Option<&ww3d_assets::AssetManager>,
    ) -> GameClientResult<Vec<DrawableId>> {
        self.native_render_receiver()
            .tick_mapped_drawables_with_particles(frames, delta_time, particles, assets)
    }
}
