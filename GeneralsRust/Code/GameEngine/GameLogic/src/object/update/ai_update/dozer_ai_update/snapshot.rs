//! Validation for owned Dozer snapshot state.
use super::owned_state::build_is_admitted;
use super::*;

fn validate_snapshot(
    owner: &DozerTaskOwner<DozerTaskEntry, DozerDockPointInfo>,
) -> Result<(), String> {
    if !owner.primary.control.initialized {
        return Err(
            "Dozer snapshot requires initialized primary state-machine continuation".into(),
        );
    }
    let has_request = |task: DozerTask| owner.requests[task.as_index()].target_id != INVALID_ID;
    if has_request(DozerTask::Repair)
        || owner.current == DozerTask::Repair
        || owner.primary.state == PrimaryState::Repair
    {
        return Err("Dozer Repair snapshot continuation unavailable".into());
    }
    if (has_request(DozerTask::Build)
        || owner.current == DozerTask::Build
        || owner.primary.state == PrimaryState::Build)
        && !build_is_admitted(owner)
    {
        return Err(
            "Dozer Build snapshot requires an unlocked primary and matching Build request".into(),
        );
    }
    if owner
        .docks
        .iter()
        .flatten()
        .any(|dock| dock.valid && !dock.location.is_finite())
    {
        return Err("invalid saved Dozer dock position".into());
    }
    Ok(())
}

impl DozerAIUpdate {
    pub(crate) fn validate_owned_snapshot(&self) -> Result<(), String> {
        if self.pending_owned_completion.is_some() {
            return Err("Dozer snapshot taken during scaffold completion".into());
        }
        validate_snapshot(&self.task_owner)
    }
}
