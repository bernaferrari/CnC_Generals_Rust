/// Explicit synchronous retirement, invoked only after constructor/module
/// callbacks release their borrows. Implementations must never retain service
/// guards across the callback walk.
pub trait NativeDrawableRetirement {
    fn retire(
        &mut self,
        owner: &mut NativeDrawableOwner<'_>,
        selected: Option<DrawableId>,
    ) -> GameClientResult<()>;
}
impl NativeDrawableRetirement for crate::effects::particle_manager::ParticleSystemManager {
    fn retire(
        &mut self,
        owner: &mut NativeDrawableOwner<'_>,
        selected: Option<DrawableId>,
    ) -> GameClientResult<()> {
        match selected {
            Some(id) => owner.try_remove_for_map_attempt(id, Some(self)),
            None => owner.try_clear_for_map_attempt(Some(self)),
        }
    }
}
/// Existing application particle boundary, kept explicit until particle ownership
/// migrates. Acquires the service ONLY during retirement, never during callbacks.
pub struct NativeParticleRetirementService;
impl NativeDrawableRetirement for NativeParticleRetirementService {
    fn retire(
        &mut self,
        owner: &mut NativeDrawableOwner<'_>,
        selected: Option<DrawableId>,
    ) -> GameClientResult<()> {
        if !owner
            .drawables
            .native_particle_retirement_required(selected)?
        {
            return match selected {
                Some(id) => owner.try_remove_for_map_attempt(id, None),
                None => owner.try_clear_for_map_attempt(None),
            };
        }
        owner
            .drawables
            .retire_native_particles_with_services(selected, owner.particles)?;
        // W3DTankDraw/TruckDraw destructors may discover the existing particle
        // manager bridge. Its guard MUST be released before arbitrary module
        // Drop or ambient-stop callbacks execute. Native IDs are now retired,
        // so the ordinary no-manager preflight is authoritative again.
        match selected {
            Some(id) => owner.try_remove_for_map_attempt(id, None),
            None => owner.try_clear_for_map_attempt(None),
        }
    }
}

// One real CPU Drawable constructor shared by factory admission and presentation.
// Included in game_client so the existing owners and module kernels stay private.
/// Observed semantic constructor guards and the existing late presentation
/// startup are distinct policies until Main supplies every factory birth.
enum NativeConstructorAmbientPolicy {
    Observed(NativeDrawableBirthContext),
    PresentationStartup,
}

pub struct NativeDrawableOwner<'a> {
    auxiliary_identity: &'a std::sync::Arc<()>,
    drawables: &'a mut drawable_world::DrawableState,
    particles: &'a mut crate::effects::particle_manager::ParticleSystemManager,
    audio_device:
        Option<&'a std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>>,
    audio_instance: Option<&'a game_engine::common::audio::AudioInstance>,
}
impl NativeDrawableWorld {
    pub fn borrow_native(&mut self) -> NativeDrawableOwner<'_> {
        NativeDrawableOwner {
            auxiliary_identity: &self.auxiliary_identity,
            drawables: &mut self.state,
            particles: self
                .particles
                .as_mut()
                .expect("NativeDrawableWorld particle manager"),
            audio_device: None,
            audio_instance: None,
        }
    }

    /// Borrow a detached candidate world with the application manager that
    /// will own every ambient handle admitted by this candidate.
    pub fn borrow_native_with_audio<'a>(
        &'a mut self,
        audio_device: Option<
            &'a std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        >,
        audio_instance: Option<&'a game_engine::common::audio::AudioInstance>,
    ) -> NativeDrawableOwner<'a> {
        let mut owner = self.borrow_native();
        owner.audio_device = audio_device;
        owner.audio_instance = audio_instance;
        owner
    }
}
impl GameClient {
    /// Borrow this client's actual DrawableWorld for one synchronous native
    /// presentation operation.
    pub fn borrow_native_drawable_owner(&mut self) -> NativeDrawableOwner<'_> {
        self.drawables.borrow_native_with_audio(
            self.native_audio_device.as_ref(),
            Some(&self.native_audio_instance),
        )
    }
}
/// Signed Drawable color operations authored by a logic update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NativeDrawableColorWrite {
    Tint([f32; 3]),
    Flash {
        color: [f32; 3],
        decay_frames: u32,
        attack_frames: u32,
        sustain_frames: u32,
    },
}

