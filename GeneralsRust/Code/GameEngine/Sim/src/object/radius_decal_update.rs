//! Authored module data for RadiusDecalUpdate.

use game_engine::common::thing::module::NameKeyType;

/// INI-configurable data for RadiusDecalUpdate (no active fields in C++ parity).
#[derive(Clone, Debug, Default)]
pub struct RadiusDecalUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl_module_data!(RadiusDecalUpdateModuleData);
