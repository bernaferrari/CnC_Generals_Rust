//! Short-lived `AiStateRuntime` callback view over a borrowed `UnitAiState`.

use super::super::ai_core::UnitAiState;
use super::super::ai_helpers::to_locomotor_body_damage_type;
use super::super::types::WAYPOINT_PATH_LIMIT;
use super::super::{BaseAimTargeter, UnitAiStateLoan};
use crate::common::{
    Coord2D, Coord3D, INVALID_ID, LOGICFRAMES_PER_SECOND, LocomotorSetType, ObjectID,
    ObjectStatusTypes, Real, TurretType, UnsignedInt,
};
use crate::locomotor::BodyDamageType;
use crate::modules::AIAttitudeType;
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::object::Object;
use std::sync::{Arc, RwLock, Weak};

impl<'runtime, 'world> UnitAiStateLoan<'runtime, 'world> {
    pub(crate) fn owner(&self) -> Option<Arc<RwLock<Object>>> {
        self.runtime.owner.as_ref().and_then(Weak::upgrade)
    }
    pub(crate) fn new(runtime: &'runtime mut UnitAiState, parent_exists: bool) -> Self {
        Self {
            runtime,
            parent_exists,
            parent_state_id: None,
            world: None,
            command_target: None,
        }
    }
}

