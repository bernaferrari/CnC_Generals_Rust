//! BehaviorModule - Rust conversion of C++ BehaviorModule
//!
//! Base class for all behavior modules in the object system.
//! Author: Steven Johnson (C++ version)
//! Rust conversion: 2025

use crate::common::{Bool, Coord2D, Coord3D, CoordOrigin, Int, ObjectID, Real, UnsignedInt};
use crate::object::Object;
use std::result::Result;
use std::sync::{Arc, Mutex, RwLock};

pub use crate::modules::BehaviorModuleInterface;
pub use crate::modules::CountermeasuresBehaviorInterface;
use game_engine::common::thing::module::BaseModuleData;

/// Return the first INI value token after skipping any leading `"="`.
#[inline]
pub(crate) fn first_ini_value_token<'a>(tokens: &'a [&'a str]) -> Option<&'a str> {
    tokens.iter().copied().find(|token| *token != "=")
}

/// Return the first INI value token or `INIError::InvalidData` when absent.
#[inline]
pub(crate) fn required_ini_value<'a>(
    tokens: &'a [&'a str],
) -> Result<&'a str, game_engine::common::ini::INIError> {
    first_ini_value_token(tokens).ok_or(game_engine::common::ini::INIError::InvalidData)
}

/// Parse an unsigned-integer INI duration (milliseconds) into logic frames.
#[inline]
pub(crate) fn parse_ini_duration_frames(
    tokens: &[&str],
) -> Result<UnsignedInt, game_engine::common::ini::INIError> {
    game_engine::common::ini::INI::parse_duration_unsigned_int(required_ini_value(tokens)?)
}

/// Parse a required C++ `Yes`/`No` INI boolean into `setter`.
#[inline]
pub(crate) fn parse_ini_bool_field(
    _ini: &mut game_engine::common::ini::INI,
    setter: &mut impl FnMut(bool),
    tokens: &[&str],
) -> Result<(), game_engine::common::ini::INIError> {
    setter(game_engine::common::ini::INI::parse_bool(required_ini_value(tokens)?)?);
    Ok(())
}



/// C++ UpdateModule packs the absolute wake into the high 30 bits and
/// the fixed phase into the low two bits of its Xfer clock.
#[derive(Default)]
pub(crate) struct UpdateModuleClock(UnsignedInt);

impl UpdateModuleClock {
    pub(crate) fn wake_frame(&self) -> UnsignedInt {
        self.0 >> 2
    }

    pub(crate) fn set_wake(
        &mut self,
        frame: UnsignedInt,
        phase: crate::modules::SleepyUpdatePhase,
    ) {
        self.0 = (frame.min(UnsignedInt::MAX >> 2) << 2) | phase as UnsignedInt;
    }

}

pub trait SpyVisionUpdate: Send + Sync {
    fn activate_spy_vision(&mut self, _duration: UnsignedInt) {}

