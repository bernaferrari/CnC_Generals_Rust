//! Receiving GenericObjectCreationNugget::reallyCreate for ObjectNames.
use generals_game_domain::math::PortableMath as _;
use super::{GameLogic, OclPrimary, usable_ocl_particle_sys_name};
use crate::game_logic::{ObjectId, ScriptPresentationEffects, Team, VeterancyLevel};
use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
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
pub(super) struct OclObjectSource {
    pub(super) actor: OclActor,
    pub(super) owner: Option<u32>,
    pub(super) team: Team,
    pub(super) veterancy: VeterancyLevel,
    pub(super) orientation: f32,
    pub(super) velocity: Vec3,
    pub(super) origin: Vec3,
    pub(super) primary: OclPrimary,
    pub(super) transform: Option<Mat4>,
}

#[derive(Clone, Copy)]
enum OclObject {
    Child,
    Container(ObjectId, (u64, u64)),
}

fn supports_generic_object_creation(nugget: &GenericObjectCreationNugget) -> bool {
    !nugget.names.is_empty()
}

impl GameLogic {
    pub(super) fn create_receiving_ocl_objects(
        &mut self,
        ocl_name: &str,
        generic: &GenericObjectCreationNugget,
        source: OclObjectSource,
        lifetime_frames: u32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
        created: &mut Vec<(ObjectId, (u64, u64))>,
    ) -> generals_sim::GameLogicResult<()> {
        let OclObjectSource {
            actor,
            owner: source_owner_player_id,
            team: source_team,
            veterancy: source_veterancy,
            orientation: source_orientation,
            velocity: source_velocity,
            origin,
            primary,
            transform: source_transform,
        } = source;
        if !supports_generic_object_creation(generic) {
            log::warn!(
                "receiving OCL `{ocl_name}` skipped unsupported GenericObjectCreationNugget configuration"
            );
            return Ok(());
        }

        let count = usize::try_from(generic.debris_to_generate).unwrap_or_default();
        let upper_pick = match i32::try_from(generic.names.len().saturating_sub(1)) {
            Ok(value) => value,
            Err(_) => return Ok(()),
        };
        let source_id = actor.id();
        let source_matches = |world: &Self| actor.is_current(world);
        if !source_matches(self) {
            return Ok(());
        }
        // Size and motion of the hull a wreck will take over from.
        let source_body = match actor {
            OclActor::Object { id, .. } => self
                .objects
                .get(&id)
                .map(|o| (o.hull_box(), o.motion.loose.as_deref().copied())),
            _ => None,
        };
        let (source_layer, source_has_physics, source_above_terrain) = match actor {
            OclActor::Object { id, .. } => self
                .objects
                .get(&id)
                .map(|o| {
                    (
                        o.motion.pathfind_layer,
                        o.authors_behavior_module("PhysicsBehavior"),
                        o.is_above_terrain(),
                    )
                })
                .unwrap_or((
                    generals_sim::pathfinding::PathfindLayerEnum::Ground as u8,
                    false,
                    false,
                )),
            OclActor::Projectile { layer, .. } => (layer, true, false),
        };

        // reallyCreate allocates the container at the factory pose before
        // choosing any child names. A missing template leaves standalone
        // children, as in the original.
        let container_name = generic.put_in_container.trim();
        let container = if !container_name.is_empty()
            && !container_name.eq_ignore_ascii_case("None")
            && self.definitions.templates.contains_key(container_name)
        {
            match self.create_object_for_owner_or_team_with_birth_checked(
                container_name,
                source_team,
                source_owner_player_id,
                Vec3::ZERO,
                interpreter,
                presentation_effects,
            ) {
                Ok(Some(birth @ (id, (generation, epoch)))) => {
                    created.push(birth);
                    if source_matches(self)
                        && self.spawn_identity_matches(id, generation, epoch)
                        && let Some(object) = self.objects.get_mut(&id)
                    {
                        object.work.producer_id = Some(source_id);
                    }
                    Some(birth)
                }
                Ok(None) => return Ok(()),
                Err(error) => {
                    created.extend(error.committed);
                    return Err(error.error);
                }
            }
        } else {
            None
        };

        // C++ ObjectCreationList.cpp:953-960 uses each axis of an Object
        // overload's transform. Position overload offsets are global.
        let local_offset = Vec3::new(generic.offset.x, generic.offset.z, generic.offset.y);
        let offset = match primary {
            OclPrimary::Position => local_offset,
            OclPrimary::Object { .. } => source_transform.map_or(local_offset, |matrix| {
                matrix.transform_vector3(local_offset)
            }),
            OclPrimary::FrozenSource => {
                glam::Mat3::from_rotation_y(source_orientation) * local_offset
            }
        };
        let placement_origin = source_transform.map_or(origin, |matrix| matrix.w_axis.truncate());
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
        let copy_basis = like_existing || (container.is_some() && uses_flight);

        // doStuffToObj applies to every child after admission, then to
        // the container itself, regardless of whether it accepted a rider.
        let objects = std::iter::repeat_n(OclObject::Child, count)
            .chain(container.map(|(id, birth)| OclObject::Container(id, birth)));
        for entry in objects {
            if !source_matches(self) {
                return Ok(());
            }
            let mut spawn_position = placement_origin + offset;
            let (created_id, created_birth) = match entry {
                OclObject::Container(id, birth) => (id, birth),
                OclObject::Child => {
                    // C++ chooses once per child from ObjectNames using
                    // the game-logic random stream (ObjectCreationList.cpp:1326).
                    let raw_pick = self.timing.logic_random.next_int(0, upper_pick);
                    let Ok(pick) = usize::try_from(raw_pick) else {
                        continue;
                    };
                    let Some(template_name) = generic.names.get(pick) else {
                        continue;
                    };
                    let template_name = template_name.trim();
                    if template_name.is_empty() || template_name.eq_ignore_ascii_case("None") {
                        continue;
                    }
                    if !self.definitions.templates.contains_key(template_name) {
                        log::warn!(
                            "receiving OCL `{ocl_name}` references unadmitted object template `{template_name}`"
                        );
                        continue;
                    }
                    let birth_position = if container.is_some() {
                        Vec3::ZERO
                    } else {
                        spawn_position
                    };
                    match self.create_object_for_owner_or_team_with_birth_checked(
                        template_name,
                        source_team,
                        source_owner_player_id,
                        birth_position,
                        interpreter,
                        presentation_effects,
                    ) {
                        Ok(Some(birth)) => {
                            // Keep the receipt if a callback retired the birth.
                            created.push(birth);
                            birth
                        }
                        Ok(None) => continue,
                        Err(error) => {
                            created.extend(error.committed);
                            return Err(error.error);
                        }
                    }
                }
            };
            let birth_matches = |world: &Self| {
                world.spawn_identity_matches(created_id, created_birth.0, created_birth.1)
            };
            if !birth_matches(self) {
                continue;
            }
            if !source_matches(self) {
                if generic.contain_inside_source_object {
                    self.destroy_object_with_effects(created_id, presentation_effects)?;
                }
                return Ok(());
            }
            if matches!(entry, OclObject::Child) {
                // EMPUpdate.cpp:164-175 reads the producer missile AI's current
                // victim at the pulse frame. The host may retire that missile
                // actor before the authored fade frame, so an EMP child captures
                // the same victim identity while its producer is still live.
                let source_victim = self
                    .weapons.combat_system
                    .get_projectiles()
                    .get(&source_id)
                    .and_then(|projectile| projectile.target_id)
                    .or_else(|| self.objects.get(&source_id).and_then(|source| source.targeting.target));
                let Some(child) = self.objects.get_mut(&created_id) else {
                    return Ok(());
                };
                child.work.producer_id = Some(source_id);
                if child.has_native_emp_update() {
                    child.targeting.target = source_victim;
                }
                if generic.preserve_layer
                    && container.is_none()
                    && source_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                {
                    self.set_owned_pathfinder_layer(created_id, source_layer);
                }
                if let Some((cont_id, (generation, epoch))) = container
                    && self.spawn_identity_matches(cont_id, generation, epoch)
                {
                    let _ = self.ocl_add_to_container_with_effects(
                        cont_id,
                        created_id,
                        presentation_effects,
                    )?;
                    if !birth_matches(self) {
                        continue;
                    }
                    if !source_matches(self) {
                        return Ok(());
                    }
                }
                // C++ ObjectCreationList.cpp:1371-1378: SpreadFormation queries
                // PartitionManager::findPositionAround(FPF_USE_HIGHEST_LAYER).
                if generic.spread_formation {
                    let min_radius = self.timing.logic_random.next_real(
                        generic.min_distance_a_formation,
                        generic.min_distance_b_formation,
                    );
                    let spread_base = self.find_owned_spread_formation_position(
                        placement_origin,
                        min_radius,
                        generic.max_distance_formation,
                    );
                    spawn_position = spread_base + offset;
                    if container.is_none() {
                        self.set_owned_object_position_with_effects(
                            created_id,
                            spawn_position,
                            self.timing.frame,
                            presentation_effects,
                        );
                        if !birth_matches(self) {
                            continue;
                        }
                    }
                }
            }

            if generic.ignore_primary_obstacle
                && source_matches(self)
                && let Some(object) = self.objects.get_mut(&created_id)
                && object.authors_behavior_module("PhysicsBehavior")
            {
                object.set_ignore_collisions_with(Some(source_id));
            }
            // C++ ObjectCreationList.cpp:985-993: any created object with a
            // SlavedUpdate is enslaved to the source (startSlavedEffects ->
            // UNSELECTABLE), independent of upgrade/OCL spelling.
            if let Some((source, birth)) = actor.registered()
                && self
                    .objects
                    .get(&created_id)
                    .is_some_and(|object| object.thing().template.ai.slaved_update_metadata.is_some())
            {
                self.enslave_owned_drone(created_id, source, birth);
            }
            let veterancy_health_bonus = self.rules.combat_rules.veterancy_health_bonus;
            let inherit_name = self
                .with_object_veterancy_feedback_and_locomotors(
                    created_id,
                    |object, audio, feedback, locomotors| {
                        // C++ ObjectCreationList.cpp:996-1006 — inherit rank and
                        // transferObjectName only when the created tracker isTrainable.
                        // ExperienceTracker::setVeterancyLevel is exact: it replaces
                        // (and may lower) the receiving constructor/onCreate rank.
                        let inherit_name = generic.inherit_veterancy && object.is_trainable();
                        if inherit_name {
                            object.set_exact_veterancy_level_with_health_bonus_table(
                                source_veterancy,
                                &veterancy_health_bonus,
                                audio,
                                feedback,
                                locomotors,
                            );
                        }
                        inherit_name
                    },
                )
                .unwrap_or(false);
            if !birth_matches(self) {
                continue;
            }
            if !source_matches(self) {
                if generic.contain_inside_source_object && birth_matches(self) {
                    if let Err(error) =
                        self.destroy_object_with_effects(created_id, presentation_effects)
                    {
                        return Err(error);
                    }
                }
                return Ok(());
            }
            let frame = self.timing.frame;
            if let Some(object) = self.objects.get_mut(&created_id) {
                if lifetime_frames != 0 {
                    // Caller lifetime overrides the nugget lifetime on an
                    // existing LifetimeUpdate only; no timer is synthesized.
                    let _ = object.set_native_lifetime_range(
                        frame,
                        generals_sim::object::lifetime::LifetimeFrameRange {
                            minimum: lifetime_frames,
                            maximum: lifetime_frames,
                        },
                        &self.timing.logic_random,
                    );
                } else if generic.max_frames > 0 && object.life.native_lifecycle.is_some() {
                    object.set_native_lifetime_range(
                        frame,
                        generals_sim::object::lifetime::LifetimeFrameRange {
                            minimum: generic.min_frames,
                            maximum: generic.max_frames,
                        },
                        &self.timing.logic_random,
                    );
                } else if generic.max_frames > 0 {
                    let min_frames = i32::try_from(generic.min_frames).unwrap_or(i32::MAX);
                    let max_frames = i32::try_from(generic.max_frames).unwrap_or(i32::MAX);
                    let chosen_frames = self.timing.logic_random.next_int(min_frames, max_frames);
                    let delay_frames = u32::try_from(chosen_frames).unwrap_or(generic.min_frames);
                    object.life.demise.lifetime_update = Some(
                        generals_sim::object::lifetime::LifetimeTimer::from_delay_frames(
                            frame,
                            delay_frames,
                        ),
                    );
                }

                // C++ calls BodyModuleInterface::setInitialHealth with a
                // game-logic random percent after the object is created.
                let health_percent = self
                    .timing.logic_random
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
                    && source_has_physics
                    && object.authors_behavior_module("PhysicsBehavior")
                {
                    object.queue_velocity_change(source_velocity);
                }
            } else {
                continue;
            }

            // C++ ObjectCreationList.cpp:1023-1051: LIKE_EXISTING
            if like_existing {
                if let Some(mut transform) = source_transform {
                    transform.w_axis = spawn_position.extend(1.0);
                    self.set_owned_object_transform_with_effects(
                        created_id,
                        transform,
                        self.timing.frame,
                        presentation_effects,
                    );
                } else {
                    if let Some(object) = self.objects.get_mut(&created_id) {
                        object.set_orientation_with_partition_owner(
                            source_orientation,
                            &mut self.partition_manager,
                        );
                    }
                    self.set_owned_object_position_with_effects(
                        created_id,
                        spawn_position,
                        self.timing.frame,
                        presentation_effects,
                    );
                }
                if !birth_matches(self) {
                    continue;
                }
                if source_above_terrain
                    && let Some(object) = self.objects.get_mut(&created_id)
                    && object.authors_behavior_module("PhysicsBehavior")
                {
                    object.motion.physics_motion.allow_to_fall = true;
                }
                self.apply_ocl_like_existing_structure_grounding(created_id, presentation_effects);
                if !birth_matches(self) {
                    continue;
                }
            } else if container.is_some() && copy_basis {
                if let Some(mut transform) = source_transform {
                    transform.w_axis = spawn_position.extend(1.0);
                    self.set_owned_object_transform_with_effects(
                        created_id,
                        transform,
                        self.timing.frame,
                        presentation_effects,
                    );
                } else {
                    self.set_owned_object_position_with_effects(
                        created_id,
                        spawn_position,
                        self.timing.frame,
                        presentation_effects,
                    );
                }
                if !birth_matches(self) {
                    continue;
                }
            }

            // C++ ObjectCreationList.cpp:1061-1072: ON_GROUND_ALIGNED
            if on_ground {
                spawn_position = self.apply_ocl_on_ground_aligned(
                    created_id,
                    spawn_position,
                    presentation_effects,
                );
                if !birth_matches(self) {
                    continue;
                }
            }

            // C++ ObjectCreationList.cpp:1074-1099: SEND_IT_OUT
            let mut effective_orientation = source_orientation;
            if send_it_out {
                let yaw = self.timing.logic_random.next_real(0.0, std::f32::consts::TAU);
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
                    continue;
                }
                if let Some(object) = self.objects.get_mut(&created_id)
                    && object.authors_behavior_module("PhysicsBehavior")
                {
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
                if !like_existing && !(container.is_some() && copy_basis) {
                    if let Some(mut transform) = source_transform {
                        transform.w_axis = spawn_position.extend(1.0);
                        self.set_owned_object_transform_with_effects(
                            created_id,
                            transform,
                            self.timing.frame,
                            presentation_effects,
                        );
                    } else if container.is_some() {
                        self.set_owned_object_position_with_effects(
                            created_id,
                            spawn_position,
                            self.timing.frame,
                            presentation_effects,
                        );
                    }
                    if !birth_matches(self) {
                        continue;
                    }
                }
                // C++ doStuffToObj guards the whole flight block on the
                // created object having a PhysicsBehavior: a physics-less
                // template still births but draws no force and keeps
                // default bounce/friction properties.
                let boiled = self.rules.motion_rules.enhanced() && matches!(actor, OclActor::Object { id, .. }
                    if self.objects.get(&id).is_some_and(|o| o.retired_blast_shell()));
                if let Some(object) = self.objects.get_mut(&created_id)
                    && object.authors_behavior_module("PhysicsBehavior")
                {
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
                    if boiled && object.is_kind_of(crate::game_logic::KindOf::Hulk) {
                        // Its hull is vapour. There is nothing left to leave.
                        object.retire_death_shell();
                    } else if self.rules.motion_rules.enhanced() && object.is_kind_of(crate::game_logic::KindOf::Hulk) {
                        // The wreck is the same body as the hull it replaces.
                        let (half, moving) = source_body.unwrap_or((Vec3::new(10., 4., 6.), None));
                        let body = object.set_loose(half);
                        if let Some(moving) = moving {
                            *body = moving;
                        }
                        body.fuel = body.fuel.max(0.8);
                        object.publish_loose_velocity();
                        // Two hulls in one place would fight and flicker.
                        if let OclActor::Object { id, .. } = actor
                            && let Some(shell) = self.objects.get_mut(&id).filter(|o| o.life.slow_death.is_some())
                        {
                            shell.retire_death_shell();
                        }
                    } else {
                        object.set_orientation_with_partition_owner(
                            orientation,
                            &mut self.partition_manager,
                        );
                    }
                }
            } else if !send_it_out {
                if let Some(object) = self.objects.get_mut(&created_id) {
                    object.set_extra_friction(generic.extra_friction);
                    if !generic.bounce_sound.is_empty() {
                        object.set_bounce_sound(generic.bounce_sound.clone());
                    }
                }
            }

            // C++ ObjectCreationList.cpp:1197-1220: WHIRLING and FLOATING
            if let Some(object) = self.objects.get_mut(&created_id) {
                if generic.disposition.has(DebrisDisposition::WHIRLING)
                    && object.authors_behavior_module("PhysicsBehavior")
                {
                    let intensity = generic.disposition_intensity;
                    object.motion.shock.yaw_rate = self.timing.logic_random.next_real(-intensity, intensity);
                    object.motion.shock.roll_rate = self.timing.logic_random.next_real(-intensity, intensity);
                    object.motion.shock.pitch_rate = self.timing.logic_random.next_real(-intensity, intensity);
                }
                if generic.disposition.has(DebrisDisposition::FLOATING)
                    && let Some(float_update) = object.display.collapse.float_update.as_mut()
                {
                    float_update.enabled = true;
                }
                if matches!(entry, OclObject::Child) {
                    if generic.fade_in {
                        object.start_drawable_fade_in(generic.fade_frames, self.timing.frame);
                    } else if generic.fade_out {
                        object.start_drawable_fade_out(generic.fade_frames, self.timing.frame);
                    }
                }
            }
            if inherit_name {
                if !source_matches(self) {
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
                continue;
            }
            // C++ ObjectCreationList.cpp:962-969 — ParticleSystem is extra
            // attached fire/smoke. The object still spawns.
            if let Some(particle) = usable_ocl_particle_sys_name(&generic.particle_sys_name) {
                let is_shrouded = self.host_fx_object_is_shrouded(created_id.0);
                let _ = self
                    .weapons.combat_particles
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
            if generic.contain_inside_source_object {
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
                    if let Err(error) =
                        self.destroy_object_with_effects(created_id, presentation_effects)
                    {
                        return Err(error);
                    }
                }
            }
            // C++ ObjectCreationList.cpp:1243-1284: DiesOnBadLand
            if generic.dies_on_bad_land {
                self.apply_ocl_dies_on_bad_land(created_id, created_birth, presentation_effects);
            }
        }
        Ok(())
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
