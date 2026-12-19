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
        self.snow.update(delta_seconds);
        self.drawables.anim2d.lock().update_at(logic_frame);
    }

    /// C++ `TheTerrainVisual->UPDATE()` (GameClient.cpp:719-722). Fail-soft.
    pub fn update_terrain_visual(&self) {
        if let Some(tv) = &self.subsystem_manager.terrain_visual {
            let _ = lock_or_recover(tv).update();
        }
    }

    /// C++ GameLogicDispatch.cpp:1801-1825 — apply the replay camera pose the
    /// logic-side command dispatch published into this client's world. The
    /// gates that read live view/mouse state
    /// (`TheTacticalView->isCameraMovementFinished`,
    /// `TheLookAtTranslator->hasMouseMovedRecently`) evaluate here, exactly
    /// where C++ reads them inside the handler.
    fn apply_pending_replay_camera(&mut self, view: &mut crate::display::view::View) {
        let world = self
            .visual_world
            .as_ref()
            .map(|handle| std::sync::Arc::clone(handle.world_services()));
        let Some(world) = world else {
            return;
        };
        let Some(pose) = world.take_pending_replay_camera() else {
            return;
        };
        // C++ drops the message entirely while a camera movement is active.
        if !view.is_camera_movement_finished() {
            return;
        }
        let mut location = crate::display::view::ViewLocation::new();
        location.init(
            pose.position[0],
            pose.position[1],
            pose.position[2],
            pose.angle,
            pose.pitch,
            pose.zoom,
        );
        view.set_location(&location);
        let moved_recently = self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .is_some_and(|ui| ui.look_at_mouse_moved_recently);
        // C++ `!TheLookAtTranslator->hasMouseMovedRecently()` — playback owns
        // the cursor until the viewer moves the mouse.
        if !moved_recently {
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                if let Some(cursor) = crate::gui::MouseCursor::from_i32(pose.cursor) {
                    ui.set_mouse_cursor(cursor);
                }
            }
            if let Some(mouse) = self.subsystem_manager.input_mouse.as_mut() {
                // C++ `TheMouse->setPosition` + `TheLookAtTranslator->setCurrentPos`:
                // the warp must not register as viewer movement, so write the
                // position state directly rather than raising a move event.
                mouse
                    .state_mut()
                    .update_position(pose.pixel.0 as f32, pose.pixel.1 as f32);
            }
        }
    }

    /// C++ GameClient.cpp:587-597 — follow first selected drawable or clear flag.
    fn update_camera_tracking_drawable(&mut self, view: &mut crate::display::view::View) {
        if !self
            .subsystem_manager
            .in_game_ui
            .as_ref()
            .is_some_and(|ui| ui.is_camera_tracking_drawable())
        {
            return;
        }
        use crate::drawable::DrawableExt;
        // C++ `TheInGameUI->getFirstSelectedDrawable()` is the first entry of
        // the selection list. HashMap iteration is unordered, so pick the
        // lowest DrawableId among selected units for a stable follow target.
        let mut first: Option<(crate::drawable::DrawableId, crate::drawable::Vector3)> = None;
        for (id, drawable) in &self.drawables.drawable_map {
            let Some(basic) = drawable.downcast_ref::<crate::drawable::drawable::BasicDrawable>()
            else {
                continue;
            };
            if !basic.is_selected() {
                continue;
            }
            let pos = basic.get_position();
            match first {
                None => first = Some((*id, pos)),
                Some((prev, _)) if id.0 < prev.0 => first = Some((*id, pos)),
                _ => {}
            }
        }
        if let Some((_, pos)) = first {
            view.look_at(&crate::display::view::Point3::new(pos.x, pos.y, pos.z));
        } else {
            if let Some(ui) = self.subsystem_manager.in_game_ui.as_mut() {
                ui.set_camera_tracking_drawable(false);
            }
        }
    }

    fn update_audio(&mut self) -> GameClientResult<()> {
        // C++ AudioManager::update samples TheTacticalView inside the audio
        // tick. Refresh the exact-world frozen inputs at that same boundary.
        self.publish_observer_audio_view_state();
        if let Some(ref audio) = self.subsystem_manager.audio {
            lock_or_recover(audio).update()?;
        }

        if let (Some(queue), Some(engine)) = (&mut self.audio_event_queue, &mut self.audio_engine) {
            for request in queue.drain() {
                match request {
                    crate::audio::AudioRequest::Play { event, .. } => {
                        let _ = engine.play_event(&event.event_name, event.position);
                    }
                    crate::audio::AudioRequest::Pause { handle } => {
                        // AudioEngine doesn't have pause yet; stop for now.
                        engine.stop_event(handle);
                    }
                    crate::audio::AudioRequest::Stop { handle } => {
                        engine.stop_event(handle);
                    }
                }
            }
        }

        if let (Some(music), Some(engine)) = (&mut self.music_system, &mut self.audio_engine) {
            music.update(engine);
        }

        if let (Some(speech), Some(engine)) = (&mut self.speech_system, &mut self.audio_engine) {
            speech.update(engine);
        }

        Ok(())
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
            let assets = self.render_bridge.asset_manager();
            self.drawables
                .particles
                .as_mut()
                .expect("particle manager")
                .admit_effective_definitions()
                .map_err(|error| GameClientError::SubsystemError(error.to_string()))?;
            let local_player_id = self.local_player_id();
            let (state, particles) = (
                &mut self.drawables.state,
                self.drawables.particles.as_mut().expect("particle manager"),
            );
            let ui = self.subsystem_manager.in_game_ui.as_mut();
            if let Some(ambient) = ambient {
                NativeRenderReceiver::new_with_ambient(
                    state,
                    &mut self.native_particle_capability_gaps,
                    self.native_audio_device.as_ref(),
                    ui,
                    self.frame,
                    local_player_id,
                    self.input_authority,
                    ambient,
                    &self.native_audio_instance,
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
                    &mut self.native_particle_capability_gaps,
                    self.native_audio_device.as_ref(),
                    ui,
                    self.frame,
                    local_player_id,
                    self.input_authority,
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
