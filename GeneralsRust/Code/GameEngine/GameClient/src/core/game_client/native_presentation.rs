/// Receiving native visual facts observed once after pre-draw UI callbacks.
/// This is ephemeral input; the client retains only its existing frame marker.
#[derive(Debug, Clone, Copy)]
pub struct NativeVisualTime {
    pub frozen: bool,
    pub visual_speed: f32,
}

/// The receiving match is borrowed through the entire client update, so the
/// orphan phase and later ambient queries cannot address different worlds.
pub trait NativeClientWorld {
    fn visual_time(&mut self) -> GameClientResult<NativeVisualTime>;
    fn update_orphaned_ghosts(&mut self) -> GameClientResult<()>;
    fn ambient_time_of_day(&self) -> Option<crate::system::TimeOfDay>;
    fn ambient_locality(&mut self, object_id: Option<u32>) -> game_engine::common::audio::AudioSubmissionLocality;
}

// The owned continuation between client CU and the driving display's Draw.
// It contains no mutable world publication or borrowed self-reference.
#[must_use]
pub struct PreparedPresentationShell {
    owner: std::sync::Arc<()>,
    generation: u64,
    frames: NativeParticleFrames,
    game_mode: i32,
    frozen: bool,
    skip_draw: bool,
}

impl PreparedPresentationShell {
    /// C++ noDraw returns before invoking Display::draw and its virtual clock.
    pub fn display_requested(&self) -> bool {
        !self.skip_draw
    }
}

/// Admission supplied by the driving display's single virtual clock. GPU
/// eligibility is deliberately absent: TiVO can skip GPU while CPU Draw runs.
#[derive(Debug, Clone, Copy)]
pub struct NativeDrawPhase {
    pub draw_drawables: bool,
    pub update_particles: bool,
}

/// Physics for an admitted native Drawable in the current CPU view.
pub type NativeDrawPhysics<'a> = dyn FnMut(
    PresentationDirectDrawableBindingKey,
    &mut Option<crate::drawable::LocoInfo>,
) -> Option<glam::Mat4> + 'a;

impl GameClient {
    fn invalidate_presentation_shell(&mut self) {
        self.presentation_shell_owner = std::sync::Arc::new(());
        self.presentation_shell_generation = 0;
    }

    pub fn draw_native_views_with_frames(
        &mut self,
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
    ) -> GameClientResult<()> {
        self.draw_native_views_with_object_lifecycle(frames, materials, views, phase, None)
    }
    pub fn draw_native_views_with_object_lifecycle(
        &mut self,
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        lifecycle: Option<&mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>>,
    ) -> GameClientResult<()> {
        self.draw_native_views_with_receiving_state(
            frames, materials, views, phase, lifecycle, None, None,
        )
    }

    pub fn draw_native_views_with_receiving_state(
        &mut self,
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        lifecycle: Option<&mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>>,
        content: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        physics: Option<&mut NativeDrawPhysics<'_>>,
    ) -> GameClientResult<()> {
        let keys = content
            .map(|content| {
                content.receiving_name_keys_mut().ok_or_else(|| {
                    GameClientError::InvalidOperation(
                        "native Draw requires its receiving name-key owner".to_owned(),
                    )
                })
            })
            .transpose()?;
        if frames.client_frame != self.frame {
            return Err(GameClientError::InvalidOperation(
                "native view Client frame mismatch".into(),
            ));
        }
        // Fast/throttled/unavailable-device paths perform no native work.
        if !phase.draw_drawables && !phase.update_particles {
            return Ok(());
        }
        let assets = self.render_bridge.asset_manager();
        self.drawables
            .particles
            .as_mut()
            .expect("particle manager")
            .admit_effective_definitions()
            .map_err(|error| GameClientError::SubsystemError(error.to_string()))?;
        let local_player_id = self.local_player_id();
        let drawables = &mut *self.drawables;
        let (state, manager) = (
            &mut drawables.state,
            drawables.particles.as_mut().expect("particle manager"),
        );
        let mut receiver = NativeRenderReceiver::new(
            state,
            &mut self.native_particle_capability_gaps,
            self.native_audio_device.as_ref(),
            self.subsystem_manager.in_game_ui.as_mut(),
            self.frame,
            local_player_id,
            self.input_authority,
        );
        if phase.draw_drawables {
            let global_data = game_engine::common::global_data::read();
            receiver.draw_native_views_drawables(
                manager,
                Some(assets),
                &global_data.standard_public_bones,
                frames,
                materials,
                views,
                keys,
                physics,
            )?;
        }
        // The receiving particle owner advances once, after ALL view work.
        // Drop the GlobalData read guard first because particle LOD reads it.
        receiver.run_native_draw_particle_phase_with_object_lifecycle(
            manager,
            Some(assets),
            &[],
            frames,
            false,
            phase.update_particles,
            lifecycle,
        )?;
        // FX retirement can reenter drawable teardown and its particle owner.
        // Preserve the prior boundary: no service guard crosses those callbacks.
        Ok(())
    }

    fn run_native_views_with_services(
        &mut self,
        particles: &mut crate::effects::particle_manager::ParticleSystemManager,
        assets: Option<&ww3d_assets::AssetManager>,
        public_bones: &[String],
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
    ) -> GameClientResult<()> {
        self.run_native_views_with_object_lifecycle(
            particles,
            assets,
            public_bones,
            frames,
            materials,
            views,
            phase,
            None,
        )
    }
    fn run_native_views_with_object_lifecycle(
        &mut self,
        particles: &mut crate::effects::particle_manager::ParticleSystemManager,
        assets: Option<&ww3d_assets::AssetManager>,
        public_bones: &[String],
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        lifecycle: Option<&mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>>,
    ) -> GameClientResult<()> {
        self.run_native_views_with_keys(
            particles,
            assets,
            public_bones,
            frames,
            materials,
            views,
            phase,
            lifecycle,
            None,
        )
    }

    fn run_native_views_with_keys(
        &mut self,
        particles: &mut crate::effects::particle_manager::ParticleSystemManager,
        assets: Option<&ww3d_assets::AssetManager>,
        public_bones: &[String],
        frames: NativeParticleFrames,
        materials: &[NativeMaterialObservation],
        views: &[NativeDrawView],
        phase: NativeDrawPhase,
        lifecycle: Option<&mut crate::effects::particle_manager::NativeParticleObjectLifecycle<'_>>,
        mut keys: Option<&mut game_engine::common::name_key_generator::NameKeyNamespace>,
    ) -> GameClientResult<()> {
        self.native_render_receiver().run_native_views_with_keys(
            particles,
            assets,
            public_bones,
            frames,
            materials,
            views,
            phase,
            lifecycle,
            keys,
            None,
        )
    }
}

#[cfg(test)]
#[path = "native_particle_owner_lifecycle_tests.rs"]
mod particle_owner_lifecycle_tests;