    fn set_disabled_until_frame(
        &mut self,
        _frame: UnsignedInt,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}

// Specialized behavior interfaces
pub trait ParkingPlaceBehaviorInterface: Send + Sync {
    fn should_reserve_door_when_queued(&self, thing_template: &ObjectTemplate) -> Bool;
    fn has_available_space_for(&self, thing_template: &ObjectTemplate) -> Bool;
    fn has_reserved_space(&self, id: ObjectID) -> Bool;
    fn get_space_index(&self, id: ObjectID) -> Int;
    fn reserve_space(&mut self, id: ObjectID, parking_offset: Real, info: &mut PPInfo) -> Bool;
    fn release_space(&mut self, id: ObjectID);
    fn reserve_runway(&mut self, id: ObjectID, for_landing: Bool) -> Bool;
    fn calc_pp_info(&self, id: ObjectID, info: &mut PPInfo);
    fn release_runway(&mut self, id: ObjectID);
    fn get_runway_count(&self) -> Int;
    fn get_runway_reservation(
        &mut self,
        r: Int,
        reservation_type: RunwayReservationType,
    ) -> ObjectID;
    fn transfer_runway_reservation_to_next_in_line_for_takeoff(&mut self, id: ObjectID);
    fn get_approach_height(&self) -> Real;
    fn get_landing_deck_height_offset(&self) -> Real;
    fn set_healee(&mut self, healee: Option<ObjectID>, add: Bool);
    fn kill_all_parked_units(&mut self);
    fn calc_best_parking_assignment(
        &mut self,
        id: ObjectID,
        pos: &mut Coord3D,
        old_index: Option<&mut Int>,
        new_index: Option<&mut Int>,
    ) -> Bool;
    fn get_taxi_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>>;
    fn get_creation_locations(&self, id: ObjectID) -> Option<&Vec<Coord3D>>;
}

/// Owner-coupled parked-unit control. This stays in GameLogic because the
/// operation mutates borrowed objects through a concrete team owner.
pub trait ParkingPlaceOwnerControlInterface: Send + Sync {
    fn defect_all_parked_units(&mut self, new_team: Arc<RwLock<Team>>, detection_time: UnsignedInt);
}

pub trait RebuildHoleBehaviorInterface: Send + Sync {
    fn start_rebuild_process(
        &mut self,
        rebuild_template: Arc<dyn crate::common::ThingTemplate>,
        spawner_id: ObjectID,
    );
    fn get_spawner_id(&self) -> ObjectID;
    fn get_reconstructed_building_id(&self) -> ObjectID;
    fn get_rebuild_template(&self) -> Option<Arc<dyn crate::common::ThingTemplate>>;
}

pub trait BridgeBehaviorInterface: Send + Sync {
    fn set_tower(&mut self, tower_type: BridgeTowerType, tower: Option<Arc<RwLock<Object>>>);
    fn get_tower_id(&self, tower_type: BridgeTowerType) -> ObjectID;
    fn create_scaffolding(&mut self);
    fn remove_scaffolding(&mut self);
    fn try_remove_scaffolding(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.remove_scaffolding();
        Ok(())
    }
    fn is_scaffold_in_motion(&self) -> Bool;
    fn is_scaffold_present(&self) -> Bool;
}

pub trait BridgeTowerBehaviorInterface: Send + Sync {
    fn set_bridge(&mut self, bridge: Option<Arc<RwLock<Object>>>);
    fn get_bridge_id(&self) -> ObjectID;
    fn set_tower_type(&mut self, tower_type: BridgeTowerType);
}

pub trait BridgeScaffoldBehaviorInterface: Send + Sync {
    fn set_positions(&mut self, create_pos: &Coord3D, rise_to_pos: &Coord3D, build_pos: &Coord3D);
    fn set_motion(&mut self, target_motion: ScaffoldTargetMotion);
    fn get_current_motion(&self) -> ScaffoldTargetMotion;
    fn reverse_motion(&mut self);
    fn set_lateral_speed(&mut self, lateral_speed: Real);
    fn set_vertical_speed(&mut self, vertical_speed: Real);
}

pub use game_engine::common::thing::module::OverchargeBehaviorInterface;

pub trait TransportPassengerInterface: Send + Sync {
    fn try_to_evacuate(&mut self, expose_stealthed_units: Bool) -> Bool;
}

pub trait CaveInterface: Send + Sync {
    fn try_to_set_cave_index(&mut self, new_index: Int);
    fn set_original_team(&mut self, old_team: Option<Arc<RwLock<Team>>>);
}

pub trait LandMineInterface: Send + Sync {
    fn set_scoot_parms(&mut self, start: &Coord3D, end: &Coord3D);
    fn disarm(&mut self);
}

// Supporting types shared with the Common module seam.
pub use game_engine::common::thing::module::{ParkingPlaceInfo as PPInfo, RunwayReservationType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeTowerType {
    North,
    South,
    East,
    West,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaffoldTargetMotion {
    Still,
    Rise,
    BuildAcross,
    TearDownAcross,
    Sink,
}

/// BehaviorModuleData - Configuration data for behavior modules
#[derive(Debug, Clone)]
pub struct BehaviorModuleData {
    pub base: BaseModuleData,
}

impl BehaviorModuleData {
    pub fn new() -> Self {
        Self {
            base: BaseModuleData::new(),
        }
    }
}

impl Default for BehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl game_engine::common::thing::module::ModuleData for BehaviorModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: game_engine::common::thing::module::NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
        self.base.get_module_tag_name_key()
    }
}


/// BehaviorModule - Base implementation for all behavior modules
pub struct BehaviorModule {
    pub object_id: ObjectID,
    pub module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl BehaviorModule {
    pub fn new(
        thing: Arc<RwLock<Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let object_id = thing
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(crate::common::INVALID_ID);
        Self {
            object_id,
            module_data,
        }
    }

    pub fn get_object_id(&self) -> crate::common::ObjectID {
        self.object_id
    }

    pub fn with_object<R>(&self, f: impl FnOnce(&Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.with_object(id, f)
    }

    pub fn with_object_mut<R>(&self, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::object::registry::OBJECT_REGISTRY.with_object_mut(id, f)
    }

    /// Short-lived Arc resolve; prefer `with_object` / `get_object_id`.
    pub fn get_object(&self) -> Option<Arc<RwLock<Object>>> {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return None;
        }
        crate::helpers::TheGameLogic::find_object_by_id(id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
    }
}

pub use crate::common::{ObjectTemplate, Team};
pub use game_engine::common::thing::module::ModuleType;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_behavior_module_creation() {
        // Test basic behavior module functionality
        // This would require mock implementations of dependencies
    }

    #[test]
    fn test_behavior_interfaces() {
        // Test interface functionality
    }
}
