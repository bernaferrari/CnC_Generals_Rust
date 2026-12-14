//! Host scripts `impl GameLogic` — `rebuild_dozer`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! capture / sell / dozer / rebuild holes / sole benefactor
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use crate::game_logic::world_objects::ObjectCapture;

mod capture_modules;

use generals_sim::object_death::{
    ObjectDeathReconstructionFacts, ObjectDeathReconstructionHoleFacts,
    ObjectDeathReconstructionHost, ObjectDeathReconstructionOutcome,
};

/// A builder may turn at the dock. Reserve the entire turning circle even
/// when the blade happens to point away from the nearest wall on arrival.
fn vehicle_overlaps_wall(
    point: Vec3,
    vehicle: &crate::game_logic::HostGeometryInfo,
    center: Vec3,
    yaw: f32,
    wall: &crate::game_logic::HostGeometryInfo,
) -> bool {
    let delta = point - center;
    let clearance = vehicle.bounding_circle_radius() + 2.;
    if delta.y > wall.max_height_above_position() + vehicle.max_height_below_position()
        || -delta.y > vehicle.max_height_above_position() + wall.max_height_below_position()
        || delta.x * delta.x + delta.z * delta.z >= (wall.bounding_circle_radius() + clearance).powi(2)
    {
        return false;
    }
    if wall.geom_type != crate::game_logic::HostGeometryType::Box {
        return true;
    }
    let (s, c) = yaw.sin_cos();
    let dx = ((delta.x * c - delta.z * s).abs() - wall.major_radius).max(0.);
    let dz = ((delta.x * s + delta.z * c).abs() - wall.minor_radius).max(0.);
    dx * dx + dz * dz < clearance * clearance
}

/// Preserve the five-cell END retreat in open ground. In a narrow lane
/// stop before the first obstructed cell, even if the far endpoint is clear.
fn clear_retreat(dock: Vec3, end: Vec3, clear: impl Fn(Vec3) -> bool) -> Vec3 {
    let mut best = dock;
    for step in 1..=5 {
        let candidate = if step == 5 { end } else { dock.lerp(end, step as f32 / 5.) };
        if !clear(candidate) {
            break;
        }
        best = candidate;
    }
    best
}

/// Prefer a reachable working position on the nearest face of the scaffold.
/// The original five-unit probe can clear the fence while the blade and
/// tracks still overlap it. Reserve the vehicle's turning circle as well.
fn scaffold_vehicle_dock(
    source: Vec3,
    target: Vec3,
    yaw: f32,
    shape: crate::game_logic::HostGeometryInfo,
    radius: f32,
    query: &crate::game_logic::host_repair::DozerFindPositionQuery<'_>,
) -> Option<Vec3> {
    use crate::game_logic::host_repair::{
        DOZER_FIND_POSITION_OVERLAP_SPHERE, DozerFindPositionQuery, PATHFIND_CELL_SIZE_F,
        find_position_around_dozer,
    };
    use glam::Vec2;
    let (s, c) = yaw.sin_cos();
    let forward = Vec2::new(c, -s);
    let side = Vec2::new(s, c);
    let local = |point: Vec3| {
        let offset = Vec2::new(point.x - target.x, point.z - target.z);
        Vec2::new(offset.dot(forward), offset.dot(side))
    };
    let half = Vec2::new(shape.major_radius, shape.minor_radius).max(Vec2::ZERO);
    let rectangular = shape.geom_type == crate::game_logic::HostGeometryType::Box;
    let start = local(source);
    // The raised blade and the temporary fence project beyond the two
    // collision shapes. Try one extra grid cell, then the normal vehicle
    // clearance in tight lanes before falling back to the original probe.
    let minimum = radius + DOZER_FIND_POSITION_OVERLAP_SPHERE;
    let find_dock = |clearance: f32| {
        let preferred = if rectangular {
            let edge = start.clamp(-half, half);
            if let Some(outward) = (start - edge).try_normalize() {
                edge + outward * clearance
            } else {
                // A queued build can begin with the builder inside the new pad.
                let depth = half - start.abs();
                if depth.x < depth.y {
                    Vec2::new((half.x + clearance) * start.x.signum(), start.y)
                } else {
                    Vec2::new(start.x, (half.y + clearance) * start.y.signum())
                }
            }
        } else {
            start.try_normalize().unwrap_or(Vec2::X) * (half.x + clearance)
        };
        let offset = forward * preferred.x + side * preferred.y;
        let seed = target + Vec3::new(offset.x, 0.0, offset.y);
        let blocked = |candidate| {
            let point = local(candidate);
            let gap = if rectangular {
                (point.abs() - half).max(Vec2::ZERO).length()
            } else {
                point.length() - half.x
            };
            // Keep alternate positions alongside the fence, even when the
            // nearest work cell is blocked. Reuse all original terrain/path checks.
            gap + 0.001 < clearance
                || gap > clearance + PATHFIND_CELL_SIZE_F
                || query.overlaps_object.is_some_and(|test| test(candidate))
        };
        find_position_around_dozer(seed, &DozerFindPositionQuery {
            overlaps_object: Some(&blocked),
            ..*query
        })
    };
    find_dock(minimum + PATHFIND_CELL_SIZE_F).or_else(|| find_dock(minimum))
}

struct OwnedObjectDeathReconstructionHost<'world, 'effects, 'presentation> {
    world: &'world mut GameLogic,
    effects: &'effects mut crate::game_logic::ScriptPresentationEffects<'presentation>,
    admission: Option<(u64, u64)>,
}

