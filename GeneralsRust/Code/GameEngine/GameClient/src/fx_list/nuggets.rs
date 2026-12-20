use super::*;

#[cfg(test)]
fn with_legacy_fx_common<R>(world: Option<&Arc<WorldServices>>, run: impl FnOnce() -> R) -> R {
    match world {
        Some(world) => game_engine::common::common_services::with_common_services(world.common(), run),
        None => run(),
    }
}

#[cfg(not(test))]
#[inline]
fn with_legacy_fx_common<R>(_world: Option<&Arc<WorldServices>>, run: impl FnOnce() -> R) -> R {
    run()
}

#[derive(Clone)]
pub(super) struct SoundFXNugget {
    pub(super) sound_name: String,
}

impl SoundFXNugget {
    fn play_object_sound(&self, primary: Option<&Object>, world: Option<&Arc<WorldServices>>) {
        // C++ FXList.cpp:90-99 submits the object's player and fixed position.
        let player = primary.map(controlling_player_index).filter(|&index| index >= 0);
        let position = primary.map(|object| *object.get_position());
        play_sound_fx_event(&self.sound_name, position.as_ref(), player, world);
    }

    fn play_host_object_sound(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        world: Option<&Arc<WorldServices>>,
    ) {
        play_sound_fx_event(
            &self.sound_name,
            Some(&primary.position),
            (primary.player_index >= 0).then_some(primary.player_index),
            world,
        );
    }
}

impl FXNugget for SoundFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        // C++ SoundFXNugget::doFXPos: AudioEventRTS + TheAudio->addAudioEvent.
        // Receiving FxViewServices owns TheAudio; fall back to gameplay dispatch
        // when the live client has no hook installed.
        let position = primary.map(to_message_coord);
        if !(view.play_fx_audio)(&self.sound_name, position) {
            if let Some(pos) = primary {
                game_engine::common::audio::gameplay_audio_dispatch::dispatch_positional_sound(
                    &self.sound_name,
                    pos.x,
                    pos.y,
                    pos.z,
                );
            } else {
                game_engine::common::audio::dispatch_ui_sound(&self.sound_name);
            }
        }
    }

    fn do_fx_obj(&self, primary: Option<&Object>, _secondary: Option<&Object>) {
        self.play_object_sound(primary, None);
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.play_host_object_sound(primary, None);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.play_object_sound(primary, world);
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.play_host_object_sound(primary, world);
    }

    fn sound_name(&self) -> Option<&str> {
        if self.sound_name.is_empty() {
            None
        } else {
            Some(self.sound_name.as_str())
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct TracerFXNugget {
    pub(super) tracer_name: String,
    pub(super) bone_name: String,
    pub(super) speed: f32,
    pub(super) decay_at: f32,
    pub(super) length: f32,
    pub(super) width: f32,
    pub(super) color: Vec3,
    pub(super) probability: f32,
}

impl Default for TracerFXNugget {
    fn default() -> Self {
        Self {
            tracer_name: "GenericTracer".to_string(),
            bone_name: String::new(),
            speed: 0.0,
            decay_at: 1.0,
            length: 10.0,
            width: 1.0,
            color: Vec3::ONE,
            probability: 1.0,
        }
    }
}

impl FXNugget for TracerFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        // C++ FXList.cpp:150 draws GameClientRandomValueReal(0, 1); the stream
        // is only reachable through `do_fx_pos_with_view`. Without it only a
        // certain (>= 1.0) tracer can fire.
        if self.probability < 1.0 {
            return;
        }
        self.spawn_tracer(primary, primary_speed, secondary);
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        // C++ FXList.cpp:150 — GameClientRandomValueReal(0, 1).
        if self.probability <= crate::GameClientRandomValueReal!(&mut *view.client_random.borrow_mut(), 0.0, 1.0) {
            return;
        }
        self.spawn_tracer(primary, primary_speed, secondary);
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if world.is_none() {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
            return;
        }
        if self.probability <= crate::GameClientRandomValueReal!(&mut *view.client_random.borrow_mut(), 0.0, 1.0) {
            return;
        }
        self.world_position_input(primary, primary_speed, secondary, world);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let primary_pos = primary.map(|obj| obj.get_position());
        let primary_mtx = primary.map(|obj| obj.get_transform_matrix());
        let secondary_pos = secondary.map(|obj| obj.get_position());
        self.do_fx_pos_with_view_in_world(
            primary_pos,
            primary_mtx.as_ref(),
            0.0,
            secondary_pos,
            0.0,
            view,
            world,
        );
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_pos_with_view_in_world(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
            world,
        );
    }
}

