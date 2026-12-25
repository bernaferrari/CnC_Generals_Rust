//! Host combat `impl GameLogic` — `ocl_and_scud`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::*;
use generals_sim::object_creation_list::{GenericObjectCreationNugget, ObjectCreationNugget};

#[cfg(test)]
mod receiving_debris_ocl_owner_tests;
mod generic_objects;
use generic_objects::{OclActor, OclObjectSource};
mod technical_gattling_dragon;
#[cfg(test)]
mod tests;

/// Mass at which a debris fragment is heavy enough to remain on the ground
/// instead of being cleaned up when it comes to rest. Retail authors light
/// fine material at 1.2-10 (collapse chunks, drone fragments, small debris)
/// and heavy structural wreckage at 15-60 (building panels at 30-40, tank
/// and vehicle hulls at 20-60), so the line separates the two authored
/// families exactly. Enhanced motion keeps the heavy pieces as persistent
/// irregular wreckage; Classic keeps the retail rest-kill cleanup for all.
pub(crate) const HEAVY_WRECKAGE_MASS: f32 = 15.0;

/// Results already created by an OCL stay committed if a later nugget fails.
/// Receipts retain the birth identity needed by reentrant callers.
pub(crate) struct OclExecutionOutcome {
    pub(crate) created: Vec<(ObjectId, (u64, u64))>,
    pub(crate) error: Option<generals_sim::GameLogicError>,
}

/// The OCL overload controls which source data affects a created object's pose.
#[derive(Clone, Copy)]
pub(in crate::game_logic) enum OclPrimary {
    Object { pre_physics_pose: Option<glam::Mat4> },
    /// A world position with an owning object and an independently supplied angle.
    Position,
    /// Deferred effects that carry the source heading with the recorded origin.
    FrozenSource,
}

impl OclExecutionOutcome {
    fn success(created: Vec<(ObjectId, (u64, u64))>) -> Self {
        Self {
            created,
            error: None,
        }
    }

    fn failure(
        created: Vec<(ObjectId, (u64, u64))>,
        error: generals_sim::GameLogicError,
    ) -> Self {
        Self {
            created,
            error: Some(error),
        }
    }
}

fn usable_ocl_particle_sys_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("none")).then_some(name)
}

