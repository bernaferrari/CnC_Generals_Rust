//! Lexical access to the actual installed Draw owner during a view build.
use super::*;
#[cfg(feature = "game_client")]
use crate::game_logic::NativeFactoryDrawableSource;
use crate::game_logic::{NativeSlaveSource, NativeViewEffects};
use crate::graphics::render_pipeline::native_pose_loan::NativeInstalledPoseLoan;
use crate::presentation_frame::camera::build::SlaveCameraSample;

#[cfg(feature = "game_client")]
use crate::read_or_recover;

#[cfg(feature = "game_client")]
struct NativeMapRankUi<'a> {
    callback: &'a mut dyn FnMut(game_engine::common::message_stream::ReceivingRankScienceUi) -> Result<(), String>,
    text: std::sync::Arc<std::sync::RwLock<game_client::game_text::GameText>>,
}

#[cfg(feature = "game_client")]
pub(super) struct NativeRendererViewEffects<'a> {
    poses: NativeInstalledPoseLoan<'a>,
    graphics: &'a mut GraphicsSystem,
    drawables: game_client::core::game_client::NativeDrawableOwner<'a>,
    policy: game_client::core::game_client::ReceivingDrawablePolicy,
    retirement: &'a mut dyn game_client::core::game_client::NativeDrawableRetirement,
    host_epoch: u64,
    local_player_id: u32,
    map_rank_ui: Option<NativeMapRankUi<'a>>,
    /// Enhanced motion stamps each tread edge with its vehicle's load.
    enhanced_motion: bool,
    /// When running on `SimWorker`, `native_terrain` remains owned by Main for
    /// rendering between ticks; track-mark retirements are queued here and
    /// replayed in order on Main once the tick lands.
    deferred_track_retirements: Option<Vec<generals_presentation::draw::NativeTerrainTrackBinding>>,
}
#[cfg(feature = "game_client")]
impl<'a> NativeRendererViewEffects<'a> {
    pub(super) fn new(
        mut poses: NativeInstalledPoseLoan<'a>,
        graphics: &'a mut GraphicsSystem,
        drawables: game_client::core::game_client::NativeDrawableOwner<'a>,
        host_epoch: u64,
        local_player_id: u32,
        policy: game_client::core::game_client::ReceivingDrawablePolicy,
        retirement: &'a mut dyn game_client::core::game_client::NativeDrawableRetirement,
    ) -> Self {
        poses.bind_native_prop_epoch(host_epoch);
        Self {
            poses,
            graphics,
            drawables,
            policy,
            retirement,
            host_epoch,
            map_rank_ui: None,
            local_player_id,
            enhanced_motion: false,
            deferred_track_retirements: None,
        }
    }

    /// Defer terrain-track retirements onto a replay queue (used only while
    /// `SimWorker` executes without borrowing Main's `native_terrain`).
    pub(super) fn with_deferred_track_retirements(&mut self) {
        self.deferred_track_retirements = Some(Vec::new());
    }

