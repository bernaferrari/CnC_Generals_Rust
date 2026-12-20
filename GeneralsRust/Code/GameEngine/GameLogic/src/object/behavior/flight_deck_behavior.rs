//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/FlightDeckBehavior.cpp`.
//!
//! Flight Deck Behavior Module
//!
//! Handles aircraft movement and parking behavior for aircraft carriers.
//! Manages runways, aircraft spacing, takeoff/landing sequences, and healing.
//!
//! Author: Kris Morness, May 2003 (Original C++)
//! Converted to Rust: 2025

use std::collections::VecDeque;
use std::sync::{Arc, RwLock};

use crate::ai::group::GuardMode;
use crate::ai::{AiCommandType, CommandSourceType, the_ai};
use crate::common::ThingTemplate;
use crate::common::{
    AsciiString, Bool, Coord3D, CoordOrigin, FROM_CENTER_2D, Int, LOGICFRAMES_PER_SECOND, Matrix3D,
    ModelConditionFlags, NEVER, ObjectID, ObjectStatusMaskType, Real, SECONDS_PER_LOGICFRAME_REAL,
    UnsignedInt,
};
use crate::helpers::{
    TheGameLogic, TheParticleSystemManager, ThePartitionManager, TheThingFactory,
};
use crate::modules::{
    AIUpdateInterfaceExt, BehaviorModuleInterface, DieModuleInterface,
    ExitDoorType as ModuleExitDoorType, ExitInterface as ModuleExitInterface,
    ProductionRallyBehavior, ProductionUpdateInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::behavior::behavior_module::{
    PPInfo as SharedPPInfo,
    ParkingPlaceBehaviorInterface as SharedParkingPlaceBehaviorInterface,
    RunwayReservationType as SharedRunwayReservationType, Team as SharedTeam,
};
use crate::object::{INVALID_ID as OBJECT_INVALID_ID, Object as GameObject};
use crate::template::ObjectTemplate;
use crate::weapon::NO_MAX_SHOTS_LIMIT;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType, Thing as ModuleThing};
use glam::EulerRot;
use std::any::Any;

mod launch_orders;
mod lifecycle;
mod module_interfaces;
mod parking_reservations;

#[cfg(test)]
mod tests;

pub use generals_sim::object::flight_deck_behavior::{
    FlightDeckBehaviorModuleData, MAX_RUNWAYS, RunwayDefinition,
};

/// Invalid object ID constant
pub const INVALID_OBJECT_ID: ObjectID = OBJECT_INVALID_ID;

#[derive(Debug, Clone, Copy)]
struct HealingInfo {
    object_id: ObjectID,
    heal_start_frame: UnsignedInt,
}

/// Result type for behavior operations
pub type BehaviorResult<T> = Result<T, BehaviorError>;

/// Error types for behavior operations
#[derive(Debug, thiserror::Error)]
pub enum BehaviorError {
    #[error("Object not found: {id}")]
    ObjectNotFound { id: ObjectID },
    #[error("No available parking space")]
    NoAvailableParkingSpace,
    #[error("No available runway")]
    NoAvailableRunway,
}

/// Parking space information (matches C++ FlightDeckInfo).
#[derive(Debug, Clone)]
struct ParkingSpace {
    pub object_id: ObjectID,
    pub position: Coord3D,
    pub orientation: f32,
    pub runway_index: usize,
}

/// Runway information (matches C++ RunwayInfo).
#[derive(Debug, Clone)]
struct Runway {
    pub start: Coord3D,
    pub start_transform: Matrix3D,
    pub end: Coord3D,
    pub landing_start: Coord3D,
    pub landing_end: Coord3D,
    pub taxi_locations: Vec<Coord3D>,
    pub creation_locations: Vec<Coord3D>,
    pub start_orient: f32,
    pub in_use_by_for_takeoff: ObjectID,
    pub in_use_by_for_landing: ObjectID,
}

