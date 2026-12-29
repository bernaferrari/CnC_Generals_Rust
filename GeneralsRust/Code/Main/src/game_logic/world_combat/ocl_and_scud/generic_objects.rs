//! Receiving GenericObjectCreationNugget::reallyCreate for ObjectNames and ModelNames.
use super::{GameLogic, HEAVY_WRECKAGE_MASS, Object, OclPrimary, ocl_name_token};
use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
use crate::game_logic::{ObjectId, ScriptPresentationEffects, Team, VeterancyLevel};
use generals_game_domain::math::PortableMath as _;
use generals_sim::debris::DebrisDisposition;
use generals_sim::object_creation_list::GenericObjectCreationNugget;
use glam::{Mat4, Vec3};

#[derive(Clone, Copy)]
pub(super) enum OclActor {
    Object {
        id: ObjectId,
        birth: (u64, u64),
    },
    Projectile {
        id: ObjectId,
        controller: Option<u32>,
        layer: u8,
        epoch: u64,
    },
}

impl OclActor {
    pub(super) fn object(world: &GameLogic, object: &Object) -> Self {
        Self::Object {
            id: object.id,
            birth: (
                object.display.visual_object_generation,
                world.view.visual_world_epoch,
            ),
        }
    }

    pub(super) fn id(self) -> ObjectId {
        match self {
            Self::Object { id, .. } | Self::Projectile { id, .. } => id,
        }
    }

    pub(super) fn registered(self) -> Option<(ObjectId, (u64, u64))> {
        match self {
            Self::Object { id, birth } => Some((id, birth)),
            Self::Projectile { .. } => None,
        }
    }

    pub(super) fn is_current(self, world: &GameLogic) -> bool {
        match self {
            Self::Object { id, birth } => world.spawn_identity_matches(id, birth.0, birth.1),
            Self::Projectile { id, epoch, .. } => {
                epoch == world.view.visual_world_epoch && !world.objects.contains_key(&id)
            }
        }
    }

    pub(super) fn controller(self, world: &GameLogic) -> Option<u32> {
        match self {
            Self::Object { id, .. } => world.objects.get(&id).and_then(|o| o.owner_player_id),
            Self::Projectile { controller, .. } => controller,
        }
    }
}

/// The source identity and the pose selected by the calling OCL overload.
#[derive(Clone, Copy)]
pub(super) struct OclObjectSource {
    pub(super) actor: OclActor,
    pub(super) team: Team,
    pub(super) veterancy: VeterancyLevel,
    pub(super) orientation: f32,
    pub(super) velocity: Vec3,
    pub(super) origin: Vec3,
    pub(super) primary: OclPrimary,
}

type Birth = (ObjectId, (u64, u64));

#[derive(Clone, Copy)]
enum Member {
    Child,
    Container(Birth),
}

impl Member {
    fn is_child(self) -> bool {
        matches!(self, Self::Child)
    }
}

/// Source properties sampled once per nugget, before container callbacks.
/// Placement and inherited motion must use the same snapshot for every child.
pub(super) struct CreationPlan<'a> {
    transform: Option<Mat4>,
    owner: Option<u32>,
    generic: &'a GenericObjectCreationNugget,
    source: OclObjectSource,
    layer: u8,
    has_physics: bool,
    airborne: bool,
    forward: Vec3,
    hull: Option<(Vec3, Option<generals_sim::body::loose::Loose>)>,
}