    pub(super) fn take_deferred_track_retirements(
        &mut self,
    ) -> Vec<generals_presentation::draw::NativeTerrainTrackBinding> {
        self.deferred_track_retirements
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// A catch-up step still holds the same pose loan.
    pub(super) fn set_animation_sync_ms(&mut self, millis: u32) {
        self.poses.set_animation_sync_ms(millis);
    }

    /// Bind the driving world's motion rules (Classic keeps authored tracks).
    pub(super) fn set_motion_rules(&mut self, rules: generals_sim::world_rules::MotionRules) {
        self.enhanced_motion = rules.enhanced();
    }
    pub(super) fn with_map_rank_ui(
        &mut self,
        callback: &'a mut dyn FnMut(game_engine::common::message_stream::ReceivingRankScienceUi) -> Result<(), String>,
        text: std::sync::Arc<std::sync::RwLock<game_client::game_text::GameText>>,
    ) {
        self.map_rank_ui = Some(NativeMapRankUi { callback, text });
    }

    pub(super) fn admit_map_particle_definitions(
        &mut self,
        sources: &[String],
    ) -> Result<(), String> {
        self.drawables
            .particle_systems_mut()
            .admit_map_definition_overlays(sources)
    }
    fn create_auxiliary_drawable(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<game_client::core::game_client::NativeAuxiliaryReceipt, String> {
        if source.epoch != self.host_epoch {
            return Err("auxiliary Drawable source epoch mismatch".into());
        }
        let poses = &mut self.poses;
        let graphics = &mut *self.graphics;
        let sync = poses.current_animation_sync_ms();
        self.drawables
            .create_auxiliary_drawable_with_locality(
                std::sync::Arc::clone(&source.template),
                content,
                source.scale,
                self.policy,
                source.birth,
                source.frame,
                sync,
                Some(&source.ambient_audio_locality),
                |mutation| admit_auxiliary_mutation(poses, graphics, source, mutation),
            )
            .map_err(|error| error.to_string())
    }

    fn retire_auxiliary_drawable(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
    ) -> Result<(), String> {
        if source.epoch != self.host_epoch {
            return Err("auxiliary Drawable source epoch mismatch".into());
        }
        let poses = &mut self.poses;
        let graphics = &mut *self.graphics;
        self.drawables
            .retire_auxiliary_drawable(receipt, |mutation| {
                admit_auxiliary_mutation(poses, graphics, source, mutation)
            })
            .map_err(|error| error.to_string())
    }

    /// Original map placement creates, poses and retires a client Drawable
    /// while the receiving terrain retains the actual W3DTreeDraw record.
    pub(super) fn place_optimized_map_tree(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        position: [f32; 3],
        angle: f32,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        rng: &mut game_engine::common::random_value::RandomState,
    ) -> Result<(), String> {
        let receipt = self.create_auxiliary_drawable(source, content)?;
        let assets = self.poses.tree_assets();
        let mut random = super::native_frame_receiver::ReceivingTreeRandom(rng);
        let poses = &mut self.poses;
        let graphics = &mut *self.graphics;
        let posed = self
            .drawables
            .position_auxiliary_terrain_tree(
                &receipt,
                position,
                angle,
                |mutation| admit_auxiliary_mutation(poses, graphics, source, mutation),
                |request| {
                    if let Some(assets) = &assets {
                        NativeInstalledPoseLoan::admit_tree_with_assets(
                            terrain, request, assets, &mut random,
                        );
                    }
                },
            )
            .map_err(|error| error.to_string());
        let retired = self.retire_auxiliary_drawable(source, &receipt);
        posed.and(retired)
    }

    pub(super) fn discard_map_attempt(&mut self) -> Result<(), String> {
        self.retirement
            .retire(&mut self.drawables, None)
            .map_err(|error| error.to_string())?;
        self.poses.clear_world();
        Ok(())
    }
    pub(super) fn admit_restored_object_drawables(
        &mut self,
        world: &mut crate::game_logic::GameLogic,
        archive: Option<&crate::save_load::snapshot::GameClientArchive>,
    ) -> Result<(), String> {
        if !world.native_drawable_birth_context().in_load_game {
            return Err(
                "native snapshot Drawable reconstruction requires the driving saved-load guard"
                    .into(),
            );
        }
        self.admit_lighting_policy(world);
        // Retain prepared terrain and pending map audio. Only the superseded
        // base-map native object world is retired, using its actual services.
        self.retirement
            .retire(&mut self.drawables, None)
            .map_err(|error| error.to_string())?;
        self.poses.clear_world();
        if let Some(archive) = archive {
            self.drawables.begin_archive_restore(archive);
        }
        // Match this port's existing restore.rs object-construction order.
        // Original archive visitation order is a separate persistence obligation.
        let mut ids: Vec<_> = world.host_objects().registered_keys().copied().collect();
        ids.sort_unstable_by_key(|id| id.0);
        for id in ids {
            world
                .admit_factory_drawable_with_effects(
                    id,
                    &mut crate::game_logic::ScriptPresentationEffects {
                        view: Some(self),
                        ..Default::default()
},
                )
                .map_err(|error| error.to_string())?;
        }
        world
            .restore_jet_lockon_drawables_with_effects(
                &mut crate::game_logic::ScriptPresentationEffects {
                    view: Some(self),
                    ..Default::default()
},
            )
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn adopt_saved_supply_warehouse_drawables(
        &mut self,
        world: &crate::game_logic::GameLogic,
    ) -> Result<(), String> {
        use game_client::core::GameClientError;
        for id in world.restored_supply_warehouse_ids() {
            let source = world.current_native_factory_drawable_source(
                id, self.host_epoch, self.local_player_id,
            )?;
            let poses = &mut self.poses;
            let graphics = &mut *self.graphics;
            let sync_ms = poses.current_animation_sync_ms();
            if let Some(key) = self.drawables.adopt_restored_drawable_for_postprocess(
                &source.drawable, sync_ms, |event| {
                    poses.receive_native_factory_mutation(event, &source.render, graphics)
                        .map_err(GameClientError::SubsystemError)
                },
            ).map_err(|error| error.to_string())?
            {
                poses.admit_binding(&source.render.identity, key).map_err(str::to_owned)?;
            }
        }
        Ok(())
    }

    fn retire_object_drawable(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        terrain: Option<&mut game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) -> Result<(), String> {
        let Some(key) = self
            .drawables
            .binding_key(self.host_epoch, identity.object_id())
        else {
            if self.drawables.has_object_drawable(identity.object_id())
                || self.poses.has_drawable_lifetime(identity.object_id())
            {
                return Err("native physical retirement has an existing receiver without its current Client binding".into());
            }
            // Genuine prebirth absence has neither an actual CPU association
            // nor a constructor lifetime. Never invent a key to delete it.
            return Ok(());
        };
        self.poses
            .validate_object_retirement(identity, key)
            .map_err(str::to_owned)?;
        let tracks = self.drawables.terrain_track_bindings_for_retirement(key)
            .map_err(|error| error.to_string())?;
        let defer_tracks = terrain.is_none() && self.deferred_track_retirements.is_some();
        if !tracks.is_empty()
            && !defer_tracks
            && !terrain.as_deref().is_some_and(|terrain| {
                tracks.iter().all(|binding| terrain.receives_terrain_track(binding))
            })
        {
            return Err("physical Drawable retirement requires its bound track terrain".into());
        }
        let cpu = self
            .retirement
            .retire(&mut self.drawables, Some(key.drawable_id));
        let draw = if self
            .drawables
            .binding_key(self.host_epoch, identity.object_id())
            .is_none()
        {
            if let Some(terrain) = terrain {
                for binding in &tracks {
                    let retired = terrain.retire_terrain_track(binding);
                    debug_assert!(retired, "preflight validated this exact receiving terrain binding");
                }
            } else if let Some(deferred) = self.deferred_track_retirements.as_mut() {
                deferred.extend(tracks.iter().cloned());
            }
            self.poses
                .retire_object_after_client(identity, key)
                .map_err(str::to_owned)
        } else {
            Ok(())
        };
        match (cpu, draw) {
            (Ok(()), Ok(())) => Ok(()),
            (cpu, draw) => Err(format!(
                "native physical retirement CPU: {}; Draw: {}",
                cpu.err()
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "completed".into()),
                draw.err().unwrap_or_else(|| "completed".into())
            )),
        }
    }
    /// Explicit receiving native boundary for the canonical early HP callback.
    /// Its caller supplies the session TOD/map gate and captured audio service.
    pub(super) fn react_owned_body_state(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        state: generals_sim::object::BodyDamageType,
        loading_map: bool,
        time_of_day: Option<game_client::system::TimeOfDay>,
        audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        policy: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<bool, String> {
        let Some(key) = self
            .drawables
            .binding_key(self.host_epoch, identity.object_id())
        else {
            if self.drawables.has_object_drawable(identity.object_id())
                || self.poses.has_drawable_lifetime(identity.object_id())
            {
                return Err("native Body visual receiver lost its installed binding".into());
            }
            return Ok(false); // CPP Object::getDrawable == NULL before birth.
        };
        // Existing pure validation checks constructor identity and full binding;
        // it performs no retirement or object/registry mutation.
        self.poses
            .validate_object_retirement(identity, key)
            .map_err(str::to_owned)?;
        let time_of_day = time_of_day.ok_or_else(|| {
            "native Body visual receiver requires receiving time of day".to_owned()
        })?;
        self.drawables
            .body_state_changed_with_audio(
                key,
                state,
                loading_map,
                time_of_day,
                audio,
                locality,
                policy,
            )
            .map_err(|error| error.to_string())?;
        Ok(true)
    }

    pub(super) fn admit_lighting_policy(&mut self, world: &crate::game_logic::GameLogic) {
        self.policy.use_draw_module_lod = world.lighting_rules().use_draw_module_lod;
        self.policy.use_tree_sway = world.lighting_rules().use_tree_sway;
        self.policy.time_of_day = world.native_lighting_time_of_day();
    }
    fn update_owned_track_geometry(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        object: &crate::game_logic::Object,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        logic: &std::sync::RwLock<gamelogic::terrain::TerrainLogic>,
        force_cap: bool,
    ) {
        let position = object.get_position();
        let poses = &self.poses;
        self.drawables.advance_installed_model_tracks(
            self.host_epoch,
            identity.object_id(),
            terrain,
            |key| {
                poses.validate_object_retirement(identity, key).ok()?;
                Some(read_or_recover(logic))
            },
            Vec3::new(position.x, position.z, position.y),
            generals_sim::pathfinding::PathfindLayerEnum::from_u32(u32::from(object.motion.pathfind_layer)),
            force_cap || object.status.stealthed,
            self.poses.current_animation_sync_ms() as i32,
            object.gravity_per_tick_squared(),
            if self.enhanced_motion { tread_load(object) } else { 1.0 },
        );
    }
    pub(super) fn on_level_start(
        &mut self,
        world: &crate::game_logic::GameLogic,
    ) -> Result<(), String> {
        let tod = self
            .policy
            .time_of_day
            .ok_or_else(|| "native level start requires receiving time of day".to_owned())?;
        self.drawables
            .on_level_start_with_audio_at(tod, |object_id| {
                let source = object_id
                    .and_then(|id| world.host_object(crate::game_logic::ObjectId(id)))
                    .and_then(|object| object.owner_player_id)
                    .map(|id| id as i32)
                    .unwrap_or(-1);
                world.receiving_audio_locality_for_player(source)
            })
            .map_err(|error| error.to_string())
    }
}
#[cfg(feature = "game_client")]
impl NativeViewEffects for NativeRendererViewEffects<'_> {
    fn has_current_drawable(&self, identity: &crate::assets::LiveDrawPlaybackIdentity) -> bool {
        self.current_drawable_binding(identity).is_some()
    }

    fn current_drawable_binding(
        &self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
    ) -> Option<game_client::core::PresentationDirectDrawableBindingKey> {
        self.drawables
            .binding_key(self.host_epoch, identity.object_id())
            .filter(|&key| self.poses.matches_object_drawable_binding(identity, key))
    }

    fn initialize_assist_laser(
        &mut self,
        seed: crate::game_logic::NativeAssistLaser,
        random: &mut game_engine::common::random_value::RandomState,
    ) -> Result<bool, String> {
        use generals_presentation::laser_update::LaserObjectObservation;

        let Some(key) = self.current_drawable_binding(&seed.owner) else {
            return Ok(false);
        };
        let cpp = |pos: glam::Vec3| glam::Vec3::new(pos.x, pos.z, pos.y);
        let parent = LaserObjectObservation {
            position: cpp(seed.parent_position),
            drawable: self.current_drawable_binding(&seed.parent).map(|key| key.drawable_id.0),
            visible_to_local_player: seed.visible,
        };
        self.drawables.initialize_direct_assist_laser(
            key, parent, cpp(seed.fixed_end), seed.frame, random,
        )
    }

    fn apply_drawable_ambient(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        change: game_client::drawable::drawable::NativeAmbientChange<'_>,
        defer_start: bool,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        mix: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
    ) -> Result<bool, String> {
        let object_id = identity.object_id();
        let Some(key) = self.drawables.binding_key(self.host_epoch, object_id) else {
            return if self.drawables.has_object_drawable(object_id) {
                Err("ambient change has no current native Drawable binding".into())
            } else {
                Ok(false)
            };
        };
        self.poses.validate_object_retirement(identity, key)?;
        let time_of_day = self
            .policy
            .time_of_day
            .ok_or("native ambient change requires receiving time of day")?;
        self.drawables
            .apply_ambient_change(key, change, defer_start, time_of_day, locality, mix)?;
        Ok(true)
    }

    fn admission_rank_text(&mut self, key: &str) -> Result<String, String> {
        let ui = self.map_rank_ui.as_mut().ok_or("native map rank action has no receiving GameText")?;
        let mut text = ui.text.write().map_err(|error| format!("receiving GameText lock poisoned: {error}"))?;
        Ok(text.fetch_owned(key))
    }

    fn admission_rank_event(
        &mut self,
        event: game_engine::common::message_stream::ReceivingRankScienceUi,
    ) -> Result<(), String> {
        let ui = self.map_rank_ui.as_mut().ok_or("native map rank action has no receiving ControlBar")?;
        (ui.callback)(event)
    }

    fn visit_owned_ambient_audio_handles(
        &self,
        visit: &mut dyn FnMut(&std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>, u32),
    ) {
        self.drawables.visit_owned_ambient_audio_handles(visit);
    }

    fn create_jet_lockon(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<game_client::core::game_client::NativeAuxiliaryReceipt, String> {
        self.create_auxiliary_drawable(source, content)
    }
    fn position_jet_lockon(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
        position: [f32; 3],
        orientation: Option<f32>,
    ) -> Result<(), String> {
        if source.epoch != self.host_epoch {
            return Err("lock-on source epoch mismatch".into());
        }
        let poses = &mut self.poses;
        let graphics = &mut *self.graphics;
        self.drawables
            .position_auxiliary_drawable(receipt, position, orientation, |mutation| {
                admit_auxiliary_mutation(poses, graphics, source, mutation)
            })
            .map_err(|error| error.to_string())
    }
    fn set_jet_lockon_scene_flags(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
        hidden: bool,
        shroud_object: Option<u32>,
    ) -> Result<(), String> {
        if source.epoch != self.host_epoch {
            return Err("lock-on visibility source epoch mismatch".into());
        }
        self.drawables
            .set_auxiliary_scene_flags(receipt, hidden, shroud_object)
            .map_err(|error| error.to_string())
    }
    fn retire_jet_lockon(
        &mut self,
        source: &crate::game_logic::NativeAuxiliarySource,
        receipt: &game_client::core::game_client::NativeAuxiliaryReceipt,
    ) -> Result<(), String> {
        self.retire_auxiliary_drawable(source, receipt)
    }

    fn spawn_tracer(
        &mut self,
        template: &game_engine::common::thing::ThingTemplate,
        request: &game_client::fx_list::FxTracerRequest<'_>,
    ) -> Result<(), String> {
        self.drawables
            .create_owned_tracer(template, request)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    fn create_ray(
        &mut self,
        template: &game_engine::common::thing::ThingTemplate,
        request: &game_client::fx_list::FxRayRequest<'_>,
    ) -> Result<(), String> {
        self.drawables
            .create_owned_ray(template, request.primary, request.secondary)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    fn create_light_pulse(
        &mut self,
        pulse: game_client::fx_list::DisplayLightPulse,
    ) -> Result<bool, String> {
        Ok(self.drawables.create_light_pulse(pulse))
    }

    fn particle_systems_mut(
        &mut self,
    ) -> Option<&mut game_client::effects::particle_manager::ParticleSystemManager> {
        Some(self.drawables.particle_systems_mut())
    }

    fn current_client_bone_transforms(
        &mut self,
        source: &NativeSlaveSource,
        bone_name: &str,
        start: i32,
        max_bones: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, source.identity.object_id())
            .ok_or_else(|| {
                "native FX bone query has no matching receiving Drawable binding".to_owned()
            })?;
        self.poses
            .sample_current_client_bone_transforms(
                source,
                key,
                bone_name,
                start,
                max_bones,
                self.graphics,
            )
            .map_err(|error| format!("native FX bone query unavailable: {error:?}"))
    }

    fn begin_detonation_draw(
        &mut self,
        source: &NativeSlaveSource,
        pre_physics_pose: Option<glam::Mat4>,
        has_fx: bool,
        recoil: f32,
        direction: f32,
        source_orientation: f32,
    ) -> Option<crate::game_logic::NativeDetonationFx> {
        let drawable = self.drawables.direct_drawable_state(self.host_epoch, source.identity.object_id())?;
        self.poses.validate_object_retirement(&source.identity, drawable.binding_key).ok()?;
        self.drawables.apply_native_weapon_recoil(
            drawable.binding_key, recoil, direction, source_orientation,
        );
        self.poses.begin_detonation_draw(source, drawable, pre_physics_pose, has_fx, self.graphics)
            .ok()
            .flatten()
    }

    fn finish_detonation_draw(&mut self, source: &NativeSlaveSource, fx: crate::game_logic::NativeDetonationFx) {
        if let Some(key) = self.drawables.binding_key(self.host_epoch, source.identity.object_id()) {
            self.poses.finish_detonation_draw(&source.identity, key, fx);
        }
    }

    fn skips_host_state_particles(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        module_tag: &str,
        has_transition: bool,
    ) -> bool {
        // This is a read of the current actor binding. Module retirement
        // checks walk every installed pose and belong to teardown only.
        let poses = &self.poses;
        self.drawables.skips_host_state_particles(
            self.host_epoch,
            identity.object_id(),
            module_tag,
            has_transition,
            |key| poses.matches_object_drawable_binding(identity, key),
        )
    }

    fn update_drawable_supply_status(
        &mut self,
        source: &crate::game_logic::NativeSlaveSource,
        draw_plan: Option<&generals_presentation::supply_draw::SupplyDrawPlan>,
        global_data: &parking_lot::RwLock<game_engine::common::global_data::GlobalData>,
        maximum: i32,
        current: i32,
    ) -> bool {
        let Some(key) = self.drawables.binding_key(self.host_epoch, source.identity.object_id()) else {
            return false;
        };
        if self.poses.validate_object_retirement(&source.identity, key).is_err() {
            return false;
        }
        // Drawable.cpp:4668 consumes preceding dirt before the broadcast.
        let Ok(previous) = self.drawables.flush_supply_draw_conditions(key) else {
            return false;
        };
        self.poses.mark_receiving_drawable_conditions(source, previous, self.graphics);
        self.poses.consume_native_camera_conditions(
            crate::game_logic::ObjectId(source.identity.object_id()),
            self.graphics,
        );
        let Ok(bits) = self.drawables.set_supply_carrying(key, current > 0) else {
            return false;
        };
        if bits != previous {
            self.poses.mark_receiving_drawable_conditions(source, bits, self.graphics);
        }
        let drawables = &mut self.drawables;
        if let Some(draw_plan) = draw_plan
            && let Err(error) = self.poses.receive_supply_status(
            source,
            key,
            draw_plan,
            global_data,
            maximum,
            current,
            bits,
            self.graphics,
            || {
                drawables
                    .flush_supply_draw_conditions(key)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            },
        ) {
            log::debug!("Supply Draw update unavailable for {}: {error}", source.template_name);
        }
        true
    }

    fn drawable_model_condition_bits(
        &mut self,
        source: &NativeSlaveSource,
    ) -> Result<Option<u128>, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, source.identity.object_id())
            .ok_or_else(|| "native condition query has no receiving Drawable binding".to_owned())?;
        self.poses
            .validate_object_retirement(&source.identity, key)
            .map_err(str::to_owned)?;
        self.drawables
            .model_condition_bits(key)
            .map(Some)
            .map_err(|error| error.to_string())
    }
    fn drawable_instance_transform(
        &mut self,
        source: &NativeSlaveSource,
    ) -> Result<Option<glam::Mat4>, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, source.identity.object_id())
            .ok_or_else(|| "native instance query has no receiving Drawable".to_owned())?;
        self.poses
            .validate_object_retirement(&source.identity, key)
            .map_err(str::to_owned)?;
        self.drawables
            .instance_transform(key)
            .map(|matrix| Some(matrix.into()))
            .map_err(|error| error.to_string())
    }
    fn set_drawable_instance_transform(
        &mut self,
        source: &NativeSlaveSource,
        matrix: Option<glam::Mat4>,
    ) -> Result<bool, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, source.identity.object_id())
            .ok_or_else(|| "native instance mutation has no receiving Drawable".to_owned())?;
        self.poses
            .validate_object_retirement(&source.identity, key)
            .map_err(str::to_owned)?;
        self.drawables
            .set_instance_transform(key, matrix.map(game_client::drawable::Matrix4::from))
            .map_err(|error| error.to_string())?;
        Ok(true)
    }

    fn write_emp_drawable_visual(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        instance_scale: f32,
        color: Option<game_client::core::game_client::NativeDrawableColorWrite>,
    ) -> Result<bool, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, identity.object_id())
            .ok_or_else(|| "native EMP visual write has no receiving Drawable".to_owned())?;
        self.poses
            .validate_object_retirement(identity, key)
            .map_err(str::to_owned)?;
        self.drawables
            .write_emp_visual(key, instance_scale, color)
            .map_err(|error| error.to_string())?;
        Ok(true)
    }

    fn accepts_emp_sparks(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        template: &str,
    ) -> bool {
        let Some(key) = self.drawables.binding_key(self.host_epoch, identity.object_id()) else {
            return false;
        };
        if self.poses.validate_object_retirement(identity, key).is_err() {
            return false;
        }
        let particles = self.drawables.particle_systems_mut();
        particles.admit_effective_definitions().is_ok()
            && particles.find_template(template).is_some()
    }

    fn pristine_client_bone_transforms(
        &mut self,
        source: &NativeSlaveSource,
        bone_name: &str,
        start: i32,
        max_bones: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        let key = self
            .drawables
            .binding_key(self.host_epoch, source.identity.object_id())
            .ok_or_else(|| {
                "native pristine bone query has no matching receiving Drawable binding".to_owned()
            })?;
        self.poses
            .sample_pristine_client_bone_transforms(
                source,
                key,
                bone_name,
                start,
                max_bones,
                self.graphics,
            )
            .map_err(|error| format!("native pristine bone query unavailable: {error:?}"))
    }

    fn projected_radius_allocator(
        &mut self,
    ) -> Option<&mut dyn crate::game_logic::NativeProjectedRadiusAllocator> {
        Some(&mut self.drawables)
    }

    fn body_visual_changed(
        &mut self,
        change: &crate::game_logic::NativeBodyVisualChange,
        audio: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
    ) -> Result<bool, String> {
        self.react_owned_body_state(
            &change.identity,
            change.state,
            change.loading_map,
            change.time_of_day,
            audio,
            &change.locality,
            &change.audio_policy,
        )
    }
    fn local_player_id(&self) -> u32 {
        self.local_player_id
    }
    fn retire_physical_object_drawable(
        &mut self,
        source: &crate::game_logic::NativeObjectRetirement<'_>,
    ) -> Result<(), String> {
        self.retire_physical_object_drawable_with_terrain(source, None)
    }
    fn retire_physical_object_drawable_with_terrain(
        &mut self,
        source: &crate::game_logic::NativeObjectRetirement<'_>,
        terrain: Option<&mut game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) -> Result<(), String> {
        let id = source.object.id;
        if source.identity.object_id() != id.0
            || source.live_objects.contains_key(&id)
            || source.live_objects.ordered_ids().contains(&id)
        {
            return Err(
                "physical Drawable retirement requires an unregistered owned Object".into(),
            );
        }
        self.retire_object_drawable(&source.identity, terrain)
    }
    fn on_owned_track_position_installed(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        object: &crate::game_logic::Object,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        logic: &std::sync::RwLock<gamelogic::terrain::TerrainLogic>,
    ) {
        self.update_owned_track_geometry(identity, object, terrain, logic, false);
    }
    fn on_owned_track_drawable_hidden(
        &mut self,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        object: &crate::game_logic::Object,
        terrain: &mut game_client::terrain::terrain_visual::TerrainVisualImpl,
        logic: &std::sync::RwLock<gamelogic::terrain::TerrainLogic>,
    ) {
        self.update_owned_track_geometry(identity, object, terrain, logic, true);
    }
    fn host_epoch(&self) -> u64 {
        self.host_epoch
    }
    fn admit_factory_drawable(
        &mut self,
        source: NativeFactoryDrawableSource,
        birth: game_client::core::game_client::NativeDrawableBirthContext,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
    ) -> Result<(), String> {
        self.admit_factory_drawable_with_terrain(source, birth, content, None)
    }
    fn admit_factory_drawable_with_terrain(
        &mut self,
        source: NativeFactoryDrawableSource,
        birth: game_client::core::game_client::NativeDrawableBirthContext,
        content: &mut game_engine::common::thing::module_factory::ModuleFactory,
        terrain: Option<&mut game_client::terrain::terrain_visual::TerrainVisualImpl>,
    ) -> Result<(), String> {
        use game_client::core::{GameClientError, game_client::PresentationDrawableMutation};
        let NativeFactoryDrawableSource { drawable, render } = source;
        if drawable.host_epoch != self.host_epoch {
            return Err("factory Drawable source belongs to another native epoch".into());
        }
        let sync_ms = self.poses.current_animation_sync_ms();
        let poses = &mut self.poses;
        let graphics = &mut *self.graphics;
        let key = self
            .drawables
            .admit_semantic_drawable_with_content(
                drawable,
                birth,
                sync_ms,
                content,
                self.policy,
                self.retirement,
                |event| {
                    poses
                        .receive_native_factory_mutation(event, &render, graphics)
                        .map_err(GameClientError::SubsystemError)
                },
            )
            .map_err(|error| error.to_string())?;
        if let Err(error) = self.poses.admit_binding(&render.identity, key) {
            let cleanup = self
                .retirement
                .retire(&mut self.drawables, Some(key.drawable_id));
            let renderer_cleanup = if self
                .drawables
                .binding_key(self.host_epoch, key.object_id)
                .is_none()
            {
                self.poses.receive_native_factory_mutation(
                    PresentationDrawableMutation::Destroyed {
                        host_epoch: self.host_epoch,
                        object_id: key.object_id,
                        terrain_tracks: &[],
                    },
                    &render,
                    self.graphics,
                )
            } else {
                Ok(())
            };
            return Err(format!(
                "factory Drawable binding failed: {error}; receiver retirement: {}; renderer retirement: {}",
                cleanup
                    .err()
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "completed".into()),
                renderer_cleanup.err().unwrap_or_else(|| "completed".into())
            ));
        }
        // Factory creation installs the default RenderObj before the caller's
        // first Object placement. The receiving ModelDraw base owns the marker.
        if let Some(terrain) = terrain.filter(|terrain| terrain.track_mark_admission_enabled()) {
            let poses = &mut self.poses;
            for (index, tag) in render.receiving_draw_models.draw_module_tags() {
                self.drawables
                    .bind_installed_model_track(
                        key,
                        tag,
                        || poses.installed_track_width(&render.identity, key, index).ok(),
                        terrain,
                    )
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }
    fn sample_slave(&mut self, source: &NativeSlaveSource, bone: &str) -> SlaveCameraSample {
        sample_installed_slave(
            &mut self.poses,
            self.graphics,
            source,
            bone,
            self.drawables
                .binding_key(self.host_epoch, source.identity.object_id()),
        )
    }
}
/// Same actual source/dirty/restore/query body for script, display and filter.
/// The PostRender caller supplies an immutable association fact only after
/// proving no binding producer can execute during that render operation.
#[cfg(feature = "game_client")]
pub(super) fn sample_installed_slave(
    poses: &mut NativeInstalledPoseLoan<'_>,
    graphics: &mut GraphicsSystem,
    source: &NativeSlaveSource,
    bone: &str,
    binding_key: Option<game_client::core::PresentationDirectDrawableBindingKey>,
) -> SlaveCameraSample {
    let Some(binding_key) = binding_key else {
        return SlaveCameraSample::MissingDrawable;
    };
    match source
        .receiving_draw_models
        .first_object_draw(source.condition_bits)
    {
        Ok(None) => return SlaveCameraSample::NoInterface,
        Err(()) => return SlaveCameraSample::Unavailable("unsupported current Draw condition"),
        Ok(Some(_)) => {}
    }
    match poses.sample_current_source(source, binding_key, bone, graphics) {
        Ok(pose) => SlaveCameraSample::Pose(pose),
        Err(reason) => {
            log::trace!("Receiving native camera pose unavailable: {reason:?}");
            SlaveCameraSample::Unavailable("unavailable installed receiving Draw pose")
        }
    }
}
impl CnCGameEngine {
    /// A real source setCameraTransform, including every immediate slave query.
    /// Pure inspection/redraw helpers deliberately do not call this operation.
    pub(super) fn set_native_camera_transform(&mut self) -> Result<(), String> {
        self.with_native_camera_effects(|world, effects| {
            world.commit_native_camera_with_effects(effects)
        })
    }
    pub(super) fn with_native_camera_effects(
        &mut self,
        body: impl FnOnce(
            &mut crate::game_logic::GameLogic,
            &mut crate::game_logic::ScriptPresentationEffects<'_>,
        ) -> Result<(), String>,
    ) -> Result<(), String> {
        self.with_native_camera_input_effects(|world, effects, _input| body(world, effects))
    }
    pub(super) fn with_native_camera_input_effects<R>(
        &mut self,
        body: impl FnOnce(
            &mut crate::game_logic::GameLogic,
            &mut crate::game_logic::ScriptPresentationEffects<'_>,
            super::mouse::CameraInputLoan<'_>,
        ) -> R,
    ) -> R {
        let mut audio =
            super::native_audio_effects::NativeAudioService::receiving(&mut self.application.subsystem_manager);
        #[cfg(feature = "game_client")]
        {
            let policy = receiving_native_drawable_policy_for(&self.game_logic);
            let mut retirement = game_client::core::game_client::NativeParticleRetirementService;
            let owner = self.control.game_client.window_manager_owner();
            let mut messages = Vec::new();
            let (frame, snow, drawables, _, window_effects, stream, text) = self.control.game_client
                .split_frame_snow_drawable_script_ui_and_hints(&mut messages);
            let mut ui = super::control_bar_viewport::NativeScriptUi::new(
                snow, &mut self.control.control_bar, owner,
            ).with_game_text(text).with_window_effects(window_effects, stream);
            let input = super::mouse::CameraInputLoan::new(
                &mut self.camera.look_at_modes,
                &mut self.pointer.is_mmb_rotating,
                &mut self.pointer.mmb_anchor,
                frame,
            );
            let (poses, terrain) = self
                .render.render_pipeline
                .borrow_native_installed_poses_and_terrain();
            let mut view = NativeRendererViewEffects::new(
                poses,
                &mut self.render.graphics_system,
                drawables,
                self.render.host_direct_visual_world_epoch,
                self.current_player_id,
                policy,
                &mut retirement,
            );
            view.set_motion_rules(self.game_logic.rules.motion_rules);
            body(
                &mut self.game_logic,
                &mut crate::game_logic::ScriptPresentationEffects {
                    pristine_bones: Some(self.application.application_assets.as_ref()),
                    script_events: None,
                    partition: None,
                    pose_triggers: None,
                    audio: audio.as_mut().map(|service| service.receiver()),
                    terrain: terrain
                        .map(|terrain| terrain as &mut dyn crate::game_logic::NativeTerrainEffects),
                    ui: Some(&mut ui),
                    #[cfg(feature = "game_client")]
                    headless_particles: None,
                    view: Some(&mut view),
                },
                input,
            )
        }
        #[cfg(not(feature = "game_client"))]
        body(
            &mut self.game_logic,
            &mut crate::game_logic::ScriptPresentationEffects {
                pristine_bones: Some(self.application.application_assets.as_ref()),
                audio: audio.as_mut().map(|service| service.receiver()),
                ..Default::default()
            },
            super::mouse::CameraInputLoan::new(
                &mut self.camera.look_at_modes,
                &mut self.pointer.is_mmb_rotating,
                &mut self.pointer.mmb_anchor,
                self.clock.frame_counter,
            ),
        )
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "native_view_effects_tests.rs"]
mod tests;
#[cfg(all(test, feature = "game_client"))]
#[path = "native_tank_track_admission_tests.rs"]
mod native_tank_track_admission_tests;

/// Snapshot immutable application constructor policy before lending field owners.
#[cfg(all(
    feature = "game_client",
    any(test, all(feature = "internal", not(target_arch = "wasm32")))
))]
pub(super) fn receiving_native_drawable_policy()
-> game_client::core::game_client::ReceivingDrawablePolicy {
    use game_engine::common::ini::ini_game_lod::StaticGameLODLevel;
    let current = StaticGameLODLevel::from_str(&game_engine::common::game_lod::get_static_lod());
    let data = game_engine::common::global_data::read();
    game_client::core::game_client::ReceivingDrawablePolicy {
        time_of_day: native_time_of_day(data.lighting.time_of_day),
        use_draw_module_lod: data.terrain.use_draw_module_lod,
        use_tree_sway: data.terrain.use_tree_sway,
        static_game_lod: native_static_lod(current),
    }
}

