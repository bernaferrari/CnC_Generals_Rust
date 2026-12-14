//! Host objects `impl GameLogic` — `create_destroy_die`.
//! create/destroy, mark_object_for_destruction, die, dam. Child of `world_objects` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;
use generals_sim::object::spawn_behavior::SpawnBehaviorDefinition;
use generals_sim::object::spawn_point_production_exit::{
    MAX_SPAWN_POINTS, MODULE_NAME as SPAWN_POINT_PRODUCTION_EXIT_MODULE,
    SpawnPointProductionExitModuleData,
};
use glam::Mat4;

pub(crate) struct CheckedFactoryError {
    pub(crate) error: generals_sim::GameLogicError,
    pub(crate) committed: Option<(ObjectId, (u64, u64))>,
}

#[cfg(test)]
#[path = "create_destroy_die/incoming_death_owner_tests.rs"]
mod incoming_death_owner_tests;

#[cfg(test)]
#[path = "create_destroy_die/checked_factory_tests.rs"]
mod checked_factory_tests;
#[cfg(test)]
#[path = "create_destroy_die/mine_typed_admission_tests.rs"]
mod mine_typed_admission_tests;
#[cfg(test)]
#[path = "create_destroy_die/assisted_targeting_admission_tests.rs"]
mod assisted_targeting_admission_tests;
mod construction;
mod death;
mod factory_constructor;
mod factory_init;
mod grant_upgrade;
mod spawn_scheduler;
mod spawn_scheduler_open_contain;
mod spawn_scheduler_garrison;

#[derive(Clone, Copy, PartialEq)]
enum FactoryCreationPurpose {
    AtCreation,
    SkirmishStarter { built_structure: bool },
    MapPlacement,
    TerrainBridge,
    Replacement(Mat4),
    SpawnBehavior,
    ProductionExit,
    InstantLineBuild,
    OrdinaryConstruction,
    Reconstruction,
}

/// Zero the continuous-fire ramp state when a template re-seeds base weapons.
fn reset_continuous_fire_state(object: &mut Object) {
    object.continuous_fire_level = 0;
    object.continuous_fire_coast_until_frame = 0;
}

/// The template's admitted SpawnPointProductionExitUpdate bone prefix.
fn authored_template_spawn_point_bone_name(template: &ThingTemplate) -> Option<String> {
    SpawnPointProductionExitModuleData::authored_bone_prefix(
        template.receiving_client_template.as_ref()?.behavior_modules(),
    )
}

/// Resolve pristine source-local C++ Z-up bone transforms from this world's
/// receiving Draw definitions and immutable asset service.
fn query_pristine_local_bones(
    world: &GameLogic,
    parent: &Object,
    assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
    prefix: &str,
    start: i32,
    limit: usize,
    condition_clear: u128,
    condition_set: u128,
) -> Result<Vec<glam::Mat4>, String> {
    if !parent.has_drawable {
        return Ok(Vec::new());
    }
    let assets = assets.ok_or("receiving pristine asset service unavailable")?;
    let name = crate::presentation_frame::current_object_visual_template(parent);
    let drawings = world.templates.get(&name)
        .and_then(|template| template.receiving_draw_models_ref())
        .or_else(|| (name == parent.get_template().name)
            .then(|| parent.get_template().receiving_draw_models_ref()).flatten())
        .ok_or("receiving pristine Draw definitions unavailable")?;
    let local_team = world.local_player_id().and_then(|id| world.get_player(id))
        .map(|player| player.team).filter(|team| *team != Team::Neutral)
        .unwrap_or(Team::USA);
    let first_detected = parent.contained_units().first()
        .and_then(|id| world.host_object(*id)).is_some_and(|object| object.status.detected);
    let hide = parent.building_data.as_ref()
        .is_some_and(|building| building.hide_garrisoned_state)
        && !first_detected && parent.team != local_team;
    let occupancy = world.host_authoritative_occupant_count(parent.id)
        .unwrap_or_else(|| parent.building_data.as_ref()
            .map_or(parent.occupants.len(), |building| building.garrisoned_units.len())
            .min(u16::MAX as usize) as u16);
    let weather = (
        world.weather_state().is_snowy()
            && world.lighting_rules().force_models_to_follow_weather,
        matches!(world.lighting_rules().time_of_day,
            game_engine::common::ini::ini_game_data::TimeOfDay::Night),
    );
    let facts = crate::presentation_frame::object_native_draw_observation(
        parent, world.frame, weather, hide, occupancy,
    );
    let source = crate::assets::pristine_bones::PristineBoneSource {
        drawings,
        condition_bits: (facts.condition_bits & !condition_clear) | condition_set,
        mesh_scale: parent.drawable_instance_scale,
    };
    assets.pristine_bones_for_draws(&source, prefix, start, limit)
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
        parent, Some(assets), &prefix, 1, MAX_SPAWN_POINTS, 0, 0,
    ) {
        Ok(poses) => Some(poses),
        Err(error) => {
            log::error!("SpawnPoint pristine bone query failed: {error}");
            None
        }
    }
}


impl GameLogic {
    /// Source-local pristine bone transforms, in the original Z-up basis.
    pub(crate) fn query_pristine_local_bone_transforms(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        condition_clear: u128,
        condition_set: u128,
    ) -> Result<Vec<glam::Mat4>, String> {
        query_pristine_local_bones(
            self, parent, assets, prefix, start, limit, condition_clear, condition_set,
        )
    }

    /// C++ Object::getSingleLogicalBonePosition and Drawable pristine bone
    /// queries. Empty means a genuine miss (or no Drawable); unavailable
    /// receiving content is an error. The caller chooses whether a miss uses
    /// the original Object pose, as Object.cpp:5997-6003 specifies.
    pub(crate) fn query_pristine_world_bone_poses(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        condition_clear: u128,
        condition_set: u128,
    ) -> Result<Vec<(Vec3, f32)>, String> {
        let transforms = query_pristine_local_bones(
            self, parent, assets, prefix, start, limit, condition_clear, condition_set,
        )?;
        let world = parent.get_transform_matrix();
        Ok(transforms.into_iter().map(|local| {
            // C++ is Z-up; Main is Y-up. Conjugating the full local matrix
            // by the Y/Z basis swap gives these position and first-column
            // vectors. Get_Z_Rotation uses atan2(Row[1][0], Row[0][0]).
            let point = local.w_axis;
            let axis = local.x_axis;
            let position = world.transform_point3(Vec3::new(point.x, point.z, point.y));
            let x_axis = world.transform_vector3(Vec3::new(axis.x, axis.z, axis.y));
            (position, x_axis.z.atan2(x_axis.x))
        }).collect())
    }

    /// Optional gameplay attachments use their caller's fallback when the
    /// receiving Drawable or model has no usable pose for the requested bone.
    pub(in crate::game_logic) fn optional_pristine_world_bone_positions(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        prefix: &str,
        start: i32,
        limit: usize,
        (condition_clear, condition_set): (u128, u128),
    ) -> Option<Vec<Vec3>> {
        let assets = assets?;
        match self.query_pristine_world_bone_poses(
            parent, Some(assets), prefix, start, limit, condition_clear, condition_set,
        ) {
            Ok(poses) => Some(poses.into_iter().map(|(position, _)| position).collect()),
            Err(error) => {
                log::debug!("{}: pristine bone {prefix}: {error}", parent.template_name);
                None
            }
        }
    }

    pub(in crate::game_logic) fn optional_pristine_world_bone_position(
        &self,
        parent: &Object,
        assets: Option<&dyn crate::assets::pristine_bones::PristineBoneAssets>,
        bone: &str,
    ) -> Option<Vec3> {
        if bone.is_empty() {
            return None;
        }
        self.optional_pristine_world_bone_positions(parent, assets, bone, 0, 1, (0, 0))?
            .into_iter()
            .next()
    }