impl GameLogic {
    /// Execute a parsed `Weapon.ini` OCL at a source origin.
    ///
    /// C++ `Weapon::fireWeaponTemplate` calls `ObjectCreationList::create`
    /// with the firing object for `FireOCL`, and with the live missile object
    /// for `ProjectileDetonationOCL` (`Weapon.cpp:943-949`,
    /// `MissileAIUpdate.cpp:364-381`).  The host has no simulation `Object`
    /// for every visual projectile, so the caller supplies that object's
    /// frozen team/rank and its fire/impact origin.  References are resolved
    /// only through the receiving session's admitted OCL and object content;
    /// unresolved lists and templates do not select another world's assets.
    /// Object creation runs synchronously against this instance's templates,
    /// RNG, and object ownership.
    pub fn execute_parsed_weapon_ocl_at(
        &mut self,
        ocl_name: &str,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.execute_parsed_weapon_ocl_at_with_effects(
            ocl_name,
            source_id,
            source_team,
            source_veterancy,
            source_orientation,
            source_velocity,
            origin,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn execute_parsed_weapon_ocl_at_with_effects(
        &mut self,
        ocl_name: &str,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.execute_parsed_weapon_ocl_at_with_interpreter_and_effects(
            ocl_name,
            source_id,
            source_team,
            source_veterancy,
            source_orientation,
            source_velocity,
            origin,
            None,
            presentation_effects,
        )
    }

    pub(crate) fn execute_parsed_weapon_ocl_at_with_interpreter_and_effects(
        &mut self,
        ocl_name: &str,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        let outcome = self.execute_parsed_weapon_ocl_with_births(
            ocl_name,
            source_id,
            source_team,
            source_veterancy,
            source_orientation,
            source_velocity,
            origin,
            interpreter,
            presentation_effects,
        );
        if let Some(error) = outcome.error {
            return Err(error);
        }
        Ok(outcome
            .created
            .into_iter()
            .filter_map(|(id, (generation, epoch))| {
                self.spawn_identity_matches(id, generation, epoch).then_some(id)
            })
            .collect())
    }

    pub(crate) fn execute_parsed_weapon_ocl_with_births(
        &mut self,
        ocl_name: &str,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        self.execute_parsed_weapon_ocl_with_secondary_and_births(
            ocl_name, source_id, source_team, source_veterancy, source_orientation,
            source_velocity, origin, None, interpreter, presentation_effects,
        )
    }

    /// Execute with the live secondary source whose position the OCL receives.
    pub(crate) fn execute_parsed_weapon_ocl_with_secondary_and_births(
        &mut self,
        ocl_name: &str,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        secondary: Option<(ObjectId, &crate::assets::LiveDrawPlaybackIdentity)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        self.execute_parsed_weapon_ocl_with_lifetime_and_births(
            ocl_name,
            OclPrimary::FrozenSource,
            source_id,
            source_team,
            source_veterancy,
            source_orientation,
            source_velocity,
            origin,
            secondary,
            0,
            interpreter,
            presentation_effects,
        )
    }

    /// ObjectCreationList::create(list, primary, NULL) on the installed object.
    pub(in crate::game_logic) fn execute_receiving_object_ocl_with_births(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        self.execute_object_ocl_with_pose(ocl_name, id, None, None, interpreter, effects)
    }

    /// ObjectCreationList::create(list, primary, secondary).
    pub(in crate::game_logic) fn execute_receiving_object_ocl_with_secondary(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        secondary: Option<ObjectId>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let secondary = secondary
            .and_then(|id| self.objects.get(&id))
            .map(|object| (object.id, self.live_draw_playback_identity(object)));
        let secondary = secondary.as_ref().map(|(id, identity)| (*id, identity));
        self.execute_object_ocl_with_pose(ocl_name, id, None, secondary, interpreter, effects)
    }

    fn execute_object_ocl_with_pose(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        pre_physics_pose: Option<glam::Mat4>,
        secondary: Option<(ObjectId, &crate::assets::LiveDrawPlaybackIdentity)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let Some(object) = self.objects.get(&id) else {
            return OclExecutionOutcome::success(Vec::new());
        };
        let source_velocity = if object.horizontal_stepped_frame.is_some() {
            Vec3::new(
                object.movement.velocity.x * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
                object.movement.velocity.y,
                object.movement.velocity.z * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
            )
        } else {
            object.movement.velocity
        };
        self.execute_parsed_weapon_ocl_with_lifetime_and_births(
            ocl_name,
            OclPrimary::Object { pre_physics_pose },
            Some(id),
            object.team,
            object.experience.level,
            object.get_orientation(),
            source_velocity,
            object.get_position(),
            secondary,
            0,
            interpreter,
            effects,
        )
    }

    /// ObjectCreationList::create(list, source, position, NULL, INVALID_ANGLE).
    /// Generic nuggets use zero for the omitted angle and receive no matrix.
    pub(in crate::game_logic) fn execute_receiving_positional_ocl_with_births(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        origin: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        self.execute_receiving_positional_ocl_with_angle_and_births(
            ocl_name, id, origin, 0.0, effects,
        )
    }

    /// ObjectCreationList::create(list, source, position, NULL, angle). The
    /// positional overload supplies no source transform matrix; the angle is
    /// child orientation/flight context, not a rotation of the authored offset.
    pub(in crate::game_logic) fn execute_receiving_positional_ocl_with_angle_and_births(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        origin: Vec3,
        angle: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let Some(object) = self.objects.get(&id) else {
            return OclExecutionOutcome::success(Vec::new());
        };
        let source_velocity = if object.horizontal_stepped_frame.is_some() {
            Vec3::new(
                object.movement.velocity.x * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
                object.movement.velocity.y,
                object.movement.velocity.z * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
            )
        } else {
            object.movement.velocity
        };
        self.execute_parsed_weapon_ocl_with_lifetime_and_births(
            ocl_name,
            OclPrimary::Position,
            Some(id),
            object.team,
            object.experience.level,
            angle,
            source_velocity,
            origin,
            None,
            0,
            None,
            effects,
        )
    }

    #[cfg(test)]
    /// ObjectCreationList::create(list, source, position, secondary_pos, INVALID_ANGLE).
    pub(in crate::game_logic) fn execute_receiving_positional_ocl_with_target_and_births(
        &mut self,
        ocl_name: &str,
        id: ObjectId,
        origin: Vec3,
        secondary_pos: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let Some(object) = self.objects.get(&id) else {
            return OclExecutionOutcome::success(Vec::new());
        };
        let actor = OclActor::Object {
            id,
            birth: (object.visual_object_generation, self.visual_world_epoch),
        };
        let team = object.team;
        let veterancy = object.experience.level;
        let velocity = if object.horizontal_stepped_frame.is_some() {
            Vec3::new(
                object.movement.velocity.x * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
                object.movement.velocity.y,
                object.movement.velocity.z * game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL,
            )
        } else {
            object.movement.velocity
        };
        self.execute_ocl_for_actor(
            ocl_name,
            OclPrimary::Position,
            actor,
            team,
            veterancy,
            0.0,
            velocity,
            origin,
            None,
            secondary_pos,
            0,
            None,
            effects,
        )
    }

    /// `ObjectCreationList::create` `lifetimeFrames`: a nonzero caller value
    /// overrides the authored nugget lifetime on an existing LifetimeUpdate
    /// only (ObjectCreationList.cpp:917-933); zero keeps the nugget rule.
    pub(in crate::game_logic) fn execute_parsed_weapon_ocl_with_lifetime_and_births(
        &mut self,
        ocl_name: &str,
        primary: OclPrimary,
        source_id: Option<ObjectId>,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        secondary: Option<(ObjectId, &crate::assets::LiveDrawPlaybackIdentity)>,
        lifetime_frames: u32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let Some(id) = source_id else {
            return OclExecutionOutcome::success(Vec::new());
        };
        let Some(object) = self.objects.get(&id) else {
            return OclExecutionOutcome::success(Vec::new());
        };
        let actor = OclActor::Object {
            id,
            birth: (object.visual_object_generation, self.visual_world_epoch),
        };
        self.execute_ocl_for_actor(
            ocl_name, primary, actor, source_team, source_veterancy, source_orientation,
            source_velocity, origin, secondary, None, lifetime_frames, interpreter, presentation_effects,
        )
    }

    fn execute_ocl_for_actor(
        &mut self,
        ocl_name: &str,
        primary: OclPrimary,
        actor: OclActor,
        source_team: Team,
        source_veterancy: VeterancyLevel,
        source_orientation: f32,
        source_velocity: Vec3,
        origin: Vec3,
        secondary: Option<(ObjectId, &crate::assets::LiveDrawPlaybackIdentity)>,
        secondary_pos: Option<Vec3>,
        lifetime_frames: u32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        let ocl_name = ocl_name.trim();
        if ocl_name.is_empty() || ocl_name.eq_ignore_ascii_case("None") || !actor.is_current(self) {
            return OclExecutionOutcome::success(Vec::new());
        }
        let source_id = actor.registered().map(|(id, _)| id);
        let Some(ocl) = self.object_creation_list_definition(ocl_name) else {
            if !matches!(primary, OclPrimary::Object { .. }) {
                log::warn!("receiving OCL `{ocl_name}` was not admitted for this GameLogic");
            }
            return OclExecutionOutcome::success(Vec::new());
        };

        // C++ ObjectCreationList.cpp:1524-1534 walks the nuggets in order.
        // Unsupported nuggets do not discard earlier results or later nuggets.
        // Reentrant callbacks may remove the captured source or reuse its ID.
        // Check the original birth before each subsequent nugget.
        let mut created = Vec::new();
        for nugget in ocl.nuggets() {
            if !actor.is_current(self) {
                break;
            }
            let generic = match nugget {
                ObjectCreationNugget::Generic(generic) => generic,
                ObjectCreationNugget::ApplyRandomForce(force) => {
                    if matches!(primary, OclPrimary::Object { .. })
                        && let Some(object) = source_id.and_then(|id| self.objects.get_mut(&id))
                        && object.authors_behavior_module("PhysicsBehavior")
                    {
                        let applied = force.draw_force(|lo, hi| self.logic_random.next_real(lo, hi));
                        object.apply_physics_force(
                            Vec3::new(applied.x, applied.z, applied.y),
                            self.frame,
                        );
                        let [yaw, roll, pitch] =
                            force.draw_spin(|lo, hi| self.logic_random.next_real(lo, hi));
                        object.shock.yaw_rate = yaw;
                        object.shock.roll_rate = roll;
                        object.shock.pitch_rate = pitch;
                    }
                    continue;
                }
                ObjectCreationNugget::FireWeapon(fire) => {
                    let position = secondary_pos.or_else(|| {
                        secondary.as_ref().and_then(|(id, identity)| {
                            self.objects.get(id)
                                .filter(|object| self.live_draw_playback_identity(object) == **identity)
                                .map(|object| object.get_position())
                        })
                    });
                    if let (Some(source), Some(position), Some(weapon)) =
                        (source_id, position, fire.weapon.as_deref())
                    {
                        if let Err(error) = self.fire_owned_temporary_weapon_at(source, weapon, position, presentation_effects) {
                            return OclExecutionOutcome::failure(created, error);
                        }
                    }
                    continue;
                }
                ObjectCreationNugget::DeliverPayload(delivery) => {
                    let target = secondary_pos
                        .or_else(|| {
                            secondary.as_ref().and_then(|(id, identity)| {
                                self.objects
                                    .get(id)
                                    .filter(|object| {
                                        self.live_draw_playback_identity(object) == **identity
                                    })
                                    .map(|object| object.get_position())
                            })
                        })
                        .unwrap_or(origin);
                    let source_owner_player_id = actor.controller(self);
                    if let Err(error) = self.execute_receiving_deliver_payload_nugget(
                        ocl_name,
                        actor,
                        source_owner_player_id,
                        source_team,
                        origin,
                        target,
                        delivery,
                        interpreter,
                        presentation_effects,
                        &mut created,
                    ) {
                        return OclExecutionOutcome::failure(created, error);
                    }
                    continue;
                }
                ObjectCreationNugget::Attack(attack) => {
                    let target = secondary_pos
                        .or_else(|| {
                            secondary.as_ref().and_then(|(id, identity)| {
                                self.objects
                                    .get(id)
                                    .filter(|object| {
                                        self.live_draw_playback_identity(object) == **identity
                                    })
                                    .map(|object| object.get_position())
                            })
                        })
                        .unwrap_or(origin);
                    if let Some(source) = source_id {
                        self.execute_receiving_attack_nugget(
                            source,
                            target,
                            attack,
                            presentation_effects,
                        );
                    }
                    continue;
                }
            };
            if !generic.name_are_objects && generic.debris_to_generate == 0 {
                continue;
            }
            // reallyCreate checks the current controller for each nugget,
            // before reserving a container or drawing from the logic RNG.
            let source_owner_player_id = actor.controller(self);
            if generic.requires_live_player
                && !source_owner_player_id
                    .and_then(|owner| self.players.get(&owner))
                    .is_some_and(Player::is_active)
            {
                continue;
            }
            if generic.contain_inside_source_object
                && !source_id.is_some_and(|source_id| {
                    self.objects
                        .get(&source_id)
                        .is_some_and(|source| source.admits_ocl_portable_structure())
                })
            {
                log::warn!(
                    "receiving OCL `{ocl_name}` skipped unsupported ContainInsideSourceObject container"
                );
                continue;
            }
            if generic.contain_inside_source_object
                && !generic.names.iter().all(|name| {
                    // Resolve this session's admitted payload definition
                    // before reading its KindOf (creation would do the same).
                    let name = name.trim();
                    self.ensure_host_spawn_template(name);
                    self.templates.get(name).is_some_and(|template| {
                        template.is_kind_of(crate::game_logic::KindOf::PortableStructure)
                    })
                })
            {
                // The ordinary TransportContain rider path is still
                // unsupported here; don't create-and-destroy its child.
                log::warn!(
                    "receiving OCL `{ocl_name}` skipped unsupported non-portable ContainInsideSourceObject candidate"
                );
                continue;
            }
            let source_transform = if let OclPrimary::Object { pre_physics_pose } = primary {
                pre_physics_pose.or_else(|| {
                    source_id.and_then(|id| self.objects.get(&id)).map(Object::get_transform_matrix)
                })
            } else {
                None
            };
            // The object overload checks altitude from raw terrain. The
            // explicit position overload has no source-altitude gate.
            if generic.skip_if_significantly_airborne
                && !matches!(primary, OclPrimary::Position)
            {
                let above = if let Some(transform) = source_transform {
                    let position = transform.w_axis.truncate();
                    let object = source_id.and_then(|id| self.objects.get(&id));
                    let ground = self.terrain_ground_height_at(position)
                        .unwrap_or_else(|| object.map_or(position.y, |object| object.ground_height));
                    object.map_or_else(
                        || position.y - ground > -9.0 * self.physics_definitions.effective.gravity,
                        |object| object.height_treats_as_airborne(position.y - ground),
                    )
                } else {
                    let terrain_y = self.terrain_height_at(origin).unwrap_or(origin.y);
                    crate::game_logic::host_usa_pilot::is_significantly_above_terrain(
                        origin.y - terrain_y,
                    )
                };
                if above {
                    continue;
                }
            }
            if !generic.name_are_objects {
                let debris = self.execute_receiving_create_debris(
                    generic,
                    actor,
                    source_owner_player_id,
                    source_orientation,
                    source_velocity,
                    source_team,
                    origin,
                    matches!(primary, OclPrimary::Position).then_some(source_orientation),
                    source_transform,
                    lifetime_frames,
                    interpreter,
                    presentation_effects,
                );
                created.extend(debris.created);
                if let Some(error) = debris.error {
                    return OclExecutionOutcome::failure(created, error);
                }
                continue;
            }
            let source = OclObjectSource {
                actor,
                owner: source_owner_player_id,
                team: source_team,
                veterancy: source_veterancy,
                orientation: source_orientation,
                velocity: source_velocity,
                origin,
                primary,
                transform: source_transform,
            };
            if let Err(error) = self.create_receiving_ocl_objects(
                ocl_name,
                generic,
                source,
                lifetime_frames,
                interpreter,
                presentation_effects,
                &mut created,
            ) {
                return OclExecutionOutcome::failure(created, error);
            }
        }
        OclExecutionOutcome::success(created)
    }

    /// C++ ObjectCreationList.cpp:1061-1072: `ON_GROUND_ALIGNED` queries the
    /// highest destination layer at z=99999, assigns a random yaw, adds +1.0
    /// above non-ground layers (bridges/walls), sets layer and position.
    pub(super) fn apply_ocl_on_ground_aligned(
        &mut self,
        id: ObjectId,
        pos: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Vec3 {
        let (layer, y) = {
            let view = crate::game_logic::game_logic::FlightTerrainView {
                grid: &self.pathfinding_system.grid,
                logical: Some(self.world_services.terrain().as_ref()),
                terrain: self.terrain.as_ref(),
            };
            let raw_ground = view.raw_ground(pos, pos.y);
            let probe = Vec3::new(pos.x, 99_999.0, pos.z);
            let layer = view.highest_layer(probe, raw_ground, false);
            let mut y = view.grid.layer_height_clipped(pos, layer, raw_ground);
            if layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
                y += 1.0;
            }
            (layer, y)
        };
        let yaw = self.logic_random.next_real(0.0, std::f32::consts::TAU);
        if let Some(object) = self.objects.get_mut(&id) {
            object.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
        }
        self.set_owned_pathfinder_layer(id, layer);
        let placed = Vec3::new(pos.x, y, pos.z);
        self.set_owned_object_position_with_effects(id, placed, self.frame, effects);
        placed
    }

    /// C++ ObjectCreationList.cpp:1041-1051: `LIKE_EXISTING` structures flatten
    /// terrain underneath, snap to the flattened ground height, and stamp into
    /// the pathfind map.
    pub(super) fn apply_ocl_like_existing_structure_grounding(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self
            .objects
            .get(&id)
            .is_some_and(|object| object.is_kind_of(KindOf::Structure))
        {
            return;
        }
        if !self.flatten_and_snap_structure_terrain(id, effects) {
            return;
        }
        self.block_structure_object_path(id);
        if let Some(object) = self.objects.get(&id)
            && object.is_kind_of(KindOf::WalkOnTopOfWall)
        {
            let height = self.pathfind_ai_rules().wall_height;
            self.pathfinding_system
                .add_wall_piece_from_object(object, height);
        }
    }

    /// C++ ObjectCreationList.cpp:1243-1284: `DiesOnBadLand` floods objects
    /// that materialize underwater on ground layer, and kills objects on
    /// off-map, cliff, water, or impassable cells.
    pub(super) fn apply_ocl_dies_on_bad_land(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return;
        }
        let Some((position, layer)) = self
            .objects
            .get(&id)
            .map(|object| (object.get_position(), object.pathfind_layer))
        else {
            return;
        };
        if layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            && self.water_surface_at(position).is_some_and(|water| {
                self.is_underwater_at(position) && position.y <= water + 10.0
            })
        {
            let _ = self.apply_owned_damage_with_effects(
                id,
                crate::game_logic::host_partition_collision_physics_residual::PHYSICS_HUGE_DAMAGE_AMOUNT_RESIDUAL,
                None,
                crate::game_logic::combat::DamageType::Water,
                crate::game_logic::host_usa_pilot::HostDeathType::Flooded,
                None,
                &crate::game_logic::DamageHitContext::default(),
                effects,
            );
        }
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return;
        }
        let Some((position, layer)) = self
            .objects
            .get(&id)
            .map(|object| (object.get_position(), object.pathfind_layer))
        else {
            return;
        };
        let offmap = crate::game_logic::host_deliver_payload::is_off_map_residual(
            position,
            self.world_min.x,
            self.world_min.z,
            self.world_max.x,
            self.world_max.z,
        );
        let grid = &self.pathfinding_system.grid;
        let cell = grid.world_to_grid(position);
        use generals_sim::pathfinding::PathfindCellType;
        let kind = if !grid.is_valid_pos(cell) {
            PathfindCellType::Impassable
        } else if layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
            grid.cell_type(cell)
        } else {
            grid.layer_cell_type(layer, cell)
                .unwrap_or(PathfindCellType::Impassable)
        };
        if offmap
            || matches!(
                kind,
                PathfindCellType::Cliff | PathfindCellType::Water | PathfindCellType::Impassable
            )
        {
            let _ = self.apply_owned_kill_with_effects(
                id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            );
        }
    }

    /// Unified OCL `PutInContainer` / `DeliverPayload` containment admission
    /// supporting ParachuteContain and Transport/OpenContain modules.
    pub(super) fn ocl_add_to_container_with_effects(
        &mut self,
        container_id: ObjectId,
        rider_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::ContainModuleKind;

        let Some(kind) = self
            .objects
            .get(&container_id)
            .map(|c| c.thing().template.contain_module.kind)
        else {
            return Ok(false);
        };
        match kind {
            ContainModuleKind::Parachute => {
                if self.parachute_can_contain(container_id, rider_id) {
                    self.attach_parachute_rider_owned(container_id, rider_id, effects)?;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            ContainModuleKind::Transport | ContainModuleKind::Garrison => {
                let valid = self.objects.get(&container_id).zip(self.objects.get(&rider_id)).is_some_and(
                    |(container, rider)| {
                        let data = &container.thing().template.contain_module;
                        if !data.leftover_kind_masks_admit(rider.kind_of_cpp_mask()) {
                            return false;
                        }
                        let capacity = container
                            .max_transport
                            .max(data.slots.unwrap_or(0) as usize);
                        capacity == 0 || container.occupants.len() < capacity
                    },
                );
                if !valid {
                    return Ok(false);
                }
                Ok(self.reinforcement_add_to_contain_with_effects(container_id, rider_id, effects))
            }
            _ => Ok(false),
        }
    }

    /// C++ DeliverPayloadNugget::create (ObjectCreationList.cpp:256-495).
    #[allow(clippy::too_many_arguments)]
    fn execute_receiving_deliver_payload_nugget(
        &mut self,
        ocl_name: &str,
        actor: OclActor,
        owner_player_id: Option<u32>,
        source_team: Team,
        origin: Vec3,
        target: Vec3,
        delivery: &generals_sim::object_creation_list::DeliverPayloadNugget,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        created: &mut Vec<(ObjectId, (u64, u64))>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_artillery_barrage_flight::{
            ArtilleryPayload, HostArtilleryBarrageFlightData, VisibleArtilleryPayload,
        };
        use crate::game_logic::special_power_strikes::ArtilleryBarrageScienceTier;
        use game_engine::common::game_common::SECONDS_PER_LOGICFRAME_REAL;
        use game_engine::common::thing::deliver_payload_ai_data::DeliverPayloadAIUpdateModuleData;
        use generals_sim::object_creation_list::DeliverPayloadNugget;

        let transport_name = delivery.transport_name.trim();
        if transport_name.is_empty() || !self.templates.contains_key(transport_name) {
            log::warn!(
                "receiving OCL `{ocl_name}` DeliverPayload transport `{transport_name}` is not admitted"
            );
            return Ok(());
        }
        let source_id = actor.id();
        let team = if owner_player_id.is_some() {
            source_team
        } else {
            Team::Neutral
        };
        let to_cpp = |p: Vec3| Vec3::new(p.x, p.z, p.y);
        let to_host = |p: Vec3| Vec3::new(p.x, p.z, p.y);
        let primary_cpp = to_cpp(origin);
        let secondary_cpp = to_cpp(target);
        let count = i32::try_from(delivery.formation_size.max(1)).unwrap_or(1);

        let container_name = delivery.put_in_container_name.trim();
        let has_container_template = !container_name.is_empty()
            && !container_name.eq_ignore_ascii_case("None")
            && self.templates.contains_key(container_name);

        for formation_index in 0..count {
            if !actor.is_current(self) {
                break;
            }
            let error_sample = (formation_index > 0 && delivery.error_radius > 1.0).then(|| {
                (
                    self.logic_random.next_real(0.0, delivery.error_radius),
                    self.logic_random.next_real(0.0, std::f32::consts::TAU),
                )
            });
            let pose = DeliverPayloadNugget::formation_flight_pose(
                &primary_cpp,
                &secondary_cpp,
                formation_index,
                count,
                delivery.formation_spacing,
                delivery.convergence_factor,
                delivery.data.dist_to_target,
                error_sample,
            );
            let mut start_pos = to_host(pose.start_pos);
            let move_to_pos = to_host(pose.move_to_pos);
            let target_pos = to_host(pose.target_pos);

            let (tid, t_birth) = match self.create_object_for_owner_or_team_with_birth_checked(
                transport_name,
                team,
                owner_player_id,
                start_pos,
                interpreter,
                effects,
            ) {
                Ok(Some(birth)) => {
                    created.push(birth);
                    birth
                }
                Ok(None) => return Ok(()),
                Err(error) => {
                    created.extend(error.committed);
                    return Err(error.error);
                }
            };
            if !self.spawn_identity_matches(tid, t_birth.0, t_birth.1) {
                continue;
            }

            let delay_frames = if delivery.delay_delivery_frames_max > 0 {
                let max_delay = delivery.delay_delivery_frames_max.min(i32::MAX as u32) as i32;
                self.logic_random.next_int(0, max_delay).max(0) as u32
            } else {
                0
            };

            let (wing_physics, door_delay, preferred_height, speed_per_frame) = {
                let Some(object) = self.objects.get_mut(&tid) else {
                    continue;
                };
                object.note_producer(source_id);
                object.set_script_targetable(true);
                object.bind_special_power_completion_creator(if formation_index == 0 {
                    source_id.0
                } else {
                    generals_game_domain::primitives::INVALID_ID
                });
                let wing_physics = object.loco_appearance == crate::game_logic::LocomotorAppearance::Wings
                    && object.selected_locomotor_definition.is_some()
                    && object.authors_behavior_module("PhysicsBehavior")
                    && object.authors_behavior_module("DeliverPayloadAIUpdate");
                let orient = if wing_physics { -pose.orient } else { pose.orient };
                object.set_orientation_with_partition_owner(orient, &mut self.partition_manager);
                if delivery.start_at_max_speed && object.authors_behavior_module("PhysicsBehavior") {
                    let direction = object.unit_direction_vector_2d();
                    let speed = object.effective_max_speed() * SECONDS_PER_LOGICFRAME_REAL;
                    let force = speed * object.physics_get_mass();
                    object.apply_motive_force(
                        Vec3::new(direction.x, 0.0, direction.y) * force,
                        self.frame,
                    );
                }
                let door_delay = object
                    .get_template()
                    .authored_module_data::<DeliverPayloadAIUpdateModuleData>(
                        "DeliverPayloadAIUpdate",
                    )
                    .map_or(0, |module| module.door_delay);
                let speed_per_frame = object.effective_max_speed() * SECONDS_PER_LOGICFRAME_REAL;
                (
                    wing_physics,
                    door_delay,
                    object.loco_preferred_height,
                    speed_per_frame,
                )
            };

            if delivery.start_at_preferred_height {
                start_pos.y = self.raw_terrain_ground_height_at(start_pos) + preferred_height;
                if !self.set_owned_object_position_with_effects(
                    tid,
                    start_pos,
                    self.frame,
                    effects,
                ) {
                    continue;
                }
            }
            if !self.spawn_identity_matches(tid, t_birth.0, t_birth.1) {
                continue;
            }

            // Configure DeliverPayloadAIUpdate flight continuation on the transport.
            let mut flight = HostArtilleryBarrageFlightData::start(
                start_pos,
                move_to_pos,
                ArtilleryBarrageScienceTier::Level1,
            );
            flight.aim = target_pos;
            flight.delivery_distance = delivery.data.dist_to_target;
            flight.pre_open_distance = delivery.data.pre_open_distance;
            flight.speed_per_frame = speed_per_frame;
            flight.self_destruct_on_departure = delivery.data.self_destruct_object;
            flight.map_min = self.world_min;
            flight.map_max = self.world_max;
            flight.reinforcement_drop_offset = Vec3::new(
                delivery.data.drop_offset.x,
                delivery.data.drop_offset.z,
                delivery.data.drop_offset.y,
            );
            flight.reinforcement_drop_variance = Vec3::new(
                delivery.data.drop_variance.x,
                delivery.data.drop_variance.z,
                delivery.data.drop_variance.y,
            );
            if delay_frames > 0 {
                flight.delay_until_frame = self.frame.wrapping_add(delay_frames);
            }
            if !delivery.data.visible_payload_template_name.as_str().is_empty()
                && let Some(weapon) = delivery.data.visible_payload_weapon_template.clone()
            {
                flight.payload = Some(ArtilleryPayload::Visible(VisibleArtilleryPayload {
                    object: delivery.data.visible_payload_template_name.as_str().to_owned(),
                    weapon,
                    bone: delivery.data.visible_drop_bone_name.as_str().to_owned(),
                    subobject: delivery.data.visible_sub_object_name.as_str().to_owned(),
                    inherit_velocity: delivery.data.inherit_transport_velocity,
                }));
            } else if !delivery.payload.is_empty() {
                flight.payload = Some(ArtilleryPayload::ReinforcementPassengers);
            }
            flight.start_authored_delivery(
                door_delay,
                delivery.data.drop_delay,
                delivery.data.max_attempts,
            );
            if wing_physics {
                flight.enable_wing_physics();
            }
            if let Some(object) = self.objects.get_mut(&tid) {
                object.artillery_barrage_transport = Some(Box::new(flight));
            }
            if wing_physics {
                self.issue_artillery_aircraft_move(tid, move_to_pos);
            }
            self.artillery_barrage_flight_reg.record_transport();

            // C++ ObjectCreationList.cpp:414-417: only formation 0 gets a delivery decal.
            if formation_index == 0 {
                self.create_authored_delivery_decal(tid, target_pos, &delivery.data, effects);
            }

            // C++ ObjectCreationList.cpp:426-487: create payloads and load into
            // optional PutInContainer, then into transport.
            for item in &delivery.payload {
                let payload_name = item.payload_name.trim();
                if payload_name.is_empty() || !self.templates.contains_key(payload_name) {
                    log::warn!(
                        "receiving OCL `{ocl_name}` DeliverPayload payload `{payload_name}` is not admitted"
                    );
                    return Ok(());
                }
                let count_i = item.payload_count.max(0);
                for i in 0..count_i {
                    let (pid, p_birth) = match self.create_object_for_owner_or_team_with_birth_checked(
                        payload_name,
                        team,
                        owner_player_id,
                        start_pos,
                        interpreter,
                        effects,
                    ) {
                        Ok(Some(birth)) => birth,
                        Ok(None) => continue,
                        Err(error) => {
                            created.extend(error.committed);
                            return Err(error.error);
                        }
                    };
                    if !self.spawn_identity_matches(pid, p_birth.0, p_birth.1) {
                        continue;
                    }
                    if let Some(payload_obj) = self.objects.get_mut(&pid) {
                        payload_obj.note_producer(tid);
                        payload_obj.bind_special_power_completion_creator(
                            if formation_index == 0 && i == 0 {
                                source_id.0
                            } else {
                                generals_game_domain::primitives::INVALID_ID
                            },
                        );
                    }
                    let mut item_to_load = pid;
                    if has_container_template {
                        if let Some((cid, c_birth)) =
                            match self.create_object_for_owner_or_team_with_birth_checked(
                                container_name,
                                team,
                                owner_player_id,
                                start_pos,
                                interpreter,
                                effects,
                            ) {
                                Ok(res) => res,
                                Err(error) => {
                                    created.extend(error.committed);
                                    return Err(error.error);
                                }
                            }
                            && self.spawn_identity_matches(cid, c_birth.0, c_birth.1)
                        {
                            if let Some(cont_obj) = self.objects.get_mut(&cid) {
                                cont_obj.note_producer(tid);
                                cont_obj.bind_special_power_completion_creator(
                                    if formation_index == 0 && i == 0 {
                                        source_id.0
                                    } else {
                                        generals_game_domain::primitives::INVALID_ID
                                    },
                                );
                            }
                            if self.ocl_add_to_container_with_effects(cid, pid, effects)? {
                                item_to_load = cid;
                            }
                        }
                    }
                    if self.spawn_identity_matches(tid, t_birth.0, t_birth.1) {
                        let _ = self.ocl_add_to_container_with_effects(tid, item_to_load, effects)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Receiving-session implementation of authored CreateDebris supporting
    /// all C++ GenericObjectCreationNugget dispositions and options
    /// (ObjectCreationList.cpp:910-1407).
    #[allow(clippy::too_many_arguments)]
    fn execute_receiving_create_debris(
        &mut self,
        generic: &GenericObjectCreationNugget,
        actor: OclActor,
        owner_player_id: Option<u32>,
        flight_orientation: f32,
        source_velocity: Vec3,
        source_team: Team,
        origin: Vec3,
        positional_orientation: Option<f32>,
        source_transform: Option<glam::Mat4>,
        lifetime_frames: u32,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        use generals_sim::debris::DebrisDisposition as D;

        if generic.debris_to_generate <= 0 || generic.names.is_empty() {
            return OclExecutionOutcome::success(Vec::new());
        }
        if !self.templates.contains_key("GenericDebris") {
            log::warn!(
                "receiving CreateDebris requires the admitted GenericDebris template; no fallback object geometry was created"
            );
            return OclExecutionOutcome::success(Vec::new());
        }
        let source_id = actor.id();
        let (source_layer, source_forward, source_orientation, source_has_physics, source_above_terrain) =
            match actor {
                OclActor::Object { id, .. } => {
                    let Some(source) = self.objects.get(&id) else {
                        return OclExecutionOutcome::success(Vec::new());
                    };
                    (
                        source.pathfind_layer,
                        source.thing().get_direction_vector(),
                        source.get_orientation(),
                        source.authors_behavior_module("PhysicsBehavior"),
                        source.is_above_terrain(),
                    )
                }
                OclActor::Projectile { layer, .. } => (
                    layer,
                    Vec3::X,
                    flight_orientation,
                    true,
                    false,
                ),
            };
        let team = if owner_player_id.is_some() {
            source_team
        } else {
            Team::Neutral
        };
        let orientation = positional_orientation.unwrap_or(source_orientation);

        let mut created = Vec::new();
        // C++ reallyCreate creates PutInContainer first and sets firstObject = container.
        let container_name = generic.put_in_container.trim();
        let container = if !container_name.is_empty()
            && !container_name.eq_ignore_ascii_case("None")
            && self.templates.contains_key(container_name)
        {
            match self.create_object_for_owner_or_team_with_birth_checked(
                container_name,
                team,
                owner_player_id,
                Vec3::ZERO,
                interpreter,
                presentation_effects,
            ) {
                Ok(Some(birth @ (cid, (generation, epoch)))) => {
                    created.push(birth);
                    if self.spawn_identity_matches(cid, generation, epoch)
                        && let Some(object) = self.objects.get_mut(&cid)
                    {
                        object.producer_id = Some(source_id);
                    }
                    Some(birth)
                }
                Ok(None) => return OclExecutionOutcome::success(created),
                Err(error) => {
                    created.extend(error.committed);
                    return OclExecutionOutcome::failure(created, error.error);
                }
            }
        } else {
            None
        };

        let local_offset = Vec3::new(generic.offset.x, generic.offset.z, generic.offset.y);
        let compute_position = |base_origin: Vec3| -> Vec3 {
            if let Some(matrix) = source_transform {
                let mut m = matrix;
                m.w_axis = base_origin.extend(1.0);
                m.transform_point3(local_offset)
            } else if positional_orientation.is_some() {
                base_origin + local_offset
            } else {
                crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                    base_origin,
                    source_forward,
                    (generic.offset.x, generic.offset.y, generic.offset.z),
                )
            }
        };
        let base_origin = source_transform.map_or(origin, |m| m.w_axis.truncate());
        let like_existing = generic.disposition.has(D::LIKE_EXISTING);
        let on_ground = generic.disposition.has(D::ON_GROUND_ALIGNED);
        let send_it_out = generic.disposition.has(D::SEND_IT_OUT);
        let uses_flight = generic
            .disposition
            .has(D::SEND_IT_FLYING | D::SEND_IT_UP | D::RANDOM_FORCE);

        let count = u32::try_from(generic.debris_to_generate).unwrap_or_default();
        // Run all debris children, then the container (if any) at the end.
        #[derive(Clone, Copy)]
        enum DebrisEntry {
            Child,
            Container(ObjectId, (u64, u64)),
        }
        let entries = std::iter::repeat_n(DebrisEntry::Child, count as usize)
            .chain(container.map(|(cid, birth)| DebrisEntry::Container(cid, birth)));

        for entry in entries {
            if !actor.is_current(self) {
                break;
            }
            let (id, birth, selected_model): (ObjectId, (u64, u64), Option<String>) = match entry {
                DebrisEntry::Container(cid, birth) => (cid, birth, None),
                DebrisEntry::Child => {
                    // C++ selects ModelNames before calling GameLODManager::isDebrisSkipped.
                    let upper =
                        i32::try_from(generic.names.len().saturating_sub(1)).unwrap_or(i32::MAX);
                    let pick = usize::try_from(self.logic_random.next_int(0, upper))
                        .unwrap_or_default()
                        .min(generic.names.len() - 1);
                    if self.debris_lod.is_debris_skipped() {
                        continue;
                    }
                    let model_name = generic.names[pick].trim();
                    if model_name.is_empty() || model_name.eq_ignore_ascii_case("none") {
                        log::warn!(
                            "receiving CreateDebris selected an empty model name; item skipped"
                        );
                        continue;
                    }
                    let birth_position = if container.is_some() {
                        Vec3::ZERO
                    } else {
                        compute_position(base_origin)
                    };
                    let creation = self.create_object_for_owner_or_team_with_birth_checked(
                        "GenericDebris",
                        team,
                        owner_player_id,
                        birth_position,
                        interpreter,
                        presentation_effects,
                    );
                    let (id, birth) = match creation {
                        Ok(Some(created_item)) => created_item,
                        Ok(None) => continue,
                        Err(error) => {
                            if let Some(committed) = error.committed {
                                created.push(committed);
                            }
                            return OclExecutionOutcome::failure(created, error.error);
                        }
                    };
                    created.push((id, birth));
                    (id, birth, Some(model_name.to_owned()))
                }
            };
            if !self.spawn_identity_matches(id, birth.0, birth.1) {
                continue;
            }
            let is_child = selected_model.is_some();
            if is_child {
                if let Some(object) = self.objects.get_mut(&id) {
                    object.producer_id = Some(source_id);
                }
                if generic.preserve_layer
                    && container.is_none()
                    && source_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                {
                    self.set_owned_pathfinder_layer(id, source_layer);
                }
                if let Some((cid, (generation, epoch))) = container
                    && self.spawn_identity_matches(cid, generation, epoch)
                {
                    if let Err(error) =
                        self.ocl_add_to_container_with_effects(cid, id, presentation_effects)
                    {
                        return OclExecutionOutcome::failure(created, error);
                    }
                    if !self.spawn_identity_matches(id, birth.0, birth.1) {
                        continue;
                    }
                }
            }

            let mut position = if is_child && generic.spread_formation {
                let min_radius = self.logic_random.next_real(
                    generic.min_distance_a_formation,
                    generic.min_distance_b_formation,
                );
                let spread_base = self.find_owned_spread_formation_position(
                    base_origin,
                    min_radius,
                    generic.max_distance_formation,
                );
                let pos = compute_position(spread_base);
                if container.is_none() {
                    self.set_owned_object_position_with_effects(
                        id,
                        pos,
                        self.frame,
                        presentation_effects,
                    );
                    if !self.spawn_identity_matches(id, birth.0, birth.1) {
                        continue;
                    }
                }
                pos
            } else {
                compute_position(base_origin)
            };

            if generic.ignore_primary_obstacle
                && let Some(object) = self.objects.get_mut(&id)
            {
                object.set_ignore_collisions_with(Some(source_id));
            }

            let frame = self.frame;
            if let Some(object) = self.objects.get_mut(&id) {
                // C++ doStuffToObj: a nonzero caller lifetime overrides the
                // nugget lifetime on the first existing LifetimeUpdate; the
                // nugget maximum applies only when no override was passed.
                if lifetime_frames != 0 {
                    let _ = object.set_native_lifetime_range(
                        frame,
                        generals_sim::object::lifetime::LifetimeFrameRange {
                            minimum: lifetime_frames,
                            maximum: lifetime_frames,
                        },
                        &self.logic_random,
                    );
                } else if generic.max_frames > 0 {
                    let _ = object.set_native_lifetime_range(
                        frame,
                        generals_sim::object::lifetime::LifetimeFrameRange {
                            minimum: generic.min_frames,
                            maximum: generic.max_frames,
                        },
                        &self.logic_random,
                    );
                }
                if let Some(model_name) = selected_model {
                    let (anim_initial, anim_flying, anim_final) = if !generic.anim_sets.is_empty() {
                        let upper = i32::try_from(generic.anim_sets.len().saturating_sub(1))
                            .unwrap_or(i32::MAX);
                        let which = usize::try_from(self.logic_random.next_int(0, upper))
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
                    object.debris_draw = Some(crate::game_logic::object::visual::DebrisDrawState {
                        model_name,
                        anim_initial,
                        anim_flying,
                        anim_final,
                        fx_final: generic.fx_final.clone(),
                        allow_model_color_change: generic.ok_to_change_model_color,
                        shadow_type: generic.shadow_type,
                    }.into());
                }

                // C++ calls setInitialHealth before processing dispositions.
                let health_percent = self
                    .logic_random
                    .next_real(generic.min_health, generic.max_health)
                    .clamp(0.0, 1.0);
                let target_health = object.body_initial_health() * health_percent;
                object.internal_change_health(target_health - object.health.current);

                if generic.invulnerable_time > 0 {
                    object.apply_eject_invulnerable_at(
                        frame.saturating_add(generic.invulnerable_time),
                        frame,
                    );
                }

                if generic.disposition.has(D::INHERIT_VELOCITY) && source_has_physics {
                    object.apply_physics_force(source_velocity, frame);
                }
            } else {
                continue;
            }

            // C++ ObjectCreationList.cpp:1023-1051: LIKE_EXISTING
            if like_existing {
                if let Some(mut matrix) = source_transform {
                    matrix.w_axis = position.extend(1.0);
                    self.set_owned_object_transform_with_effects(
                        id,
                        matrix,
                        self.frame,
                        presentation_effects,
                    );
                } else {
                    if let Some(object) = self.objects.get_mut(&id) {
                        object.set_orientation_with_partition_owner(
                            orientation,
                            &mut self.partition_manager,
                        );
                    }
                    self.set_owned_object_position_with_effects(
                        id,
                        position,
                        self.frame,
                        presentation_effects,
                    );
                }
                if !self.spawn_identity_matches(id, birth.0, birth.1) {
                    continue;
                }
                if source_above_terrain
                    && let Some(object) = self.objects.get_mut(&id)
                {
                    object.physics_motion.allow_to_fall = true;
                }
                self.apply_ocl_like_existing_structure_grounding(id, presentation_effects);
                if !self.spawn_identity_matches(id, birth.0, birth.1) {
                    continue;
                }
            }

            // C++ ObjectCreationList.cpp:1061-1072: ON_GROUND_ALIGNED
            if on_ground {
                position = self.apply_ocl_on_ground_aligned(id, position, presentation_effects);
                if !self.spawn_identity_matches(id, birth.0, birth.1) {
                    continue;
                }
            }

            // C++ ObjectCreationList.cpp:1074-1099: SEND_IT_OUT
            let mut effective_orientation = orientation;
            if send_it_out {
                let yaw = self.logic_random.next_real(0.0, std::f32::consts::TAU);
                if let Some(object) = self.objects.get_mut(&id) {
                    object.set_orientation_with_partition_owner(yaw, &mut self.partition_manager);
                }
                position.y = self.terrain_height_at(position).unwrap_or(position.y);
                self.set_owned_object_position_with_effects(
                    id,
                    position,
                    self.frame,
                    presentation_effects,
                );
                if !self.spawn_identity_matches(id, birth.0, birth.1) {
                    continue;
                }
                let heavy_wreckage = self.motion_rules.enhanced();
                if let Some(object) = self.objects.get_mut(&id) {
                    if generic.mass > 0.0 {
                        object.physics_mass = generic.mass;
                    }
                    if heavy_wreckage && generic.mass >= HEAVY_WRECKAGE_MASS {
                        object.kill_when_resting_on_ground = false;
                    }
                    object.set_extra_friction(generic.extra_friction);
                    let horiz = 4.0 * generic.disposition_intensity;
                    let fx = self.logic_random.next_real(-horiz, horiz);
                    let fy = self.logic_random.next_real(-horiz, horiz);
                    object.apply_physics_force(Vec3::new(fx, 0.0, fy), self.frame);
                    if generic.orient_in_force_direction {
                        effective_orientation = fy.p_atan2(fx);
                    }
                }
            }

            // C++ ObjectCreationList.cpp:1101-1196: SEND_IT_FLYING | SEND_IT_UP | RANDOM_FORCE
            if uses_flight {
                if container.is_some() {
                    self.set_owned_object_position_with_effects(
                        id,
                        position,
                        self.frame,
                        presentation_effects,
                    );
                    if !self.spawn_identity_matches(id, birth.0, birth.1) {
                        continue;
                    }
                }
                let heavy_wreckage = self.motion_rules.enhanced();
                if let Some(object) = self.objects.get_mut(&id) {
                    if generic.mass > 0.0 {
                        object.physics_mass = generic.mass;
                    }
                    if heavy_wreckage && generic.mass >= HEAVY_WRECKAGE_MASS {
                        object.kill_when_resting_on_ground = false;
                    }
                    object.set_extra_bounciness(generic.extra_bounciness);
                    object.set_extra_friction(generic.extra_friction);
                    object.set_allow_bouncing(true);
                    object.landing_bounce.sound_name = generic.bounce_sound.clone();
                    let (force, [yaw, roll, pitch]) =
                        generic.draw_flight(|lo, hi| self.logic_random.next_real(lo, hi));
                    object.apply_physics_force(Vec3::new(force.x, force.z, force.y), self.frame);
                    let final_orient = if generic.orient_in_force_direction {
                        force.y.p_atan2(force.x)
                    } else {
                        effective_orientation
                    };
                    object.set_orientation_with_partition_owner(
                        final_orient,
                        &mut self.partition_manager,
                    );
                    object.shock.yaw_rate = yaw;
                    object.shock.roll_rate = roll;
                    object.shock.pitch_rate = pitch;
                }
            }

            // C++ ObjectCreationList.cpp:1197-1220: WHIRLING and FLOATING
            if let Some(object) = self.objects.get_mut(&id) {
                if generic.disposition.has(D::WHIRLING) {
                    let intensity = generic.disposition_intensity;
                    object.shock.yaw_rate = self.logic_random.next_real(-intensity, intensity);
                    object.shock.roll_rate = self.logic_random.next_real(-intensity, intensity);
                    object.shock.pitch_rate = self.logic_random.next_real(-intensity, intensity);
                }
                if generic.disposition.has(D::FLOATING)
                    && let Some(float_update) = object.float_update.as_mut()
                {
                    float_update.enabled = true;
                }
                if is_child {
                    if generic.fade_in {
                        object.start_drawable_fade_in(generic.fade_frames, self.frame);
                    } else if generic.fade_out {
                        object.start_drawable_fade_out(generic.fade_frames, self.frame);
                    }
                }
            }

            if !self.spawn_identity_matches(id, birth.0, birth.1) {
                continue;
            }
            if let Some(particle) = usable_ocl_particle_sys_name(&generic.particle_sys_name) {
                use crate::game_logic::combat_particles::CombatParticleRegistryMainExt;
                let is_shrouded = self.host_fx_object_is_shrouded(id.0);
                let _ = self
                    .combat_particles
                    .attach_named_to_object_with_visibility(
                        id,
                        position,
                        self.frame,
                        particle,
                        is_shrouded,
                        presentation_effects,
                    );
            }
            if generic.dies_on_bad_land {
                self.apply_ocl_dies_on_bad_land(id, birth, presentation_effects);
            }
        }
        OclExecutionOutcome::success(created)
    }

    #[cfg(test)]
    /// Materialize FireFX and FireOCL events stamped when pending projectiles
    /// were drained. This is kept in GameLogic so both the normal host tick
    /// and GameWorld fire-spawn apply path use the same real object lifecycle.
    pub(crate) fn execute_pending_weapon_fire_ocls(&mut self) -> generals_sim::GameLogicResult<()> {
        self.execute_pending_weapon_fire_ocls_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn execute_pending_weapon_fire_ocls_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let fire_ocls = self.combat_system.take_fire_ocl();
        for fire in fire_ocls {
            // C++ Weapon.cpp:889 wraps FireFX/muzzle in getDrawable(); FireOCL
            // (943+) stays outside that gate. Do not synthesize a generic muzzle
            // for a blank FX reference: the parsed name is authoritative.
            let source_has_drawable = self
                .objects
                .get(&fire.shooter_id)
                .is_some_and(|o| o.has_drawable);
            if source_has_drawable
                && !fire.fire_fx_name.trim().is_empty()
                && !fire.fire_fx_name.trim().eq_ignore_ascii_case("None")
            {
                let matrix = self
                    .objects
                    .get(&fire.shooter_id)
                    .map(|o| o.get_transform_matrix());
                let _ = self.spawn_receiving_weapon_fire_fx_with_effects(
                    fire.origin,
                    fire.target_position,
                    self.frame,
                    fire.shooter_id,
                    fire.target_id,
                    &fire.fire_fx_name,
                    "",
                    &fire.fire_ocl_name,
                    "",
                    fire.weapon_speed,
                    fire.primary_damage_radius,
                    matrix,
                    presentation_effects,
                );
            }
            if !fire.fire_ocl_name.trim().is_empty()
                && !fire.fire_ocl_name.trim().eq_ignore_ascii_case("None")
            {
                self.execute_parsed_weapon_ocl_at_with_effects(
                    &fire.fire_ocl_name,
                    Some(fire.shooter_id),
                    fire.source_team,
                    fire.source_veterancy,
                    fire.source_orientation,
                    fire.source_velocity,
                    fire.origin,
                    presentation_effects,
                )?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    /// Flush real projectile impacts after either host- or GameWorld-owned
    /// flight integration.  Keeping this at the combat boundary ensures an
    /// OCL-only detonation cannot become a presentation-only no-op.
    pub(crate) fn flush_projectile_impact_fx(&mut self) -> generals_sim::GameLogicResult<()> {
        self.flush_projectile_impact_fx_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn flush_projectile_impact_fx_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let impacts = self.combat_system.take_impact_fx();
        self.dispatch_projectile_impacts_with_effects(
            &impacts, self.visual_world_epoch, presentation_effects,
        )
    }

    fn dispatch_projectile_impacts_with_effects(
        &mut self,
        impacts: &[crate::game_logic::combat::ProjectileImpactFx],
        epoch: u64,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::ProjectileDetonationSource;

        for impact in impacts {
            if self.visual_world_epoch != epoch {
                break;
            }
            let ranked_weapon = match &impact.detonation_source {
                ProjectileDetonationSource::Object { id, generation, epoch, weapon_key, .. } => {
                    if !self.spawn_identity_matches(*id, *generation, *epoch) {
                        continue;
                    }
                    self.weapon_definitions.as_ref()
                        .and_then(|definitions| definitions.get(weapon_key))
                        .map(|rule| (rule.clone(), self.objects[id].experience.level))
                }
                ProjectileDetonationSource::VirtualProjectile(projectile)
                    if self.objects.contains_key(&projectile.id) =>
                {
                    continue;
                }
                _ => None,
            };
            // C++ Weapon.cpp:889-949 — ProjectileDetonationFX (drawable/doFXPos)
            // before ProjectileDetonationOCL. A named weapon's empty slot
            // is authoritative, including a rank-specific None.
            let fx_name = ranked_weapon.as_ref().map_or(impact.detonation_fx_name.as_str(),
                |(rule, rank)| rule.get_projectile_detonate_fx(*rank)
                    .map_or("", |fx| fx.name()),
            ).trim();
            self.dispatch_projectile_detonation_fx(
                impact,
                (!fx_name.is_empty() && !fx_name.eq_ignore_ascii_case("None")).then_some(fx_name),
                ranked_weapon.as_ref().map(|(rule, _)| rule.as_ref()),
                presentation_effects,
            );
            let error = match &impact.detonation_source {
                ProjectileDetonationSource::Object { id, generation, epoch, pre_physics_pose, .. } => {
                    // Weapon.cpp:943–949 invokes the Object overload on
                    // the actual projectile and rereads rank after FX.
                    if self.spawn_identity_matches(*id, *generation, *epoch) {
                        let ocl_name = ranked_weapon.as_ref().map_or(impact.detonation_ocl_name.as_str(),
                            |(rule, _)| rule.get_projectile_detonation_ocl_name(
                                self.objects[id].experience.level,
                            ).unwrap_or_default(),
                        );
                        self.execute_object_ocl_with_pose(
                            ocl_name,
                            *id,
                            *pre_physics_pose,
                            None,
                            None,
                            presentation_effects,
                        ).error
                    } else {
                        None
                    }
                }
                ProjectileDetonationSource::VirtualProjectile(projectile)
                    if !impact.detonation_ocl_name.is_empty() =>
                {
                    self.execute_virtual_projectile_ocl(
                        &impact.detonation_ocl_name, projectile, presentation_effects,
                    ).error
                }
                _ => None,
            };
            if let Some(error) = error {
                return Err(error);
            }
        }
        Ok(())
    }

    pub(in crate::game_logic) fn dispatch_virtual_projectile_death(
        &mut self,
        death: crate::game_logic::combat::VirtualProjectileDeath,
        epoch: u64,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::ProjectileDieEffect;

        let projectile = death.projectile;
        let position = projectile.pose.w_axis.truncate();
        for effect in death.effects {
            if self.visual_world_epoch != epoch || self.objects.contains_key(&projectile.id) {
                break;
            }
            match effect {
                ProjectileDieEffect::Fx { name, audio, orient_to_object } => {
                    if !name.trim().is_empty() && !name.eq_ignore_ascii_case("None") {
                        let _ = self.dispatch_fx_list_at_host_position_oriented_with_effects(
                            &name,
                            position,
                            None,
                            0.0,
                            0.0,
                            orient_to_object.then_some(projectile.pose),
                            presentation_effects,
                        );
                    }
                    if let Some(audio) = audio.filter(|name| !name.is_empty()) {
                        self.queue_audio_event(
                            crate::game_logic::AudioEventRequest::new(&audio)
                                .with_position(position),
                        );
                    }
                }
                ProjectileDieEffect::Ocl(ocl) => {
                    let outcome = self.execute_virtual_projectile_ocl(
                        &ocl, &projectile, presentation_effects,
                    );
                    if let Some(error) = outcome.error {
                        return Err(error);
                    }
                }
            }
        }
        Ok(())
    }

    fn execute_virtual_projectile_ocl(
        &mut self,
        list: &str,
        projectile: &crate::game_logic::combat::VirtualProjectileImpact,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> OclExecutionOutcome {
        self.execute_ocl_for_actor(
            list,
            OclPrimary::Object { pre_physics_pose: Some(projectile.pose) },
            OclActor::Projectile {
                id: projectile.id,
                controller: projectile.controller,
                layer: projectile.layer,
                epoch: self.visual_world_epoch,
            },
            if projectile.controller.is_some() { projectile.team } else { Team::Neutral },
            projectile.veterancy,
            projectile.velocity.z.p_atan2(projectile.velocity.x),
            projectile.velocity,
            projectile.pose.w_axis.truncate(),
            None,
            None,
            0,
            None,
            effects,
        )
    }

    fn dispatch_projectile_detonation_fx(
        &mut self,
        impact: &crate::game_logic::combat::ProjectileImpactFx,
        name: Option<&str>,
        rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::combat::ProjectileDetonationSource;
        use crate::presentation_frame::{FrozenWeaponVisualFxRoute, FrozenWeaponVisualSourceGate};

        match &impact.detonation_source {
            ProjectileDetonationSource::Object {
                id, pre_physics_pose, primary_damage_radius, ..
            } => {
                // The caller has validated the live projectile's birth.
                let actor = &self.objects[id];
                let gate = FrozenWeaponVisualSourceGate {
                    source_has_drawable: actor.has_drawable,
                    source_is_locally_controlled: super::weapon_visual_capture::source_is_locally_controlled(
                        actor.owner_player_id, self.local_player_id(),
                    ),
                    source_is_stealthed: actor.status.stealthed,
                    source_is_detected: actor.status.detected,
                    source_is_disguised: actor.status.disguised,
                    source_is_mine: actor.is_kind_of(KindOf::Mine),
                    weapon_plays_fx_when_stealthed: rule.is_some_and(|rule| rule.play_fx_when_stealthed),
                    selected_fx_is_present: name.is_some(),
                    logic_frame: self.frame,
                    // WeaponStore::handleProjectileDetonation constructs a
                    // temporary weapon this frame (Weapon.cpp:1504,1742).
                    suspend_fx_frame: self.frame.wrapping_add(rule.map_or(0, |rule| rule.suspend_fx_delay)),
                };
                let has_fx = match gate.fx_route() {
                    None | Some(FrozenWeaponVisualFxRoute::DrawableSuppressed) => return,
                    Some(FrozenWeaponVisualFxRoute::BroadcastWithoutFireFx) => false,
                    Some(FrozenWeaponVisualFxRoute::BroadcastWithFireFx) => true,
                };
                let source_pose = pre_physics_pose.unwrap_or_else(|| actor.get_transform_matrix());
                let speed = rule.map_or(0.0, |rule| rule.weapon_speed);

                #[cfg(feature = "game_client")]
                if let Some(view) = effects.view.as_deref_mut()
                    && let Ok(source) = self.current_native_slave_source(*id, view.local_player_id())
                {
                    let recoil = rule.map_or(0.0, |rule| rule.weapon_recoil);
                    let delta = impact.position - source_pose.w_axis.truncate();
                    let direction = if recoil == 0.0 { 0.0 } else { delta.z.p_atan2(delta.x) };
                    if let Some(fx) = view.begin_detonation_draw(
                        &source, *pre_physics_pose, has_fx, recoil, direction, actor.get_orientation(),
                    ) && let Some(name) = name.filter(|_| has_fx)
                    {
                        let _ = self.dispatch_fx_list_at_host_position_oriented_with_effects(
                            name, fx.pose.w_axis.truncate(), Some(impact.position), speed,
                            *primary_damage_radius, Some(fx.pose), effects,
                        );
                        if let Some(view) = effects.view.as_deref_mut() {
                            view.finish_detonation_draw(&source, fx);
                        }
                        return;
                    }
                }

                // Weapon.cpp:936–939. A contact weapon changes the primary
                // point of the fallback and keeps the source basis.
                let Some(name) = name.filter(|_| has_fx) else { return };
                let position = if rule.is_some_and(generals_sim::weapon::WeaponDefinition::is_contact_weapon) {
                    impact.position
                } else {
                    source_pose.w_axis.truncate()
                };
                let _ = self.dispatch_fx_list_at_host_position_oriented_with_effects(
                    name, position, Some(impact.position), speed, *primary_damage_radius,
                    Some(source_pose), effects,
                );
                return;
            }
            ProjectileDetonationSource::VirtualProjectile(projectile) => {
                let Some(name) = name else { return };
                let _ = self.dispatch_fx_list_at_host_position_oriented_with_effects(
                    name,
                    impact.position,
                    Some(impact.position),
                    0.0,
                    projectile.primary_damage_radius,
                    Some(projectile.pose),
                    effects,
                );
            }
        }
    }

}

/// Scorpion gun/rocket refresh keys on the authored PRIMARY
/// (ScorpionTankGun family) rather than a template-name sniff; C++ crate /
/// WeaponSetUpgrade paths only flip WeaponSet conditions on the authored set.
pub(in crate::game_logic) fn authored_scorpion_gun(obj: &crate::game_logic::Object) -> bool {
    use crate::game_logic::host_scorpion::{SCORPION_TANK_GUN, SCORPION_TANK_GUN_PLUS_ONE};
    obj.authored_weapon_name_for_slot(0).is_some_and(|w| {
        w.eq_ignore_ascii_case(SCORPION_TANK_GUN)
            || w.eq_ignore_ascii_case(SCORPION_TANK_GUN_PLUS_ONE)
    })
}
