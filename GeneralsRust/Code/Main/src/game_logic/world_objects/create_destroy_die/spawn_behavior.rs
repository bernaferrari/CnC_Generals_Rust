//! Supply-center spawn exits and `SpawnBehavior` roster/lifecycle helpers
//! for `GameLogic`.

use super::*;

/// The template's admitted SpawnPointProductionExitUpdate bone prefix.
pub(super) fn authored_template_spawn_point_bone_name(template: &ThingTemplate) -> Option<String> {
    SpawnPointProductionExitModuleData::authored_bone_prefix(
        template
            .receiving_client_template
            .as_ref()?
            .behavior_modules(),
    )
}

/// C++ `initializeBonePositions` (`SpawnPointProductionExitUpdate.cpp:118-149`).
fn collect_world_spawn_point_bones(
    world: &GameLogic,
    parent: &Object,
    assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
) -> Option<Vec<(Vec3, f32)>> {
    if !parent.has_drawable {
        return None;
    }
    let Some(assets) = assets else {
        log::trace!("SpawnPoint pristine bone query skipped without pristine asset service");
        return None;
    };
    let prefix = authored_template_spawn_point_bone_name(parent.get_template())?;
    match world.query_pristine_world_bone_poses(
        parent,
        Some(assets),
        &prefix,
        1,
        MAX_SPAWN_POINTS,
        0,
        0,
    ) {
        Ok(poses) => Some(poses),
        Err(error) => {
            log::error!("SpawnPoint pristine bone query failed: {error}");
            None
        }
    }
}

impl GameLogic {
    pub(super) fn ensure_spawn_point_poses(
        &mut self,
        parent_id: ObjectId,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    ) -> Option<()> {
        let parent = self.host_object(parent_id)?;
        if parent.spawn_behavior.spawn_point_exit.poses().is_some() {
            return Some(());
        }
        let poses = collect_world_spawn_point_bones(self, parent, assets)?;
        self.host_object_mut(parent_id)?
            .spawn_behavior
            .spawn_point_exit
            .initialize(poses);
        Some(())
    }

    /// C++ `SupplyCenterProductionExitUpdate::exitObjectViaDoor` finishes the
    /// ordinary authored exit path before asking `SupplyTruckAIUpdate` to
    /// enter Wanting.  The compact host keeps that path on the unit and only
    /// changes its post-exit AI destination here; non-harvester outputs never
    /// gain this supply-center-specific behavior.
    pub(crate) fn force_supply_center_collector_wanting(
        &mut self,
        collector_id: ObjectId,
        center_id: ObjectId,
    ) -> bool {
        let Some((collector_owner, collector_team, collector_pos, scan_distance)) =
            self.host_object(collector_id).map(|collector| {
                (
                    self.player_owner_for_host_object(collector),
                    collector.team,
                    collector.get_position(),
                    collector
                        .thing()
                        .template
                        .supply_truck_metadata
                        .map(|metadata| metadata.warehouse_scan_distance),
                )
            })
        else {
            return false;
        };
        if scan_distance.is_none() || self.host_object(center_id).is_none() {
            return false;
        }
        if let Some(collector) = self.host_object_mut(collector_id) {
            collector.supply_truck_force_pending = true;
            collector.supply_truck_state = SupplyTruckState::Wanting;
            collector.supply_truck_next_dock_action_frame = 0;
        }
        let is_computer =
            collector_owner.is_some_and(|pid| self.ai_manager.ai_players.contains_key(&pid));
        let scan = scan_distance.map(|distance| {
            crate::game_logic::host_supply_gather::warehouse_scan_distance(distance, is_computer)
        });
        let Some(source_id) = self.find_nearest_harvestable_supply_within(
            collector_team,
            collector_pos,
            scan,
            collector_id,
        ) else {
            return false;
        };

        let operation_frame = self.frame;
        if let Some((collector, attack_events, audio_events, partition)) =
            self.host_object_attack_audio_partition_mut(collector_id)
        {
            // `m_preferredDock` is set by the supply-center/AI handoff, and
            // stays distinct from merely sharing a faction team.
            collector.preferred_dock_id = Some(center_id);
            collector.set_target_with_operation(
                Some(source_id),
                attack_events,
                &mut crate::game_logic::ObjectAudio::queue(audio_events),
                operation_frame,
                &mut crate::game_logic::ScriptPresentationEffects::default()
                    .reborrow_for_object(partition),
            );
            // Keep a concrete one-shot latch/state mirror alongside the
            // host AIState.  The latter still owns path following; the former
            // makes the supply dock cadence observable and saveable.
            collector.supply_truck_force_pending = true;
            collector.supply_truck_state = SupplyTruckState::Wanting;
            collector.supply_truck_next_dock_action_frame = 0;
            // Do not replace `movement.path`: it already contains the
            // producer's natural/custom exit route.  Once it completes, the
            // normal Gathering update proceeds to this acquired warehouse.
            collector.set_ai_state(
                AIState::Gathering,
                operation_frame,
                &mut crate::game_logic::ObjectAudio::queue(audio_events),
            );
        }
        true
    }

