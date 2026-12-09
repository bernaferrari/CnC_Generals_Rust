// AIUpdateInterface trait
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// Target already borrowed for this synchronous AI command.
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct AiCommandTarget<'a> {
    pub(crate) object: &'a crate::object::Object,
    pub(crate) base_targeter: Option<crate::object::unit::BaseAimTargeter<'a>>,
}

/// Ephemeral completion handoff from the installed Dozer tick to its owning
/// frame driver. Weak handles preserve identity without retaining either
/// actor if a frame aborts. The handoff never crosses a frame or enters Xfer.
#[derive(Clone)]
pub struct OwnedDozerBuildCompletion {
    pub(crate) builder_id: crate::common::ObjectID,
    pub(crate) scaffold_id: crate::common::ObjectID,
    pub(crate) builder: std::sync::Weak<std::sync::RwLock<crate::object::Object>>,
    pub(crate) scaffold: std::sync::Weak<std::sync::RwLock<crate::object::Object>>,
    pub(crate) frame: u32,
    pub(crate) is_rebuild: bool,
    pub(crate) end_dock: Option<crate::common::Coord3D>,
}

/// AI update interface (matching C++ AIUpdateInterface)
pub trait AIUpdateInterface: Send + Sync + std::fmt::Debug {
    /// Read this frame's completion handoff so the caller can release its AI
    /// borrow before running the external effects.
    fn pending_owned_dozer_build_completion(&self) -> Option<OwnedDozerBuildCompletion> {
        None
    }
    /// Resume the exact completed Dozer after external completion callbacks.
    fn finish_owned_dozer_build_completion(
        &mut self,
        _receipt: &OwnedDozerBuildCompletion,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("installed AI has no owned Dozer completion continuation".into())
    }
    /// Stop the Dozer's owned construction loop after the receiving frame
    /// clears the scaffold's under-construction status.
    fn finish_dozer_building_sound(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Ok(())
    }
    /// Inspect the actual installed runtime in bounded lifecycle regressions.
    #[cfg(test)]
    fn unit_ai_for_test(&mut self) -> Option<&mut crate::object::unit::UnitAIUpdate> {
        None
    }

    /// Remove this AI's pathfind position and goal using its actual owner.
    fn remove_pathfind_occupancy(
        &mut self,
        _object: &crate::object::Object,
        _pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
    ) -> Result<(), String> {
        Err("installed AI does not admit pathfind occupancy removal".into())
    }

    /// Publish a committed native owner movement through this AI's live
    /// Pathfinder cursor. Callers provide the pre-move pose so the C++ integer
    /// XY threshold remains centralized with the owning cursor update.
    fn publish_pathfind_position_after_movement(
        &mut self,
        _object: &crate::object::Object,
        _previous: &Coord3D,
        _pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
        _ground_movement: bool,
        _interacts_with_bridge_end: bool,
    ) -> Result<(), String> {
        Err("installed AI does not admit native position publication".into())
    }
    fn is_doing_ground_movement_with_world(
        &self,
        _object: &crate::object::Object,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<bool, String> {
        Ok(self.is_doing_ground_movement())
    }

    /// C++ AIUpdate.h setFinalPosition writes existing AI state, not Object pose.
    fn set_final_position(&mut self, _position: &Coord3D) {}
    /// Inspect the exact scheduled callback domain without changing wake metadata.
    fn validate_scheduled_tick_with_world(
        &self,
        _world: &dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("scheduled AI owner callback domain unavailable".into())
    }
    fn update_scheduled_tick_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        Err("scheduled AI owner callback domain unavailable".into())
    }
    /// C++ AIUpdateInterface::onObjectCreated initializes the virtual state
    /// machine after module construction. Runtimes without that machine keep
    /// the default no-op.
    fn on_object_created(&mut self) {}