impl TracerFXNugget {
    fn spawn_tracer(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
    ) {
        self.spawn_tracer_in_world(primary, primary_speed, secondary, None);
    }

    fn spawn_tracer_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let (Some(primary), Some(secondary)) = (primary, secondary) else {
            return;
        };
        let speed = if self.speed == 0.0 {
            primary_speed
        } else {
            self.speed
        };
        let args = |current_frame: u32| {
            (
                [primary.x, primary.y, primary.z],
                [secondary.x, secondary.y, secondary.z],
                speed,
                self.length,
                self.width,
                [self.color.x, self.color.y, self.color.z],
                self.decay_at,
                current_frame,
            )
        };
        let Some(world) = world else {
            // No receiving client means no persistent tracer owner. Production
            // fails closed here rather than selecting an ambient world.
            return;
        };
        let args = args(world.logic_frame());
        let _ = spawn_tracer_drawable_like_cpp_in_world(
            world,
            &self.tracer_name,
            args.0,
            args.1,
            args.2,
            args.3,
            args.4,
            args.5,
            args.6,
            args.7,
        );
    }

    fn world_position_input(
        &self,
        primary: Option<&Coord3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.spawn_tracer_in_world(primary, primary_speed, secondary, world);
    }
}

#[derive(Debug, Clone)]
pub(super) struct RayEffectFXNugget {
    pub(super) template_name: String,
    pub(super) primary_offset: Vec3,
    pub(super) secondary_offset: Vec3,
}

impl Default for RayEffectFXNugget {
    fn default() -> Self {
        Self {
            template_name: String::new(),
            primary_offset: Vec3::ZERO,
            secondary_offset: Vec3::ZERO,
        }
    }
}

impl RayEffectFXNugget {
    fn create_ray_in_world(
        &self,
        primary: Option<&Coord3D>,
        secondary: Option<&Coord3D>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let (Some(primary), Some(secondary)) = (primary, secondary) else {
            return;
        };
        let source = *primary + self.primary_offset;
        let target = *secondary + self.secondary_offset;
        let start = [source.x, source.y, source.z];
        let end = [target.x, target.y, target.z];
        let Some(world) = world else {
            // No receiving client means no persistent ray owner. Production
            // fails closed here rather than selecting an ambient world.
            return;
        };
        let _ = create_ray_effect_by_template_in_world(
            world,
            start,
            end,
            &self.template_name,
        );
    }
}

impl FXNugget for RayEffectFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        self.create_ray_in_world(primary, secondary, None);
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        secondary: Option<&Coord3D>,
        _override_radius: f32,
        _view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.create_ray_in_world(primary, secondary, world);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let primary_pos = primary.map(|obj| obj.get_position());
        let primary_mtx = primary.map(|obj| obj.get_transform_matrix());
        let secondary_pos = secondary.map(|obj| obj.get_position());
        self.do_fx_pos_with_view_in_world(
            primary_pos,
            primary_mtx.as_ref(),
            0.0,
            secondary_pos,
            0.0,
            view,
            world,
        );
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        self.do_fx_pos_with_view_in_world(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
            world,
        );
    }
}

#[derive(Debug, Clone)]
pub(super) struct LightPulseFXNugget {
    pub(super) color: Vec3,
    pub(super) radius: f32,
    pub(super) bounding_circle_pct: f32,
    pub(super) increase_frames: u32,
    pub(super) decrease_frames: u32,
}

impl Default for LightPulseFXNugget {
    fn default() -> Self {
        Self {
            color: Vec3::ZERO,
            radius: 0.0,
            bounding_circle_pct: 0.0,
            increase_frames: 0,
            decrease_frames: 0,
        }
    }
}