impl ObjectDeathReconstructionHost for OwnedObjectDeathReconstructionHost<'_, '_, '_> {
    fn object_death_reconstruction_facts(
        &mut self,
        object_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathReconstructionFacts> {
        let id = ObjectId(object_id);
        let object = self.world.objects.get(&id)?;
        let exact_instance_live = self.admission.map_or(true, |(birth, epoch)| {
            self.world.spawn_identity_matches(id, birth, epoch)
        });
        Some(ObjectDeathReconstructionFacts {
            exact_instance_live,
            // A direct boundary invocation is already the phase invocation; production
            // requires the actual Object::onDie receipt captured for this birth.
            on_die_started: self.admission.is_none() || object.status.on_die_started,
            reconstructing: object.status.reconstructing,
            producer_id: object.producer_id.map(|producer| producer.0),
            template_name: object.template_name.clone(),
        })
    }

    fn object_death_reconstruction_hole_facts(
        &mut self,
        hole_id: generals_game_domain::primitives::ObjectID,
    ) -> Option<ObjectDeathReconstructionHoleFacts> {
        let hole = self.world.objects.get(&ObjectId(hole_id))?;
        Some(ObjectDeathReconstructionHoleFacts {
            rebuild_hole_behavior_present: hole.rebuild_hole.present,
            restart_base_frame: self.world.frame.max(1),
            worker_respawn_delay: REBUILD_HOLE_WORKER_RESPAWN_FRAMES,
        })
    }

    fn restart_object_death_rebuild_process(
        &mut self,
        hole_id: generals_game_domain::primitives::ObjectID,
        template_name: &str,
        spawner_id: generals_game_domain::primitives::ObjectID,
        worker_due_frame: u32,
    ) -> generals_sim::GameLogicResult<()> {
        let hole_id = ObjectId(hole_id);
        // C++ startRebuildProcess → newWorkerRespawnProcess(existingWorker).
        self.world
            .destroy_rebuild_hole_worker_with_effects(hole_id, &mut *self.effects)?;
        let Some(hole) = self.world.objects.get_mut(&hole_id) else {
            return Ok(());
        };
        hole.rebuild_hole
            .begin_rebuild(template_name.to_owned(), ObjectId(spawner_id), worker_due_frame);
        hole.set_status_masked(false);
        hole.set_status_unselectable(false);
        Ok(())
    }

    fn object_death_attack_transfer_candidates(&mut self) -> Vec<generals_game_domain::primitives::ObjectID> {
        self.world
            .objects
            .ordered_ids()
            .iter()
            .map(|id| id.0)
            .collect()
    }

    fn transfer_object_death_attack(
        &mut self,
        candidate_id: generals_game_domain::primitives::ObjectID,
        dying_id: generals_game_domain::primitives::ObjectID,
        hole_id: generals_game_domain::primitives::ObjectID,
    ) {
        if self.world.transfer_attack_on_object(
            ObjectId(candidate_id),
            ObjectId(dying_id),
            ObjectId(hole_id),
        ) {
            self.world.rebuild_hole_attack_transfers = self
                .world
                .rebuild_hole_attack_transfers
                .saturating_add(1);
        }
    }
}

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn unmanned_reclaim_count_for_test(&self) -> u32 {
        self.unmanned_reclaims
    }

    // The usual action tolerance can be wider than the vehicle. Do not
    // stop early inside a wall when the chosen work point is clear.
    pub(crate) fn at_clear_dozer_dock(
        &self, builder: ObjectId, position: Vec3, radius: f32, dock: Vec3,
    ) -> bool {
        crate::game_logic::host_repair::dozer_within_action_dock(position, radius, dock)
            && (self.vehicle_dock_clear(builder, position) || !self.vehicle_dock_clear(builder, dock))
    }

    pub(crate) fn vehicle_dock_clear(&self, builder: ObjectId, position: Vec3) -> bool {
        let Some(actor) = self.host_object(builder) else { return false; };
        if actor.worker_ai_update || actor.status.airborne_target || actor.is_kind_of(KindOf::Aircraft)
            || actor.status.no_collisions || actor.is_kind_of(KindOf::NoCollide)
            || !actor.geometry_info().authored || !actor.is_kind_of(KindOf::Vehicle)
        {
            return true;
        }
        self.vehicle_placement_clear(actor.geometry_info(), position, Some(builder))
    }

    pub(crate) fn vehicle_placement_clear(
        &self,
        geometry: &crate::game_logic::HostGeometryInfo,
        position: Vec3,
        ignore: Option<ObjectId>,
    ) -> bool {
        !self.objects.registered_values().any(|wall| {
            Some(wall.id) != ignore && wall.is_kind_of(KindOf::Structure)
                && wall.is_alive() && !wall.status.no_collisions
                && wall.contained_by.is_none() && !wall.is_kind_of(KindOf::NoCollide)
                && wall.geometry_info().authored
                && vehicle_overlaps_wall(
                    position, geometry, wall.get_position(),
                    wall.get_orientation(), wall.geometry_info(),
                )
        })
    }

    pub(crate) fn vehicle_end_dock(&self, builder: ObjectId, dock: Vec3, end: Vec3) -> Vec3 {
        clear_retreat(dock, end, |point| self.vehicle_dock_clear(builder, point))
    }

    /// C++ `DozerAIUpdate::findGoodBuildOrRepairPosition` (cpp:1855-1894).
    /// Half-radius seed, then `findPositionAround` (0–100, maxZDelta 10,
    /// `sourceToPathToDest`, ignore target when airborne). Failure keeps seed.
    pub fn find_good_build_or_repair_position(
        &self,
        source: Vec3,
        target: Vec3,
        target_selection_radius: f32,
        airborne: bool,
        ignore_object: Option<ObjectId>,
        source_id: Option<ObjectId>,
    ) -> Vec3 {
        self.find_dozer_task_position(
            source, target, target_selection_radius, airborne, ignore_object, source_id, None,
        )
    }

    pub(crate) fn find_dozer_task_position(
        &self,
        source: Vec3,
        target: Vec3,
        target_selection_radius: f32,
        airborne: bool,
        ignore_object: Option<ObjectId>,
        source_id: Option<ObjectId>,
        build_site: Option<ObjectId>,
    ) -> Vec3 {
        use crate::game_logic::host_repair::{
            DozerFindPositionQuery,
            find_good_build_or_repair_position as snap,
        };
        use generals_sim::pathfinding::PathfindCellType;

        let grid_live =
            self.pathfinding_system.grid.width() > 0 && self.pathfinding_system.grid.height() > 0;
        let height_at = |p: Vec3| self.terrain_height_at(p);
        let is_cliff = |p: Vec3| self.terrain_is_cliff_at(p);
        let is_underwater = |p: Vec3| self.is_underwater_at(p);
        let is_impassable = |p: Vec3| {
            if !grid_live {
                return false;
            }
            let cell = self.pathfinding_system.grid.world_to_grid(p);
            matches!(
                self.pathfinding_system.grid.cell_type(cell),
                PathfindCellType::Impassable
            )
        };
        // C++ tryPosition object check: real geometry against a 5-unit
        // sphere; only ignoreObject and sourceToPathToDest are skipped. A
        // scaffold under construction still blocks its own dock seed.
        let skip: Vec<ObjectId> = ignore_object.into_iter().chain(source_id).collect();
        let overlaps_object = |p: Vec3| {
            self.cpp_try_position_hits_object(
                p,
                0.0,
                self.objects.registered_values().map(|o| o.id),
                &skip,
            )
        };
        let path_exists = |from: Vec3, to: Vec3| {
            if !grid_live {
                return true;
            }
            let surfaces = source_id
                .and_then(|id| self.host_object(id))
                .map(|object| object.locomotor_surfaces)
                .filter(|surfaces| *surfaces != 0)
                .unwrap_or(generals_sim::pathfinding::SURFACE_GROUND);
            self.quick_path_exists_in_world(from, to, surfaces)
        };
        let query = DozerFindPositionQuery {
            airborne,
            source,
            height_at: Some(&height_at),
            is_cliff: Some(&is_cliff),
            is_impassable: Some(&is_impassable),
            is_underwater: Some(&is_underwater),
            overlaps_object: Some(&overlaps_object),
            path_exists: Some(&path_exists),
        };
        if !airborne
            && let Some(actor) = source_id.and_then(|id| self.host_object(id))
            && !actor.worker_ai_update
            && let Some(site) = build_site.and_then(|id| self.host_object(id))
            && site.geometry_info().authored
            && (site.status.under_construction
                || (actor.geometry_info().authored && actor.is_kind_of(KindOf::Vehicle)))
        {
            let blocked = |p| !self.vehicle_dock_clear(actor.id, p) || overlaps_object(p);
            let vehicle_query = DozerFindPositionQuery {
                overlaps_object: Some(&blocked),
                ..query
            };
            // Start near the facing wall for both construction and repair.
            // Searching outward from deep inside a large footprint repeats
            // hundreds of guaranteed misses on every repair tick.
            if let Some(dock) = scaffold_vehicle_dock(
                    source,
                    target,
                    site.get_orientation(),
                    *site.geometry_info(),
                    actor.geometry_info().bounding_circle_radius(),
                    &vehicle_query,
                )
            {
                return dock;
            }
            // A close approach can still fit between the preferred outer
            // ring and the fence, or on the opposite side of a large site.
            let seed = crate::game_logic::host_repair::dozer_repair_approach_position(
                source, target, target_selection_radius,
            );
            if let Some(dock) = crate::game_logic::host_repair::find_position_around_dozer(
                seed, &vehicle_query,
            ) {
                return dock;
            }
        }
        // A cramped site must remain buildable if only the original
        // five-unit probe can fit. Workers and flyers keep the C++ search.
        snap(source, target, target_selection_radius, query)
    }

    /// C++ PhysicsUpdate collision handoff into `VeterancyCrateCollide`
    /// `IsPilot` re-crew.
    ///
    /// Returns true when the pair was handled (vehicle recrewed, infantry destroyed).
    pub fn try_infantry_unmanned_reclaim(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
    ) -> bool {
        self.try_infantry_unmanned_reclaim_with_effects(
            infantry_id,
            vehicle_id,
            &mut Default::default(),
        ).expect("receiving infantry recrew must complete")
    }

    pub(crate) fn try_infantry_unmanned_reclaim_with_effects(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let (inf_team, inf_owner_player_id, inf_level, is_pilot) =
            match self.objects.get(&infantry_id) {
                Some(inf) => (
                    inf.team,
                    inf.owner_player_id,
                    inf.experience.level,
                    inf.is_alive()
                        && inf
                            .thing()
                            .template
                            .veterancy_crate_collide
                            .as_ref()
                            .is_some_and(|metadata| metadata.supports_pilot_recrew()),
                ),
                None => return Ok(false),
            };
        if is_pilot && self.can_execute_pilot_recrew(infantry_id, vehicle_id) {
            let health_bonus = self.veterancy_health_bonus;
            self.with_object_recrew_inputs(
                vehicle_id,
                |vehicle, ownership, audio, feedback, partition, locomotors| {
                    vehicle.apply_pilot_recrew_with_veterancy_rules(
                        inf_team,
                        inf_owner_player_id,
                        inf_level,
                        ownership,
                        audio,
                        feedback,
                        partition,
                        &health_bonus,
                        locomotors,
                    )
                },
            );
            self.admit_host_radar_disabled_edges(vehicle_id);
            let _ = self.transfer_script_object_name(infantry_id, vehicle_id);
            self.destroy_object_with_effects(infantry_id, effects)?;
            self.unmanned_reclaims = self.unmanned_reclaims.saturating_add(1);
            return Ok(true);
        }
        if !self.can_execute_infantry_unmanned_recrew(infantry_id, vehicle_id) {
            return Ok(false);
        }
        self.complete_infantry_unmanned_recrew(infantry_id, vehicle_id, effects)
    }

    /// PhysicsUpdate.cpp:1182-1205. The hull re-enables its original
    /// UNMANNED reason before defection and the infantry's direct deletion.
    pub(in crate::game_logic) fn complete_infantry_unmanned_recrew(
        &mut self,
        infantry_id: ObjectId,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::object::TimedDisable;

        let Some(infantry) = self.objects.get(&infantry_id) else {
            return Ok(false);
        };
        let infantry_birth = std::sync::Arc::downgrade(&infantry.visual_draw_identity_token);
        let Some(hull) = self.objects.get(&vehicle_id).filter(|object| object.is_unmanned()) else {
            return Ok(false);
        };
        let hull_birth = std::sync::Arc::downgrade(&hull.visual_draw_identity_token);

        self.clear_owned_disabled(vehicle_id, TimedDisable::Unmanned);
        if !self.object_birth_matches(vehicle_id, &hull_birth)
            || !self.object_birth_matches(infantry_id, &infantry_birth)
        {
            return Ok(false);
        }
        // ClearDisabled callbacks may change the claimant's team, so read
        // the same installed infantry again at the defection boundary.
        let infantry = &self.objects[&infantry_id];
        let faction = infantry.team;
        let owner = infantry.owner_player_id;
        let team = infantry
            .team_instance_id
            .or_else(|| owner.and_then(|id| self.host_default_team_id(id)));
        let hull = self.objects.get_mut(&vehicle_id).expect("receiving hull birth");
        hull.status.unmanned_owner_team = None;
        hull.status.unmanned_owner_player_id = None;
        hull.set_private_captured(true);

        match team {
            Some(destination) if hull.owner_player_id.is_some() => {
                self.defect_host_object_with_effects(vehicle_id, destination, 0, effects)?;
            }
            Some(destination) => {
                self.set_host_object_team_with_effects(vehicle_id, destination, effects)?;
            }
            None => {
                hull.set_team_and_owner_with_partition_owner(
                    faction, owner, &mut self.ownership_events, &mut self.partition_manager,
                );
            }
        }
        if !self.object_birth_matches(vehicle_id, &hull_birth)
            || !self.object_birth_matches(infantry_id, &infantry_birth)
        {
            return Ok(false);
        }
        let _ = self.transfer_script_object_name(infantry_id, vehicle_id);
        self.destroy_object_with_effects(infantry_id, effects)?;
        self.unmanned_reclaims = self.unmanned_reclaims.saturating_add(1);
        Ok(true)
    }

    /// C++ TunnelContain::onCapture residual.
    ///
    /// Re-home entrance: `onTunnelDestroyed(old)` then `onTunnelCreated(new)`.
    /// Passengers are NOT kicked (`isKickOutOnCapture=false`). Last old-owner
    /// entrance cave-in destroys the shared pool (`TunnelTracker::destroyObject`).
    pub fn on_capture_tunnel_network_residual(
        &mut self,
        tunnel_id: ObjectId,
        old_team: Team,
        new_team: Team,
    ) {
        self.on_capture_tunnel_network_residual_with_effects(
            tunnel_id,
            old_team,
            new_team,
            &mut Default::default(),
        )
    }

    pub(crate) fn on_capture_tunnel_network_residual_with_effects(
        &mut self,
        tunnel_id: ObjectId,
        old_team: Team,
        new_team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let is_tunnel = self
            .objects
            .get(&tunnel_id)
            .map(|o| {
                o.is_tunnel_network_style_container()
            })
            .unwrap_or(false);
        if !is_tunnel {
            return;
        }

        let registered = self.tunnel_network.player_holding_tunnel(tunnel_id);
        let mut new_key = self
            .objects
            .get(&tunnel_id)
            .map(|o| o.tunnel_system_key())
            .unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, new_team)
            });
        let old_key = registered
            .or_else(|| self.unique_player_id_for_team(old_team))
            .unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, old_team)
            });
        if old_key == new_key {
            if old_team == new_team {
                return;
            }
            // `set_team` without owner flip (tests / stale writeback): still
            // rematch onto the new faction's controlling player.
            new_key = self.unique_player_id_for_team(new_team).unwrap_or_else(|| {
                crate::game_logic::host_tunnel_network::tunnel_system_key(None, new_team)
            });
            if old_key == new_key {
                return;
            }
        }

        let remaining_old: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(id, o)| {
                **id != tunnel_id
                    && o.tunnel_system_key() == old_key
                    && o.is_alive()
                    && !o.status.sold
                    && (o.is_tunnel_network_style_container())
            })
            .map(|(id, _)| *id)
            .collect();

        let outcome = self
            .tunnel_network
            .on_tunnel_destroyed(old_key, tunnel_id, &remaining_old);
        if outcome.cave_in {
            for uid in outcome.cave_in_units {
                if let Some(unit) = self.objects.get_mut(&uid) {
                    let containment_actor_id = unit.id;
                    Self::set_owned_containment_in_parts(
                        &mut self.objects,
                        &mut self.partition_manager,
                        &mut self.ai_groups,
                        &mut self.pathfinding_system,
                        containment_actor_id,
                        None,
                        true,
                    );
                    let unit = self
                        .objects
                        .get_mut(&containment_actor_id)
                        .expect("containment operation preserves this birth");
                    unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                        &mut self.queued_audio_events,
                    ));
                    unit.set_status_moving(false);
                    unit.set_status_attacking(false);
                    unit.status.destroyed = true;
                    unit.internal_change_health(-unit.health.current);
                }
                // C++ dying-object combat engagement clear goes through the
                // AI decision channel (Object::onDie → aiIdle family); the
                // cave-in eject must log StopAttack under decision authority.
                self.clear_target_decision_aware(uid);
                let _ = self.mark_object_for_destruction_with_effects(uid, Some(new_team), effects);
                self.capture_tunnel_last_ejects = self.capture_tunnel_last_ejects.saturating_add(1);
            }
        } else if let Some(valid) = outcome.remapped_to {
            let pool = self.tunnel_network.contained_for_player(old_key);
            let remapped: Vec<ObjectId> = pool
                .into_iter()
                .filter(|&uid| {
                    self.objects
                        .get(&uid)
                        .is_some_and(|u| u.contained_by == Some(tunnel_id))
                })
                .collect();
            for uid in remapped {
                if let Some(unit) = self.objects.get_mut(&uid) {
                    let containment_actor_id = unit.id;
                    Self::set_owned_containment_in_parts(
                        &mut self.objects,
                        &mut self.partition_manager,
                        &mut self.ai_groups,
                        &mut self.pathfinding_system,
                        containment_actor_id,
                        Some(valid),
                        true,
                    );
                    let unit = self
                        .objects
                        .get_mut(&containment_actor_id)
                        .expect("containment operation preserves this birth");
                }
                self.admit_object_drawable_deselection(uid);
                // C++ Object::onContainedBy restamps m_containedByFrame.
                self.tunnel_network
                    .stamp_contained_by_frame(uid, self.frame);
            }
        }

        self.tunnel_network.on_tunnel_created(new_key, tunnel_id);
        self.capture_tunnel_transfers = self.capture_tunnel_transfers.saturating_add(1);
        // C++ Object::onCapture → getAIUpdateInterface()->aiIdle(CMD_FROM_AI)
        // (Object.cpp:4512-4514): the captured entrance's AI decision flips
        // through the decision channel; GameWorld stays last-writer.
        {}
    }

    /// C++ Object::onCapture residual (after ownership flip).
    ///
    /// - OpenContain/TransportContain: kick passengers (tunnels/caves skip)
    /// - AIUpdateInterface::aiIdle when owner changes
    /// - Skirmish AI sells captured faction structures
    /// - Deselect from former owners' selection lists
    pub fn on_capture_object_residual(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
    ) -> generals_sim::GameLogicResult<()> {
        self.on_capture_object_residual_with_effects(
            object_id,
            old_team,
            new_team,
            &mut Default::default(),
        )
    }

    pub(crate) fn on_capture_object_residual_with_effects(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Compatibility entrypoint for callers that still identify owners by faction.
        self.on_capture_object_owned_with_effects(
            object_id,
            old_team,
            new_team,
            old_team != new_team,
            effects,
            None,
        )?;
        if old_team != new_team {
            // Object::defect owns this phase; retain it only for unmigrated callers.
            self.defect_all_parked_units_with_effects(object_id, effects)?;
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.set_private_captured(true);
                object.deselect();
            }
            self.admit_local_drawable_deselected(object_id);
            for player in self.players.values_mut() {
                let before = player.selected_objects.len();
                player.selected_objects.retain(|&id| id != object_id);
                if player.selected_objects.len() != before {
                    self.capture_deselections = self.capture_deselections.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    /// Receiving Object::onCapture callback after the exact team transition.
    /// `owner_changed` compares player identity, independently of faction.
    pub(in crate::game_logic) fn on_capture_object_owned(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        owner_changed: bool,
    ) -> generals_sim::GameLogicResult<()> {
        self.on_capture_object_owned_with_effects(
            object_id,
            old_team,
            new_team,
            owner_changed,
            &mut Default::default(),
            None,
        )
    }

    pub(in crate::game_logic) fn on_capture_object_owned_with_effects(
        &mut self,
        object_id: ObjectId,
        old_team: Team,
        new_team: Team,
        owner_changed: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        capture_context: Option<ObjectCapture>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let captured_owner_player_id = self.player_owner_for_host_object(object);

        // Object.cpp:4514: aiIdle precedes score credit and module callbacks.
        if owner_changed && object.has_ai_update_interface() {
            if let Some(object) = self.objects.get_mut(&object_id) {
                object.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                object.set_status_moving(false);
                object.set_status_attacking(false);
                object.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            self.clear_target_decision_aware(object_id);
        }
        // ScoreKeeper.cpp:196–224 counts structures only, with scoring enabled.
        if self.is_scoring_enabled()
            && self
                .objects
                .get(&object_id)
                .is_some_and(|object| object.is_kind_of(KindOf::Structure))
        {
            let score_facts = self.objects.get(&object_id).map(|object| {
                (
                    object.template_name.clone(),
                    super::super::score_kind_of(object.get_template()),
                )
            });
            if let (Some((name, mask)), Some(player)) = (
                score_facts,
                captured_owner_player_id.and_then(|player_id| self.get_player_mut(player_id)),
            ) {
                player.statistics.record_captured(&name, &mask);
            }
        }

        if !self.run_object_capture_modules(
            object_id, old_team, new_team, owner_changed, capture_context.as_ref(), effects,
        )? {
            return Ok(());
        }

        // C++ Player::becomingTeamMember → awardInitialCaptureBonus always
        // resets depositOnFrame. Recapture must re-arm the 12s clock even
        // when InitialCaptureBonus was already paid.
        if crate::game_logic::host_oil_derrick::is_oil_derrick_template(
            self.objects
                .get(&object_id)
                .map(|o| o.template_name.as_str())
                .unwrap_or(""),
        ) {
            if new_team == Team::Neutral {
                self.oil_derricks.mark_neutral_owner(object_id);
            } else {
                let owner_key = captured_owner_player_id.unwrap_or(u32::MAX);
                if self
                    .oil_derricks
                    .note_non_neutral_gain(object_id, owner_key)
                {
                    let interval = self
                        .objects
                        .get(&object_id)
                        .map_or(
                            crate::game_logic::host_oil_derrick::LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
                            |object| {
                                crate::game_logic::host_oil_derrick::auto_deposit_values(
                                    object.get_template(),
                                    crate::game_logic::host_oil_derrick::LEGACY_OIL_DERRICK_AUTO_DEPOSIT,
                                )
                            },
                        )
                        .deposit_interval_frames;
                    self.oil_derricks
                        .reschedule_after_capture(object_id, self.frame, interval);
                }
            }
        }

        // C++ TechBuildingBehavior MODELCONDITION_CAPTURED residual:
        // playable side owner → set CAPTURED; neutral → clear.
        let is_tech = self
            .objects
            .get(&object_id)
            .map(|o| {
                let n = o.template_name.to_ascii_lowercase();
                n.starts_with("tech")
                    || crate::game_logic::host_oil_derrick::is_oil_derrick_template(
                        &o.template_name,
                    )
                    || n.contains("oilrefinery")
                    || n.contains("hospital")
                    || n.contains("artilleryplatform")
                    || n.contains("reinforcementpad")
                    || n.contains("repairbay") && n.contains("tech")
            })
            .unwrap_or(false);
        if is_tech {
            let playable = new_team != Team::Neutral;
            if let Some(obj) = self.objects.get_mut(&object_id) {
                obj.set_captured_model_condition(playable);
            }
            self.capture_tech_model_updates = self.capture_tech_model_updates.saturating_add(1);
        }

        // Object.cpp:4531-4538 follows all behavior callbacks.
        if let Some(object) = self.objects.get_mut(&object_id) {
            object.handle_partition_cell_maintenance_with_partition_owner(
                &mut self.partition_manager,
            );
            object.set_script_unsellable(false);
        }

        // Skirmish AI sells captured faction structures (C++ isSkirmishAIPlayer residual).
        let new_owner_is_ai = captured_owner_player_id
            .and_then(|player_id| self.players.get(&player_id))
            .is_some_and(|player| self.ai_manager.ai_difficulty(player.id).is_some());
        let is_faction = self
            .objects
            .get(&object_id)
            .map(|o| o.is_faction_structure())
            .unwrap_or(false);
        if owner_changed && new_owner_is_ai && is_faction {
            // C++ TheBuildAssistant->sellObject(this)
            if self.start_sell_object_with_effects(object_id, effects)? {
                self.capture_ai_auto_sells = self.capture_ai_auto_sells.saturating_add(1);
            }
        }
        Ok(())
    }

    /// C++ TransportContain::onCapture and the Helix/Overlord overrides.
    pub fn on_capture_kick_passengers(
        &mut self,
        container_id: ObjectId,
        old_team: Team,
        new_team: Team,
    ) {
        self.on_capture_kick_passengers_owned(container_id, old_team != new_team);
    }

    /// Module capture handling uses concrete owner identity, independently of faction.
    pub(in crate::game_logic) fn on_capture_kick_passengers_owned(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
    ) {
        self.on_capture_kick_passengers_owned_with_effects(
            container_id,
            owner_changed,
            &mut Default::default(),
        )
        .expect("capture passengers fixture requires a receiving Team");
    }

    fn on_capture_kick_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.objects.get(&container_id).is_some_and(|container| {
            container.is_helix_transport || container.is_overlord_style_container()
        }) {
            // Neither override calls TransportContain::onCapture for the hull.
            // The nested transfer may call it on the payload itself.
            return self.capture_overlord_helix_payload_with_effects(container_id, effects);
        }
        self.capture_passengers_owned_with_effects(container_id, owner_changed, false, effects);
        Ok(())
    }

    /// Object::defect's post-voice removeAllContained(TRUE) phase, independent
    /// of whether the owners differ. The earlier onCapture already transferred
    /// any portable rider, so do not invoke that rider's capture callbacks again.
    pub(in crate::game_logic) fn on_defect_kick_passengers_owned(&mut self, container_id: ObjectId) {
        self.on_defect_kick_passengers_owned_with_effects(container_id, &mut Default::default());
    }

    pub(in crate::game_logic) fn on_defect_kick_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.capture_passengers_owned_with_effects(container_id, true, true, effects);
    }

    fn capture_passengers_owned_with_effects(
        &mut self,
        container_id: ObjectId,
        owner_changed: bool,
        immediate: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let Some(container) = self.objects.get(&container_id) else {
            return;
        };
        // C++ GarrisonContain inherits OpenContain's no-op `onCapture`; only
        // Object::defect's separate `isKickOutOnCapture` path removes occupants.
        // Do not turn an ordinary apparent-controller recalculation on the
        // first arriving rider into an immediate Garrison ejection.
        if !immediate && container.is_garrison_contain() {
            return;
        }
        // C++ TunnelContain/CaveContain isKickOutOnCapture = false.
        if container.is_tunnel_network_style_container()
            || container.is_cave_style_container()
        {
            return;
        }

        if !owner_changed {
            return;
        }

        let portable_id = container.overlord_portable_occupant;
        // C++ OverlordContain::isKickOutOnCapture: FALSE unless redirected bunker.
        let overlord_no_redirect = container.is_overlord_style_container()
            && !container.is_helix_transport
            && self.redirected_containment_owner(container_id) == container_id;
        if overlord_no_redirect {
            return;
        }

        let pos = container.get_position();
        let unmanned = container.status.disabled_unmanned;
        let is_garrison = container.is_garrison_contain();
        let uses_exit_busy = container.uses_transport_contain_exit_busy();
        let can_contain = container.can_contain();
        let template_lc = container.template_name.to_ascii_lowercase();
        let is_overlord_helix = container.is_overlord_style_container()
            || container.is_helix_transport
            || portable_id.is_some();
        let walk_exit = !immediate
            && !is_overlord_helix
            && !unmanned
            && !is_garrison
            && (uses_exit_busy || can_contain || {
                template_lc.contains("humvee")
                    || template_lc.contains("chinook")
                    || template_lc.contains("crawler")
                    || template_lc.contains("battlebus")
                    || template_lc.contains("technical")
                    || template_lc.contains("outpost")
                    || template_lc.contains("helix")
            });
        let mut occupants: Vec<ObjectId> = container
            .contained_units()
            .into_iter()
            .filter(|&id| Some(id) != portable_id)
            .collect();
        occupants.retain(|&id| {
            !self.objects.get(&id).is_some_and(|occ| {
                occ.is_kind_of(KindOf::PortableStructure)
            })
        });
        if let Some(pid) = portable_id {
            if let Some(addon) = self.objects.get(&pid) {
                occupants.extend(addon.contained_units());
            }
        }
        if occupants.is_empty() {
            return;
        }
        // C++ TransportContain::onCapture: unmanned → removeAllContained;
        // otherwise orderAllPassengersToExit (walk + ExitDelay).
        // Overlord/Helix infantry use Object.cpp:6187-6191 removeAllContained.
        if walk_exit {
            let n = occupants.len() as u32;
            if let Some(c) = self.objects.get_mut(&container_id) {
                c.unit_ai_runtime.update_transport_movement(|movement| {
                    movement.pending_evacuate = true;
                });
            }
            self.capture_kick_outs = self.capture_kick_outs.saturating_add(n);
            return;
        }
        for (i, uid) in occupants.into_iter().enumerate() {
            if self.objects.get(&container_id).is_some_and(|container| {
                container.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
            }) {
                self.railed_remove_contained_with_effects(container_id, uid, effects)
                    .expect("rail capture removal requires its receiving services");
                self.capture_kick_outs = self.capture_kick_outs.saturating_add(1);
                continue;
            }
            self.remove_owned_occupant_with_bonus_callback(container_id, uid, effects);
            if let Some(pid) = portable_id {
                self.remove_owned_occupant_with_bonus_callback(pid, uid, effects);
            }
            if let Some(unit) = self.objects.get_mut(&uid) {
                let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                let offset = glam::Vec3::new(angle.cos(), 0.0, angle.sin()) * 10.0;
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                if !self.set_owned_object_position_with_effects(
                    uid,
                    pos + offset,
                    tree_move_frame,
                    effects,
                ) {
                    continue;
                }
                let unit = self
                    .objects
                    .get_mut(&uid)
                    .expect("position callback preserves this birth");
                unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                {}
                let containment_actor_id = unit.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let unit = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                unit.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                {}
                unit.set_status_moving(false);
                unit.set_status_attacking(false);
            }
            self.capture_kick_outs = self.capture_kick_outs.saturating_add(1);
        }
    }

    /// C++ OpenContain::onSelling: eject containment passengers.
    /// ParkingPlace runs separately after the selling object enters AI idle.
    pub fn on_selling_container_residual(&mut self, structure_id: ObjectId) {
        self.on_selling_container_residual_with_effects(structure_id, &mut Default::default())
    }

    pub(crate) fn on_selling_container_residual_with_effects(
        &mut self,
        structure_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.frame;
        let Some(container) = self.objects.get(&structure_id) else {
            return;
        };
        // ParkingPlace's docked roster has a host containment projection, but
        // that does not install C++ OpenContain::onSelling on the airfield.
        if container.thing().template.contain_module.kind == ContainModuleKind::None {
            return;
        }
        if container.is_cave_style_container() {
            // CaveContain inherits OpenContain::onSelling, whose virtual
            // roster is the shared CaveIndex tracker. AIExit only enters its
            // state here; the exit update performs the actual removal.
            self.order_owned_passengers_to_exit_with_effects(
                structure_id,
                false,
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
                effects,
            );
            return;
        }
        let pos = container.get_position();
        // Snapshot occupants.
        let occupants: Vec<ObjectId> = self
            .objects
            .get(&structure_id)
            .map(|o| o.contained_units())
            .unwrap_or_default();

        // Eject passengers around structure (OpenContain::onSelling).
        for (i, uid) in occupants.iter().copied().enumerate() {
            if self.objects.get(&structure_id).is_some_and(|container| {
                container.thing().template.contain_module.kind == crate::game_logic::ContainModuleKind::RailedTransport
            }) {
                if self.objects.get(&uid).is_some_and(|rider| rider.has_ai_update_interface()) {
                    if let Some(config) = self.railed_dock_config(structure_id) {
                        self.railed_dock_unload(structure_id, config, false, effects)
                            .expect("rail selling exit requires its receiving services");
                    }
                }
                self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1);
                continue;
            }
            self.remove_owned_occupant_with_bonus_callback(structure_id, uid, effects);
            // Eject residual.
            if let Some(unit) = self.objects.get_mut(&uid) {
                let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                let offset = glam::Vec3::new(angle.cos(), 0.0, angle.sin()) * 10.0;
                unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                if !self.set_owned_object_position_with_effects(
                    uid,
                    pos + offset,
                    tree_move_frame,
                    effects,
                ) {
                    self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1);
                    continue;
                }
                let unit = self
                    .objects
                    .get_mut(&uid)
                    .expect("position callback preserves this birth");
                unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                    &mut self.queued_audio_events,
                ));
                let containment_actor_id = unit.id;
                Self::set_owned_containment_in_parts(
                    &mut self.objects,
                    &mut self.partition_manager,
                    &mut self.ai_groups,
                    &mut self.pathfinding_system,
                    containment_actor_id,
                    None,
                    true,
                );
                let unit = self
                    .objects
                    .get_mut(&containment_actor_id)
                    .expect("containment operation preserves this birth");
                unit.set_ai_state(
                    AIState::Idle,
                    self.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                {}
                unit.set_status_moving(false);
                unit.set_status_attacking(false);
            }
            self.sell_passengers_ejected = self.sell_passengers_ejected.saturating_add(1);
        }

        // C++ TunnelContain::onSelling: last tunnel kicks shared pool passengers.
        let is_tunnel = self
            .objects
            .get(&structure_id)
            .map(|o| {
                o.is_tunnel_network_style_container()
            })
            .unwrap_or(false);
        if is_tunnel {
            let player_id = self
                .objects
                .get(&structure_id)
                .map(|o| o.tunnel_system_key());
            if let Some(player_id) = player_id {
                let tunnel_count = self
                    .objects
                    .registered_values()
                    .filter(|o| {
                        o.is_alive()
                            && o.tunnel_system_key() == player_id
                            && o.id != structure_id
                            && !o.status.sold
                            && (o.is_tunnel_network_style_container())
                    })
                    .count();
                // friend_getTunnelCount()==1 means this is the last (others already gone).
                // Count other live tunnels; if 0, we are last.
                if tunnel_count == 0 {
                    let units = self.tunnel_network.contained_for_player(player_id);
                    for (i, uid) in units.into_iter().enumerate() {
                        let Some(birth) = self.objects.get(&uid).map(|unit| unit.visual_object_generation)
                        else {
                            continue;
                        };
                        let epoch = self.visual_world_epoch;
                        if !self.exit_tunnel_network_unit_with_effects(uid, structure_id, effects) {
                            continue;
                        }
                        if !self.spawn_identity_matches(uid, birth, epoch) {
                            continue;
                        }

                        if let Some(unit) = self.objects.get_mut(&uid) {
                            let angle = (uid.0 as f32 + i as f32 * 1.11) * 0.7;
                            let offset = glam::Vec3::new(angle.cos(), 0.0, angle.sin()) * 10.0;
                            unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            let _ = unit;
                            if !self.set_owned_object_position_with_effects(uid, pos + offset, tree_move_frame, effects) {
                                continue;
                            }
                            let Some(unit) = self.objects.get_mut(&uid) else { continue };
                            unit.clear_target(&mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ));
                            unit.set_ai_state(
                                AIState::Idle,
                                self.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                            {}
                            unit.set_status_moving(false);
                            unit.set_status_attacking(false);
                        }
                        self.sell_passengers_ejected =
                            self.sell_passengers_ejected.saturating_add(1);
                        self.sell_tunnel_last_ejects =
                            self.sell_tunnel_last_ejects.saturating_add(1);
                    }
                }
            }
        }
    }

    pub fn start_sell_object(&mut self, object_id: ObjectId) -> generals_sim::GameLogicResult<bool> {
        self.start_sell_object_with_effects(object_id, &mut Default::default())
    }

    pub(crate) fn start_sell_object_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(false);
        };
        if !obj.is_alive() || !obj.is_kind_of(KindOf::Structure) {
            return Ok(false);
        }
        // C++ BuildAssistant::sellObject has no UNDER_CONSTRUCTION / RECONSTRUCTING
        // gate (BuildAssistant.cpp:1478-1500). Already-sold matches the sell-list
        // duplicate check.
        if obj.status.sold {
            return Ok(false);
        }
        if obj.is_script_unsellable() {
            return Ok(false);
        }
        if self.sell_list.contains(object_id) {
            return Ok(false);
        }
        let team = obj.team;
        let frame = self.frame;
        if let Some(obj) = self.objects.get_mut(&object_id) {
            // C++ setConstructionPercent(99.9f) on 0..100 scale → host 0.999
            obj.construction_percent = 0.999;

            obj.set_status_sold(true);
            obj.set_status_unselectable(true);
            // Wave 212: deselect logs host_status selected last-writer.
            obj.deselect();
            obj.apply_sell_scaffold_model_conditions();
        }
        // Deselect from all players.
        for p in self.players.values_mut() {
            p.selected_objects.retain(|&id| id != object_id);
        }
        self.admit_local_drawable_deselected(object_id);
        self.sell_list.enqueue(object_id, frame);
        self.sell_process_starts = self.sell_process_starts.saturating_add(1);
        // BuildAssistant.cpp: callbacks observe the installed SOLD/list state.
        self.cancel_all_production(object_id);
        self.on_selling_container_residual_with_effects(object_id, effects);
        self.apply_owned_idle(
            object_id,
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI,
        );
        let killed = self.kill_all_parked_units_with_effects(object_id, effects)?;
        self.sell_parked_units_killed = self.sell_parked_units_killed.saturating_add(killed);
        // C++ sellObject: destroy mines owned by this structure (producerID).
        let mine_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, o)| {
                if !o.is_alive() {
                    return None;
                }
                if o.mine_data.is_none() {
                    return None;
                }
                let producer = o
                    .producer_id
                    .or_else(|| o.mine_data.as_ref().and_then(|m| m.producer_id));
                if producer == Some(object_id) {
                    Some(*id)
                } else {
                    None
                }
            })
            .collect();
        for mid in mine_ids {
            let _ = self.destroy_object_with_effects(mid, effects);
            self.sell_owned_mines_destroyed = self.sell_owned_mines_destroyed.saturating_add(1);
        }
        let _ = team;
        Ok(true)
    }

    /// C++ BuildAssistant::update sell list residual.

    pub(crate) fn update_sell_list(&mut self) {
        self.update_sell_list_with_effects(&mut Default::default())
    }

    pub(crate) fn update_sell_list_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let frame = self.frame;
        let objects = &mut self.objects;
        let finished = self.sell_list.advance(|sale| {
            let obj = objects.get_mut(&sale.object_id)?;
            if !obj.is_alive() {
                return None;
            }
            let step = sale.step(frame, obj.construction_percent);
            obj.construction_percent = step.construction_percent;
            if step.reached_ground {
                obj.apply_sold_model_condition();
            }
            Some(step)
        });
        for id in finished {
            // Refund structure sell value then destroy.
            let (team, owner_player_id, refund) = if let Some(obj) = self.objects.get(&id) {
                let owner_player_id = self.player_owner_for_host_object(obj);
                (
                    obj.team,
                    owner_player_id,
                    self.sell_refund_for_object(obj, owner_player_id),
                )
            } else {
                continue;
            };
            if refund > 0 {
                if let Some(player_id) = owner_player_id {
                    if let Some((player, economy_events)) =
                        self.player_and_economy_events_mut(player_id)
                    {
                        player.apply_supply_gain(refund, economy_events);
                    }
                }
            }
            // Cancel any leftover production (C++ cancel again at finish).
            self.cancel_all_production(id);
            let _ = self.destroy_object_with_effects(id, effects);
            self.sell_process_finishes = self.sell_process_finishes.saturating_add(1);
            let msg = crate::localization::localize("hud.sell.complete", "Structure sold");
            self.queue_radar_message_for_team(team, msg);
        }
    }

    /// Wave 716: after GW construction writeback records sell-ready structures,
    /// host applies refund/destroy in the same coupled tick (not next frame).

    /// C++ `BuildAssistant::update`: a non-zero Object INI `RefundValue`
    /// overrides the ordinary `calcCostToBuild(player) * SellPercentage`
    /// calculation.  The completion paths (normal host tick and coupled
    /// GameWorld writeback) deliberately share this one calculation.
    fn sell_refund_for_object(&self, object: &Object, owner_player_id: Option<u32>) -> u32 {
        let authored_refund = object.thing().template.refund_value;
        if authored_refund != 0 {
            return authored_refund as u32;
        }

        let build_cost = owner_player_id
            .map(|player_id| {
                self.modified_build_cost_supplies(
                    player_id,
                    &object.template_name,
                    object.thing().template.build_cost.supplies,
                )
            })
            .unwrap_or(object.thing().template.build_cost.supplies);
        ((build_cost as f32) * self.session_sell_percentage).max(0.0) as u32
    }

    /// C++ DozerAIUpdate::cancelTask residual when construction is cancelled/killed.
    ///
    /// Dozers targeting `structure_id` (or actively Constructing nearby same team)
    /// go Idle and clear ACTIVELY_CONSTRUCTING model residual.
    pub fn cancel_dozers_building(
        &mut self,
        structure_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        let ids: Vec<_> = self
            .objects
            .registered_values()
            .filter(|o| o.dozer_tasks.requests[0].target == Some(structure_id))
            .map(|o| o.id)
            .collect();
        for id in &ids {
            let _ = self.dozer_cancel_task_owned(
                *id,
                generals_sim::dozer::DozerTask::Build,
            )?;
        }
        self.dozer_cancel_task_events = self
            .dozer_cancel_task_events
            .saturating_add(ids.len() as u32);
        Ok(())
    }

    /// C++ ActionManager.cpp:463-485 — builder still owns the BUILD task.
    fn builder_is_actively_building(&self, builder_id: ObjectId, structure_id: ObjectId) -> bool {
        self.objects.get(&builder_id).is_some_and(|o| {
            o.dozer_tasks.current
                == generals_sim::dozer::DozerTask::Build
                && o.dozer_tasks.requests[0].target == Some(structure_id)
        })
    }

    /// Drop a recorded builder that is dead or no longer constructing this scaffold.
    fn clear_stale_structure_builder(&mut self, structure_id: ObjectId) {
        let Some(bid) = self.objects.get(&structure_id).and_then(|s| s.builder_id) else {
            return;
        };
        if self.builder_is_actively_building(bid, structure_id) {
            return;
        }
        if let Some(st) = self.objects.get_mut(&structure_id) {
            st.builder_id = None;
        }
    }

    /// C++ WorkerAIUpdate::newTask — leave supply-truck mode and drop dock claim.
    ///
    /// `m_preferredDock = INVALID_ID` plus `AS_DOZER` so other workers are not
    /// queued behind a dock this unit will never finish.
    pub fn worker_exit_supply_for_dozer_task(&mut self, worker_id: ObjectId) {
        self.cancel_dock_reservation(worker_id);
        if let Some(w) = self.objects.get_mut(&worker_id) {
            w.preferred_dock_id = None;
            w.supply_truck_state = crate::game_logic::SupplyTruckState::Idle;
            w.supply_truck_force_pending = false;
            w.supply_truck_next_dock_action_frame = 0;
        }
    }

    /// C++ WorkerStateMachine::supplyTruckSubMachineReadyToLeave → AS_DOZER.
    ///
    /// Player move/attack is not idle and not AI_DOCK, so the supply brain
    /// goes ST_BUSY (`ownerNotDockingOrIdle`) and the master machine leaves
    /// AS_SUPPLY_TRUCK. `resetSupplyTruckBrain` returns the sub-brain to its
    /// default. `m_preferredDock` stays — only `newTask` clears it.
    /// Live Idle must not re-enter Wanting after this park.
    pub fn worker_exit_supply_for_player_command(&mut self, worker_id: ObjectId) {
        let Some(obj) = self.objects.get(&worker_id) else {
            return;
        };
        let eligible = obj.is_kind_of(KindOf::Worker)
            || obj.is_resource_collector()
            || obj.thing().template.supply_truck_metadata.is_some()
            || obj.template_name.to_ascii_lowercase().contains("worker");
        if !eligible {
            return;
        }
        let ferrying = matches!(
            obj.ai_state(),
            AIState::Gathering | AIState::ReturningResources
        ) || matches!(
            obj.supply_truck_state,
            crate::game_logic::SupplyTruckState::Wanting
                | crate::game_logic::SupplyTruckState::DockingWarehouse
                | crate::game_logic::SupplyTruckState::DockingCenter
                | crate::game_logic::SupplyTruckState::Regrouping
        ) || obj.supply_truck_force_pending;
        if !ferrying {
            return;
        }
        self.cancel_dock_reservation(worker_id);
        if let Some(w) = self.objects.get_mut(&worker_id) {
            w.supply_truck_state = crate::game_logic::SupplyTruckState::Idle;
            w.supply_truck_force_pending = false;
            w.supply_truck_next_dock_action_frame = 0;
        }
    }

    /// C++ ActionManager::canResumeConstructionOf residual.
    pub fn can_resume_construction_of(&self, dozer_id: ObjectId, structure_id: ObjectId) -> bool {
        let Some(dozer) = self.objects.get(&dozer_id) else {
            return false;
        };
        let Some(structure) = self.objects.get(&structure_id) else {
            return false;
        };
        if !dozer.is_alive() || !dozer.can_construct() {
            return false;
        }
        if !structure.is_alive() || !structure.is_kind_of(KindOf::Structure) {
            return false;
        }
        let Some(dozer_owner_player_id) = self.player_owner_for_host_object(dozer) else {
            return false;
        };
        let Some(structure_owner_player_id) = self.player_owner_for_host_object(structure) else {
            return false;
        };
        if self.player_relationship(dozer_owner_player_id, structure_owner_player_id)
            != game_engine::common::game_common::Relationship::Allies
        {
            return false;
        }
        if !structure.status.under_construction || structure.status.sold {
            return false;
        }
        // C++ ActionManager.cpp:458-485 — reject only while the recorded
        // builder is alive and currently DOZER_TASK_BUILD on this structure.
        // A dead or re-tasked exclusive builder must not freeze the scaffold.
        if let Some(bid) = structure.builder_id {
            if self.builder_is_actively_building(bid, structure_id) {
                return false;
            }
        }
        // ActionManager.cpp463 consults exactly the stored builder's entered
        // task; it does not scan other coincident targets or rewrite provenance.
        if self.is_enter_target_shrouded_for_action(dozer_id, structure_id) {
            return false;
        }
        true
    }

    /// C++ DozerAIUpdate::privateResumeConstruction residual.
    /// Returns true if a dozer was assigned.
    pub fn resume_construction(
        &mut self,
        dozer_ids: &[ObjectId],
        structure_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        // Only one dozer resumes (C++ groupResumeConstruction — first that accepts).
        for &dozer_id in dozer_ids {
            self.dozer_prepare_repair_or_resume_owned(dozer_id)?;
            if !self.can_resume_construction_of(dozer_id, structure_id) {
                continue;
            }
            self.worker_exit_supply_for_dozer_task(dozer_id);
            // C++ privateResumeConstruction → newTask BUILD (stores ACTION dock).
            let _ = self.dozer_new_task_build(dozer_id, structure_id)?;

            self.resume_construction_events = self.resume_construction_events.saturating_add(1);
            // Wave 828: under coupled shadow, ACTIVELY_CONSTRUCTING bit owned by GW expire.
            {
                self.update_actively_constructing_model_conditions();
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(in crate::game_logic) fn record_dozer_repair_complete(&mut self) {
        self.repair_complete_events = self.repair_complete_events.saturating_add(1);
    }

    /// C++ `DozerAIUpdate::getBoredRange` (DozerAIUpdate.cpp:2305-2312).
    /// Computer *dozers* scan 2×; `WorkerAIUpdate::getBoredRange` is unmodified.
    fn dozer_bored_scan_range(&self, dozer_id: ObjectId) -> f32 {
        let Some(dozer) = self.objects.get(&dozer_id) else {
            return crate::game_logic::host_repair::DOZER_BORED_RANGE;
        };
        if dozer.worker_ai_update {
            return crate::game_logic::host_repair::DOZER_BORED_RANGE;
        }
        let is_computer = self
            .player_owner_for_host_object(dozer)
            .is_some_and(|pid| self.ai_manager.ai_players.contains_key(&pid));
        crate::game_logic::host_repair::dozer_bored_range(is_computer)
    }

    /// WorkerAIUpdate.cpp:1005–1012 observes the active attack after the
    /// accepted AI order. AIUpdate.cpp:3120–3135 tests the current weapon mask.
    pub(crate) fn drop_worker_supply_after_mine_attack(
        &mut self,
        id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(worker) = self.objects.get_mut(&id) else {
            return;
        };
        if !worker.worker_ai_update || !worker.status.attacking || worker.carried_supply_boxes() <= 0 {
            return;
        }
        let Some(metadata) = worker.get_template().supply_truck_metadata else {
            return;
        };
        let anti_mine = worker
            .selected_weapon_slot()
            .and_then(|slot| worker.selected_native_weapon_rule(slot))
            .is_some_and(|rule| rule.get_anti_mask() & generals_sim::weapon::WeaponAntiMask::MINE != 0);
        if anti_mine {
            worker.set_carried_supply_boxes(0);
            self.update_receiving_drawable_supply_status(id, metadata.max_boxes, 0, effects);
        }
    }

    /// C++ WorkerStateMachine AS_SUPPLY_TRUCK — dozer brain is not updated.
    pub(crate) fn worker_is_acting_as_supply_truck(&self, id: ObjectId) -> bool {
        let Some(obj) = self.objects.get(&id) else {
            return false;
        };
        let active = matches!(
            obj.ai_state(),
            AIState::Gathering | AIState::ReturningResources
        ) || matches!(
            obj.supply_truck_state,
            crate::game_logic::SupplyTruckState::Wanting
                | crate::game_logic::SupplyTruckState::DockingWarehouse
                | crate::game_logic::SupplyTruckState::DockingCenter
                | crate::game_logic::SupplyTruckState::Regrouping
        ) || obj.supply_truck_force_pending;
        active
            && (obj.is_resource_collector()
                || obj
                    .template_name
                    .as_bytes()
                    .windows(b"worker".len())
                    .any(|part| part.eq_ignore_ascii_case(b"worker")))
    }

    /// C++ DozerAIUpdate findObjectToRepair residual (same player, structure, damaged).
    pub fn find_dozer_bored_repair_target(&self, dozer_id: ObjectId) -> Option<ObjectId> {
        let dozer = self.objects.get(&dozer_id)?;
        if !dozer.is_alive() || !dozer.can_repair() {
            return None;
        }
        let pos = dozer.get_position();
        let dozer_owner_player_id = self.player_owner_for_host_object(dozer)?;
        let range = self.dozer_bored_scan_range(dozer_id);
        // Pure residual service acquire (2D/XZ bored range).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                if !obj.is_alive()
                    || obj.status.effectively_dead
                    || self.player_owner_for_host_object(obj) != Some(dozer_owner_player_id)
                    || !obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Bridge)
                    || obj.is_kind_of(KindOf::BridgeTower)
                    || obj.status.under_construction
                    || obj.rebuild_hole.present
                    || obj.health.current >= obj.health.maximum
                {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id,
                        team: obj.team,
                        position: obj.get_position(),
                        is_alive: true,
                        is_neutral: false,
                        under_construction: false,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        let mut candidates = candidates;
        candidates
            .retain(|candidate| !self.is_enter_target_shrouded_for_action(dozer_id, candidate.id));
        generals_sim::target_acquisition::pick_nearest_target_xz(
            Some(dozer_id),
            (pos.x, pos.z),
            candidates,
            range,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    /// C++ DozerAIUpdate findMine residual (enemy/neutral mines in BoredRange).
    pub fn find_dozer_bored_mine_target(&self, dozer_id: ObjectId) -> Option<ObjectId> {
        use crate::game_logic::host_mines::{can_clear_mine_kind, is_mine_clearer};
        let dozer = self.objects.get(&dozer_id)?;
        if !dozer.is_alive() {
            return None;
        }
        if !is_mine_clearer(dozer.is_worker(), &dozer.template_name) {
            return None;
        }
        let pos = dozer.get_position();
        let team = dozer.team;
        let dozer_owner_player_id = self.player_owner_for_host_object(dozer);
        let range = self.dozer_bored_scan_range(dozer_id);
        // Pure residual acquire (enemy/neutral mines in BoredRange, XZ).
        let candidates: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let allied_or_same_owner = match (
                    dozer_owner_player_id,
                    self.player_owner_for_host_object(obj),
                ) {
                    (Some(dozer_owner), Some(mine_owner)) => {
                        self.player_relationship(dozer_owner, mine_owner)
                            == game_engine::common::game_common::Relationship::Allies
                    }
                    // Preserve team behavior for genuinely unowned legacy
                    // mines, which do not carry player relationship data.
                    _ => obj.team == team,
                };
                if allied_or_same_owner {
                    return None;
                }
                // C++ ALLOW_ENEMIES | ALLOW_NEUTRAL only (not allies / own mines).
                let Some(data) = obj.mine_data.as_ref() else {
                    return None;
                };
                if !can_clear_mine_kind(data.kind) {
                    return None;
                }
                Some(
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id,
                        team: obj.team,
                        position: obj.get_position(),
                        is_alive: true,
                        is_neutral: obj.team == Team::Neutral,
                        under_construction: false,
                        combat_kind: true,
                        effectively_stealthed: false,
                        is_air: false,
                        eject_invulnerable: false,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_nearest_target_xz(
            Some(dozer_id),
            (pos.x, pos.z),
            candidates,
            range,
            |_| true,
        )
        .map(|(id, _, _)| id)
    }

    /// C++ DozerPrimaryIdleState bored residual: repair, else mine-clear.
    pub(crate) fn process_dozer_bored_event(
        &mut self,
        id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        if self.worker_is_acting_as_supply_truck(id) {
            return Ok(());
        }
        let Some((alive, can_repair, busy)) = self.objects.get(&id).map(|obj| {
            (
                obj.is_alive() && !obj.status.effectively_dead,
                obj.can_repair(),
                obj.status.under_construction || obj.contained_by.is_some(),
            )
        }) else {
            return Ok(());
        };
        if !alive || !can_repair || busy {
            return Ok(());
        }
        // C++ idleConditions: isBuildMostImportant before bored scan.
        if self.objects.get(&id).is_some_and(|obj| {
            obj.dozer_tasks.requests[1].target.is_some()
                || obj.dozer_tasks.requests[0].target.is_some()
        }) {
            return Ok(());
        }
        // Idle stamp already advanced on GW; attempt service residual once.
        if let Some(target_id) = self.find_dozer_bored_repair_target(id) {
            let claimed_by_other = self.objects.get(&target_id).is_some_and(|target| {
                self.frame <= target.sole_healing_benefactor_expiration_frame
                    && target
                        .sole_healing_benefactor
                        .is_some_and(|healer| healer != id)
            });
            if claimed_by_other {
                return Ok(());
            }
            let _ = self.dozer_new_task_repair(id, target_id)?;
            self.dozer_bored_repair_events = self.dozer_bored_repair_events.saturating_add(1);
            return Ok(());
        }
        if let Some(mine_id) = self.find_dozer_bored_mine_target(id) {
            let mine_pos = self
                .objects
                .get(&mine_id)
                .map(|m| m.get_position())
                .unwrap_or(glam::Vec3::ZERO);
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_weapon_condition_at_frame(8, true, self.frame);
                obj.idle_since_frame = 0;
            }

            if self.apply_engagement_decision_aware(id, mine_id) {
                self.path_approach_with_state(id, mine_pos, AIState::Attacking);
                self.dozer_bored_mine_clear_events =
                    self.dozer_bored_mine_clear_events.saturating_add(1);
            }
        }
        Ok(())
    }

    pub(in super::super) fn update_dozer_bored_repair(&mut self) -> generals_sim::GameLogicResult<()> {
        let now = self.frame;
        let bored = crate::game_logic::host_repair::DOZER_BORED_TIME_FRAMES;
        let mut stack_ids = [ObjectId(0); 16];
        let mut stack_len = 0usize;
        let mut overflow_ids: Vec<ObjectId> = Vec::new();
        for (&id, obj) in self.objects.registered() {
            if obj.is_alive()
                && !obj.status.effectively_dead
                && obj.can_repair()
                && !obj.status.under_construction
                && obj.contained_by.is_none()
            {
                if stack_len < stack_ids.len() {
                    stack_ids[stack_len] = id;
                    stack_len += 1;
                } else {
                    overflow_ids.push(id);
                }
            }
        }
        for &id in stack_ids[..stack_len].iter().chain(overflow_ids.iter()) {
            if self.worker_is_acting_as_supply_truck(id) {
                continue;
            }
            {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                if !obj.is_alive()
                    || obj.status.effectively_dead
                    || !obj.can_repair()
                    || obj.status.under_construction
                    || obj.contained_by.is_some()
                {
                    continue;
                }
                // Track idle timestamp residual.
                if matches!(obj.ai_state(), AIState::Idle) {
                    if obj.idle_since_frame == 0 {
                        obj.idle_since_frame = now.max(1);
                    }
                } else {
                    obj.idle_since_frame = 0;
                    continue;
                }
            }
            // C++ DozerPrimaryStateMachine idleConditions before bored (DozerAIUpdate.cpp:1260).
            let idle_since = self
                .objects
                .get(&id)
                .map(|obj| obj.idle_since_frame)
                .unwrap_or(0);
            if now.saturating_sub(idle_since) < bored {
                continue;
            }
            if self.objects.get(&id).is_some_and(|obj| {
                obj.dozer_tasks.requests[1].target.is_some()
                    || obj.dozer_tasks.requests[0].target.is_some()
            }) {
                continue;
            }
            // Reset stamp so we don't scan every frame (C++ resets idle timestamp).
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.idle_since_frame = now.max(1);
            }

            if let Some(target_id) = self.find_dozer_bored_repair_target(id) {
                let claimed_by_other = self.objects.get(&target_id).is_some_and(|target| {
                    self.frame <= target.sole_healing_benefactor_expiration_frame
                        && target
                            .sole_healing_benefactor
                            .is_some_and(|healer| healer != id)
                });
                if claimed_by_other {
                    continue;
                }
                if !self.dozer_new_task_repair(id, target_id)? {
                    continue;
                }
                self.dozer_bored_repair_events = self.dozer_bored_repair_events.saturating_add(1);
                continue;
            }

            // C++ else branch: WEAPONSET_MINE_CLEARING_DETAIL + findMine + aiAttackObject.
            if let Some(mine_id) = self.find_dozer_bored_mine_target(id) {
                let mine_pos = self
                    .objects
                    .get(&mine_id)
                    .map(|m| m.get_position())
                    .unwrap_or(glam::Vec3::ZERO);
                if let Some(obj) = self.objects.get_mut(&id) {
                    obj.set_weapon_condition_at_frame(8, true, self.frame);
                    obj.idle_since_frame = 0;
                }

                // Combat engagement via decision authority; path_approach logs Attacking too.
                if self.apply_engagement_decision_aware(id, mine_id) {
                    // Approach residual — attack resolution happens in combat update.
                    self.path_approach_with_state(id, mine_pos, AIState::Attacking);
                    self.dozer_bored_mine_clear_events =
                        self.dozer_bored_mine_clear_events.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    /// C++ RebuildHoleBehavior::onDie / newWorkerRespawnProcess / dtor:
    /// always `TheGameLogic->destroyObject(worker)` so the UNSELECTABLE
    /// generated worker cannot leak when the hole or scaffold dies.
    fn destroy_rebuild_hole_worker(&mut self, hole_id: ObjectId) -> generals_sim::GameLogicResult<()> {
        self.destroy_rebuild_hole_worker_with_effects(hole_id, &mut Default::default())
    }

    fn destroy_rebuild_hole_worker_with_effects(
        &mut self,
        hole_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(wid) = self
            .objects
            .get(&hole_id)
            .and_then(|h| h.rebuild_hole.worker_id)
        else {
            return Ok(());
        };
        if self.objects.contains_key(&wid) {
            self.destroy_object_with_effects(wid, effects)?;
        }
        if let Some(h) = self.objects.get_mut(&hole_id) {
            h.rebuild_hole.worker_id = None;
        }
        Ok(())
    }

    /// Owning-world adapter for the sim-owned Object::onDie reconstruction
    /// phase. `None` admission is the legacy direct-boundary invocation used by
    /// focused callers; production carries the birth/epoch captured before Die callbacks.
    fn reconstruction_death_receipt_present(&self, destroyed_id: ObjectId) -> bool {
        let Some(producer) = self.objects.get(&destroyed_id).and_then(|o| o.producer_id) else {
            return false;
        };
        self.objects
            .get(&producer)
            .is_some_and(|hole| hole.rebuild_hole.spawner_id == Some(destroyed_id))
    }

    /// Execute the reconstruction phase through its sim decision owner.
    pub(crate) fn execute_owned_object_death_reconstruction_restart(
        &mut self,
        destroyed_id: ObjectId,
        birth: u64,
        epoch: u64,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.reconstruction_death_receipt_present(destroyed_id) {
            return Ok(());
        }
        let mut host = OwnedObjectDeathReconstructionHost {
            world: self,
            effects,
            admission: Some((birth, epoch)),
        };
        let outcome = generals_sim::object_death::execute_object_death_reconstruction_restart(
            &mut host,
            destroyed_id.0,
        )?;
        if matches!(
            outcome,
            ObjectDeathReconstructionOutcome::HoleNotified { .. }
        ) {
            self.rebuild_hole_recon_deaths = self.rebuild_hole_recon_deaths.saturating_add(1);
        }
        Ok(())
    }

    /// C++ Object::onDie RECONSTRUCTING residual — transfer attackers back to hole
    /// and restart RebuildHole worker spawn process.
    pub fn handle_reconstructing_death(
        &mut self,
        destroyed_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.handle_reconstructing_death_with_effects(destroyed_id, &mut Default::default())
    }

    pub(crate) fn handle_reconstructing_death_with_effects(
        &mut self,
        destroyed_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self.reconstruction_death_receipt_present(destroyed_id) {
            return Ok(false);
        }
        let mut host = OwnedObjectDeathReconstructionHost {
            world: self,
            effects,
            admission: None,
        };
        let outcome = generals_sim::object_death::execute_object_death_reconstruction_restart(
            &mut host,
            destroyed_id.0,
        )?;
        let handled = matches!(
            outcome,
            ObjectDeathReconstructionOutcome::HoleNotified { .. }
        );
        if handled {
            self.rebuild_hole_recon_deaths = self.rebuild_hole_recon_deaths.saturating_add(1);
        }
        Ok(handled)
    }

    /// C++ RebuildHoleBehavior::transferBombs residual.
    ///
    /// Sticky bombs / mines attached to `from_id` retarget to `to_id`.
    pub fn transfer_bombs(&mut self, from_id: ObjectId, to_id: ObjectId) -> usize {
        if from_id == to_id {
            return 0;
        }
        if !self.objects.contains_key(&to_id) {
            return 0;
        }
        let mut n = 0usize;
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            if id == from_id || id == to_id {
                continue;
            }
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            // StickyBombUpdate target residual stored as mine_data.attached_to.
            if let Some(md) = obj.mine_data.as_mut() {
                if md.attached_to == Some(from_id) {
                    md.attached_to = Some(to_id);
                    n = n.saturating_add(1);
                }
            }
            // Also retarget if attacking the old host as sticky residual.
            // Fail-closed: only mine-kind objects (mine_data present).
        }
        if n > 0 {
            self.rebuild_hole_bomb_transfers =
                self.rebuild_hole_bomb_transfers.saturating_add(n as u32);
        }
        n
    }

    /// C++ RebuildHoleExposeDie HoleName — authored module only.
    /// A template-name substring never fabricates USA/China/fake/Scud holes.
    pub(in super::super) fn rebuild_hole_name_for_template(
        &self,
        template_name: &str,
    ) -> Option<String> {
        self.templates
            .get(template_name)
            .and_then(|template| template.rebuild_hole_expose.as_ref())
            .map(|expose| expose.hole_name.clone())
            .filter(|name| !name.is_empty())
    }

    /// C++ RebuildHoleExposeDie::onDie residual — spawn hole for authored
    /// RebuildHoleExposeDie templates. Gate is Neutral / isPlayerActive /
    /// UNDER_CONSTRUCTION, not faction (captured GLA still exposes a hole).
    pub fn maybe_spawn_rebuild_hole(&mut self, destroyed_id: ObjectId) -> Option<ObjectId> {
        self.maybe_spawn_rebuild_hole_with_effects(destroyed_id, &mut Default::default())
    }

    pub(crate) fn maybe_spawn_rebuild_hole_with_effects(
        &mut self,
        destroyed_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let (
            team,
            owner_player_id,
            pos,
            orient,
            template_name,
            under_construction,
            is_structure,
            is_hole,
            script_name,
            dying_geometry,
            dying_selection_radius,
            expose,
        ) = {
            let o = self.objects.get(&destroyed_id)?;
            (
                o.team,
                self.player_owner_for_host_object(o),
                o.get_position(),
                o.get_orientation(),
                o.template_name.clone(),
                o.status.under_construction,
                o.is_kind_of(KindOf::Structure),
                o.rebuild_hole.present,
                o.name.clone(),
                o.thing().geometry.clone(),
                o.selection_radius,
                o.thing().template.rebuild_hole_expose.clone(),
            )
        };
        // C++ RebuildHoleBehavior::onDie: hole death destroys the generated worker.
        if is_hole {
            let _ = self.destroy_rebuild_hole_worker_with_effects(destroyed_id, effects);
            return None;
        }
        // Death-start peel + destroy-list fallback: do not spawn a second crater.
        if self
            .objects
            .registered_values()
            .any(|o| o.rebuild_hole.present && o.rebuild_hole.spawner_id == Some(destroyed_id))
        {
            return None;
        }
        if !is_structure || under_construction {
            return None;
        }
        // C++ RebuildHoleExposeDie.cpp:108-110: controlling player != Neutral
        // && isPlayerActive() && !UNDER_CONSTRUCTION. No KINDOF_GLA / team==GLA test.
        if matches!(team, Team::Neutral) || owner_player_id.is_none() {
            return None;
        }
        let expose = expose.filter(|m| !m.hole_name.is_empty())?;
        let hole_name = expose.hole_name.clone();
        if !self.templates.contains_key(&hole_name) {
            let mut ht = ThingTemplate::new(&hole_name);
            ht.add_kind_of(KindOf::Structure)
                .set_health(REBUILD_HOLE_MAX_HEALTH_RESIDUAL);
            self.templates.insert(hole_name.clone(), ht);
        }
        // C++ setMaxHealth(modData->m_holeMaxHealth) when authored; else hole
        // template ActiveBody / residual 500.
        let hole_max_health = if expose.hole_max_health > 0.0 {
            expose.hole_max_health
        } else {
            self.templates
                .get(&hole_name)
                .map(|t| t.max_health)
                .filter(|&h| h > 0.0)
                .unwrap_or(REBUILD_HOLE_MAX_HEALTH_RESIDUAL)
        };
        // C++ RebuildHoleExposeDie::onDie calls ActiveBody::setMaxHealth with
        // SAME_CURRENTHEALTH. A newly created hole keeps its template HP unless
        // the authored cap clips it (GLAHoleCommandCenter: 10,000,000 -> 500).
        let hole_initial_health = self
            .templates
            .get(&hole_name)
            .map(|t| t.max_health)
            .unwrap_or(hole_max_health)
            .min(hole_max_health);
        let hole_id = self.host_spawn_rebuild_object_with_effects(
            &hole_name,
            team,
            owner_player_id,
            pos,
            effects,
        )?;
        if let Some(h) = self.objects.get_mut(&hole_id) {
            // A rebuild hole is a continuation of the destroyed building, not
            // a new team-level object.  Preserve exact ownership for the
            // later worker and reconstruction spawn chain.
            h.set_team_and_owner_with_partition_owner(
                team,
                owner_player_id,
                &mut self.ownership_events,
                &mut self.partition_manager,
            );
            h.set_orientation_with_partition_owner(orient, &mut self.partition_manager);
        }
        self.set_object_under_construction_with_effects(hole_id, false, effects);
        // C++ startRebuildProcess restarts the worker clock from the current
        // frame; frame is immutable across the mutation block below.
        let worker_due = generals_sim::rebuild_hole::RebuildHoleState::worker_due_frame(
            self.frame,
            REBUILD_HOLE_WORKER_RESPAWN_FRAMES,
        );
        if let Some(h) = self.objects.get_mut(&hole_id) {
            // Defer percent only when shadow sole-ticks construction; host-only
            // must set percent immediately or rebuild holes stay incomplete forever.

            h.construction_percent = 1.0;

            // This is initial state, before the hole can take damage. Match
            // setMaxHealth's max and clipped current HP on both host and shadow.
            h.set_body_max_health(hole_max_health);
            // C++ RebuildHoleExposeDie.cpp:151 rhbi->startRebuildProcess(template, id).
            h.rebuild_hole.begin_rebuild(template_name, destroyed_id, worker_due);
            // C++ RebuildHoleExposeDie.cpp:126 hole->setGeometryInfo(us->getGeometryInfo()).
            // Preserve the dying pad's collision / selection / pathfind footprint.
            h.set_geometry_info_with_partition_owner(dying_geometry, &mut self.partition_manager);
            h.selection_radius = dying_selection_radius;
        }
        self.rebuild_hole_spawns = self.rebuild_hole_spawns.saturating_add(1);
        // C++ RebuildHoleExposeDie.cpp:131 TheScriptEngine->transferObjectName.
        if !script_name.is_empty() {
            let _ = self.transfer_script_object_name(destroyed_id, hole_id);
        }

        // C++ RebuildHoleExposeDie TransferAttackers residual (default true).
        if expose.transfer_attackers {
            let n = self.transfer_attack(destroyed_id, hole_id);
            if n > 0 {
                self.rebuild_hole_attack_transfers =
                    self.rebuild_hole_attack_transfers.saturating_add(n as u32);
            }
        }
        Some(hole_id)
    }

    /// C++ RebuildHoleBehavior::update residual:
    /// - hole health regen while waiting
    /// - spawn unselectable worker after WorkerRespawnDelay
    /// - worker starts reconstruction; hole masked while reconstructing
    /// - when reconstruction completes, hole is destroyed
    pub fn update_rebuild_holes(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_rebuild_holes_with_effects(&mut Default::default())
    }

    pub(crate) fn update_rebuild_holes_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let now = self.frame;
        let dt = 1.0 / 30.0;
        let heal_frac = REBUILD_HOLE_HEALTH_REGEN_PERCENT_PER_SEC * dt;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| o.is_alive() && o.rebuild_hole.present)
            .map(|(id, _)| *id)
            .collect();
        let mut holes_to_remove: Vec<ObjectId> = Vec::new();
        for hole_id in ids {
            // Hole health regen residual (always while hole alive).
            let heal_amount = self.objects.get(&hole_id).and_then(|h| {
                (h.health.current + 1e-3 < h.health.maximum).then_some(h.health.maximum * heal_frac)
            });
            if let Some(add) = heal_amount {
                self.rebuild_hole_heals = self.rebuild_hole_heals.saturating_add(1);
                if self
                    .apply_owned_healing_with_effects(hole_id, add, Some(hole_id), effects)?
                    .is_none()
                {
                    // Do not continue this iteration with a replacement hole
                    // installed under the same ObjectId by a reentrant callback.
                    continue;
                }
            }

            // C++ newWorkerRespawnProcess: worker gone → restart delay residual.
            {
                let (worker_id, recon_id) = {
                    let Some(h) = self.objects.get(&hole_id) else {
                        continue;
                    };
                    (h.rebuild_hole.worker_id, h.rebuild_hole.reconstructing_id)
                };
                let worker_gone = match worker_id {
                    Some(wid) => self
                        .objects
                        .get(&wid)
                        .map(|w| !w.is_alive())
                        .unwrap_or(true),
                    None => false,
                };
                if worker_gone {
                    let recon_alive = match recon_id {
                        Some(rid) => self
                            .objects
                            .get(&rid)
                            .map(|b| b.is_alive())
                            .unwrap_or(false),
                        None => false,
                    };
                    if let Some(h) = self.objects.get_mut(&hole_id) {
                        h.rebuild_hole
                            .restart_worker_respawn(now, REBUILD_HOLE_WORKER_RESPAWN_FRAMES);
                        if !recon_alive {
                            h.rebuild_hole.reconstructing_id = None;
                        }
                        // C++ newWorkerRespawnProcess always maskObject(FALSE).
                        h.set_status_masked(false);
                        self.rebuild_hole_worker_restarts =
                            self.rebuild_hole_worker_restarts.saturating_add(1);
                    }
                }
            }

            // If reconstructing building finished, destroy hole.// If reconstructing building finished, destroy hole.
            let recon_done = {
                let Some(h) = self.objects.get(&hole_id) else {
                    continue;
                };
                if let Some(rid) = h.rebuild_hole.reconstructing_id {
                    match self.objects.get(&rid) {
                        None => {
                            // Building gone — clear and respawn worker residual next cycle.
                            true // treat as need reset
                        }
                        Some(b) if b.is_alive() && !b.status.under_construction => true,
                        _ => false,
                    }
                } else {
                    false
                }
            };
            if recon_done {
                let finished = self
                    .objects
                    .get(&hole_id)
                    .and_then(|h| h.rebuild_hole.reconstructing_id)
                    .and_then(|rid| self.objects.get(&rid))
                    .map(|b| b.is_alive() && !b.status.under_construction)
                    .unwrap_or(false);
                if finished {
                    // C++ RebuildHoleBehavior.cpp:302 transferObjectName(hole, reconstructing).
                    if let Some(rid) = self
                        .objects
                        .get(&hole_id)
                        .and_then(|h| h.rebuild_hole.reconstructing_id)
                    {
                        let _ = self.transfer_script_object_name(hole_id, rid);
                        if let Some(b) = self.objects.get_mut(&rid) {
                            b.set_status_reconstructing(false);
                            b.set_status_masked(false);
                        }
                    }
                    // Destroy residual unselectable worker if still around.
                    if let Some(wid) = self
                        .objects
                        .get(&hole_id)
                        .and_then(|h| h.rebuild_hole.worker_id)
                    {
                        self.destroy_object_with_effects(wid, effects)?;
                    }
                    holes_to_remove.push(hole_id);
                    self.rebuild_hole_completes = self.rebuild_hole_completes.saturating_add(1);
                    continue;
                } else {
                    // Reconstructing object died — C++ newWorkerRespawnProcess(worker).
                    self.destroy_rebuild_hole_worker_with_effects(hole_id, effects)?;
                    if let Some(h) = self.objects.get_mut(&hole_id) {
                        h.rebuild_hole.reconstructing_id = None;
                        h.rebuild_hole
                            .restart_worker_respawn(now, REBUILD_HOLE_WORKER_RESPAWN_FRAMES);
                        h.set_status_masked(false);
                    }
                    continue;
                }
            }

            let Some(h) = self.objects.get(&hole_id) else {
                continue;
            };
            // Already reconstructing with a live worker — keep masked.
            // Worker-gone keeps reconstructing_id so a later spawn can
            // aiResumeConstruction instead of creating a second scaffold.
            if h.rebuild_hole.reconstructing_id.is_some() && h.rebuild_hole.worker_id.is_some() {
                continue;
            }
            if !h.rebuild_hole.worker_due(now) {
                continue;
            }
            let team = h.team;
            let owner_player_id = self.player_owner_for_host_object(h);
            let pos = h.get_position();
            let orient = h.get_orientation();
            let rebuild_name = match h.rebuild_hole.template_name.clone() {
                Some(n) => n,
                None => continue,
            };

            // Original findTemplate resolves admitted content; do not fabricate
            // a classless Worker runtime when the authored template is absent.
            let worker_id = self.host_spawn_rebuild_object_with_effects_checked(
                REBUILD_HOLE_WORKER_TEMPLATE,
                team,
                owner_player_id,
                pos,
                effects,
            )?;
            let Some(worker_id) = worker_id else {
                continue;
            };
            if let Some(hole) = self.objects.get_mut(&hole_id) {
                hole.rebuild_hole.worker_id = Some(worker_id);
            }
            self.rebuild_hole_workers = self.rebuild_hole_workers.saturating_add(1);

            // C++ ai->aiResumeConstruction when the scaffold is still standing.
            let existing_recon = self
                .objects
                .get(&hole_id)
                .and_then(|h| h.rebuild_hole.reconstructing_id)
                .filter(|&rid| {
                    self.objects
                        .get(&rid)
                        .map(|b| b.is_alive() && b.status.under_construction)
                        .unwrap_or(false)
                });
            if let Some(rid) = existing_recon {
                self.dozer_prepare_repair_or_resume_owned(worker_id)?;
                self.worker_exit_supply_for_dozer_task(worker_id);
                let _ = self.dozer_new_task_build(worker_id, rid)?;
                let n = self.transfer_attack(hole_id, rid);
                if n > 0 {
                    self.rebuild_hole_attack_transfers =
                        self.rebuild_hole_attack_transfers.saturating_add(n as u32);
                }
                if let Some(o) = self.objects.get_mut(&rid) {
                    o.producer_id = Some(hole_id);
                }
                if let Some(worker) = self.objects.get_mut(&worker_id) {
                    worker.set_status_unselectable(true);
                }

                if let Some(h) = self.objects.get_mut(&hole_id) {
                    h.rebuild_hole.worker_id = Some(worker_id);
                    h.set_status_masked(true);
                    h.set_status_unselectable(true);
                }
                self.admit_object_drawable_deselection(hole_id);
                let _ = self.transfer_bombs(hole_id, rid);
                continue;
            }

            // The real construct factory supplies both status bits before onCreate,
            // skips rebuild payment, and admits the supplied worker task once.
            let Some(new_id) = self.create_rebuild_scaffold_with_effects(
                &rebuild_name,
                team,
                owner_player_id,
                worker_id,
                pos,
                orient,
                effects,
            )?
            else {
                self.destroy_object_with_effects(worker_id, effects)?;
                continue;
            };
            // RebuildHole keeps the hole as producer until the first actual piece.
            let n = self.transfer_attack(hole_id, new_id);
            if n > 0 {
                self.rebuild_hole_attack_transfers =
                    self.rebuild_hole_attack_transfers.saturating_add(n as u32);
            }
            if let Some(site) = self.objects.get_mut(&new_id) {
                site.producer_id = Some(hole_id);
            }
            if let Some(worker) = self.objects.get_mut(&worker_id) {
                worker.set_status_unselectable(true);
            }
            if let Some(h) = self.objects.get_mut(&hole_id) {
                h.rebuild_hole.worker_id = Some(worker_id);
                h.rebuild_hole.reconstructing_id = Some(new_id);
                // C++ maskObject(TRUE) while reconstructing.
                h.set_status_masked(true);
                h.set_status_unselectable(true);
            }
            self.admit_object_drawable_deselection(hole_id);
            // C++ transferBombs(reconstructing) residual.
            let _ = self.transfer_bombs(hole_id, new_id);
            self.rebuild_hole_reconstructs = self.rebuild_hole_reconstructs.saturating_add(1);
        }
        for hid in holes_to_remove {
            // C++ RebuildHoleBehavior.cpp:309 TheGameLogic->destroyObject(hole).
            // Hashmap-remove left radar / pathfind / GameWorld crater ghosts.
            self.destroy_object_with_effects(hid, effects)?;
        }

        Ok(())
    }

    pub fn is_object_being_sold(&self, id: ObjectId) -> bool {
        self.sell_list.contains(id)
            || self
                .objects
                .get(&id)
                .map(|o| o.status.sold)
                .unwrap_or(false)
    }

    /// C++ `BuildAssistant::xferTheSellList` capture (id + sell frame).
    pub fn sell_list_for_snapshot(&self) -> Vec<(ObjectId, u32)> {
        self.sell_list
            .pending()
            .iter()
            .map(|entry| (entry.object_id, entry.sell_frame))
            .collect()
    }

    /// Restore BuildAssistant sell list so mid-sell buildings keep tearing down.
    pub fn restore_sell_list_from_snapshot(&mut self, entries: &[(ObjectId, u32)]) {
        self.sell_list.restore(entries);
    }

}

#[cfg(test)]
mod scaffold_dock_tests {
    use super::*;
    use crate::game_logic::host_repair::DozerFindPositionQuery;
    use crate::game_logic::{HostGeometryInfo, HostGeometryType};

    #[test]
    fn vehicle_dock_and_retreat_clear_adjacent_rotated_walls() {
        let vehicle = HostGeometryInfo {
            geom_type: HostGeometryType::Box,
            major_radius: 8., minor_radius: 6., height: 8., authored: true,
            ..Default::default()
        };
        let wall = HostGeometryInfo { major_radius: 40., minor_radius: 12., ..vehicle };
        let center = Vec3::new(480., 7., 325.);
        for yaw in [-0.63_f32, 0., 1.13] {
            let local = |x, z| center + glam::Quat::from_rotation_y(yaw) * Vec3::new(x, 0., z);
            let clear = |point| !vehicle_overlaps_wall(point, &vehicle, center, yaw, &wall);
            assert!(!clear(local(0., 23.9)));
            assert!(clear(local(0., 24.1)));
            assert!(!clear(local(48., 20.)));
            assert!(clear(local(49., 21.)));
            assert!(clear(local(0., 10.) + Vec3::Y * 30.));
            let dock = local(0., 45.);
            let end = clear_retreat(dock, local(0., -5.), clear);
            assert!(end.distance(local(0., 25.)) < 0.001);
            assert_eq!(clear_retreat(dock, local(0., 95.), clear), local(0., 95.));
        }
    }

    #[test]
    fn rotated_scaffold_clears_the_entire_vehicle_on_the_nearest_side() {
        let center = Vec3::new(150.0, 7.0, 270.0);
        let shape = HostGeometryInfo {
            geom_type: HostGeometryType::Box,
            major_radius: 45.0,
            minor_radius: 15.0,
            height: 30.0,
            authored: true,
            is_small: false,
        };
        for yaw in [0.63_f32, -0.63, std::f32::consts::FRAC_PI_2] {
            let rotation = glam::Mat4::from_rotation_y(yaw);
            for (source, expected) in [
                (Vec3::new(105.0, 0.0, 0.0), Vec3::new(72.0, 0.0, 0.0)),
                (Vec3::new(20.0, 0.0, -80.0), Vec3::new(20.0, 0.0, -42.0)),
                (Vec3::new(0.0, 0.0, 8.0), Vec3::new(0.0, 0.0, 42.0)),
            ] {
                let dock = scaffold_vehicle_dock(
                    center + rotation.transform_vector3(source),
                    center,
                    yaw,
                    shape,
                    12.0,
                    &DozerFindPositionQuery::default(),
                )
                .unwrap();
                assert!(dock.distance(center + rotation.transform_vector3(expected)) < 0.001);
            }
        }
    }

    #[test]
    fn blocked_vehicle_dock_search_stays_within_reach_and_obeys_path_checks() {
        let shape = HostGeometryInfo {
            geom_type: HostGeometryType::Cylinder,
            major_radius: 30.0,
            authored: true,
            ..Default::default()
        };
        let source = Vec3::X * 100.0;
        let reachable = |from, to: Vec3| from == source && to.z > 5.0;
        let query = DozerFindPositionQuery {
            source,
            path_exists: Some(&reachable),
            ..Default::default()
        };
        let dock = scaffold_vehicle_dock(source, Vec3::ZERO, 0.0, shape, 12.0, &query).unwrap();
        assert!(reachable(source, dock));
        assert!((56.999..=67.001).contains(&dock.length()));
        let tight = DozerFindPositionQuery {
            path_exists: Some(&|_, to: Vec3| to.length() < 50.),
            ..query
        };
        let dock = scaffold_vehicle_dock(source, Vec3::ZERO, 0.0, shape, 12.0, &tight).unwrap();
        assert!((46.999..50.).contains(&dock.length()));
        let blocked = DozerFindPositionQuery {
            path_exists: Some(&|_, _| false),
            ..query
        };
        assert!(scaffold_vehicle_dock(source, Vec3::ZERO, 0.0, shape, 12.0, &blocked).is_none());
    }
}
