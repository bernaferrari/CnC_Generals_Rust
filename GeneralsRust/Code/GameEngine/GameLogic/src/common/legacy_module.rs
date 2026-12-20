//! Macros for implementing `game_engine::common::thing::module::ModuleData`
//! (and the `crate::common::types::ModuleData` marker trait).
//! The redundant `LegacyModuleData` trait has been retired.

#[macro_export]
macro_rules! impl_legacy_module_data_with_key_field {
    ($ty:ty, $field:ident) => {
        impl ::game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: ::game_engine::common::thing::module::NameKeyType,
            ) {
                self.$field = key;
            }

            fn get_module_tag_name_key(&self) -> ::game_engine::common::thing::module::NameKeyType {
                self.$field
            }
        }

        impl $crate::common::types::ModuleData for $ty {}
    };
}

#[macro_export]
macro_rules! impl_legacy_module_data_via_base {
    ($ty:ty, $field:ident $(, $ai:ident)?) => {
        impl ::game_engine::common::thing::module::ModuleData for $ty {
            fn as_any(&self) -> &dyn ::std::any::Any {
                self
            }

            fn set_module_tag_name_key(
                &mut self,
                key: ::game_engine::common::thing::module::NameKeyType,
            ) {
                ::game_engine::common::thing::module::ModuleData::set_module_tag_name_key(
                    &mut self.$field,
                    key,
                );
            }

            fn get_module_tag_name_key(&self) -> ::game_engine::common::thing::module::NameKeyType {
                ::game_engine::common::thing::module::ModuleData::get_module_tag_name_key(
                    &self.$field,
                )
            }

            $(fn ai_update_data(&self) -> Option<&::game_engine::common::thing::ai_update_data::AIUpdateModuleData> {
                Some(&self.$ai)
            })?
        }

        impl $crate::common::types::ModuleData for $ty {}
    };
}

#[macro_export]
macro_rules! impl_behavior_module_data_via_base {
    ($ty:ty, $field:ident $(, $ai:ident)?) => {
        $crate::impl_legacy_module_data_via_base!($ty, $field $(, $ai)?);
    };
}