impl NativeDrawableOwner<'_> {
    /// Whether this exact receiving owner has finished retiring its CPU
    /// Drawable world. Native renderer reset uses this as a preflight before
    /// dropping the parallel constructor receipts.
    pub fn has_live_drawable_world(&self) -> bool {
        !self.drawables.drawable_map.is_empty()
            || !self.drawables.native_drawable_order.is_empty()
            || !self.drawables.drawable_object_map.is_empty()
            || !self.drawables.presentation_direct_drawable_bindings.is_empty()
    }

    /// Immutable per-pass ray-pick geometry from this exact receiving
    /// gameplay Drawable roster. Objectless auxiliary drawables are omitted.
    pub fn translator_pick_drawables(
        &self,
    ) -> Vec<game_engine::common::message_stream::TranslatorPickDrawableFact> {
        let mut facts = Vec::new();
        for drawable_id in &self.drawables.native_drawable_order {
            let Some(drawable) = self.drawables.drawable_map.get(drawable_id) else {
                continue;
            };
            if !drawable.is_visible() {
                continue;
            }
            let Some(object_id) = drawable.get_object_id() else {
                continue;
            };
            if self.drawables.drawable_object_map.get(&object_id) != Some(drawable_id) {
                continue;
            }
            let (center, radius) = drawable.get_bounding_sphere();
            facts.push(
                game_engine::common::message_stream::TranslatorPickDrawableFact {
                    object_id,
                    center: [center.x, center.y, center.z],
                    radius: radius.max(1.0),
                },
            );
        }
        facts
    }

    /// Original receiving Drawable visitation includes objectless auxiliary nodes.
    pub fn visit_owned_ambient_audio_handles(
        &self,
        visit: &mut dyn FnMut(&std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>, u32),
    ) {
        let Some(device) = self.audio_device else { return };
        for id in &self.drawables.native_drawable_order {
            if let Some(handle) = self
                .drawables
                .drawable_map
                .get(id)
                .and_then(|draw| {
                    draw.as_any()
                        .downcast_ref::<crate::drawable::drawable::BasicDrawable>()
                })
                .and_then(|draw| draw.owned_ambient_audio_handle())
            {
                visit(device, handle);
            }
        }
    }

    /// Short loan of this same canonical owner for one synchronous render phase.
    pub fn reborrow(&mut self) -> NativeDrawableOwner<'_> {
        NativeDrawableOwner {
            auxiliary_identity: self.auxiliary_identity,
            drawables: &mut *self.drawables,
            particles: &mut *self.particles,
            audio_device: self.audio_device,
            audio_instance: self.audio_instance,
        }
    }
    pub fn particle_systems(&self) -> &crate::effects::particle_manager::ParticleSystemManager {
        self.particles
    }
    pub fn particle_systems_mut(
        &mut self,
    ) -> &mut crate::effects::particle_manager::ParticleSystemManager {
        self.particles
    }

    /// Query current-client W3D bones on this exact receiving Drawable owner.
    /// The short borrow ends before FX nugget callbacks can reenter the owner.
    pub fn current_client_bone_transforms(
        &self,
        object_id: u32,
        bone_name: &str,
        start: i32,
        max_bones: usize,
    ) -> Vec<glam::Mat4> {
        if max_bones == 0 || bone_name.is_empty() {
            return Vec::new();
        }
        let Some(drawable_id) = self.drawables.get_drawable_for_object(object_id) else {
            return Vec::new();
        };
        let Some(drawable) = self.drawables.find_drawable_by_id(drawable_id) else {
            return Vec::new();
        };
        let Some(basic) = drawable
            .as_any()
            .downcast_ref::<crate::drawable::BasicDrawable>()
        else {
            return Vec::new();
        };
        let mut positions = vec![crate::drawable::Vector3::zero(); max_bones];
        let mut transforms = vec![crate::drawable::Matrix4::identity(); max_bones];
        let count = basic.get_current_client_bone_positions(
            bone_name,
            start,
            &mut positions,
            &mut transforms,
        );
        transforms
            .into_iter()
            .take(count.max(0) as usize)
            .map(|transform| transform.to_glam())
            .collect()
    }

    /// Missing runtime binding does not imply that its actual CPU actor is
    /// absent (for example, the current Client load-postprocess clears keys).
    /// A broken inverse map also cannot masquerade as prebirth absence.
    pub fn has_object_drawable(&self, object: u32) -> bool {
        self.drawables.drawable_object_map.contains_key(&object)
            || self
                .drawables
                .drawable_map
                .values()
                .any(|drawable| drawable.get_object_id() == Some(object))
    }
    pub fn binding_key(
        &self,
        epoch: u64,
        object: u32,
    ) -> Option<PresentationDirectDrawableBindingKey> {
        self.direct_drawable_state(epoch, object).map(|state| state.binding_key)
    }

    pub fn direct_drawable_state(
        &self,
        epoch: u64,
        object: u32,
    ) -> Option<PresentationDirectDrawableState> {
        self.drawables
            .presentation_direct_drawable_state(epoch, object)
    }

    /// Drawable.cpp applies the chassis impulse once, before visiting Draw
    /// modules. It does not allocate locomotor state for a Drawable without it.
    pub fn apply_native_weapon_recoil(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        amount: f32,
        direction: f32,
        source_orientation: f32,
    ) {
        if amount == 0.0 || self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return;
        }
        let Some(loco) = self.drawables.drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::BasicDrawable>())
            .and_then(|drawable| drawable.loco_info.as_mut())
        else {
            return;
        };
        let angle = direction - source_orientation + std::f32::consts::PI;
        loco.acceleration_pitch_rate += amount * angle.cos();
        loco.acceleration_roll_rate += amount * angle.sin();
    }

    /// Apply an ambient operation to the Drawable that owns playback and
    /// writes the client snapshot.
    pub fn apply_ambient_change(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        change: crate::drawable::drawable::NativeAmbientChange<'_>,
        defer_start: bool,
        time_of_day: crate::system::TimeOfDay,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<(), String> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err("native ambient change has a stale Drawable binding".into());
        }
        let drawable = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::BasicDrawable>())
            .ok_or("native ambient change requires the receiving BasicDrawable")?;
        let mut mixer = self.audio_device.map(|device| {
            device.lock().map_err(|_| "receiving audio manager poisoned")
        }).transpose()?;
        drawable.apply_native_ambient_change(
            change,
            defer_start,
            time_of_day,
            mixer.as_deref_mut().zip(self.audio_instance),
            locality,
            policy,
        )
    }

    pub fn terrain_track_bindings_for_retirement(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
    ) -> GameClientResult<Vec<generals_presentation::draw::NativeTerrainTrackBinding>> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "terrain track retirement has a stale Drawable binding".into(),
            ));
        }
        Ok(self.drawables.drawable_map.get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::drawable::BasicDrawable>())
            .map_or_else(Vec::new, |drawable| drawable.receiving_track_bindings()))
    }

    pub fn bind_installed_model_track(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        module_tag: &str,
        installed_width: impl FnOnce() -> Option<f32>,
        terrain: &mut crate::terrain::terrain_visual::TerrainVisualImpl,
    ) -> GameClientResult<bool> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "track admission has a stale Drawable binding".into(),
            ));
        }
        let Some(drawable) = self.drawables.drawable_map.get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::drawable::BasicDrawable>())
        else {
            return Ok(false);
        };
        let mut installed_width = Some(installed_width);
        let bound = drawable.bind_receiving_track(module_tag, |texture| {
            let width = installed_width.take().and_then(|probe| probe())?;
            terrain.terrain_tracks_mut().bind_receiving_track(
                width,
                game_engine::map_object::MAP_XY_FACTOR,
                texture,
            )
        });
        Ok(bound.unwrap_or(false))
    }

    /// Read receiving logic only once an installed module owns a track to move.
    pub fn advance_installed_model_tracks<L>(
        &mut self,
        host_epoch: u64,
        object_id: u32,
        terrain: &mut crate::terrain::terrain_visual::TerrainVisualImpl,
        read_logic: impl FnOnce(PresentationDirectDrawableBindingKey) -> Option<L>,
        position: glam::Vec3,
        layer: generals_sim::pathfinding::PathfindLayerEnum,
        stealthed: bool,
        stamp: i32,
        gravity: f32,
        weight: f32,
    ) where
        L: std::ops::Deref<Target = gamelogic::terrain::TerrainLogic>,
    {
        let Some(key) = self.binding_key(host_epoch, object_id) else {
            return;
        };
        let Some(drawable) = self.drawables.drawable_map.get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::drawable::BasicDrawable>())
        else {
            return;
        };
        let mut read_logic = Some(read_logic);
        let mut logic = None;
        drawable.visit_receiving_tracks(|binding, shrouded| {
            if let Some(read_logic) = read_logic.take() {
                logic = read_logic(key);
            }
            if let Some(logic) = logic.as_deref() {
                terrain.apply_receiving_track_motion(
                    binding, logic, position, layer, stamp, shrouded || stealthed, gravity, weight,
                );
            }
        });
    }

    /// C++ Drawable.cpp applies the detail filter before constructing Draw
    /// modules. An omitted module cannot create state particles.
    /// Resolve once, validate the matching installed pose, then borrow its
    /// particle module. The drawable owner stays exclusive across both reads.
    pub fn skips_host_state_particles(
        &mut self,
        epoch: u64,
        object: u32,
        module_tag: &str,
        has_transition: bool,
        accepts: impl FnOnce(PresentationDirectDrawableBindingKey) -> bool,
    ) -> bool {
        let Some(key) = self.binding_key(epoch, object).filter(|&key| accepts(key)) else {
            return false;
        };
        let Some(drawable) = self.drawables.drawable_map.get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::drawable::BasicDrawable>())
        else {
            return false;
        };
        drawable.skips_host_state_particles(module_tag, has_transition)
    }

    pub fn receive_installed_state_particle_rows(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        module_tag: &str,
        state_index: u32,
        rows: Option<&[generals_presentation::draw::InstalledStateParticleRow]>,
        frame: u32,
    ) -> Result<bool, String> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err("native particle pose has a stale Drawable binding".into());
        }
        let drawable = self.drawables.drawable_map.get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<crate::drawable::drawable::BasicDrawable>())
            .ok_or("native particle pose has no receiving BasicDrawable")?;
        drawable.receive_installed_state_particle_rows(module_tag, state_index, rows, frame, self.particles)
    }
    /// Source OpenContain observes the actual receiving Drawable flags before
    /// redeployment, not the latest projected host condition snapshot.
    pub fn model_condition_bits(
        &self,
        key: PresentationDirectDrawableBindingKey,
    ) -> GameClientResult<u128> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native condition query has a stale binding".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get(&key.drawable_id)
            .and_then(|drawable| {
                drawable
                    .as_any()
                    .downcast_ref::<crate::drawable::drawable::BasicDrawable>()
            })
            .ok_or_else(|| {
                GameClientError::InvalidOperation(
                    "native condition query has no receiving BasicDrawable".into(),
                )
            })?;
        Ok(drawable.get_model_condition_flags().low_bits())
    }

    /// Read the actual Drawable flags after C++ getDrawModules' dirty flush.
    pub fn flush_supply_draw_conditions(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
    ) -> GameClientResult<u128> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native supply Drawable has a stale binding".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| {
                drawable
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
            })
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native supply Drawable missing".into())
            })?;
        drawable.get_draw_modules_mut();
        Ok(drawable.get_model_condition_flags().low_bits())
    }

    /// C++ W3DModelDraw::updateDrawModuleSupplyStatus sets the logical
    /// Drawable condition without flushing it to the installed RenderObj.
    pub fn set_supply_carrying(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        carrying: bool,
    ) -> GameClientResult<u128> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native supply Drawable has a stale binding".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| {
                drawable
                    .as_any_mut()
                    .downcast_mut::<crate::drawable::drawable::BasicDrawable>()
            })
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native supply Drawable missing".into())
            })?;
        let bit = game_engine::common::bit_flags::ModelConditionFlags::CARRYING;
        if carrying {
            drawable.set_model_condition_state(bit);
        } else {
            drawable.clear_model_condition_state(bit);
        }
        Ok(drawable.get_model_condition_flags().low_bits())
    }

    /// Adopt the empty-epoch Client Xfer association before a saved-load
    /// callback needs its installed RenderObj. Exactly one Object is observed;
    /// the ordinary update will retain this same binding on the next frame.
    pub fn adopt_restored_drawable_for_postprocess(
        &mut self,
        source: &PresentationDrawableSync,
        sync_ms: u32,
        mut observe: impl FnMut(PresentationDrawableMutation<'_>) -> GameClientResult<()>,
    ) -> GameClientResult<Option<PresentationDirectDrawableBindingKey>> {
        let Some(&id) = self.drawables.drawable_object_map.get(&source.object_id) else {
            return Ok(None);
        };
        let invalid = |reason: &str| GameClientError::InvalidOperation(reason.to_owned());
        let binding = self.drawables.presentation_direct_drawable_bindings.get(&id)
            .ok_or_else(|| invalid("saved Drawable has no receiving Xfer association"))?;
        let mut key = binding.binding_key;
        let drawable = self.drawables.drawable_map.get(&id)
            .and_then(|drawable| drawable.as_any().downcast_ref::<crate::drawable::drawable::BasicDrawable>())
            .ok_or_else(|| invalid("saved Drawable has no receiving BasicDrawable"))?;
        if source.host_epoch == 0
            || !binding.semantic_lifetime
            || key.object_id != source.object_id
            || key.drawable_id != id
            || drawable.get_object_id() != Some(source.object_id)
            || binding.visual_template_name != source.visual_template_name
            || !drawable.receiving_template_matches(match &source.module_admission {
                PresentationModuleAdmission::Authored(plan) => Some(plan),
                PresentationModuleAdmission::Compatibility => None,
            })
        {
            return Err(invalid("saved Drawable differs from the receiving template or Object"));
        }
        if key.host_epoch == source.host_epoch {
            return Ok(Some(key));
        }
        if key.host_epoch != 0 {
            return Err(invalid("saved Drawable belongs to a different receiving world"));
        }
        let transform = drawable.native_base_transform();
        let bits = drawable.get_model_condition_flags().low_bits();
        // The same replacement observations as normal Xfer adoption in
        // impl_update.rs, using restored Client condition flags and pose.
        observe(PresentationDrawableMutation::Destroyed {
            host_epoch: source.host_epoch,
            object_id: source.object_id,
            terrain_tracks: &[],
        })?;
        observe(PresentationDrawableMutation::Creating { source, initial_transform: transform, sync_ms })?;
        observe(PresentationDrawableMutation::TransformInstalled { source, transform })?;
        observe(PresentationDrawableMutation::ConditionsMarked { source, bits })?;
        key.host_epoch = source.host_epoch;
        self.drawables.presentation_direct_drawable_bindings.get_mut(&id)
            .expect("validated saved Drawable association").binding_key = key;
        Ok(Some(key))
    }

    /// Actual receiving Drawable::setInstanceMatrix; no Object pose restamping.
    pub fn set_instance_transform(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        transform: Option<Matrix4>,
    ) -> GameClientResult<()> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native instance receiver has a stale binding".into(),
            ));
        }
        let receiver = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native instance receiver missing".into())
            })?;
        receiver.set_instance_transform(transform.unwrap_or_else(Matrix4::identity));
        Ok(())
    }
    /// Immutable immediate draw-phase observation from the same actual owner.
    pub fn instance_transform(
        &self,
        key: PresentationDirectDrawableBindingKey,
    ) -> GameClientResult<Matrix4> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native instance query has a stale binding".into(),
            ));
        }
        self.drawables
            .drawable_map
            .get(&key.drawable_id)
            .map(|receiver| receiver.get_instance_transform())
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native instance receiver missing".into())
            })
    }

    /// Admit the simulation update on the installed Drawable before Client Update.
    pub fn write_emp_visual(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        instance_scale: f32,
        color: Option<NativeDrawableColorWrite>,
    ) -> GameClientResult<()> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native EMP visual write has a stale binding".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native EMP visual receiver missing".into())
            })?;
        drawable.set_instance_scale(instance_scale);
        match color {
            Some(NativeDrawableColorWrite::Tint([r, g, b])) => {
                drawable.color_tint(Some(Vector3::new(r, g, b)));
            }
            Some(NativeDrawableColorWrite::Flash {
                color: [r, g, b],
                decay_frames,
                attack_frames,
                sustain_frames,
            }) => drawable.color_flash_envelope(
                Some(Vector3::new(r, g, b)),
                decay_frames,
                attack_frames,
                sustain_frames,
            ),
            None => {}
        }
        Ok(())
    }

    /// The current C++ Drawable instance scale and color envelope, read without ticking it.
    pub fn observe_emp_visual(
        &self,
        key: PresentationDirectDrawableBindingKey,
    ) -> GameClientResult<(f32, [f32; 3])> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native EMP visual read has a stale binding".into(),
            ));
        }
        let drawable = self
            .drawables
            .drawable_map
            .get(&key.drawable_id)
            .and_then(|drawable| drawable.as_any().downcast_ref::<BasicDrawable>())
            .ok_or_else(|| {
                GameClientError::InvalidOperation("native EMP visual receiver missing".into())
            })?;
        let tint = drawable
            .tint_color_effect()
            .map_or([0.0; 3], |color| [color.x, color.y, color.z]);
        Ok((drawable.get_instance_scale(), tint))
    }

    /// Immediate original Body observation on the exact receiving native lifetime.
    /// Snapshot restamping does not call this operation.
    pub fn body_state_changed_with_audio(
        &mut self,
        key: PresentationDirectDrawableBindingKey,
        state: generals_sim::object::BodyDamageType,
        loading_map: bool,
        time_of_day: crate::system::TimeOfDay,
        audio: Option<&mut dyn crate::drawable::drawable::NativeAmbientAudio>,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> GameClientResult<()> {
        if self.binding_key(key.host_epoch, key.object_id) != Some(key) {
            return Err(GameClientError::InvalidOperation(
                "native Body visual receiver has a stale binding".into(),
            ));
        }
        let receiver = self
            .drawables
            .drawable_map
            .get_mut(&key.drawable_id)
            .and_then(|drawable| drawable.as_any_mut().downcast_mut::<BasicDrawable>())
            .ok_or_else(|| {
                GameClientError::InvalidOperation(
                    "native Body visual receiver is not its BasicDrawable".into(),
                )
            })?;
        receiver
            .preflight_native_ambient()
            .map_err(GameClientError::InvalidOperation)?;
        let audio = if loading_map {
            None
        } else {
            Some(audio.zip(self.audio_instance).ok_or_else(|| {
                GameClientError::InvalidOperation(
                    "native Body ambient transition requires its captured audio service".into(),
                )
            })?)
        };
        // Flags may invoke Draw modules. No AudioManager guard spans that walk.
        receiver.react_to_body_damage_state_change(state);
        if let Some((audio, instance)) = audio {
            audio
                .restart_ambient(receiver, state, time_of_day, instance, locality, policy)
                .map_err(GameClientError::InvalidOperation)?;
        }
        Ok(())
    }

    /// One factory birth, independent of GPU/presentation residency. Never prunes
    /// another actor. The caller supplies the original pre-placement pose.
    pub fn admit_semantic_drawable_with_content(
        &mut self,
        entry: PresentationDrawableSync,
        birth: NativeDrawableBirthContext,
        sync_ms: u32,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        policy: ReceivingDrawablePolicy,
        retirement: &mut dyn NativeDrawableRetirement,
        mut observe: impl FnMut(PresentationDrawableMutation<'_>) -> GameClientResult<()>,
    ) -> GameClientResult<PresentationDirectDrawableBindingKey> {
        if entry.module_admission.authored_template().is_none() {
            return Err(GameClientError::InvalidOperation(
                "semantic birth requires its admitted receiving template".into(),
            ));
        }
        self.admit_fresh_drawable(
            &entry,
            sync_ms,
            Some(content),
            Some(policy),
            true,
            NativeConstructorAmbientPolicy::Observed(birth),
            None,
            retirement,
            &mut observe,
        )
    }

    fn admit_fresh_drawable(
        &mut self,
        e: &PresentationDrawableSync,
        sync_ms: u32,
        mut content: Option<&mut game_engine::common::thing::module_factory::ModuleFactory>,
        policy: Option<ReceivingDrawablePolicy>,
        semantic_lifetime: bool,
        ambient: NativeConstructorAmbientPolicy,
        inherited_material_opacity: Option<f32>,
        retirement: &mut dyn NativeDrawableRetirement,
        observe: &mut impl FnMut(PresentationDrawableMutation<'_>) -> GameClientResult<()>,
    ) -> GameClientResult<PresentationDirectDrawableBindingKey> {
        self.particles
            .admit_effective_definitions()
            .map_err(|error| GameClientError::SubsystemError(error.to_string()))?;
        let constructor_audio_suppressed = matches!(
            &ambient,
            NativeConstructorAmbientPolicy::Observed(birth)
                if birth.loading_map || birth.in_load_game
        );
        let receiving_tod = if e.module_admission.authored_template().is_some() {
            match policy.and_then(|policy| policy.time_of_day) {
                Some(tod) => Some(tod),
                None if constructor_audio_suppressed => None,
                None => {
                    return Err(GameClientError::InvalidOperation(
                        "authored Drawable requires receiving time of day".into(),
                    ));
                }
            }
        } else {
            None
        };
        if self
            .drawables
            .drawable_object_map
            .contains_key(&e.object_id)
        {
            return Err(GameClientError::InvalidOperation(
                "fresh Drawable birth already has an Object association".into(),
            ));
        }
        if e.receiving_science_player.is_none()
            && GameClient::fresh_drawable_requires_science(e, policy)
        {
            return Err(GameClientError::InvalidOperation(
                "authored science Drawable requires its receiving local-player observation".into(),
            ));
        }
        let visual_template_name = GameClient::presentation_visual_template_name(e).to_string();
        let id = self.drawables.alloc_drawable_id();
        let mut drawable = BasicDrawable::new(id);
        drawable.admit_receiving_time_of_day(receiving_tod);
        if let Some(opacity) = inherited_material_opacity {
            drawable.set_second_material_pass_opacity(opacity);
        }
        if !visual_template_name.is_empty() {
            drawable.initialize_native_constructor_template(
                Some(visual_template_name.clone()),
                match &e.module_admission {
                    PresentationModuleAdmission::Authored(template) => Some(Arc::clone(template)),
                    PresentationModuleAdmission::Compatibility => None,
                },
            );
        }
        // Drawable.cpp338-344: registration precedes all module constructors.
        // Object binding is absent throughout construction and onObjectCreated.
        self.drawables.admit_native_drawable(id, Box::new(drawable));
        let result = (|| {
            let drawable = self
                .drawables
                .drawable_map
                .get_mut(&id)
                .and_then(|entry| entry.as_any_mut().downcast_mut::<BasicDrawable>())
                .ok_or_else(|| {
                    GameClientError::InvalidOperation(
                        "admitted Drawable missing or wrong concrete type".into(),
                    )
                })?;
            observe(PresentationDrawableMutation::Creating {
                source: e,
                initial_transform: drawable.native_base_transform(),
                sync_ms,
            })?;
            if let Some(admitted) = e.module_admission.authored_template() {
                let keys = content
                    .as_deref_mut()
                    .and_then(|owner| owner.receiving_name_keys_mut())
                    .ok_or_else(|| {
                        GameClientError::InvalidOperation(
                            "authored Drawable requires its receiving name-key owner".into(),
                        )
                    })?;
                let policy = policy.ok_or_else(|| {
                    GameClientError::InvalidOperation(
                        "authored Drawable requires receiving LOD policy".into(),
                    )
                })?;
                GameClient::initialize_receiving_drawable_modules_unbound(
                    drawable,
                    admitted,
                    keys,
                    policy,
                    e.draw_logic_frame,
                )?;
            } else {
                GameClient::attach_presentation_specialized_draw_modules(drawable, e);
            }
            match ambient {
                NativeConstructorAmbientPolicy::Observed(birth) => {
                    if birth.loading_map || birth.in_load_game {
                        // C++ suppresses constructor ambient audio for map and
                        // save/load construction. Do not acquire an owner or
                        // require presentation-only TOD/locality in this phase.
                    } else if let Some((audio_device, instance)) =
                        self.audio_device.zip(self.audio_instance)
                    {
                        let tod = receiving_tod.ok_or_else(|| {
                            GameClientError::InvalidOperation(
                                "bound receiving audio requires Drawable time of day".into(),
                            )
                        })?;
                        let locality = e.ambient_audio_locality.as_ref().ok_or_else(|| {
                            GameClientError::InvalidOperation(
                                "bound receiving audio requires per-object locality".into(),
                            )
                        })?;
                        let mut audio = audio_device.lock().map_err(|_| {
                            GameClientError::SubsystemError(
                                "receiving audio manager lock poisoned during Drawable construction".into(),
                            )
                        })?;
                        drawable
                            .finish_native_constructor_ambient_with_audio(
                                birth.loading_map,
                                birth.in_load_game,
                                tod,
                                &mut audio,
                                instance,
                                locality,
                            )
                            .map_err(GameClientError::InvalidOperation)?;
                    } else if let Some(tod) = receiving_tod {
                        drawable.finish_native_constructor_ambient_at(
                            birth.loading_map,
                            birth.in_load_game,
                            tod,
                        );
                    } else {
                        drawable.finish_native_constructor_ambient(
                            birth.loading_map,
                            birth.in_load_game,
                        );
                    }
                }
                NativeConstructorAmbientPolicy::PresentationStartup => {
                    // Keep the existing late presentation startup behavior.
                    // This is not a claim about an unobserved factory phase.
                    if self.audio_device.is_some()
                        && e.module_admission.authored_template().is_none()
                    {
                        // A compatibility visual has no receiving template
                        // from which to select ambient audio. It can still be
                        // drawn, but must not discover another world's audio.
                    } else if let Some((audio_device, instance)) =
                        self.audio_device.zip(self.audio_instance)
                    {
                        let tod = receiving_tod.ok_or_else(|| {
                            GameClientError::InvalidOperation(
                                "bound receiving audio requires Drawable time of day".into(),
                            )
                        })?;
                        let locality = e.ambient_audio_locality.as_ref().ok_or_else(|| {
                            GameClientError::InvalidOperation(
                                "bound receiving audio requires per-object locality".into(),
                            )
                        })?;
                        let mut audio = audio_device.lock().map_err(|_| {
                            GameClientError::SubsystemError(
                                "receiving audio manager lock poisoned during Drawable startup"
                                    .into(),
                            )
                        })?;
                        drawable
                            .start_ambient_sound_current_state_with_audio(
                                false, tod, &mut audio, instance, locality,
                            )
                            .map_err(GameClientError::InvalidOperation)?;
                    } else if let Some(tod) = receiving_tod {
                        drawable.start_ambient_sound_at(false, tod);
                    } else {
                        drawable.start_ambient_sound(false);
                    }
                }
            }
            // GameLogic::sendObjectCreated binds only after newDrawable returns.
            drawable.set_object_id(Some(e.object_id));
            for slot in drawable.get_draw_modules_mut() {
                if let Some(module) = slot.logic_module_mut() {
                    gamelogic::object::drawable::bind_native_draw_module_owner(
                        module,
                        e.object_id,
                        e.draw_indicator_color,
                    );
                    if let Some(science) = module.as_any_mut().downcast_mut::<W3DScienceModelDraw>()
                    {
                        science
                            .bind_receiving_science_player(e.receiving_science_player.as_deref())
                            .map_err(|error| {
                                GameClientError::InvalidOperation(format!(
                                    "receiving science binding: {error:?}"
                                ))
                            })?;
                    }
                    if let Some(beacon) = module
                        .as_any_mut()
                        .downcast_mut::<BeaconClientUpdateModule>()
                    {
                        beacon.bind_owner_id(e.object_id);
                    } else if let Some(sway) =
                        module.as_any_mut().downcast_mut::<SwayClientUpdateModule>()
                    {
                        sway.bind_owner_id(e.object_id);
                    } else if let Some(animated) = module
                        .as_any_mut()
                        .downcast_mut::<AnimatedParticleSysBoneClientUpdateModule>(
                    ) {
                        animated.bind_owner_id(e.object_id);
                    }
                }
            }
            drawable.set_position(Vector3::new(e.position[0], e.position[1], e.position[2]));
            observe(PresentationDrawableMutation::TransformInstalled {
                source: e,
                transform: drawable.native_base_transform(),
            })?;
            drawable.set_base_transform(Matrix4::rotation_y(e.orientation));
            observe(PresentationDrawableMutation::TransformInstalled {
                source: e,
                transform: drawable.native_base_transform(),
            })?;
            for mutation in GameClient::owned_terrain_draw_mutations(drawable, e) {
                observe(mutation)?;
            }
            GameClient::stamp_presentation_object_residual(drawable, e, !semantic_lifetime);
            observe(PresentationDrawableMutation::ConditionsMarked {
                source: e,
                bits: drawable.get_model_condition_flags().low_bits(),
            })?;
            let native_laser = GameClient::owned_laser_count(drawable) == 1;
            GameClient::bind_owned_laser_module(drawable, id);
            if native_laser {
                self.drawables.owned_laser_order.insert(0, id);
            }
            self.drawables.drawable_object_map.insert(e.object_id, id);
            let binding_key = PresentationDirectDrawableBindingKey {
                host_epoch: e.host_epoch,
                object_id: e.object_id,
                drawable_id: id,
                binding_generation: self.drawables.alloc_binding_generation(),
            };
            self.drawables.presentation_direct_drawable_bindings.insert(
                id,
                PresentationDirectDrawableBinding {
                    semantic_lifetime,
                    binding_key,
                    visual_template_name,
                },
            );
            Ok(binding_key)
        })();
        if let Err(constructor) = result.as_ref() {
            // The selected receiver still exists during retirement preflight.
            // Missing required services must never turn into primitive unlink.
            let cleanup = retirement.retire(self, Some(id));
            let renderer_cleanup = if !self.drawables.drawable_map.contains_key(&id) {
                observe(PresentationDrawableMutation::Destroyed {
                    host_epoch: e.host_epoch,
                    object_id: e.object_id,
                    terrain_tracks: &[],
                })
            } else {
                Ok(())
            };
            if cleanup.is_err() || renderer_cleanup.is_err() {
                return Err(GameClientError::SubsystemError(format!(
                    "Drawable constructor failed: {constructor}; receiver retirement: {}; renderer retirement: {}",
                    cleanup
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "completed".into()),
                    renderer_cleanup
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "completed".into()),
                )));
            }
        }
        result
    }
}

