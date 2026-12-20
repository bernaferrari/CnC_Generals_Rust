//! Supply and Economy compatibility shim.
//!
//! Runtime supply-gathering lives in `generals_sim::resource_gathering` and
//! `GeneralsRust/Code/Main/src/game_logic/host_supply_gather.rs`. This module
//! keeps the re-exports and minimal no-op stubs required by sealed
//! `crate::resource` and sibling `GameLogic` callers.

use std::sync::{Arc, RwLock};

use game_engine::common::thing::module::ModuleDataHandle;

use crate::ai::CommandSourceType;
use crate::modules::{AIUpdateInterface, SupplyTruckAIInterface, WorkerAIUpdateInterface};
use crate::object::Object;
use crate::state_machine::StateReturnType;

pub use generals_sim::resource_gathering::{
    DEFAULT_WAREHOUSE_MAX_DISTANCE_SQUARED, ResourceGatheringManager,
};

pub type ObjectID = u32;
pub type PlayerIndex = u32;
pub type Real = f32;

/// Matches C++ `GlobalData::m_baseValuePerSupplyBox`.
pub const BASE_VALUE_PER_SUPPLY_BOX: i32 = 100;

/// C++ `TheGameText->fetch("GUI:AddCash")` of `world`'s engine, formatted
/// with the deposit value.
pub fn format_gui_add_cash(
    world: Option<&Arc<crate::system::engine_stores::WorldServices>>,
    value: u32,
) -> String {
    let template = crate::helpers::TheGameText::fetch_from(world, "GUI:AddCash");
    if template.contains("%d") {
        template.replace("%d", &value.to_string())
    } else if template.contains("%i") {
        template.replace("%i", &value.to_string())
    } else if template.is_empty() || template == "GUI:AddCash" {
        format!("+${value}")
    } else {
        format!("{template}{value}")
    }
}

/// Player's money account retained for `crate::economy::EconomyManager`.
#[derive(Debug)]
pub struct Money {
    money: u32,
    player_index: PlayerIndex,
}

impl Money {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self { money: starting_money, player_index }
    }
}

/// Player's supply management wrapper retained for `crate::economy::EconomyManager`.
#[derive(Debug)]
pub struct PlayerSupplyManager {
    money: Money,
    resource_manager: ResourceGatheringManager,
}

impl PlayerSupplyManager {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self {
            money: Money::new(player_index, starting_money),
            resource_manager: ResourceGatheringManager::new(),
        }
    }
    pub fn get_money(&self) -> &Money { &self.money }
    pub fn get_resource_manager(&self) -> &ResourceGatheringManager { &self.resource_manager }
}

/// C++ `SupplyTruckAIUpdate.h` state IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum SupplyTruckState {
    Idle = 0,
    Busy = 1,
    Wanting = 2,
    Regrouping = 3,
    Docking = 4,
}

/// Supply truck AI update module data stub.
#[derive(Debug, Clone)]
pub struct SupplyTruckAIUpdateData {
    pub max_boxes: i32,
    pub warehouse_scan_distance: Real,
    pub warehouse_delay: u32,
    pub center_delay: u32,
    pub supplies_depleted_voice: String,
}

impl Default for SupplyTruckAIUpdateData {
    fn default() -> Self {
        Self {
            max_boxes: 0,
            warehouse_scan_distance: 100.0,
            warehouse_delay: 0,
            center_delay: 0,
            supplies_depleted_voice: String::new(),
        }
    }
}

/// Minimal no-op stub for `SupplyTruckAIUpdate`.
#[derive(Debug, Default)]
pub struct SupplyTruckAIUpdate;

