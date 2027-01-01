//! Runtime operations available while the parent machine is borrowed.
//! This capability owns no parent FSM or ambient active-world selection.
use super::*;

/// C++ `Pathfinder::snapClosestGoalPosition`, using the exact supplied owner
/// and the installed interface's own locomotor-set snapshot. Missing inputs
/// fail without changing the requested goal.
fn snap_closest_goal_position_with_interface(
    ai: &dyn AIUpdateInterface,
    owner: &crate::object::Object,
    goal: &mut Coord3D,
) -> bool {
    let Some(locomotor_set) = AIUpdateInterface::get_locomotor_set_clone(ai) else {
        return false;
    };
    let Some(ai_owner) = owner.observation_services().and_then(|world| world.core_ai()) else {
        return false;
    };
    let Some(pathfinder) = ai_owner
        .read()
        .ok()
        .and_then(|ai| ai.pathfinder())
    else {
        return false;
    };
    let Ok(pathfinder) = pathfinder.read() else {
        return false;
    };
    let surfaces = locomotor_set.valid_surfaces();
    let crusher = owner.get_crusher_level() > 0;
    let ignore = Some(ai.get_ignored_obstacle_id());
    let radius = owner.get_geometry_info().shape.bounding_circle_radius;
    let Some(position) = generals_sim::pathfinding::find_position_around_candidates(
        *goal, 0.0, radius + generals_sim::pathfinding::PATHFIND_CELL_SIZE_F, 0.0,
        |pos, _| pathfinder.valid_movement_position(surfaces, crusher, &pos, ignore).then_some(pos),
    ) else {
        return false;
    };
    *goal = position;
    true
}

pub(crate) trait AiStateRuntime {
    fn world(&self) -> Option<&dyn super::ai_world::AiWorld> {
        None
    }
    fn request_attack_path(&mut self, _victim: ObjectID, _pos: &Coord3D) -> Result<(), String> {
        Err("runtime does not admit owned attack path requests".into())
    }
    fn set_final_position(&mut self, _position: &Coord3D);
    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String>;
    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor));
    fn with_cur_locomotor_mut(&mut self, _f: &mut dyn FnMut(&mut crate::locomotor::Locomotor));
    fn get_path(&self) -> Option<()>;
    fn get_path_last_node(&self) -> Option<Coord3D>;
    fn installed_path_last_layer(&self) -> Option<u8>;
    fn get_retry_path(&self) -> bool;
    fn get_locomotor_distance_to_goal(&mut self, fallback_goal: Option<Coord3D>) -> Real;
    fn get_last_command_source(&self) -> crate::ai::CommandSourceType;
    fn set_locomotor_goal_none(&mut self);
    fn remove_pathfinder_goal(&mut self);
    fn set_locomotor_goal_position_on_path(&mut self);
    fn friend_ending_move(&mut self);
    fn friend_starting_move(&mut self);
    fn is_allowed_to_adjust_destination(&self) -> bool;
    fn set_desired_speed(&mut self, speed: Real);
    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        _slot: crate::weapon::WeaponSlotType,
        _target: crate::common::ObjectID,
    ) -> bool;
    fn is_blocked_and_stuck(&self) -> bool;
    fn get_num_frames_blocked(&self) -> u32;
    fn request_path(&mut self, _destination: &Coord3D, _is_final_goal: bool) -> Result<(), String>;
    fn can_compute_quick_path(&self) -> bool;
    fn set_path_extra_distance(
        &mut self,
        _distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    fn is_waiting_for_path(&self) -> bool;
    fn is_doing_ground_movement(&self) -> bool;
    fn update_goal_position(
        &mut self,
        _goal: &Coord3D,
        _layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String>;
    fn adjust_destination(&mut self, _goal: &mut Coord3D) -> bool;
    fn snap_closest_goal_position(
        &mut self,
        owner: &crate::object::Object,
        goal: &mut Coord3D,
    ) -> bool;
}

/// Borrow the existing installed-interface contract at a standalone boundary.
pub(crate) struct AiUpdateRuntimeAdapter<'a>(pub(crate) &'a mut dyn AIUpdateInterface);

