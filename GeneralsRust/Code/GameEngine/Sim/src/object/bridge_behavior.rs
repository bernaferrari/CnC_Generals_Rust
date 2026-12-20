//! Authored module data for BridgeTowerBehavior and BridgeScaffoldBehavior.

use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Configuration container for bridge towers.
#[derive(Debug, Clone, Default)]
pub struct BridgeTowerBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl BridgeTowerBehaviorModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        // Tower behavior exposes no custom INI fields in the original implementation.
        Ok(())
    }
}

impl ModuleData for BridgeTowerBehaviorModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

/// Configuration container for bridge scaffolds.
#[derive(Debug, Clone)]
pub struct BridgeScaffoldBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub default_lateral_speed: f32,
    pub default_vertical_speed: f32,
}

impl BridgeScaffoldBehaviorModuleData {
    pub fn new() -> Self {
        Self {
            module_tag_name_key: 0,
            default_lateral_speed: 1.0,
            default_vertical_speed: 1.0,
        }
    }

    pub fn parse_from_ini(&mut self, _ini: &mut INI) -> Result<(), INIError> {
        // No custom INI fields are defined for bridge scaffolds; the behavior configures itself
        // at runtime using the owning bridge's parameters.
        Ok(())
    }
}

impl Default for BridgeScaffoldBehaviorModuleData {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleData for BridgeScaffoldBehaviorModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}
