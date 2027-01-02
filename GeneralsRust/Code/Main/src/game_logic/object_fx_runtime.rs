//! Presentation-only callbacks borrow their actual current Object; no ambient
//! world selection or list-wide ObjectStore loan is needed by these nuggets.
use generals_game_domain::math::PortableMath as _;
use super::*;
use game_client::fx_list::{
    FxObservation, FxRayRequest, FxSource, FxTracerRequest, GameClientFxRuntime, ParticleSpawn,
};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::ini_fx_list::{
    CameraShakeType, FXList, FXListStore, ParticleSystemEffect,
};
use generals_presentation::fx::HostFxObjectPose;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Immutable external observations for one bounded Object operation. Mutable
/// primary fields are deliberately absent: every nugget rereads the borrower.
pub(crate) struct ObjectFxEnvironment {
    pub world_identity: std::sync::Arc<()>,
    pub world_revision: u64,
    pub frame: u32,
    pub player: Option<u32>,
    pub weather: (bool, bool),
    pub local_team: crate::game_logic::Team,
    pub detected: HashSet<crate::game_logic::ObjectId>,
    pub tunnel_counts: HashMap<crate::game_logic::ObjectId, u16>,
    pub localities: HashMap<i32, game_engine::common::audio::AudioSubmissionLocality>,
    /// Template Draw definitions, built once per template revision and
    /// borrowed by every FX operation (see `fx_template_drawings`).
    pub drawings: crate::game_logic::FxTemplateDrawings,
    pub things: Option<Arc<HashMap<String, Arc<game_engine::common::thing::ThingTemplate>>>>,
}
impl crate::game_logic::GameLogic {
    pub(crate) fn observe_object_fx_environment(&self) -> ObjectFxEnvironment {
        let mut detected = HashSet::new();
        let mut tunnel_counts = HashMap::new();
        for object in self.host_objects().registered_values() {
            if object.status.detected {
                detected.insert(object.id);
            }
            if object.is_tunnel_network_style_container() {
                tunnel_counts.insert(
                    object.id,
                    self.host_authoritative_occupant_count(object.id).unwrap_or(0),
                );
            }
        }
        self.capture_object_fx_environment(detected, tunnel_counts)
    }

    /// A callback that lends one primary needs only that Object's external
    /// draw facts. Retain every current passenger in case the leading passenger
    /// changes before a later nugget rereads the borrowed primary.
    pub(crate) fn observe_object_fx_environment_for(
        &self,
        primary: crate::game_logic::ObjectId,
    ) -> ObjectFxEnvironment {
        let mut detected = HashSet::new();
        let mut tunnel_counts = HashMap::new();
        if let Some(object) = self.objects.get(&primary) {
            detected.extend(object.contained_unit_ids().iter().copied().filter(|id| {
                self.objects
                    .get_registered(id)
                    .is_some_and(|passenger| passenger.status.detected)
            }));
            if object.is_tunnel_network_style_container()
                && self.objects.get_registered(&primary).is_some()
            {
                tunnel_counts.insert(
                    primary,
                    self.host_authoritative_occupant_count(primary).unwrap_or(0),
                );
            }
        }
        self.capture_object_fx_environment(detected, tunnel_counts)
    }

    fn capture_object_fx_environment(
        &self,
        detected: HashSet<crate::game_logic::ObjectId>,
        tunnel_counts: HashMap<crate::game_logic::ObjectId, u16>,
    ) -> ObjectFxEnvironment {
        let player = self.local_player_id();
        let local_team = player
            .and_then(|id| self.get_player(id))
            .map(|player| player.team)
            .filter(|team| *team != crate::game_logic::Team::Neutral)
            .unwrap_or(crate::game_logic::Team::USA);
        let mut localities = self
            .get_players()
            .keys()
            .map(|id| {
                (
                    *id as i32,
                    self.receiving_audio_locality_for_player(*id as i32),
                )
            })
            .collect::<HashMap<_, _>>();
        localities.insert(-1, self.receiving_audio_locality_for_player(-1));
        let things = self
            .definitions.object_content.receiving_module_content
            .as_ref()
            .map(|content| content.shared_compatibility_templates());
        ObjectFxEnvironment {
            world_identity: std::sync::Arc::clone(&self.view.live_draw_playback_world),
            world_revision: self.host_visual_world_epoch(),
            frame: self.timing.frame,
            player,
            weather: (
                self.lighting_rules().force_models_to_follow_weather
                    && self.weather_state().is_snowy(),
                matches!(
                    self.lighting_rules().time_of_day,
                    game_engine::common::ini::ini_game_data::TimeOfDay::Night
                ),
            ),
            local_team,
            detected,
            tunnel_counts,
            localities,
            drawings: self.fx_template_drawings(),
            things,
        }
    }