impl<'a> CreationPlan<'a> {
    pub(super) fn new(
        world: &GameLogic,
        generic: &'a GenericObjectCreationNugget,
        mut source: OclObjectSource,
        owner: Option<u32>,
        transform: Option<Mat4>,
    ) -> Option<Self> {
        let (layer, has_physics, airborne, forward, hull) = match source.actor {
            OclActor::Object { id, .. } => {
                let object = world.objects.get(&id)?;
                if !generic.name_are_objects && !matches!(source.primary, OclPrimary::Position) {
                    source.orientation = object.get_orientation();
                }
                (
                    object.motion.pathfind_layer,
                    object.authors_behavior_module("PhysicsBehavior"),
                    object.is_above_terrain(),
                    object.thing().get_direction_vector(),
                    generic
                        .name_are_objects
                        .then(|| (object.hull_box(), object.motion.loose.as_deref().copied())),
                )
            }
            OclActor::Projectile { layer, .. } => (layer, true, false, Vec3::X, None),
        };
        if !generic.name_are_objects && owner.is_none() {
            source.team = Team::Neutral;
        }
        Some(Self {
            owner,
            transform,
            generic,
            source,
            layer,
            has_physics,
            airborne,
            forward,
            hull,
        })
    }

    fn position(&self, origin: Vec3) -> Vec3 {
        let offset = &self.generic.offset;
        let local = Vec3::new(offset.x, offset.z, offset.y);
        match self.source.primary {
            OclPrimary::Position => origin + local,
            OclPrimary::Object { .. } => self.transform.map_or(origin + local, |mut matrix| {
                matrix.w_axis = origin.extend(1.);
                matrix.transform_point3(local)
            }),
            OclPrimary::FrozenSource if self.generic.name_are_objects =>
                origin + glam::Mat3::from_rotation_y(self.source.orientation) * local,
            OclPrimary::FrozenSource =>
                crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                    origin, self.forward, (offset.x, offset.y, offset.z)),
        }
    }

    /// The game draws the model name even when the LOD rule skips debris.
    fn pick_child(&self, world: &mut GameLogic, list: &str) -> Option<(&'a str, Option<&'a str>)> {
        let names = &self.generic.names;
        let upper = i32::try_from(names.len().checked_sub(1)?).ok()?;
        let index = usize::try_from(world.timing.logic_random.next_int(0, upper)).ok()?;
        let name = ocl_name_token(names.get(index)?);
        if !self.generic.name_are_objects {
            if world.weapons.warheads.debris_lod.is_debris_skipped() {
                return None;
            }
            return Some(("GenericDebris", Some(name?)));
        }
        let name = name?;
        if !world.definitions.templates.contains_key(name) {
            log::warn!("receiving OCL `{list}` references unadmitted object template `{name}`");
            return None;
        }
        Some((name, None))
    }

    fn physics(&self, object: &Object) -> bool {
        !self.generic.name_are_objects || object.authors_behavior_module("PhysicsBehavior")
    }

    fn configure_debris_mass(&self, object: &mut Object, enhanced: bool) {
        if self.generic.name_are_objects {
            return;
        }
        if self.generic.mass > 0.0 {
            object.motion.physics.physics_mass = self.generic.mass;
        }
        if enhanced && self.generic.mass >= HEAVY_WRECKAGE_MASS {
            object.motion.collision.kill_when_resting_on_ground = false;
        }
    }

    fn initialize(
        &self,
        object: &mut Object,
        model: Option<&str>,
        lifetime_frames: u32,
        frame: u32,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        use generals_sim::object::lifetime::{LifetimeFrameRange, LifetimeTimer};
        let generic = self.generic;
        // Explicit lifetime overrides only an existing native LifetimeUpdate.
        if lifetime_frames != 0 {
            object.set_native_lifetime_range(
                frame,
                LifetimeFrameRange {
                    minimum: lifetime_frames,
                    maximum: lifetime_frames,
                },
                random,
            );
        } else if generic.max_frames > 0 {
            if object.life.native_lifecycle.is_some() || !generic.name_are_objects {
                object.set_native_lifetime_range(
                    frame,
                    LifetimeFrameRange {
                        minimum: generic.min_frames,
                        maximum: generic.max_frames,
                    },
                    random,
                );
            } else {
                let min = i32::try_from(generic.min_frames).unwrap_or(i32::MAX);
                let max = i32::try_from(generic.max_frames).unwrap_or(i32::MAX);
                let delay = u32::try_from(random.next_int(min, max)).unwrap_or(generic.min_frames);
                object.life.demise.lifetime_update =
                    Some(LifetimeTimer::from_delay_frames(frame, delay));
            }
        }
        if let Some(model_name) = model {
            let (anim_initial, anim_flying, anim_final) = if !generic.anim_sets.is_empty() {
                let upper =
                    i32::try_from(generic.anim_sets.len().saturating_sub(1)).unwrap_or(i32::MAX);
                let which = usize::try_from(random.next_int(0, upper))
                    .unwrap_or_default()
                    .min(generic.anim_sets.len() - 1);
                let set = &generic.anim_sets[which];
                (
                    set.anim_initial.clone(),
                    set.anim_flying.clone(),
                    set.anim_final.clone(),
                )
            } else {
                (String::new(), String::new(), String::new())
            };
            object.display.appearance.debris_draw = Some(
                crate::game_logic::object::visual::DebrisDrawState {
                    model_name: model_name.to_owned(),
                    anim_initial,
                    anim_flying,
                    anim_final,
                    fx_final: generic.fx_final.clone(),
                    allow_model_color_change: generic.ok_to_change_model_color,
                    shadow_type: generic.shadow_type,
                }
                .into(),
            );
        }

        // C++ calls BodyModuleInterface::setInitialHealth with a
        // game-logic random percent after the object is created.
        let health_percent = random
            .next_real(generic.min_health, generic.max_health)
            .clamp(0.0, 1.0);
        let target_health = object.body_initial_health() * health_percent;
        object.internal_change_health(target_health - object.active_body_ledger.health.current);

        if generic.invulnerable_time > 0 {
            object.apply_eject_invulnerable_at(
                frame.saturating_add(generic.invulnerable_time),
                frame,
            );
        }

        // A newborn shares the carrier's speed regardless of mass.
        // Queue it beside the separate, mass-dependent launch impulses.
        if generic.disposition.has(DebrisDisposition::INHERIT_VELOCITY)
            && self.has_physics
            && self.physics(object)
        {
            object.queue_velocity_change(self.source.velocity);
        }
    }
    fn finish_motion(
        &self,
        object: &mut Object,
        entry: Member,
        frame: u32,
        random: &game_engine::common::random_value::SessionRandom,
    ) {
        let generic = self.generic;
        // C++ ObjectCreationList.cpp:1197-1220: WHIRLING and FLOATING

        if generic.disposition.has(DebrisDisposition::WHIRLING) && self.physics(object) {
            let intensity = generic.disposition_intensity;
            object.motion.shock.yaw_rate = random.next_real(-intensity, intensity);
            object.motion.shock.roll_rate = random.next_real(-intensity, intensity);
            object.motion.shock.pitch_rate = random.next_real(-intensity, intensity);
        }
        if generic.disposition.has(DebrisDisposition::FLOATING)
            && let Some(float_update) = object.display.collapse.float_update.as_mut()
        {
            float_update.enabled = true;
        }
        if entry.is_child() {
            if generic.fade_in {
                object.start_drawable_fade_in(generic.fade_frames, frame);
            } else if generic.fade_out {
                object.start_drawable_fade_out(generic.fade_frames, frame);
            }
        }
    }
}