/// Enhanced tread load: heavier hulls have larger footprints and press
/// deeper ruts. 1 is the authored mark.
#[cfg(feature = "game_client")]
pub(super) fn tread_load(object: &crate::game_logic::Object) -> f32 {
    let geometry = object.geometry_info();
    let footprint = (geometry.major_radius * geometry.minor_radius.max(geometry.major_radius * 0.5)).max(0.0);
    // A main battle tank's footprint is about 15 x 9 units.
    let load = (footprint / 135.0).sqrt();
    if load.is_finite() { load.clamp(0.6, 1.5) } else { 1.0 }
}

#[cfg(feature = "game_client")]
pub(super) fn receiving_native_drawable_policy_for(
    world: &crate::game_logic::GameLogic,
) -> game_client::core::game_client::ReceivingDrawablePolicy {
    let current = world.current_static_lod_level();
    let rules = world.lighting_rules();
    game_client::core::game_client::ReceivingDrawablePolicy {
        time_of_day: world.native_lighting_time_of_day(),
        use_draw_module_lod: rules.use_draw_module_lod,
        use_tree_sway: rules.use_tree_sway,
        static_game_lod: native_static_lod(current),
    }
}

/// Translate admitted GameLOD values without losing their C++ ordering.
/// A world with no admitted level retains the previous Medium default.
#[cfg(feature = "game_client")]
fn native_static_lod(
    level: Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel>,
) -> game_engine::common::thing::module::StaticGameLodLevel {
    use game_engine::common::ini::ini_game_lod::StaticGameLODLevel as Source;
    use game_engine::common::thing::module::StaticGameLodLevel as Native;
    match level {
        Some(Source::Unknown) => Native::Unknown,
        Some(Source::Low) => Native::Low,
        Some(Source::Medium) => Native::Medium,
        Some(Source::High) => Native::High,
        Some(Source::Custom) => Native::Custom,
        Some(Source::Count) | None => Native::Medium,
    }
}