impl AiStateRuntime for AiUpdateRuntimeAdapter<'_> {
    fn request_attack_path(&mut self, victim: ObjectID, pos: &Coord3D) -> Result<(), String> {
        AIUpdateInterface::request_attack_path(self.0, victim, pos)
    }
    fn set_final_position(&mut self, _position: &Coord3D) {
        AIUpdateInterface::set_final_position(self.0, _position)
    }
    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String> {
        AIUpdateInterface::set_movement_target(self.0, target)
    }
    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {
        AIUpdateInterface::with_cur_locomotor(self.0, _f)
    }
    fn with_cur_locomotor_mut(&mut self, _f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {
        AIUpdateInterface::with_cur_locomotor_mut(self.0, _f)
    }
    fn get_path(&self) -> Option<()> {
        AIUpdateInterface::get_path(self.0)
    }
    fn get_path_last_node(&self) -> Option<Coord3D> {
        AIUpdateInterface::get_path_last_node(self.0)
    }
    fn installed_path_last_layer(&self) -> Option<u8> {
        AIUpdateInterface::installed_path_last_layer(self.0)
    }
    fn get_retry_path(&self) -> bool {
        AIUpdateInterface::get_retry_path(self.0)
    }
    fn get_locomotor_distance_to_goal(&mut self, _fallback_goal: Option<Coord3D>) -> Real {
        AIUpdateInterface::get_locomotor_distance_to_goal(self.0)
    }
    fn get_last_command_source(&self) -> crate::ai::CommandSourceType {
        AIUpdateInterface::get_last_command_source(self.0)
    }
    fn set_locomotor_goal_none(&mut self) {
        AIUpdateInterface::set_locomotor_goal_none(self.0)
    }
    fn remove_pathfinder_goal(&mut self) {
        AIUpdateInterface::remove_pathfinder_goal(self.0)
    }
    fn set_locomotor_goal_position_on_path(&mut self) {
        AIUpdateInterface::set_locomotor_goal_position_on_path(self.0)
    }
    fn friend_ending_move(&mut self) {
        AIUpdateInterface::friend_ending_move(self.0)
    }
    fn friend_starting_move(&mut self) {
        AIUpdateInterface::friend_starting_move(self.0)
    }
    fn is_allowed_to_adjust_destination(&self) -> bool {
        AIUpdateInterface::is_allowed_to_adjust_destination(self.0)
    }
    fn set_desired_speed(&mut self, speed: Real) {
        AIUpdateInterface::set_desired_speed(self.0, speed)
    }
    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        _slot: crate::weapon::WeaponSlotType,
        _target: crate::common::ObjectID,
    ) -> bool {
        AIUpdateInterface::is_weapon_slot_on_turret_and_aiming_at_target(self.0, _slot, _target)
    }
    fn is_blocked_and_stuck(&self) -> bool {
        AIUpdateInterface::is_blocked_and_stuck(self.0)
    }
    fn get_num_frames_blocked(&self) -> u32 {
        AIUpdateInterface::get_num_frames_blocked(self.0)
    }
    fn request_path(&mut self, _destination: &Coord3D, _is_final_goal: bool) -> Result<(), String> {
        AIUpdateInterface::request_path(self.0, _destination, _is_final_goal)
    }
    fn can_compute_quick_path(&self) -> bool {
        AIUpdateInterface::can_compute_quick_path(self.0)
    }
    fn set_path_extra_distance(
        &mut self,
        _distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        AIUpdateInterface::set_path_extra_distance(self.0, _distance)
    }
    fn is_waiting_for_path(&self) -> bool {
        AIUpdateInterface::is_waiting_for_path(self.0)
    }
    fn is_doing_ground_movement(&self) -> bool {
        AIUpdateInterface::is_doing_ground_movement(self.0)
    }
    fn update_goal_position(
        &mut self,
        _goal: &Coord3D,
        _layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        AIUpdateInterface::update_goal_position(self.0, _goal, _layer)
    }
    fn adjust_destination(&mut self, _goal: &mut Coord3D) -> bool {
        AIUpdateInterface::adjust_destination(self.0, _goal)
    }
    fn snap_closest_goal_position(
        &mut self,
        owner: &crate::object::Object,
        goal: &mut Coord3D,
    ) -> bool {
        snap_closest_goal_position_with_interface(self.0, owner, goal)
    }
}

