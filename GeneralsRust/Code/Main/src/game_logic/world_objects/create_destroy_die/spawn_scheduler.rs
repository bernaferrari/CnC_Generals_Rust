//! Object-owned SpawnBehavior update and ExitInterface dispatch.
use super::*;

#[derive(Clone, Copy)]
enum SpawnExit {
    SpawnPoint,
    FlightDeck,
    Production(crate::game_logic::ProductionExitMetadata),
    OpenContain,
    Garrison,
    Railed,
}

impl GameLogic {
    pub(crate) fn spawn_identity_matches(&self, id: ObjectId, generation: u64, epoch: u64) -> bool {
        generation != 0 && self.view.visual_world_epoch == epoch
            && self.host_object(id).is_some_and(|object| object.display.visual_object_generation == generation)
    }

    pub(super) fn destroy_spawn_birth_with_effects(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.spawn_identity_matches(id, birth.0, birth.1) {
            self.destroy_object_with_effects(id, effects)?;
        }
        Ok(())
    }

    fn reserve_spawn_behavior_exit(
        &mut self,
        owner_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<(SpawnExit, bool)> {
        let owner = self.host_object(owner_id)?;
        use crate::game_logic::thing::RallyPointExitOwner;
        match owner.get_template().rally_point_exit_owner() {
            RallyPointExitOwner::OtherBehavior => {
                let module = owner.get_template().draw.receiving_client_template.as_ref()?.behavior_modules().iter().find(|module|
                    module.name.as_str().eq_ignore_ascii_case(SPAWN_POINT_PRODUCTION_EXIT_MODULE)
                        || module.name.as_str().eq_ignore_ascii_case("FlightDeckBehavior"))?;
                if module.name.as_str().eq_ignore_ascii_case("FlightDeckBehavior") {
                    // FlightDeckBehavior::reserveDoorForExit always reserves DOOR_1.
                    return Some((SpawnExit::FlightDeck, true));
                }
                let available = self.ensure_spawn_point_poses(owner_id, effects.pristine_bones).is_some()
                    && self.reserve_spawn_point_exit(owner_id);
                Some((SpawnExit::SpawnPoint, available))
            }
            RallyPointExitOwner::Production => {
                let exit = owner.get_template().construction.production_exit_metadata?;
                let available = !exit.is_queue() || self.host_object_mut(owner_id)?.queue_exit_available(&exit);
                Some((SpawnExit::Production(exit), available))
            }
            RallyPointExitOwner::OpenContain => {
                let kind = owner.get_template().transport.contain_module.kind;
                if kind == crate::game_logic::ContainModuleKind::Garrison {
                    return Some((SpawnExit::Garrison, self.reserve_garrison_spawn_exit(owner_id, effects)));
                }
                if kind == crate::game_logic::ContainModuleKind::RailedTransport {
                    return Some((SpawnExit::Railed, self.railed_dock_reserve_exit(owner_id)));
                }
                Some((SpawnExit::OpenContain, self.canonical_open_contain_exit_available(owner_id, effects)))
            }
            RallyPointExitOwner::Parking | RallyPointExitOwner::None => None,
        }
    }

    fn exit_spawn_via_door(
        &mut self,
        exit_owner: ObjectId,
        child_id: ObjectId,
        exit: SpawnExit,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(owner) = self.host_object(exit_owner) else { return Ok(false) };
        let owner_birth = owner.display.visual_object_generation;
        let epoch = self.view.visual_world_epoch;
        let owner_layer = owner.motion.pathfind_layer;
        let Some(child) = self.host_object(child_id) else { return Ok(false) };
        let child_birth = child.display.visual_object_generation;
        match exit {
            SpawnExit::SpawnPoint => {
                // reserveDoorForExit only reports availability. The callback
                // scans again after newObject/onUnitCreated can reenter.
                if self.ensure_spawn_point_poses(exit_owner, effects.pristine_bones).is_none() { return Ok(false); }
                let Some(owner) = self.host_object(exit_owner) else { return Ok(false) };
                let Some((slot, &(position, orientation))) =
                    owner.life.spawn_behavior.spawn_point_exit.first_free()
                else { return Ok(false) };
                let layer = owner_layer;
                let Some(child) = self.host_object(child_id) else { return Ok(false) };
                let generation = child.display.visual_object_generation;
                if generation == 0 { return Ok(false); }
                if let Some(owner) = self.host_object_mut(exit_owner) {
                    owner.life.spawn_behavior.occupy_spawn_point(slot, child_id, generation);
                }
                let pos = self.snap_spawn_point_to_terrain(position, layer);
                if !self.set_owned_object_position_with_effects(child_id, pos, self.timing.frame, effects)
                    || !self.spawn_identity_matches(exit_owner, owner_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
                if let Some((child, partition)) = self.host_object_and_partition_mut(child_id) {
                    child.set_orientation_with_partition_owner(orientation, partition);
                }
                self.set_owned_pathfinder_layer(child_id, layer);
                self.set_owned_passenger_held(child_id, true, effects);
                if !self.spawn_identity_matches(exit_owner, owner_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
            }
            SpawnExit::FlightDeck => {
                if !self.flight_deck_spawn_exit(exit_owner, child_id, effects) { return Ok(false); }
            }
            SpawnExit::Production(exit) if exit.is_supply_center() => {
                self.finish_canonical_supply_spawn_exit(exit_owner, child_id, effects)?;
            }
            SpawnExit::Production(exit) => {
                let (origin, forward, orientation, layer, rally, velocity) = {
                    let Some(owner) = self.host_object(exit_owner) else {
                        return Ok(false);
                    };
                    (owner.get_position(), owner.thing().get_direction_vector(), owner.get_orientation(), owner.motion.pathfind_layer,
                        owner.work.building_data.as_ref().and_then(|data| data.rally_point), owner.movement.velocity)
                };
                let transform = |point: [f32; 3]| crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                    origin, forward, (point[0], point[1], point[2]),
                );
                let mut position = transform(exit.unit_create_point);
                let ground = self.terrain_height_at(position);
                let in_air = exit.is_queue() && ground.is_some_and(|height| position.y != height);
                if exit.is_default() {
                    position.y = ground.map(|height| self.pathfinding_system.grid.layer_height_clipped(position, layer, height)).unwrap_or(0.0);
                } else if in_air && !exit.allow_airborne_creation {
                    position.y = ground.unwrap_or(0.0);
                }
                if !self.set_owned_object_position_with_effects(child_id, position, self.timing.frame, effects)
                    || !self.spawn_identity_matches(exit_owner, owner_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
                if let Some((child, partition)) = self.host_object_and_partition_mut(child_id) {
                    child.set_orientation_with_partition_owner(orientation, partition);
                }
                if exit.is_default() { self.set_owned_pathfinder_layer(child_id, layer); }
                let frame = self.timing.frame;
                let has_physics = |object: &Object| object.get_template().draw.receiving_client_template.as_ref()
                    .is_some_and(|template| template.behavior_modules().iter()
                        .any(|module| module.name.as_str().eq_ignore_ascii_case("PhysicsBehavior")));
                let both_have_physics = self.host_object(exit_owner).is_some_and(&has_physics)
                    && self.host_object(child_id).is_some_and(has_physics);
                if in_air
                    && both_have_physics
                    && let Some(child) = self.host_object_mut(child_id)
                {
                    let mass = child.physics_get_mass();
                    child.apply_motive_force(velocity * mass, frame);
                    child.motion.shock.pitch_rate =
                        child.motion.physics.center_of_mass_offset * 0.04;
                }
                if exit.is_queue() { self.update_owned_pathfinder_position(child_id); }
                let Some(child) = self.host_object(child_id) else { return Ok(false) };
                if child.has_ai_update_interface() {
                    let radius = child.display.selection_radius;
                    let ground_move = crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(child);
                    let mut natural = transform(exit.natural_rally_point_with_path_offset(crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL));
                    if exit.is_queue() { natural = self.snap_factory_exit_position(natural, radius); }
                    let mut path = vec![natural];
                    if let Some(rally) = rally {
                        if ground_move
                            && let Some(adjusted) =
                                self.adjust_factory_exit_destination(child_id, rally)
                        {
                            path.push(adjusted);
                        }
                    } else if exit.is_queue() {
                        path.push(natural);
                    }
                    self.follow_exit_production_path(child_id, &path, Some(exit_owner));
                }
                if !self.spawn_identity_matches(exit_owner, owner_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
                if exit.is_queue()
                    && let Some(owner) = self.host_object_mut(exit_owner)
                {
                    owner.queue_exit_record(&exit);
                }
            }
            SpawnExit::OpenContain => {
                if !self.canonical_open_contain_spawn_exit(exit_owner, child_id, effects)? { return Ok(false); }
            }
            SpawnExit::Garrison => {
                if !self.exit_garrison_spawn(exit_owner, child_id, effects)? { return Ok(false); }
            }
            SpawnExit::Railed => {
                let config = self.railed_dock_config(exit_owner).ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(
                        "railed spawn exit requires receiving RailedTransportDockUpdate module data".into()
                    )
                })?;
                self.railed_dock_unload(exit_owner, config, false, effects)
                    .map_err(generals_sim::GameLogicError::Configuration)?;
            }
        }
        Ok(self.spawn_identity_matches(exit_owner, owner_birth, epoch) && self.spawn_identity_matches(child_id, child_birth, epoch))
    }

    /// C++ `SpawnBehavior::reclaimOrphanSpawn`. The scan honors the written
    /// strcmp/`continue` loop in SpawnBehavior.cpp, including the fact that
    /// ordinary nonempty authored template lists never scan. When the written
    /// scan does produce a candidate, adopt that exact live object without
    /// creation, unit-created accounting, template rotation, or an exit move.
    fn reclaim_spawn_behavior_orphan(
        &mut self,
        parent_id: ObjectId,
        spec: &SpawnBehaviorDefinition,
        slot: Option<u8>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let scan_mask = generals_sim::object::spawn_behavior::orphan_template_scan_mask(
            &spec.spawn_templates,
        );
        if !scan_mask.iter().any(|scan| *scan) {
            return Ok(None);
        }
        let Some((owner, parent_pos, parent_birth)) = self.host_object(parent_id).map(|parent| {
            (
                parent.owner_player_id,
                parent.get_position(),
                parent.display.visual_object_generation,
            )
        }) else {
            return Ok(None);
        };
        let Some(owner) = owner else { return Ok(None) };
        let epoch = self.view.visual_world_epoch;
        let mut selected = None;
        for (template_name, scanned) in spec.spawn_templates.iter().zip(scan_mask) {
            if !scanned {
                continue;
            }
            let Some(wanted) = self.definitions.templates.get(template_name).or_else(|| {
                self.definitions.templates
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(template_name))
                    .map(|(_, template)| template)
            }) else {
                continue;
            };
            let mut closest = None;
            let mut closest_distance = f32::MAX;
            for (&candidate_id, candidate) in self.objects.registered() {
                if candidate.owner_player_id != Some(owner)
                    || candidate.work.producer_id.is_some()
                    || !candidate.get_template().is_equivalent_to(wanted)
                {
                    continue;
                }
                let pos = candidate.get_position();
                let dx = pos.x - parent_pos.x;
                let dz = pos.z - parent_pos.z;
                let distance = dx * dx + dz * dz;
                if distance < closest_distance {
                    closest_distance = distance;
                    closest = Some((candidate_id, candidate.display.visual_object_generation));
                }
            }
            // reclaimOrphanSpawn resets OrphanData for each scanned template and
            // returns the final scan's closest object, even when it is farther
            // than a prior template's match or absent.
            selected = closest;
        }
        let Some((orphan_id, orphan_birth)) = selected else { return Ok(None) };
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch)
            || !self.spawn_identity_matches(orphan_id, orphan_birth, epoch)
        {
            return Ok(None);
        }
        if let Some(orphan) = self.host_object_mut(orphan_id) {
            orphan.work.producer_id = Some(parent_id);
        }
        if self
            .host_object(orphan_id)
            .is_some_and(|orphan| orphan.squad.slaved_update.is_some())
            && !self.enslave_owned_drone(orphan_id, parent_id, (parent_birth, epoch))
        {
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        let admitted = self.host_object_mut(parent_id).is_some_and(|parent| {
            parent.life.spawn_behavior.remember_child(orphan_id, orphan_birth, slot)
        });
        if !admitted {
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        Ok(Some(orphan_id))
    }

    fn create_due_spawn(
        &mut self,
        parent_id: ObjectId,
        spec: &SpawnBehaviorDefinition,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if let Some(parent) = self.host_object(parent_id)
            && let Some(reason) = Self::unsupported_spawn_exit(parent.get_template())
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Object '{}': SpawnBehavior exit unsupported: {reason}", parent.identity.template_name
            )));
        }
        let Some((exit, true)) = self.reserve_spawn_behavior_exit(parent_id, effects) else { return Ok(false) };
        let Some(parent) = self.host_object(parent_id) else { return Ok(false) };
        let parent_birth = parent.display.visual_object_generation;
        let epoch = self.view.visual_world_epoch;
        let index = parent.life.spawn_behavior.schedule.template_index;
        let slot = None;
        let reclaimed_child = if spec.can_reclaim_orphans && !spec.one_shot {
            self.reclaim_spawn_behavior_orphan(parent_id, spec, slot)?
        } else {
            None
        };
        let reclaimed = reclaimed_child.is_some();
        let child_id = if reclaimed {
            reclaimed_child
        } else {
            let Some(template) = spec.spawn_templates.get(index) else { return Ok(false) };
            self.create_spawn_behavior_child_checked(
                parent_id, template, Vec3::ZERO, 0.0, slot, None, effects,
            )?
        };
        let Some(child_id) = child_id else { return Ok(false) };
        let Some(child) = self.host_object(child_id) else { return Ok(false) };
        let child_birth = child.display.visual_object_generation;
        if !reclaimed {
            self.on_canonical_spawn_child_created(parent_id, child_id);
        }
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch) || !self.spawn_identity_matches(child_id, child_birth, epoch) {
            return Ok(false);
        }
        if reclaimed {
            // createSpawn calls unreserveDoorForExit for a reclaimed orphan.
            // Main reservations are non-mutating availability probes, so the
            // exact observable behavior is simply that no exit callback runs.
        } else if spec.exit_by_budding {
            let producer = self.host_object(parent_id).and_then(|parent| {
                (parent.life.spawn_behavior.schedule.initial_burst_remaining > 0).then_some(parent.work.producer_id).flatten()
            });
            let producer = producer.filter(|id| self.host_object(*id).is_some_and(|owner| owner.is_kind_of(KindOf::Structure)));
            let alternate = if let Some(producer) = producer {
                if let Some(owner) = self.host_object(producer)
                    && let Some(reason) = Self::unsupported_spawn_exit(owner.get_template())
                {
                    return Err(generals_sim::GameLogicError::Configuration(format!(
                        "Object '{}': SpawnBehavior budding exit unsupported: {reason}", owner.identity.template_name
                    )));
                }
                self.reserve_spawn_behavior_exit(producer, effects).map(|(exit, _)| (producer, exit))
            } else { None };
            if let Some((producer, producer_exit)) = alternate {
                // The producer callback is invoked even for DOOR_NONE_AVAILABLE.
                // Like the ordinary exit callback, its lack of a result does not
                // prevent a live birth from consuming the burst.
                let _ = self.exit_spawn_via_door(producer, child_id, producer_exit, effects)?;
                if !self.spawn_identity_matches(parent_id, parent_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch) { return Ok(false); }
                if let Some(child) = self.host_object_mut(child_id) {
                    child.work.producer_id = Some(parent_id);
                }
                if let Some(parent) = self.host_object_mut(parent_id) {
                    parent.life.spawn_behavior.schedule.initial_burst_remaining = parent.life.spawn_behavior.schedule.initial_burst_remaining.saturating_sub(1);
                }
            } else if let SpawnExit::Production(exit) = exit
                && exit.is_queue()
            {
                let Some(parent) = self.host_object(parent_id) else {
                    return Ok(false);
                };
                let origin = parent.get_position();
                let planar_distance = |child: &Object| {
                    let position = child.get_position();
                    let dx = position.x - origin.x;
                    let dz = position.z - origin.z;
                    dx * dx + dz * dz
                };
                let nearest = parent
                    .life
                    .spawn_behavior
                    .children()
                    .iter()
                    .filter_map(|entry| {
                        (entry.id != child_id)
                            .then(|| self.host_object(entry.id))
                            .flatten()
                    })
                    .filter(|child| {
                        child.display.visual_object_generation != 0
                            && parent
                                .life
                                .spawn_behavior
                                .contains_child(child.id, &child.display.visual_object_generation)
                    })
                    .min_by(|a, b| planar_distance(a).total_cmp(&planar_distance(b)));
                let (position, orientation, layer) = nearest
                    .map(|bud| {
                        (
                            bud.get_position(),
                            bud.get_orientation(),
                            bud.motion.pathfind_layer,
                        )
                    })
                    .unwrap_or((
                        origin,
                        parent.get_orientation(),
                        parent.motion.pathfind_layer,
                    ));
                if !self.set_owned_object_position_with_effects(
                    child_id,
                    position,
                    self.timing.frame,
                    effects,
                ) {
                    return Ok(false);
                }
                if !self.spawn_identity_matches(parent_id, parent_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
                if let Some((child, partition)) = self.host_object_and_partition_mut(child_id) {
                    child.set_orientation_with_partition_owner(orientation, partition);
                }
                self.set_owned_pathfinder_layer(child_id, layer);
                if self
                    .host_object(child_id)
                    .is_some_and(|child| child.has_ai_update_interface())
                {
                    self.move_object_with_pathfinding(child_id, position, Some(AIState::Moving));
                }
                if !self.spawn_identity_matches(parent_id, parent_birth, epoch)
                    || !self.spawn_identity_matches(child_id, child_birth, epoch)
                {
                    return Ok(false);
                }
                if let Some(parent) = self.host_object_mut(parent_id) {
                    parent.queue_exit_record(&exit);
                }
            }
        } else {
            // createSpawn consumes the deadline after a successful birth;
            // exitObjectViaDoor has no result even if a callback fills the
            // last door after reservation.
            let _ = self.exit_spawn_via_door(parent_id, child_id, exit, effects)?;
        }
        let parent_survived = self.spawn_identity_matches(parent_id, parent_birth, epoch);
        if parent_survived
            && let Some(parent) = self.host_object_mut(parent_id)
        {
            // SpawnBehavior.cpp:712-723 reaches this bookkeeping after the
            // exit call without testing whether the child survived that call.
            if spec.one_shot {
                parent.life.spawn_behavior.schedule.oneshot_remaining -= 1;
            }
            parent.life.spawn_behavior.schedule.record_spawn();
        }
        // createSpawn returns TRUE after that bookkeeping; exitObjectViaDoor
        // is void and child survival is not part of the deadline-consuming
        // result (SpawnBehavior.cpp:705-726).
        Ok(parent_survived)
    }

    /// C++ SpawnBehavior::update: one ordered deadline drain every 15 frames.
    pub(crate) fn update_spawn_behavior_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let actors: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, object)| {
                !object.status.destroyed
                    && !object.has_disabled_type()
                    && object
                        .get_template()
                        .draw.receiving_client_template
                        .as_ref()
                        .is_some_and(|template| template.spawn_behavior().is_some())
            })
            .map(|(&id, object)| (id, object.display.visual_object_generation))
            .collect();
        self.update_spawn_behavior_for_actors_with_effects(&actors, effects)
    }

    pub(in super::super::super) fn update_spawn_behavior_for_actors_with_effects(
        &mut self,
        actors: &[(ObjectId, u64)],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let epoch = self.view.visual_world_epoch;
        // Reject unsupported live owners before this update changes any
        // countdown, roster, reservation, or child, including budding exits.
        for &(id, generation) in actors {
            if !self.spawn_identity_matches(id, generation, epoch) { continue; }
            let Some(parent) = self.host_object(id) else { continue };
            let Some(spec) = parent.get_template().draw.receiving_client_template.as_ref()
                .and_then(|template| template.spawn_behavior()) else {
                continue;
            };
            if let Some(reason) = Self::unsupported_spawn_exit(parent.get_template()) {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{}': SpawnBehavior exit unsupported: {reason}", parent.identity.template_name
                )));
            }
            let burst = parent.life.spawn_behavior.schedule.initial_burst_remaining;
            if spec.exit_by_budding && burst > 0
                && let Some(producer) = parent.work.producer_id.and_then(|id| self.host_object(id))
                && producer.is_kind_of(KindOf::Structure)
                && let Some(reason) = Self::unsupported_spawn_exit(producer.get_template())
            {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{}': SpawnBehavior budding exit unsupported: {reason}", producer.identity.template_name
                )));
            }
        }
        for &(id, birth) in actors {
            if !self.spawn_identity_matches(id, birth, epoch) { continue; }
            let Some(spec) = self.host_object(id).and_then(Self::resolve_host_spawn_behavior_spec) else { continue };
            if self.host_object(id).is_some_and(|object| object.life.spawn_behavior.schedule.aggregate_health) {
                self.compute_spawn_behavior_aggregate(id);
                if !self.spawn_identity_matches(id, birth, epoch) { continue; }
            }
            let Some(object) = self.host_object_mut(id) else { continue };
            if !object.life.spawn_behavior.schedule.initial_times_inited {
                object.life.spawn_behavior.schedule.initial_times_inited = true;
                let produced = object.work.producer_id.is_some();
                for due in generals_sim::object::spawn_behavior::initial_burst_replacement_times(
                    0, spec.spawn_number, spec.initial_burst, produced,
                ) {
                    object.life.spawn_behavior.schedule.enqueue_replacement(due.max(0) as u32);
                }
            }
            let Some(object) = self.host_object_mut(id) else { continue };
            if !object.life.spawn_behavior.schedule.advance_cadence() { continue; }
            if spec.one_shot && object.status.reconstructing { object.life.spawn_behavior.schedule.active = false; }
            if !object.life.spawn_behavior.schedule.active || !Self::spawn_behavior_should_try(object, spec.one_shot) { continue; }
            let mut at = 0;
            loop {
                let due = self.host_object(id).and_then(|object| object.life.spawn_behavior.schedule.replacement_times().get(at)).copied();
                let Some(due) = due else { break };
                if self.timing.frame <= due { at += 1; continue; }
                if self.create_due_spawn(id, &spec, effects)? {
                    if !self.spawn_identity_matches(id, birth, epoch) { break; }
                    let Some(object) = self.host_object_mut(id) else { break };
                    object.life.spawn_behavior.schedule.consume_replacement_time(due);
                } else {
                    at += 1;
                }
                if !self.spawn_identity_matches(id, birth, epoch) { break; }
            }
            if !self.spawn_identity_matches(id, birth, epoch) {
                continue;
            }
            if let Some(object) = self.host_object_mut(id)
                && spec.one_shot
                && object.life.spawn_behavior.schedule.oneshot_remaining <= 0
            {
                object.life.spawn_behavior.schedule.active = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    struct RailBones;
    impl crate::assets::pristine_bones::PristineBoneAssets for RailBones {
        fn pristine_bones_for_draws(
            &self, _: &crate::assets::pristine_bones::PristineBoneSource<'_>,
            name: &str, _: i32, _: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            let x = match name { "DockStart" => 1.0, "DockEnd" => 20.0, _ => 0.0 };
            Ok(vec![glam::Mat4::from_translation(glam::Vec3::new(x, 0.0, 0.0))])
        }
    }

    fn budding_rail_world(open: bool) -> (GameLogic, ObjectId, ObjectId, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("budding-rail.ini".into(), r#"
Object BuddingRail
 KindOf = STRUCTURE PORTABLE_STRUCTURE VEHICLE TRANSPORT
 Draw = W3DModelDraw Draw
  DefaultConditionState
   Model = RailModel
  End
 End
 Behavior = RailedTransportContain Contain
  Slots = 2
 End
 Behavior = RailedTransportDockUpdate Dock
 End
End
Object BuddingNest
 KindOf = STRUCTURE
 Behavior = DefaultProductionExitUpdate Exit
 End
 Behavior = SpawnBehavior Spawn
  SpawnNumber = 1
  SpawnTemplateName = BuddingChild
  ExitByBudding = Yes
  InitialBurst = 1
 End
End
Object BuddingChild
 KindOf = INFANTRY
End
Object RailRider
 KindOf = VEHICLE SELECTABLE
End
"#.into())]).unwrap();
        let rail = world.create_object("BuddingRail", Team::GLA, Vec3::ZERO).unwrap();
        let parent = world.create_object("BuddingNest", Team::GLA, Vec3::new(40.0, 0.0, 0.0)).unwrap();
        let first = world.create_object("RailRider", Team::GLA, Vec3::ZERO).unwrap();
        let second = world.create_object("RailRider", Team::GLA, Vec3::ZERO).unwrap();
        world.host_object_mut(parent).unwrap().work.producer_id = Some(rail);
        world.host_object_mut(rail).unwrap().display.visuals.has_drawable = true;
        world.host_object_mut(rail).unwrap().transit.railed_dock.dock_open = open;
        for rider in [first, second] {
            assert!(world.objects.get_mut(&rail).unwrap().add_occupant(rider));
            GameLogic::set_owned_containment_in_parts(&mut world.objects, &mut world.partition_manager,
                &mut world.roster.ai_groups, &mut world.pathfinding_system, rider, Some(rail), true);
        }
        world.set_current_frame(2);
        (world, rail, parent, first, second)
    }

    #[test]
    fn budding_rail_callback_unloads_first_rider_even_with_closed_door() {
        for open in [false, true] {
            let (mut world, rail, parent, first, second) = budding_rail_world(open);
            let (peer, peer_rail, peer_parent, peer_first, peer_second) = budding_rail_world(open);
            assert_eq!((rail, parent, first, second), (peer_rail, peer_parent, peer_first, peer_second));
            let mut effects = crate::game_logic::ScriptPresentationEffects {
                pristine_bones: Some(&RailBones), ..Default::default()
            };
            world.update_spawn_behavior_with_effects(&mut effects).unwrap();
            let parent_object = world.host_object(parent).unwrap();
            let children = parent_object.life.spawn_behavior.child_births();
            assert_eq!(children.len(), 1);
            assert_eq!(parent_object.life.spawn_behavior.schedule.initial_burst_remaining, 0);
            assert_eq!(parent_object.life.spawn_behavior.schedule.spawn_count, 1);
            assert_eq!(parent_object.life.spawn_behavior.template_name, "BuddingChild");
            assert!(parent_object.life.spawn_behavior.schedule.replacement_times().is_empty());
            let child = world.host_object(children[0].0).unwrap();
            assert_eq!(child.display.visual_object_generation, children[0].1);
            assert_eq!(child.work.producer_id, Some(parent));
            assert_eq!(world.host_object(rail).unwrap().contained_unit_ids(), &[second]);
            assert_eq!(world.host_object(rail).unwrap().transit.railed_dock.unloading.unwrap().id, first);
            assert_eq!(world.host_object(first).unwrap().transit.contained_by, None);
            assert_eq!(world.host_object(second).unwrap().transit.contained_by, Some(rail));
            assert_eq!(peer.host_object(peer_rail).unwrap().contained_unit_ids(), &[peer_first, peer_second]);
            assert!(peer.host_object(peer_parent).unwrap().life.spawn_behavior.child_births().is_empty());
            assert!(!peer.host_object(peer_parent).unwrap().life.spawn_behavior.schedule.initial_times_inited);
        }
    }

    #[test]
    fn budding_host_choice_uses_center_2d_not_height() {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("budding-planar.ini".into(), r#"
Object PlanarBuddingNest
 KindOf = STRUCTURE
 Behavior = QueueProductionExitUpdate Exit
 End
 Behavior = SpawnBehavior Spawn
  SpawnNumber = 1
  SpawnTemplateName = PlanarBuddingChild
  ExitByBudding = Yes
 End
End
Object PlanarBuddingChild
 KindOf = INFANTRY
End
"#.into())]).unwrap();
        let parent = world.create_object("PlanarBuddingNest", Team::GLA, Vec3::ZERO).unwrap();
        let high_near = world.create_object("PlanarBuddingChild", Team::GLA, Vec3::new(3.0, 1000.0, 0.0)).unwrap();
        let low_far = world.create_object("PlanarBuddingChild", Team::GLA, Vec3::new(10.0, 0.0, 0.0)).unwrap();
        for id in [high_near, low_far] {
            let birth = world.host_object(id).unwrap().display.visual_object_generation;
            world.host_object_mut(parent).unwrap().life.spawn_behavior.remember_child(id, birth, None);
        }
        world.set_current_frame(2);

        world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();

        let children = world.host_object(parent).unwrap().life.spawn_behavior.child_births();
        assert_eq!(children.len(), 3);
        let spawned = children.iter().map(|(id, _)| *id)
            .find(|id| ![high_near, low_far].contains(id))
            .expect("new spawn");
        assert_eq!(world.host_object(spawned).unwrap().get_position(), Vec3::new(3.0, 1000.0, 0.0),
            "SpawnBehavior.cpp:666 uses PartitionManager FROM_CENTER_2D: the planar-nearest high spawn is the bud host");
    }

    #[test]
    fn orphan_reclaim_written_strcmp_scan_never_adopts_duplicate_nonempty_templates() {
        fn fixture() -> (GameLogic, ObjectId, ObjectId) {
            let mut world = GameLogic::new();
            world.admit_object_ini_sources([("orphan-reclaim.ini".into(), r#"
Object OrphanReclaimNest
 KindOf = STRUCTURE
 Behavior = DefaultProductionExitUpdate Exit
 End
 Behavior = SpawnBehavior Spawn
  SpawnNumber = 1
  SpawnTemplateName = OrphanReclaimChild
  SpawnTemplateName = OrphanReclaimChild
  CanReclaimOrphans = Yes
 End
End
Object OrphanReclaimChild
 KindOf = INFANTRY
End
"#.into())]).unwrap();
            let orphan = world.create_object("OrphanReclaimChild", Team::GLA, Vec3::new(2.0, 0.0, 0.0)).unwrap();
            let parent = world.create_object("OrphanReclaimNest", Team::GLA, Vec3::ZERO).unwrap();
            world.set_current_frame(2);
            (world, parent, orphan)
        }

        let (mut world, parent, orphan) = fixture();
        let (peer, peer_parent, peer_orphan) = fixture();
        assert_eq!((parent, orphan), (peer_parent, peer_orphan));
        assert!(world.host_object(orphan).unwrap().work.producer_id.is_none());

        world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap();

        let children = world.host_object(parent).unwrap().life.spawn_behavior.child_births();
        assert_eq!(children.len(), 1);
        assert_eq!(world.host_object(parent).unwrap().life.spawn_behavior.schedule.spawn_count, 1);
        assert_ne!(children[0].0, orphan, "written C++ strcmp/continue scan must not reach duplicate nonempty names");
        assert!(world.host_object(orphan).unwrap().work.producer_id.is_none());
        assert!(world.host_object(children[0].0).unwrap().work.producer_id == Some(parent));
        assert!(peer.host_object(peer_parent).unwrap().life.spawn_behavior.child_births().is_empty());
        assert!(peer.host_object(peer_orphan).unwrap().work.producer_id.is_none());
    }

    #[test]
    fn closed_budding_rail_propagates_callback_errors() {
        let (mut world, rail, parent, first, _) = budding_rail_world(false);
        let error = world.update_spawn_behavior_with_effects(&mut Default::default()).unwrap_err().to_string();
        assert!(error.contains("rail dock requires receiving pristine model assets"), "{error}");
        assert_eq!(world.host_object(first).unwrap().transit.contained_by, None);
        assert_eq!(world.host_object(rail).unwrap().contained_unit_ids().len(), 1);
        assert_eq!(world.host_object(parent).unwrap().life.spawn_behavior.schedule.initial_burst_remaining, 1);
    }

    #[test]
    fn admitted_spawn_definition_is_shared_only_within_its_receiving_template() {
        fn world(child: &str, spawn_number: i32) -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            world
                .admit_object_ini_sources([(
                    "spawn-definition.ini".into(),
                    format!(
                        "Object Nest\n Behavior = SpawnBehavior Spawn\n  SpawnNumber = {spawn_number}\n  SpawnTemplateName = {child}\n  OneShot = Yes\n End\nEnd\nObject {child}\nEnd\n"
                    ),
                )])
                .expect("admit the receiving template");
            let nest = world
                .create_object("Nest", Team::GLA, Vec3::ZERO)
                .expect("admit the producer");
            (world, nest)
        }

        let (mut owner, nest) = world("FirstChild", 1);
        let (peer, peer_nest) = world("PeerChild", 2);
        assert_eq!(nest, peer_nest);
        let another_nest = owner
            .create_object("Nest", Team::GLA, Vec3::new(30.0, 0.0, 0.0))
            .expect("admit a second producer of the same template");
        let first = owner.host_object(nest).expect("first producer");
        let second = owner.host_object(another_nest).expect("second producer");
        let peer = peer.host_object(peer_nest).expect("peer producer");

        let first_definition = GameLogic::resolve_host_spawn_behavior_spec(first)
            .expect("first admitted spawn definition");
        let second_definition = GameLogic::resolve_host_spawn_behavior_spec(second)
            .expect("second admitted spawn definition");
        let peer_definition = GameLogic::resolve_host_spawn_behavior_spec(peer)
            .expect("peer admitted spawn definition");
        assert!(std::sync::Arc::ptr_eq(&first_definition, &second_definition));
        assert!(!std::sync::Arc::ptr_eq(&first_definition, &peer_definition));
        assert_eq!(first.life.spawn_behavior.template_name, "FirstChild");
        assert_eq!(first.life.spawn_behavior.schedule.oneshot_remaining, 1);
        assert_eq!(peer.life.spawn_behavior.template_name, "PeerChild");
        assert_eq!(peer.life.spawn_behavior.schedule.oneshot_remaining, 2);
    }

    #[test]
    fn scheduler_identity_rejects_reused_id_without_touching_peer() {
        fn world() -> (GameLogic, ObjectId) {
            let mut world = GameLogic::new();
            let id = world.add_object(Object::new(ThingTemplate::new("SpawnIdentity"), ObjectId(701), Team::GLA));
            (world, id)
        }
        let (mut owner, id) = world();
        let (peer, peer_id) = world();
        assert_eq!(id, peer_id);
        let generation = owner.host_object(id).unwrap().display.visual_object_generation;
        let epoch = owner.view.visual_world_epoch;
        let peer_generation = peer.host_object(peer_id).unwrap().display.visual_object_generation;
        let peer_epoch = peer.view.visual_world_epoch;
        assert!(owner.spawn_identity_matches(id, generation, epoch));
        owner.destroy_object(id).unwrap();
        owner.process_destroy_list();
        owner.try_add_object(Object::new(ThingTemplate::new("Replacement"), id, Team::GLA)).unwrap();
        assert!(!owner.spawn_identity_matches(id, generation, epoch));
        assert!(peer.spawn_identity_matches(peer_id, peer_generation, peer_epoch));
        assert_eq!(peer.host_object(peer_id).unwrap().identity.template_name, "SpawnIdentity");
    }

    #[test]
    fn scheduler_identity_rejects_same_generation_after_world_reset() {
        let mut world = GameLogic::new();
        let id = ObjectId(701);
        world.add_object(Object::new(ThingTemplate::new("BeforeReset"), id, Team::GLA));
        let generation = world.host_object(id).unwrap().display.visual_object_generation;
        let epoch = world.view.visual_world_epoch;
        world.reset();
        world.add_object(Object::new(ThingTemplate::new("AfterReset"), id, Team::GLA));
        assert_eq!(world.host_object(id).unwrap().display.visual_object_generation, generation);
        assert!(!world.spawn_identity_matches(id, generation, epoch));
        assert_eq!(world.host_object(id).unwrap().identity.template_name, "AfterReset");
    }

}
