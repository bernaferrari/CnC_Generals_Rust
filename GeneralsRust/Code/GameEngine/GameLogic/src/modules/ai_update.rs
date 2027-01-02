// AIUpdateInterface trait
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

/// AI update interface (matching C++ AIUpdateInterface)
pub(crate) trait AIUpdateInterface: Send + Sync + std::fmt::Debug {
    /// Inspect the actual installed runtime in bounded lifecycle regressions.
    #[cfg(test)]
    fn unit_ai_for_test(&mut self) -> Option<&mut crate::object::unit::UnitAIUpdate> {
        None
    }

    /// Check if the object is moving
    fn is_moving(&self) -> bool;
    /// Check if the object is idle
    fn is_idle(&self) -> bool;

    /// Borrow the current member without mutating its instance state.
    fn with_cur_locomotor(&self, _f: &mut dyn FnMut(&crate::locomotor::Locomotor)) {}
    /// Get the destination of the active path (matches C++ AIUpdateInterface::getPath last node).
    fn get_path_destination(&self) -> Option<Coord3D> {
        None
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

    /// Clear locomotor goal (matches C++ AIUpdateInterface::setLocomotorGoalNone).
    fn set_locomotor_goal_none(&mut self) {
        self.destroy_path();
    }

    /// Check if this unit is surrendered (matches C++ AIUpdateInterface::isSurrendered).
    fn is_surrendered(&self) -> bool {
        false
    }

    /// Player index we surrendered to, if any (matches C++ AIUpdateInterface::getSurrenderedPlayerIndex).
    fn get_surrendered_player_index(&self) -> Option<PlayerIndex> {
        None
    }

    /// Provide a sneaky targeting offset (matches JetAIUpdate::getSneakyTargetingOffset).
    fn get_sneaky_targeting_offset(&self, _offset: &mut Coord3D) -> bool {
        false
    }

    /// Supply truck AI interface access
    fn get_supply_truck_ai_interface(&self) -> Option<&dyn SupplyTruckAIInterface> {
        None
    }
    /// Dozer AI update interface access
    fn get_dozer_ai_update_interface_mut(&mut self) -> Option<&mut dyn DozerAIUpdateInterface> {
        None
    }

    /// Clear any active pathing state.
    fn destroy_path(&mut self) {
        self.set_goal_object(None);
    }

    /// Set goal object (friend_setGoalObject parity).
    fn set_goal_object(&mut self, obj_id: Option<ObjectID>) {
        let _ = obj_id;
    }

    /// Snapshot of the unit's locomotor set for pathfinder queries
    /// (matches C++ `AIUpdateInterface::getLocomotorSet()`).
    fn get_locomotor_set_clone(&self) -> Option<crate::locomotor::LocomotorSet> {
        None
    }

    /// Check if a quick path exists to a destination (matches AIUpdateInterface::isQuickPathAvailable).
    fn is_quick_path_available(&self, _destination: &Coord3D) -> bool {
        false
    }

    /// Execute a command packet (matching C++ AIUpdateInterface::ExecuteCommand)
    fn execute_command(
        &mut self,
        _command: &crate::ai::AiCommandParams,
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

    /// Get attitude
    fn get_attitude(&self) -> AIAttitudeType {
        AIAttitudeType::Normal
    }

    /// Get turret rotation and pitch (matches C++ AIUpdateInterface::getTurretRotAndPitch).
    fn get_turret_rot_and_pitch(&self, _turret: TurretType) -> Option<(Real, Real)> {
        None
    }
}