    /// Every template's receiving Draw definitions. C++ ThingTemplates are
    /// immutable during a game, so this is built once and shared until the
    /// template set changes (same invalidation as the facility census).
    pub(crate) fn fx_template_drawings(&self) -> crate::game_logic::FxTemplateDrawings {
        if let Some(cached) = self.definitions.template_cache.fx_template_drawings_cache.borrow().as_ref() {
            return Arc::clone(cached);
        }
        let drawings: crate::game_logic::FxTemplateDrawings = Arc::new(
            self.definitions.templates
                .iter()
                .filter_map(|(name, template)| {
                    template
                        .receiving_draw_models()
                        .map(|models| (name.clone(), models))
                })
                .collect(),
        );
        *self.definitions.template_cache.fx_template_drawings_cache.borrow_mut() = Some(Arc::clone(&drawings));
        drawings
    }
}
impl ObjectFxEnvironment {
    fn source(
        &self,
        object: &crate::game_logic::Object,
    ) -> Result<crate::game_logic::NativeSlaveSource, String> {
        let name = crate::presentation_frame::current_object_visual_template(object);
        // The Object's own template is read live; the shared map serves
        // disguise (visual) templates.
        let own = (name == object.get_template().name)
            .then(|| object.get_template().receiving_draw_models())
            .flatten();
        let drawings = own
            .or_else(|| self.drawings.get(&name).cloned())
            .ok_or("missing receiving FX Draw definitions")?;
        let hide = object
            .work.building_data
            .as_ref()
            .is_some_and(|building| building.hide_garrisoned_state)
            && object.team != self.local_team
            && !object
                .contained_unit_ids()
                .first()
                .is_some_and(|id| self.detected.contains(id));
        let occupancy = self
            .tunnel_counts
            .get(&object.id)
            .copied()
            .unwrap_or_else(|| object.contained_unit_ids().len().min(u16::MAX as usize) as u16);
        let facts = crate::presentation_frame::object_native_draw_observation(
            object,
            self.frame,
            self.weather,
            hide,
            occupancy,
        );
        if !object.display.appearance.drawable_instance_scale.is_finite() {
            return Err("nonfinite receiving FX Drawable scale".into());
        }
        let geometry = object.geometry_info();
        Ok(crate::game_logic::NativeSlaveSource {
            identity: crate::assets::LiveDrawPlaybackIdentity::new(
                std::sync::Arc::clone(&self.world_identity),
                std::sync::Arc::clone(&object.display.visual_draw_identity_token),
                self.world_revision,
                object.id.0,
                object.display.visual_object_generation,
            )
            .with_native_pose(object.native_pose_revision(), object.get_transform_matrix()),
            template_name: name.to_owned(),
            receiving_draw_models: drawings,
            condition_bits: facts.condition_bits,
            mesh_scale: object.display.appearance.drawable_instance_scale,
            float_yaw: object.display.collapse.float_update.as_ref().map_or(0., |state| state.yaw),
            float_pitch: object.display.collapse.float_update.as_ref().map_or(0., |state| state.pitch),
            under_construction: facts.under_construction,
            construction_percent: facts.construction_percent,
            max_height_above_position: if geometry.authored {
                geometry.max_height_above_position()
            } else {
                0.
            },
        })
    }
}
pub(crate) struct ObjectFxServices<'a, 's> {
    pub session: &'a mut crate::presentation_frame::SessionView,
    pub audio: &'a mut crate::game_logic::SessionAudio,
    pub player: Option<u32>,
    pub shroud:
        &'a std::sync::Mutex<generals_sim::shroud::ShroudManager>,
    pub effects: &'a mut crate::game_logic::ScriptPresentationEffects<'s>,
    pub environment: &'a ObjectFxEnvironment,
    pub terrain: &'a std::sync::Arc<std::sync::RwLock<gamelogic::terrain::TerrainLogic>>,
    pub grid: &'a crate::game_logic::pathfinding::PathfindingGrid,
    pub logic_random: &'a game_engine::common::random_value::SessionRandom,
}
impl ObjectFxServices<'_, '_> {
    /// Synchronous C++ ActiveBody::updateBodyParticleSystems equivalent using
    /// this operation's receiving registry, view, shroud, and client RNG.
    pub(crate) fn update_body_auto_particles(
        &mut self,
        particles: &mut crate::game_logic::combat_particles::CombatParticleHost,
        object: &crate::game_logic::Object,
        body_state: generals_sim::object::BodyDamageType,
        frame: u32,
    ) {
        let source = self.environment.source(object).ok();
        crate::game_logic::body_particle_runtime::update_body_auto_particles(
            particles,
            object,
            body_state,
            frame,
            self.player,
            self.shroud,
            &mut *self.effects,
            &mut self.session.client_random,
            source.as_ref(),
        );
    }
}