impl LightPulseFXNugget {
    pub(super) fn pulse_at(&self, pos: &Coord3D, outer_radius: f32) -> DisplayLightPulse {
        DisplayLightPulse {
            pos: [pos.x, pos.y, pos.z],
            color: [self.color.x, self.color.y, self.color.z],
            inner_radius: 1.0,
            outer_radius,
            increase_frames: self.increase_frames,
            decay_frames: self.decrease_frames,
        }
    }
    /// C++ LightPulseFXNugget::doFXPos / doFXObj → TheDisplay->createLightPulse.
    /// Inner radius is always 1 (FXList.cpp:312/324).
    fn emit_pulse_on(&self, scene: &mut DisplayLightScene, pos: &Coord3D, outer_radius: f32) {
        let _ = create_display_light_pulse(scene, self.pulse_at(pos, outer_radius));
    }
}

impl FXNugget for LightPulseFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        // Receiving light scene is supplied via FxViewServices.
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        (view.create_light_pulse)(self.pulse_at(primary, self.radius));
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_with_view(primary, secondary, view);
        });
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let mut radius = self.radius;
        if self.bounding_circle_pct > 0.0 {
            radius =
                primary.get_geometry_info().get_bounding_circle_radius() * self.bounding_circle_pct;
        }
        (view.create_light_pulse)(self.pulse_at(primary.get_position(), radius));
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view);
        });
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        let mut radius = self.radius;
        if self.bounding_circle_pct > 0.0 {
            radius = primary.bounding_circle_radius * self.bounding_circle_pct;
        }
        (view.create_light_pulse)(self.pulse_at(&primary.position, radius));
    }
}

pub(super) fn to_view_shake(kind: CameraShakeType) -> ViewShakeKind {
    match kind {
        CameraShakeType::Subtle => ViewShakeKind::Subtle,
        CameraShakeType::Normal => ViewShakeKind::Normal,
        CameraShakeType::Strong => ViewShakeKind::Strong,
        CameraShakeType::Severe => ViewShakeKind::Severe,
        CameraShakeType::CineExtreme => ViewShakeKind::CineExtreme,
        CameraShakeType::CineInsane => ViewShakeKind::CineInsane,
    }
}

#[derive(Debug, Clone)]
pub(super) struct ViewShakeFXNugget {
    pub(super) shake_type: CameraShakeType,
}

impl Default for ViewShakeFXNugget {
    fn default() -> Self {
        Self {
            shake_type: CameraShakeType::Normal,
        }
    }
}

impl FXNugget for ViewShakeFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        if let Some(primary) = primary {
            (view.shake)(primary, to_view_shake(self.shake_type));
        }
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            primary.map(Object::get_position),
            None,
            0.0,
            secondary.map(Object::get_position),
            0.0,
            view,
        );
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
        );
    }
}

#[derive(Debug, Clone)]
pub(super) struct TerrainScorchFXNugget {
    pub(super) scorch: i32,
    pub(super) radius: f32,
}

impl Default for TerrainScorchFXNugget {
    fn default() -> Self {
        Self {
            scorch: -1,
            radius: 0.0,
        }
    }
}

impl FXNugget for TerrainScorchFXNugget {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        let Some(primary) = primary else {
            return;
        };
        // No presentation stream is reachable here; a RANDOM scorch needs the
        // view route (`do_fx_pos_with_view`) and is skipped fail-closed.
        if self.scorch < 0 {
            return;
        }
        let scorch_idx = self.scorch;
        // C++ TerrainScorchFXNugget::doFXPos calls only TheGameClient->addScorch.
        let _ = add_terrain_scorch([primary.x, primary.y, primary.z], self.radius, scorch_idx);
    }
    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        _matrix: Option<&Matrix3D>,
        _speed: f32,
        _secondary: Option<&Coord3D>,
        _radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let kind = resolve_scorch_type(&mut view.client_random.borrow_mut(), self.scorch);
        (view.add_scorch)([primary.x, primary.y, primary.z], self.radius, kind);
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            primary.map(Object::get_position),
            None,
            0.0,
            secondary.map(Object::get_position),
            0.0,
            view,
        );
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.do_fx_pos_with_view(
            Some(&primary.position),
            Some(&primary.transform),
            0.0,
            secondary.map(|pose| &pose.position),
            0.0,
            view,
        );
    }
}

