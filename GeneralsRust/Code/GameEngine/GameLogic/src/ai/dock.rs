//! Stubbed AIDock module (signatures preserved for callers and `dock_context.rs`).


#[path = "dock_context.rs"]
mod execution;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AIDockState {
    Approach,
    WaitForClearance,
    AdvancePosition,
    MoveToEntry,
    MoveToDock,
    ProcessDock,
    MoveToExit,
    MoveToRally,
}

impl From<AIDockState> for u32 {
    fn from(state: AIDockState) -> u32 {
        match state {
            AIDockState::Approach => 0,
            AIDockState::WaitForClearance => 1,
            AIDockState::AdvancePosition => 2,
            AIDockState::MoveToEntry => 3,
            AIDockState::MoveToDock => 4,
            AIDockState::ProcessDock => 5,
            AIDockState::MoveToExit => 6,
            AIDockState::MoveToRally => 7,
        }
    }
}


#[cfg(test)]
#[path = "dock_owner_tests.rs"]
mod owner_tests;

#[cfg(test)]
pub(crate) fn with_started_test_machines(f: impl FnOnce(AIDockMachine, AIDockMachine)) {
    owner_tests::with_started_machine_pair(f);
}
