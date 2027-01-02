//! Supply and Economy compatibility shim.
//!
//! Runtime supply-gathering lives in `generals_sim::resource_gathering` and
//! `GeneralsRust/Code/Main/src/game_logic/host_supply_gather.rs`. This module
//! keeps the re-exports and minimal no-op stubs required by sealed
//! `crate::resource` and sibling `GameLogic` callers.




pub(crate) use generals_sim::resource_gathering::ResourceGatheringManager;

/// Test observation snapshot retained for `WorkerAIUpdateInterface`.
#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(crate) struct WorkerBuildOrderObservation {
    pub(crate) request_target: ObjectID,
    pub(crate) action_target: ObjectID,
    pub(crate) order_frame: u32,
    pub(crate) docks: [Option<crate::common::Coord3D>; 3],
    pub(crate) moving_to_dock: bool,
    pub(crate) build_sub_task: crate::object::update::ai_update::dozer_ai_update::DozerBuildSubTask,
}