/// FXList.cpp:42 Rotate_Vector uses the supplied basis directly. glam already
/// stores that same transform in columns; transposing it reverses the rotation.
pub(super) fn particle_fx_basis(matrix: &Matrix3D) -> Mat3 {
    Mat3::from_mat4(*matrix)
}

pub(super) struct ParticleSystemWrapper {
    pub(super) nugget: ParticleSystemFXNugget,
}

impl ParticleSystemWrapper {
    fn compute_obj_matrix(
        &self,
        position: Coord3D,
        transform: &Matrix3D,
        secondary_pos: Option<Coord3D>,
    ) -> Option<Mat3> {
        // C++ FXList.cpp:519-529 — ricochet uses attacker→victim only when
        // secondary is present; otherwise keep the primary object transform.
        if self.nugget.ricochet {
            if let Some(secondary_pos) = secondary_pos {
                let aiming_angle =
                    (position.y - secondary_pos.y).atan2(position.x - secondary_pos.x);
                let (s, c) = aiming_angle.sin_cos();
                return Some(Mat3::from_cols(
                    Vec3::new(c, s, 0.0),
                    Vec3::new(-s, c, 0.0),
                    Vec3::new(0.0, 0.0, 1.0),
                ));
            }
        }
        Some(particle_fx_basis(transform))
    }

    fn emit_particle_system(
        &self,
        primary_point: Vec3,
        mtx: Option<Mat3>,
        object_id: Option<u32>,
        override_radius: f32,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        #[cfg(test)]
        if let Ok(mut manager_guard) = get_particle_system_manager_mut() {
            if let Some(manager) = manager_guard.as_mut() {
                let mut fallback_rng = game_engine::common::random_value::RandomState::default();
                let rng = client_random.unwrap_or(&mut fallback_rng);
                let systems = if object_id.is_some() {
                    self.nugget
                        .do_fx_obj(primary_point, mtx.as_ref(), object_id, manager, rng)
                } else {
                    self.nugget.do_fx_pos(
                        primary_point,
                        mtx.as_ref(),
                        override_radius,
                        manager,
                        rng,
                    )
                };
                drop(systems);
                return;
            }
        }
        // C++ FXList.cpp:575-578, :582-627, :782-790: do not consume inline
        // placement RNG draws when no bridge world is bound or the template
        // name is empty / count <= 0 (so no particle system can be created).
        let target_world = world
            .cloned()
            .or_else(gamelogic::system::engine_stores::try_active_services);
        let Some(target_world) = target_world else {
            return;
        };
        if self.nugget.template_name.trim().is_empty() || self.nugget.count <= 0 {
            return;
        }
        let inline_draws = client_random.map(|rng| {
            self.nugget
                .sample_inline_draws(&mut |low, high| rng.next_real(low, high))
        });
        let _ = enqueue_bridge_particle_spawn(
            Some(&target_world),
            BridgeFxParticleSpawn {
                nugget: self.nugget.clone(),
                primary: primary_point,
                matrix: mtx,
                object_id,
                override_radius,
                inline_draws,
            },
        );
    }

    fn run_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        override_radius: f32,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let primary_point = Vec3::new(primary.x, primary.y, primary.z);
        let mtx = primary_mtx.map(particle_fx_basis);
        self.emit_particle_system(
            primary_point,
            mtx,
            None,
            override_radius,
            client_random,
            world,
        );
    }

    fn run_fx_obj(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let position = *primary.get_position();
        let primary_point = Vec3::new(position.x, position.y, position.z);
        let mtx = self.compute_obj_matrix(
            position,
            &primary.get_transform_matrix(),
            secondary.map(|s| *s.get_position()),
        );
        self.emit_particle_system(
            primary_point,
            mtx,
            Some(primary.get_id()),
            0.0,
            client_random,
            world,
        );
    }

    fn run_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        client_random: Option<&mut game_engine::common::random_value::RandomState>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let position = primary.position;
        let primary_point = Vec3::new(position.x, position.y, position.z);
        let mtx = self.compute_obj_matrix(
            position,
            &primary.transform,
            secondary.map(|s| s.position),
        );
        self.emit_particle_system(
            primary_point,
            mtx,
            Some(primary.id),
            0.0,
            client_random,
            world,
        );
    }
}