// Concrete existing interface implementations retain their exact operations.
// Native UnitAiState implements the capability directly after its field split.
impl<T: AIUpdateInterface> AiStateRuntime for T {
    fn set_final_position(&mut self, _position: &Coord3D) {
        AIUpdateInterface::set_final_position(self, _position)
    }
    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String> {
        AIUpdateInterface::set_movement_target(self, target)
    }
    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {
        AIUpdateInterface::with_cur_locomotor(self, _f)
    }
    fn with_cur_locomotor_mut(&mut self, _f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {
        AIUpdateInterface::with_cur_locomotor_mut(self, _f)
    }
    fn get_path(&self) -> Option<()> {
        AIUpdateInterface::get_path(self)
    }
    fn get_path_last_node(&self) -> Option<Coord3D> {
        AIUpdateInterface::get_path_last_node(self)
    }
    fn installed_path_last_layer(&self) -> Option<u8> {
        AIUpdateInterface::installed_path_last_layer(self)
    }
    fn get_retry_path(&self) -> bool {
        AIUpdateInterface::get_retry_path(self)
    }
    fn get_locomotor_distance_to_goal(&mut self, _fallback_goal: Option<Coord3D>) -> Real {
        AIUpdateInterface::get_locomotor_distance_to_goal(self)
    }
    fn get_last_command_source(&self) -> crate::ai::CommandSourceType {
        AIUpdateInterface::get_last_command_source(self)
    }
    fn set_locomotor_goal_none(&mut self) {
        AIUpdateInterface::set_locomotor_goal_none(self)
    }
    fn remove_pathfinder_goal(&mut self) {
        AIUpdateInterface::remove_pathfinder_goal(self)
    }
    fn set_locomotor_goal_position_on_path(&mut self) {
        AIUpdateInterface::set_locomotor_goal_position_on_path(self)
    }
    fn friend_ending_move(&mut self) {
        AIUpdateInterface::friend_ending_move(self)
    }
    fn friend_starting_move(&mut self) {
        AIUpdateInterface::friend_starting_move(self)
    }
    fn is_allowed_to_adjust_destination(&self) -> bool {
        AIUpdateInterface::is_allowed_to_adjust_destination(self)
    }
    fn set_desired_speed(&mut self, speed: Real) {
        AIUpdateInterface::set_desired_speed(self, speed)
    }
    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        _slot: crate::weapon::WeaponSlotType,
        _target: crate::common::ObjectID,
    ) -> bool {
        AIUpdateInterface::is_weapon_slot_on_turret_and_aiming_at_target(self, _slot, _target)
    }
    fn is_blocked_and_stuck(&self) -> bool {
        AIUpdateInterface::is_blocked_and_stuck(self)
    }
    fn get_num_frames_blocked(&self) -> u32 {
        AIUpdateInterface::get_num_frames_blocked(self)
    }
    fn request_path(&mut self, _destination: &Coord3D, _is_final_goal: bool) -> Result<(), String> {
        AIUpdateInterface::request_path(self, _destination, _is_final_goal)
    }
    fn can_compute_quick_path(&self) -> bool {
        AIUpdateInterface::can_compute_quick_path(self)
    }
    fn set_path_extra_distance(
        &mut self,
        _distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        AIUpdateInterface::set_path_extra_distance(self, _distance)
    }
    fn is_waiting_for_path(&self) -> bool {
        AIUpdateInterface::is_waiting_for_path(self)
    }
    fn is_doing_ground_movement(&self) -> bool {
        AIUpdateInterface::is_doing_ground_movement(self)
    }
    fn update_goal_position(
        &mut self,
        _goal: &Coord3D,
        _layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        AIUpdateInterface::update_goal_position(self, _goal, _layer)
    }
    fn adjust_destination(&mut self, _goal: &mut Coord3D) -> bool {
        AIUpdateInterface::adjust_destination(self, _goal)
    }
    fn snap_closest_goal_position(
        &mut self,
        owner: &crate::object::Object,
        goal: &mut Coord3D,
    ) -> bool {
        snap_closest_goal_position_with_interface(self, owner, goal)
    }
}