impl GameLogic {
    /// One factory boundary for children and their optional container.
    /// A failed callback may already have committed a birth to this list.
    fn create_ocl_birth(
        &mut self,
        plan: &CreationPlan<'_>,
        name: &str,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut ScriptPresentationEffects<'_>,
        created: &mut Vec<Birth>,
    ) -> generals_sim::GameLogicResult<Option<Birth>> {
        match self.create_object_for_owner_or_team_with_birth_checked(
            name,
            plan.source.team,
            plan.owner,
            position,
            interpreter,
            effects,
        ) {
            Ok(birth) => {
                created.extend(birth);
                Ok(birth)
            }
            Err(error) => {
                created.extend(error.committed);
                Err(error.error)
            }
        }
    }

    pub(super) fn create_receiving_ocl_objects(
        &mut self,
        ocl_name: &str,
        plan: &CreationPlan<'_>,
        lifetime_frames: u32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
        created: &mut Vec<Birth>,
    ) -> generals_sim::GameLogicResult<()> {
        let generic = plan.generic;
        let source = &plan.source;
        let actor = source.actor;
        let source_id = actor.id();
        let placement_origin = plan
            .transform
            .map_or(source.origin, |m| m.w_axis.truncate());
        let initial_position = plan.position(placement_origin);
        // reallyCreate constructs the container first, but applies dispositions
        // to it last. A missing definition leaves standalone children.
        let container = if let Some(name) = ocl_name_token(&generic.put_in_container)
            && self.definitions.templates.contains_key(name)
        {
            let Some(birth @ (id, (generation, epoch))) = self.create_ocl_birth(
                plan,
                name,
                Vec3::ZERO,
                interpreter,
                presentation_effects,
                created,
            )?
            else {
                return Ok(());
            };
            if actor.is_current(self)
                && self.spawn_identity_matches(id, generation, epoch)
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.work.producer_id = Some(source_id);
            }
            Some(birth)
        } else {
            None
        };

