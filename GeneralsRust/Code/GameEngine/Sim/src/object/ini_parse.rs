//! Shared module-data boilerplate macro and INI scalar token helpers.

use game_engine::common::ini::INIError;

/// Implements `ModuleData` for types with either a direct `module_tag_name_key`
/// field, a delegating `base` field, or an AI subclass wrapping `AIUpdateModuleData`.
macro_rules! impl_module_data {
    ($ty:ty) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                self.module_tag_name_key = key;
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                self.module_tag_name_key
            }
        }
    };
    ($ty:ty, base: $field:ident) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                game_engine::common::thing::module::ModuleData::set_module_tag_name_key(
                    &mut self.$field,
                    key,
                );
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                game_engine::common::thing::module::ModuleData::get_module_tag_name_key(
                    &self.$field,
                )
            }
        }
    };
    ($ty:ty, ai: $base:ident) => {
        impl game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: game_engine::common::thing::module::NameKeyType,
            ) {
                self.module_tag_name_key = key;
            }

            fn get_module_tag_name_key(&self) -> game_engine::common::thing::module::NameKeyType {
                self.module_tag_name_key
            }

            fn is_ai_module_data(&self) -> bool {
                true
            }

            fn ai_update_data(
                &self,
            ) -> Option<&game_engine::common::thing::ai_update_data::AIUpdateModuleData> {
                Some(&self.$base)
            }

            fn ai_update_data_mut(
                &mut self,
            ) -> Option<&mut game_engine::common::thing::ai_update_data::AIUpdateModuleData> {
                Some(&mut self.$base)
            }
        }
    };
}

/// Returns the first token that is not `"="`, skipping any number of `"="` tokens.
#[inline]
pub(crate) fn first_non_eq_token<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

/// Returns the value after at most one leading `"="` token.
#[inline]
pub(crate) fn value_after_optional_eq<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    match tokens {
        ["=", value, ..] => Ok(*value),
        [value, ..] if *value != "=" => Ok(*value),
        _ => Err(INIError::InvalidData),
    }
}

/// Returns the first token verbatim without skipping `"="`.
#[inline]
pub(crate) fn first_raw_token<'a>(tokens: &[&'a str]) -> Result<&'a str, INIError> {
    tokens.first().copied().ok_or(INIError::InvalidData)
}