    fn ensure_spawn_point_poses(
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
        spec.first_template().filter(|_| spec.one_shot).map(str::to_owned)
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
                let exit = parent.get_template().production_exit_metadata.filter(|exit| exit.is_supply_center())?;
                Some((exit, parent.get_position(), parent.thing().get_direction_vector(),
                    parent.get_orientation(),
                    parent.building_data.as_ref().and_then(|data| data.rally_point),
                    parent.visual_object_generation))
            })
        else {
            return Ok(());
        };
        let Some(child_birth) = self.host_object(child_id)
            .map(|child| child.visual_object_generation)
        else {
            return Err(generals_sim::GameLogicError::InvalidObject(child_id.0));
        };
        let epoch = self.visual_world_epoch;
        let transform = |point: [f32; 3]| {
            crate::game_logic::host_production_buildable_command_residual::transform_model_exit_offset(
                origin, forward, (point[0], point[1], point[2]),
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
        if self.host_object(child_id).is_some_and(|child| child.has_ai_update_interface()) {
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
    fn spawn_behavior_should_try(obj: &Object, one_shot: bool) -> bool {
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

    pub(crate) fn supported_spawn_behavior_child_template(
        &self,
        parent_template_name: &str,
    ) -> Result<Option<String>, ()> {
        let template =
            if let Some(template) = self.templates.get(parent_template_name) {
                template
            } else {
                let mut matches = self
                    .templates
                    .iter()
                    .filter(|(name, _)| name.eq_ignore_ascii_case(parent_template_name));
                let Some(first) = matches.next() else {
                    return Ok(None);
                };
                if matches.next().is_some() {
                    return Err(());
                }
                first.1
            };
        Ok(Self::authored_spawn_behavior_template(template)
            .and_then(|definition| definition.first_template())
            .map(str::to_owned))
    }

    /// Whether this receiving parent template exits its spawns through an
    /// authored `SpawnPointProductionExitUpdate`, whose occupied spawn-point
    /// slots are part of the saved roster (SpawnPointProductionExitUpdate.cpp).
    pub(crate) fn spawn_behavior_parent_uses_spawn_points(&self, parent_template_name: &str) -> bool {
        let template = self.templates.get(parent_template_name).or_else(|| {
            let mut matches = self
                .templates
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(parent_template_name))
                .map(|(_, template)| template);
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        });
        template.is_some_and(|template| authored_template_spawn_point_bone_name(template).is_some())
    }


    pub(crate) fn is_supported_spawn_behavior_child_template_pair(
        &self,
        parent_template_name: &str,
        child_template_name: &str,
    ) -> Result<bool, ()> {
        let template = if let Some(template) = self.templates.get(parent_template_name) {
            template
        } else {
            let mut matches = self.templates.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case(parent_template_name));
            let Some((_, template)) = matches.next() else { return Ok(false); };
            if matches.next().is_some() { return Err(()); }
            template
        };
        Ok(Self::authored_spawn_behavior_template(template).is_some_and(|spec|
            spec.spawn_templates.iter().any(|name| name.eq_ignore_ascii_case(child_template_name))))
    }

    pub(crate) fn supports_spawn_behavior_child_roster(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object).is_some()
    }

    pub(crate) fn is_supported_spawn_behavior_child(producer: &Object, child: &Object) -> bool {
        let Some(spec) = Self::authored_spawn_behavior_spec(producer) else {
            return false;
        };
        spec.spawn_templates.iter().any(|name| name.eq_ignore_ascii_case(&child.template_name))
    }

    fn authored_spawn_behavior_template(
        template: &ThingTemplate,
    ) -> Option<&std::sync::Arc<SpawnBehaviorDefinition>> {
        template.receiving_client_template.as_ref()?
            .spawn_behavior()
            .filter(|definition| definition.supports_child_roster())
    }

    fn authored_spawn_behavior_spec(
        object: &Object,
    ) -> Option<&std::sync::Arc<SpawnBehaviorDefinition>> {
        Self::authored_spawn_behavior_template(object.get_template())
    }

    /// Exit owners that cannot execute SpawnBehavior's `reserveDoorForExit(NULL, NULL)`.
    fn unsupported_spawn_exit(template: &ThingTemplate) -> Option<&'static str> {
        use crate::game_logic::thing::RallyPointExitOwner;
        match template.rally_point_exit_owner() {
            RallyPointExitOwner::Parking => Some("ParkingPlaceBehavior dereferences the NULL object type"),
            _ => None,
        }
    }

    pub(crate) fn spawn_behavior_orders_slaves(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object)
            .is_some_and(|spec| !spec.slaves_have_free_will)
    }
    pub(crate) fn spawn_behavior_requires_spawner(object: &Object) -> bool {
        Self::authored_spawn_behavior_spec(object)
            .is_some_and(|spec| spec.spawned_require_spawner)
    }


    fn ensure_spawn_behavior_unit_template(&mut self, spawn_template: &str) -> bool {
        // SpawnBehavior::createSpawn uses the configured ThingTemplate as-is;
        // drones and other non-infantry children are valid authored spawns.
        self.templates.contains_key(spawn_template) || self.ensure_host_spawn_template(spawn_template)
    }

    fn create_spawn_behavior_child_checked(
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
        if self.host_object(spawned_id).is_some_and(|object| object.is_kind_of(KindOf::Structure)) {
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
        if let Some(parent) = self.host_object_mut(parent_id) {
            if let Some(spec) = Self::resolve_host_spawn_behavior_spec(parent) {
                // SpawnBehavior.cpp:610-628 uses the current template for this
                // birth, then advances the iterator. Only the resolved template
                // is xfered; the iterator itself is constructor state.
                parent.spawn_behavior.template_name = spawn_template.to_owned();
                parent.spawn_behavior.schedule.template_index =
                    (parent.spawn_behavior.schedule.template_index + 1) % spec.spawn_templates.len();
            }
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
            parent.spawn_behavior.remember_child(spawned_id, child_birth.0, slot)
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
    fn snap_spawn_point_to_terrain(&self, mut pos: Vec3, layer: u8) -> Vec3 {
        pos.y = self.terrain_height_at(pos)
            .map(|height| self.pathfinding_system.grid.layer_height_clipped(pos, layer, height))
            .unwrap_or(0.0);
        pos
    }

    /// C++ revalidates the occupants during reservation, before reporting availability.
    fn reserve_spawn_point_exit(&mut self, parent_id: ObjectId) -> bool {
        let Some(parent) = self.host_object(parent_id) else {
            return false;
        };
        let occupants = parent.spawn_behavior.spawn_point_exit.occupants();
        let stale = std::array::from_fn(|slot| {
            occupants.get(slot).and_then(Option::as_ref).is_some_and(|&(id, generation)| {
                generation == 0 || !self.host_object(id)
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
    pub(crate) fn apply_spawned_require_spawner_on_die(&mut self, parent_id: ObjectId) -> generals_sim::GameLogicResult<()> {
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
        let Some((children, spec)) = self.host_object(parent_id).map(|parent| {
            (
                parent.spawn_behavior.child_births(),
                Self::resolve_host_spawn_behavior_spec(parent),
            )
        }) else {
            return Ok(());
        };
        if let Some(spec) = spec.as_ref() {
            // SpawnBehavior::onDie applies its own DieMux before either roster
            // pass (SpawnBehavior.cpp:118-126). Main object_status_mask_for_queries
            // is the same full C++ status projection used by the other die modules.
            let status = self.host_object(parent_id).map_or(0, |parent| parent.object_status_mask_for_queries());
            let veterancy = self.host_object(parent_id).map_or(crate::game_logic::VeterancyLevel::Rookie, |parent| parent.experience.level);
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
            if self.visual_world_epoch != epoch { return Ok(()); }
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
            if self.visual_world_epoch != epoch { return Ok(()); }
            let live_child = self.host_object(child_id).is_some_and(|child| {
                birth != 0 && birth == child.visual_object_generation && !child.status.effectively_dead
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

    /// Create a new object for an unambiguous faction owner.  Callers that
    /// know the controlling player (map records, commands, and producers)
    /// must use `create_object_for_player` instead.
    pub fn create_object(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.with_own_services_mut(|this| {
            let owner_player_id = this.unique_player_id_for_team(team);
            let id = this.create_object_with_owner(
                template_name,
                team,
                owner_player_id,
                position,
                FactoryCreationPurpose::AtCreation,
            )?;
            this.apply_cash_bounty_on_object_created(id);
            Some(id)
        })
    }

    pub(crate) fn create_object_with_script_effects(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_with_script_effects_checked(
            template_name,
            team,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_with_script_effects_checked(
        &mut self,
        template_name: &str,
        team: Team,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let owner_player_id = this.unique_player_id_for_team(team);
            let Some(id) = this.create_object_with_initial_team_and_ui_checked(
                template_name,
                team,
                owner_player_id,
                position,
                FactoryCreationPurpose::AtCreation,
                None,
                interpreter,
                ui,
            )?
            else {
                return Ok(None);
            };
            this.apply_cash_bounty_on_object_created(id);
            Ok(Some(id))
        })
    }

    /// RailroadBehavior creates each authored carriage on the locomotive's exact Team.
    pub(in crate::game_logic) fn create_railroad_carriage(
        &mut self,
        template: &str,
        locomotive: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let locomotive = self.objects.lookup(&locomotive)?;
        let faction = locomotive.team;
        let controller = locomotive.owner_player_id;
        let team_name = locomotive.team_instance_name.clone();
        let initial_team = locomotive.team_instance_id.map(|id| (team_name.as_str(), id, true));
        self.create_object_with_initial_team_and_ui_checked(
            template,
            faction,
            controller,
            Vec3::ZERO,
            FactoryCreationPurpose::AtCreation,
            initial_team,
            None,
            effects,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    /// TerrainLogic.cpp creates the neutral GenericBridge through ThingFactory,
    /// then the bridge constructor applies the marker, orientation and layer.
    pub(in crate::game_logic) fn create_terrain_bridge_actor(
        &mut self,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        const TEMPLATE: &str = "GenericBridge";
        // Receiving content resolves its authored ThingFactory entry. In a
        // standalone host, require an already admitted template.
        if self.receiving_module_content.is_none()
            && !self.templates.keys().any(|name| name.eq_ignore_ascii_case(TEMPLATE))
        {
            return Ok(None);
        }
        self.create_object_with_initial_team_and_ui_checked(
            TEMPLATE,
            Team::Neutral,
            None,
            position,
            FactoryCreationPurpose::TerrainBridge,
            None,
            None,
            effects,
        )
    }

    /// Create an object for a specific controlling player while retaining the
    /// player's faction in `team` for INI/template and visual selection.
    pub fn create_object_for_player(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.with_own_services_mut(|this| {
            this.create_object_for_player_with_effects(
                template_name,
                owner_player_id,
                position,
                None,
                &mut Default::default(),
            )
        })
    }

    pub(crate) fn create_object_for_player_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_for_player_with_effects_checked(
            template_name,
            owner_player_id,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_for_player_with_effects_checked(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_for_player_with_purpose(
            template_name, owner_player_id, position, FactoryCreationPurpose::AtCreation, interpreter, ui,
        )
    }

    pub(in crate::game_logic) fn create_skirmish_starter(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        built_structure: bool,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_for_player_with_purpose(
            template_name,
            owner_player_id,
            position,
            FactoryCreationPurpose::SkirmishStarter { built_structure },
            None,
            ui,
        )
    }

    /// GameLogic.cpp placeNetworkBuildingsForPlayer invokes the Player
    /// notification even at frame zero. A starting yard records construction
    /// spending without charging the player's starting cash.
    fn score_skirmish_starter(&mut self, owner: u32, id: ObjectId, built_structure: bool) {
        let Some(object) = self.host_object(id) else {
            return;
        };
        let name = object.template_name.clone();
        let kind = super::super::score_kind_of(object.get_template());
        let cost = built_structure.then(|| {
            self.modified_build_cost_supplies(owner, &name, object.thing().template.build_cost.supplies)
        });
        let scoring_enabled = self.is_scoring_enabled();
        let Some(player) = self.players.get_mut(&owner) else {
            return;
        };
        if scoring_enabled {
            player.statistics.record_built(&name, &kind);
        }
        if let Some(cost) = cost {
            player.record_resources_spent(cost);
        }
    }

    fn create_object_for_player_with_purpose(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.with_own_services_mut(|this| {
            let Some(player) = this.players.get(&owner_player_id) else {
                return Ok(None);
            };
            let team = player.team;
            if team == Team::Neutral {
                return Ok(None);
            }
            let Some(id) = this.create_object_with_initial_team_and_ui_checked(
                template_name,
                team,
                Some(owner_player_id),
                position,
                purpose,
                None,
                interpreter,
                ui,
            )?
            else {
                return Ok(None);
            };
            this.apply_cash_bounty_on_object_created(id);
            if let FactoryCreationPurpose::SkirmishStarter { built_structure } = purpose {
                this.score_skirmish_starter(owner_player_id, id, built_structure);
            }
            Ok(Some(id))
        })
    }

    /// Weapon.cpp creates a projectile on the firing controller's default
    /// Team, including the reserved neutral Player. The generic production
    /// helper above intentionally rejects neutral construction.
    pub(crate) fn create_projectile_for_controller_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(team) = self.players.get(&owner_player_id).map(|player| player.team) else {
            return Ok(None);
        };
        // This is a weapon spawn, not map-object ingestion. Materialize an
        // admitted projectile before the factory's map skip-list check so a
        // valid projectile name on that list remains spawnable.
        if self.receiving_module_content.is_some()
            && !self.ensure_host_spawn_template(template_name)
        {
            return Ok(None);
        }
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            Some(owner_player_id),
            position,
            FactoryCreationPurpose::AtCreation,
            None,
            None,
            ui,
        )? else {
            return Ok(None);
        };
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    /// Create a weapon projectile with the same birth checks as other factory
    /// callers; callbacks may retire or replace the object before returning.
    pub(crate) fn create_projectile_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        team_identity: Option<u32>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        if self.receiving_module_content.is_some()
            && !self.ensure_host_spawn_template(template_name)
        {
            return Ok(None);
        }
        let team_name = if let Some(identity) = team_identity {
            let factory = self.team_factory.lock().map_err(|error| CheckedFactoryError {
                error: generals_sim::GameLogicError::Threading(error.to_string()),
                committed: None,
            })?;
            let selected = factory.instances().find_by_id(identity).ok_or_else(|| CheckedFactoryError {
                error: generals_sim::GameLogicError::Configuration(
                    "projectile's captured Team identity is missing".into(),
                ),
                committed: None,
            })?;
            let selected = selected.read().map_err(|error| CheckedFactoryError {
                error: generals_sim::GameLogicError::Threading(error.to_string()),
                committed: None,
            })?;
            Some(selected.get_name().as_str().to_owned())
        } else {
            None
        };
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name, team, owner_player_id, position,
            FactoryCreationPurpose::AtCreation,
            team_identity.zip(team_name.as_deref()).map(|(id, name)| (name, id, true)),
            None, ui, Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

    /// C++ BuildAssistant::buildObjectNow's instant structure arm. Command
    /// admission owns capability/prerequisites; the factory preserves initial
    /// UNDER_CONSTRUCTION through onCreate without creating a dozer scaffold.
    pub(crate) fn create_instant_line_build_object_for_player(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: ObjectId,
    ) -> Option<ObjectId> {
        self.create_instant_line_build_object_for_player_with_effects(
            template_name,
            owner_player_id,
            position,
            orientation,
            producer_id,
            &mut Default::default(),
        )
        .expect("instant line build completion must finish")
    }

    pub(crate) fn create_instant_line_build_object_for_player_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: ObjectId,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        if self.players.get(&owner_player_id).is_none_or(Player::is_reserved_neutral) {
            return Ok(None);
        }
        let Some(producer) = self.objects.get(&producer_id) else {
            return Ok(None);
        };
        if !producer.is_alive()
            || self.player_owner_for_host_object(producer) != Some(owner_player_id)
        {
            return Ok(None);
        }
        self.create_prepared_instant_structure_with_effects(
            template_name,
            owner_player_id,
            position,
            orientation,
            Some(producer_id),
            ui,
        )
    }

    /// The structure arm of BuildAssistant::buildObjectNow after clearance.
    /// A campaign InitiallyBuilt placement has no constructor Object.
    pub(in crate::game_logic) fn create_prepared_instant_structure_with_effects(
        &mut self,
        template_name: &str,
        owner_player_id: u32,
        position: Vec3,
        orientation: f32,
        producer_id: Option<ObjectId>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(player) = self.players.get(&owner_player_id) else {
            return Ok(None);
        };
        if player.is_reserved_neutral() {
            return Ok(None);
        }
        let team = player.team;
        // This structure seam does not pretend to implement the original
        // non-structure arm's Player::onUnitCreated / VoiceCreated policy.
        if !self.ensure_host_spawn_template(template_name)
            || !self
                .templates
                .get(template_name)
                .is_some_and(|template| template.is_kind_of(KindOf::Structure))
        {
            return Ok(None);
        }
        // CPP newObject invokes onCreate before BuildAssistant installs the
        // producer and requested terrain pose. Keep the factory's initial pose.
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            Some(owner_player_id),
            Vec3::ZERO,
            FactoryCreationPurpose::InstantLineBuild,
            None,
            None,
            ui,
        )? else {
            return Ok(None);
        };
        let mut ground_position = position;
        ground_position.y = self.raw_terrain_ground_height_at(position);
        let Some(object) = self.objects.get_mut(&id) else {
            return Ok(None);
        };
        let birth = std::sync::Arc::downgrade(&object.visual_draw_identity_token);
        object.producer_id = producer_id;
        if !self.set_owned_object_position_with_effects(id, ground_position, self.frame, ui)
            || !self.object_birth_matches(id, &birth)
        {
            return Ok(None);
        }
        {
            let Some(object) = self.objects.get_mut(&id) else {
                return Ok(None);
            };
            object.set_orientation_with_partition_owner(orientation, &mut self.partition_manager);
        }
        self.movement_events.record(
            self.frame,
            id,
            Some([ground_position.x, ground_position.y, ground_position.z]),
        );
        self.block_structure_object_path(id);
        if let Some(object) = self.objects.get(&id) {
            if object.is_kind_of(KindOf::WalkOnTopOfWall) {
                let wall_height = self.pathfind_ai_rules().wall_height;
                self.pathfinding_system
                    .add_wall_piece_from_object(object, wall_height);
            }
        }
        // Player's completion policy precedes CreateModule::onBuildComplete.
        // Neither operation is the ordinary Dozer completion notification.
        self.complete_owned_structure_player_with_effects(id, owner_player_id, false, None, ui)?;
        if !self.object_birth_matches(id, &birth) {
            return Ok(None);
        }
        if producer_id.is_some() {
            self.apply_create_modules_on_build_complete_with_effects(id, None, ui);
        } else {
            self.apply_create_modules_on_build_complete_with_effects_checked(id, None, ui)?;
        }
        if !self.object_birth_matches(id, &birth) {
            return Ok(None);
        }
        if let Some(object) = self.objects.get_mut(&id) {
            object.stamp_partition_value_threat_with_partition_owner(&mut self.partition_manager);
        }
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    /// Create through a player-aware path when a caller has exact provenance,
    /// otherwise retain the legacy faction-only creation behavior.  This is a
    /// small boundary helper for systems whose old payloads carried `Team`
    /// while newer producer/map paths also carry the controlling player.
    pub(crate) fn create_object_for_owner_or_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.create_object_for_owner_or_team_with_effects(
            template_name,
            team,
            owner_player_id,
            position,
            None,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_object_for_owner_or_team_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_for_owner_or_team_with_effects_checked(
            template_name,
            team,
            owner_player_id,
            position,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_for_owner_or_team_with_effects_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        match owner_player_id {
            Some(owner) => self.create_object_for_player_with_effects_checked(
                template_name,
                owner,
                position,
                interpreter,
                ui,
            ),
            None => self.create_object_with_script_effects_checked(
                template_name,
                team,
                position,
                interpreter,
                ui,
            ),
        }
    }

    /// The OCL spawn path needs the exact admitted object's identity because
    /// its factory callbacks can reenter and replace an object at the same ID.
    pub(crate) fn create_object_for_owner_or_team_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        self.create_object_for_owner_or_team_with_birth_and_purpose_checked(
            template_name, team, owner_player_id, position, FactoryCreationPurpose::AtCreation, interpreter, ui,
        )
    }

    fn create_object_for_owner_or_team_with_birth_and_purpose_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let (team, owner_player_id) = match owner_player_id {
            Some(owner) => {
                let Some(player) = self.players.get(&owner) else {
                    return Ok(None);
                };
                if player.team == Team::Neutral {
                    return Ok(None);
                }
                (player.team, Some(owner))
            }
            None => (team, self.unique_player_id_for_team(team)),
        };
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            None,
            interpreter,
            ui,
            Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

    fn complete_birth_checked_creation(
        &mut self,
        creation: generals_sim::GameLogicResult<Option<ObjectId>>,
        birth: Option<(ObjectId, (u64, u64))>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let id = match creation {
            Ok(Some(id)) => id,
            Ok(None) => return Ok(None),
            Err(error) => {
                return Err(CheckedFactoryError {
                    error,
                    committed: birth,
                });
            }
        };
        let Some((birth_id, birth)) = birth else {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: None,
            });
        };
        if birth_id != id
            || !self.spawn_identity_matches(id, birth.0, birth.1)
        {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: Some((birth_id, birth)),
            });
        }
        self.apply_cash_bounty_on_object_created(id);
        if !self.spawn_identity_matches(id, birth.0, birth.1) {
            return Err(CheckedFactoryError {
                error: generals_sim::GameLogicError::InvalidObject(id.0),
                committed: Some((id, birth)),
            });
        }
        Ok(Some((id, birth)))
    }

    /// Create through the receiving world's factory while retaining the
    /// caller's exact Team instance. C++ ThingFactory::newObject(thing, Team*)
    /// carries more identity than a faction plus controlling player.
    pub(crate) fn create_object_for_exact_team_with_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        team_name: &str,
        team_identity: u32,
        position: Vec3,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Result<Option<(ObjectId, (u64, u64))>, CheckedFactoryError> {
        let mut birth = None;
        let creation = self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            FactoryCreationPurpose::AtCreation,
            Some((team_name, team_identity, true)),
            interpreter,
            ui,
            Some(&mut birth),
        );
        self.complete_birth_checked_creation(creation, birth)
    }

    /// ProductionUpdate calls onCreate at allocation, but onBuildComplete
    /// only after exit and Player::onUnitCreated (CPP:798-825). Map/script
    /// creation retains its immediate completion behavior.
    pub(crate) fn create_production_object_for_owner_or_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
    ) -> Option<ObjectId> {
        self.create_production_object_for_owner_or_team_with_effects(
            template_name,
            team,
            owner_player_id,
            position,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_production_object_for_owner_or_team_with_effects(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        let owner = owner_player_id.or_else(|| self.unique_player_id_for_team(team));
        let id = self.create_object_with_initial_team_and_ui(
            template_name,
            team,
            owner,
            position,
            FactoryCreationPurpose::ProductionExit,
            None,
            None,
            ui,
        )?;
        self.apply_cash_bounty_on_object_created(id);
        Some(id)
    }

    /// Bind `template_name` to an already-loaded host ThingTemplate.
    ///
    /// C++ `ThingFactory` is filled once in `GameEngine::init`. The host catalog
    /// (`self.templates` plus AssetManager object definitions loaded at boot)
    /// is the equivalent already-loaded set. Never call
    /// `TheThingFactory::find_template` here: that helper lazy-inits every
    /// Object INI (14s+ on Lone Eagle).
    pub(crate) fn ensure_host_spawn_template(&mut self, template_name: &str) -> bool {
        // The production receiving route resolves only its admitted content.
        // Global asset aliases/pending overrides are compatibility adapters.
        if let Some(content) = &self.receiving_module_content {
            let Some(plan) = content.admitted_template(template_name) else {
                return false;
            };
            let Some(definition) = self
                .receiving_object_definitions
                .as_ref()
                .and_then(|definitions| definitions.get(template_name))
                .cloned()
            else {
                log::error!("Receiving Object '{template_name}' has no host definition projection");
                return false;
            };
            if let Some(template) = self.templates.get_mut(template_name).filter(|template| {
                template
                    .receiving_object_definition
                    .as_ref()
                    .is_some_and(|existing| std::sync::Arc::ptr_eq(existing, &definition))
            }) {
                template.install_receiving_client_plan(plan);
                return true;
            }
            let mut template = match Self::build_template_from_object_definition_with_receiving(
                template_name,
                &definition,
                definition.get_primary_texture(),
                Some(content),
                self.locomotor_definitions.receiving(),
            ) {
                Ok(template) => template,
                Err(error) => {
                    log::error!("Receiving Object '{template_name}' is invalid: {error}");
                    return false;
                }
            };
            template.receiving_object_definition = Some(definition);
            template.receiving_client_template =
                Some(crate::game_logic::thing::ReceivingClientTemplate::new(plan));
            self.templates.insert(template_name.to_owned(), template);
            self.unresolved_spawn_templates.remove(template_name);
            return true;
        }
        if self.templates.contains_key(template_name) {
            self.apply_pending_leftover_object_override(template_name);
            return true;
        }
        if let Some(canonical) = self
            .templates
            .keys()
            .find(|name| name.eq_ignore_ascii_case(template_name))
            .cloned()
        {
            if let Some(template) = self.templates.get(&canonical).cloned() {
                self.templates.insert(template_name.to_string(), template);
                self.apply_pending_leftover_object_override(template_name);
                return true;
            }
        }
        if self.unresolved_spawn_templates.contains(template_name) {
            return false;
        }

        let mut injected = false;
        let application_assets = self.application_assets();
        let should_spawn_fallback = Self::should_spawn_fallback_template(template_name);

        if let Some(template) = application_assets.as_deref().and_then(|assets| Self::build_template_from_asset_definition_with_assets(assets, template_name)) {
            let missing_model = template
                .model_name
                .as_deref()
                .filter(|model| !Self::is_model_asset_available(application_assets.as_deref(), model))
                .map(|model| model.to_string());

            if missing_model.is_none() || should_spawn_fallback {
                self.templates.insert(template_name.to_string(), template);
                injected = true;
                log::debug!(
                    "Synthesized template for '{}' from WW3D object definitions",
                    template_name
                );
            } else if let Some(model) = missing_model {
                log::debug!(
                    "Falling back for decorative map object template '{}' after unavailable definition model '{}'",
                    template_name,
                    model
                );
            }
        }

        if !injected {
            if let Some(fallback_template) = Self::build_visual_fallback_template(application_assets.as_deref(), template_name) {
                let model_name = fallback_template
                    .model_name
                    .clone()
                    .unwrap_or_else(|| template_name.to_string());
                self.templates
                    .insert(template_name.to_string(), fallback_template);
                if should_spawn_fallback {
                    log::warn!(
                        "Injected fallback template for unresolved object '{}' using model '{}'",
                        template_name,
                        model_name
                    );
                } else {
                    log::debug!(
                        "Injected visual-only fallback template for decorative object '{}' using model '{}'",
                        template_name,
                        model_name
                    );
                }
                injected = true;
            }
        }

        if injected {
            self.apply_pending_leftover_object_override(template_name);
            self.unresolved_spawn_templates.remove(template_name);
            true
        } else {
            self.unresolved_spawn_templates
                .insert(template_name.to_string());
            false
        }
    }

    fn create_object_with_owner(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
    ) -> Option<ObjectId> {
        self.create_object_with_initial_team(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            None,
            None,
        )
    }

    /// ScriptActions952 passes the exact resident team into newObject before onCreate.
    pub(crate) fn create_object_on_exact_script_team(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> Option<ObjectId> {
        self.create_object_on_exact_script_team_with_effects(
            template,
            controller,
            team_name,
            team_id,
            position,
            activate,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_object_on_exact_script_team_with_effects(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_on_exact_script_team_with_effects_checked(
            template,
            controller,
            team_name,
            team_id,
            position,
            activate,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    pub(crate) fn create_object_on_exact_script_team_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        activate: bool,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            position,
            (team_name, team_id, activate),
            FactoryCreationPurpose::AtCreation,
            interpreter,
            ui,
        )
    }

    pub(in crate::game_logic) fn create_object_for_map_placement_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            position,
            (team_name, team_id, false),
            FactoryCreationPurpose::MapPlacement,
            None,
            effects,
        )
    }

    pub(in crate::game_logic) fn create_replacement_on_exact_team_with_effects_checked(
        &mut self,
        template: &str,
        controller: u32,
        team_name: &str,
        team_id: u32,
        transform: Mat4,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_on_exact_team_with_purpose_checked(
            template,
            controller,
            transform.w_axis.truncate(),
            (team_name, team_id, false),
            FactoryCreationPurpose::Replacement(transform),
            interpreter,
            effects,
        )
    }

    fn create_object_on_exact_team_with_purpose_checked(
        &mut self,
        template: &str,
        controller: u32,
        position: Vec3,
        initial_team: (&str, u32, bool),
        creation_purpose: FactoryCreationPurpose,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(player) = self.players.get(&controller) else {
            return Ok(None);
        };
        let faction = player.team;
        let Some(id) = self.create_object_with_initial_team_and_ui_checked(
            template,
            faction,
            Some(controller),
            position,
            creation_purpose,
            Some(initial_team),
            interpreter,
            ui,
        )?
        else {
            return Ok(None);
        };
        self.apply_cash_bounty_on_object_created(id);
        Ok(Some(id))
    }

    fn create_object_with_initial_team(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) -> Option<ObjectId> {
        self.create_object_with_initial_team_and_ui(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            &mut Default::default(),
        )
    }

    pub(crate) fn create_map_object_with_effects_checked(
        &mut self,
        template: &str,
        team: Team,
        owner: Option<u32>,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        match owner {
            Some(owner) => self.create_object_for_player_with_effects_checked(
                template, owner, position, None, effects,
            ),
            None => self
                .create_object_with_script_effects_checked(template, team, position, None, effects),
        }
    }

    fn create_object_with_initial_team_and_ui(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        self.create_object_with_initial_team_and_ui_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            ui,
        )
        .unwrap_or_else(|error| {
            log::error!("{error}");
            None
        })
    }

    fn create_object_with_initial_team_and_ui_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.create_object_with_initial_team_and_ui_birth_checked(
            template_name,
            team,
            owner_player_id,
            position,
            creation_purpose,
            initial_team,
            interpreter,
            ui,
            None,
        )
    }

    fn create_object_with_initial_team_and_ui_birth_checked(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        birth_out: Option<&mut Option<(ObjectId, (u64, u64))>>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        // Bind World+Main for Object birth (asset manager / squish / NameKey).
        // Nested with outer create_object wraps is fine (same Arc stack).
        self.with_own_services_mut(|this| {
            this.create_object_with_initial_team_and_ui_birth_checked_inner(
                template_name,
                team,
                owner_player_id,
                position,
                creation_purpose,
                initial_team,
                interpreter,
                ui,
                birth_out,
            )
        })
    }

    fn create_object_with_initial_team_and_ui_birth_checked_inner(
        &mut self,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
        position: Vec3,
        creation_purpose: FactoryCreationPurpose,
        initial_team: Option<(&str, u32, bool)>,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        birth_out: Option<&mut Option<(ObjectId, (u64, u64))>>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if owner_player_id.is_some_and(|player_id| {
            self.players.get(&player_id).map(|player| player.team) != Some(team)
        }) {
            return Ok(None);
        }
        // GameLogic.cpp's illegalTemplateNames belongs to its debug spawn-all
        // harness; ordinary creation (OCL, upgrades, scripts) never consults it.
        // Map loading keeps its own filter in map_object_team.

        if !self.ensure_host_spawn_template(template_name) {
            // Do not invent a proxy for an unresolved gameplay or map
            // object.  A visible but wrong faction/condition mesh is
            // less faithful than an explicit unsupported-object miss.
            if Self::should_spawn_fallback_template(template_name) {
                log::warn!(
                    "Skipping unresolved object '{}' because no exact retail W3D is available",
                    template_name
                );
            } else {
                log::debug!(
                    "Skipping unsupported decorative map object template '{}'",
                    template_name
                );
            }
            return Ok(None);
        }

        self.admit_object_client_template(template_name)
            .map_err(|error| {
                generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' receiving template: {error}"
                ))
            })?;

        if let Some(mut template) = self.templates.get(template_name).cloned() {
            if Self::authored_spawn_behavior_template(&template).is_some()
                && let Some(reason) = Self::unsupported_spawn_exit(&template)
            {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}': SpawnBehavior exit unsupported: {reason}"
                )));
            }
            if let Some(source) = &template.receiving_client_template {
                source.validate_turret_slots().map_err(|error| {
                    generals_sim::GameLogicError::Configuration(format!(
                        "Object '{template_name}' turret definition: {error}"
                    ))
                })?;
            }
            if let Some(error) = &template.native_lifecycle_error {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' native lifecycle: {error}"
                )));
            }
            if let Some(error) = &template.body_definition_error {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' Body definition: {error}"
                )));
            }

            if let Some(Err(error)) = &template.structure_topple_definition {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object '{template_name}' structure topple: {error}"
                )));
            }
            if let Some((name, identity, _)) = initial_team {
                let factory = self
                    .team_factory
                    .lock()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
                let selected = factory.instances().find_by_id(identity).ok_or_else(|| {
                    generals_sim::GameLogicError::Configuration(
                        "constructor exact Team identity is missing".into(),
                    )
                })?;
                let selected = selected
                    .read()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
                if selected.get_name().as_str() != name
                    || selected.get_controlling_player_id() != owner_player_id
                {
                    return Err(generals_sim::GameLogicError::Configuration(
                        "constructor exact Team/controller does not match its receiving arguments"
                            .into(),
                    ));
                }
            }
            // C++ Object::setTeam (Object.cpp806-814): semantic creation still
            // succeeds for a dead/observer controller, but its ACTUAL actor joins
            // the receiving neutral default Team. Snapshot field restoration does
            // not call this semantic factory and must not apply this rule.
            let neutral_redirect = owner_player_id
                .map(|owner| self.inactive_controller_neutral_team(owner))
                .transpose()?
                .flatten();
            let (team, owner_player_id, initial_team) = match neutral_redirect.as_ref() {
                Some(neutral) => (
                    neutral.team,
                    Some(neutral.owner),
                    Some((
                        neutral.name.as_str(),
                        neutral.identity,
                        initial_team.is_none_or(|(_, _, activate)| activate),
                    )),
                ),
                None => (team, owner_player_id, initial_team),
            };
            // C++ Object.cpp asks the controlling Player for the exact
            // `ProductionVeterancyLevel` while constructing every Object.
            // Resolve it before moving the ThingTemplate into Object so a
            // selected General's authored per-unit rank is independent of the
            // shared base Team.
            let player_template_veterancy = owner_player_id.and_then(|player_id| {
                self.player_template_production_veterancy(player_id, template_name)
            });
            let is_structure = template.is_kind_of(KindOf::Structure);
            let counts_as_unit = Self::template_counts_as_unit(&template);
            let id = self.allocate_object_id();
            self.validate_host_object_admission(id)?;
            // Instantiate the receiving immutable WeaponSet once, before
            // onCreate. Never replace an admitted local row with an ambient
            // catalog lookup; ordinary unbound templates still resolve here.
            if let Some(catalog) = self.weapon_definitions.as_ref() {
                template.bind_receiving_weapon_sets(catalog);
            }
            let [weapon, secondary_weapon, tertiary_weapon] =
                if let Some(row) = template.instantiate_base_weapon_row(self.frame) {
                    row
                } else {
                    let row = [
                        template.resolve_primary_weapon(self.frame),
                        template.resolve_secondary_weapon(self.frame),
                        template.resolve_tertiary_weapon(self.frame),
                    ];
                    template.bind_selected_weapon_sets(row.clone());
                    row
                };
            let movement_stats = template
                .locomotor_name
                .as_deref()
                .and_then(|name| self.resolve_receiving_movement(name));
            let loco_binding = template
                .locomotor_name
                .as_deref()
                .and_then(|name| self.resolve_receiving_locomotor(name));
            // C++ AIUpdate ctor → chooseLocomotorSet(LOCOMOTORSET_NORMAL)
            // constructs a Locomotor for every member of the set in
            // declaration order (3 logic-stream draws each, AIUpdate.cpp
            // :813-827 → Locomotor.cpp:647-649) before the active pick.
            // Capture the member count/index before `template` moves into
            // the Object.
            let loco_set_member_count = template.locomotor_set_names.len().max(1);
            let loco_set_active_index = if template.locomotor_set_names.is_empty() {
                // Legacy fixture without an authored SET row: the active
                // binding is the set's only member.
                Some(0)
            } else {
                template.locomotor_name.as_deref().and_then(|name| {
                    template
                        .locomotor_set_names
                        .iter()
                        .position(|member| member == name)
                })
            };
            // C++ Object.cpp:160-497 / onObjectCreated: create policy comes
            // from ThingTemplate INI (AutoChooseSources, FireOCLAfterWeaponCooldown).
            // Name residuals below are missing-INI fallbacks only.
            let primary_auto_choose_none = template.primary_auto_choose_none;
            let partition_cash = template.build_cost.supplies;
            let partition_threat = u32::from(template.get_threat_value());
            let mut initial_status = ObjectStatus::default();
            if matches!(
                creation_purpose,
                FactoryCreationPurpose::OrdinaryConstruction
                    | FactoryCreationPurpose::Reconstruction
            ) || (creation_purpose == FactoryCreationPurpose::InstantLineBuild && is_structure)
            {
                initial_status.under_construction = true;
            }
            initial_status.reconstructing =
                creation_purpose == FactoryCreationPurpose::Reconstruction;
            if let Some(catalog) = &self.armor_definitions {
                template.armor_definitions = Some(std::sync::Arc::clone(catalog));
            }
            let temporary_weapons =
                self.temporary_weapon_runtime_for_template(&template, self.frame);
            let mut object = Object::new_with_initial_status_and_temporary_weapons(
                template,
                id,
                team,
                self.frame,
                initial_status,
                temporary_weapons,
                self.body_damage_policy(),
            );
            object.bind_native_lifecycle(
                self.frame,
                &self.logic_random,
                self.native_hulk_max_lifetime_override,
                self.weapon_definitions.as_ref(),
            );
            object.bind_physics_rules(
                self.physics_definitions.effective,
                self.physics_definitions.base.gravity,
            );
            object.owner_player_id = owner_player_id;
            if let Some((team_name, team_id, _)) = initial_team {
                object.team_instance_name = team_name.to_owned();
                object.team_instance_id = Some(team_id);
            }
            if object.team_instance_name.is_empty() {
                object.team_instance_name =
                    self.default_host_team_instance_name(owner_player_id, team);
            }
            object.partition_cash_value = partition_cash;
            object.partition_threat_value = partition_threat;
            let starts_under_construction = object.status.under_construction;

            // Primary weapon from template when defined; kind-based fallback only as last resort.
            if let Some(weapon) = weapon {
                object.weapon = Some(weapon);
            }
            // Secondary slot: fail-closed (only when template names/stats resolve).
            if let Some(secondary) = secondary_weapon {
                object.secondary_weapon = Some(secondary);
            }
            // Tertiary is a separate WeaponSet storage slot.  Conditional
            // templates may strip/rebind it below (for example Comanche pods),
            // but it must never overwrite SECONDARY on creation.
            if let Some(tertiary) = tertiary_weapon {
                object.tertiary_weapon = Some(tertiary);
            }

            // Strategy Center: AutoChooseSources=PRIMARY NONE is on the
            // template when Object INI loaded (C++ FactionBuilding.ini:6970).
            // resolve_primary_weapon already refuses kind-based Weapon::default.
            // Missing-INI fallback: hand-built FS_STRATEGY_CENTER fixtures
            // still strip the kind-default so Bombardment can re-equip.
            if !primary_auto_choose_none
                && (crate::game_logic::host_strategy_center::is_strategy_center_template(
                    template_name,
                ) || object.is_kind_of(KindOf::FSStrategyCenter))
            {
                use crate::game_logic::host_strategy_center::STRATEGY_CENTER_GUN_DAMAGE;
                let is_gun = object.weapon.as_ref().is_some_and(|w| {
                    (w.damage - STRATEGY_CENTER_GUN_DAMAGE).abs() < 0.001
                        && (w.range - 400.0).abs() < 0.001
                });
                if !is_gun {
                    object.weapon = None;
                    object.secondary_weapon = None;
                }
            }

            // Quad Cannon: Weapon.ini AntiGround/AntiAirborne already flow
            // through weapon_from_store. Force masks only when the store
            // left C++ defaults (missing-INI / unparsed anti-mask).
            if object.authors_quad_cannon_gun() {
                let store_missed_masks = object.weapon.as_ref().is_some_and(|w| w.can_target_air)
                    || object
                        .secondary_weapon
                        .as_ref()
                        .is_some_and(|w| w.can_target_ground);
                if store_missed_masks {
                    if let Some(w) = object.weapon.as_mut() {
                        w.can_target_ground = true;
                        w.can_target_air = false;
                    }
                    if let Some(w) = object.secondary_weapon.as_mut() {
                        w.can_target_air = true;
                        w.can_target_ground = false;
                    }
                }
            }

            // Locomotor catalog → host Movement + braking/wander/damaged.
            // Fail-closed: only when template sets locomotor_name and store resolves.
            if let Some(binding) = loco_binding {
                crate::game_logic::locomotor_bootstrap::apply_host_locomotor_facts(
                    &mut object,
                    &binding,
                );
                crate::game_logic::locomotor_bootstrap::seed_locomotor_set_wander_phase(
                    &mut object,
                    loco_set_member_count,
                    loco_set_active_index.map(|index| (index, binding.wander_length_factor)),
                );
            } else if let Some(stats) = movement_stats {
                object.movement.max_speed = stats.max_speed;
                object.movement.acceleration = stats.acceleration;
                object.movement.turn_rate = stats.turn_rate;
            }
            if crate::game_logic::host_angry_mob::is_angry_mob_nexus_template(template_name) {
                object.template_mut().add_kind_of(KindOf::Selectable);
                object.template_mut().add_kind_of(KindOf::Infantry);
                object.template_mut().add_kind_of(KindOf::Attackable);
                object.template_mut().add_kind_of(KindOf::MobNexus);
                let need_loco = object.movement.max_speed
                    < crate::game_logic::host_angry_mob::ANGRY_MOB_LOCOMOTOR_SPEED - 0.01;
                if need_loco {
                    if let Some(binding) = self.resolve_receiving_locomotor(
                        crate::game_logic::locomotor_bootstrap::ANGRY_MOB_NEXUS_LOCOMOTOR,
                    ) {
                        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(
                            &mut object,
                            &binding,
                        );
                    } else {
                        object.movement.max_speed =
                            crate::game_logic::host_angry_mob::ANGRY_MOB_LOCOMOTOR_SPEED;
                        object.movement.acceleration = 100.0;
                        object.movement.turn_rate = 500.0_f32.to_radians();
                    }
                }
            }

            // Typed admission: a captured Object's declared mine module selects
            // and parameterizes the runtime (MinefieldBehavior.cpp:59-112 /
            // DemoTrapUpdate.cpp:46-87 / StickyBombUpdate.cpp:29-42 only
            // construct when authored).
            object.mine_data = object
                .thing()
                .template
                .receiving_object_definition
                .as_ref()
                .and_then(|definition| {
                    crate::game_logic::host_mines::admitted_data_for_modules(
                        &definition.behavior_modules,
                        self.frame,
                    )
                });

            // Host residual: GLA Battle Bus TransportContain Slots=8 + passenger fire.
            if crate::game_logic::host_battle_bus::is_battle_bus_template(template_name) {
                object.install_battle_bus_transport();
            }
            // C++ HighlanderBody.cpp:33-34 is the authored Body module only
            // (hq-2qedt combat4); no template-name peel.
            let highlander = object
                .thing()
                .template
                .receiving_object_definition
                .as_ref()
                .is_some_and(|definition| {
                    definition.behavior_modules.iter().any(|module| {
                        module.class_name.eq_ignore_ascii_case("HighlanderBody")
                    })
                });
            if highlander {
                object.install_highlander_body();
            }
            object.install_deploy_style_if_needed();
            if let Some(data) = object.get_template().slaved_update_metadata.as_ref() {
                let repairs = data.repair_rate > 0.0;
                object.slaved_update = Some(Default::default());
                if repairs {
                    object.model_condition_bits |=
                        game_engine::common::model_condition::ModelConditionFlags::PACKING.bits();
                }
            }
            object.install_tensile_formation_if_needed();
            if object.has_tensile_formation() {
                self.tensile_formation_reg.record_install();
            }
            object.install_fire_spread_if_needed();
            object.install_base_regenerate_if_needed();
            if object.base_regenerate.is_some() {
                self.base_regenerate_reg.record_install();
            }
            object.install_default_auto_heal_if_needed();
            object.install_animation_steering_if_needed();
            if object.animation_steering.is_some() {
                self.animation_steering_reg.record_install();
            }
            object.install_authored_float_update();
            if object.float_update.is_some() {
                self.float_update_reg.record_install();
            }
            object.install_authored_prone_update();
            if object.prone_update.is_some() {
                self.prone_update_reg.record_install();
            }
            object.install_radius_decal_update_if_needed();
            if object.radius_decal_update.is_some() {
                self.radius_decal_update_reg.record_install();
            }
            object.install_spectre_gunship_deployment_if_needed();
            if object.spectre_gunship_deployment.is_some() {
                self.spectre_gunship_deployment_reg.record_install();
            }
            object.install_smart_bomb_target_homing_if_needed();
            if object.smart_bomb_target_homing.is_some() {
                self.smart_bomb_target_homing_reg.record_install();
            }
            // C++ ModuleFactory binds UpgradeDie from the Object's authored
            // module data (UpgradeDieModuleData::m_upgradeName); no name sniff.
            let authored_upgrade_die = object
                .thing()
                .template
                .native_die_declarations
                .as_deref()
                .and_then(|declarations| {
                    declarations.iter().find_map(|declaration| match &declaration.kind {
                        crate::game_logic::native_die_definition::NativeDieKind::Upgrade {
                            upgrade_to_remove,
                        } => Some(upgrade_to_remove.clone()),
                        _ => None,
                    })
                });
            if let Some(up) = authored_upgrade_die {
                object.install_upgrade_die(up);
            }

            // Host residual: GLA Technical TransportContain Slots=5 (infantry passengers).
            // PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet), not a template-name peel (hq-2qedt.143).
            // Fail-closed: not chassis reskin / PassengersAllowedToFire.
            if crate::game_logic::host_technical::is_technical_template(template_name) {
                object.install_technical_transport();
            }

            // China Battlemaster PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet), not a template-name peel (hq-2qedt.144).
            // Uranium/horde/nationalism stay on refresh_battlemaster_weapon.

            // GLA Marauder PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet), not a template-name peel (hq-2qedt.145).


            // C++ StealthDetectorUpdate is an authored module: every template
            // declaring it detects with its own data (StealthDetectorUpdate.cpp).
            object.install_authored_stealth_detector();
            // C++ StealthUpdate is an authored module too: its constructor
            // arms StealthDelay and InnateStealth CAN_STEALTH (StealthUpdate.cpp:107-147).
            object.construct_stealth_update(self.frame, &mut self.session_view.client_random);

            // C++ TunnelContain: entrances share the player's TunnelTracker whose
            // capacity is GameData MaxTunnelCapacity (TunnelTracker.cpp:81-84).
            if object.thing().template.contain_module.kind.is_tunnel_contain() {
                let capacity = usize::try_from(self.tunnel_network.capacity()).unwrap_or(0);
                object.install_tunnel_network_residual(capacity);
            }

            if object.thing().template.contain_module.kind.is_cave_contain() {
                let cave_index = object.thing().template.contain_module.cave_index;
                let capacity = usize::try_from(self.cave_system.capacity()).unwrap_or(0);
                object.install_cave_contain_residual(cave_index, capacity);
            }

            // Host residual: AirF Combat Chinook TransportContain Slots=8 + passenger fire.
            // Regular AmericaVehicleChinook: same slots + ChinookAI, no passenger fire.
            if crate::game_logic::host_combat_chinook::is_authored_combat_chinook(
                &object.thing().template,
            ) {
                object.install_combat_chinook_transport(self.frame);
            } else if crate::game_logic::host_combat_chinook::is_chinook_hull_template(
                template_name,
            ) {
                object.install_chinook_transport();
            }

            // Host residual: China Listening Outpost detect 300 + transport Slots=2 +
            // InnateStealth + ArmedRiders dummy. Fail-closed: not IR FX / multi-door.
            let is_listening_outpost_spawn =
                crate::game_logic::host_listening_outpost::is_listening_outpost_template(
                    template_name,
                );
            if is_listening_outpost_spawn {
                object.install_listening_outpost_transport(self.frame);
            }

            // Host residual: China Troop Crawler TransportContain Slots=8 +
            // StealthDetector (VisionRange 175) + TroopCrawlerAssault DEPLOY.
            // Fail-closed: not multi-exit-path / HealthRegen / wounded retrieve.
            let is_troop_crawler_spawn =
                crate::game_logic::host_troop_crawler::is_troop_crawler_template(template_name);
            if is_troop_crawler_spawn {
                object.install_troop_crawler_transport();
                // PRIMARY binds from the authored WeaponSet above (C++
                // WeaponSet::updateWeaponSet from ThingTemplate), not a
                // template-name host table (hq-2qedt.141).
                // VisionRange residual (175) for effective_detection_range fallback.
                object.template_mut().sight_range = object
                    .thing()
                    .template
                    .sight_range
                    .max(crate::game_logic::host_troop_crawler::TROOP_CRAWLER_VISION_RANGE);
            }


            // Host residual: America Humvee TransportContain Slots=5 + passenger fire.
            // Fail-closed: not multi-exit-path / drone ObjectCreationUpgrade matrix.
            if crate::game_logic::host_humvee::is_humvee_template(template_name) {
                object.install_humvee_transport();
            }
            // Humvee PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet); no create-time name peel (hq-2qedt.140).

            // USA Avenger PRIMARY/SECONDARY bind from the authored WeaponSet
            // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
            // template-name host table (hq-2qedt.138).

            // Patriot PRIMARY/SECONDARY(assist)/TERTIARY(AA) bind from the authored
            // WeaponSet above (C++ WeaponSet::updateWeaponSet), no host override.

            // USA Crusader / Paladin (incl. Lazr_) PRIMARY binds from the
            // authored WeaponSet above (C++ WeaponSet::updateWeaponSet), not a
            // usa_tanks template-name peel (hq-2qedt.104).

            // USA Tomahawk PRIMARY binds from the authored WeaponSet above
            // (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
            // template-name host table (hq-2qedt.102).

            // America Fire Base PRIMARY howitzer binds from the authored
            // WeaponSet above (C++ WeaponSet::updateWeaponSet), not a
            // template-name peel (hq-2qedt.105). SPAWNS_ARE_THE_WEAPONS /
            // garrison HiveStructure matrix stays out of scope.

            // USA Stealth Fighter PRIMARY binds from the authored WeaponSet
            // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
            // template-name host table (hq-2qedt.110).

            // USA Comanche PRIMARY/SECONDARY bind from the authored WeaponSet
            // above (C++ WeaponSet::updateWeaponSet from ThingTemplate), not a
            // template-name host table (hq-2qedt.109).

            // Battle Drone PRIMARY binds from the authored WeaponSet above
            // (C++ WeaponSet::updateWeaponSet), not a template-name peel
            // (hq-2qedt.130).

            // China Red Guard PRIMARY binds from the authored WeaponSet above
            // (C++ WeaponSet::updateWeaponSet), not a template-name peel
            // (hq-2qedt.131).

            // China Tank Hunter PRIMARY binds from the authored WeaponSet above
            // (C++ WeaponSet::updateWeaponSet), not a template-name peel
            // (hq-2qedt.132).

            // Colonel Burton PRIMARY binds from the authored WeaponSet above
            // (C++ WeaponSet::updateWeaponSet), not a template-name peel
            // (hq-2qedt.133). Knife residual stays at fire-time.

            // C++ VeterancyGainCreate.cpp:68-71 — IsPilot companion StartingLevel
            // still goes through ExperienceTracker::setMinVeterancyLevel (trainable
            // gate + onVeterancyLevelChanged health/weaponset). Direct level writes
            // leave HP/weapon at Rookie.
            if let Some(target) = object
                .thing()
                .template
                .veterancy_crate_collide
                .as_ref()
                .and_then(|metadata| metadata.pilot_starting_level())
            {
                if object.is_trainable() {
                    let health_bonus = self.veterancy_health_bonus;
                    self.with_veterancy_feedback_and_locomotors(
                        &mut object,
                        |object, audio, feedback, locomotors| {
                            object.set_min_veterancy_level_with_health_bonus_table(
                                target,
                                &health_bonus,
                                audio,
                                feedback,
                                locomotors,
                            )
                        },
                    );
                }
            }

            if crate::game_logic::host_gla_worker::is_gla_worker_template(template_name)
                && object
                    .thing()
                    .template
                    .receiving_object_definition
                    .is_none()
            {
                object.movement.max_speed =
                    crate::game_logic::host_gla_worker::worker_residual_speed(false);
            }

            // Host residual: USA Missile Defender PRIMARY missile + SECONDARY laser guided.
            // Laser is AutoChooseSources SECONDARY NONE (special-only).
            if crate::game_logic::host_missile_defender::is_missile_defender_template(template_name)
            {
                // PRIMARY binds from the authored WeaponSet above (C++
                // WeaponSet::updateWeaponSet), not a template-name peel (hq-2qedt.146).
                use crate::game_logic::host_missile_defender::missile_defender_laser_guided_weapon;
                object.secondary_weapon = Some(missile_defender_laser_guided_weapon());
                object.template_mut().apply_retail_button_only_auto_choose();
            }


            // Host residual: America Hellfire Drone AutoAcquire + HellfireMissileWeapon.
            // Weapon bound via weapon_bootstrap primary; no extra strip.
            // Auto-fire residual runs from update_combat when idle.

            if let Some(level) = player_template_veterancy {
                let health_bonus = self.veterancy_health_bonus;
                self.with_veterancy_feedback_and_locomotors(
                    &mut object,
                    |object, audio, feedback, locomotors| {
                        object.set_min_veterancy_level_with_health_bonus_table(
                            level,
                            &health_bonus,
                            audio,
                            feedback,
                            locomotors,
                        )
                    },
                );
            }

            // HordeUpdate ctor: UPDATE_SLEEP(GameLogicRandomValue(1, UpdateRate)).
            // The first wake is therefore staggered per object rather than every
            // horde scanning in lockstep on the spawn frame.
            if let Some(rules) = object.thing().template.horde_update.as_ref() {
                let delay = self
                    .logic_random
                    .next_int(1, rules.update_rate_frames.max(1) as i32)
                    .max(1) as u32;
                object.last_horde_refresh_frame = self.frame;
                object.horde_next_wake_frame = self.frame.saturating_add(delay);
                object.horde_wake_initialized = false;
                object.horde_true_member = false;
            }

            object.ensure_transition_damage_fx();
            object.ensure_fx_list_die();
            object.ensure_create_object_die();
            object.ensure_lifetime_update_with_hulk_override(
                self.frame,
                self.native_hulk_max_lifetime_override,
            );
            object.ensure_height_die(self.frame);
            if object.detector.enabled {
                // C++ StealthDetectorUpdate ctor: UPDATE_SLEEP(GameLogicRandomValue(1, rate))
                // so detectors do not IR-ping / scan in lockstep on the spawn frame.
                object.apply_stealth_detector_ctor_stagger(self.frame, &self.logic_random);
            }
            if let Some(data) = object.thing().template.contain_module.parachute.as_ref() {
                // GameLogicRandomValueReal returns immediately for a zero-width
                // interval, so a zero rate does not advance the logic stream.
                let pitch_max = data.pitch_rate_max;
                let roll_max = data.roll_rate_max;
                let pitch = self.logic_random.next_real(-pitch_max, pitch_max);
                let roll = self.logic_random.next_real(-roll_max, roll_max);
                object.parachute_attachments = Some(Default::default());
                object.set_status_parachuting(true);
                object.set_status_parachute_open(false);
                object.status.parachute_start_height = 1e10;
                object.status.parachute_pitch = 0.;
                object.status.parachute_roll = 0.;
                object.status.parachute_pitch_rate = pitch;
                object.status.parachute_roll_rate = roll;
                object.set_drawable_hidden(true);
            }
            let proximity = generals_sim::object::proximity_updates::ObjectProximityUpdates {
                checkpoint: crate::game_logic::host_checkpoint_update::checkpoint_for_template(
                    &object.template_name, object.vision_range,
                ),
                enemy_near: crate::game_logic::host_enemy_near::enemy_near_for_template(
                    &object.template_name, object.vision_range,
                ),
            };
            let receipt = self.begin_host_object_constructor(object)?;
            self.objects.replace_proximity_updates(id, proximity);
            // C++ AIUpdateInterface ctor chooses the NORMAL Locomotor set and
            // its current member before any onCreate callback (AIUpdate.cpp:278).
            self.choose_admitted_ai_locomotor(id);
            // Capture the admitted object's birth before any factory/onCreate
            // callback can synchronously remove it and reuse its numeric ID.
            let birth = (self.objects.get(&id)
                .map(|object| object.visual_object_generation)
                .ok_or(generals_sim::GameLogicError::InvalidObject(id.0))?, self.visual_world_epoch);
            if let Some(birth_out) = birth_out {
                *birth_out = Some((id, birth));
            }
            self.finish_factory_constructor(id, birth, team, owner_player_id, &receipt, interpreter, ui)?;

            // Object.cpp:514 checks the owning Player's flags in the ctor.
            self.update_authored_upgrade_modules_with_effects(
                id, interpreter, ui,
            )?;
            self.verify_factory_birth(id, birth)?;

            // C++ SupplyWarehouseCreate::onCreate residual — StartingBoxes + manager register.
            self.init_supply_warehouse_create(id);

            // C++ GrantUpgradeCreate::onCreate for map-placed / instant-finished
            // objects (ExemptStatus=UNDER_CONSTRUCTION and not constructing).
            self.apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
                id,
                interpreter,
                ui,
            )?;
            self.verify_factory_birth(id, birth)?;

            // C++ VeterancyGainCreate.cpp:63-71 uses the controlling player's
            // science and the receiving object's authored create modules.
            {
                use crate::game_logic::host_unit_training::{
                    normalize_identity, unit_training_level_for_object, veterancy_rank,
                };
                let player = owner_player_id.and_then(|player_id| self.players.get(&player_id));
                let has_controlling_player = player.is_some();
                let sciences: Vec<String> = player
                    .map(|player| player.unlocked_sciences.iter().cloned().collect())
                    .unwrap_or_default();
                let health_bonus = self.veterancy_health_bonus;
                let grant = self
                    .with_object_veterancy_feedback_and_locomotors(
                        id,
                        |obj, audio, feedback, locomotors| {
                            let mut ini_level = None;
                            for module in &obj.thing().template.veterancy_gain_creates {
                                let science_ok = has_controlling_player && match &module.science_required {
                                    None => true,
                                    Some(sci) => sciences
                                        .iter()
                                        .any(|s| normalize_identity(s) == normalize_identity(sci)),
                                };
                                if science_ok && obj.is_trainable() {
                                    let lvl = module.starting_level;
                                    if ini_level
                                        .map(|best| veterancy_rank(lvl) > veterancy_rank(best))
                                        .unwrap_or(true)
                                    {
                                        ini_level = Some(lvl);
                                    }
                                }
                            }
                            if let Some(level) = ini_level {
                                let _ = obj.set_min_veterancy_level_with_health_bonus_table(
                                    level,
                                    &health_bonus,
                                    audio,
                                    feedback,
                                    locomotors,
                                );
                            } else if obj.thing().template.veterancy_gain_creates.is_empty()
                                && obj.is_trainable()
                                && let Some((kind, level)) = unit_training_level_for_object(
                                    template_name,
                                    obj.authored_weapon_name_for_slot(0),
                                    &sciences,
                                )
                            {
                                if obj.set_min_veterancy_level_with_health_bonus_table(
                                    level,
                                    &health_bonus,
                                    audio,
                                    feedback,
                                    locomotors,
                                ) {
                                    return Some(kind);
                                }
                            }
                            None
                        },
                    )
                    .flatten();
                self.verify_factory_birth(id, birth)?;
                if let Some(kind) = grant {
                    self.unit_training.record_grant(kind);
                }
            }

            // CPP ThingFactory317: attach after all Create callbacks, before
            // initObject's synchronous native Drawable announcement. Coverage
            // remains pending until the original partition update phase.
            if let Some(object) = self.objects.get_mut(&id) {
                self.partition_manager.attach_receiving_object(object);
            }
            // ThingFactory registers the completed constructor/onCreate result
            // with partition before Object::initObject announces its Drawable.
            if !starts_under_construction {
                if let Some(object) = self.objects.get_mut(&id) {
                    object.cache_initial_partition_scalar_payload(&self.partition_manager);
                }
            }
            self.admit_factory_drawable_with_effects(id, ui)?;
            self.verify_factory_birth(id, birth)?;
            self.apply_factory_init_bootstrap_upgrades(id, template_name, team, owner_player_id);
            self.verify_factory_birth(id, birth)?;
            self.apply_researched_player_upgrade_residuals_to_object_with_interpreter(
                id, interpreter, ui,
            );
            self.verify_factory_birth(id, birth)?;

            if !starts_under_construction && !self.has_admitted_upgrade_roster(id) {
                // Legacy unadmitted fallback for Upgrade_AmericaAdvancedTraining:
                // admitted templates run ExperienceScalarUpgrade in the ordered mux.
                {
                    use crate::game_logic::host_unit_training::{
                        UPGRADE_AMERICA_ADVANCED_TRAINING, sciences_include_advanced_training,
                    };
                    let has_at = owner_player_id
                        .and_then(|player_id| self.players.get(&player_id))
                        .map(|player| {
                            player.has_unlocked_upgrade(UPGRADE_AMERICA_ADVANCED_TRAINING)
                                || sciences_include_advanced_training(&player.unlocked_sciences)
                        })
                        .unwrap_or(false);
                    if has_at {
                        if let Some(obj) = self.objects.get_mut(&id) {
                            if !obj.is_kind_of(KindOf::Structure)
                                && !obj.has_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING)
                            {
                                obj.apply_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING);
                            }
                        }
                    }
                }
            }

            self.apply_difficulty_bonuses_for_object_with_effects(id, ui);
            self.verify_factory_birth(id, birth)?;
            // C++ Object::initObject (Object.cpp:516-529): after difficulty
            // bonus admission, a controller with active battle plans applies
            // its accumulated bonuses to this new object.
            self.apply_battle_plan_bonuses_for_object(id);
            self.verify_factory_birth(id, birth)?;
            // Object.cpp:560–566 invalidates the census at initObject, before
            // returning the Object to the factory caller for placement.
            if self
                .objects
                .get(&id)
                .is_some_and(Object::affects_script_object_count)
            {
                self.notify_script_object_count_changed(
                    interpreter
                        .map(crate::game_logic::ScriptExecution::interpreter)
                        .or_else(|| ui.script_interpreter()),
                )?;
            }

            // Factory return-equivalent boundary: caller placement must never
            // become observable during constructor, onCreate or Drawable birth.
            if self.objects.get(&id).is_none() {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object {id} disappeared during factory initialization"
                )));
            }
            // C++ GameLogic.cpp:487-488 placeObjectAtPosition applies the
            // template PlacementViewAngle before positioning, for both the
            // starting building and the starting units.
            if matches!(creation_purpose, FactoryCreationPurpose::SkirmishStarter { .. }) {
                if let Some(object) = self.objects.get_mut(&id) {
                    if let Some(angle) = object.thing().template.placement_view_angle() {
                        object.set_orientation_with_partition_owner(angle, &mut self.partition_manager);
                    }
                }
            }
            let placed = match creation_purpose {
                FactoryCreationPurpose::Replacement(transform) => {
                    self.set_owned_object_transform_with_effects(id, transform, self.frame, ui)
                }
                _ => self.set_owned_object_position_with_effects(id, position, self.frame, ui),
            };
            if !placed {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Object {id} disappeared during factory placement"
                )));
            }
            self.verify_factory_birth(id, birth)?;
            self.host_radar_observe_object_position(id);
            if creation_purpose != FactoryCreationPurpose::TerrainBridge
                && generals_sim::bridge_behavior::is_bridge_span_template(template_name)
            {
                let object = self
                    .objects
                    .get(&id)
                    .expect("live factory object after placement");
                let p = object.get_position();
                let half = object.selection_radius.max(20.0);
                self.bridge_behavior.register_span(
                    object.id,
                    glam::Vec3::new(p.x - half, 0.0, p.z - half),
                    glam::Vec3::new(p.x + half, 0.0, p.z - half),
                    glam::Vec3::new(p.x - half, 0.0, p.z + half),
                    glam::Vec3::new(p.x + half, 0.0, p.z + half),
                );
            }

            if !starts_under_construction && matches!(
                creation_purpose,
                FactoryCreationPurpose::AtCreation
                    | FactoryCreationPurpose::SpawnBehavior
                    | FactoryCreationPurpose::SkirmishStarter { .. }
            )
            {
                // Ordinary authored placements run BuildComplete in the map loop
                // after authored properties and path layer (GameLogic.cpp:1873–1888).
                self.apply_create_modules_on_build_complete_with_effects_checked(
                    id,
                    interpreter,
                    ui,
                )?;
                self.verify_factory_birth(id, birth)?;
            }


            // The exact-team flag controls activation, not membership: C++
            // ThingFactory::newObject links the object into its receiving team
            // in the constructor even when that team must remain inactive
            // while reinforcement assembly continues.
            let activate = initial_team.is_none_or(|(_, _, activate)| activate);
            self.admit_team_for_host_object_with_effects_checked(id, interpreter, activate, ui)?;
            self.verify_factory_birth(id, birth)?;

            // The starting-placement caller and ReplaceObjectUpgrade each
            // own their Player notification. Preserve ordinary scoring and
            // footprint admission order for the other creation paths.
            if !matches!(creation_purpose, FactoryCreationPurpose::Replacement(_)) {
                let score_through_factory = !matches!(
                    creation_purpose,
                    FactoryCreationPurpose::SpawnBehavior | FactoryCreationPurpose::SkirmishStarter { .. }
                );
                if counts_as_unit {
                    if score_through_factory {
                        self.record_unit_production(id);
                    }
                } else if is_structure && !starts_under_construction {
                    if score_through_factory {
                        self.record_structure_completion(id);
                    }
                    if !matches!(
                        creation_purpose,
                        FactoryCreationPurpose::MapPlacement | FactoryCreationPurpose::TerrainBridge
                    ) {
                        self.block_structure_object_path(id);
                    }
                }
            }
            if !matches!(
                creation_purpose,
                FactoryCreationPurpose::InstantLineBuild
                    | FactoryCreationPurpose::OrdinaryConstruction
                    | FactoryCreationPurpose::Reconstruction
                    | FactoryCreationPurpose::Replacement(_)
            ) {
                if let Some(obj) = self.objects.get(&id) {
                    if obj.is_kind_of(KindOf::WalkOnTopOfWall) {
                        let wall_height = self.pathfind_ai_rules().wall_height;
                        self.pathfinding_system
                            .add_wall_piece_from_object(obj, wall_height);
                    }
                }
            }
            // GameLogic.cpp:510-517, placeObjectAtPosition. The partition
            // search uses a five-unit probe. Only after registration can the
            // pathfinder fit the actual mover and reserve its ground goal.
            // A failed adjustment leaves the original placement intact.
            if matches!(creation_purpose, FactoryCreationPurpose::SkirmishStarter { .. })
                && self.objects.get(&id).is_some_and(|object| {
                    object.has_ai_update_interface() && !object.is_kind_of(KindOf::Immobile)
                })
                && let Some(adjusted) = self.adjust_starter_destination(id, position)
            {
                self.register_path_goal_on_layer(
                    id,
                    adjusted,
                    generals_sim::pathfinding::PathfindLayerEnum::Ground as u8,
                );
                if !self.set_owned_object_position_with_effects(id, adjusted, self.frame, ui) {
                    return Err(generals_sim::GameLogicError::Configuration(format!(
                        "Object {id} disappeared during starting position adjustment"
                    )));
                }
            }
            log::debug!(
                "Created object {} ({}) at {:?}",
                id,
                template_name,
                self.objects.get(&id).map_or(position, |object| object.get_position())
            );
            // Drawable constructor/binding effects have already run at the
            // semantic birth boundary; never queue a second host ambient start.

            self.verify_factory_birth(id, birth)?;
            Ok(Some(id))
        } else {
            log::warn!("Template not found: {}", template_name);
            Ok(None)
        }
    }

    /// C++ `GrantUpgradeCreate::onCreate` — grant when ExemptStatus includes
    /// UNDER_CONSTRUCTION and the object is not currently constructing.
    pub(in super::super) fn apply_grant_upgrade_create_on_create(&mut self, object_id: ObjectId) {
        self.apply_grant_upgrade_create_on_create_with_effects(object_id, &mut Default::default())
    }

    pub(in super::super) fn apply_grant_upgrade_create_on_create_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        self.apply_grant_upgrade_create_on_create_with_interpreter_and_effects(
            object_id, None, effects,
        )
    }
    pub(in super::super) fn apply_grant_upgrade_create_on_create_with_interpreter_and_effects(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Err(error) = self
            .apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
                object_id,
                interpreter,
                effects,
            )
        {
            log::error!("GrantUpgradeCreate onCreate failed: {error}");
        }
    }

    pub(in super::super) fn apply_grant_upgrade_create_on_create_with_interpreter_and_effects_checked(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(obj) = self.objects.get(&object_id) else {
            return Ok(());
        };
        if obj.status.under_construction {
            return Ok(());
        }
        let grants: Vec<_> = obj
            .thing()
            .template
            .grant_upgrade_creates
            .iter()
            .filter(|grant| grant.exempt_under_construction)
            .cloned()
            .collect();
        self.apply_grant_upgrade_creates_with_interpreter_and_effects(
            object_id,
            &grants,
            interpreter,
            effects,
        )
    }

    /// C++ GameLogic.cpp:1878-1885 / ProductionUpdate.cpp:819-825 — every
    /// CreateModule `onBuildComplete` for map-placed and production-finished
    /// objects.  Does not fire construction-complete EVA/radar.
    pub(crate) fn apply_create_modules_on_build_complete(&mut self, object_id: ObjectId) {
        self.apply_create_modules_on_build_complete_with_effects(
            object_id,
            None,
            &mut Default::default(),
        );
    }

    pub(crate) fn apply_create_modules_on_build_complete_with_effects(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        // Independent callers retain the existing nonfallible surface until their
        // operation boundary is migrated; the selected factory never uses this adapter.
        if let Err(error) = self.apply_create_modules_on_build_complete_with_effects_checked(
            object_id,
            interpreter,
            ui,
        ) {
            log::error!("{error}");
        }
    }

    pub(crate) fn apply_create_modules_on_build_complete_with_effects_checked(
        &mut self,
        object_id: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(object) = self.objects.get(&object_id) else {
            return Ok(());
        };
        let birth = std::sync::Arc::downgrade(&object.visual_draw_identity_token);
        let grants = object.thing().template.grant_upgrade_creates.clone();
        self.apply_preorder_create(object_id);
        self.apply_grant_upgrade_creates_with_interpreter_and_effects(
            object_id,
            &grants,
            interpreter,
            ui,
        )?;
        if !self.object_birth_matches(object_id, &birth) {
            return Ok(());
        }
        self.apply_lock_weapon_create(object_id);
        // C++ SpecialPowerCreate::onBuildComplete walks every getSpecialPower().
        self.on_structure_superweapon_creation(object_id);
        self.on_supply_center_build_complete_with_effects_checked(object_id, interpreter, ui)?;
        // C++ TunnelContain::onObjectCreated / onBuildComplete → onTunnelCreated.
        if let Some(obj) = self.objects.get_mut(&object_id) {
            if obj.is_tunnel_network_style_container()
            {
                let player_id = obj.tunnel_system_key();
                self.tunnel_network.on_tunnel_created(player_id, object_id);
            }
            if obj.is_cave_style_container() && obj.cave_needs_build_complete {
                let idx = obj.cave_index;
                obj.cave_needs_build_complete = false;
                self.cave_system.register_cave(object_id, idx);
            }
        }

        Ok(())
    }

    /// C++ PreorderCreate::onBuildComplete — controlling player only.
    pub(in super::super) fn apply_preorder_create(&mut self, object_id: ObjectId) {
        let Some(obj) = self.objects.get(&object_id) else {
            return;
        };
        if !crate::game_logic::host_preorder_create::is_preorder_create_module(
            obj.thing().template.has_preorder_create,
        ) {
            return;
        }
        let did_preorder = self
            .player_owner_for_host_object(obj)
            .and_then(|id| self.players.get(&id).map(|p| p.did_preorder))
            .unwrap_or(false);
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.model_condition_bits =
                crate::game_logic::host_preorder_create::apply_preorder_model_bit(
                    o.model_condition_bits,
                    did_preorder,
                );
            o.refresh_model_condition_bits();
        }
        if did_preorder {
            self.preorder_create_reg.record_set();
        } else {
            self.preorder_create_reg.record_clear();
        }
    }

    /// C++ `LockWeaponCreate::onBuildComplete` — permanent authored slot lock.
    pub(in super::super) fn apply_lock_weapon_create(&mut self, object_id: ObjectId) {
        let Some(slot) = self
            .objects
            .get(&object_id)
            .and_then(|obj| obj.thing().template.lock_weapon_slot)
        else {
            return;
        };
        if let Some(o) = self.objects.get_mut(&object_id) {
            let _ = o.set_weapon_lock(slot, crate::game_logic::WeaponLockType::LockedPermanently);
        }
    }

    /// C++ `Player::friend_applyDifficultyBonusesForObject` (Player.cpp:3338-3368).
    /// Single-player only. Health uses GameData solo bonuses (human residual
    /// Easy 1.50 / Normal 1.00 / Hard 0.80). Weapon bonus conditions are the
    /// C++ SOLO_HUMAN_* / SOLO_AI_* flags; host fire applies INI multipliers
    /// when present and otherwise leaves 1.0 (WeaponBonusSet default).
    ///
    /// C++ `Object::init` / `friend_applyDifficultyBonusesForObject` consults
    /// `TheScriptEngine->getObjectsShouldReceiveDifficultyBonus`.
    pub(in super::super) fn apply_difficulty_bonuses_for_object_with_effects(
        &mut self,
        object_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let enabled = effects
            .script_interpreter()
            .or_else(|| self.script_interpreter())
            .expect("object creation requires the receiving script interpreter")
            .frame()
            .objects_should_receive_difficulty_bonus;
        if enabled {
            self.apply_or_strip_difficulty_bonuses_for_object(object_id, true, effects);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_owned_object_difficulty_bonus(&mut self, enable: bool) {
        self.apply_or_strip_difficulty_bonuses_for_all_objects(enable, &mut Default::default());
        self.script_interpreter()
            .expect("test world has an interpreter")
            .frame_mut()
            .objects_should_receive_difficulty_bonus = enable;
    }

    /// C++ `Object::setReceivingDifficultyBonus` + `friend_applyDifficultyBonusesForObject`.
    pub(in super::super) fn apply_or_strip_difficulty_bonuses_for_object(
        &mut self,
        object_id: ObjectId,
        apply: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let owner_player_id = match self.objects.get(&object_id) {
            Some(object) => object.owner_player_id,
            None => return,
        };
        let already = self
            .objects
            .get(&object_id)
            .map(|object| object.is_receiving_difficulty_bonus)
            .unwrap_or(false);
        if apply == already {
            return;
        }
        // CPP Object2038 stores the toggle even outside single-player games.
        self.objects
            .get_mut(&object_id)
            .expect("validated difficulty recipient")
            .is_receiving_difficulty_bonus = apply;
        if !self.is_single_player_scenario() {
            return;
        }
        let is_human = owner_player_id
            .and_then(|player_id| self.players.get(&player_id))
            .map(|player| player.is_human)
            .unwrap_or(false);
        // C++ Player::getPlayerDifficulty selects the AI's own configured
        // difficulty when this controller has an AI object; humans use the
        // receiving session's global script difficulty.
        let difficulty = owner_player_id
            .and_then(|player_id| self.host_ai_difficulty(player_id))
            .unwrap_or_else(|| self.get_difficulty());
        let type_idx = if is_human { 0 } else { 1 };
        let diff_idx = match difficulty {
            crate::ai::AIDifficulty::Easy => 0,
            crate::ai::AIDifficulty::Medium => 1,
            crate::ai::AIDifficulty::Hard => 2,
        };
        let health_factor = self.solo_player_health_bonus_for_difficulty[type_idx][diff_idx];
        let solo = crate::game_logic::host_faction_skirmish_residual::solo_weapon_bonus_condition(
            is_human, difficulty,
        );
        if health_factor != 1.0 {
            let Some(object) = self.objects.get(&object_id) else { return };
            let old_max = object.health.maximum;
            let new_max = if apply {
                old_max * health_factor
            } else {
                old_max / health_factor
            };
            self.set_owned_body_max_health_with_effects(
                object_id,
                new_max,
                crate::game_logic::object::MaxHealthChange::PreserveRatio,
                effects,
            );
        }
        // Player.cpp applies the body change before the SOLO condition, including
        // the Normal case whose health factor is one.
        let Some(object) = self.objects.get_mut(&object_id) else { return };
        let condition = if apply { solo } else { 0 };
        if object.weapon_bonus_solo == condition {
            return;
        }
        object.weapon_bonus_solo = condition;
        self.notify_owned_weapon_bonus_change(object_id);
    }

    /// C++ `doEnableOrDisableObjectDifficultyBonuses` walks every live Object.
    pub(in super::super) fn apply_or_strip_difficulty_bonuses_for_all_objects(
        &mut self,
        apply: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let ids: Vec<ObjectId> = self.objects.registered_keys().copied().collect();
        for id in ids {
            self.apply_or_strip_difficulty_bonuses_for_object(id, apply, effects);
        }
    }
}