        let count = usize::try_from(generic.debris_to_generate).unwrap_or_default();
        let entries =
            std::iter::repeat_n(Member::Child, count).chain(container.map(Member::Container));
        for entry in entries {
            if !actor.is_current(self) {
                break;
            }
            let ((created_id, created_birth), model) = if let Member::Container(container) = entry {
                (container, None)
            } else {
                let Some((name, model)) = plan.pick_child(self, ocl_name) else {
                    continue;
                };
                let position = if container.is_some() {
                    Vec3::ZERO
                } else {
                    initial_position
                };
                let Some(birth) = self.create_ocl_birth(
                    plan,
                    name,
                    position,
                    interpreter,
                    presentation_effects,
                    created,
                )?
                else {
                    continue;
                };
                (birth, model)
            };
            let birth_matches = |world: &Self| {
                world.spawn_identity_matches(created_id, created_birth.0, created_birth.1)
            };
            if !birth_matches(self) {
                continue;
            }
            if !actor.is_current(self) {
                if generic.contain_inside_source_object {
                    self.destroy_object_with_effects(created_id, presentation_effects)?;
                }
                return Ok(());
            }

            let spawn_position = if entry.is_child() {
                let Some(position) = self.prepare_ocl_child(
                    plan,
                    (created_id, created_birth),
                    container,
                    placement_origin,
                    presentation_effects,
                )?
                else {
                    continue;
                };
                position
            } else {
                initial_position
            };

            if generic.ignore_primary_obstacle
                && actor.is_current(self)
                && let Some(object) = self.objects.get_mut(&created_id)
                && plan.physics(object)
            {
                object.set_ignore_collisions_with(Some(source_id));
            }
            let inherit_name =
                generic.name_are_objects && self.inherit_ocl_source(created_id, plan);
            if !birth_matches(self) {
                continue;
            }
            if !actor.is_current(self) {
                if generic.contain_inside_source_object {
                    self.destroy_object_with_effects(created_id, presentation_effects)?;
                }
                break;
            }
            let Some(object) = self.objects.get_mut(&created_id) else {
                continue;
            };
            plan.initialize(
                object,
                model,
                lifetime_frames,
                self.timing.frame,
                &self.timing.logic_random,
            );
            let Some(spawn_position) = self.apply_ocl_motion(
                plan,
                (created_id, created_birth),
                spawn_position,
                container.is_some(),
                presentation_effects,
            ) else {
                continue;
            };
            if let Some(object) = self.objects.get_mut(&created_id) {
                plan.finish_motion(object, entry, self.timing.frame, &self.timing.logic_random);
            }
            self.finish_ocl_birth(
                plan,
                (created_id, created_birth),
                spawn_position,
                inherit_name,
                presentation_effects,
            )?;
        }
        Ok(())
    }

    /// Child-only work precedes the common initialization of both children
    /// and their container. A callback can retire either birth.
    fn prepare_ocl_child(
        &mut self,
        plan: &CreationPlan<'_>,
        (created_id, (generation, epoch)): Birth,
        container: Option<Birth>,
        placement_origin: Vec3,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<Vec3>> {
        let generic = plan.generic;
        let actor = plan.source.actor;
        let source_id = actor.id();
        // EMPUpdate.cpp:164-175 reads the producer missile AI's current
        // victim at the pulse frame. The host may retire that missile
        // actor before the authored fade frame, so an EMP child captures
        // the same victim identity while its producer is still live.
        // Resolve a victim only for EMP actors.
        let captures_victim = generic.name_are_objects
            && self
                .objects
                .get(&created_id)
                .is_some_and(Object::has_native_emp_update);
        let source_victim = captures_victim
            .then(|| {
                self.weapons
                    .combat_system
                    .get_projectiles()
                    .get(&source_id)
                    .and_then(|projectile| projectile.target_id)
                    .or_else(|| {
                        self.objects
                            .get(&source_id)
                            .and_then(|source| source.targeting.target)
                    })
            })
            .flatten();
        let Some(child) = self.objects.get_mut(&created_id) else {
            return Ok(None);
        };
        child.work.producer_id = Some(source_id);
        if captures_victim {
            child.targeting.target = source_victim;
        }
        if generic.preserve_layer
            && container.is_none()
            && plan.layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
        {
            self.set_owned_pathfinder_layer(created_id, plan.layer);
        }
        if let Some((cont_id, (container_generation, container_epoch))) = container
            && self.spawn_identity_matches(cont_id, container_generation, container_epoch)
        {
            let _ =
                self.ocl_add_to_container_with_effects(cont_id, created_id, presentation_effects)?;
            if !self.spawn_identity_matches(created_id, generation, epoch) {
                return Ok(None);
            }
            if !actor.is_current(self) {
                return Ok(None);
            }
        }
        // C++ ObjectCreationList.cpp:1371-1378: SpreadFormation queries
        // PartitionManager::findPositionAround(FPF_USE_HIGHEST_LAYER).
        if !generic.spread_formation {
            return Ok(Some(plan.position(placement_origin)));
        }

        let min_radius = self.timing.logic_random.next_real(
            generic.min_distance_a_formation,
            generic.min_distance_b_formation,
        );
        let spread_base = self.find_owned_spread_formation_position(
            placement_origin,
            min_radius,
            generic.max_distance_formation,
        );
        let spawn_position = plan.position(spread_base);
        if container.is_none() {
            self.set_owned_object_position_with_effects(
                created_id,
                spawn_position,
                self.timing.frame,
                presentation_effects,
            );
            if !self.spawn_identity_matches(created_id, generation, epoch) {
                return Ok(None);
            }
        }

        Ok(Some(spawn_position))
    }

    fn finish_ocl_birth(
        &mut self,
        plan: &CreationPlan<'_>,
        (created_id, created_birth): Birth,
        spawn_position: Vec3,
        inherit_name: bool,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let generic = plan.generic;
        let actor = plan.source.actor;
        let birth_matches = |world: &Self| {
            world.spawn_identity_matches(created_id, created_birth.0, created_birth.1)
        };
        if inherit_name {
            if !actor.is_current(self) {
                if generic.contain_inside_source_object && birth_matches(self) {
                    self.destroy_object_with_effects(created_id, presentation_effects)?;
                }
                return Ok(());
            }
            // C++ transfers the original object's script name to the ejected actor.
            if let Some((source, _)) = actor.registered() {
                let _ = self.transfer_script_object_name(source, created_id);
            }
        }
        if !birth_matches(self) {
            return Ok(());
        }
        // C++ ObjectCreationList.cpp:962-969 — ParticleSystem is extra
        // attached fire/smoke. The object still spawns.
        if let Some(particle) = ocl_name_token(&generic.particle_sys_name) {
            let is_shrouded = self.host_fx_object_is_shrouded(created_id.0);
            let _ = self
                .weapons
                .combat_particles
                .attach_named_to_object_with_visibility(
                    created_id,
                    spawn_position,
                    self.timing.frame,
                    particle,
                    is_shrouded,
                    presentation_effects,
                );
        }
        // C++ GenericObjectCreationNugget::doStuffToObj performs
        // containment only after initialization, effects and particle
        // attachment. This bounded route is the retail Overlord / Helix
        // portable-structure case; other container kinds stay guarded.
        if generic.name_are_objects && generic.contain_inside_source_object {
            let admitted = birth_matches(self)
                && actor.registered().is_some_and(|(source, birth)| {
                    self.admit_ocl_portable_structure(
                        source,
                        created_id,
                        birth,
                        created_birth,
                        presentation_effects,
                    )
                });
            if !admitted && birth_matches(self) {
                // C++ reallyCreate returns firstObject even when
                // doStuffToObj schedules that birth for destruction;
                // retain the receipt, but destroy only that birth.
                self.destroy_object_with_effects(created_id, presentation_effects)?;
            }
        }
        // C++ ObjectCreationList.cpp:1243-1284: DiesOnBadLand
        if generic.dies_on_bad_land {
            self.apply_ocl_dies_on_bad_land(created_id, created_birth, presentation_effects);
        }

        Ok(())
    }

    fn inherit_ocl_source(&mut self, created_id: ObjectId, plan: &CreationPlan<'_>) -> bool {
        let source = &plan.source;
        let generic = plan.generic;
        // C++ ObjectCreationList.cpp:985-993: any created object with a
        // SlavedUpdate is enslaved to the source (startSlavedEffects ->
        // UNSELECTABLE), independent of upgrade/OCL spelling.
        if let Some((source, birth)) = source.actor.registered()
            && self
                .objects
                .get(&created_id)
                .is_some_and(|object| object.thing().template.ai.slaved_update_metadata.is_some())
        {
            self.enslave_owned_drone(created_id, source, birth);
        }
        let veterancy_health_bonus = self.rules.combat_rules.veterancy_health_bonus;
        self.with_object_veterancy_feedback_and_locomotors(
            created_id,
            |object, audio, feedback, locomotors| {
                // C++ ObjectCreationList.cpp:996-1006 — inherit rank and
                // transferObjectName only when the created tracker isTrainable.
                // ExperienceTracker::setVeterancyLevel is exact: it replaces
                // (and may lower) the receiving constructor/onCreate rank.
                let inherit_name = generic.inherit_veterancy && object.is_trainable();
                if inherit_name {
                    object.set_exact_veterancy_level_with_health_bonus_table(
                        source.veterancy,
                        &veterancy_health_bonus,
                        audio,
                        feedback,
                        locomotors,
                    );
                }
                inherit_name
            },
        )
        .unwrap_or(false)
    }

    /// Placement can invoke callbacks. Stop if they replace this birth.
    fn apply_ocl_motion(
        &mut self,
        plan: &CreationPlan<'_>,
        (created_id, created_birth): Birth,
        mut spawn_position: Vec3,
        contained: bool,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) -> Option<Vec3> {
        let source = &plan.source;
        let generic = plan.generic;
        let birth_matches = |world: &Self| {
            world.spawn_identity_matches(created_id, created_birth.0, created_birth.1)
        };
        let on_ground = generic
            .disposition
            .has(DebrisDisposition::ON_GROUND_ALIGNED);
        let send_it_out = generic.disposition.has(DebrisDisposition::SEND_IT_OUT);
        let uses_flight = generic.disposition.has(
            DebrisDisposition::RANDOM_FORCE
                | DebrisDisposition::SEND_IT_FLYING
                | DebrisDisposition::SEND_IT_UP,
        );
        let like_existing = generic.disposition.has(DebrisDisposition::LIKE_EXISTING);

        // A flying ObjectNames container takes the source basis before
        // grounding. ModelNames only moves the container at flight time.
        let copy_basis = like_existing || (generic.name_are_objects && contained && uses_flight);
        if copy_basis {
            self.place_ocl_birth(
                created_id,
                spawn_position,
                plan.transform,
                like_existing.then_some(source.orientation),
                presentation_effects,
            );
            if !birth_matches(self) {
                return None;
            }
            if like_existing {
                if plan.airborne
                    && let Some(object) = self.objects.get_mut(&created_id)
                    && plan.physics(object)
                {
                    object.motion.physics_motion.allow_to_fall = true;
                }
                self.apply_ocl_like_existing_structure_grounding(created_id, presentation_effects);
                if !birth_matches(self) {
                    return None;
                }
            }
        }
        // C++ ObjectCreationList.cpp:1061-1072: ON_GROUND_ALIGNED
        if on_ground {
            spawn_position =
                self.apply_ocl_on_ground_aligned(created_id, spawn_position, presentation_effects);
            if !birth_matches(self) {
                return None;
            }
        }

        // C++ ObjectCreationList.cpp:1074-1099: SEND_IT_OUT
        let mut effective_orientation = source.orientation;
        if send_it_out {
            let yaw = self
                .timing
                .logic_random
                .next_real(0.0, std::f32::consts::TAU);
            if let Some(object) = self.objects.get_mut(&created_id) {
                object.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            }
            spawn_position.y = self
                .terrain_height_at(spawn_position)
                .unwrap_or(spawn_position.y);
            self.set_owned_object_position_with_effects(
                created_id,
                spawn_position,
                self.timing.frame,
                presentation_effects,
            );
            if !birth_matches(self) {
                return None;
            }
            if let Some(object) = self.objects.get_mut(&created_id)
                && plan.physics(object)
            {
                plan.configure_debris_mass(object, self.rules.motion_rules.enhanced());
                object.set_extra_friction(generic.extra_friction);
                let horiz = 4.0 * generic.disposition_intensity;
                let fx = self.timing.logic_random.next_real(-horiz, horiz);
                let fy = self.timing.logic_random.next_real(-horiz, horiz);
                object.apply_tick_force(Vec3::new(fx, 0.0, fy), self.timing.frame);
                if generic.orient_in_force_direction {
                    effective_orientation = fy.p_atan2(fx);
                }
            }
        }

        // C++ ObjectCreationList.cpp:1101-1196: SEND_IT_FLYING | SEND_IT_UP | RANDOM_FORCE
        if uses_flight {
            let needs_pose = if generic.name_are_objects {
                !copy_basis && plan.transform.is_some()
            } else {
                contained
            };
            if needs_pose {
                let transform = if generic.name_are_objects {
                    plan.transform
                } else {
                    None
                };
                self.place_ocl_birth(
                    created_id,
                    spawn_position,
                    transform,
                    None,
                    presentation_effects,
                );
                if !birth_matches(self) {
                    return None;
                }
            }
            self.launch_ocl_birth(plan, created_id, effective_orientation);
        } else if generic.name_are_objects
            && !send_it_out
            && let Some(object) = self.objects.get_mut(&created_id)
        {
            object.set_extra_friction(generic.extra_friction);
            if !generic.bounce_sound.is_empty() {
                object.set_bounce_sound(generic.bounce_sound.clone());
            }
        }
        Some(spawn_position)
    }

    fn place_ocl_birth(
        &mut self,
        id: ObjectId,
        position: Vec3,
        basis: Option<Mat4>,
        heading: Option<f32>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        if let Some(mut transform) = basis {
            transform.w_axis = position.extend(1.);
            self.set_owned_object_transform_with_effects(id, transform, self.timing.frame, effects);
        } else {
            if let Some(yaw) = heading
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
            }
            self.set_owned_object_position_with_effects(id, position, self.timing.frame, effects);
        }
    }

    fn launch_ocl_birth(
        &mut self,
        plan: &CreationPlan<'_>,
        created_id: ObjectId,
        effective_orientation: f32,
    ) {
        let generic = plan.generic;
        let actor = plan.source.actor;
        // C++ doStuffToObj guards the whole flight block on the
        // created object having a PhysicsBehavior: a physics-less
        // template still births but draws no force and keeps
        // default bounce/friction properties.
        let boiled = self.rules.motion_rules.enhanced()
            && matches!(actor, OclActor::Object { id, .. }
                    if self.objects.get(&id).is_some_and(|o| o.retired_blast_shell()));
        if let Some(object) = self.objects.get_mut(&created_id)
            && plan.physics(object)
        {
            plan.configure_debris_mass(object, self.rules.motion_rules.enhanced());
            object.set_extra_friction(generic.extra_friction);
            object.set_extra_bounciness(generic.extra_bounciness);
            object.set_allow_bouncing(true);
            // The original assigns the authored bounce sound
            // unconditionally here, even when the token is empty.
            object.set_bounce_sound(generic.bounce_sound.clone());
            let (force, [yaw, roll, pitch]) =
                generic.draw_flight(|lo, hi| self.timing.logic_random.next_real(lo, hi));
            object.apply_tick_force(Vec3::new(force.x, force.z, force.y), self.timing.frame);
            object.motion.shock.yaw_rate = yaw;
            object.motion.shock.roll_rate = roll;
            object.motion.shock.pitch_rate = pitch;
            let orientation = if generic.orient_in_force_direction {
                force.y.p_atan2(force.x)
            } else {
                effective_orientation
            };
            let wreck = generic.name_are_objects
                && self.rules.motion_rules.enhanced()
                && object.is_kind_of(crate::game_logic::KindOf::Hulk);
            if boiled && wreck {
                // Its hull is vapour. There is nothing left to leave.
                object.retire_death_shell();
            } else if wreck {
                // The wreck is the same body as the hull it replaces.
                let (half, moving) = plan.hull.unwrap_or((Vec3::new(10., 4., 6.), None));
                let body = object.set_loose(half);
                if let Some(moving) = moving {
                    *body = moving;
                }
                body.fuel = body.fuel.max(0.8);
                object.publish_loose_velocity();
                // Two hulls in one place would fight and flicker.
                if let OclActor::Object { id, .. } = actor
                    && let Some(shell) = self
                        .objects
                        .get_mut(&id)
                        .filter(|o| o.life.slow_death.is_some())
                {
                    shell.retire_death_shell();
                }
            } else {
                object
                    .set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
            }
        }
    }

    /// Admit the C++ `ContainInsideSourceObject` branch for the native
    /// OverlordContain and HelixContain portable-structure slot only.
    pub(super) fn admit_ocl_portable_structure(
        &mut self,
        source_id: ObjectId,
        child_id: ObjectId,
        source_birth: (u64, u64),
        child_birth: (u64, u64),
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.spawn_identity_matches(source_id, source_birth.0, source_birth.1)
            || !self.spawn_identity_matches(child_id, child_birth.0, child_birth.1)
        {
            return false;
        }
        let Some((admits_portable, occupied)) = self.objects.get(&source_id).map(|source| {
            (
                source.admits_ocl_portable_structure(),
                source.transit.passengers.overlord_portable_occupant,
            )
        }) else {
            return false;
        };
        let Some(child) = self.objects.get(&child_id) else {
            return false;
        };
        if !child.is_kind_of(crate::game_logic::KindOf::PortableStructure)
            || occupied.is_some()
            || !admits_portable
        {
            return false;
        }
        // HelixContain's portable override bypasses normal TransportContain
        // KindOf, relationship, controller, and slot-count checks; the
        // OverlordContain (Slots=1, PORTABLE_STRUCTURE) rider uses the same slot.
        if !self.attach_overlord_portable_with_effects(source_id, child_id, effects) {
            return false;
        }
        if self
            .objects
            .get(&source_id)
            .is_some_and(|source| source.drawable_is_effectively_hidden())
        {
            if let Some(child) = self.objects.get_mut(&child_id) {
                child.set_drawable_hidden(true);
            }
        }
        true
    }
}
