//! Authored module data for `SpecialPowerUpdateModule`.

use game_engine::common::thing::module::NameKeyType;
use generals_game_domain::primitives::{SCIENCE_INVALID, ScienceType};

/// Module data for `SpecialPowerUpdateModule`.
#[derive(Debug, Clone)]
pub struct SpecialPowerUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub extra_required_science: ScienceType,
}

impl Default for SpecialPowerUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            extra_required_science: SCIENCE_INVALID,
        }
    }
}

impl_module_data!(SpecialPowerUpdateModuleData);