impl ObjectFxServices<'_, '_> {
    /// One short loan of this operation's actual native particle owner.
    /// No active manager lookup, epoch-domain shortcut or stored receipt.
    pub(crate) fn retire_particles(
        &mut self,
        ids: crate::game_logic::host_bone_fx_damage::BoneParticleRetirement,
    ) {
        crate::game_logic::host_bone_fx_damage::retire_particle_ids(ids, self);
    }
    pub(crate) fn particle_systems_mut(
        &mut self,
    ) -> Option<&mut game_client::effects::ParticleSystemManager> {
        self.effects.particle_systems_mut()
    }

    pub fn position(
        &mut self,
        name: &str,
        position: Vec3,
        secondary: Option<Vec3>,
        speed: f32,
        radius: f32,
        matrix: Option<glam::Mat4>,
    ) -> bool {
        let source = FxSource::Position {
            primary: Some(host_to_native_coord(position)),
            secondary: secondary.map(host_to_native_coord),
            speed,
            radius,
            matrix: matrix.map(host_to_native_mat4),
        };
        self.execute(name, None, None, source)
    }
    pub fn object(
        &mut self,
        name: &str,
        object: &crate::game_logic::Object,
        secondary: Option<&HostFxObjectPose>,
    ) -> bool {
        self.execute(
            name,
            Some(BorrowedFxPrimary::Object(object)),
            secondary.copied(),
            FxSource::Objects {
                primary: object.id.0,
                secondary: secondary.map(|pose| pose.id),
            },
        )
    }
    pub fn projectile(
        &mut self,
        name: &str,
        projectile: &crate::game_logic::combat::Projectile,
    ) -> bool {
        self.execute(
            name,
            Some(BorrowedFxPrimary::Projectile(projectile)),
            None,
            FxSource::Objects {
                primary: projectile.id.0,
                secondary: None,
            },
        )
    }
    fn execute(
        &mut self,
        name: &str,
        primary: Option<BorrowedFxPrimary<'_>>,
        secondary: Option<HostFxObjectPose>,
        source: FxSource,
    ) -> bool {
        match game_client::fx_list::execute_fx_with_runtime(
            &mut ObjectFxBorrow {
                services: self,
                primary,
                secondary,
            },
            name,
            source,
        ) {
            Ok(found) => found,
            Err(error) => {
                log::error!("receiving Object FX '{name}': {error}");
                true
            }
        }
    }
    pub fn scorch(&mut self, position: [f32; 3], radius: f32, kind: i32) {
        if let Some(terrain) = self.effects.terrain.as_deref_mut() {
            terrain.add_scorch(position, radius, kind);
        }
    }
}
impl crate::game_logic::GameLogic {
    pub(crate) fn observe_host_fx_projectile(
        projectile: &crate::game_logic::combat::Projectile,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
    ) -> HostFxObjectPose {
        use generals_sim::object::ObjectShroudStatus;
        let is_shrouded = match (player, shroud.lock()) {
            (Some(player), Ok(shroud)) => shroud
                .get_host_object_shroud_status(player, projectile.id.0)
                .is_some_and(|status| (status as u8) >= ObjectShroudStatus::Fogged as u8),
            _ => true,
        };
        let p = projectile.position;
        HostFxObjectPose {
            id: projectile.id.0,
            position: glam::Vec3::new(p.x, p.z, p.y),
            transform: glam::Mat4::from_translation(Vec3::new(p.x, p.z, p.y))
                * glam::Mat4::from_rotation_z(projectile.velocity.z.p_atan2(projectile.velocity.x)),
            player_index: projectile.source_owner_player_id.map_or(-1, |id| id as i32),
            bounding_circle_radius: 0.,
            is_shrouded,
        }
    }
}
#[derive(Clone, Copy)]
enum BorrowedFxPrimary<'a> {
    Object(&'a crate::game_logic::Object),
    Projectile(&'a crate::game_logic::combat::Projectile),
}
impl BorrowedFxPrimary<'_> {
    fn id(self) -> u32 {
        match self {
            Self::Object(o) => o.id.0,
            Self::Projectile(p) => p.id.0,
        }
    }
    fn observe(
        self,
        player: Option<u32>,
        shroud: &std::sync::Mutex<generals_sim::shroud::ShroudManager>,
    ) -> HostFxObjectPose {
        match self {
            Self::Object(object) => {
                crate::game_logic::GameLogic::observe_host_fx_object(object, player, shroud)
            }
            Self::Projectile(projectile) => {
                crate::game_logic::GameLogic::observe_host_fx_projectile(projectile, player, shroud)
            }
        }
    }
}
struct ObjectFxBorrow<'a, 'b, 's, 'o> {
    services: &'a mut ObjectFxServices<'b, 's>,
    primary: Option<BorrowedFxPrimary<'o>>,
    secondary: Option<HostFxObjectPose>,
}
impl GameClientFxRuntime for ObjectFxBorrow<'_, '_, '_, '_> {
    fn find_list(&mut self, name: &str) -> Option<std::sync::Arc<FXList>> {
        self.services
            .session
            .fx
            .catalog
            .as_ref()?
            .find_fx_list(name)
            .cloned()
    }
    fn observe(&mut self, source: FxSource) -> FxObservation {
        match source {
            FxSource::Position {
                primary,
                matrix,
                secondary,
                speed,
                radius,
            } => FxObservation {
                primary,
                matrix,
                secondary,
                speed,
                radius,
                object: None,
                secondary_object: None,
            },
            FxSource::Objects { primary, .. } => {
                let object = self
                    .primary
                    .filter(|object| object.id() == primary)
                    .map(|object| object.observe(self.services.player, self.services.shroud));
                let secondary = self.secondary.map(|secondary| {
                    if secondary.id == primary {
                        object.map_or(secondary.position, |object| object.position)
                    } else {
                        secondary.position
                    }
                });
                FxObservation {
                    primary: object.map(|object| object.position),
                    matrix: object.map(|object| object.transform),
                    secondary,
                    speed: 0.,
                    radius: 0.,
                    object,
                    secondary_object: self.secondary,
                }
            }
        }
    }
    fn visible(&mut self, input: &FxObservation) -> bool {
        if let Some(object) = input.object {
            return !object.is_shrouded;
        }
        let (Some(player), Some(position)) = (self.services.player, input.primary) else {
            return false;
        };
        self.services
            .shroud
            .lock()
            .map(|shroud| {
                matches!(
                    shroud.get_shroud_state(player, &position),
                    generals_sim::shroud::ShroudState::Visible
                )
            })
            .unwrap_or(false)
    }
    fn random_real(&mut self, lo: f32, hi: f32) -> f32 {
        self.services.session.client_random.next_real(lo, hi)
    }
    fn random_u32(&mut self) -> u32 {
        self.services.session.client_random.next_u32()
    }
    fn frame(&self) -> u32 {
        self.services.environment.frame
    }
    fn sound(&mut self, name: &str, input: &FxObservation) -> Result<(), String> {
        #[cfg(test)]
        if crate::game_logic::observed_fx::observe(
            self.services.session.fx.observer.as_ref(),
            name,
            input,
        ) {
            return Ok(());
        }
        let player = input
            .object
            .map(|object| object.player_index)
            .filter(|player| *player >= 0);
        let Some(audio) = self.services.effects.audio.as_deref_mut() else {
            self.services.audio.push_fx_sound(
                name,
                input.primary.map(|position| Vec3::new(position.x, position.z, position.y)),
                player,
            );
            return Ok(());
        };
        let locality = self
            .services
            .environment
            .localities
            .get(&player.unwrap_or(-1))
            .or_else(|| self.services.environment.localities.get(&-1))
            .ok_or("receiving audio locality absent")?;
        let shroud_clear = self
            .services
            .environment
            .player
            .zip(input.primary)
            .map(|(local_player, position)| {
                let shroud = crate::lock_or_recover(self.services.shroud);
                matches!(
                    shroud.get_shroud_state(local_player, &position),
                    generals_sim::shroud::ShroudState::Visible
                )
            });
        let locality = locality.with_position_shroud_clear(shroud_clear);
        let mut selection = super::receiving::FxAudioSelection {
            logic: self.services.logic_random,
            audio: &mut self.services.session.audio_random,
        };
        audio.submit_fx_sound(
            name,
            input.primary.as_ref(),
            player,
            &locality,
            &mut selection,
            self.services.audio.policy(),
        )
    }
    fn particles(
        &mut self,
        effect: &ParticleSystemEffect<AsciiString>,
        input: &FxObservation,
        basis: Option<glam::Mat3>,
    ) -> Result<(), String> {
        let Some(position) = input.primary else {
            return Ok(());
        };
        let services = &mut *self.services;
        let random = &mut services.session.client_random;
        let terrain = services.terrain;
        let grid = services.grid;
        let manager = services
            .effects
            .particle_systems_mut()
            .ok_or("Object FX has no receiving particle owner")?;
        manager
            .admit_effective_definitions()
            .map_err(|error| error.to_string())?;
        game_client::fx_list::spawn_particle_effect(
            effect,
            ParticleSpawn {
                position: position,
                basis,
                object: input.object.map(|object| object.id),
                radius: input.radius,
            },
            manager,
            &mut |lo, hi| random.next_real(lo, hi),
            &mut |position| {
                let terrain = crate::read_or_recover(terrain);
                // Particle positions use C++ Z-up. Main pathfinding is Y-up.
                let point = glam::Vec3::new(position.x, position.z, position.y);
                Some(grid.destination_surface(&terrain, point).1)
            },
        );
        Ok(())
    }
    fn light(&mut self, pulse: game_client::fx_list::DisplayLightPulse) -> Result<(), String> {
        self.services
            .effects
            .view
            .as_deref_mut()
            .ok_or("Object FX has no receiving view")?
            .create_light_pulse(pulse)
            .map(|_| ())
    }
    fn shake(
        &mut self,
        position: glam::Vec3,
        kind: CameraShakeType,
    ) {
        let session = &mut self.services.session;
        let rules = session.camera.shake_policy.current();
        session.impulse.enqueue_with_rules(
            Vec3::new(position.x, position.z, position.y),
            session.target,
            kind,
            &rules,
            &mut |lo, hi| session.client_random.next_real(lo, hi),
        );
    }
    fn scorch(&mut self, position: glam::Vec3, radius: f32, kind: i32) {
        self.services
            .scorch([position.x, position.y, position.z], radius, kind);
    }
    fn tracer(&mut self, request: &FxTracerRequest<'_>) -> Result<(), String> {
        let template = self
            .services
            .environment
            .things
            .as_ref()
            .and_then(|things| things.get(request.template))
            .ok_or("receiving tracer definition absent")?;
        self.services
            .effects
            .view
            .as_deref_mut()
            .ok_or("receiving tracer view absent")?
            .spawn_tracer(template, request)
    }
    fn ray(&mut self, request: &FxRayRequest<'_>) -> Result<(), String> {
        let template = self
            .services
            .environment
            .things
            .as_ref()
            .and_then(|things| things.get(request.template))
            .ok_or("receiving ray definition absent")?;
        self.services
            .effects
            .view
            .as_deref_mut()
            .ok_or("receiving ray view absent")?
            .create_ray(template, request)
    }
    fn bones(
        &mut self,
        id: u32,
        name: &str,
        start: i32,
        limit: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        let object = match self.primary.filter(|object| object.id() == id) {
            Some(BorrowedFxPrimary::Object(object)) => object,
            // Host projectile carriers have no installed native Drawable. Do not
            // borrow a different object's pose or synthesize a bone transform.
            Some(BorrowedFxPrimary::Projectile(_)) => return Ok(Vec::new()),
            None => return Err("receiving current FX Object absent".into()),
        };
        let source = self.services.environment.source(object)?;
        self.services
            .effects
            .view
            .as_deref_mut()
            .ok_or("receiving FX bone view absent")?
            .current_client_bone_transforms(&source, name, start, limit)
    }
}

