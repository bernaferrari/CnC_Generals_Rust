//! Supply and Economy System
//!
//! Complete implementation of the C&C Generals supply collection and economy system.
//! Ports the C++ system from:
//! - SupplyCenterDockUpdate.cpp
//! - SupplyWarehouseDockUpdate.cpp
//! - SupplyTruckAIUpdate.cpp
//! - ResourceGatheringManager.cpp
//! - AutoDepositUpdate.cpp
//! - Player.cpp (money management)

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, RwLock};

use crate::action_manager::ActionManager;
use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::common::{
    AsciiString, Coord3D as LogicCoord3D, Coord3DExt, KindOf, ModelConditionFlags,
    SECONDS_PER_LOGICFRAME_REAL,
};
use crate::helpers::{
    FindPositionOptions, TheAudio, TheGameLogic, TheGameText, TheInGameUI, ThePartitionManager,
};
use crate::modules::{
    AIUpdateInterface, BodyModuleInterfaceExt, SupplyTruckAIInterface, WorkerAIUpdateInterface,
};
use crate::object::Object;
use crate::object::drawable::DrawableExt;
use crate::player::player_list;
use crate::resource;
use crate::state_machine::StateReturnType;
use game_engine::common::system::snapshot::Snapshotable;
use game_engine::common::system::xfer::{Xfer, XferVersion};

pub use generals_sim::resource_gathering::{
    DEFAULT_WAREHOUSE_MAX_DISTANCE_SQUARED, ResourceGatheringManager,
};

include!("types.rs");
include!("money.rs");
include!("warehouse.rs");
include!("center.rs");
include!("truck_states.rs");
include!("truck_ai.rs");
include!("auto_deposit.rs");
include!("piles.rs");
include!("worker.rs");
include!("player_snapshot.rs");
include!("tests.rs");

#[cfg(test)]
mod truck_state_tests;
