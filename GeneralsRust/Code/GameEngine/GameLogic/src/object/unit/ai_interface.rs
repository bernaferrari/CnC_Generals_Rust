//! AIUpdateInterface trait impl — delegates to inherent UnitAIUpdate methods.

#![allow(unused_imports)]

use super::ai_core::UnitAIUpdate;
use super::ai_helpers::to_locomotor_body_damage_type;
use super::imports::*;
use super::registry::get_unit_arc;
use crate::modules::UpdateSleepTime;

impl AIUpdateInterface for UnitAIUpdate {
    fn publish_pathfind_position_after_movement(
        &mut self,
        object: &Object,
        previous: &Coord3D,
        pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
        ground_movement: bool,
        interacts_with_bridge_end: bool,
    ) -> Result<(), String> {
        pathfinder.update_unit_position_after_movement(
            object,
            previous,
            &mut self.runtime.data.pathfind_cur_cell,
            ground_movement,
            interacts_with_bridge_end,
        )
    }

    fn is_doing_ground_movement_with_world(
        &self,
        object: &Object,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<bool, String> {
        self.runtime
            .is_doing_ground_movement_for_owner_with_world(object, Some(world))
    }


    fn pending_owned_dozer_build_completion(
        &self,
    ) -> Option<crate::modules::OwnedDozerBuildCompletion> {
        self.runtime.components.dozer_ai.as_ref()?.pending_owned_completion()
    }

    fn finish_owned_dozer_build_completion(
        &mut self,
        receipt: &crate::modules::OwnedDozerBuildCompletion,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.finish_owned_dozer_build_completion_with_world(receipt, world)
    }

    fn finish_dozer_building_sound(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.runtime.components.dozer_ai.as_mut()
            .ok_or("Dozer construction sound has no installed Dozer")?
            .finish_building_sound_with_world(world);
        Ok(())
    }

    fn remove_pathfind_occupancy(
        &mut self,
        object: &Object,
        pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
    ) -> Result<(), String> {
        let id = object.get_id();
        let (radius, centered) = crate::ai::pathfind_complete::PathfindingSystem::compute_radius_and_center(
            object.get_geometry_info().get_bounding_circle_radius(),
        );
        let layer = ClassicPathLayer::from_u32(object.get_layer() as u32);
        if pathfinder.is_map_ready() {
            let current = self.runtime.data.pathfind_cur_cell;
            self.runtime.data.pathfind_cur_cell = ICoord2D::new(-1, -1);
            pathfinder.unit_pos_cells.remove(&id);
            if current.x >= 0 && current.y >= 0 {
                pathfinder.clear_pos_cells(
                    id, current, radius, centered, layer, true, layer != ClassicPathLayer::Ground,
                );
            }
        }

        let goal = self.runtime.data.pathfind_goal_cell;
        if goal.x != -1 || goal.y != -1 {
            self.runtime.data.pathfind_goal_cell = ICoord2D::new(-1, -1);
            self.runtime.data.pathfind_goal_layer = ClassicPathLayer::Invalid;
            pathfinder.unit_goal_cells.remove(&id);
            if goal.x >= 0 && goal.y >= 0 {
                let destination = ClassicPathLayer::from_u32(object.get_destination_layer() as u32);
                let goal_radius = radius.max(1);
                pathfinder.clear_goal_cells(
                    id, goal, goal_radius, centered, destination, true,
                    destination != ClassicPathLayer::Ground,
                );
                pathfinder.clear_aircraft_goal_cells(id, goal, goal_radius, centered);
            }
        }
        Ok(())
    }

    fn validate_scheduled_tick_with_world(
        &self,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_scheduled_tick_owned(world)
    }
    fn update_scheduled_tick_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        self.update_scheduled_tick_owned(world)
    }

    fn set_final_position(&mut self, position: &Coord3D) {
        self.runtime.data.final_position = *position;
        self.runtime.data.do_final_position = false;
    }
    #[cfg(test)]
    fn unit_ai_for_test(&mut self) -> Option<&mut UnitAIUpdate> {
        Some(self)
    }

    fn validate_dozer_snapshot(&self) -> Result<(), String> {
        self.runtime
            .components
            .dozer_ai
            .as_ref()
            .ok_or("canonical AI runtime has no Dozer")?
            .validate_owned_snapshot()
    }
    fn xfer_dozer_snapshot_tail(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.runtime
            .components
            .dozer_ai
            .as_mut()
            .ok_or("canonical AI runtime has no Dozer")?
            .xfer_owned_tail(xfer)
    }

    fn xfer_ai_update_state(&mut self, xfer: &mut dyn Xfer) -> Result<bool, String> {
        UnitAIUpdate::xfer_ai_update_state(self, xfer)
    }
    fn xfer_ai_update_state_for_version(
        &mut self,
        xfer: &mut dyn Xfer,
        ai_update_version: u8,
    ) -> Result<bool, String> {
        UnitAIUpdate::xfer_ai_update_state_for_version(self, xfer, ai_update_version)
    }

