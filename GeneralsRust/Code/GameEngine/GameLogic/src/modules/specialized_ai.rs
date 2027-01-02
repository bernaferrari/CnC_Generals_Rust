// SupplyTruck, Worker, and Dozer AI interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

pub(crate) trait SupplyTruckAIInterface: Send + Sync {
    /// Get supplies count
    fn get_supplies_count(&self) -> Result<i32, Box<dyn std::error::Error + Send + Sync>> {
        Ok(0)
    }
    /// Number of boxes currently carried (matches C++ getNumberBoxes).
    fn get_number_boxes(&self) -> i32 {
        self.get_supplies_count().unwrap_or(0)
    }

    /// Check whether the truck is currently available for supplying.
    fn is_available_for_supplying(&self) -> bool {
        true
    }
}

/// Dozer AI update interface (build tasks).
pub(crate) trait DozerAIUpdateInterface: Send + Sync {

    #[cfg(test)]
    fn owned_state_observation_for_test(
        &self,
    ) -> Option<crate::object::update::ai_update::dozer_ai_update::owned_state::DozerOwnedObservation>
    {
        None
    }

    #[cfg(test)]
    fn construction_move_for_test(&self) -> Option<(crate::common::Coord3D, bool)> {
        None
    }

    #[cfg(test)]
    fn build_dock_sub_task_for_test(
        &self,
    ) -> crate::object::update::ai_update::dozer_ai_update::DozerBuildSubTask {
        crate::object::update::ai_update::dozer_ai_update::DozerBuildSubTask::SelectBuildDockLocation
    }

    #[cfg(test)]
    fn build_end_dock_for_test(&self) -> Option<crate::common::Coord3D> {
        None
    }

    /// Cancel an active or pending dozer task.
    fn cancel_task(&mut self, _task: crate::object::update::ai_update::dozer_ai_update::DozerTask) {
    }

    /// C++ DozerAIInterface::getCurrentTask
    fn get_current_task(&self) -> crate::object::update::ai_update::dozer_ai_update::DozerTask {
        crate::object::update::ai_update::dozer_ai_update::DozerTask::Invalid
    }
}
