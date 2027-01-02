//! Supply and Economy compatibility shim.
//!
//! Runtime supply-gathering lives in `generals_sim::resource_gathering` and
//! `GeneralsRust/Code/Main/src/game_logic/host_supply_gather.rs`. This module
//! keeps the re-exports and minimal no-op stubs required by sealed
//! `crate::resource` and sibling `GameLogic` callers.

pub(crate) use generals_sim::resource_gathering::ResourceGatheringManager;