impl SupplyTruckAIUpdate {
    pub fn new(_data: SupplyTruckAIUpdateData, _object_id: ObjectID, _player_index: PlayerIndex) -> Self { Self }
    pub fn new_with_module_data(_data: ModuleDataHandle, _object_id: ObjectID, _player_index: PlayerIndex) -> Self { Self }
    pub fn bind_owner(&mut self, _owner: &Arc<RwLock<Object>>) {}
    pub fn update_with_ai(&mut self, _ai: &mut dyn AIUpdateInterface, _availability: bool) -> StateReturnType {
        StateReturnType::Continue
    }
    pub fn private_idle(&mut self, _cmd_source: CommandSourceType) {}
    pub fn private_dock(&mut self, _dock_id: Option<ObjectID>, _cmd_source: CommandSourceType) {}
    pub fn lose_one_box(&mut self) -> bool { false }
    pub(crate) fn lose_one_box_with_drawable(
        &mut self,
        _drawable: Option<&RwLock<crate::object::drawable::Drawable>>,
    ) -> bool {
        false
    }
    pub fn gain_one_box(&mut self, _remaining_stock: i32) -> bool { false }
    pub fn get_upgraded_supply_boost(&self) -> u32 { 0 }
    pub fn is_currently_ferrying_supplies(&self) -> bool { false }
    pub fn is_available_for_supplying(&self) -> bool { true }
    pub fn get_preferred_dock(&self) -> Option<ObjectID> { None }
    pub fn set_force_wanting_state(&mut self, _force: bool) {}
    pub fn set_force_busy_state(&mut self, _force: bool) {}
    pub fn get_warehouse_scan_distance(&self, is_ai_player: bool) -> Real {
        if is_ai_player { 200.0 } else { 100.0 }
    }
    pub fn get_number_boxes(&self) -> i32 { 0 }
    pub fn get_state(&self) -> SupplyTruckState { SupplyTruckState::Idle }
}

impl SupplyTruckAIInterface for SupplyTruckAIUpdate {
    fn get_upgraded_supply_boost(&self) -> u32 { 0 }
}

/// Test observation snapshot retained for `WorkerAIUpdateInterface`.
#[cfg(test)]
#[derive(Debug, PartialEq)]
pub(crate) struct WorkerBuildOrderObservation {
    pub request_target: ObjectID,
    pub action_target: ObjectID,
    pub order_frame: u32,
    pub docks: [Option<crate::common::Coord3D>; 3],
    pub moving_to_dock: bool,
    pub build_sub_task: crate::object::update::ai_update::dozer_ai_update::DozerBuildSubTask,
}

/// Worker AI update module data stub.
#[derive(Debug, Clone)]
pub struct WorkerAIUpdateData {
    pub max_boxes: i32,
    pub warehouse_scan_distance: Real,
    pub warehouse_delay: u32,
    pub center_delay: u32,
    pub supplies_depleted_voice: String,
    pub repair_health_percent_per_second: Real,
    pub bored_time: Real,
    pub bored_range: Real,
    pub upgraded_supply_boost: u32,
}

impl Default for WorkerAIUpdateData {
    fn default() -> Self {
        Self {
            max_boxes: 0,
            warehouse_scan_distance: 100.0,
            warehouse_delay: 0,
            center_delay: 0,
            supplies_depleted_voice: String::new(),
            repair_health_percent_per_second: 0.0,
            bored_time: 0.0,
            bored_range: 0.0,
            upgraded_supply_boost: 0,
        }
    }
}

/// Minimal no-op stub for `WorkerAIUpdate`.
#[derive(Debug, Default)]
pub struct WorkerAIUpdate;

impl WorkerAIUpdate {
    pub fn new(_data: WorkerAIUpdateData, _object_id: ObjectID, _player_index: PlayerIndex) -> Self { Self }
    pub fn new_with_module_data(_data: ModuleDataHandle, _object_id: ObjectID, _player_index: PlayerIndex) -> Self { Self }
    pub fn bind_owner(&mut self, _owner: &Arc<RwLock<Object>>) {}
    pub fn update_with_ai(&mut self, _ai: &mut dyn AIUpdateInterface) -> StateReturnType {
        StateReturnType::Continue
    }
    pub fn private_idle(&mut self, _cmd_source: CommandSourceType) {}
    pub fn private_dock(&mut self, _dock_id: Option<ObjectID>, _cmd_source: CommandSourceType) {}
    pub fn set_repair_target(&mut self, _target_id: ObjectID, _cmd_source: CommandSourceType, _owner_airborne: bool) {}
    pub fn set_resume_construction_target(&mut self, _target_id: ObjectID, _cmd_source: CommandSourceType, _owner_airborne: bool) {}
    pub fn drop_all_boxes_if_carrying(&mut self) {}
}

impl SupplyTruckAIInterface for WorkerAIUpdate {
    fn get_upgraded_supply_boost(&self) -> u32 { 0 }
}

impl WorkerAIUpdateInterface for WorkerAIUpdate {}
