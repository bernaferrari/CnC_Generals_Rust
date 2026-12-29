//! Host tick `impl GameLogic` — `physics`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

mod locomotor;
mod orders;

use crate::read_or_recover;

fn stun_surface_at(
    height_map: &generals_sim::terrain::TerrainHeightMap,
    regions: &generals_sim::terrain::TerrainRegions,
    pos: glam::Vec3,
) -> (bool, bool) {
    (
        height_map.is_cliff_cell(pos.x, pos.z),
        regions
            .underwater_height_at(pos.x, pos.z, height_map)
            .is_some(),
    )
}

// Snapshot before AI yield callbacks can move an obstacle. The receiving
// actor is intentionally read after the callbacks, as in PhysicsUpdate.cpp.
struct ObstacleSnapshot {
    center: glam::Vec3,
    sphere: f32,
    circle: f32,
}

impl ObstacleSnapshot {
    fn of(object: &Object) -> Self {
        Self {
            center: object.contact_center(),
            sphere: object.physics_collide_sphere_radius(),
            circle: object.physics_collide_circle_radius(),
        }
    }

    fn overlap(&self, actor: &Object) -> Option<f32> {
        let delta = actor.contact_delta(self.center);
        let radius = actor.physics_on_collide_radius()
            + if actor.is_above_terrain() {
                self.sphere
            } else {
                self.circle
            };
        let squared = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
        (squared <= radius * radius).then(|| radius - squared.sqrt())
    }
}