#[cfg(test)]
mod semantic_admission_tests {
    use super::*;
    use game_engine::common::ini::INILoadType;
    use game_engine::common::name_key_generator::NameKeyNamespace;
    use game_engine::common::thing::module::StaticGameLodLevel;
    use game_engine::common::thing::module_factory::ModuleFactory;
    use game_engine::common::thing::receiving_module_content::ReceivingModuleContent;
    use game_engine::common::thing::thing_template::{ObjectIniFields, ReceivingTemplateKind};

    fn content(
        rate: f32,
    ) -> (
        ModuleFactory,
        Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) {
        let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)
            .unwrap();
        crate::drawable::register_native_client_update_modules(&mut factory).unwrap();
        let source = format!("Draw = W3DTankDraw TankTag\nTreadAnimationRate = {rate}\nEnd\nEnd");
        let lines = source.lines().collect::<Vec<_>>();
        let fields = ObjectIniFields::capture_body(&lines, 0).0;
        let plan = ThingTemplate::new()
            .admit_named_receiving_module_source(
                "SemanticTank",
                &fields,
                INILoadType::Overwrite,
                ReceivingTemplateKind::Object,
                &mut factory,
            )
            .unwrap();
        (factory, Arc::new(plan))
    }
    fn content_with_ambient() -> (
        ReceivingModuleContent,
        Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) {
        let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
        gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)
            .unwrap();
        crate::drawable::register_native_client_update_modules(&mut factory).unwrap();
        let source = "Object SemanticTank\nSoundAmbient = MapAmbient\nDraw = W3DTankDraw TankTag\nTreadAnimationRate = 2.0\nEnd\nEnd";
        let mut content = ReceivingModuleContent::new(factory);
        content
            .load_ini_text(source, INILoadType::Overwrite)
            .unwrap();
        let plan = content.admitted_template("SemanticTank").unwrap();
        assert_eq!(
            plan.audio_event(
                game_engine::common::thing::thing_template::ThingTemplateAudioType::SoundAmbient
            )
            .unwrap()
            .get_event_name(),
            "MapAmbient"
        );
        (content, plan)
    }
    fn policy() -> ReceivingDrawablePolicy {
        ReceivingDrawablePolicy {
            time_of_day: Some(crate::system::TimeOfDay::Afternoon),
            use_draw_module_lod: true,
            static_game_lod: StaticGameLodLevel::High,
            use_tree_sway: true,
        }
    }
    #[test]
    fn map_loading_constructor_needs_no_tod_or_audio_submission() {
        crate::test_support::ensure_ambient_host();
        use game_engine::common::audio::audio_event_rts::{AC_LOOP, ST_GLOBAL};
        use game_engine::common::audio::{AudioEventInfo, AudioManager};

        let (mut catalog, plan) = content_with_ambient();
        let device = std::sync::Arc::new(std::sync::Mutex::new({
            let mut audio = AudioManager::new();
            audio.init();
            audio.register_audio_event_info(AudioEventInfo {
                audio_name: "MapAmbient".into(),
                sounds: vec!["map_ambient_sample".into()],
                type_field: ST_GLOBAL,
                control: AC_LOOP,
                loop_count: 0,
                ..Default::default()
            });
            audio
        }));
        let mut world = NativeDrawableWorld::new();
        let instance = game_engine::common::audio::AudioInstance::default();
        let mut owner = world.borrow_native_with_audio(Some(&device), Some(&instance));
        let key = owner
            .admit_semantic_drawable_with_content(
                entry(52, plan),
                NativeDrawableBirthContext {
                    loading_map: true,
                    in_load_game: false,
                },
                0,
                catalog.module_factory_mut(),
                ReceivingDrawablePolicy {
                    time_of_day: None,
                    ..policy()
                },
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .expect("map-load constructor does not need presentation TOD/locality");
        drop(owner);
        let draw = world
            .state
            .drawable_map
            .get(&key.drawable_id)
            .unwrap()
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .unwrap();
        // Ambient enable flags are module-private; map-load leaves the event inactive.
        assert!(!draw.ambient_sound_is_active());
        assert_eq!(
            device
                .lock()
                .unwrap()
                .pending_play_request_count_for("MapAmbient"),
            0
        );
    }
    fn entry(
        id: u32,
        plan: Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) -> PresentationDrawableSync {
        let mut entry = super::tests::presentation_drawable_sync_for_test(
            id,
            5,
            "SemanticTank",
            false,
            false,
            [0.0; 3],
            0.0,
        );
        entry.module_admission = PresentationModuleAdmission::Authored(plan);
        entry
    }
    fn rate(client: &mut GameClient, id: DrawableId) -> f32 {
        client
            .drawables
            .drawable_map
            .get_mut(&id)
            .unwrap()
            .as_any_mut()
            .downcast_mut::<BasicDrawable>()
            .unwrap()
            .get_draw_modules_mut()[0]
            .logic_module_mut()
            .unwrap()
            .get_module_data()
            .as_any()
            .downcast_ref::<W3DTankDrawModuleData>()
            .unwrap()
            .tread_animation_rate
    }
    #[test]
    fn owned_tree_registration_uses_each_drawables_first_nonzero_ground_pose() {
        use generals_presentation::draw::TerrainTreeAddRequest;

        crate::test_support::ensure_ambient_host();
        let prepare = |model: &str, texture: &str| {
            let mut factory = ModuleFactory::new_receiving(NameKeyNamespace::new());
            gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)
                .unwrap();
            let ini = format!(
                "Draw = W3DTreeDraw TreeTag\nModelName = {model}\nTextureName = {texture}\nEnd\nEnd"
            );
            let lines = ini.lines().collect::<Vec<_>>();
            let fields = ObjectIniFields::capture_body(&lines, 0).0;
            let plan = ThingTemplate::new()
                .admit_named_receiving_module_source(
                    "SemanticTree",
                    &fields,
                    INILoadType::Overwrite,
                    ReceivingTemplateKind::Object,
                    &mut factory,
                )
                .unwrap();
            let mut source = entry(42, Arc::new(plan));
            source.template_name = "SemanticTree".into();
            source.resident = true;
            (factory, source)
        };
        let sync = |client: &mut GameClient, factory: &mut ModuleFactory, source| {
            let mut trees: Vec<TerrainTreeAddRequest> = Vec::new();
            client
                .sync_presentation_drawables_observed_with_content(
                    [source],
                    0,
                    factory,
                    policy(),
                    |event| {
                        if let PresentationDrawableMutation::TerrainTreeAdded { source, request } =
                            event
                        {
                            assert_eq!(source.object_id, 42);
                            trees.push(request);
                        }
                    },
                )
                .unwrap();
            trees
        };

        let (mut catalog, mut source) = prepare("PTDogwodHI1", "PTDogwod01.tga");
        let (mut peer_catalog, mut peer_source) = prepare("PTDogwodHI2", "PTDogwod02.tga");
        let mut client = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        source.position = [0.0, 12.0, 0.0];
        assert!(sync(&mut client, &mut catalog, source.clone()).is_empty());
        let drawable_id = client.get_drawable_for_object(42).unwrap();
        client
            .drawables
            .drawable_map
            .get_mut(&drawable_id)
            .unwrap()
            .set_instance_scale(1.5);

        peer_source.position = [21.0, 13.0, 7.0];
        peer_source.orientation = -0.75;
        let fresh = sync(&mut peer, &mut peer_catalog, peer_source.clone());
        source.position = [0.0, 12.0, 4.0];
        source.orientation = 0.375;
        let retained = sync(&mut client, &mut catalog, source.clone());

        assert_eq!((retained.len(), fresh.len()), (1, 1));
        let retained = &retained[0];
        let fresh = &fresh[0];
        assert_eq!(retained.drawable_id, drawable_id.0);
        assert_eq!(retained.drawable_id, fresh.drawable_id);
        assert_eq!(retained.position, glam::Vec3::new(0.0, 4.0, 12.0));
        assert_eq!(fresh.position, glam::Vec3::new(21.0, 7.0, 13.0));
        assert_eq!((retained.angle, retained.scale), (0.375, 1.5));
        assert_eq!((fresh.angle, fresh.scale), (-0.75, 1.0));
        assert_eq!(retained.parameters.model_name.as_str(), "PTDogwodHI1");
        assert_eq!(retained.parameters.texture_name.as_str(), "PTDogwod01.tga");
        assert_eq!(fresh.parameters.model_name.as_str(), "PTDogwodHI2");
        assert_eq!(fresh.parameters.texture_name.as_str(), "PTDogwod02.tga");

        source.position = [27.0, 14.0, 6.0];
        peer_source.position = [18.0, 17.0, 5.0];
        assert!(sync(&mut client, &mut catalog, source).is_empty());
        assert!(sync(&mut peer, &mut peer_catalog, peer_source).is_empty());
    }

    #[test]
    fn semantic_cpu_birth_preserves_same_id_peers_order_and_nonresident_lifetime() {
        crate::test_support::ensure_ambient_host();
        let (mut catalog, plan) = content(2.0);
        let (mut peer_catalog, peer_plan) = content(7.0);
        let mut client = GameClient::new().unwrap();
        let mut peer = GameClient::new().unwrap();
        let child = client
            .split_frame_snow_and_drawable_owner()
            .2
            .admit_semantic_drawable_with_content(
                entry(77, Arc::clone(&plan)),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let parent = client
            .split_frame_snow_and_drawable_owner()
            .2
            .admit_semantic_drawable_with_content(
                entry(42, Arc::clone(&plan)),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let peer_parent = peer
            .split_frame_snow_and_drawable_owner()
            .2
            .admit_semantic_drawable_with_content(
                entry(42, peer_plan),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut peer_catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        assert_ne!(parent.drawable_id.0, parent.object_id);
        assert!((rate(&mut client, parent.drawable_id) - 2.0 / 30.0).abs() < 0.00001);
        assert!((rate(&mut peer, peer_parent.drawable_id) - 7.0 / 30.0).abs() < 0.00001);
        assert_eq!(
            client.drawables.native_drawable_order,
            vec![parent.drawable_id, child.drawable_id]
        );
        assert_eq!(
            peer.drawables.native_drawable_order,
            vec![peer_parent.drawable_id]
        );
        assert_eq!(client.get_drawable_for_object(77), Some(child.drawable_id));
        assert_eq!(client.get_drawable_for_object(42), Some(parent.drawable_id));
        assert_eq!(
            client
                .sync_presentation_drawables(std::iter::empty())
                .unwrap(),
            (0, 0, 0)
        );
        assert_eq!(client.get_drawable_for_object(42), Some(parent.drawable_id));
        assert_eq!(
            client
                .sync_presentation_drawables_observed_with_content(
                    [entry(42, plan)],
                    0,
                    &mut catalog,
                    policy(),
                    |_| {},
                )
                .unwrap(),
            (0, 1, 0)
        );
        assert_eq!(client.get_drawable_for_object(77), Some(child.drawable_id));
        assert_eq!(
            peer.get_drawable_for_object(42),
            Some(peer_parent.drawable_id)
        );
    }
    #[test]
    fn direct_assist_laser_follows_parent_but_keeps_its_original_end() {
        crate::test_support::ensure_ambient_host();
        let (mut factory, parent_plan) = content(2.0);
        let source = "Draw = W3DLaserDraw BeamTag\nInnerBeamWidth = 4\nEnd\nClientUpdate = LaserUpdate LaserTag\nEnd\nEnd";
        let lines = source.lines().collect::<Vec<_>>();
        let fields = ObjectIniFields::capture_body(&lines, 0).0;
        let laser_plan = ThingTemplate::new()
            .admit_named_receiving_module_source(
                "AssistLaser",
                &fields,
                INILoadType::Overwrite,
                ReceivingTemplateKind::Object,
                &mut factory,
            )
            .unwrap();
        let mut client = GameClient::new().unwrap();
        let mut parent = entry(42, parent_plan);
        parent.position = [10.0, 14.0, 18.0];
        let mut laser = entry(77, Arc::new(laser_plan));
        laser.template_name = "AssistLaser".into();
        let mut owner = client.borrow_native_drawable_owner();
        let mut admit = |source| {
            owner.admit_semantic_drawable_with_content(
                source,
                NativeDrawableBirthContext { loading_map: false, in_load_game: false },
                10,
                &mut factory,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            ).unwrap()
        };
        let parent = admit(parent);
        let laser = admit(laser);
        let fixed_end = glam::Vec3::new(80.0, 28.0, 24.0);
        let mut random = game_engine::common::random_value::RandomState::default();
        assert!(owner.initialize_direct_assist_laser(
            laser,
            generals_presentation::laser_update::LaserObjectObservation {
                position: glam::Vec3::new(10.0, 18.0, 14.0),
                drawable: Some(parent.drawable_id.0),
                visible_to_local_player: true,
            },
            fixed_end,
            10,
            &mut random,
        ).unwrap());

        let geometry = |client: &mut GameClient| {
            let lines = client.owned_laser_geometry(laser.drawable_id, &|_| Ok(1.0), &mut |_, _| None)
                .unwrap();
            let point = |position: game_engine::common::system::geometry::Coord3D| {
                glam::Vec3::new(position.x, position.y, position.z)
            };
            (point(lines.first().unwrap().start), point(lines.last().unwrap().end))
        };
        assert_eq!(geometry(&mut client), (glam::Vec3::new(10.0, 18.0, 14.0), fixed_end));
        client.drawables.drawable_map.get_mut(&parent.drawable_id).unwrap()
            .set_position(crate::drawable::Vector3::new(20.0, 15.0, 19.0));
        client.borrow_native_drawable_owner().advance_direct_assist_lasers(11, &mut random).unwrap();
        assert_eq!(geometry(&mut client), (glam::Vec3::new(20.0, 19.0, 15.0), fixed_end));
    }

    #[test]
    fn detached_cpu_owner_admits_without_client_or_gpu_and_rejects_duplicate_binding() {
        crate::test_support::ensure_ambient_host();
        let (mut catalog, plan) = content(2.0);
        let mut world = NativeDrawableWorld::new();
        let key = world
            .borrow_native()
            .admit_semantic_drawable_with_content(
                entry(42, Arc::clone(&plan)),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        assert_eq!(world.borrow_native().binding_key(5, 42), Some(key));
        assert!(
            world
                .borrow_native()
                .admit_semantic_drawable_with_content(
                    entry(42, plan),
                    NativeDrawableBirthContext {
                        loading_map: false,
                        in_load_game: false
                    },
                    0,
                    &mut catalog,
                    policy(),
                    &mut NativeParticleRetirementService,
                    |_| Ok(()),
                )
                .is_err()
        );
        assert_eq!(world.native_drawable_order, vec![key.drawable_id]);
        assert_eq!(world.drawable_map.len(), 1);
    }
    #[test]
    fn failed_constructor_removes_registered_receiver_without_pruning_peer() {
        crate::test_support::ensure_ambient_host();
        let (mut catalog, plan) = content(2.0);
        let mut world = NativeDrawableWorld::new();
        let peer = world
            .borrow_native()
            .admit_semantic_drawable_with_content(
                entry(77, Arc::clone(&plan)),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let mut wrong_content = ModuleFactory::new();
        let mut phases = Vec::new();
        assert!(
            world
                .borrow_native()
                .admit_semantic_drawable_with_content(
                    entry(42, plan),
                    NativeDrawableBirthContext {
                        loading_map: false,
                        in_load_game: false
                    },
                    0,
                    &mut wrong_content,
                    policy(),
                    &mut NativeParticleRetirementService,
                    |event| {
                        match event {
                            PresentationDrawableMutation::Creating { .. } => {
                                phases.push("registered-before-construction")
                            }
                            PresentationDrawableMutation::Destroyed { .. } => {
                                phases.push("retired-failed-receiver")
                            }
                            _ => {}
                        };
                        Ok(())
                    },
                )
                .is_err()
        );
        assert_eq!(
            phases,
            vec!["registered-before-construction", "retired-failed-receiver"]
        );
        assert_eq!(world.native_drawable_order, vec![peer.drawable_id]);
        assert_eq!(world.drawable_map.len(), 1);
        assert_eq!(world.borrow_native().binding_key(5, 42), None);
    }
    #[test]
    fn constructor_error_cannot_primitive_unlink_when_retirement_rejects() {
        crate::test_support::ensure_ambient_host();
        struct Reject;
        impl NativeDrawableRetirement for Reject {
            fn retire(
                &mut self,
                _: &mut NativeDrawableOwner<'_>,
                _: Option<DrawableId>,
            ) -> GameClientResult<()> {
                Err(GameClientError::SubsystemError(
                    "receiving retirement unavailable".into(),
                ))
            }
        }
        let (mut catalog, plan) = content(2.0);
        let mut world = NativeDrawableWorld::new();
        let peer = world
            .borrow_native()
            .admit_semantic_drawable_with_content(
                entry(77, Arc::clone(&plan)),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let mut destroyed = false;
        let result = world.borrow_native().admit_semantic_drawable_with_content(
            entry(42, plan),
            NativeDrawableBirthContext {
                loading_map: false,
                in_load_game: false,
            },
            0,
            &mut catalog,
            policy(),
            &mut Reject,
            |event| {
                if matches!(event, PresentationDrawableMutation::Destroyed { .. }) {
                    destroyed = true;
                }
                Err(GameClientError::SubsystemError(
                    "actual checked observer rejected Creating".into(),
                ))
            },
        );
        assert!(result.is_err());
        assert!(
            !destroyed,
            "renderer retirement cannot be announced before real receiver retirement"
        );
        assert_eq!(
            world.drawable_map.len(),
            2,
            "failed preflight preserves selected receiver for explicit retry"
        );
        assert!(world.drawable_map.contains_key(&peer.drawable_id));
        NativeParticleRetirementService
            .retire(&mut world.borrow_native(), None)
            .unwrap();
        assert!(world.drawable_map.is_empty());
    }
    #[test]
    fn native_early_body_flags_precede_audio_and_loading_map_needs_no_audio_receiver() {
        crate::test_support::ensure_ambient_host();
        use crate::system::TimeOfDay;
        use game_engine::common::audio::AudioSubmissionLocality;
        use generals_sim::object::BodyDamageType;
        struct Audio(Vec<(BodyDamageType, TimeOfDay)>);
        impl crate::drawable::drawable::NativeAmbientAudio for Audio {
            fn restart_ambient(
                &mut self,
                drawable: &mut BasicDrawable,
                state: BodyDamageType,
                tod: TimeOfDay,
                _: &game_engine::common::audio::AudioInstance,
                _: &AudioSubmissionLocality,
                _policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
            ) -> Result<(), String> {
                let bit = if state == BodyDamageType::Damaged {
                    game_engine::common::bit_flags::ModelConditionFlags::DAMAGED
                } else {
                    game_engine::common::bit_flags::ModelConditionFlags::REALLYDAMAGED
                };
                assert!(
                    drawable.get_model_condition_flags().test(bit as usize),
                    "model flags precede ambient service admission"
                );
                self.0.push((state, tod));
                Ok(())
            }
        }
        // Actual local AudioManager supplies only immutable locality policy;
        // its public resolver implementation is not required by this receiver.
        struct Players;
        impl game_engine::common::audio::AudioLocalityResolver for Players {
            fn get_local_player_index(&self) -> Option<i32> {
                Some(0)
            }
            fn is_player_active(&self, _: i32) -> bool {
                true
            }
            fn player_exists(&self, _: i32) -> bool {
                true
            }
            fn has_default_team(&self, _: i32) -> bool {
                true
            }
            fn get_relationship_to_local_team(
                &self,
                _: i32,
                _: i32,
            ) -> game_engine::common::audio::AudioLocalityRelationship {
                game_engine::common::audio::AudioLocalityRelationship::Allies
            }
        }
        let (mut catalog, plan) = content(2.0);
        let mut client = GameClient::new().unwrap();
        let key = client
            .split_frame_snow_and_drawable_owner()
            .2
            .admit_semantic_drawable_with_content(
                entry(77, plan),
                NativeDrawableBirthContext {
                    loading_map: true,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let locality = AudioSubmissionLocality::from_resolver(0, &Players);
        client
            .split_frame_snow_and_drawable_owner()
            .2
            .body_state_changed_with_audio(
                key,
                BodyDamageType::Damaged,
                true,
                TimeOfDay::Night,
                None,
                &locality,
                &Default::default(),
            )
            .unwrap();
        let mut audio = Audio(Vec::new());
        client
            .split_frame_snow_and_drawable_owner()
            .2
            .body_state_changed_with_audio(
                key,
                BodyDamageType::ReallyDamaged,
                false,
                TimeOfDay::Morning,
                Some(&mut audio),
                &locality,
                &Default::default(),
            )
            .unwrap();
        assert_eq!(
            audio.0,
            vec![(BodyDamageType::ReallyDamaged, TimeOfDay::Morning)]
        );
        assert!(
            client
                .split_frame_snow_and_drawable_owner()
                .2
                .body_state_changed_with_audio(
                    key,
                    BodyDamageType::Rubble,
                    false,
                    TimeOfDay::Night,
                    None,
                    &locality,
                    &game_engine::common::audio::script_policy::ScriptAudioPolicy::default(),
                )
                .is_err()
        );
    }
    #[test]
    fn actual_native_instance_owner_keeps_base_and_same_id_peer_independent() {
        crate::test_support::ensure_ambient_host();
        let (mut catalog, plan) = content(2.);
        let (mut other_catalog, other_plan) = content(4.);
        let mut world = NativeDrawableWorld::new();
        let mut peer = NativeDrawableWorld::new();
        let mut incoming = entry(42, plan);
        incoming.orientation = 0.7;
        incoming.position = [10., 20., 30.];
        let key = world
            .borrow_native()
            .admit_semantic_drawable_with_content(
                incoming,
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let other = peer
            .borrow_native()
            .admit_semantic_drawable_with_content(
                entry(42, other_plan),
                NativeDrawableBirthContext {
                    loading_map: false,
                    in_load_game: false,
                },
                0,
                &mut other_catalog,
                policy(),
                &mut NativeParticleRetirementService,
                |_| Ok(()),
            )
            .unwrap();
        let base = world
            .drawable_map
            .get(&key.drawable_id)
            .unwrap()
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .unwrap()
            .native_base_transform();
        let sway = Matrix4::rotation_z(0.2);
        world
            .borrow_native()
            .set_instance_transform(key, Some(sway))
            .unwrap();
        assert_eq!(world.borrow_native().instance_transform(key).unwrap(), sway);
        assert_eq!(
            peer.borrow_native().instance_transform(other).unwrap(),
            Matrix4::identity()
        );
        let actual = world
            .drawable_map
            .get(&key.drawable_id)
            .unwrap()
            .as_any()
            .downcast_ref::<BasicDrawable>()
            .unwrap();
        assert_eq!(actual.native_base_transform(), base);
        assert_eq!(actual.get_transform(), base.mul(&sway));
        drop(peer);
        let mut stale = key;
        stale.binding_generation += 1;
        assert!(
            world
                .borrow_native()
                .set_instance_transform(stale, None)
                .is_err()
        );
        assert_eq!(world.borrow_native().instance_transform(key).unwrap(), sway);
        world
            .borrow_native()
            .set_instance_transform(key, None)
            .unwrap();
        assert_eq!(
            world.borrow_native().instance_transform(key).unwrap(),
            Matrix4::identity()
        );
    }
}

impl GameClient {
    fn fresh_drawable_requires_science(
        e: &PresentationDrawableSync,
        policy: Option<ReceivingDrawablePolicy>,
    ) -> bool {
        e.module_admission
            .authored_template()
            .is_some_and(|template| {
                template.draw_modules().iter().any(|entry| {
                    let data = entry.data.read();
                    !policy.is_some_and(|policy| {
                        policy.use_draw_module_lod
                            && (data.get_minimum_required_game_lod() as i32)
                                > (policy.static_game_lod as i32)
                    }) && data
                        .as_any()
                        .downcast_ref::<W3DScienceModelDrawModuleData>()
                        .is_some_and(|data| {
                            data.required_science != game_engine::common::rts::SCIENCE_INVALID
                        })
                })
            })
    }
}

impl NativeDrawableOwner<'_> {
    pub fn collect_projected_decal_items(
        &self,
        use_shadow_decals: bool,
    ) -> Vec<crate::effects::decals::DecalRenderItem> {
        self.drawables
            .projected_decals
            .manager
            .collect_render_items_with_policy(use_shadow_decals)
    }

    pub fn allocate_authored_projected_radius(
        &mut self,
        info: &crate::radius_decal::ShadowTypeInfo,
    ) -> Option<crate::radius_decal::ShadowHandle> {
        self.drawables.projected_decals.manager.add_decal(info)
    }

    /// RadiusDecal is a client resource and does not require an Object→Drawable
    /// association (constructor and objectless use are both original cases).
    pub fn allocate_projected_radius(
        &mut self,
        texture: &str,
        radius: f32,
        position: [f32; 3],
        color: u32,
        opacity: f32,
    ) -> Option<crate::radius_decal::ShadowHandle> {
        crate::radius_decal::enqueue_delivery_decal_argb_with_owner(
            &mut self.drawables.projected_decals.manager,
            texture,
            radius,
            position[0],
            position[1],
            position[2],
            color,
            opacity,
        )
    }
}

impl GameClient {
    /// Freeze the receiving client's radius handles and this frame's terrain decals.
    pub fn collect_native_radius_render_items(
        &mut self,
        live: impl IntoIterator<Item = crate::radius_decal::LiveTerrainDecalSpec>,
    ) -> Vec<crate::effects::decals::DecalRenderItem> {
        if self.drawables.available() {
            let manager = &mut self.drawables.projected_decals.manager;
            manager.cleanup();
            self.radius_snapshot = manager.collect_render_items_with_policy(false);
        }
        let mut items = self.radius_snapshot.clone();
        // C++ W3DProjectedShadowManager::addDecal inserts new decals ahead of the
        // first existing entry with the same texture, or at the head of m_decalList.
        for item in live
            .into_iter()
            .filter_map(crate::radius_decal::LiveTerrainDecalSpec::into_render_item)
        {
            let insert_at = items
                .iter()
                .position(|existing| existing.texture_name.eq_ignore_ascii_case(&item.texture_name))
                .unwrap_or(0);
            items.insert(insert_at, item);
        }
        items
    }
}