#[cfg(all(
    feature = "game_client",
    any(test, all(feature = "internal", not(target_arch = "wasm32")))
))]
pub(super) fn native_time_of_day(
    value: game_engine::common::global_data::TimeOfDay,
) -> Option<game_client::system::TimeOfDay> {
    use game_client::system::TimeOfDay as Native;
    use game_engine::common::global_data::TimeOfDay as Source;
    Some(match value {
        Source::Morning => Native::Morning,
        Source::Afternoon => Native::Afternoon,
        Source::Evening => Native::Evening,
        Source::Night => Native::Night,
        Source::Invalid => return None,
    })
}

#[cfg(feature = "game_client")]
impl crate::game_logic::NativeProjectedRadiusAllocator
    for game_client::core::game_client::NativeDrawableOwner<'_>
{
    fn allocate_radius(
        &mut self,
        texture: &str,
        radius: f32,
        position: [f32; 3],
        color: u32,
        opacity: f32,
    ) -> Option<game_client::radius_decal::ShadowHandle> {
        self.allocate_projected_radius(texture, radius, position, color, opacity)
    }

    fn allocate_authored_radius(
        &mut self,
        info: &game_client::radius_decal::ShadowTypeInfo,
    ) -> Option<game_client::radius_decal::ShadowHandle> {
        self.allocate_authored_projected_radius(info)
    }
}