impl AiStateRuntime for UnitAiStateLoan<'_, '_> {
    fn borrowed_command_target(&self) -> Option<crate::modules::AiCommandTarget<'_>> {
        self.command_target
    }
    fn base_aim_targeter_for(
        &self,
        firing_owner: &Arc<RwLock<Object>>,
    ) -> Option<BaseAimTargeter<'_>> {
        // The inherited firing FSM runs after the derived JetAI has returned
        // to this runtime (ai_interface_update.rs). Only Jet overrides these
        // two base callbacks in the original AIUpdate.h contract.
        if self.runtime.components.jet_ai.is_none()
            && self
                .runtime
                .native_owner()
                .is_some_and(|actor| Arc::ptr_eq(&actor, firing_owner))
        {
            Some(BaseAimTargeter(std::marker::PhantomData))
        } else {
            None
        }
    }
    fn attitude(&self) -> Option<AIAttitudeType> {
        Some(self.runtime.data.attitude)
    }
    fn get_parent_state_id(&self) -> Option<u32> {
        self.parent_state_id
    }
    fn exchange_parent_state_id(&mut self, state: Option<u32>) -> Option<u32> {
        std::mem::replace(&mut self.parent_state_id, state)
    }
    fn world(&self) -> Option<&dyn crate::modules::ai_world::AiWorld> {
        self.world.as_deref()
    }
    fn world_mut(&mut self) -> Option<&mut (dyn crate::modules::ai_world::AiWorld + '_)> {
        match self.world.as_mut() {
            Some(world) => Some(&mut **world),
            None => None,
        }
    }
    fn idle_goal_position(&self, owner: &Object) -> Result<Option<Coord3D>, String> {
        self.world
            .as_deref()
            .ok_or("Idle world absent")?
            .idle_goal_position(owner, self.runtime.data.pathfind_goal_cell)
    }
    fn enter_owned(&mut self, passenger: ObjectID, target: ObjectID) -> Result<(), String> {
        self.world
            .as_deref_mut()
            .ok_or("AI operation has no supplied world")?
            .enter(passenger, target)
    }
    fn dispatch_command_with_driver(
        &mut self,
        params: &crate::ai::AiCommandParams,
        driver: &mut crate::ai::states::AIStateMachineDriver<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.execute_command_native(params, driver)
    }

    fn get_supply_truck_ai_interface(&self) -> Option<&dyn crate::modules::SupplyTruckAIInterface> {
        self.runtime.get_supply_truck_ai_interface()
    }
    fn get_supply_truck_ai_interface_mut(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SupplyTruckAIInterface> {
        self.runtime.get_supply_truck_ai_interface_mut()
    }
    fn are_turrets_linked(&self) -> bool {
        self.runtime.data.are_turrets_linked()
    }
    fn get_which_turret_for_cur_weapon(&self) -> TurretType {
        self.runtime.data.get_which_turret_for_cur_weapon()
    }
    fn set_turret_target_position(&mut self, turret: TurretType, pos: &Coord3D) {
        let machine = match turret {
            TurretType::Primary => self.runtime.data.turret_primary_machine.as_mut(),
            TurretType::Secondary => self.runtime.data.turret_secondary_machine.as_mut(),
            TurretType::Invalid => None,
        };
        if let Some(machine) = machine {
            machine.turret_mut().set_target_position(Some(*pos));
        }
    }
    fn is_allowed_to_chase(&self) -> bool {
        self.runtime.data.allow_chase
    }

    fn get_cur_locomotor_speed(&self) -> Real {
        let Some(owner) = self.runtime.native_owner() else {
            return 0.0;
        };
        let Some(loco) = self.runtime.data.locomotor_set.get_active() else {
            return 0.0;
        };
        let condition = owner
            .read()
            .ok()
            .and_then(|owner| owner.get_body_module())
            .and_then(|body| {
                body.lock()
                    .ok()
                    .map(|body| to_locomotor_body_damage_type(body.get_damage_state()))
            })
            .unwrap_or(BodyDamageType::Pristine);
        loco.get_max_speed_for_condition(condition)
    }
    fn get_cur_locomotor_speed_for_owner(&self, owner: &Object) -> Result<Real, String> {
        let Some(loco) = self.runtime.data.locomotor_set.get_active() else {
            return Ok(0.0);
        };
        let condition = match owner.get_body_module() {
            Some(body) => to_locomotor_body_damage_type(
                body.try_lock()
                    .map_err(|_| "owner body unavailable")?
                    .get_damage_state(),
            ),
            None => BodyDamageType::Pristine,
        };
        match self.world.as_deref() {
            Some(world) => {
                Ok(loco.get_max_speed_with_penalty(condition, world.locomotor_movement_penalty()?))
            }
            None => Ok(loco.get_max_speed_for_condition(condition)),
        }
    }
    fn is_doing_ground_movement_for_owner(&self, owner: &Object) -> Result<bool, String> {
        self.runtime
            .is_doing_ground_movement_for_owner_with_world(owner, self.world.as_deref())
    }

    fn request_attack_path(&mut self, victim: ObjectID, pos: &Coord3D) -> Result<(), String> {
        let world = self
            .world
            .as_deref_mut()
            .ok_or("attack path requires supplied owner")?;
        if world.object(victim).is_none() {
            return Err("attack path victim missing".into());
        }
        if !self.runtime.has_valid_locomotor_surfaces() {
            return Err("Attempting to path immobile unit".into());
        }
        if world.pathfinder().is_none() {
            return Err("attack path requires supplied pathfinder".into());
        }
        let now = world.frame();
        let data = &mut self.runtime.data;
        data.requested_destination = *pos;
        data.requested_victim_id = victim;
        data.is_attack_path = true;
        data.is_approach_path = false;
        data.is_safe_path = false;
        data.waiting_for_path = true;
        data.ignore_obstacle_id = victim;
        if data.path_timestamp > now.wrapping_sub(3) {
            world.shorten_ai_queue_wake(self.runtime.unit_id, LOGICFRAMES_PER_SECOND * 2)?;
            data.queue_for_path_frame = now.wrapping_add(LOGICFRAMES_PER_SECOND * 2);
            self.runtime.set_locomotor_goal_none();
            return Ok(());
        }
        let request = self.runtime.build_classic_path_request(*pos, false)?;
        world
            .pathfinder()
            .expect("admitted pathfinder disappeared")
            .queue_for_path_request(request)?;
        self.runtime.data.queue_for_path_frame = 0;
        self.runtime.data.path_timestamp = now;
        Ok(())
    }

    fn set_final_position(&mut self, position: &Coord3D) {
        self.runtime.set_final_position(position)
    }
    fn is_idle_with_parent_state(&self, parent_is_idle: bool) -> bool {
        self.runtime.is_idle_with_parent_state(parent_is_idle)
    }
    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String> {
        self.runtime.set_movement_target(target)
    }
    fn get_preferred_height(&self) -> Option<Real> {
        self.runtime.get_preferred_height()
    }
    fn with_cur_locomotor(&self, f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {
        self.runtime.with_cur_locomotor(f)
    }
    fn with_cur_locomotor_mut(&mut self, f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {
        self.runtime.with_cur_locomotor_mut(f)
    }
    fn get_path(&self) -> Option<()> {
        self.runtime.get_path()
    }
    fn get_path_destination(&self) -> Option<Coord3D> {
        self.runtime.get_path_destination()
    }
    fn get_path_last_node(&self) -> Option<Coord3D> {
        self.runtime.get_path_last_node()
    }
    fn installed_path_last_layer(&self) -> Option<u8> {
        self.runtime.installed_path_last_layer()
    }
    fn get_retry_path(&self) -> bool {
        self.runtime.get_retry_path()
    }
    fn get_locomotor_distance_to_goal(&mut self, fallback_goal: Option<Coord3D>) -> Real {
        self.runtime.get_locomotor_distance_to_goal_with_world(
            fallback_goal,
            self.world
                .as_deref_mut()
                .map(|world| world as &mut dyn crate::modules::ai_world::AiWorld),
        )
    }
    fn get_last_command_source(&self) -> crate::ai::CommandSourceType {
        self.runtime.get_last_command_source()
    }
    fn set_last_command_source(&mut self, source: crate::ai::CommandSourceType) {
        self.runtime.set_last_command_source(source)
    }
    fn set_locomotor_goal_none(&mut self) {
        self.runtime.set_locomotor_goal_none()
    }
    fn remove_pathfinder_goal(&mut self) {
        let Some(world) = self.world.as_deref_mut() else {
            return self.runtime.remove_pathfinder_goal();
        };
        let Some(owner) = self.runtime.native_owner() else {
            return;
        };
        let Ok(owner) = owner.read() else {
            return;
        };
        let id = owner.get_id();
        let (radius, centered) = UnitAiState::compute_pathfind_radius_and_center_from_radius(
            owner.get_geometry_info().get_bounding_circle_radius(),
        );
        drop(owner);
        // The command ingress admits this service before changing machine state.
        if let Some(pathfinder) = world.pathfinder() {
            self.runtime
                .remove_goal_cells(pathfinder, id, radius, centered);
        }
    }
    fn set_locomotor_goal_orientation(&mut self, angle: Real) {
        self.runtime.set_locomotor_goal_orientation(angle)
    }
    fn set_locomotor_goal_position_explicit(&mut self, pos: Coord3D) {
        self.runtime.set_locomotor_goal_position_explicit(pos)
    }
    fn set_locomotor_goal_position_on_path(&mut self) {
        self.runtime.set_locomotor_goal_position_on_path()
    }
    fn friend_ending_move(&mut self) {
        self.runtime.friend_ending_move()
    }
    fn friend_starting_move(&mut self) {
        self.runtime.friend_starting_move()
    }
    fn is_allowed_to_adjust_destination(&self) -> bool {
        self.runtime.is_allowed_to_adjust_destination()
    }
    fn get_desired_speed(&self) -> Real {
        self.runtime.get_desired_speed()
    }
    fn set_desired_speed(&mut self, speed: Real) {
        self.runtime.set_desired_speed(speed)
    }
    fn is_in_rappel_state(&self) -> bool {
        self.runtime.is_in_rappel_state()
    }
    fn is_doing_combat_drop(&self) -> bool {
        self.runtime.is_doing_combat_drop()
    }

    fn set_queue_for_path_time(&mut self, frames: UnsignedInt) {
        match self.world.as_deref() {
            Some(world) => {
                self.runtime.data.queue_for_path_frame = if frames == 0 {
                    0
                } else {
                    world.frame().wrapping_add(frames)
                }
            }
            None => self.runtime.set_queue_for_path_time(frames),
        }
    }
    fn set_queue_for_path_time_owned(&mut self, frames: UnsignedInt) -> Result<(), String> {
        if let Some(world) = self.world.as_deref_mut() {
            let owner = self
                .runtime
                .owner_object_id()
                .ok_or("queue-path AI has no owner")?;
            world.shorten_ai_queue_wake(owner, frames)?;
            self.runtime.data.queue_for_path_frame = if frames == 0 {
                0
            } else {
                world.frame().wrapping_add(frames)
            };
            Ok(())
        } else {
            self.runtime.set_queue_for_path_time(frames);
            Ok(())
        }
    }
    fn wake_after_state_change(&mut self) -> Result<(), String> {
        if let Some(world) = self.world.as_deref_mut() {
            let owner = self
                .runtime
                .owner_object_id()
                .ok_or("waking AI has no owner")?;
            world.shorten_ai_queue_wake(owner, 1)?;
        }
        Ok(())
    }

    fn is_temporarily_preventing_aim_success(&self) -> bool {
        self.runtime.is_temporarily_preventing_aim_success()
    }
    fn add_targeter(&mut self, id: ObjectID, add: bool) {
        self.runtime.add_targeter(id, add)
    }
    fn clear_guard_target_type(&mut self) {
        self.runtime.clear_guard_target_type()
    }
    fn set_turret_target_object(
        &mut self,
        turret: TurretType,
        target_id: Option<ObjectID>,
        force_attacking: bool,
    ) {
        self.runtime
            .set_turret_target_object(turret, target_id, force_attacking)
    }
    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        slot: crate::weapon::WeaponSlotType,
        target: crate::common::ObjectID,
    ) -> bool {
        self.runtime
            .is_weapon_slot_on_turret_and_aiming_at_target(slot, target)
    }
    fn ignore_obstacle(
        &mut self,
        obj_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.ignore_obstacle(obj_id)
    }
    fn ignore_obstacle_id(
        &mut self,
        id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.ignore_obstacle_id(id)
    }
    fn get_ignored_obstacle_id(&self) -> ObjectID {
        self.runtime.data.get_ignored_obstacle_id()
    }
    fn has_jet_ai_update(&self) -> bool {
        self.runtime.components.jet_ai.is_some()
    }
    fn set_current_goal_path_index(
        &mut self,
        index: i32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.set_current_goal_path_index(index)
    }
    fn get_current_goal_path_index(&self) -> i32 {
        self.runtime.get_current_goal_path_index()
    }
    fn set_can_path_through_units(
        &mut self,
        value: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.set_can_path_through_units(value)
    }
    fn get_can_path_through_units(&self) -> bool {
        self.runtime.get_can_path_through_units()
    }
    fn is_blocked_and_stuck(&self) -> bool {
        self.runtime.is_blocked_and_stuck()
    }
    fn get_num_frames_blocked(&self) -> u32 {
        self.runtime.get_num_frames_blocked()
    }
    fn destroy_path(&mut self) {
        self.runtime.destroy_path()
    }
    fn clear_move_out_of_way(&mut self) {
        self.runtime.clear_move_out_of_way()
    }

    fn request_path(&mut self, destination: &Coord3D, is_final_goal: bool) -> Result<(), String> {
        let Some(world) = self.world.as_deref_mut() else {
            return self.runtime.request_path(destination, is_final_goal);
        };
        let now = world.frame();
        if !self.runtime.has_valid_locomotor_surfaces() {
            return Err("Attempting to path immobile unit".into());
        }
        // Admit the actual owner pathfinder before changing request state.
        if world.pathfinder().is_none() {
            return Err("supplied AI world has no pathfinder".into());
        }
        let data = &mut self.runtime.data;
        data.requested_destination = *destination;
        data.is_final_goal = is_final_goal;
        data.is_attack_path = false;
        data.requested_victim_id = INVALID_ID;
        data.is_approach_path = false;
        data.is_safe_path = false;
        if self.runtime.can_compute_quick_path() {
            self.runtime.install_direct_path_at(destination, now);
            return Ok(());
        }
        self.runtime.data.waiting_for_path = true;
        if self.runtime.data.path_timestamp > now.wrapping_sub(3) {
            world.shorten_ai_queue_wake(self.runtime.unit_id, LOGICFRAMES_PER_SECOND)?;
            self.runtime.data.queue_for_path_frame = now.wrapping_add(LOGICFRAMES_PER_SECOND);
            if self.runtime.data.blocked_and_stuck {
                self.runtime.data.ignore_collisions_until =
                    now.saturating_add(LOGICFRAMES_PER_SECOND * 2);
                self.runtime.data.blocked_frames = 0;
                self.runtime.data.is_blocked = false;
                self.runtime.data.blocked_and_stuck = false;
            }
            return Ok(());
        }
        let request = self
            .runtime
            .build_classic_path_request(*destination, false)?;
        world
            .pathfinder()
            .ok_or("supplied pathfinder disappeared")?
            .queue_for_path_request(request)?;
        self.runtime.data.queue_for_path_frame = 0;
        self.runtime.data.path_timestamp = now;
        Ok(())
    }
    fn can_compute_quick_path(&self) -> bool {
        self.runtime.can_compute_quick_path()
    }
    fn get_crate_id(&self) -> ObjectID {
        self.runtime.get_crate_id()
    }
    fn get_current_victim(&self) -> Option<ObjectID> {
        self.runtime.get_current_victim()
    }
    fn set_current_victim(&mut self, victim: Option<ObjectID>) {
        self.runtime.set_current_victim(victim)
    }
    fn check_for_crate_to_pickup_id(&mut self) -> ObjectID {
        self.runtime.check_for_crate_to_pickup_id()
    }

    fn get_next_mood_target_with_attack_state(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: bool,
    ) -> Option<Arc<RwLock<Object>>> {
        self.runtime.get_next_mood_target_with_attack_state(
            called_by_ai,
            called_during_idle,
            is_attacking,
        )
    }
    fn try_next_mood_target(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: bool,
    ) -> Result<Option<Arc<RwLock<Object>>>, String> {
        match self.world.as_deref_mut() {
            Some(world) => self.runtime.get_next_mood_target_with_world(
                called_by_ai,
                called_during_idle,
                is_attacking,
                world,
            ),
            None => Ok(self.runtime.get_next_mood_target_with_attack_state(
                called_by_ai,
                called_during_idle,
                is_attacking,
            )),
        }
    }
    fn get_next_mood_check_time(&self) -> u32 {
        self.runtime.get_next_mood_check_time()
    }
    fn reset_mood_check_at_owned(
        &mut self,
        frame: u32,
        force_idle_frames: u32,
    ) -> Result<(), String> {
        self.runtime.reset_mood_check_at(frame, force_idle_frames);
        Ok(())
    }
    fn reset_next_mood_check_time(&mut self) {
        self.runtime.reset_next_mood_check_time()
    }
    fn get_mood_matrix_value(&self) -> u32 {
        match self.world.as_deref() {
            Some(world) => self
                .runtime
                .get_mood_matrix_value_with_world(self.parent_exists, world),
            None => self.runtime.get_mood_matrix_value(self.parent_exists),
        }
    }
    fn get_mood_matrix_action_adjustment(&mut self, action: crate::ai::MoodMatrixAction) -> u32 {
        match self.world.as_deref() {
            Some(world) => self.runtime.get_mood_matrix_action_adjustment_with_world(
                self.parent_exists,
                action,
                world,
            ),
            None => self
                .runtime
                .get_mood_matrix_action_adjustment(self.parent_exists, action),
        }
    }

    fn set_original_victim_pos(&mut self, pos: Option<Coord3D>) {
        self.runtime.set_original_victim_pos(pos)
    }
    fn set_prior_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        self.runtime.set_prior_waypoint_id(waypoint_id)
    }
    fn set_current_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        self.runtime.set_current_waypoint_id(waypoint_id)
    }
    fn set_completed_waypoint_id(&mut self, waypoint_id: Option<crate::waypoint::WaypointId>) {
        self.runtime.set_completed_waypoint_id(waypoint_id)
    }
    fn choose_locomotor_set(
        &mut self,
        set: LocomotorSetType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.choose_locomotor_set(set)
    }
    fn set_allow_invalid_position(
        &mut self,
        allow: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.set_allow_invalid_position(allow)
    }
    fn set_precise_z_pos(
        &mut self,
        precise: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.set_precise_z_pos(precise)
    }
    fn get_speed(&self) -> f32 {
        self.runtime.get_speed()
    }
    fn set_path_extra_distance(
        &mut self,
        distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.runtime.set_path_extra_distance(distance)
    }

    fn set_path_from_waypoint(
        &mut self,
        waypoint: &crate::waypoint::Waypoint,
        group_offset: &Coord2D,
    ) -> Result<(), String> {
        let Some(world) = self.world.as_deref_mut() else {
            return self.runtime.set_path_from_waypoint(waypoint, group_offset);
        };
        let owner = self
            .runtime
            .native_owner()
            .ok_or("installed waypoint owner missing")?;
        let start = *owner
            .read()
            .map_err(|_| "installed waypoint owner poisoned")?
            .get_position();
        // C++ AIUpdate.cpp:574-599: direct authored links, preserving authored Z.
        // This is the exact-path API, not a replacement for ordinary PF requests.
        let mut coords = vec![start];
        let mut current = Some(Arc::new(waypoint.clone()));
        let mut count = 0;
        while let Some(waypoint) = current.take() {
            let mut position = waypoint.position;
            position.x += group_offset.x;
            position.y += group_offset.y;
            let next_id = waypoint.get_link(0);
            if next_id.is_none() {
                position = world
                    .pathfinder()
                    .ok_or("exact waypoint path has no owner pathfinder")?
                    .snap_position(&position);
            }
            coords.push(position);
            current = next_id.and_then(|id| world.waypoint_by_id(id));
            count += 1;
            if count > WAYPOINT_PATH_LIMIT {
                break;
            }
        }
        self.runtime.destroy_path();
        self.runtime.set_current_path_snapshot_from_coords(&coords);
        self.runtime.data.waiting_for_path = false;
        self.runtime.data.path_timestamp = world.frame();
        Ok(())
    }
    fn is_waiting_for_path(&self) -> bool {
        self.runtime.is_waiting_for_path()
    }
    fn append_goal_position_to_path(&mut self, goal: &Coord3D) -> Result<(), String> {
        self.runtime.append_goal_position_to_path(goal)
    }
    fn request_safe_path(&mut self, repulsor_id: ObjectID) -> Result<bool, String> {
        let Some(world) = self.world.as_deref_mut() else {
            return self.runtime.request_safe_path(repulsor_id);
        };
        if world.object(repulsor_id).is_none() {
            return Err("safe path repulsor is absent from the receiving world".into());
        }
        let now = world.frame();
        let owner = self.runtime.unit_id;
        let too_soon = self.runtime.data.path_timestamp > now.wrapping_sub(3);
        let deadline = if too_soon {
            let delay = 2 * LOGICFRAMES_PER_SECOND;
            world.shorten_ai_queue_wake(owner, delay)?;
            now.wrapping_add(delay)
        } else {
            if !world
                .pathfinder()
                .ok_or("safe path requires the receiving pathfinder")?
                .queue_for_path(owner)
            {
                return Err("safe path queue is full".into());
            }
            0
        };
        self.runtime.record_safe_path_request(repulsor_id);
        self.runtime.data.queue_for_path_frame = deadline;
        Ok(!too_soon)
    }
    fn is_doing_ground_movement(&self) -> bool {
        let Some(world) = self.world.as_deref() else {
            return self.runtime.is_doing_ground_movement();
        };
        let owner = self.runtime.native_owner().expect("admitted AI owner");
        let owner = owner.read().expect("admitted AI owner poisoned");
        self.runtime
            .is_doing_ground_movement_for_owner_with_world(&owner, Some(world))
            .expect("admitted movement services")
    }
    fn update_goal_position(
        &mut self,
        goal: &Coord3D,
        layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        match self.world.as_deref_mut() {
            Some(world) => self
                .runtime
                .update_goal_position_with_world(goal, layer, world),
            None => self.runtime.update_goal_position(goal, layer),
        }
    }
    fn adjust_destination(&mut self, goal: &mut Coord3D) -> bool {
        let Some(world) = self.world.as_deref() else {
            return self.runtime.adjust_destination(goal);
        };
        if self.runtime.data.locomotor_set.get_active().is_none() {
            return false;
        }
        let owner = self.runtime.native_owner().expect("admitted goal owner");
        let owner = owner.read().expect("admitted goal owner poisoned");
        world
            .adjust_destination(
                &owner,
                &self.runtime.data.locomotor_set,
                goal,
                self.runtime.data.get_ignored_obstacle_id(),
                self.runtime.data.is_aircraft_that_adjusts_destination(),
            )
            .expect("admitted destination observations")
    }
    fn snap_closest_goal_position(&mut self, owner: &Object, goal: &mut Coord3D) -> bool {
        match self.world.as_deref() {
            Some(world) => {
                world
                    .snap_closest_goal_position(
                        owner,
                        &self.runtime.data.locomotor_set,
                        goal,
                        self.runtime.data.get_ignored_obstacle_id(),
                        self.runtime.data.is_aircraft_that_adjusts_destination(),
                    )
                    .expect("admitted goal snap observations");
                true
            }
            None => self.runtime.snap_closest_goal_position(owner, goal),
        }
    }
    fn set_adjusts_destination(&mut self, adjust: bool) {
        // The real state owns adjustsDestinations. The Unit projection is only
        // the compatibility adapter; a supplied session never writes its peer.
        if self.world.is_none() {
            self.runtime.set_adjusts_destination(adjust);
        }
    }
    fn should_adjust_destination(&self, state_adjusts: bool) -> bool {
        if !state_adjusts {
            return false;
        }
        let Some(owner) = self.runtime.native_owner() else {
            return false;
        };
        let Ok(owner) = owner.read() else {
            return false;
        };
        !owner.test_status(ObjectStatusTypes::Parachuting)
            && self.runtime.is_allowed_to_adjust_destination()
    }
}