    fn validate_owned_attack_target_callbacks(&self) -> Result<(), String> {
        if self.runtime.components.jet_ai.is_some() {
            Err("native target Jet lock-on callbacks not admitted".into())
        } else {
            Ok(())
        }
    }
    fn xfer_ai_update_state_with_locomotors(
        &mut self,
        xfer: &mut dyn Xfer,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
    ) -> Result<bool, String> {
        UnitAIUpdate::xfer_ai_update_state_with_locomotors(self, xfer, Some(lookup))
    }
    fn xfer_ai_update_state_with_locomotors_for_version(
        &mut self,
        xfer: &mut dyn Xfer,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
        ai_update_version: u8,
    ) -> Result<bool, String> {
        UnitAIUpdate::xfer_ai_update_state_with_locomotors_for_version(
            self,
            xfer,
            Some(lookup),
            ai_update_version,
        )
    }
    fn load_post_process_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::load_post_process_with_world(self, world)
    }
    fn load_post_process_enter_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::load_post_process_enter_with_world(self, world)
    }

    fn load_post_process_path_cells(&mut self) {
        UnitAIUpdate::load_post_process_path_cells(self);
    }

    fn on_object_created(&mut self) {
        UnitAIUpdate::on_object_created(self)
    }

    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update(self)
    }

    fn request_dozer_fortify_with_world(
        &mut self,
        target: ObjectID,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::request_dozer_fortify_with_world(self, target, world)
    }
    fn validate_dozer_delete_with_world(
        &self,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::validate_dozer_delete_with_world(self, world)
    }
    fn delete_dozer_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::delete_dozer_with_world(self, world)
    }
    fn update_dozer_primary_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        UnitAIUpdate::update_dozer_primary_with_world(self, world)
    }
    fn update_idle_phase_sleep_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<crate::modules::UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update_idle_phase_sleep_with_world(self, world)
    }
    fn update_enter_phase_sleep_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update_enter_phase_sleep_with_world(self, world)
    }
    fn update_enter_phase_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update_enter_phase_with_world(self, world)
    }
    fn update_waypoint_phase_sleep_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update_waypoint_phase_sleep_with_world(self, world)
    }
    fn update_waypoint_phase_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::update_waypoint_phase_with_world(self, world)
    }
    fn update_locomotor_phase_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<game_engine::common::thing::update_module::UpdateSleepTime, String> {
        UnitAIUpdate::update_locomotor_phase_with_world(self, world)
    }
    fn update_exit_phase_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.update_exit_phase_sleep_with_world(world).map(|_| ())
    }
    fn update_exit_phase_sleep_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        self.validate_world_owner(world)
            .map_err(|e| e.to_string())?;
        self.validate_owned_components_with_world(world, true, false)
            .map_err(|e| e.to_string())?;
        let machine = self
            .ai_state_machine
            .as_mut()
            .ok_or("exit machine absent")?;
        if !world.drives_owned_exit()
            || machine.get_temporary_state().is_some()
            || !matches!(machine.get_current_state_id(), Some(id) if id == AIStateType::Exit as u32 || id == AIStateType::ExitInstantly as u32)
        {
            return Err(
                "exit phase requires synchronous handle driver and ordinary exit state".into(),
            );
        }
        let mut runtime = super::UnitAiStateRuntime {
            runtime: &mut self.runtime,
            parent_exists: true,
            parent_state_id: None,
            world: Some(world),
            command_target: None,
        };
        machine
            .update_with_synchronous_commands(&mut runtime, |driver, ai, terminal| {
                ai.execute_command_native(terminal.params(), driver)
            })
            .map(Self::state_machine_sleep_owned)
            .map_err(|e| e.to_string())
    }
    fn complete_exit_body_with_world(
        &mut self,
        expected: u32,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_world_owner(world)
            .map_err(|e| e.to_string())?;
        if expected != AIStateType::Exit as u32 {
            return Err("only ordinary exit has deferred body completion".into());
        }
        let now = world.frame();
        let machine = self
            .ai_state_machine
            .as_mut()
            .ok_or("exit machine absent")?;
        let mut runtime = super::UnitAiStateRuntime {
            runtime: &mut self.runtime,
            parent_exists: true,
            parent_state_id: None,
            world: Some(world),
            command_target: None,
        };
        let previous = machine.get_current_state_id();
        machine
            .base
            .complete_owned_exit_body(expected, now, &mut runtime);
        if machine.get_current_state_id() != previous {
            // Same callback as AIStateMachineDriver::set_state_with_ai, after
            // the actual terminal entry has completed synchronously.
            crate::modules::ai_state_runtime::AiStateRuntime::wake_after_state_change(&mut runtime)?;
        }
        Ok(())
    }
    fn execute_command_with_world(
        &mut self,
        command: &crate::ai::AiCommandParams,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::execute_command_with_world(self, command, world)
    }

    fn apply_bump_speed_limit(&mut self, mut desired_speed: Real, mut blocked: bool) -> Real {
        UnitAIUpdate::apply_bump_speed_limit(self, desired_speed, blocked)
    }

    fn is_attacking(&self) -> bool {
        UnitAIUpdate::is_attacking(self)
    }

    fn get_enter_target(&self) -> Option<ObjectID> {
        UnitAIUpdate::get_enter_target(self)
    }

    fn set_demoralized(&mut self, duration_frames: UnsignedInt) {
        UnitAIUpdate::set_demoralized(self, duration_frames)
    }

    fn get_which_turret_for_cur_weapon(&self) -> TurretType {
        UnitAIUpdate::get_which_turret_for_cur_weapon(self)
    }
    fn get_turret_turn_rate(&self, turret: TurretType) -> f32 {
        UnitAIUpdate::get_turret_turn_rate(self, turret)
    }

    fn get_which_turret_for_weapon_slot(&self, slot: WeaponSlotType) -> TurretType {
        UnitAIUpdate::get_which_turret_for_weapon_slot(self, slot)
    }

    fn set_turret_enabled(&mut self, turret: TurretType, enabled: bool) {
        UnitAIUpdate::set_turret_enabled(self, turret, enabled)
    }

    fn recenter_turret(&mut self, turret: TurretType) {
        UnitAIUpdate::recenter_turret(self, turret)
    }

    fn is_turret_in_natural_position(&self, turret: TurretType) -> bool {
        UnitAIUpdate::is_turret_in_natural_position(self, turret)
    }

    fn is_turret_enabled(&self, turret: TurretType) -> bool {
        UnitAIUpdate::is_turret_enabled(self, turret)
    }

    fn friend_get_turret_sync(&self) -> TurretType {
        UnitAIUpdate::friend_get_turret_sync(self)
    }

    fn friend_set_turret_sync(&mut self, turret: TurretType) {
        UnitAIUpdate::friend_set_turret_sync(self, turret)
    }

    fn clear_guard_target_type(&mut self) {
        UnitAIUpdate::clear_guard_target_type(self)
    }

    fn get_turret_rot_and_pitch(&self, turret: TurretType) -> Option<(Real, Real)> {
        UnitAIUpdate::get_turret_rot_and_pitch(self, turret)
    }

    fn get_turret_angle(&self, turret: TurretType) -> Real {
        UnitAIUpdate::get_turret_angle(self, turret)
    }

    fn get_turret_pitch(&self, turret: TurretType) -> Real {
        UnitAIUpdate::get_turret_pitch(self, turret)
    }

    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        slot: WeaponSlotType,
        target: ObjectID,
    ) -> bool {
        UnitAIUpdate::is_weapon_slot_on_turret_and_aiming_at_target(self, slot, target)
    }

    fn is_moving(&self) -> bool {
        UnitAIUpdate::is_moving(self)
    }

    fn is_idle(&self) -> bool {
        UnitAIUpdate::is_idle(self)
    }

    fn is_idle_with_parent_state(&self, parent_is_idle: bool) -> bool {
        !self.idle_blocked_by_specialized_ai() && parent_is_idle
    }

    fn is_busy(&self) -> bool {
        UnitAIUpdate::is_busy(self)
    }

    fn set_attitude(
        &mut self,
        attitude: AIAttitudeType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_attitude(self, attitude)
    }

    fn get_attitude(&self) -> AIAttitudeType {
        UnitAIUpdate::get_attitude(self)
    }

    fn is_idle_unrestricted(&self) -> bool {
        UnitAIUpdate::is_idle_unrestricted(self)
    }

    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String> {
        UnitAIUpdate::set_movement_target(self, target)
    }

    fn set_current_goal_path_index(
        &mut self,
        index: i32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_current_goal_path_index(self, index)
    }

    fn get_current_goal_path_index(&self) -> i32 {
        UnitAIUpdate::get_current_goal_path_index(self)
    }

    fn set_can_path_through_units(
        &mut self,
        value: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_can_path_through_units(self, value)
    }

    fn get_can_path_through_units(&self) -> bool {
        UnitAIUpdate::get_can_path_through_units(self)
    }

    fn is_blocked_and_stuck(&self) -> bool {
        UnitAIUpdate::is_blocked_and_stuck(self)
    }

    fn set_is_blocked(&mut self, blocked: bool) {
        UnitAIUpdate::set_is_blocked(self, blocked)
    }

    fn set_blocked_and_stuck(&mut self, blocked: bool) {
        UnitAIUpdate::set_blocked_and_stuck(self, blocked)
    }

    fn get_num_frames_blocked(&self) -> u32 {
        UnitAIUpdate::get_num_frames_blocked(self)
    }

    fn set_num_frames_blocked(&mut self, frames: u32) {
        UnitAIUpdate::set_num_frames_blocked(self, frames)
    }

    fn destroy_path(&mut self) {
        UnitAIUpdate::destroy_path(self)
    }

    fn clear_move_out_of_way(&mut self) {
        UnitAIUpdate::clear_move_out_of_way(self)
    }

    fn execute_command(
        &mut self,
        command: &crate::ai::AiCommandParams,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::execute_command(self, command)
    }

    fn execute_command_with_target(
        &mut self,
        command: &crate::ai::AiCommandParams,
        target: &Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.execute_command_with_aim_target(
            command,
            crate::modules::AiCommandTarget {
                object: target,
                base_targeter: None,
            },
        )
    }

    fn execute_command_with_aim_target(
        &mut self,
        command: &crate::ai::AiCommandParams,
        target: crate::modules::AiCommandTarget<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::execute_command_with_target(self, command, Some(target))
    }

    fn is_allowed_to_adjust_destination(&self) -> bool {
        UnitAIUpdate::is_allowed_to_adjust_destination(self)
    }

    fn get_ai_free_to_exit(&self, exiter: &Object) -> crate::object::production::AIFreeToExitType {
        UnitAIUpdate::get_ai_free_to_exit(self, exiter)
    }

    fn follow_contain_exit_with_world(
        &mut self,
        ignore: ObjectID,
        end: Coord3D,
        rally: Option<Coord3D>,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.finish_contain_exit_path_owned(Some(ignore), end, rally, world)
    }
    fn validate_contain_exit_occupancy_with_world(
        &self,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_exit_occupancy_owned(world)
    }
    fn refresh_contain_exit_occupancy_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.refresh_exit_occupancy_owned(world)
    }
    fn quick_contain_exit_with_world(
        &mut self,
        end: Coord3D,
        rally: Option<Coord3D>,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.finish_contain_exit_path_owned(None, end, rally, world)
    }
    fn update_follow_path_phase_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.update_follow_path_phase_sleep_with_world(world)
            .map(|_| ())
    }
    fn update_follow_path_phase_sleep_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        self.validate_world_owner(world)
            .map_err(|error| error.to_string())?;
        self.validate_owned_components_with_world(world, true, false)
            .map_err(|error| error.to_string())?;
        let machine = self
            .ai_state_machine
            .as_mut()
            .ok_or("FollowPath machine absent")?;
        let temporary = machine.get_temporary_state();
        if temporary != Some(AIStateType::FollowExitProductionPath as u32)
            && (temporary.is_some()
                || machine.get_current_state_id() != Some(AIStateType::FollowPath as u32))
        {
            return Err("supplied phase requires an ordinary or quick exit path".into());
        }
        let mut runtime = super::UnitAiStateRuntime {
            runtime: &mut self.runtime,
            parent_exists: true,
            parent_state_id: None,
            world: Some(world),
            command_target: None,
        };
        machine
            .update_with_synchronous_commands(&mut runtime, |driver, ai, terminal| {
                ai.execute_command_native(terminal.params(), driver)
            })
            .map(Self::state_machine_sleep_owned)
            .map_err(|error| error.to_string())
    }

    fn get_ai_free_to_exit_with_world(
        &self,
        exiter: &Object,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<crate::object::production::AIFreeToExitType, String> {
        self.validate_world_owner(world)
            .map_err(|error| error.to_string())?;
        Ok(UnitAIUpdate::get_ai_free_to_exit(self, exiter))
    }

    fn set_path_extra_distance(
        &mut self,
        distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_path_extra_distance(self, distance)
    }

    fn set_path_from_waypoint(
        &mut self,
        waypoint: &crate::waypoint::Waypoint,
        group_offset: &Coord2D,
    ) -> Result<(), String> {
        UnitAIUpdate::set_path_from_waypoint(self, waypoint, group_offset)
    }

    fn is_waypoint_queue_empty(&self) -> bool {
        UnitAIUpdate::is_waypoint_queue_empty(self)
    }

    fn do_pathfind(&mut self) {
        UnitAIUpdate::do_pathfind(self)
    }

    fn do_queued_pathfind_with_services(
        &mut self,
        pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
        observations: &mut crate::ai::pathfind_complete::QueuedPathObservations<'_>,
        frame: u32,
    ) -> Result<bool, String> {
        UnitAIUpdate::do_queued_pathfind_with_services(self, pathfinder, observations, frame)
    }

    fn do_pathfind_with_pathfinder(
        &mut self,
        pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
    ) {
        UnitAIUpdate::do_pathfind_with_pathfinder(self, pathfinder)
    }

    fn is_waiting_for_path(&self) -> bool {
        UnitAIUpdate::is_waiting_for_path(self)
    }

    fn queue_waypoint(&mut self, pos: &Coord3D) {
        UnitAIUpdate::queue_waypoint(self, pos)
    }

    fn execute_waypoint_queue(&mut self) {
        UnitAIUpdate::execute_waypoint_queue(self)
    }

    fn clear_waypoint_queue(&mut self) {
        UnitAIUpdate::clear_waypoint_queue(self)
    }

    fn append_goal_position_to_path(&mut self, goal: &Coord3D) -> Result<(), String> {
        UnitAIUpdate::append_goal_position_to_path(self, goal)
    }

    fn set_path_from_coords(&mut self, path: &[Coord3D]) -> Result<(), String> {
        UnitAIUpdate::set_path_from_coords(self, path)
    }

    fn request_safe_path(&mut self, repulsor_id: ObjectID) -> Result<bool, String> {
        UnitAIUpdate::request_safe_path(self, repulsor_id)
    }

    fn is_doing_ground_movement(&self) -> bool {
        UnitAIUpdate::is_doing_ground_movement(self)
    }

    fn is_allowed_to_move_away_from_unit(&self) -> bool {
        UnitAIUpdate::is_allowed_to_move_away_from_unit(self)
    }

    fn get_sneaky_targeting_offset(&self, offset: &mut Coord3D) -> bool {
        UnitAIUpdate::get_sneaky_targeting_offset(self, offset)
    }

    fn is_temporarily_preventing_aim_success(&self) -> bool {
        UnitAIUpdate::is_temporarily_preventing_aim_success(self)
    }

    fn add_targeter(&mut self, id: ObjectID, add: bool) {
        UnitAIUpdate::add_targeter(self, id, add)
    }

    fn are_turrets_linked(&self) -> Bool {
        UnitAIUpdate::are_turrets_linked(self)
    }

    fn set_turret_target_object(
        &mut self,
        turret: TurretType,
        target_id: Option<ObjectID>,
        force_attacking: bool,
    ) {
        UnitAIUpdate::set_turret_target_object(self, turret, target_id, force_attacking)
    }

    fn set_turret_target_position(&mut self, turret: TurretType, pos: &Coord3D) {
        UnitAIUpdate::set_turret_target_position(self, turret, pos)
    }

    fn is_out_of_special_reload_ammo(&self) -> bool {
        UnitAIUpdate::is_out_of_special_reload_ammo(self)
    }

    fn get_treat_as_aircraft_for_loco_dist_to_goal(&self) -> bool {
        UnitAIUpdate::get_treat_as_aircraft_for_loco_dist_to_goal(self)
    }

    fn update_goal_position(
        &mut self,
        goal: &Coord3D,
        layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        UnitAIUpdate::update_goal_position(self, goal, layer)
    }

    fn adjust_destination(&mut self, goal: &mut Coord3D) -> bool {
        UnitAIUpdate::adjust_destination(self, goal)
    }

    fn set_adjusts_destination(&mut self, adjust: bool) {
        UnitAIUpdate::set_adjusts_destination(self, adjust)
    }

    fn set_allow_invalid_position(
        &mut self,
        allow: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_allow_invalid_position(self, allow)
    }

    fn set_allow_chase(&mut self, allowed: bool) {
        UnitAIUpdate::set_allow_chase(self, allowed)
    }

    fn set_locomotor_upgrade(
        &mut self,
        enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_locomotor_upgrade(self, enabled)
    }

    fn choose_locomotor_set(
        &mut self,
        set: LocomotorSetType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::choose_locomotor_set(self, set)
    }

    fn set_ultra_accurate(
        &mut self,
        ultra: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_ultra_accurate(self, ultra)
    }

    fn set_precise_z_pos(
        &mut self,
        precise: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::set_precise_z_pos(self, precise)
    }

    fn get_preferred_height(&self) -> Option<Real> {
        UnitAIUpdate::get_preferred_height(self)
    }

    fn with_cur_locomotor(&self, f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {
        UnitAIUpdate::with_cur_locomotor(self, f);
    }
    fn with_cur_locomotor_mut(&mut self, f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {
        UnitAIUpdate::with_cur_locomotor_mut(self, f);
    }

    fn get_locomotor_set_clone(&self) -> Option<crate::locomotor::LocomotorSet> {
        UnitAIUpdate::get_locomotor_set_clone(self)
    }

    fn get_path_destination(&self) -> Option<Coord3D> {
        UnitAIUpdate::get_path_destination(self)
    }
    fn get_path_last_node(&self) -> Option<Coord3D> {
        UnitAIUpdate::get_path_last_node(self)
    }
    fn installed_path_last_layer(&self) -> Option<u8> {
        self.runtime.data.installed_path_last_layer()
    }
    fn get_retry_path(&self) -> bool {
        self.runtime.data.get_retry_path()
    }
    fn set_locomotor_goal_position_on_path(&mut self) {
        self.runtime.data.set_locomotor_goal_position_on_path()
    }
    fn get_adjusts_destination(&self) -> bool {
        if !self.is_allowed_to_adjust_destination() {
            return false;
        }
        let Some(unit) = get_unit_arc(self.runtime.unit_id) else {
            return true;
        };
        let Ok(guard) = unit.read() else {
            return true;
        };
        let Some(base) = guard.get_base_object() else {
            return true;
        };
        let Ok(obj) = base.read() else {
            return true;
        };
        !obj.test_status(crate::common::ObjectStatusTypes::Parachuting)
    }

    fn has_nonempty_path(&self) -> bool {
        UnitAIUpdate::has_nonempty_path(self)
    }
    fn peek_cached_point_on_path(&self) -> Option<Coord3D> {
        UnitAIUpdate::peek_cached_point_on_path(self)
    }

    fn get_locomotor_distance_to_goal_with_world(
        &mut self,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<Real, String> {
        UnitAIUpdate::get_locomotor_distance_to_goal_with_world(self, world)
    }
    fn get_locomotor_distance_to_goal(&mut self) -> Real {
        UnitAIUpdate::get_locomotor_distance_to_goal(self)
    }

    fn get_speed_for_owner_with_penalty(
        &self,
        owner: &Object,
        penalty: crate::locomotor::BodyDamageType,
    ) -> Result<Real, String> {
        let Some(loco) = self.runtime.data.locomotor_set.get_active() else {
            return Ok(0.0);
        };
        let condition = match owner.get_body_module() {
            Some(body) => to_locomotor_body_damage_type(
                body.try_lock()
                    .map_err(|_| "speed owner body unavailable")?
                    .get_damage_state(),
            ),
            None => crate::locomotor::BodyDamageType::Pristine,
        };
        Ok(loco.get_max_speed_with_penalty(condition, penalty))
    }
    fn get_speed(&self) -> f32 {
        UnitAIUpdate::get_speed(self)
    }

    fn get_last_command_source(&self) -> CommandSourceType {
        UnitAIUpdate::get_last_command_source(self)
    }

    fn set_last_command_source(&mut self, source: CommandSourceType) {
        UnitAIUpdate::set_last_command_source(self, source)
    }

    fn get_current_command(&self) -> Option<crate::ai::AiCommandType> {
        UnitAIUpdate::get_current_command(self)
    }

    fn get_pending_command_type(&self) -> Option<crate::ai::AiCommandType> {
        UnitAIUpdate::get_pending_command_type(self)
    }

    fn purge_pending_command(&mut self) {
        UnitAIUpdate::purge_pending_command(self)
    }

    fn is_taxiing_to_parking(&self) -> bool {
        UnitAIUpdate::is_taxiing_to_parking(self)
    }

    fn is_reloading(&self) -> bool {
        UnitAIUpdate::is_reloading(self)
    }

    fn is_clearing_mines(&self) -> bool {
        UnitAIUpdate::is_clearing_mines(self)
    }

    fn is_takeoff_or_landing_in_progress(&self) -> bool {
        UnitAIUpdate::is_takeoff_or_landing_in_progress(self)
    }

    fn get_current_state_id(&self) -> Option<u32> {
        UnitAIUpdate::get_current_state_id(self)
    }

    fn get_parking_offset(&self) -> Real {
        UnitAIUpdate::get_parking_offset(self)
    }

    fn keeps_parking_space_when_airborne(&self) -> bool {
        UnitAIUpdate::keeps_parking_space_when_airborne(self)
    }

    fn get_desired_speed(&self) -> Real {
        UnitAIUpdate::get_desired_speed(self)
    }

    fn set_desired_speed(&mut self, speed: Real) {
        UnitAIUpdate::set_desired_speed(self, speed)
    }

    fn is_in_rappel_state(&self) -> bool {
        UnitAIUpdate::is_in_rappel_state(self)
    }

    fn is_doing_combat_drop(&self) -> bool {
        UnitAIUpdate::is_doing_combat_drop(self)
    }

    fn is_aircraft_that_adjusts_destination(&self) -> bool {
        UnitAIUpdate::is_aircraft_that_adjusts_destination(self)
    }

    fn is_moving_away_from(&self, obj_id: ObjectID) -> bool {
        UnitAIUpdate::is_moving_away_from(self, obj_id)
    }

    fn set_ignore_collision_time(&mut self, duration_frames: UnsignedInt) {
        UnitAIUpdate::set_ignore_collision_time(self, duration_frames)
    }

    fn get_ignore_collisions_until(&self) -> UnsignedInt {
        UnitAIUpdate::get_ignore_collisions_until(self)
    }

    fn set_queue_for_path_time(&mut self, frames: UnsignedInt) {
        UnitAIUpdate::set_queue_for_path_time(self, frames)
    }

    fn set_queue_for_path_time_with_world(
        &mut self,
        frames: UnsignedInt,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_world_owner(world)
            .map_err(|error| error.to_string())?;
        let mut runtime = super::UnitAiStateRuntime {
            runtime: &mut self.runtime,
            parent_exists: self.ai_state_machine.is_some(),
            parent_state_id: None,
            world: Some(world),
            command_target: None,
        };
        crate::modules::ai_state_runtime::AiStateRuntime::set_queue_for_path_time_owned(
            &mut runtime,
            frames,
        )
    }
    fn ignore_obstacle(
        &mut self,
        obj_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ignore_obstacle(self, obj_id)
    }

    fn ignore_obstacle_id(
        &mut self,
        id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ignore_obstacle_id(self, id)
    }

    fn get_ignored_obstacle_id(&self) -> ObjectID {
        UnitAIUpdate::get_ignored_obstacle_id(self)
    }

    fn has_jet_ai_update(&self) -> bool {
        self.runtime.components.jet_ai.is_some()
    }

    fn is_ai_in_dead_state(&self) -> bool {
        UnitAIUpdate::is_ai_in_dead_state(self)
    }

    fn mark_as_dead(&mut self) {
        UnitAIUpdate::mark_as_dead(self)
    }

    fn mark_dead_owned(&mut self) -> Result<(), String> {
        self.runtime.data.ai_dead = true;
        Ok(())
    }

    fn set_is_recruitable(&mut self, recruitable: Bool) {
        UnitAIUpdate::set_is_recruitable(self, recruitable)
    }

    fn is_recruitable(&self) -> bool {
        self.runtime.data.is_recruitable()
    }

    fn get_goal_object_id(&self) -> ObjectID {
        UnitAIUpdate::get_goal_object_id(self)
    }

    fn set_goal_object(&mut self, obj_id: Option<ObjectID>) {
        UnitAIUpdate::set_goal_object(self, obj_id)
    }

    fn get_goal_position(&self) -> Option<Coord3D> {
        UnitAIUpdate::get_goal_position(self)
    }
    fn get_current_victim_pos(&self) -> Option<Coord3D> {
        UnitAIUpdate::get_current_victim_pos(self)
    }

    fn set_goal_position(&mut self, pos: Option<Coord3D>) {
        UnitAIUpdate::set_goal_position(self, pos)
    }

    /// C++ `AIUpdateInterface::joinTeam` (AIUpdate.cpp).
    ///
    /// After `clear()`, C++ `getCurrentStateID()` is `INVALID_STATE_ID` (NULL
    /// current state). `setState(INVALID)` then falls through to the default
    /// state. Port that literally — C++ does not read the teammate's state id.
    /// C++ `AIUpdateInterface::joinTeam` (AIUpdate.cpp).
    ///
    /// After `clear()`, C++ `getCurrentStateID()` is `INVALID_STATE_ID` (NULL
    /// current state). `setState(INVALID)` then falls through to the default
    /// state. Port that literally — C++ does not read the teammate's state id.
    fn join_team(&mut self) {
        UnitAIUpdate::join_team(self)
    }

    fn is_path_available(&self, destination: &Coord3D) -> bool {
        UnitAIUpdate::is_path_available(self, destination)
    }

    fn request_path(&mut self, destination: &Coord3D, _is_final_goal: bool) -> Result<(), String> {
        UnitAIUpdate::request_path(self, destination, _is_final_goal)
    }

    fn request_attack_path(
        &mut self,
        victim_id: ObjectID,
        victim_pos: &Coord3D,
    ) -> Result<(), String> {
        UnitAIUpdate::request_attack_path(self, victim_id, victim_pos)
    }

    fn request_approach_path(&mut self, destination: &Coord3D) -> Result<(), String> {
        UnitAIUpdate::request_approach_path(self, destination)
    }

    fn can_compute_quick_path(&self) -> bool {
        UnitAIUpdate::can_compute_quick_path(self)
    }

    fn compute_quick_path(&mut self, destination: &Coord3D) -> bool {
        UnitAIUpdate::compute_quick_path(self, destination)
    }

    fn is_quick_path_available(&self, destination: &Coord3D) -> bool {
        UnitAIUpdate::is_quick_path_available(self, destination)
    }

    fn is_valid_locomotor_position(&self, pos: &Coord3D) -> bool {
        UnitAIUpdate::is_valid_locomotor_position(self, pos)
    }

    fn need_to_rotate(&self) -> bool {
        UnitAIUpdate::need_to_rotate(self)
    }

    fn get_cur_locomotor_set_type(&self) -> LocomotorSetType {
        UnitAIUpdate::get_cur_locomotor_set_type(self)
    }

    fn has_locomotor_for_surface(&self, surface: crate::common::LocomotorSurfaceTypeMask) -> bool {
        UnitAIUpdate::has_locomotor_for_surface(self, surface)
    }

    fn get_cur_locomotor_speed(&self) -> Real {
        UnitAIUpdate::get_cur_locomotor_speed(self)
    }

    fn get_cur_max_blocked_speed(&self) -> Real {
        UnitAIUpdate::get_cur_max_blocked_speed(self)
    }

    fn set_cur_max_blocked_speed(&mut self, speed: Real) {
        UnitAIUpdate::set_cur_max_blocked_speed(self, speed)
    }

    fn set_locomotor_goal_none(&mut self) {
        UnitAIUpdate::set_locomotor_goal_none(self)
    }

    fn remove_pathfinder_goal(&mut self) {
        UnitAIUpdate::remove_stored_pathfinder_goal(self);
    }

    fn set_locomotor_goal_orientation(&mut self, angle: Real) {
        UnitAIUpdate::set_locomotor_goal_orientation(self, angle)
    }

    fn set_locomotor_goal_position_explicit(&mut self, pos: Coord3D) {
        UnitAIUpdate::set_locomotor_goal_position_explicit(self, pos)
    }

    fn friend_ending_move(&mut self) {
        UnitAIUpdate::friend_ending_move(self)
    }

    fn friend_starting_move(&mut self) {
        UnitAIUpdate::friend_starting_move(self)
    }

    fn evaluate_morale_bonus(&mut self) {
        UnitAIUpdate::evaluate_morale_bonus(self)
    }

    fn set_surrendered(&mut self, to_object_id: Option<ObjectID>, surrendered: bool) {
        UnitAIUpdate::set_surrendered(self, to_object_id, surrendered)
    }

    fn transfer_attack(&mut self, from_id: ObjectID, to_id: ObjectID) {
        UnitAIUpdate::transfer_attack(self, from_id, to_id)
    }

    fn is_surrendered(&self) -> bool {
        UnitAIUpdate::is_surrendered(self)
    }

    fn get_surrendered_player_index(&self) -> Option<PlayerIndex> {
        UnitAIUpdate::get_surrendered_player_index(self)
    }

    fn ai_move_to_position(
        &mut self,
        pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_move_to_position(self, pos)
    }

    fn ai_idle(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_idle(self)
    }

    fn ai_busy(
        &mut self,
        cmd_source: crate::ai::CommandSourceType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_busy(self, cmd_source)
    }

    fn ai_attack_object(
        &mut self,
        target_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_attack_object(self, target_id)
    }

    fn ai_guard_position(
        &mut self,
        pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_guard_position(self, pos)
    }

    fn get_crate_id(&self) -> ObjectID {
        UnitAIUpdate::get_crate_id(self)
    }

    fn get_current_victim(&self) -> Option<ObjectID> {
        UnitAIUpdate::get_current_victim(self)
    }

    fn set_current_victim(&mut self, victim: Option<ObjectID>) {
        UnitAIUpdate::set_current_victim(self, victim)
    }

    fn check_for_crate_to_pickup_id(&mut self) -> ObjectID {
        UnitAIUpdate::check_for_crate_to_pickup_id(self)
    }

    fn get_next_mood_target_id(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
    ) -> ObjectID {
        UnitAIUpdate::get_next_mood_target_id(self, called_by_ai, called_during_idle)
    }

    fn get_next_mood_target_with_attack_state(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        is_attacking: bool,
    ) -> Option<Arc<RwLock<Object>>> {
        let id = UnitAIUpdate::get_next_mood_target_for_state(
            self,
            called_by_ai,
            called_during_idle,
            Some(is_attacking),
        );
        if id == INVALID_ID {
            None
        } else {
            TheGameLogic::find_object_by_id(id)
        }
    }

    fn get_next_mood_check_time(&self) -> u32 {
        UnitAIUpdate::get_next_mood_check_time(self)
    }

    fn reset_next_mood_check_time(&mut self) {
        UnitAIUpdate::reset_next_mood_check_time(self)
    }
    fn wake_up_and_attempt_to_target(&mut self) {
        UnitAIUpdate::wake_up_and_attempt_to_target(self)
    }
    fn validate_owned_idle(
        &self,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        let command = crate::ai::AiCommandParams::new(
            crate::ai::AiCommandType::Idle,
            crate::ai::CommandSourceType::FromAi,
        );
        self.validate_owned_command(&command, world)
            .map_err(|error| error.to_string())
    }
    fn validate_removed_move(&self, owner: &Arc<RwLock<Object>>) -> Result<(), String> {
        self.validate_owned_removal_callbacks(owner)?;
        self.validate_removed_parent_owned()
    }
    fn validate_removed_move_with_world(
        &self,
        owner: &Arc<RwLock<Object>>,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_owned_removal_callbacks_with_world(owner, world)?;
        self.validate_removed_parent_owned()
    }
    fn move_removed_with_world(
        &mut self,
        position: Coord3D,
        ignored: ObjectID,
        world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        let mut command = crate::ai::AiCommandParams::new(
            crate::ai::AiCommandType::MoveToPosition,
            crate::ai::CommandSourceType::FromAi,
        );
        command.pos = position;
        // CPP scatter calls ignoreObstacle before aiDoCommand's dead rejection.
        self.runtime
            .ignore_obstacle_id(ignored)
            .map_err(|error| error.to_string())?;
        self.execute_command_with_world(&command, world)
            .map_err(|error| error.to_string())
    }
    fn validate_owned_removal_callbacks(&self, owner: &Arc<RwLock<Object>>) -> Result<(), String> {
        self.validate_removal_identity_owned(owner)?;
        self.validate_owned_components(true, false)
            .map_err(|error| error.to_string())
    }
    fn validate_owned_removal_callbacks_with_world(
        &self,
        owner: &Arc<RwLock<Object>>,
        world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_removal_identity_owned(owner)?;
        let supplied_dozer = self.runtime.components.dozer_ai.is_some();
        if supplied_dozer {
            UnitAIUpdate::validate_dozer_delete_with_world(self, world)?;
        }
        self.validate_owned_components_with_world(world, true, supplied_dozer)
            .map_err(|error| error.to_string())
    }
    fn wake_up_and_attempt_to_target_at(&mut self, frame: u32) -> Result<(), String> {
        UnitAIUpdate::wake_up_and_attempt_to_target_at(self, frame);
        Ok(())
    }
    fn take_random_mood_offset(&mut self) -> bool {
        UnitAIUpdate::take_random_mood_offset(self)
    }

    fn set_next_mood_check_time(&mut self, frame: u32) {
        UnitAIUpdate::set_next_mood_check_time(self, frame)
    }
    fn can_auto_acquire(&self) -> bool {
        UnitAIUpdate::can_auto_acquire(self)
    }
    fn can_auto_acquire_while_stealthed(&self) -> bool {
        UnitAIUpdate::can_auto_acquire_while_stealthed(self)
    }
    fn can_auto_acquire_while_stealthed_for_source(&self, source: &crate::object::Object) -> bool {
        UnitAIUpdate::can_auto_acquire_while_stealthed_for_source(self, source)
    }

    fn get_mood_matrix_value(&self) -> u32 {
        UnitAIUpdate::get_mood_matrix_value(self)
    }

    fn get_mood_matrix_action_adjustment(&mut self, action: MoodMatrixAction) -> u32 {
        UnitAIUpdate::get_mood_matrix_action_adjustment(self, action)
    }

    fn notify_fired(&mut self) {
        UnitAIUpdate::notify_fired(self)
    }

    fn notify_new_victim_chosen(&mut self, victim: ObjectID) {
        UnitAIUpdate::notify_new_victim_chosen(self, victim)
    }

    fn is_weapon_slot_ok_to_fire(&self, _wslot: WeaponSlotType) -> Bool {
        UnitAIUpdate::is_weapon_slot_ok_to_fire(self, _wslot)
    }

    fn get_original_victim_pos(&self) -> Option<Coord3D> {
        UnitAIUpdate::get_original_victim_pos(self)
    }

    fn set_original_victim_pos(&mut self, pos: Option<Coord3D>) {
        UnitAIUpdate::set_original_victim_pos(self, pos)
    }

    fn is_in_attack_state(&self) -> bool {
        UnitAIUpdate::is_in_attack_state(self)
    }

    fn is_in_guard_idle_state(&self) -> bool {
        UnitAIUpdate::is_in_guard_idle_state(self)
    }

    fn set_temporary_state(&mut self, state: AIStateType, frame_limit: UnsignedInt) {
        UnitAIUpdate::set_temporary_state(self, state, frame_limit)
    }
    fn do_quick_exit(&mut self, path: &[Coord3D]) {
        UnitAIUpdate::do_quick_exit(self, path);
    }

    fn notify_crate(&mut self, crate_id: ObjectID) {
        UnitAIUpdate::notify_crate(self, crate_id)
    }

    fn notify_victim_is_dead(&mut self) {
        UnitAIUpdate::notify_victim_is_dead(self)
    }

    fn set_prior_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        UnitAIUpdate::set_prior_waypoint_id(self, waypoint_id)
    }

    fn set_current_waypoint_id(&mut self, waypoint_id: crate::waypoint::WaypointId) {
        UnitAIUpdate::set_current_waypoint_id(self, waypoint_id)
    }

    fn set_completed_waypoint_id(&mut self, waypoint_id: Option<crate::waypoint::WaypointId>) {
        UnitAIUpdate::set_completed_waypoint_id(self, waypoint_id)
    }

    fn get_completed_waypoint_id(&self) -> Option<crate::waypoint::WaypointId> {
        UnitAIUpdate::get_completed_waypoint_id(self)
    }

    fn get_supply_truck_ai_interface(&self) -> Option<&dyn crate::modules::SupplyTruckAIInterface> {
        UnitAIUpdate::get_supply_truck_ai_interface(self)
    }

    fn get_supply_truck_ai_interface_mut(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SupplyTruckAIInterface> {
        UnitAIUpdate::get_supply_truck_ai_interface_mut(self)
    }

    fn get_pow_truck_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::POWTruckAIUpdateInterface> {
        UnitAIUpdate::get_pow_truck_ai_update_interface(self)
    }

    fn get_hack_internet_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::HackInternetAIUpdateInterface> {
        UnitAIUpdate::get_hack_internet_ai_update_interface(self)
    }

    fn get_assault_transport_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::AssaultTransportAIUpdateInterface> {
        UnitAIUpdate::get_assault_transport_ai_update_interface(self)
    }

    fn get_worker_ai_update_interface_mut(
        &mut self,
    ) -> Option<&mut dyn crate::modules::WorkerAIUpdateInterface> {
        UnitAIUpdate::get_worker_ai_update_interface_mut(self)
    }

    fn get_dozer_ai_update_interface_mut(
        &mut self,
    ) -> Option<&mut dyn crate::modules::DozerAIUpdateInterface> {
        UnitAIUpdate::get_dozer_ai_update_interface_mut(self)
    }

    fn get_deliver_payload_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::DeliverPayloadAIUpdateInterface> {
        UnitAIUpdate::get_deliver_payload_ai_update_interface(self)
    }

    fn start_deliver_payload(
        &mut self,
        move_to_pos: &Coord3D,
        target_pos: &Coord3D,
        data: &crate::object::update::ai_update::deliver_payload_data::DeliverPayloadData,
    ) -> bool {
        let Some(mut delivery) = self.runtime.components.deliver_payload_ai.take() else {
            return false;
        };
        delivery.deliver_payload_with_ai(self, move_to_pos, target_pos, data);
        self.runtime.components.deliver_payload_ai = Some(delivery);
        true
    }

    fn start_deliver_payload_via_module_data(&mut self, move_to_pos: &Coord3D) -> bool {
        let Some(mut delivery) = self.runtime.components.deliver_payload_ai.take() else {
            return false;
        };
        delivery.deliver_payload_via_module_data_with_ai(self, move_to_pos);
        self.runtime.components.deliver_payload_ai = Some(delivery);
        true
    }

    fn ai_guard_object(
        &mut self,
        target_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        UnitAIUpdate::ai_guard_object(self, target_id)
    }

    fn ai_go_prone(&mut self, damage_info: &DamageInfo, _cmd_source: crate::ai::CommandSourceType) {
        UnitAIUpdate::ai_go_prone(self, damage_info, _cmd_source)
    }
}

#[cfg(test)]
impl UnitAIUpdate {
    /// Pin an existing future queue deadline as a saved runtime precondition.
    pub(crate) fn set_queue_deadline_for_test(&mut self, deadline: u32) {
        self.runtime.data.queue_for_path_frame = deadline;
    }
    pub(crate) fn queue_deadline_for_test(&self) -> u32 {
        self.runtime.data.queue_for_path_frame
    }
}