#[cfg(feature = "game_client")]
fn admit_auxiliary_mutation(
    poses: &mut NativeInstalledPoseLoan<'_>,
    graphics: &mut GraphicsSystem,
    source: &crate::game_logic::NativeAuxiliarySource,
    mutation: game_client::core::game_client::NativeAuxiliaryMutation<'_>,
) -> game_client::core::GameClientResult<()> {
    use game_client::core::game_client::NativeAuxiliaryMutation as Mutation;
    let receipt = match &mutation {
        Mutation::Creating { receipt, .. }
        | Mutation::TransformInstalled { receipt, .. }
        | Mutation::ConditionsMarked { receipt, .. }
        | Mutation::Destroyed { receipt } => *receipt,
    };
    let identity = crate::assets::LiveDrawPlaybackIdentity::new_auxiliary(
        std::sync::Arc::clone(&source.world),
        source.epoch,
        receipt,
    )
    .map_err(game_client::core::GameClientError::SubsystemError)?;
    if matches!(mutation, Mutation::Destroyed { .. }) {
        return poses
            .retire_native_auxiliary(receipt, &identity)
            .map_err(game_client::core::GameClientError::SubsystemError);
    }
    poses
        .receive_native_auxiliary_mutation(
            mutation,
            &identity,
            &source.draws,
            source.template.name(),
            source.scale,
            graphics,
        )
        .map_err(game_client::core::GameClientError::SubsystemError)
}
