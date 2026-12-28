//! Dozer/worker dock geometry, clearance, construction resume, supply exit, and bored repair/mine clear.
use generals_game_domain::math::PortableMath as _;
use super::*;

/// A builder may turn at the dock. Reserve the entire turning circle even
/// when the blade happens to point away from the nearest wall on arrival.
pub(in crate::game_logic) fn vehicle_overlaps_wall(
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
    let (s, c) = yaw.p_sin_cos();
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
    let (s, c) = yaw.p_sin_cos();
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

impl GameLogic {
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
        #[cfg(test)] {
        self.observations.dozer_cancel_task_events = self
            .observations.dozer_cancel_task_events
            .saturating_add(ids.len() as u32);
        }
        Ok(())
    }

    /// C++ ActionManager.cpp:463-485 — builder still owns the BUILD task.
    fn builder_is_actively_building(&self, builder_id: ObjectId, structure_id: ObjectId) -> bool {
        self.objects.get(&builder_id).is_some_and(|o| {
            o.is_alive()
                && o.dozer_tasks.current == generals_sim::dozer::DozerTask::Build
                && o.dozer_tasks.requests[0].target == Some(structure_id)
        })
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

    /// C++ ActionManager::canResumeConstructionOf.
    pub fn can_resume_construction_of(&self, dozer_id: ObjectId, structure_id: ObjectId) -> bool {
        let Some(dozer) = self.objects.get(&dozer_id) else {
            return false;
        };
        let Some(structure) = self.objects.get(&structure_id) else {
            return false;
        };
        if !dozer.can_construct() || dozer.contained_by.is_some() || dozer.status.under_construction {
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
        // BUILD credits work only to the site's controller. An allied builder
        // would claim the site, walk to it and retry a build it can never finish.
        if dozer_owner_player_id != structure_owner_player_id {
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

    /// C++ DozerAIUpdate::privateResumeConstruction.
    /// Returns true if a dozer was assigned.
    pub fn resume_construction(
        &mut self,
        dozer_ids: &[ObjectId],
        structure_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        // Only one dozer resumes (C++ groupResumeConstruction — first that accepts).
        for &dozer_id in dozer_ids {
            if !self.can_resume_construction_of(dozer_id, structure_id) {
                continue;
            }
            // Preparation can cancel movement and attack orders. Only the
            // accepted builder should leave its current task in a mixed group.
            self.dozer_prepare_repair_or_resume_owned(dozer_id)?;
            self.worker_exit_supply_for_dozer_task(dozer_id);
            // C++ privateResumeConstruction → newTask BUILD (stores ACTION dock).
            if !self.dozer_new_task_build(dozer_id, structure_id)? {
                continue;
            }

            #[cfg(test)] { self.observations.resume_construction_events = self.observations.resume_construction_events.saturating_add(1); }
            {
                self.update_actively_constructing_model_conditions();
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(in crate::game_logic) fn record_dozer_repair_complete(&mut self) {
        #[cfg(test)] { self.observations.repair_complete_events = self.observations.repair_complete_events.saturating_add(1); }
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

    /// C++ DozerAIUpdate findObjectToRepair (same player, structure, damaged).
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

    /// C++ DozerAIUpdate findMine (enemy/neutral mines in BoredRange).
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

    pub(in super::super::super) fn update_dozer_bored_repair(&mut self) -> generals_sim::GameLogicResult<()> {
        let now = self.frame;
        let bored = crate::game_logic::host_repair::DOZER_BORED_TIME_FRAMES;
        let mut stack_ids = [ObjectId(0); 16];
        let mut stack_len = 0usize;
        let mut overflow_ids: Vec<ObjectId> = Vec::new();
        for (&id, obj) in self.objects.awake() {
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
                // Track idle timestamp.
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
                #[cfg(test)] { self.observations.dozer_bored_repair_events = self.observations.dozer_bored_repair_events.saturating_add(1); }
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
                    #[cfg(test)] {
                    self.observations.dozer_bored_mine_clear_events =
                        self.observations.dozer_bored_mine_clear_events.saturating_add(1);
                    }
                }
            }
        }
        Ok(())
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