    /// Update AI logic
    fn update(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>>;
    /// Run the cached implementation with the driving world's explicit services.
    fn request_dozer_fortify_with_world(
        &mut self,
        _target: ObjectID,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI has no supplied Dozer request admission".into())
    }
    fn update_dozer_primary_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI has no supplied Dozer primary phase".into())
    }
    fn validate_dozer_delete_with_world(
        &self,
        _world: &dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI has no supplied Dozer deletion".into())
    }
    fn delete_dozer_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI has no supplied Dozer deletion".into())
    }
    fn update_idle_phase_sleep_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Err("supplied Idle phase sleep not admitted".into())
    }
    fn update_enter_phase_sleep_with_world(
        &mut self,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Err("supplied Enter phase sleep not admitted".into())
    }
    fn update_enter_phase_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("AI implementation does not support supplied world operations".into())
    }
    fn update_waypoint_phase_sleep_with_world(
        &mut self,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Err("supplied waypoint phase sleep not admitted".into())
    }
    fn update_follow_path_phase_sleep_with_world(
        &mut self,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        Err("supplied follow-path phase sleep not admitted".into())
    }
    fn update_waypoint_phase_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("AI implementation does not support supplied waypoint updates".into())
    }
    /// Execute one installed UnitAI POSITION_ON_PATH phase against its supplied world.
    fn update_locomotor_phase_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<game_engine::common::thing::update_module::UpdateSleepTime, String> {
        Err("AI implementation does not support supplied locomotion".into())
    }
    fn update_exit_phase_sleep_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<UpdateSleepTime, String> {
        Err("AI has no supplied Exit sleep phase".into())
    }
    fn update_exit_phase_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI does not admit owned exit phase".into())
    }
    fn complete_exit_body_with_world(
        &mut self,
        _expected: u32,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI does not admit owned exit completion".into())
    }
    fn execute_command_with_world(
        &mut self,
        _command: &crate::ai::AiCommandParams,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Err("AI implementation does not support supplied world commands".into())
    }
    /// Serialize live AIUpdate runtime state through the owning AIUpdate module.
    ///
    /// The default keeps test doubles and non-standard AI shims compatible; concrete
    /// gameplay AI implementations should override this when they own restorable state.
    fn validate_dozer_snapshot(&self) -> Result<(), String> {
        Err("AI runtime has no owned Dozer snapshot".into())
    }
    fn xfer_dozer_snapshot_tail(
        &mut self,
        _xfer: &mut dyn crate::common::xfer::Xfer,
    ) -> Result<(), String> {
        Err("AI runtime has no owned Dozer snapshot".into())
    }

    fn xfer_ai_update_state(&mut self, _xfer: &mut dyn Xfer) -> Result<bool, String> {
        Ok(false)
    }
    fn xfer_ai_update_state_with_locomotors(
        &mut self,
        _xfer: &mut dyn Xfer,
        _lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
    ) -> Result<bool, String> {
        Err("AI does not admit receiving locomotor definitions".into())
    }
    /// Version-aware form used by the owning module. Version five adds the
    /// non-Jet specialized AI tails; version four saves contain only the legacy
    /// Jet tail. Test doubles keep their legacy behavior through this default.
    fn xfer_ai_update_state_for_version(
        &mut self,
        xfer: &mut dyn Xfer,
        _ai_update_version: u8,
    ) -> Result<bool, String> {
        self.xfer_ai_update_state(xfer)
    }
    fn xfer_ai_update_state_with_locomotors_for_version(
        &mut self,
        xfer: &mut dyn Xfer,
        lookup: &mut crate::locomotor::LocomotorTemplateLookup<'_>,
        _ai_update_version: u8,
    ) -> Result<bool, String> {
        self.xfer_ai_update_state_with_locomotors(xfer, lookup)
    }
    fn load_post_process_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI does not admit supplied postload services".into())
    }
    /// C++ `AIUpdateInterface::loadPostProcess` path-cell rebuild.
    fn load_post_process_path_cells(&mut self) {}
    /// Restore installed Enter path occupancy using the exact driving owner.
    fn load_post_process_enter_with_world(
        &mut self,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("AI module does not support supplied Enter postload".into())
    }
    /// Admit only targeter/aim callbacks that do not discover ambient services.
    fn validate_owned_attack_target_callbacks(&self) -> Result<(), String> {
        Err("AI target callbacks have no supplied admission".into())
    }
    /// Check if the object is moving
    fn is_moving(&self) -> bool;
    /// Check if the object is idle
    fn is_idle(&self) -> bool;
    /// Apply AI-specific idle gates to the driving machine's exact virtual
    /// classification, without reacquiring that machine during its callback.
    fn is_idle_with_parent_state(&self, parent_is_idle: bool) -> bool {
        parent_is_idle
    }
    /// Check if the object is idle without pending-command suppression.
    fn is_idle_unrestricted(&self) -> bool {
        self.is_idle()
    }
    /// Check if the object is currently attacking.
    fn is_attacking(&self) -> bool {
        false
    }
    /// Set movement target
    fn set_movement_target(&mut self, target: &Coord3D) -> Result<(), String>;
    /// Returns the locomotor preferred height if available.
    fn get_preferred_height(&self) -> Option<Real> {
        let mut height = None;
        self.with_cur_locomotor(&mut |loco| height = Some(loco.preferred_height));
        height
    }

    /// Borrow the current member without mutating its instance state.
    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {}
    /// Borrow the current mutable member. The simulation owner grants mutation.
    fn with_cur_locomotor_mut(&mut self, _f: &mut dyn FnMut(&mut crate::locomotor::Locomotor)) {}
    /// Get whether a locomotor path is active (matches C++ AIUpdateInterface::getPath).
    fn get_path(&self) -> Option<()> {
        self.get_path_destination().map(|_| ())
    }
    /// Get the destination of the active path (matches C++ AIUpdateInterface::getPath last node).
    fn get_path_destination(&self) -> Option<Coord3D> {
        None
    }
    /// C++ `getPath()->getLastNode()->getPosition()`. None when there is no path.
    fn get_path_last_node(&self) -> Option<Coord3D> {
        None
    }
    /// Last astar ordinal stored with the installed path. None means no layer record.
    fn installed_path_last_layer(&self) -> Option<u8> {
        None
    }
    fn get_retry_path(&self) -> bool {
        false
    }
    /// True only when a waypoint path exists. A destination alone is not a path.
    fn has_nonempty_path(&self) -> bool {
        false
    }
    /// C++ `AIUpdateInterface::getPath()->peekCachedPointOnPath` residual.
    /// Default: last node. Concrete AIs override to return the local lead point.
    fn peek_cached_point_on_path(&self) -> Option<Coord3D> {
        self.get_path_destination()
    }

    /// Get remaining distance to goal along locomotor path (matches C++ getLocomotorDistanceToGoal).
    fn get_locomotor_distance_to_goal_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<Real, String> {
        Err("AI implementation does not support supplied path distance".into())
    }
    fn get_locomotor_distance_to_goal(&mut self) -> Real {
        0.0
    }

    /// Get current enter/garrison target (matches C++ AIUpdateInterface::getEnterTarget).
    fn get_enter_target(&self) -> Option<ObjectID> {
        None
    }
    /// Get last command source
    fn get_last_command_source(&self) -> crate::ai::CommandSourceType {
        crate::ai::CommandSourceType::FromAi // Default to AI source
    }
    /// Set last command source (matches C++ friend_setLastCommandSource).
    fn set_last_command_source(&mut self, _source: crate::ai::CommandSourceType) {}
    /// Get current AI command (matches C++ AIUpdateInterface::getAIStateType for docking checks).
    fn get_current_command(&self) -> Option<AiCommandType> {
        None
    }
    /// Get pending AI command (matches C++ AIUpdateInterface::friend_getPendingCommandType).
    fn get_pending_command_type(&self) -> Option<AiCommandType> {
        None
    }
    /// Purge pending AI command (matches C++ AIUpdateInterface::friend_purgePendingCommand).
    fn purge_pending_command(&mut self) {}

    /// Clear locomotor goal (matches C++ AIUpdateInterface::setLocomotorGoalNone).
    fn set_locomotor_goal_none(&mut self) {
        self.destroy_path();
    }

    /// C++ `Pathfinder::removeGoal` using the unit's stored goal cell and layer.
    /// Default is a no-op. Not `set_locomotor_goal_none`.
    fn remove_pathfinder_goal(&mut self) {}

    /// Set locomotor goal orientation (matches C++ AIUpdateInterface::setLocomotorGoalOrientation).
    fn set_locomotor_goal_orientation(&mut self, angle: Real) {
        let _ = angle;
    }

    /// Set locomotor goal position explicitly (matches C++ AIUpdateInterface::setLocomotorGoalPositionExplicit).
    fn set_locomotor_goal_position_explicit(&mut self, pos: Coord3D) {
        let _ = pos;
    }
    /// C++ `AIUpdateInterface::setLocomotorGoalPositionOnPath`.
    /// Sets the goal type only. Does not copy a path point.
    fn set_locomotor_goal_position_on_path(&mut self) {}

    /// Notify AI that a move is ending (matches C++ friend_endingMove).
    fn friend_ending_move(&mut self) {
        let _ = self.is_blocked_and_stuck();
    }
    /// Notify AI that a move is starting (matches C++ friend_startingMove).
    fn friend_starting_move(&mut self) {
        self.set_blocked_and_stuck(false);
    }

    /// Set surrendered state (matches C++ AIUpdateInterface::setSurrendered).
    fn set_surrendered(&mut self, to_object_id: Option<ObjectID>, surrendered: bool) {
        let _ = (to_object_id, surrendered);
    }

    /// Check if this unit is surrendered (matches C++ AIUpdateInterface::isSurrendered).
    fn is_surrendered(&self) -> bool {
        false
    }

    /// Player index we surrendered to, if any (matches C++ AIUpdateInterface::getSurrenderedPlayerIndex).
    fn get_surrendered_player_index(&self) -> Option<PlayerIndex> {
        None
    }

    /// Whether the AI is allowed to adjust destination on the fly.
    fn is_allowed_to_adjust_destination(&self) -> bool {
        true
    }
    /// C++ `AIUpdateInterface::getAdjustsDestination`.
    fn get_adjusts_destination(&self) -> bool {
        self.is_allowed_to_adjust_destination()
    }

    /// Whether this aircraft should adjust destination (matches isAircraftThatAdjustsDestination).
    fn is_aircraft_that_adjusts_destination(&self) -> bool {
        false
    }

    /// Desired movement speed (matches C++ AIUpdateInterface::getDesiredSpeed).
    fn get_desired_speed(&self) -> Real {
        FAST_AS_POSSIBLE
    }

    /// Set desired movement speed (matches C++ AIUpdateInterface::setDesiredSpeed).
    fn set_desired_speed(&mut self, speed: Real) {
        let _ = speed;
    }

    /// Whether the unit is currently rappelling (AI_RAPPEL_INTO state support).
    fn is_in_rappel_state(&self) -> bool {
        false
    }

    /// Whether the unit is currently performing a combat drop (chinook AI support).
    fn is_doing_combat_drop(&self) -> bool {
        false
    }

    /// Whether this unit is moving out of the way of another unit (matches C++ isMovingAwayFrom).
    fn is_moving_away_from(&self, _obj_id: ObjectID) -> bool {
        false
    }

    /// Set a duration to ignore collisions (matches C++ setIgnoreCollisionTime).
    fn set_ignore_collision_time(&mut self, duration_frames: UnsignedInt) {
        let _ = duration_frames;
    }

    /// Frame until which collisions should be ignored.
    fn get_ignore_collisions_until(&self) -> UnsignedInt {
        0
    }

    /// Queue a pathfinding request after a delay (matches AIUpdateInterface::setQueueForPathTime).
    fn set_queue_for_path_time(&mut self, _frames: UnsignedInt) {}

    fn set_queue_for_path_time_with_world(
        &mut self,
        _frames: UnsignedInt,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("installed AI has no supplied queue-path scheduling operation".into())
    }
    /// Re-evaluate horde/nationalism/fanaticism morale bonuses (matches C++ evaluateMoraleBonus).
    fn evaluate_morale_bonus(&mut self) {
        let _ = self.get_current_victim();
    }

    /// Whether AI can move away from another unit (matches JetAIUpdate::isAllowedToMoveAwayFromUnit).
    fn is_allowed_to_move_away_from_unit(&self) -> bool {
        true
    }

    /// Provide a sneaky targeting offset (matches JetAIUpdate::getSneakyTargetingOffset).
    fn get_sneaky_targeting_offset(&self, _offset: &mut Coord3D) -> bool {
        false
    }

    /// Whether aim success is temporarily prevented (matches JetAIUpdate::isTemporarilyPreventingAimSuccess).
    fn is_temporarily_preventing_aim_success(&self) -> bool {
        false
    }

    /// Whether out of special return-to-base ammo (matches JetAIUpdate::isOutOfSpecialReloadAmmo).
    fn is_out_of_special_reload_ammo(&self) -> bool {
        false
    }

    /// Add or remove a targeter (matches C++ AIUpdateInterface::addTargeter).
    fn add_targeter(&mut self, _id: ObjectID, _add: bool) {}

    /// Whether turrets are linked (matches C++ AIUpdateInterface::areTurretsLinked).
    fn are_turrets_linked(&self) -> Bool {
        false
    }

    /// C++ `AIUpdateInterface::friend_getTurretSync`.
    fn friend_get_turret_sync(&self) -> TurretType {
        TurretType::Invalid
    }

    /// C++ `AIUpdateInterface::friend_setTurretSync`.
    fn friend_set_turret_sync(&mut self, _turret: TurretType) {}

    /// C++ `AIUpdateInterface::clearGuardTargetType`.
    fn clear_guard_target_type(&mut self) {}

    /// Set turret target object (matches C++ AIUpdateInterface::setTurretTargetObject).
    fn set_turret_target_object(
        &mut self,
        _turret: TurretType,
        _target_id: Option<ObjectID>,
        _force_attacking: bool,
    ) {
    }

    /// Set turret target position (matches C++ AIUpdateInterface::setTurretTargetPosition).
    fn set_turret_target_position(&mut self, turret: TurretType, pos: &Coord3D) {
        self.set_turret_target_object(turret, None, false);
        let _ = pos;
    }

    /// Whether to treat as aircraft for distance-to-goal (matches JetAIUpdate::getTreatAsAircraftForLocoDistToGoal).
    fn get_treat_as_aircraft_for_loco_dist_to_goal(&self) -> bool {
        true
    }

    /// Whether a contained object is free to exit (matches C++ AIUpdateInterface::getAiFreeToExit).
    fn get_ai_free_to_exit(&self, _exiter: &Object) -> crate::object::production::AIFreeToExitType {
        crate::object::production::AIFreeToExitType::FreeToExit
    }

    /// Checked instance callback at C++ AIExit's free-to-exit observation point.
    fn follow_contain_exit_with_world(
        &mut self,
        _ignore: ObjectID,
        _end: Coord3D,
        _rally: Option<Coord3D>,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("supplied numbered exit AI unsupported".into())
    }
    fn validate_contain_exit_occupancy_with_world(
        &self,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("supplied vehicle exit occupancy not admitted".into())
    }
    fn refresh_contain_exit_occupancy_with_world(
        &mut self,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("supplied vehicle exit occupancy not admitted".into())
    }
    fn quick_contain_exit_with_world(
        &mut self,
        _end: Coord3D,
        _rally: Option<Coord3D>,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("supplied quick exit AI unsupported".into())
    }

    fn update_follow_path_phase_with_world(
        &mut self,
        _world: &mut dyn ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("supplied FollowPath phase unsupported".into())
    }

    fn get_ai_free_to_exit_with_world(
        &self,
        _exiter: &Object,
        _world: &dyn ai_world::AiWorld,
    ) -> Result<crate::object::production::AIFreeToExitType, String> {
        Err("target AI does not admit supplied free-to-exit observation".into())
    }

    /// Mark this unit as demoralized for a duration in frames.
    /// Matches C++ AIUpdateInterface::setDemoralized.
    fn set_demoralized(&mut self, duration_frames: UnsignedInt) {
        let _ = duration_frames;
    }

    /// Transfer active attackers from one object to another (matches C++ transferAttack).
    fn transfer_attack(&mut self, from_id: ObjectID, to_id: ObjectID) {
        let _ = (from_id, to_id);
    }

    fn is_weapon_slot_on_turret_and_aiming_at_target(
        &self,
        _slot: crate::weapon::WeaponSlotType,
        _target: crate::common::ObjectID,
    ) -> bool {
        false
    }
    /// Check if dock is open
    fn is_dock_open(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }
    /// Returns whether the unit is taxiing to its parking position (matches JetAIUpdate::isTaxiingToParking).
    fn is_taxiing_to_parking(&self) -> bool {
        false
    }
    /// Returns whether the unit is reloading (matches JetAIUpdate::isReloading).
    fn is_reloading(&self) -> bool {
        false
    }
    /// Returns whether the unit is clearing mines (matches AIUpdateInterface::isClearingMines).
    fn is_clearing_mines(&self) -> Bool {
        false
    }
    /// Returns whether the unit is taking off or landing (matches JetAIUpdate::isTakeoffOrLandingInProgress).
    fn is_takeoff_or_landing_in_progress(&self) -> bool {
        false
    }

    /// Current AI state ID, if available (matches AIStateMachine::getCurrentStateID usage).
    fn get_current_state_id(&self) -> Option<u32> {
        None
    }
    /// Returns parking offset for jets (matches JetAIUpdate::friend_getParkingOffset).
    fn get_parking_offset(&self) -> Real {
        0.0
    }
    /// Returns whether jets keep parking space while airborne (matches JetAIUpdate::friend_keepsParkingSpaceWhenAirborne).
    fn keeps_parking_space_when_airborne(&self) -> bool {
        true
    }
    /// Cancel dock operation
    fn cancel_dock(
        &mut self,
        _obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    /// Supply truck AI interface access
    fn get_supply_truck_ai_interface(&self) -> Option<&dyn SupplyTruckAIInterface> {
        None
    }
    /// Mutable supply truck AI interface access
    fn get_supply_truck_ai_interface_mut(&mut self) -> Option<&mut dyn SupplyTruckAIInterface> {
        None
    }
    /// POW truck AI interface access
    fn get_pow_truck_ai_update_interface(&mut self) -> Option<&mut dyn POWTruckAIUpdateInterface> {
        None
    }
    /// Hack internet AI interface access
    fn get_hack_internet_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn HackInternetAIUpdateInterface> {
        None
    }
    /// Assault transport AI interface access
    fn get_assault_transport_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn AssaultTransportAIUpdateInterface> {
        None
    }
    /// Worker AI update interface access
    fn get_worker_ai_update_interface_mut(&mut self) -> Option<&mut dyn WorkerAIUpdateInterface> {
        None
    }
    /// Dozer AI update interface access
    fn get_dozer_ai_update_interface_mut(&mut self) -> Option<&mut dyn DozerAIUpdateInterface> {
        None
    }
    /// Deliver payload AI interface access
    fn get_deliver_payload_ai_update_interface(
        &mut self,
    ) -> Option<&mut dyn DeliverPayloadAIUpdateInterface> {
        None
    }
    /// Dispatch delivery without reacquiring an already borrowed parent AI.
    fn start_deliver_payload(
        &mut self,
        _move_to_pos: &Coord3D,
        _target_pos: &Coord3D,
        _data: &crate::object::update::ai_update::deliver_payload_data::DeliverPayloadData,
    ) -> bool {
        false
    }

    /// Dispatch the authored delivery data without reacquiring the parent AI.
    fn start_deliver_payload_via_module_data(&mut self, _move_to_pos: &Coord3D) -> bool {
        false
    }

    fn ignore_obstacle(
        &mut self,
        _obj_id: Option<ObjectID>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Borrow-first ignored-obstacle setter (ObjectID only).
    fn ignore_obstacle_id(
        &mut self,
        id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let _ = id;
        Ok(())
    }

    /// Get current ignored obstacle ID (matches AIUpdateInterface::getIgnoredObstacleID).
    fn get_ignored_obstacle_id(&self) -> ObjectID {
        crate::common::INVALID_ID
    }

    /// Whether this AI update owns a `JetAIUpdate` (matches `AIUpdateInterface::getJetAIUpdate() != NULL`).
    fn has_jet_ai_update(&self) -> bool {
        false
    }

    /// Apply bump speed limit logic when blocked (matches AIUpdateInterface::doLocomotor).
    fn apply_bump_speed_limit(&mut self, desired_speed: Real, _blocked: bool) -> Real {
        desired_speed
    }

    /// Set the current goal path index (used by waypoint rendering/debug UI).
    fn set_current_goal_path_index(
        &mut self,
        _index: i32,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Get the current goal path index (default -1).
    fn get_current_goal_path_index(&self) -> i32 {
        -1
    }

    /// Allow pathing through units (AIStates.cpp uses this in AIDockState).
    fn set_can_path_through_units(
        &mut self,
        _value: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Whether this unit can path through other units (matches AIUpdateInterface::getCanPathThroughUnits).
    fn get_can_path_through_units(&self) -> bool {
        false
    }

    /// Check if the unit is blocked and stuck (MoveOutOfTheWay uses this).
    fn is_blocked_and_stuck(&self) -> bool {
        false
    }

    /// Mark this unit as blocked this frame (matches AIUpdateInterface::m_isBlocked).
    fn set_is_blocked(&mut self, blocked: bool) {
        if !blocked {
            self.set_blocked_and_stuck(false);
        }
    }

    /// Mark this unit as blocked and stuck (matches AIUpdateInterface::m_isBlockedAndStuck).
    fn set_blocked_and_stuck(&mut self, _blocked: bool) {}

    /// Frames blocked for movement (matches AIUpdateInterface::getNumFramesBlocked).
    fn get_num_frames_blocked(&self) -> u32 {
        0
    }

    /// Clear any active pathing state.
    fn destroy_path(&mut self) {
        self.set_goal_object(None);
    }

    /// Clear move-out-of-way state (noop by default).
    fn clear_move_out_of_way(&mut self) {}

    /// Goal object id (for AI coordination).
    fn get_goal_object_id(&self) -> ObjectID {
        crate::common::INVALID_ID
    }
    /// Resolve goal object for the duration of a call.
    fn get_goal_object(&self) -> Option<Arc<RwLock<Object>>> {
        // Wave 340: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let id = self.get_goal_object_id();
        if id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
        }
    }

    /// Set goal object (friend_setGoalObject parity).
    fn set_goal_object(&mut self, obj_id: Option<ObjectID>) {
        let _ = obj_id;
    }

    /// Goal position from the AI state machine (matches C++ getGoalPosition).
    fn get_goal_position(&self) -> Option<Coord3D> {
        None
    }
    /// C++ `AIUpdateInterface::getCurrentVictimPos`. Goal only for a position attack.
    fn get_current_victim_pos(&self) -> Option<Coord3D> {
        None
    }

    /// Set goal position on the AI state machine (matches C++ setGoalPosition).
    fn set_goal_position(&mut self, pos: Option<Coord3D>) {
        let _ = pos;
    }

    /// C++ `AIUpdateInterface::joinTeam` — catch up to a live teammate.
    fn join_team(&mut self) {}

    /// Snapshot of the unit's locomotor set for pathfinder queries
    /// (matches C++ `AIUpdateInterface::getLocomotorSet()`).
    fn get_locomotor_set_clone(&self) -> Option<crate::locomotor::LocomotorSet> {
        None
    }

    /// Check if any path exists to a destination (matches AIUpdateInterface::isPathAvailable).
    fn is_path_available(&self, _destination: &Coord3D) -> bool {
        false
    }

    /// Request a path to a destination (matches AIUpdateInterface::requestPath).
    fn request_path(&mut self, _destination: &Coord3D, _is_final_goal: bool) -> Result<(), String> {
        Ok(())
    }

    /// Request a path to attack a victim (matches AIUpdateInterface::requestAttackPath).
    fn request_attack_path(
        &mut self,
        _victim_id: ObjectID,
        _victim_pos: &Coord3D,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Request an approach path (matches AIUpdateInterface::requestApproachPath).
    fn request_approach_path(&mut self, _destination: &Coord3D) -> Result<(), String> {
        Ok(())
    }

    /// Whether we can compute a quick path (matches AIUpdateInterface::canComputeQuickPath).
    fn can_compute_quick_path(&self) -> bool {
        false
    }

    /// Compute a quick path to destination (matches AIUpdateInterface::computeQuickPath).
    fn compute_quick_path(&mut self, _destination: &Coord3D) -> bool {
        false
    }

    /// Check if a quick path exists to a destination (matches AIUpdateInterface::isQuickPathAvailable).
    fn is_quick_path_available(&self, _destination: &Coord3D) -> bool {
        false
    }

    /// Check if a locomotor position is valid (matches AIUpdateInterface::isValidLocomotorPosition).
    fn is_valid_locomotor_position(&self, _pos: &Coord3D) -> bool {
        false
    }

    /// Whether the unit needs to rotate to align with its path (matches AIUpdateInterface::needToRotate).
    fn need_to_rotate(&self) -> bool {
        false
    }

    /// Current locomotor set type (matches AIUpdateInterface::getCurLocomotorSetType).
    fn get_cur_locomotor_set_type(&self) -> LocomotorSetType {
        LocomotorSetType::Invalid
    }

    /// Whether any locomotor supports the requested surface type.
    fn has_locomotor_for_surface(&self, _surface: crate::common::LocomotorSurfaceTypeMask) -> bool {
        false
    }

    /// Max locomotor speed for current damage condition (matches AIUpdateInterface::getCurLocomotorSpeed).
    fn get_cur_locomotor_speed(&self) -> Real {
        0.0
    }

    /// Current max blocked speed (matches AIUpdateInterface::m_curMaxBlockedSpeed).
    fn get_cur_max_blocked_speed(&self) -> Real {
        FAST_AS_POSSIBLE
    }

    /// Set current max blocked speed (matches AIUpdateInterface::m_curMaxBlockedSpeed).
    fn set_cur_max_blocked_speed(&mut self, speed: Real) {
        let _ = speed;
    }
    /// Get current crate ID (matching C++ AIUpdateInterface::getCrateID)
    fn get_crate_id(&self) -> ObjectID {
        crate::common::INVALID_ID
    }
    /// Get current victim target (matching C++ AIUpdateInterface::getCurrentVictim).
    fn get_current_victim(&self) -> Option<ObjectID> {
        None
    }
    /// Set current victim target (matching C++ AIUpdateInterface::setCurrentVictim).
    fn set_current_victim(&mut self, _victim: Option<ObjectID>) {}
    /// Check for crate to pick up (matching C++ AIUpdateInterface::checkForCrateToPickup)
    fn check_for_crate_to_pickup_id(&mut self) -> ObjectID {
        crate::common::INVALID_ID
    }
    fn check_for_crate_to_pickup(&mut self) -> Option<Arc<RwLock<Object>>> {
        // Consume the marker before attempting object resolution, matching C++.
        let id = self.check_for_crate_to_pickup_id();
        if id == crate::common::INVALID_ID {
            return None;
        }

        // Wave 340: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        crate::helpers::TheGameLogic::find_object_by_id(id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
    }
    /// Get next target based on mood/auto-acquire (matching C++ AIUpdateInterface::getNextMoodTarget)
    fn get_next_mood_target_id(
        &mut self,
        _use_existing_target: bool,
        _ignore_attacked: bool,
    ) -> ObjectID {
        crate::common::INVALID_ID
    }
    fn get_next_mood_target(
        &mut self,
        use_existing_target: bool,
        ignore_attacked: bool,
    ) -> Option<Arc<RwLock<Object>>> {
        // Wave 340: empty dual-world → None.
        if dual_world_registry_unavailable() {
            return None;
        }

        let id = self.get_next_mood_target_id(use_existing_target, ignore_attacked);
        if id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
        }
    }
    /// Same-call query from the active State body, which already owns the FSM.
    /// The classifier is the State's virtual result, never a cached enum guess.
    fn get_next_mood_target_with_attack_state(
        &mut self,
        called_by_ai: bool,
        called_during_idle: bool,
        _is_attacking: bool,
    ) -> Option<Arc<RwLock<Object>>> {
        self.get_next_mood_target(called_by_ai, called_during_idle)
    }
    /// Get next mood check time (matching C++ AIUpdateInterface::getNextMoodCheckTime)
    fn get_next_mood_check_time(&self) -> u32 {
        TheGameLogic::get_frame()
    }
    /// Reset next mood check time (matching C++ AIUpdateInterface::resetNextMoodCheckTime)
    fn reset_next_mood_check_time(&mut self) {}
    /// C++ AIUpdateInterface::wakeUpAndAttemptToTarget. Idle only; check this frame.
    fn wake_up_and_attempt_to_target(&mut self) {}
    /// Actual cached AI removal callbacks, validated against the retained owner.
    fn validate_owned_idle(
        &self,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("native idle not admitted".into())
    }
    fn validate_removed_move(&self, _owner: &Arc<RwLock<Object>>) -> Result<(), String> {
        Err("native removed motion not admitted".into())
    }
    fn validate_removed_move_with_world(
        &self,
        owner: &Arc<RwLock<Object>>,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_removed_move(owner)
    }
    fn move_removed_with_world(
        &mut self,
        _position: Coord3D,
        _ignored: ObjectID,
        _world: &mut dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        Err("native removed motion not admitted".into())
    }
    fn validate_owned_removal_callbacks(&self, _owner: &Arc<RwLock<Object>>) -> Result<(), String> {
        Err("AI removal callbacks have no supplied owner adapter".into())
    }
    fn validate_owned_removal_callbacks_with_world(
        &self,
        owner: &Arc<RwLock<Object>>,
        _world: &dyn crate::modules::ai_world::AiWorld,
    ) -> Result<(), String> {
        self.validate_owned_removal_callbacks(owner)
    }
    fn wake_up_and_attempt_to_target_at(&mut self, _frame: u32) -> Result<(), String> {
        Err("AI wake has no supplied frame adapter".into())
    }
    fn take_random_mood_offset(&mut self) -> bool {
        false
    }
    /// Set next mood check time (matching C++ AIUpdateInterface::setNextMoodCheckTime)
    fn set_next_mood_check_time(&mut self, _frame: u32) {}
    fn can_auto_acquire(&self) -> bool {
        false
    }
    fn can_auto_acquire_while_stealthed(&self) -> bool {
        true
    }
    /// Query using an already borrowed owner, avoiding re-entry into its lock.
    fn can_auto_acquire_while_stealthed_for_source(&self, _source: &Object) -> bool {
        self.can_auto_acquire_while_stealthed()
    }
    /// Get packed mood matrix parameters (matching C++ AIUpdateInterface::getMoodMatrixValue).
    fn get_mood_matrix_value(&self) -> u32 {
        0
    }
    /// Mood matrix action adjustment (matching C++ AIUpdateInterface::getMoodMatrixActionAdjustment)
    fn get_mood_matrix_action_adjustment(&mut self, _action: crate::ai::MoodMatrixAction) -> u32 {
        0
    }

    /// Notify AI that a shot has been fired (matches C++ AIAttackState::notifyFired).
    fn notify_fired(&mut self) {
        let _ = self.is_in_attack_state();
    }

    /// Notify AI that a new victim was chosen (matches C++ AIAttackState::notifyNewVictimChosen).
    fn notify_new_victim_chosen(&mut self, victim: ObjectID) {
        let _ = victim;
    }

    /// Whether a given weapon slot is allowed to fire for this attack (matches C++ isWeaponSlotOkToFire).
    fn is_weapon_slot_ok_to_fire(&self, _wslot: crate::weapon::WeaponSlotType) -> Bool {
        true
    }

    /// Original victim position for attack continuation (matches AIAttackState::getOriginalVictimPos).
    fn get_original_victim_pos(&self) -> Option<Coord3D> {
        None
    }

    /// Set original victim position for attack continuation.
    fn set_original_victim_pos(&mut self, _pos: Option<Coord3D>) {}

    /// Whether the current AI state machine is in an attack state.
    fn is_in_attack_state(&self) -> bool {
        false
    }

    /// Whether the current AI state machine is in guard idle.
    fn is_in_guard_idle_state(&self) -> bool {
        false
    }

    /// Set a temporary AI state (matches AIStateMachine::setTemporaryState).
    fn set_temporary_state(&mut self, _state: AIStateType, _frame_limit: UnsignedInt) {}
    /// C++ AIUpdateInterface::doQuickExit.
    fn do_quick_exit(&mut self, _path: &[Coord3D]) {}
    /// Notify AI about a crate created by this unit (matching C++ AIUpdateInterface::notifyCrate)
    fn notify_crate(&mut self, crate_id: ObjectID) {
        let _ = crate_id;
    }

    /// Notify AI that its current victim died (matches C++ AIUpdateInterface::notifyVictimIsDead).
    fn notify_victim_is_dead(&mut self) {
        self.set_goal_object(None);
    }
    /// Record prior waypoint ID (matching C++ setPriorWaypointID)
    fn set_prior_waypoint_id(&mut self, _waypoint_id: crate::waypoint::WaypointId) {}
    /// Record current waypoint ID (matching C++ setCurrentWaypointID)
    fn set_current_waypoint_id(&mut self, _waypoint_id: crate::waypoint::WaypointId) {}
    /// Record completed waypoint (matching C++ setCompletedWaypoint)
    fn set_completed_waypoint_id(&mut self, _waypoint_id: Option<crate::waypoint::WaypointId>) {}
    /// Get most recently completed waypoint (matching C++ getCompletedWaypoint)
    fn get_completed_waypoint_id(&self) -> Option<crate::waypoint::WaypointId> {
        None
    }

    /// Check if clear to advance
    fn is_clear_to_advance(
        &self,
        _obj_id: ObjectID,
        _approach_position: i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(true)
    }

    /// Reserve approach position
    fn reserve_approach_position(
        &mut self,
        _obj_id: ObjectID,
        _goal_pos: &mut Coord3D,
        _approach_pos: &mut i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(true)
    }

    /// Execute a command packet (matching C++ AIUpdateInterface::ExecuteCommand)
    fn execute_command(
        &mut self,
        _command: &crate::ai::AiCommandParams,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Run a synchronous command whose caller already holds its target.
    #[doc(hidden)]
    fn execute_command_with_target(
        &mut self,
        command: &crate::ai::AiCommandParams,
        _target: &crate::object::Object,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.execute_command(command)
    }

    #[doc(hidden)]
    fn execute_command_with_aim_target(
        &mut self,
        command: &crate::ai::AiCommandParams,
        target: AiCommandTarget<'_>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.execute_command_with_target(command, target.object)
    }

    /// Set locomotor upgrade flag (matching C++ AIUpdateInterface::setLocomotorUpgrade).
    fn set_locomotor_upgrade(
        &mut self,
        _enabled: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Allow AI-issued commands to chase targets (matching C++ AIUpdateInterface::setAllowedToChase).
    fn set_allow_chase(&mut self, allowed: bool) {
        let _ = allowed;
    }

    /// Select locomotor set (matching C++ AIUpdateInterface::chooseLocomotorSet).
    fn choose_locomotor_set(
        &mut self,
        _set: LocomotorSetType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Allow invalid positions (matching C++ Locomotor::setAllowInvalidPosition).
    fn set_allow_invalid_position(
        &mut self,
        _allow: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Toggle ultra-accurate pathing (matching C++ Locomotor::setUltraAccurate).
    fn set_ultra_accurate(
        &mut self,
        _ultra: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Toggle precise Z positioning for pathing (matching C++ Locomotor::setPreciseZPos).
    fn set_precise_z_pos(
        &mut self,
        _precise: bool,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// On approach reached
    fn on_approach_reached(
        &mut self,
        _obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Advance approach position
    fn advance_approach_position(
        &mut self,
        _obj_id: ObjectID,
        _goal_pos: &mut Coord3D,
        _approach_pos: &mut i32,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(true)
    }

    /// Check if clear to enter
    fn is_clear_to_enter(
        &self,
        _obj_id: ObjectID,
    ) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(true)
    }

    /// Get enter position
    fn get_enter_position(
        &self,
        _obj_id: ObjectID,
        _goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// On enter reached
    fn on_enter_reached(
        &mut self,
        _obj_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Get dock position
    fn get_dock_position(
        &self,
        _obj_id: ObjectID,
        _goal_pos: &mut Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Check if allow passthrough type
    fn is_allow_passthrough_type(&self) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        Ok(false)
    }

    /// Observe the supplied owner's speed with this session's movement rules.
    fn get_speed_for_owner_with_penalty(
        &self,
        _owner: &Object,
        _penalty: crate::locomotor::BodyDamageType,
    ) -> Result<Real, String> {
        Err("installed AI does not support supplied speed observation".into())
    }

    /// Get speed
    fn get_speed(&self) -> f32 {
        1.0
    }

    /// AI move to position
    fn ai_move_to_position(
        &mut self,
        _pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI move to and evacuate
    fn ai_move_to_and_evacuate(
        &mut self,
        _pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI idle
    fn ai_idle(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI hunt
    fn ai_hunt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI force attack object
    fn ai_force_attack_object(
        &mut self,
        _target_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI attack object
    fn ai_attack_object(
        &mut self,
        _target_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI attack position
    fn ai_attack_position(
        &mut self,
        _pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI guard position
    fn ai_guard_position(
        &mut self,
        _pos: &Coord3D,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// AI guard object
    fn ai_guard_object(
        &mut self,
        _target_id: ObjectID,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Trigger prone behavior (matching C++ AIUpdateInterface::privateGoProne)
    fn ai_go_prone(&mut self, _damage_info: &DamageInfo, _cmd_source: CommandSourceType) {
        // Default implementation does nothing
    }

    /// AI busy (matching C++ AIUpdateInterface::aiBusy)
    fn ai_busy(
        &mut self,
        _cmd_source: crate::ai::CommandSourceType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Check if busy
    fn is_busy(&self) -> bool {
        false
    }

    /// Set attitude
    fn set_attitude(
        &mut self,
        _attitude: AIAttitudeType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Set recruitable state (matches C++ AIUpdateInterface::setIsRecruitable).
    fn set_is_recruitable(&mut self, _recruitable: Bool) {}

    /// Get recruitable state (matches C++ AIUpdateInterface::isRecruitable).
    /// Default true: units without an override stay recruitable.
    fn is_recruitable(&self) -> bool {
        true
    }

    /// Get attitude
    fn get_attitude(&self) -> AIAttitudeType {
        AIAttitudeType::Normal
    }

    /// Check if AI is in dead state (used by slow death behaviors)
    fn is_ai_in_dead_state(&self) -> bool {
        false // Default: AI is not in dead state
    }

    /// Mark AI as dead (prevents other behaviors from handling death)
    fn mark_as_dead(&mut self) {
        // Default implementation does nothing - subclasses should track this state
    }

    /// Native die callbacks set the same latch; their driving scheduler owns wake admission.
    fn mark_dead_owned(&mut self) -> Result<(), String> {
        Err("native AI death latch is not admitted".into())
    }

    /// Get which turret is used for current weapon
    /// Matches C++ AIUpdateInterface::GetWhichTurretForCurWeapon
    fn get_which_turret_for_cur_weapon(&self) -> TurretType {
        TurretType::Invalid
    }
    /// C++ `AIUpdateInterface::getTurretTurnRate`. Nonzero means the turret aims itself.
    fn get_turret_turn_rate(&self, _turret: TurretType) -> f32 {
        0.0
    }

    /// Get which turret is used for a weapon slot
    /// Matches C++ AIUpdateInterface::GetWhichTurretForWeaponSlot
    fn get_which_turret_for_weapon_slot(&self, _slot: crate::weapon::WeaponSlotType) -> TurretType {
        TurretType::Invalid
    }

    /// Set turret enabled state
    /// Matches C++ AIUpdateInterface::SetTurretEnabled
    fn set_turret_enabled(&mut self, _turret: TurretType, _enabled: bool) {
        // Default implementation does nothing
    }

    /// Recenter turret to natural position
    /// Matches C++ AIUpdateInterface::RecenterTurret
    fn recenter_turret(&mut self, _turret: TurretType) {
        // Default implementation does nothing
    }

    /// Set extra distance used when following paths (matches AIUpdateInterface::setPathExtraDistance)
    fn set_path_extra_distance(
        &mut self,
        _distance: Real,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }

    /// Build a path from a waypoint chain (matches AIUpdateInterface::setPathFromWaypoint).
    fn set_path_from_waypoint(
        &mut self,
        _waypoint: &crate::waypoint::Waypoint,
        _group_offset: &Coord2D,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Check whether the waypoint queue is empty (used by waypoint path exact follow).
    fn is_waypoint_queue_empty(&self) -> bool {
        true
    }

    /// Check if AI is waiting for path (matches AIUpdateInterface::isWaitingForPath).
    /// C++ AIUpdateInterface::doPathfind — process queued path request.
    fn do_pathfind(&mut self) {}
    /// C++ `AIUpdateInterface::doPathfind(Pathfinder*)` callback, with the actual
    /// driving pathfinder borrowed synchronously by its queue.
    fn do_pathfind_with_pathfinder(
        &mut self,
        _pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
    ) {
        self.do_pathfind();
    }

    /// Complete a queued path using the driving batch observations.
    fn do_queued_pathfind_with_services(
        &mut self,
        _pathfinder: &mut crate::ai::pathfind_complete::PathfindingSystem,
        _observations: &mut crate::ai::pathfind_complete::QueuedPathObservations<'_>,
        _frame: u32,
    ) -> Result<bool, String> {
        Err("installed AI does not admit supplied path completion".into())
    }

    fn is_waiting_for_path(&self) -> bool {
        false
    }

    /// Append a goal position to the current path (used for off-map movement).
    fn append_goal_position_to_path(&mut self, _goal: &Coord3D) -> Result<(), String> {
        Ok(())
    }

    /// Replace current path with an explicit waypoint list (legacy-safe path support).
    fn set_path_from_coords(&mut self, _path: &[Coord3D]) -> Result<(), String> {
        Ok(())
    }

    /// Request a safe path away from a repulsor object (matches AIUpdateInterface::requestSafePath).
    fn request_safe_path(&mut self, _repulsor_id: ObjectID) -> Result<bool, String> {
        Ok(false)
    }

    /// Returns whether current movement is ground-based (matches AIUpdateInterface::isDoingGroundMovement).
    fn is_doing_ground_movement(&self) -> bool {
        true
    }

    /// Update pathfinding goal position for this unit.
    fn update_goal_position(
        &mut self,
        _goal: &Coord3D,
        _layer: crate::common::PathfindLayerEnum,
    ) -> Result<(), String> {
        Ok(())
    }

    /// Adjust destination to a nearby passable location (returns false if no adjustment found).
    fn adjust_destination(&mut self, _goal: &mut Coord3D) -> bool {
        true
    }

    /// Set whether path following should adjust destinations (matches AIInternalMoveToState logic).
    fn set_adjusts_destination(&mut self, adjust: bool) {
        let _ = adjust;
    }

    /// Check if turret is in natural position
    /// Matches C++ AIUpdateInterface::IsTurretInNaturalPosition
    fn is_turret_in_natural_position(&self, _turret: TurretType) -> bool {
        true // Default: assume turret is centered
    }

    /// Check if turret is enabled (matches C++ AIUpdateInterface::isTurretEnabled).
    fn is_turret_enabled(&self, _turret: TurretType) -> bool {
        true
    }

    /// Get turret rotation and pitch (matches C++ AIUpdateInterface::getTurretRotAndPitch).
    fn get_turret_rot_and_pitch(&self, _turret: TurretType) -> Option<(Real, Real)> {
        None
    }

    /// Turret angle in radians (matches C++ AIUpdateInterface::getTurretAngle).
    fn get_turret_angle(&self, _turret: TurretType) -> Real {
        self.get_turret_rot_and_pitch(_turret)
            .map(|(angle, _)| angle)
            .unwrap_or(0.0)
    }

    /// Turret pitch in radians (matches C++ AIUpdateInterface::getTurretPitch).
    fn get_turret_pitch(&self, _turret: TurretType) -> Real {
        self.get_turret_rot_and_pitch(_turret)
            .map(|(_, pitch)| pitch)
            .unwrap_or(0.0)
    }

    /// C++ parity: AIUpdateInterface::queueWaypoint() — store waypoint without starting execution
    fn queue_waypoint(&mut self, _pos: &Coord3D) {}

    /// C++ parity: AIUpdateInterface::executeWaypointQueue() — start the first queued waypoint
    fn execute_waypoint_queue(&mut self) {}

    /// C++ AIUpdateInterface::clearWaypointQueue — drop queued waypoints first.
    fn clear_waypoint_queue(&mut self) {}

    /// C++ AIUpdateInterface::processCollision (AIUpdate.cpp:1410-1566).
    /// Returns true if the physics collide should apply the force — normally
    /// not. Also determines whether the unit is blocked and, if so, stuck,
    /// and asks blocking infantry to move out of the way.
    fn process_collision(&mut self, object: &Object, other: &Object) -> bool {
        process_collision_impl(self, object, other)
    }

    /// C++ `m_blockedFrames` write (AIUpdate.cpp); pair of
    /// [`AIUpdateInterface::get_num_frames_blocked`].
    fn set_num_frames_blocked(&mut self, _frames: u32) {}
}

// ---------------------------------------------------------------------------
// C++ AIUpdateInterface::processCollision support (AIUpdate.cpp:1234-1566).
// The logic is object/AI state only, so it lives in free functions shared by
// the trait default method above.
// ---------------------------------------------------------------------------

/// Read-only snapshot of one participant in a unit/unit collision, matching
/// the state C++ reads through virtuals and Object accessors.
struct CollisionObjectState {
    id: ObjectID,
    position: Coord3D,
    direction: (Real, Real),
    velocity: Vec3D,
    has_physics: bool,
    is_infantry: bool,
    is_vehicle: bool,
    is_dozer: bool,
    moving: bool,
    ground: bool,
    dead: bool,
    path_destination: Option<Coord3D>,
    frames_blocked: u32,
    formation_id: FormationID,
}

fn collision_object_state<A: AIUpdateInterface + ?Sized>(
    obj: &Object,
    ai: &A,
) -> CollisionObjectState {
    let (velocity, has_physics) = obj
        .get_physics()
        .and_then(|physics| physics.access().ok().map(|physics| physics.get_velocity()))
        .map(|velocity| (velocity, true))
        .unwrap_or((Vec3D::ZERO, false));
    CollisionObjectState {
        id: obj.get_id(),
        position: *obj.get_position(),
        direction: obj.get_unit_direction_vector_2d(),
        velocity,
        has_physics,
        is_infantry: obj.is_kind_of(KindOf::Infantry),
        is_vehicle: obj.is_kind_of(KindOf::Vehicle),
        is_dozer: obj.is_kind_of(KindOf::Dozer),
        moving: ai.is_moving(),
        ground: ai.is_doing_ground_movement(),
        dead: ai.is_ai_in_dead_state(),
        path_destination: ai.get_path_destination(),
        frames_blocked: ai.get_num_frames_blocked(),
        formation_id: obj.get_formation_id(),
    }
}

fn collision_relative_angle(direction: (Real, Real), vector_to_target: (Real, Real)) -> Real {
    let facing_angle = direction.1.atan2(direction.0);
    let target_angle = vector_to_target.1.atan2(vector_to_target.0);
    let mut angle = target_angle - facing_angle;
    while angle > std::f32::consts::PI {
        angle -= std::f32::consts::PI * 2.0;
    }
    while angle < -std::f32::consts::PI {
        angle += std::f32::consts::PI * 2.0;
    }
    angle
}

/// C++ AIUpdateInterface::hasHigherPathPriority (AIUpdate.cpp).
fn collision_higher_path_priority(owner: &CollisionObjectState, other: &CollisionObjectState) -> bool {
    if owner.is_dozer && !other.is_dozer {
        return true;
    }
    if !owner.is_dozer && other.is_dozer {
        return false;
    }
    if owner.is_vehicle && other.is_infantry {
        return true;
    }
    if owner.is_infantry && other.is_vehicle {
        return false;
    }

    let dot = owner.direction.0 * other.direction.0 + owner.direction.1 * other.direction.1;
    if dot <= 0.0 {
        return owner.id < other.id;
    }

    let combined = (
        owner.direction.0 + other.direction.0,
        owner.direction.1 + other.direction.1,
    );
    let vector_to_other = (
        other.position.x - owner.position.x,
        other.position.y - owner.position.y,
    );
    let dot_product = combined.0 * vector_to_other.0 + combined.1 * vector_to_other.1;
    if dot_product > 0.0 {
        return false;
    }
    if dot_product < 0.0 {
        return true;
    }
    owner.id < other.id
}

/// C++ AIUpdateInterface::blockedBy (AIUpdate.cpp:1272-1398). `can_crush` is
/// `obj->canCrushOrSquish(other, TEST_CRUSH_OR_SQUISH)` computed by the
/// caller, which owns the object pair.
fn collision_blocked_by(
    owner: &CollisionObjectState,
    other: &CollisionObjectState,
    can_crush: bool,
) -> bool {
    if !owner.moving {
        return false;
    }
    // C++ ignores obstacles when within one pathfind cell of the final goal.
    if let Some(goal) = owner.path_destination {
        let dx = (goal.x - owner.position.x).abs();
        let dy = (goal.y - owner.position.y).abs();
        if dx < crate::path::PATHFIND_CELL_SIZE_F && dy < crate::path::PATHFIND_CELL_SIZE_F {
            return false;
        }
    }
    if can_crush {
        return false; // just run over them.
    }
    if !other.ground {
        return false; // can't be blocked if the other is airborne.
    }

    let dx = owner.position.x - other.position.x;
    let dy = owner.position.y - other.position.y;
    let cur_dist_sqr = dx * dx + dy * dy;

    let dot_dir = owner.direction.0 * other.direction.0 + owner.direction.1 * other.direction.1;
    if owner.is_infantry && other.is_infantry {
        // If we are crossing, just pass through.
        if dot_dir <= 0.25 {
            return false;
        }
    }

    let same_cell = crate::path::PATHFIND_CELL_SIZE_F * crate::path::PATHFIND_CELL_SIZE_F * 0.0001;
    if cur_dist_sqr < same_cell {
        // Somehow 2 units ended up on the same grid. Lowest path priority wins.
        return collision_higher_path_priority(owner, other);
    }

    if owner.frames_blocked > LOGICFRAMES_PER_SECOND && dot_dir <= 0.0 {
        return false;
    }

    let vector_to_other = (
        other.position.x - owner.position.x,
        other.position.y - owner.position.y,
    );
    let collision_angle = collision_relative_angle(owner.direction, vector_to_other);
    let other_angle = collision_relative_angle(other.direction, (-vector_to_other.0, -vector_to_other.1));
    if collision_angle > std::f32::consts::PI / 2.0 || collision_angle < -std::f32::consts::PI / 2.0 {
        return false; // we're moving away.
    }

    let mut angle_limit = std::f32::consts::PI / 4.0;
    if !other.moving {
        angle_limit *= 0.75;
    }
    if collision_angle > angle_limit || collision_angle < -angle_limit {
        if dot_dir <= 0.0 {
            return false;
        }
        if other.moving && (other_angle > angle_limit || other_angle < -angle_limit) {
            // See if we're running into each other.
            let adjusted_dx = dx + owner.direction.0 - other.direction.0;
            let adjusted_dy = dy + owner.direction.1 - other.direction.1;
            if cur_dist_sqr > adjusted_dx * adjusted_dx + adjusted_dy * adjusted_dy {
                if collision_higher_path_priority(owner, other) {
                    return false;
                }
            } else {
                return false;
            }
        } else {
            return false;
        }
    }

    !other.dead
}

/// C++ AIUpdateInterface::calculateMaxBlockedSpeed (AIUpdate.cpp:1234-1268).
fn collision_max_blocked_speed(
    owner: &CollisionObjectState,
    other: &CollisionObjectState,
    cur_max_blocked_speed: Real,
) -> Real {
    let mut vector_to_other = (
        other.position.x - owner.position.x,
        other.position.y - owner.position.y,
    );
    let length =
        (vector_to_other.0 * vector_to_other.0 + vector_to_other.1 * vector_to_other.1).sqrt();
    if length > 0.0 {
        vector_to_other.0 /= length;
        vector_to_other.1 /= length;
    }

    let dot_product = vector_to_other.0 * other.direction.0 + vector_to_other.1 * other.direction.1;
    if dot_product < 0.0 {
        return 0.0; // They are running into us.
    }
    if !other.has_physics {
        return cur_max_blocked_speed;
    }

    let mut other_velocity = other.velocity;
    other_velocity.z = 0.0;
    let away_speed = other_velocity.length() * dot_product;
    let towards_dot = vector_to_other.0 * owner.direction.0 + vector_to_other.1 * owner.direction.1;
    if towards_dot <= 0.0 {
        // Unexpected — we are moving away. Shouldn't be blocked.
        return cur_max_blocked_speed;
    }

    let mut max_speed = away_speed / towards_dot;
    if other.formation_id != FormationID::NONE && owner.formation_id == other.formation_id {
        max_speed *= 0.55; // don't let formations crowd each other.
    }
    max_speed.min(cur_max_blocked_speed)
}

/// C++ AIUpdateInterface::processCollision (AIUpdate.cpp:1410-1566). Generic
/// over the concrete AI so the trait default method can delegate with `Self`.
fn process_collision_impl<A: AIUpdateInterface + ?Sized>(
    ai: &mut A,
    object: &Object,
    other: &Object,
) -> bool {
    if ai.get_ignore_collisions_until() > TheGameLogic::get_frame() {
        return false;
    }
    if ai.get_can_path_through_units() {
        return false;
    }
    let Some(other_ai_arc) = other.get_ai() else {
        return false;
    };
    if !ai.is_doing_ground_movement() {
        return false;
    }

    let object_id = object.get_id();
    let self_moving = ai.is_moving();

    // Commands deferred until the other AI's lock is released. C++ issues
    // them inline; the Rust port cannot execute a command on one AI while
    // holding the other's mutex without risking lock-order inversion.
    let mut other_move_away_from_us = false;
    let mut self_move_away_from_other = false;
    let mut self_separate_idle = false;
    let mut other_separate_idle = false;

    {
        let Ok(other_ai) = other_ai_arc.try_lock() else {
            return false;
        };
        if !other_ai.is_doing_ground_movement() {
            return false;
        }
        let other_moving = other_ai.is_moving();

        if self_moving {
            let can_crush =
                object.can_crush_or_squish(other, crate::object::CrushSquishTestType::TestCrushOrSquish);
            let us = collision_object_state(object, ai);
            let them = collision_object_state(other, &*other_ai);
            if collision_blocked_by(&us, &them, can_crush) {
                // AIUpdate.cpp:1436-1442 — panicking infantry bounce before the
                // blocked latch.
                if object.is_kind_of(KindOf::Infantry)
                    && ai.get_current_state_id() == Some(crate::ai::states::AIStateType::Panic as u32)
                {
                    return true;
                }
                ai.set_is_blocked(true); // we are blocked.
                if other_moving && other_ai.is_waiting_for_path() {
                    return false; // let them get their path;
                }

                let max_speed =
                    collision_max_blocked_speed(&us, &them, ai.get_cur_max_blocked_speed());
                if max_speed < ai.get_cur_max_blocked_speed() {
                    ai.set_cur_max_blocked_speed(max_speed);
                }

                let mut shooed_infantry = false;
                if !other_ai.is_moving_away_from(object_id)
                    && other.is_kind_of(KindOf::Infantry)
                    && !object.is_kind_of(KindOf::Infantry)
                {
                    // Prevent busy units from being told to move out of the way!
                    if other.test_status(ObjectStatusTypes::IsUsingAbility) || other_ai.is_busy() {
                        return false;
                    }
                    other_move_away_from_us = true;
                    shooed_infantry = true;
                }

                if !shooed_infantry {
                    if ai.get_num_frames_blocked() == 0 {
                        ai.set_num_frames_blocked(1);
                    }
                    if !ai.need_to_rotate() {
                        // Already pointing in the right direction — may be stuck.
                        if !other_moving {
                            ai.set_blocked_and_stuck(true);
                            return false;
                        }
                        // See if other is blocked by us.
                        let other_crush =
                            other.can_crush_or_squish(object, crate::object::CrushSquishTestType::TestCrushOrSquish);
                        if collision_blocked_by(&them, &us, other_crush)
                            && !other_ai.need_to_rotate()
                        {
                            // Deadlocked. Lowest path priority gets out of the way.
                            if !collision_higher_path_priority(&us, &them) {
                                self_move_away_from_other = true;
                            }
                        }
                    } else {
                        // We are rotating, so don't accumulate blocked frames.
                        ai.set_num_frames_blocked(1);
                    }
                }
            }
        } else {
            if ai.is_ai_in_dead_state() {
                // Dead infantry get pushed around by crushers.
                if object.is_kind_of(KindOf::Infantry)
                    && other.can_crush_or_squish(object, crate::object::CrushSquishTestType::TestSquishOnly)
                {
                    return true;
                }
            }

            let dx = object.get_position().x - other.get_position().x;
            let dy = object.get_position().y - other.get_position().y;
            let cur_d_sqr = dx * dx + dy * dy;
            if !other_moving && cur_d_sqr < crate::path::PATHFIND_CELL_SIZE_F * crate::path::PATHFIND_CELL_SIZE_F * 0.25 {
                // Units ended up on top of each other; shouldn't happen.
                if ai.is_busy() {
                    return false;
                }
                if object.test_status(ObjectStatusTypes::IsUsingAbility) {
                    return false; // doing a special ability; shouldn't move now.
                }
                self_separate_idle = ai.is_idle();
                other_separate_idle = other_ai.is_idle();
            }
        }
    }

    if other_move_away_from_us {
        other_ai_arc.ai_move_away_from_unit(object_id, CommandSourceType::FromAi);
        return false;
    }
    if self_move_away_from_other {
        let mut params = AiCommandParams::new(AiCommandType::MoveAwayFromUnit, CommandSourceType::FromAi);
        params.obj = Some(other.get_id());
        let _ = ai.execute_command(&params);
        return false;
    }

    if self_separate_idle {
        let mut safe_position = *object.get_position();
        collision_adjust_to_possible_destination(ai, object, &mut safe_position);
        let mut params = AiCommandParams::new(AiCommandType::MoveToPosition, CommandSourceType::FromAi);
        params.pos = safe_position;
        let _ = ai.execute_command(&params);
    }
    if other_separate_idle {
        let mut other_pos = *other.get_position();
        if let Ok(other_ai) = other_ai_arc.try_lock() {
            let locomotors = other_ai.get_locomotor_set_clone();
            drop(other_ai);
            collision_adjust_with_locomotors(other, locomotors, &mut other_pos);
        }
        other_ai_arc.ai_move_to_position(&other_pos, false, CommandSourceType::FromAi);
    }

    false
}

/// C++ `TheAI->pathfinder()->adjustToPossibleDestination` for the overlap
/// separation branch. Best-effort: when no active world pathfinder or no
/// locomotor set is available the destination is left unchanged.
fn collision_adjust_to_possible_destination<A: AIUpdateInterface + ?Sized>(
    ai: &A,
    object: &Object,
    destination: &mut Coord3D,
) -> bool {
    let locomotors = ai.get_locomotor_set_clone();
    collision_adjust_with_locomotors(object, locomotors, destination)
}

fn collision_adjust_with_locomotors(
    object: &Object,
    locomotors: Option<crate::locomotor::LocomotorSet>,
    destination: &mut Coord3D,
) -> bool {
    let Some(locomotors) = locomotors else {
        return false;
    };
    let Some(handle) = crate::ai::active_pathfinder_handle() else {
        return false;
    };
    let Ok(pathfinder) = handle.try_read() else {
        return false;
    };
    pathfinder.adjust_possible_destination_for_object(
        object,
        &locomotors,
        INVALID_ID,
        false,
        destination,
        None,
    )
}