impl FXNugget for ParticleSystemWrapper {
    fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        self.run_fx_pos(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            None,
            None,
        );
    }

    fn do_fx_pos_with_view(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_pos(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        self.run_fx_obj(primary, secondary, None, None);
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_obj(
            primary,
            secondary,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.run_fx_obj_host(primary, secondary, None, None);
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        self.run_fx_obj_host(
            primary,
            secondary,
            Some(&mut view.client_random.borrow_mut()),
            None,
        );
    }

    fn do_fx_pos_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        matrix: Option<&Matrix3D>,
        speed: f32,
        secondary: Option<&Coord3D>,
        radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_pos(
                primary,
                matrix,
                speed,
                secondary,
                radius,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_obj(
                primary,
                secondary,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        with_legacy_fx_common(world, || {
            self.run_fx_obj_host(
                primary,
                secondary,
                Some(&mut view.client_random.borrow_mut()),
                world,
            );
        });
    }
}

/// C++ `obj->getDrawable()->getCurrentClientBonePositions`.
/// Prefers the live GameClient `BasicDrawable` W3D walk, then GameLogic
/// Drawable's draw-module walk (same C++ loop). Never the empty skeleton.
fn current_client_bone_positions(
    primary: &Object,
    bone_name: &str,
    start: i32,
    positions: &mut [Coord3D],
    transforms: &mut [Matrix3D],
    view: &mut FxViewServices<'_>,
) -> i32 {
    let max_bones = positions.len().min(transforms.len());
    let live = (view.bone_transforms)(primary.get_id(), bone_name, start, max_bones);
    if !live.is_empty() {
        let count = live.len().min(max_bones);
        for (i, matrix) in live.into_iter().take(count).enumerate() {
            positions[i] = Coord3D::new(matrix.w_axis.x, matrix.w_axis.y, matrix.w_axis.z);
            transforms[i] = matrix;
        }
        return count as i32;
    }
    let Some(drawable) = primary.get_drawable() else {
        return 0;
    };
    let Ok(draw) = drawable.read() else {
        return 0;
    };
    draw.get_current_client_bone_positions(bone_name, start, positions, transforms)
}

pub(super) struct FXListAtBonePosFXNugget {
    pub(super) fx_name: String,
    pub(super) bone_name: String,
    /// Parsed (C++ default true) but never read — always the bone world matrix.
    pub(super) orient_to_bone: bool,
}

impl Default for FXListAtBonePosFXNugget {
    fn default() -> Self {
        Self {
            fx_name: String::new(),
            bone_name: String::new(),
            orient_to_bone: true,
        }
    }
}

impl FXListAtBonePosFXNugget {
    pub(super) const MAX_BONE_POINTS: usize = 40;

    /// C++ `W3DModelDraw::getCurrentBonePositions`: `start==0` is the
    /// unadorned name only; `start>=1` walks `Name01`… until the first miss.
    pub(super) fn client_bone_name(prefix: &str, index: i32) -> String {
        if index <= 0 {
            prefix.to_string()
        } else {
            format!("{prefix}{index:02}")
        }
    }

    pub(super) fn client_bone_end_index(start: i32) -> i32 {
        if start <= 0 {
            0
        } else {
            Self::MAX_BONE_POINTS as i32
        }
    }

    /// C++ `FXListAtBonePosFXNugget::doFxAtBones` (FXList.cpp:711-728).
    fn do_fx_at_bones_in_world(
        &self,
        primary: &Object,
        start: i32,
        fx: &FXList,
        view: &mut FxViewServices<'_>,
        world_services: Option<&Arc<WorldServices>>,
    ) {
        if self.bone_name.is_empty() {
            return;
        }
        let mut positions = [Coord3D::ZERO; Self::MAX_BONE_POINTS];
        let mut transforms = [Matrix3D::IDENTITY; Self::MAX_BONE_POINTS];
        let count = current_client_bone_positions(
            primary,
            &self.bone_name,
            start,
            &mut positions,
            &mut transforms,
            view,
        );
        for i in 0..count as usize {
            // C++ convertBonePosToWorldPos: worldMtx = obj * boneMtx,
            // worldPos = obj.Transform_Vector(bonePos). bonePos is boneMtx translation.
            let world = primary.convert_bone_pos_to_world_pos(None, Some(&transforms[i]));
            let (_, _, world_pos) = world.to_scale_rotation_translation();
            let _ = self.orient_to_bone;
            if let Some(world_services) = world_services {
                if (view.position_visible)(Some(&world_pos)) {
                    fx.do_fx_pos_visible_with_view_in_world(
                        Some(&world_pos),
                        Some(&world),
                        0.0,
                        None,
                        0.0,
                        view,
                        Some(world_services),
                    );
                }
            } else {
                fx.do_fx_pos_with_view(Some(&world_pos), Some(&world), 0.0, None, 0.0, view);
            }
        }
    }

    fn do_fx_at_bones_host_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        start: i32,
        fx: &FXList,
        view: &mut FxViewServices<'_>,
        world_services: Option<&Arc<WorldServices>>,
    ) {
        if self.bone_name.is_empty() {
            return;
        }
        let live =
            (view.bone_transforms)(primary.id, &self.bone_name, start, Self::MAX_BONE_POINTS);
        for bone_mtx in live {
            let world = primary.transform * bone_mtx;
            let (_, _, world_pos) = world.to_scale_rotation_translation();
            let _ = self.orient_to_bone;
            if let Some(world_services) = world_services {
                if (view.position_visible)(Some(&world_pos)) {
                    fx.do_fx_pos_visible_with_view_in_world(
                        Some(&world_pos),
                        Some(&world),
                        0.0,
                        None,
                        0.0,
                        view,
                        Some(world_services),
                    );
                }
            } else {
                fx.do_fx_pos_with_view(Some(&world_pos), Some(&world), 0.0, None, 0.0, view);
            }
        }
    }
}

impl FXNugget for FXListAtBonePosFXNugget {
    fn do_fx_pos(
        &self,
        _primary: Option<&Coord3D>,
        _primary_mtx: Option<&Matrix3D>,
        _primary_speed: f32,
        _secondary: Option<&Coord3D>,
        _override_radius: f32,
    ) {
        log::debug!("FXListAtBonePos requires object form");
    }

    fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        with_tactical_fx_view_services(|view| self.do_fx_obj_with_view(primary, secondary, view));
    }

    fn do_fx_obj_with_view(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        // C++ doFXObj: unadorned name, then 01,02,… (FXList.cpp:682-686).
        self.do_fx_at_bones_in_world(primary, 0, &fx, view, None);
        self.do_fx_at_bones_in_world(primary, 1, &fx, view, None);
    }

    fn do_fx_obj_with_view_in_world(
        &self,
        primary: Option<&Object>,
        _secondary: Option<&Object>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(primary) = primary else {
            return;
        };
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_in_world(primary, 0, &fx, view, world);
        self.do_fx_at_bones_in_world(primary, 1, &fx, view, world);
    }

    fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view)
        });
    }

    fn do_fx_obj_host_with_view(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
    ) {
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_host_in_world(primary, 0, &fx, view, None);
        self.do_fx_at_bones_host_in_world(primary, 1, &fx, view, None);
    }

    fn do_fx_obj_host_with_view_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        _secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        let Some(fx) = (view.find_list)(&self.fx_name) else {
            return;
        };
        self.do_fx_at_bones_host_in_world(primary, 0, &fx, view, world);
        self.do_fx_at_bones_host_in_world(primary, 1, &fx, view, world);
    }
}
