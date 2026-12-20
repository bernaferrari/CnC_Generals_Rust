//! Authored module data for `ProductionUpdateBehavior`.

use std::any::Any;

use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Quantity modifier configuration.
/// Matches C++ `QuantityModifier` struct (`ProductionUpdate.h` lines 94-98).
#[derive(Debug, Clone)]
pub struct QuantityModifier {
    /// Template name (e.g., `"ChinaInfantryRedGuard"`).
    pub template_name: String,
    /// Quantity to produce (e.g., 4 for Red Guards).
    pub quantity: i32,
}

/// Production Update Module Data (configuration).
/// Matches C++ `ProductionUpdateModuleData` (`ProductionUpdate.h` lines 101-117).
#[derive(Debug, Clone)]
pub struct ProductionUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    /// Number of door animations (0-4).
    pub num_door_animations: i32,
    /// Door opening time in frames.
    pub door_opening_time: u32,
    /// Door wait open time in frames (how long to keep open).
    pub door_wait_open_time: u32,
    /// Door closing time in frames.
    pub door_closing_time: u32,
    /// Construction complete animation duration in frames.
    pub construction_complete_duration: u32,
    /// Quantity modifiers for multi-unit production.
    pub quantity_modifiers: Vec<QuantityModifier>,
    /// Maximum queue entries (default 9 in C++).
    pub max_queue_entries: usize,
}

impl Default for ProductionUpdateModuleData {
    fn default() -> Self {
        // Matches C++ ProductionUpdateModuleData constructor (lines 76-87).
        Self {
            module_tag_name_key: 0,
            num_door_animations: 0,
            door_opening_time: 0,
            door_wait_open_time: 0,
            door_closing_time: 0,
            construction_complete_duration: 0,
            quantity_modifiers: Vec::new(),
            max_queue_entries: 9, // C++ default line 85
        }
    }
}

impl ModuleData for ProductionUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}
