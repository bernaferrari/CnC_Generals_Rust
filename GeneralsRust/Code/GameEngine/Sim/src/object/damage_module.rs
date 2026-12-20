//! Base data for damage modules (matches C++ DamageModuleData).

use game_engine::common::thing::module::NameKeyType;

/// Base data for all damage modules (matches C++ DamageModuleData).
#[derive(Debug, Clone, Default)]
pub struct DamageModuleData {
    pub module_tag_name_key: NameKeyType,
}

impl_module_data!(DamageModuleData);