impl GameLogic {
    /// C++ TerrainLogic::setWaterHeight damage residual.
    ///
    /// When water rises, every object currently underwater takes `damage_amount`
    /// as DAMAGE_WATER (DEATH_NORMAL). C++ has no aircraft/boat skip.
    /// Returns number of objects damaged.
    pub fn apply_water_rise_damage(
        &mut self,
        damage_amount: f32,
    ) -> generals_sim::GameLogicResult<u32> {
        self.apply_water_rise_damage_with_effects(
            damage_amount,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_water_rise_damage_with_effects(
        &mut self,
        damage_amount: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        if damage_amount <= 0.0 {
            return Ok(0);
        }
        let ids = self.objects.registered_keys().copied().collect();
        self.damage_owned_water_candidates_with_effects(ids, damage_amount, presentation_effects)
    }

    /// Refresh underwater/cliff cells. C++ never damages on dry→wet walk-in;
    /// DAMAGE_WATER only runs from leftover setWaterHeight rise (`apply_water_rise_damage`).
    pub fn refresh_surface_cells_and_water_edge_damage(&mut self, _edge_damage: f32) -> u32 {
        let terrain = self.services.world_services.terrain().read().ok();
        let terrain_ref = terrain.as_deref();
        // Combine water revision with height-map pointer/dims so any map reload
        // or water height change immediately invalidates cached object samples.
        let water_rev = terrain_ref.map_or(0, |t| {
            t.regions()
                .water_revision()
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ t.height_map().revision()
        });
        let surface = (water_rev, self.pathfinding_system.grid.terrain_gen as u64);
        if self.battle.environment.rest_surface != Some(surface) {
            self.objects.wake_all();
            self.battle.environment.rest_surface = Some(surface);
        }
        self.objects.for_each_awake_mut_if(
            |_, object| {
                let pos = object.get_position();
                let key = (pos.x.to_bits(), pos.z.to_bits(), water_rev);
                (object.motion.surface.last_surface_sample != Some(key)).then_some((pos, key))
            },
            |_, object, (pos, key)| {
                let (cliff, water) = terrain_ref.map_or((false, false), |terrain| {
                    stun_surface_at(terrain.height_map(), terrain.regions(), pos)
                });
                object.motion.surface.cell_is_cliff = cliff;
                object.motion.surface.cell_is_underwater = water;
                object.motion.surface.last_surface_sample = Some(key);
            },
        );
        0
    }

    pub(crate) fn sample_stun_surface_at(&self, pos: glam::Vec3) -> (bool, bool) {
        // Logical water belongs to this session, even when a presentation
        // TerrainData copy or another world's Core registry is available.
        self.services.world_services
            .terrain()
            .read()
            .map_or((false, false), |terrain| {
                stun_surface_at(terrain.height_map(), terrain.regions(), pos)
            })
    }

    /// Advance Physics stun residual on all shocked units.
    ///
    /// Refreshes cell_is_cliff / cell_is_underwater from terrain before each tick
    /// so testStunnedUnitForDestruction sees live surface residual.

    /// C++ PhysicsBehavior onCollide vehicle crash weapon residual.
    ///
    /// Fires temp crash weapon name residual (splash damage at vehicle) and
    /// destroys the vehicle when falling into a structure.

    /// C++ PhysicsBehavior onCollide immobile bounce residual (stiffness / parachute).
    ///
    /// Returns true if bounce was applied. Vehicle crash path is separate
    /// (`apply_vehicle_crash_into_immobile`).

    /// C++ PhysicsBehavior::checkForOverlapCollision residual between two objects.
    ///
    /// `same_team` treats relationship as allies (no crush).

    /// C++ PhysicsBehavior::onCollide residual orchestration (host).
    ///
    /// Order: ignore-collisions gate → mutual parachute skip → overlap crush
    /// → immobile bounce/crash. Sets last_collidee when a real collide runs.
    /// Returns true if the pair was handled (skip generic bounce force).
    pub fn try_physics_collide(
        &mut self,
        a_id: ObjectId,
        b_id: ObjectId,
        us_radius: f32,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_physics_collide_with_effects(
            a_id,
            b_id,
            us_radius,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn try_physics_collide_with_effects(
        &mut self,
        a_id: ObjectId,
        b_id: ObjectId,
        us_radius: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let contact_point = self.economy.infrastructure.railroad.get(a_id).and_then(|_| {
            let a = self.objects.get(&a_id)?;
            let b = self.objects.get(&b_id)?;
            super::collide_dispatch::host_geom_collides(a, b).map(|(pos, _)| pos)
        });
        self.try_physics_contact_with_effects(a_id, b_id, us_radius, contact_point, effects)
    }

    pub(crate) fn try_physics_contact_with_effects(
        &mut self,
        a_id: ObjectId,
        b_id: ObjectId,
        us_radius: f32,
        contact_point: Option<glam::Vec3>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.try_physics_contact_after_separation(
            a_id,
            b_id,
            us_radius,
            contact_point,
            presentation_effects,
            false,
        )
    }

    /// `separated` is true when Enhanced passive separation already queued a
    /// positional correction for this pair. Module callbacks and AI
    /// processCollision still run; only the second, velocity-based overlap
    /// response is skipped so one contact never moves a body twice.
    pub(crate) fn try_physics_contact_after_separation(
        &mut self,
        a_id: ObjectId,
        b_id: ObjectId,
        us_radius: f32,
        contact_point: Option<glam::Vec3>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        separated: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        // Snapshot flags without holding borrows across mutates.
        let (
            a_ignore_b,
            b_ignore_a,
            a_para,
            b_para,
            b_immobile,
            a_infantry,
            b_unmanned,
            a_ignore_obs,
            b_ignore_obs,
        ) = {
            let Some(a) = self.objects.get(&a_id) else {
                return Ok(false);
            };
            let Some(b) = self.objects.get(&b_id) else {
                return Ok(false);
            };
            (
                a.is_ignoring_collisions_with(b_id),
                b.is_ignoring_collisions_with(a_id),
                a.is_parachuting(),
                b.is_parachuting(),
                // C++ PhysicsUpdate.cpp:1221-1222 / leftover physics_collide.rs:144:
                // otherImmobile = isKindOf(KINDOF_IMMOBILE) only. Dead, EMP,
                // deployed, docked, or garrisoned mobiles stay processCollision.
                b.is_kind_of(crate::game_logic::KindOf::Immobile),
                a.is_kind_of(crate::game_logic::KindOf::Infantry),
                b.status.disabled.unmanned,
                a.motion.blocking.ignored_obstacle_id == Some(b_id),
                b.motion.blocking.ignored_obstacle_id == Some(a_id),
            )
        };
        if a_ignore_b || b_ignore_a {
            return Ok(true); // ignore = handled (no bounce)
        }
        // C++ both parachuting: never collide.
        if a_para && b_para {
            return Ok(true);
        }
        // C++ Object::onCollide walks only this object's collide modules.
        // Reverse side is the pair loop's second try_physics_collide.
        self.dispatch_host_collide_modules_at(a_id, b_id, contact_point, presentation_effects)?;
        if contact_point.is_some()
            && self.economy.infrastructure.railroad.get(a_id).is_some()
            && self.objects.get(&a_id).is_some_and(|actor| {
                actor.get_template().draw.receiving_client_template.is_some()
                    && !actor.authors_behavior_module("PhysicsBehavior")
            })
        {
            // RailroadBehavior itself supplies the collide interface, not PhysicsBehavior.
            return Ok(true);
        }
        // A strike missile has no PhysicsBehavior. It resolves its own hits, and
        // on the way up it brushes the silo it leaves.
        if self.objects.neutron_missile_flight(a_id).is_some() || self.objects.neutron_missile_flight(b_id).is_some() {
            return Ok(true);
        }
        // A crate module may have consumed this actor. C++ Object::onCollide
        // then stops dispatching before Physics, which also skips containment pairs.
        if self
            .objects
            .get(&a_id)
            .is_none_or(|a| a.status.destroyed || a.transit.contained_by == Some(b_id))
            || self
                .objects
                .get(&b_id)
                .is_some_and(|b| b.transit.contained_by == Some(a_id))
        {
            return Ok(true);
        }
        if self.try_owned_projectile_contact(a_id, b_id, presentation_effects)? {
            return Ok(true);
        }
        // C++ PhysicsUpdate.cpp:1182-1213: recrew only inside
        // ai->getIgnoredObstacleID() == other->getID(); else bounce/crush.
        if a_ignore_obs {
            if a_infantry
                && b_unmanned
                && self.try_infantry_unmanned_reclaim_with_effects(
                    a_id,
                    b_id,
                    presentation_effects,
                )?
            {
                if let Some(a) = self.objects.get_mut(&a_id) {
                    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                }
            }
            return Ok(true);
        }
        if b_ignore_obs {
            let b_inf = self
                .objects
                .get(&b_id)
                .map(|o| o.is_kind_of(crate::game_logic::KindOf::Infantry))
                .unwrap_or(false);
            let a_unm = self
                .objects
                .get(&a_id)
                .map(|o| o.status.disabled.unmanned)
                .unwrap_or(false);
            if b_inf
                && a_unm
                && self.try_infantry_unmanned_reclaim_with_effects(
                    b_id,
                    a_id,
                    presentation_effects,
                )?
            {
                if let Some(a) = self.objects.get_mut(&a_id) {
                    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                }
            }
            return Ok(true);
        }

        // Collide modules can change equipment and allegiance. Sample both
        // actors after dispatch. CollisionProcessHost only consults these
        // relationships for crush/squish tests, which require a crusher.
        let Some((a, b)) = self.objects.get(&a_id).zip(self.objects.get(&b_id)) else {
            return Ok(false);
        };
        let can_crush = a.motion.collision.crusher_level != 0 || b.motion.collision.crusher_level != 0;
        let is_ally = can_crush && self.crush_relationship_is_allies(a_id, b_id);
        let other_sees_us_as_ally = can_crush && self.crush_relationship_is_allies(b_id, a_id);
        if can_crush {
            // C++ ToppleUpdate::onCollide residual: crusher_level > 1 topples trees/props.
            if self.try_topple_on_collide_with_effects(a_id, b_id, presentation_effects)?
                || self.try_topple_on_collide_with_effects(b_id, a_id, presentation_effects)?
            {
                if let Some(a) = self.objects.get_mut(&a_id) {
                    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                }
                return Ok(true);
            }
            // Enhanced: run_over.rs decides what a hull does to a man.
            if self.rules.motion_rules.enhanced() && self.objects.get(&a_id).zip(self.objects.get(&b_id)).is_some_and(|(a, b)| {
                (a.rams() && b.is_kind_of(KindOf::Infantry) && self.may_ram(a, b)) || (b.rams() && a.is_kind_of(KindOf::Infantry) && self.may_ram(b, a))
            }) {
                return Ok(true);
            }
            // Overlap crush (may handle the pair).
            if self.apply_overlap_crush_check_with_effects(
                a_id,
                b_id,
                is_ally,
                other_sees_us_as_ally,
                presentation_effects,
            )? {
                if let Some(a) = self.objects.get_mut(&a_id) {
                    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                }
                return Ok(true);
            }
        }
        // Immobile bounce path.
        // C++ PhysicsUpdate.cpp:1255-1264: living AI calls processCollision;
        // AIUpdate.cpp:1423-1425 returns FALSE when other has no AI (buildings).
        // Stiffness rebound is dead/parachute only.
        if b_immobile {
            let (has_ai, dead_or_para, allow) = {
                let Some(a) = self.objects.get(&a_id) else {
                    return Ok(false);
                };
                let dead = !a.is_alive();
                let para = a.is_parachuting();
                let projectile = a.is_kind_of(crate::game_logic::KindOf::Projectile)
                    || a.identity.object_type == crate::game_logic::ObjectType::Projectile;
                (
                    a.is_mobile() || projectile,
                    dead || para,
                    a.motion.collision.allow_collide_force,
                )
            };
            if has_ai && !dead_or_para {
                let frame = self.timing.frame;
                let Some(do_force) = self.with_host_collision_pair(a_id, b_id, |a, b| {
                    a.ai_process_collision(b, frame, is_ally, other_sees_us_as_ally)
                }) else {
                    return Ok(false);
                };
                if !do_force {
                    return Ok(true); // processCollision refused bounce
                }
            }
            if !allow || separated {
                return Ok(true); // handled as no-force
            }
            let handled = self.apply_immobile_collide_bounce_with_effects(
                a_id,
                b_id,
                us_radius,
                presentation_effects,
            )?;
            if handled {
                if let Some(a) = self.objects.get_mut(&a_id) {
                    a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                }
            }
            return Ok(handled);
        }
        // Friends on the ground settle it by steering, never by waiting.
        if self.rules.motion_rules.enhanced() && self.fellow_travellers(a_id, b_id) {
            if let Some(a) = self.objects.get_mut(&a_id) {
                a.motion.collision.collision_interaction.last_collidee = Some(b_id);
            }
            return Ok(true);
        }
        // Mobile-mobile: AI processCollision residual (usually no bounce force).
        let frame = self.timing.frame;
        let Some((obstacle_geometry, req_away, pending)) =
            self.with_host_collision_pair(a_id, b_id, |a, b| {
                let snapshot = a
                    .ai_process_collision(b, frame, is_ally, other_sees_us_as_ally)
                    .then(|| ObstacleSnapshot::of(b));
                a.motion.collision.collision_interaction.last_collidee = Some(b_id);
                if a.motion.blocking.is_blocked {
                    a.apply_blocked_speed_cap();
                }
                let away = a.motion.movement_yield.request_other_move_away.take();
                let pending = away.is_some()
                    || a.motion.movement_yield.request_self_yield_from.is_some()
                    || a.motion.movement_yield.unstack_partner.is_some();
                (snapshot, away, pending)
            })
        else {
            return Ok(false);
        };
        // Only reacquire actors after callbacks that can change their pose
        // or yield state. The common blocking-only case is already complete.
        if !pending && (separated || obstacle_geometry.is_none()) {
            return Ok(true);
        }
        if let Some(other_id) = req_away {
            let already_yielding = if let Some(other) = self.objects.get_mut(&other_id) {
                if other.motion.movement_yield.move_away_frames > 0
                    && (other.motion.movement_yield.move_away_from == Some(a_id)
                        || other.motion.movement_yield.move_away_from_2 == Some(a_id))
                {
                    if other.motion.blocking.is_blocked {
                        other.motion.collision.ignore_collisions_until_frame = frame.saturating_add(60);
                    }
                    true
                } else {
                    false
                }
            } else {
                true
            };
            if !already_yielding {
                let a_path = self
                    .objects
                    .get(&a_id)
                    .map(|a| a.movement.path.coords())
                    .unwrap_or_default();
                let prev_path = self
                    .objects
                    .get(&other_id)
                    .and_then(|o| o.motion.movement_yield.move_away_from)
                    .and_then(|id| {
                        self.objects.get(&id).and_then(|prev| {
                            (prev.movement.path.len() >= 2).then(|| prev.movement.path.coords())
                        })
                    });
                if !a_path.is_empty() {
                    if self.objects.get(&other_id).is_some() {
                        let yield_path = self.find_move_away_path_with_retry(
                            other_id,
                            a_id,
                            &a_path,
                            prev_path.as_deref(),
                        );
                        if let Some(path) = yield_path {
                            let mut installed = false;
                            if let Some(other) = self.objects.get_mut(&other_id) {
                                installed = other.apply_move_away_path(a_id, &path, self.timing.frame);
                                if other.motion.collision.ignore_collisions_until_frame > 0
                                    && other.motion.collision.ignore_collisions_until_frame < 100_000
                                {
                                    other.motion.collision.ignore_collisions_until_frame = frame.saturating_add(60);
                                }
                            }
                            if installed {
                                self.scoot_allies_off_mover_path(other_id);
                            }
                        }
                    }
                }
            }
        }
        let self_yield = self
            .objects
            .get_mut(&a_id)
            .and_then(|a| a.motion.movement_yield.request_self_yield_from.take());
        if let Some(other_id) = self_yield {
            let already_yielding = if let Some(me) = self.objects.get_mut(&a_id) {
                if me.motion.movement_yield.move_away_frames > 0
                    && (me.motion.movement_yield.move_away_from == Some(other_id)
                        || me.motion.movement_yield.move_away_from_2 == Some(other_id))
                {
                    if me.motion.blocking.is_blocked {
                        me.motion.collision.ignore_collisions_until_frame = frame.saturating_add(60);
                    }
                    true
                } else {
                    false
                }
            } else {
                true
            };
            if !already_yielding {
                let other_path = self
                    .objects
                    .get(&other_id)
                    .map(|o| o.movement.path.coords())
                    .unwrap_or_default();
                let prev_path = self
                    .objects
                    .get(&a_id)
                    .and_then(|o| o.motion.movement_yield.move_away_from)
                    .and_then(|id| {
                        self.objects.get(&id).and_then(|prev| {
                            (prev.movement.path.len() >= 2).then(|| prev.movement.path.coords())
                        })
                    });
                if !other_path.is_empty() {
                    if self.objects.get(&a_id).is_some() {
                        let yield_path = self.find_move_away_path_with_retry(
                            a_id,
                            other_id,
                            &other_path,
                            prev_path.as_deref(),
                        );
                        if let Some(path) = yield_path {
                            let mut installed = false;
                            if let Some(me) = self.objects.get_mut(&a_id) {
                                installed = me.apply_move_away_path(other_id, &path, self.timing.frame);
                                if me.motion.collision.ignore_collisions_until_frame > 0
                                    && me.motion.collision.ignore_collisions_until_frame < 100_000
                                {
                                    me.motion.collision.ignore_collisions_until_frame = frame.saturating_add(60);
                                }
                            }
                            if installed {
                                self.scoot_allies_off_mover_path(a_id);
                            }
                        }
                    }
                }
            }
        }
        let unstack = self
            .objects
            .get_mut(&a_id)
            .and_then(|a| a.motion.movement_yield.unstack_partner.take());
        if let Some(b_id) = unstack {
            if let Some(a) = self.objects.get(&a_id) {
                if a.ai_state() == crate::game_logic::AIState::Idle {
                    let mut dest = a.get_position();
                    ({
                        let ground_owner = self.services.world_services.terrain();
                        let ground_loan = read_or_recover(ground_owner);
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.scenario.map_load.map_loaded,
                                self.battle.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.pathfinding_system.adjust_to_possible_destination_for(
                            a,
                            self.objects
                                .read()
                                .with_players(&self.roster.players)
                                .with_team_factory(&self.team_factory),
                            &mut dest,
                            &ground_source,
                        )
                    });
                    let _ = self.private_move_to_position(a_id, dest);
                }
            }
            if let Some(b) = self.objects.get(&b_id) {
                if b.ai_state() == crate::game_logic::AIState::Idle {
                    let mut dest = b.get_position();
                    ({
                        let ground_owner = self.services.world_services.terrain();
                        let ground_loan = read_or_recover(ground_owner);
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.scenario.map_load.map_loaded,
                                self.battle.terrain.as_ref(),
                                &self.pathfinding_system.grid,
                            );
                        self.pathfinding_system.adjust_to_possible_destination_for(
                            b,
                            self.objects
                                .read()
                                .with_players(&self.roster.players)
                                .with_team_factory(&self.team_factory),
                            &mut dest,
                            &ground_source,
                        )
                    });
                    let _ = self.private_move_to_position(b_id, dest);
                }
            }
        }
        if let Some(obstacle) = obstacle_geometry
            && !separated
            && let Some(actor) = self.objects.get_mut(&a_id)
            && actor.motion.collision.allow_collide_force
            && let Some(overlap) = obstacle.overlap(actor)
            && overlap > 0.
        {
            actor.apply_overlap_collide_force(obstacle.center, overlap, self.timing.frame);
        }
        Ok(true)
    }

    fn with_host_collision_pair<T>(
        &mut self,
        actor_id: ObjectId,
        obstacle_id: ObjectId,
        operation: impl FnOnce(&mut Object, &Object) -> T,
    ) -> Option<T> {
        if actor_id == obstacle_id {
            // Direct callers can present a self-pair. The partition never does.
            let obstacle = self.objects.get(&obstacle_id)?.clone();
            let actor = self.objects.get_mut(&actor_id)?;
            return Some(operation(actor, &obstacle));
        }
        let [actor, obstacle] = self.objects.get_disjoint_mut([&actor_id, &obstacle_id]);
        Some(operation(actor?, obstacle?))
    }

    pub(in crate::game_logic) fn try_topple_on_collide_with_effects(
        &mut self,
        crusher_id: ObjectId,
        prop_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let (level, cpos, speed) = {
            let Some(c) = self.objects.get(&crusher_id) else {
                return Ok(false);
            };
            if c.status.destroyed || !c.is_alive() {
                return Ok(false);
            }
            let pos = c.get_position();
            let sp = (c.movement.velocity.x * c.movement.velocity.x
                + c.movement.velocity.z * c.movement.velocity.z)
                .sqrt();
            // C++ ToppleUpdate::onCollide passes PhysicsBehavior velocity
            // length, which is per logic frame; Rust velocity is per second.
            (c.motion.collision.crusher_level, pos, sp * generals_sim::time::LOGIC_FRAME_TIMESTEP)
        };
        if !crate::game_logic::host_topple::crusher_can_topple(level) {
            return Ok(false);
        }
        self.topple_away_from_with_effects(
            prop_id,
            cpos,
            speed.max(crate::game_logic::host_topple::TOPPLE_MIN_CRUSH_SPEED),
            presentation_effects,
        )
    }

    /// ToppleUpdate owns fall, FX, stump and retirement for every source of force.
    pub(in crate::game_logic) fn topple_away_from_with_effects(
        &mut self,
        prop_id: ObjectId,
        origin: glam::Vec3,
        speed: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.topple_with_options(
            prop_id,
            origin,
            speed,
            crate::game_logic::host_topple::TOPPLE_OPTIONS_NONE,
            presentation_effects,
        )
    }

    pub(in crate::game_logic) fn topple_with_options(
        &mut self,
        prop_id: ObjectId,
        origin: glam::Vec3,
        speed: f32,
        options: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(prop) = self.objects.get(&prop_id) else {
            return Ok(false);
        };
        let away = prop.get_position() - origin;
        // A collision with no ToppleUpdate has no stump or callback to dispatch.
        if prop.display.collapse.topple_data.is_none()
            && !prop.plays(crate::game_logic::Role::Topples)
        {
            return Ok(false);
        }
        #[cfg(feature = "game_client")]
        let fx_player = self.local_player_id();
        let (kill_now, handled, stump, pos, ori) = {
            #[cfg(feature = "game_client")]
            let fx_operation_environment = self.observe_object_fx_environment_for(prop_id);
            let Some(prop) = self.objects.get_mut(&prop_id) else {
                return Ok(false);
            };
            #[cfg(feature = "game_client")]
            let kill_now = Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                fx_player,
                self.services.world_services.shroud(),
                presentation_effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    prop.apply_topple_with_fx(
                        away.x,
                        away.z,
                        speed,
                        options,
                        &mut |name, object, at_object| {
                            Self::dispatch_object_phase_fx_with_view(
                                name,
                                object,
                                at_object,
                                fx_player,
                                self.services.world_services.shroud(),
                                view,
                            )
                        },
                    )
                },
            );
            #[cfg(not(feature = "game_client"))]
            let kill_now = prop.apply_topple(away.x, away.z, speed, options);
            if self.rules.motion_rules.enhanced() {
                let height = prop.physical_profile(None, self.timing.frame).height;
                if let Some(fall) = prop.display.collapse.topple_data.as_mut() {
                    fall.fall_as_column(height, speed);
                }
            }
            let handled = prop
                .display.collapse.topple_data
                .as_ref()
                .map(|t| {
                    !matches!(
                        t.state,
                        crate::game_logic::host_topple::HostToppleState::Upright
                    )
                })
                .unwrap_or(false)
                || kill_now;
            let stump = prop
                .display.collapse.topple_data
                .as_mut()
                .and_then(|t| t.take_pending_stump_name().map(|n| (n, t.burned_at_topple)));
            let (pos, ori) = (prop.get_position(), prop.get_orientation());
            (kill_now, handled, stump, pos, ori)
        };
        if let Some((name, burned)) = stump {
            self.spawn_topple_stump_with_effects(&name, pos, ori, burned, presentation_effects);
        }
        if kill_now {
            self.mark_object_for_destruction_with_effects(prop_id, None, presentation_effects)?;
        }
        Ok(handled)
    }

    pub(in super::super) fn spawn_topple_stump_with_effects(
        &mut self,
        stump_name: &str,
        pos: glam::Vec3,
        orientation: f32,
        burned: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if stump_name.is_empty() {
            return;
        }
        if !self.definitions.templates.contains_key(stump_name) {
            let mut t = crate::game_logic::ThingTemplate::new(stump_name);
            t.set_health(1.0);
            self.definitions.templates.insert(stump_name.to_string(), t);
        }
        let Some(id) = self.create_object_with_script_effects(
            stump_name,
            crate::game_logic::Team::Neutral,
            pos,
            None,
            presentation_effects,
        ) else {
            return;
        };
        if let Some(stump) = self.objects.get_mut(&id) {
            stump.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
            if burned {
                use crate::game_logic::host_enum_table_residual::burned_model_bit;
                stump.model_condition_bits |= 1u128 << burned_model_bit();
                let _ = stump.apply_status_bits_upgrade_masks(&["BURNED"], &[]);
            }
        }
    }

    /// C++ `Object::getRelationship(other) == ALLIES` for crush gates
    /// (Object.cpp:1096 — crusher's view of the victim, not faction Team).
    pub(in crate::game_logic) fn crush_relationship_is_allies(
        &self,
        crusher_id: ObjectId,
        crushee_id: ObjectId,
    ) -> bool {
        use game_engine::common::game_common::Relationship;
        let Some(crusher) = self.objects.get(&crusher_id) else {
            return false;
        };
        let Some(crushee) = self.objects.get(&crushee_id) else {
            return false;
        };
        self.object_relationship(crusher, crushee) == Relationship::Allies
    }

    #[cfg(test)]
    pub fn apply_overlap_crush_check(
        &mut self,
        crusher_id: ObjectId,
        crushee_id: ObjectId,
        is_ally: bool,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_overlap_crush_check_with_effects(
            crusher_id,
            crushee_id,
            is_ally,
            // Symmetric shorthand: direct callers pass one alliance fact, so it
            // feeds both crush directions. The live pair path in
            // try_physics_contact_with_effects threads both directed facts.
            is_ally,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_overlap_crush_check_with_effects(
        &mut self,
        crusher_id: ObjectId,
        crushee_id: ObjectId,
        is_ally: bool,
        crushee_sees_crusher_as_ally: bool,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if crusher_id == crushee_id {
            return Ok(false);
        }
        use crate::game_logic::object::{OverlapCrushResume, OverlapCrushStep};
        let mut resume = OverlapCrushResume::Start;
        loop {
            let step = {
                let [Some(crusher), Some(crushee)] =
                    self.objects.get_disjoint_mut([&crusher_id, &crushee_id])
                else {
                    // Normal destruction is deferred, so queued identities stay
                    // here. A genuinely absent identity cannot be borrowed again.
                    return Ok(resume.has_started());
                };
                crusher.step_overlap_crush(crushee, is_ally, crushee_sees_crusher_as_ally, resume)
            };
            match step {
                OverlapCrushStep::Complete(result) => return Ok(result),
                OverlapCrushStep::Damage {
                    request,
                    resume: next,
                } => {
                    let context = crate::game_logic::object::DamageHitContext::new(
                        request.source.and_then(|id| self.objects.get(&id)),
                        None,
                        request.damage_type,
                    );
                    self.apply_owned_damage_with_effects(
                        request.victim,
                        request.amount,
                        request.source,
                        request.damage_type,
                        request.death_type,
                        None,
                        &context,
                        presentation_effects,
                    )?;
                    // score -> actual onDie -> fresh Armor all finish before
                    // reacquiring either installed Object for the next statement.
                    resume = next;
                }
            }
        }
    }

    #[cfg(test)]
    pub fn apply_immobile_collide_bounce(
        &mut self,
        mover_id: ObjectId,
        immobile_id: ObjectId,
        us_radius: f32,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_immobile_collide_bounce_with_effects(
            mover_id,
            immobile_id,
            us_radius,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_immobile_collide_bounce_with_effects(
        &mut self,
        mover_id: ObjectId,
        immobile_id: ObjectId,
        us_radius: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let (Some(mover), Some(immobile)) =
            (self.objects.get(&mover_id), self.objects.get(&immobile_id))
        else {
            return Ok(false);
        };
        if !immobile.is_kind_of(KindOf::Immobile) {
            return Ok(false);
        }
        let obstacle = ObstacleSnapshot::of(immobile);
        if obstacle.overlap(mover).is_none() {
            return Ok(false);
        }
        let imm_center = obstacle.center;
        if mover.is_parachuting() {
            // C++ PhysicsUpdate.cpp:1322-1332 / leftover physics_collide.rs:199-221:
            // walk getContainedBy to the outermost container, jam THAT object
            // (usually the chute) by 0.1*usRadius, scrubVelocity2D(0).
            // ParachuteContain is not enclosing — bouncing the rider would pull
            // them out of the harness.
            let bounce_id = {
                let mut bounce_id = mover_id;
                let mut hops = 0u8;
                while hops < 8 {
                    let Some(next) = self.objects.get(&bounce_id).and_then(|o| o.transit.contained_by)
                    else {
                        break;
                    };
                    if next == bounce_id {
                        break;
                    }
                    bounce_id = next;
                    hops += 1;
                }
                bounce_id
            };
            if let Some(bounce) = self.objects.get(&bounce_id) {
                let position = bounce.parachute_bounce_position(imm_center, us_radius);
                if self.set_owned_object_position_with_effects(
                    bounce_id,
                    position,
                    self.timing.frame,
                    presentation_effects,
                ) {
                    if let Some(bounce) = self.objects.get_mut(&bounce_id) {
                        bounce.scrub_velocity_2d(0.0);
                    }
                }
            }
            return Ok(true);
        }
        // C++ PhysicsUpdate.cpp:1353-1365 — fall-into-structure destroyObject
        // (weapon only if vehicle) before stiffness bounce.
        if self
            .apply_vehicle_crash_into_immobile_with_effects(
                mover_id,
                immobile_id,
                presentation_effects,
            )?
            .is_some()
            && self
                .objects
                .get(&mover_id)
                .map(|o| o.status.destroyed)
                .unwrap_or(true)
        {
            return Ok(true);
        }
        // Re-read both bodies after crash callbacks before applying any rebound.
        if self.resolve_falling_scenery_contact(mover_id, immobile_id) {
            return Ok(true);
        }
        if let Some(m) = self.objects.get_mut(&mover_id) {
            // Live destroyed ≈ C++ effectivelyDead hulks still in the world;
            // they still stiffness-bounce. C++ isDestroyed() is remove-from-world.
            let _ = m.apply_structure_stiffness_bounce(imm_center, self.timing.frame);
            return Ok(true);
        }
        Ok(false)
    }

    #[cfg(test)]
    pub fn apply_vehicle_crash_into_immobile(
        &mut self,
        vehicle_id: ObjectId,
        other_id: ObjectId,
    ) -> generals_sim::GameLogicResult<Option<&'static str>> {
        self.apply_vehicle_crash_into_immobile_with_effects(
            vehicle_id,
            other_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_vehicle_crash_into_immobile_with_effects(
        &mut self,
        vehicle_id: ObjectId,
        other_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<&'static str>> {
        use crate::game_logic::host_partition_collision_physics_residual::{
            VehicleCrashImmobileOutcome, vehicle_crash_destroys_vehicle, vehicle_crash_weapon_name,
        };
        let outcome = {
            let Some(v) = self.objects.get(&vehicle_id) else {
                return Ok(None);
            };
            let Some(o) = self.objects.get(&other_id) else {
                return Ok(None);
            };
            // Loose wreckage already comes to rest against the wall it hits.
            if v.motion.loose.is_some() {
                return Ok(None);
            }
            v.evaluate_vehicle_crash_into(o)
        };
        if matches!(outcome, VehicleCrashImmobileOutcome::None) {
            return Ok(None);
        }
        let weapon = vehicle_crash_weapon_name(outcome);
        let pos = self
            .objects
            .get(&vehicle_id)
            .map(|o| o.get_position())
            .unwrap_or(glam::Vec3::ZERO);
        // C++ TheWeaponStore->createAndFireTempWeapon(template, obj, pos)
        // then destroyObject for structures (PhysicsUpdate.cpp:1361-1364).
        // Non-vehicles skip the weapon but still destroyObject.
        if let Some(weapon) = weapon {
            let spec = crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadEphemeralWeaponSpec {
                module_source_index: 0,
                weapon_template_name: weapon.to_string(),
                weapon_slot:
                    crate::game_logic::host_temporary_weapon_behavior::TemporaryWeaponSlot::Primary,
            };
            self.create_and_fire_temp_weapon_with_effects(vehicle_id, &spec, presentation_effects)?;
        }
        if vehicle_crash_destroys_vehicle(outcome) {
            if let Some(v) = self.objects.get_mut(&vehicle_id) {
                // Damage authority: HP last-writer via damage log; destroy flag stays host.
                let hp = v.active_body_ledger.health.current.max(1.0);
                {
                    v.internal_change_health(-v.active_body_ledger.health.current);
                }
                v.status.destroyed = true;
                v.status.death.kind = crate::game_logic::host_usa_pilot::HostDeathType::Exploded;
            }
            if let Some(weapon) = weapon {
                self.queue_audio_event(
                    AudioEventRequest::new(weapon)
                        .with_object(vehicle_id)
                        .with_position(pos)
                        .with_priority(200),
                );
            }
        } else if let Some(weapon) = weapon {
            self.queue_audio_event(
                AudioEventRequest::new(weapon)
                    .with_object(vehicle_id)
                    .with_position(pos)
                    .with_priority(160),
            );
        }
        if vehicle_crash_destroys_vehicle(outcome) {
            self.request_object_destruction_with_effects(vehicle_id, None, presentation_effects)?;
        }
        Ok(Some(weapon.unwrap_or("")))
    }
    /// C++ `OpenContain::getContainedItemsMass` walk — refresh hull cache so
    /// `Object::physics_get_mass` matches `m_mass + contain->getContainedItemsMass()`.
    pub fn sync_contained_items_mass(&mut self, container_id: ObjectId) {
        let occ = self
            .objects
            .get(&container_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();
        let mut mass = 0.0;
        for oid in occ {
            if oid == container_id {
                continue;
            }
            self.sync_contained_items_mass(oid);
            if let Some(o) = self.objects.get(&oid) {
                mass += o.physics_get_mass();
            }
        }
        if let Some(c) = self.objects.get_mut(&container_id) {
            c.motion.physics.contained_items_mass = mass;
        }
    }

    /// C++ Object::getCarrierDeckHeight — producer's ParkingPlace landing offset.
    pub(crate) fn carrier_deck_height_for(&self, obj: &Object) -> f32 {
        let Some(pid) = obj.work.producer_id else {
            return 0.0;
        };
        self.objects
            .get(&pid)
            .and_then(|p| p.thing().template.docking.parking_place.as_ref())
            .map(|pp| pp.landing_deck_height_offset)
            .unwrap_or(0.0)
    }

    /// Both the airborne test and the post-travel contact use the same
    /// effective deck. Landing audio can query the carrier even before
    /// the aircraft is attached to its deck.
    pub(super) fn movement_deck_offset(&self, obj: &Object) -> Option<f32> {
        if obj.core.object_status_bits == 0
            || obj.work.producer_id.is_none()
            || !obj.has_object_status_bit("DECK_HEIGHT_OFFSET")
        {
            return None;
        }
        Some(self.carrier_deck_height_for(obj))
    }

    pub(crate) fn physics_ground_y_with_deck(&self, obj: &Object, terrain_y: f32) -> f32 {
        self.movement_deck_offset(obj)
            .map_or(terrain_y, |offset| terrain_y + offset)
    }

    pub(crate) fn dispatch_physics_ground_collide_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if let Some(object) = self.objects.get_mut(&id) {
            object.motion.physics_motion.take_pending_ground_collide();
            if object.thing().template.transport.contain_module.kind == ContainModuleKind::Parachute {
                return self.parachute_on_ground_collide_owned(id, presentation_effects);
            }
            if object
                .transit.contained_by
                .and_then(|container| self.objects.get(&container))
                .is_some_and(|container| {
                    container.thing().template.transport.contain_module.kind == ContainModuleKind::Parachute
                })
            {
                return Ok(()); // rider collision never proxies a parent's module callback
            }
        }
        let (container, is_chute) = {
            let Some(o) = self.objects.get_mut(&id) else {
                return Ok(());
            };
            o.motion.physics_motion.take_pending_ground_collide();
            let chute = o.is_parachuting()
                || o.identity.template_name
                    .as_bytes()
                    .windows(9)
                    .any(|w| w.eq_ignore_ascii_case(b"parachute"));
            (o.transit.contained_by, chute)
        };
        let chute_id = if is_chute {
            Some(id)
        } else {
            container.filter(|cid| {
                self.objects.get(cid).is_some_and(|c| {
                    c.is_parachuting()
                        || c.identity.template_name
                            .as_bytes()
                            .windows(9)
                            .any(|w| w.eq_ignore_ascii_case(b"parachute"))
                })
            })
        };
        if let Some(cid) = chute_id {
            // C++ ParachuteContain::onCollide(NULL) land residual.
            self.tick_eject_parachute_residual_with_effects(cid, presentation_effects)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "physics_damage_owner_tests.rs"]
mod physics_damage_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "physics_fx_owner_tests.rs"]
mod physics_fx_owner_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "physics_death_phase_tests.rs"]
mod physics_death_phase_tests;

#[cfg(all(test, feature = "game_client"))]
#[path = "physics_landing_phase_tests.rs"]
mod physics_landing_phase_tests;

#[cfg(test)]
#[path = "physics/source_z_owner_tests.rs"]
mod source_z_owner_tests;