impl crate::game_logic::combat::ProjectilePresentationRuntime for ObjectFxServices<'_, '_> {
    fn fx(&mut self, name: &str, source: crate::game_logic::combat::ProjectileFxObject<'_>) {
        match source {
            crate::game_logic::combat::ProjectileFxObject::Object(object) => {
                self.object(name, object, None);
            }
            crate::game_logic::combat::ProjectileFxObject::Projectile(projectile) => {
                self.projectile(name, projectile);
            }
        }
    }
    fn pose(&mut self, _: &crate::game_logic::combat::Projectile) {}
    fn attach_exhaust(
        &mut self,
        projectile: &crate::game_logic::combat::Projectile,
    ) -> Option<u32> {
        let manager = self.particle_systems_mut()?;
        if let Err(error) = manager.admit_effective_definitions() {
            log::error!("receiving missile exhaust definitions: {error}");
            return None;
        }
        let template = manager.find_template(&projectile.exhaust_name)?;
        let id = manager.create_particle_system(&template, true).ok()?;
        manager
            .find_particle_system_mut(id)?
            .attach_to_object(projectile.id.0);
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::{
        BuildingData, BuildingType, GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate,
    };

    #[test]
    fn borrowed_damage_fx_observes_the_receiving_garrison_after_the_lead_changes() {
        let mut parser = crate::assets::IniParser::new();
        parser
            .parse_ini_content(
                "Object FXOwner\n Draw = W3DModelDraw DrawTag\n DefaultConditionState\n Model = OwnerModel\n End\n End\nEnd\n",
                "fx_owner.ini",
            )
            .unwrap();
        let definition = parser.get_definition("FXOwner").unwrap();
        let mut template = ThingTemplate::new("FXOwner");
        template.set_authored_draw_models(definition.model_name.as_deref(), &definition.draw_modules);
        template.add_kind_of(KindOf::Structure);
        let primary = ObjectId(10);
        let first = ObjectId(11);
        let second = ObjectId(12);
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Receiving", true));
        let mut owner = Object::new(template, primary, Team::China);
        let mut building = BuildingData::new(BuildingType::Bunker);
        building.hide_garrisoned_state = true;
        building.garrisoned_units = vec![first, second];
        owner.work.building_data = Some(Box::new(building));
        world.add_object(owner);
        for id in [first, second, ObjectId(13)] {
            let mut passenger = Object::new(ThingTemplate::new("Passenger"), id, Team::China);
            passenger.status.detected = id != first;
            world.add_object(passenger);
        }

        let complete = world.observe_object_fx_environment();
        let single = world.observe_object_fx_environment_for(primary);
        assert!(complete.detected.contains(&ObjectId(13)));
        assert_eq!(single.detected, [second].into_iter().collect());
        let object = world.host_object_mut(primary).unwrap();
        let garrisoned = 1u128 << crate::game_logic::host_enum_table_residual::garrisoned_model_bit();
        let hidden = complete.source(object).unwrap().condition_bits;
        assert_eq!(hidden & garrisoned, 0);
        assert_eq!(single.source(object).unwrap().condition_bits, hidden);
        object
            .work.building_data
            .as_mut()
            .unwrap()
            .garrisoned_units
            .remove(0);
        let revealed = complete.source(object).unwrap().condition_bits;
        assert_ne!(revealed & garrisoned, 0);
        assert_eq!(single.source(object).unwrap().condition_bits, revealed);
    }
}
