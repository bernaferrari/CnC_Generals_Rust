//! Typed rejection at a requested native world boundary, before its effects.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum NativeBoundaryFailure {
    InstalledWorld(String),
    RetainedCandidate(String),
}
impl std::fmt::Display for NativeBoundaryFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InstalledWorld(reason) | Self::RetainedCandidate(reason) => {
                formatter.write_str(reason)
            }
        }
    }
}
impl std::error::Error for NativeBoundaryFailure {}

impl CnCGameEngine {
    /// Only an outstanding worker tick needs a barrier. Its completion can
    /// itself run a reset or a NewGame command after returning the world.
    pub(super) fn acquire_host_world(&mut self, operation: &str) -> Result<(), String> {
        if self.game_logic.try_host().is_some() {
            return Ok(());
        }
        let epoch = self.render.host_direct_visual_world_epoch;
        if !self.simulation.sim_worker.as_ref().is_some_and(|worker| worker.is_in_flight()) {
            return Err(format!("{operation}: simulation worker lost the active match"));
        }
        self.sync_sim_worker()?;
        if self.game_logic.try_host().is_none() {
            return Err(format!("{operation}: simulation worker did not return the match"));
        }
        if self.render.host_direct_visual_world_epoch != epoch {
            return Err(format!("{operation}: the requested match has already ended"));
        }
        Ok(())
    }

    pub(super) fn require_native_world_boundary(
        &mut self,
        operation: &str,
    ) -> std::result::Result<(), NativeBoundaryFailure> {
        self.acquire_host_world(operation)
            .map_err(NativeBoundaryFailure::InstalledWorld)?;
        let failure = if let Some(reason) = self.game_logic.object_retirement_error() {
            Some(NativeBoundaryFailure::InstalledWorld(reason.to_string()))
        } else if let Some(reason) = self.game_logic.team_creation_error() {
            Some(NativeBoundaryFailure::InstalledWorld(reason.to_string()))
        } else {
            self.transition.rejected_native_worlds
                .validate_admission()
                .err()
                .map(NativeBoundaryFailure::RetainedCandidate)
        };
        match failure {
            None => Ok(()),
            Some(failure) => {
                error!("Rejecting {operation}: {failure}; retaining failed native owner");
                // Normal Exiting may hide the loading overlay. It performs no
                // gameplay reset, menu admission, or native destructor retry.
                self.transition.pending_state = None;
                self.transition.current_state = GameState::Exiting;
                Err(failure)
            }
        }
    }
}