    /// Resolve the one-shot `SpawnBehavior` payload authored by a SupplyCenter
    /// or SupplyStash.  The live Object INI catalog preserves the nested
    /// `SpawnTemplateName` fields, so general-specific centers keep their
    /// own collector (for example Air Force Chinooks) instead of being
    /// rewritten to a base-faction name.
    fn authored_supply_center_one_shot_template(center: &Object) -> Option<String> {
        let spec = Self::authored_spawn_behavior_spec(center)?;
        spec.first_template()
            .filter(|_| spec.one_shot)
            .map(str::to_owned)
    }

    /// Return the authored starter-collector template for a concrete supply
    /// center.  The AI uses this to put later paid collectors through the same
    /// typed producer path as the original C++ `queueSupplyTruck` code.
    pub(crate) fn supply_center_one_shot_collector_template(
        &self,
        center_id: ObjectId,
    ) -> Option<String> {
        let center = self.host_object(center_id)?;
        if !center.is_kind_of(KindOf::SupplyCenter) && !center.is_kind_of(KindOf::FSSupplyCenter) {
            return None;
        }
        Self::authored_supply_center_one_shot_template(center)
    }

    /// Complete an authored supply exit for a child already admitted by SpawnBehavior.
    pub(crate) fn finish_canonical_supply_spawn_exit(
        &mut self,
        parent_id: ObjectId,
        child_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((exit, origin, forward, orientation, rally, parent_birth)) =
            self.host_object(parent_id).and_then(|parent| {
                let exit = parent
                    .get_template()
                    .production_exit_metadata
                    .filter(|exit| exit.is_supply_center())?;
                Some((
                    exit,
                    parent.get_position(),
                    parent.thing().get_direction_vector(),
                    parent.get_orientation(),
                    parent
                        .building_data
                        .as_ref()
                        .and_then(|data| data.rally_point),
                    parent.visual_object_generation,
                ))
            })
        else {
            return Ok(());
        };
        let Some(child_birth) = self
            .host_object(child_id)
            .map(|child| child.visual_object_generation)
        else {
            return Err(generals_sim::GameLogicError::InvalidObject(child_id.0));
        };
        let epoch = self.visual_world_epoch;
        let transform = |point: [f32; 3]| {
            crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                origin,
                forward,
                (point[0], point[1], point[2]),
            )
        };
        let mut spawn_pos = transform(exit.unit_create_point);
        spawn_pos.y = self.terrain_height_at(spawn_pos).unwrap_or(0.0);
        if !self.set_owned_object_position_with_effects(child_id, spawn_pos, self.frame, effects) {
            return Err(generals_sim::GameLogicError::InvalidObject(child_id.0));
        }
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch) {
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        if !self.spawn_identity_matches(child_id, child_birth, epoch) {
            return Err(generals_sim::GameLogicError::InvalidObject(child_id.0));
        }
        if let Some((child, partition)) = self.host_object_and_partition_mut(child_id) {
            child.set_orientation_with_partition_owner(orientation, partition);
        }
        self.update_owned_pathfinder_position(child_id);
        if self
            .host_object(child_id)
            .is_some_and(|child| child.has_ai_update_interface())
        {
            let mut path = vec![transform(exit.natural_rally_point)];
            if let Some(rally) = rally {
                path.push(rally);
            }
            self.follow_exit_production_path(child_id, &path, Some(parent_id));
            self.force_supply_center_collector_wanting(child_id, parent_id);
        }
        self.grant_supply_center_exit_temporary_stealth(parent_id, child_id);
        Ok(())
    }

    /// C++ `SpawnBehavior::shouldTryToSpawn` (SpawnBehavior.cpp:802-823).
    pub(super) fn spawn_behavior_should_try(obj: &Object, one_shot: bool) -> bool {
        if obj.status.reconstructing && one_shot {
            return false;
        }
        if obj.status.under_construction || obj.status.sold {
            return false;
        }
        if obj.team == Team::Neutral {
            return false;
        }
        true
    }

    pub(crate) fn resolve_host_spawn_behavior_spec(
        object: &Object,
    ) -> Option<std::sync::Arc<SpawnBehaviorDefinition>> {
        Self::authored_spawn_behavior_spec(object).cloned()
    }

    fn resolve_spawn_template_case_insensitive(
        &self,
        parent_template_name: &str,
    ) -> Result<Option<&ThingTemplate>, ()> {
        if let Some(template) = self.templates.get(parent_template_name) {
            return Ok(Some(template));
        }
        let mut matches = self
            .templates
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(parent_template_name));
        let Some((_, first)) = matches.next() else {
            return Ok(None);
        };
        if matches.next().is_some() {
            return Err(());
        }
        Ok(Some(first))
    }

    pub(crate) fn supported_spawn_behavior_child_template(
        &self,
        parent_template_name: &str,
    ) -> Result<Option<String>, ()> {
        Ok(self
            .resolve_spawn_template_case_insensitive(parent_template_name)?
            .and_then(Self::authored_spawn_behavior_template)
            .and_then(|definition| definition.first_template())
            .map(str::to_owned))
    }

    /// Whether this receiving parent template exits its spawns through an
    /// authored `SpawnPointProductionExitUpdate`, whose occupied spawn-point
    /// slots are part of the saved roster (SpawnPointProductionExitUpdate.cpp).
    pub(crate) fn spawn_behavior_parent_uses_spawn_points(
        &self,
        parent_template_name: &str,
    ) -> bool {
        self.resolve_spawn_template_case_insensitive(parent_template_name)
            .ok()
            .flatten()
            .is_some_and(|template| authored_template_spawn_point_bone_name(template).is_some())
    }

    pub(crate) fn is_supported_spawn_behavior_child_template_pair(
        &self,
        parent_template_name: &str,
        child_template_name: &str,
    ) -> Result<bool, ()> {
        Ok(self
            .resolve_spawn_template_case_insensitive(parent_template_name)?
            .and_then(Self::authored_spawn_behavior_template)
            .is_some_and(|spec| {
                spec.spawn_templates
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(child_template_name))
            }))
    }

    pub(crate) fn supports_spawn_behavior_child_roster(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object).is_some()
    }

    pub(crate) fn is_supported_spawn_behavior_child(producer: &Object, child: &Object) -> bool {
        let Some(spec) = Self::authored_spawn_behavior_spec(producer) else {
            return false;
        };
        spec.spawn_templates
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&child.template_name))
    }

    pub(super) fn authored_spawn_behavior_template(
        template: &ThingTemplate,
    ) -> Option<&std::sync::Arc<SpawnBehaviorDefinition>> {
        template
            .receiving_client_template
            .as_ref()?
            .spawn_behavior()
            .filter(|definition| definition.supports_child_roster())
    }

    fn authored_spawn_behavior_spec(
        object: &Object,
    ) -> Option<&std::sync::Arc<SpawnBehaviorDefinition>> {
        Self::authored_spawn_behavior_template(object.get_template())
    }

    /// Exit owners that cannot execute SpawnBehavior's `reserveDoorForExit(NULL, NULL)`.
    pub(super) fn unsupported_spawn_exit(template: &ThingTemplate) -> Option<&'static str> {
        use crate::game_logic::thing::RallyPointExitOwner;
        match template.rally_point_exit_owner() {
            RallyPointExitOwner::Parking => {
                Some("ParkingPlaceBehavior dereferences the NULL object type")
            }
            _ => None,
        }
    }

    pub(crate) fn spawn_behavior_orders_slaves(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object).is_some_and(|spec| !spec.slaves_have_free_will)
    }

    pub(crate) fn spawn_behavior_requires_spawner(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object).is_some_and(|spec| spec.spawned_require_spawner)
    }

    fn ensure_spawn_behavior_unit_template(&mut self, spawn_template: &str) -> bool {
        // SpawnBehavior::createSpawn uses the configured ThingTemplate as-is;
        // drones and other non-infantry children are valid authored spawns.
        self.templates.contains_key(spawn_template)
            || self.ensure_host_spawn_template(spawn_template)
    }

    pub(super) fn create_spawn_behavior_child_checked(
        &mut self,
        parent_id: ObjectId,
        spawn_template: &str,
        position: Vec3,
        orientation: f32,
        slot: Option<u8>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        if !self.ensure_spawn_behavior_unit_template(spawn_template) {
            return Ok(None);
        }
        let (team, owner, parent_birth) = {
            let Some(parent) = self.host_object(parent_id) else {
                return Ok(None);
            };
            (
                parent.team,
                parent.owner_player_id,
                parent.visual_object_generation,
            )
        };
        let epoch = self.visual_world_epoch;
        let creation = self.create_object_for_owner_or_team_with_birth_and_purpose_checked(
            spawn_template,
            team,
            owner,
            position,
            FactoryCreationPurpose::SpawnBehavior,
            interpreter,
            ui,
        );
        let (spawned_id, child_birth) = match creation {
            Ok(Some(child)) => child,
            Ok(None) => return Ok(None),
            Err(error) => {
                if let Some((id, birth)) = error.committed {
                    self.destroy_spawn_birth_with_effects(id, birth, ui)?;
                }
                return Err(error.error);
            }
        };
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch) {
            self.destroy_spawn_birth_with_effects(spawned_id, child_birth, ui)?;
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        if !self.spawn_identity_matches(spawned_id, child_birth.0, child_birth.1) {
            return Err(generals_sim::GameLogicError::InvalidObject(spawned_id.0));
        }
        // SpawnBehavior notifies the player before assigning the producer,
        // enslaving the child, admitting its roster entry, or exiting it.
        self.notify_script_object_count_changed(
            interpreter
                .map(crate::game_logic::ScriptExecution::interpreter)
                .or_else(|| ui.script_interpreter()),
        )?;
        if self
            .host_object(spawned_id)
            .is_some_and(|object| object.is_kind_of(KindOf::Structure))
        {
            self.record_structure_completion(spawned_id);
        } else {
            self.record_unit_production(spawned_id);
        }
        self.notify_owned_ai_unit_produced_with_effects(parent_id, spawned_id, ui)?;
        if !self.spawn_identity_matches(parent_id, parent_birth, epoch) {
            self.destroy_spawn_birth_with_effects(spawned_id, child_birth, ui)?;
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        if !self.spawn_identity_matches(spawned_id, child_birth.0, child_birth.1) {
            return Err(generals_sim::GameLogicError::InvalidObject(spawned_id.0));
        }
        if let Some(parent) = self.host_object_mut(parent_id)
            && let Some(spec) = Self::resolve_host_spawn_behavior_spec(parent)
        {
            // SpawnBehavior.cpp:610-628 uses the current template for this
            // birth, then advances the iterator. Only the resolved template
            // is xfered; the iterator itself is constructor state.
            parent.spawn_behavior.template_name = spawn_template.to_owned();
            parent.spawn_behavior.schedule.template_index =
                (parent.spawn_behavior.schedule.template_index + 1) % spec.spawn_templates.len();
        }
        if let Some((spawned, partition)) = self.host_object_and_partition_mut(spawned_id) {
            spawned.producer_id = Some(parent_id);
            spawned.set_orientation_with_partition_owner(orientation, partition);
        }
        if self
            .host_object(spawned_id)
            .is_some_and(|child| child.slaved_update.is_some())
            && !self.enslave_owned_drone(spawned_id, parent_id, (parent_birth, epoch))
        {
            self.destroy_spawn_birth_with_effects(spawned_id, child_birth, ui)?;
            return Err(generals_sim::GameLogicError::InvalidObject(parent_id.0));
        }
        // C++ SpawnBehavior::createSpawn appends the child ID after assigning
        // its producer/slaved state and before the exit callback can observe it.
        let admitted = self.host_object_mut(parent_id).is_some_and(|parent| {
            parent
                .spawn_behavior
                .remember_child(spawned_id, child_birth.0, slot)
        });
        if !admitted {
            // Never leave an admitted child whose producer cannot own its
            // roster identity. This is an invariant failure, not a fallback
            // to deriving order from the world registry.
            self.destroy_spawn_birth_with_effects(spawned_id, child_birth, ui)?;
            return Ok(None);
        }
        Ok(Some(spawned_id))
    }

    /// C++ `getLayerHeight` snap (`SpawnPointProductionExitUpdate.cpp:68`).
    pub(super) fn snap_spawn_point_to_terrain(&self, mut pos: Vec3, layer: u8) -> Vec3 {
        pos.y = self
            .terrain_height_at(pos)
            .map(|height| {
                self.pathfinding_system
                    .grid
                    .layer_height_clipped(pos, layer, height)
            })
            .unwrap_or(0.0);
        pos
    }

    /// C++ revalidates the occupants during reservation, before reporting availability.
    pub(super) fn reserve_spawn_point_exit(&mut self, parent_id: ObjectId) -> bool {
        let Some(parent) = self.host_object(parent_id) else {
            return false;
        };
        let occupants = parent.spawn_behavior.spawn_point_exit.occupants();
        let stale = std::array::from_fn(|slot| {
            occupants
                .get(slot)
                .and_then(Option::as_ref)
                .is_some_and(|&(id, generation)| {
                    generation == 0
                        || !self
                            .host_object(id)
                            .is_some_and(|object| object.visual_object_generation == generation)
                })
        });
        let Some(parent) = self.host_object_mut(parent_id) else {
            return false;
        };
        let exit = &mut parent.spawn_behavior.spawn_point_exit;
        exit.clear_stale(stale);
        exit.first_free().is_some()
    }

    /// C++ `SpawnBehavior::onDie` / `onDelete` SpawnedRequireSpawner kill.
    pub(crate) fn apply_spawned_require_spawner_on_die(
        &mut self,
        parent_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_spawned_require_spawner_on_die_with_effects(
            parent_id,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            &mut Default::default(),
        )
    }

    pub(crate) fn apply_spawned_require_spawner_on_die_with_effects(
        &mut self,
        parent_id: ObjectId,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some((children, spec, status, veterancy)) = self.host_object(parent_id).map(|parent| {
            (
                parent.spawn_behavior.child_births(),
                Self::resolve_host_spawn_behavior_spec(parent),
                parent.object_status_mask_for_queries(),
                parent.experience.level,
            )
        }) else {
            return Ok(());
        };
        if let Some(spec) = spec.as_ref() {
            // SpawnBehavior::onDie applies its own DieMux before either roster
            // pass (SpawnBehavior.cpp:118-126). Main object_status_mask_for_queries
            // is the same full C++ status projection used by the other die modules.
            if !spec.die_mux.allows(death_type.ordinal(), veterancy, status) {
                return Ok(());
            }
        }
        let spawned_require_spawner = spec
            .as_ref()
            .is_some_and(|spec| spec.spawned_require_spawner);
        let epoch = self.visual_world_epoch;
        if children.is_empty() {
            return Ok(());
        }
        // C++ SpawnBehavior::onDie first notifies each slaved child and clears
        // its producer in m_spawnIDs order, then performs the optional kill
        // pass over that same list. Resolve each original child birth before
        // invoking its SlavedUpdate and clearing its producer.
        for (child_id, birth) in &children {
            if self.visual_world_epoch != epoch {
                return Ok(());
            }
            let still_owned_birth = self
                .host_object(parent_id)
                .zip(self.host_object(*child_id))
                .is_some_and(|(parent, child)| {
                    parent.spawn_behavior_child_birth_matches(*child_id, birth, child)
                });
            if still_owned_birth {
                self.stop_owned_slaved_effects(*child_id, effects);
                if self.spawn_identity_matches(*child_id, *birth, epoch)
                    && let Some(child) = self.host_object_mut(*child_id)
                {
                    child.producer_id = None;
                }
            }
        }
        if !spawned_require_spawner {
            return Ok(());
        }
        for (child_id, birth) in children {
            if self.visual_world_epoch != epoch {
                return Ok(());
            }
            let live_child = self.host_object(child_id).is_some_and(|child| {
                birth != 0
                    && birth == child.visual_object_generation
                    && !child.status.effectively_dead
            });
            if !live_child {
                continue;
            }
            // SpawnBehavior::onDie calls Object::kill(), which sends an
            // unresistable normal-death damage request through the child's
            // own Body and Die modules. Do not bypass their callbacks or force
            // physical removal when a death behavior retains the object.
            self.apply_owned_kill_with_effects(
                child_id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
        }
        Ok(())
    }
}