impl Default for Runway {
    fn default() -> Self {
        Self {
            start: Coord3D::origin(),
            start_transform: Matrix3D::IDENTITY,
            end: Coord3D::origin(),
            landing_start: Coord3D::origin(),
            landing_end: Coord3D::origin(),
            taxi_locations: Vec::new(),
            creation_locations: Vec::new(),
            start_orient: 0.0,
            in_use_by_for_takeoff: OBJECT_INVALID_ID,
            in_use_by_for_landing: OBJECT_INVALID_ID,
        }
    }
}

/// Flight deck behavior implementation with instance-owned runtime state
#[derive(Debug)]
pub struct FlightDeckBehavior {
    /// Configuration data
    config: game_engine::common::thing::module::ModuleDataView<FlightDeckBehaviorModuleData>,
    /// Template for aircraft creation
    thing_template: Option<Arc<dyn ThingTemplate>>,
    /// Internal state
    state: FlightDeckState,
    /// Cached taxi locations per runway (for returning references)
    taxi_locations_cache: Vec<Vec<Coord3D>>,
    /// Cached creation locations per runway (for returning references)
    creation_locations_cache: Vec<Vec<Coord3D>>,
    /// Designated command target (matches C++ carrier order propagation)
    designated_target: ObjectID,
    /// Designated command position
    designated_position: Coord3D,
    /// Designated command type
    designated_command: AiCommandType,
    /// Object ID this behavior belongs to
    object_id: ObjectID,
    /// Constructor wake. Not saved; C++ stores this on the update list, not in xfer.
    initial_wake_frame: UnsignedInt,
}

/// Internal state for the flight deck
#[derive(Debug, Clone)]
struct FlightDeckState {
    /// Parking spaces
    parking_spaces: Vec<ParkingSpace>,
    /// Runway information
    runways: Vec<Runway>,
    /// Objects being healed
    healing_objects: VecDeque<HealingInfo>,
    /// Next heal frame
    next_heal_frame: UnsignedInt,
    /// Next cleanup frame
    next_cleanup_frame: UnsignedInt,
    /// Started production frame
    started_production_frame: UnsignedInt,
    /// Next allowed production frame
    next_allowed_production_frame: UnsignedInt,
    /// Next launch wave frame per runway
    next_launch_wave_frame: [UnsignedInt; MAX_RUNWAYS],
    /// Ramp up completion frame per runway
    ramp_up_frame: [UnsignedInt; MAX_RUNWAYS],
    /// Catapult fire frame per runway
    catapult_system_frame: [UnsignedInt; MAX_RUNWAYS],
    /// Lower ramp frame per runway
    lower_ramp_frame: [UnsignedInt; MAX_RUNWAYS],
    /// Ramp state per runway
    ramp_up: [Bool; MAX_RUNWAYS],
    /// Whether bone locations have been resolved
    got_info: Bool,
}

/// Statistics for the flight deck
#[derive(Debug, Clone)]
pub struct FlightDeckStatistics {
    pub total_parking_spaces: usize,
    pub occupied_spaces: usize,
    pub available_spaces: usize,
    pub runway_count: usize,
    pub healing_count: usize,
}

/// Glue that exposes FlightDeckBehavior through the common Module trait.
pub struct FlightDeckBehaviorModule {
    behavior: FlightDeckBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl FlightDeckBehaviorModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.initial_wake_frame
    }

    pub fn new(
        behavior: FlightDeckBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut FlightDeckBehavior {
        &mut self.behavior
    }
}

/// Factory for creating FlightDeckBehavior instances
pub struct FlightDeckBehaviorFactory;

impl FlightDeckBehaviorFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<crate::object::Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<
        Box<dyn crate::modules::BehaviorModuleInterface>,
        Box<dyn std::error::Error + Send + Sync>,
    > {
        if !module_data.is::<FlightDeckBehaviorModuleData>() {
            return Err("Invalid module data type for FlightDeckBehavior".into());
        }

        let object_id = thing.read().map(|guard| guard.get_object_id()).unwrap_or(0);
        let behavior = FlightDeckBehavior::new_with_module_data(object_id, module_data);
        Ok(Box::new(behavior))
    }
}
