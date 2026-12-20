//! RadarUpdate - Rust conversion of C++ RadarUpdate
//!
//! Update module for radar buildings.
//! Author: Colin Day, April 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::{AsciiString, Bool, LegacyModuleData, ModuleData, NameKeyType, Real, UnsignedInt};
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use crate::object::Object as GameObject;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, RadarUpdateConfig,
};
use generals_sim::object::radar_extension::RadarExtension;
use std::sync::{Arc, RwLock};

pub use generals_sim::object::radar_extension::RadarUpdateModuleData;

impl LegacyModuleData for RadarUpdateModuleData {
    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        EngineModuleData::set_module_tag_name_key(self, key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        EngineModuleData::get_module_tag_name_key(self)
    }

    fn get_radar_update_config(&self) -> Option<RadarUpdateConfig> {
        Some(self.to_config())
    }
}

impl crate::common::types::ModuleData for RadarUpdateModuleData {
    fn get_radar_update_config(&self) -> Option<RadarUpdateConfig> {
        Some(self.to_config())
    }
}

#[allow(dead_code)]
pub struct RadarUpdate {
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
    extension: RadarExtension,
}

impl RadarUpdate {
    pub fn new(
        _object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<RadarUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        Ok(Self::from_handle(module_data))
    }

    pub fn from_config(config: RadarUpdateConfig) -> Self {
        Self::from_handle(game_engine::common::thing::module::ModuleDataHandle::new(
            RadarUpdateModuleData::from_config(config, 0),
        ))
    }

    fn from_handle(module_data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self {
            module_data,
            next_call_frame_and_phase: 0,
            extension: RadarExtension::default(),
        }
    }

    pub(crate) fn extension_duration(&self) -> UnsignedInt {
        self.module_data.read().as_any().downcast_ref::<RadarUpdateModuleData>()
            .expect("RadarUpdate module data").radar_extend_time as UnsignedInt
    }

    /// Commit after the driving owner has published RADAR_EXTENDING.
    pub(crate) fn extended_at(&mut self, frame: UnsignedInt) {
        self.extension.schedule(frame.wrapping_add(self.extension_duration()));
    }

    /// C++ marks completion before invoking the drawable callback.
    pub(crate) fn complete_at(&mut self, frame: UnsignedInt) -> bool {
        self.extension.finish_if_due(frame)
    }

    pub fn is_radar_active(&self) -> Bool {
        self.extension.is_active()
    }
}


impl UpdateModuleInterface for RadarUpdate {
    // Installed execution is handled by ModuleUpdateProxy with its driving context.
    fn update_simple(&mut self) -> UpdateSleepTime {
        UpdateSleepTime::None
    }
}

impl BehaviorModuleInterface for RadarUpdate {
    fn get_module_name(&self) -> &'static str {
        "RadarUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

/// Glue that exposes RadarUpdate through the common Module trait.
pub struct RadarUpdateModule {
    behavior: RadarUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl RadarUpdateModule {

    pub fn new_with_module_data(
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        assert!(module_data.is::<RadarUpdateModuleData>(), "RadarUpdate module data");
        Self {
            behavior: RadarUpdate::from_handle(module_data.clone()),
            module_name_key: NameKeyGenerator::name_to_key(module_name.as_str()),
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut RadarUpdate {
        &mut self.behavior
    }

}


impl Module for RadarUpdateModule {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
    }

    /// C++ `UpdateModule : Module` interface query
    /// (`Module::DynamicInterfaceCast(ModuleInterfaceType::UPDATE)`): forwards
    /// to the wrapped behavior's per-frame hooks. Replaces the former
    /// `as_any().downcast_mut::<Self>()` branch in `ModuleUpdateProxy`.
    fn get_update_module_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }

    /// Sleepy-update subset (disabled-state mask + phase hint); see
    /// `Module::get_sleepy_update_interface` for why this set is narrower than
    /// the full update interface.
    fn get_sleepy_update_interface(
        &mut self,
    ) -> Option<&mut dyn game_engine::common::thing::update_module::UpdateModuleInterface> {
        Some(self.behavior_mut())
    }
}

pub struct RadarUpdateFactory;
impl RadarUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(RadarUpdate::new(thing, module_data)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::INI;

    #[test]
    fn radar_extend_time_parses_cpp_duration_real() {
        let mut data = RadarUpdateModuleData::default();
        let mut ini = INI::new();

        (generals_sim::object::radar_extension::RADAR_UPDATE_FIELDS[0].parse)(
            &mut ini,
            &mut data,
            &["1.5s"],
        )
        .expect("duration real");

        // C++ INI::parseDurationReal uses scanReal ("%f"): "1.5s" scans 1.5 ms, not seconds.
        assert!(
            (data.radar_extend_time - INI::convert_duration_msecs_to_frames(1.5)).abs() < 0.001
        );
    }

    #[test]
    fn radar_extension_deadline_is_strict_and_repeated_extension_retains_completion() {
        let mut radar = RadarUpdate::from_config(RadarUpdateConfig {
            radar_extend_time: 10.0,
        });
        radar.extended_at(20);
        assert!(radar.is_radar_active());
        assert!(!radar.complete_at(30));
        assert!(radar.complete_at(31));
        radar.extended_at(40);
        assert!(!radar.complete_at(100));
        assert_eq!(radar.extension.deadline(), 50);
    }

    #[test]
    fn radar_zero_deadline_remains_the_cpp_inactive_sentinel() {
        let mut radar = RadarUpdate::from_config(RadarUpdateConfig {
            radar_extend_time: 0.0,
        });
        radar.extended_at(0);
        assert!(!radar.complete_at(1));
        assert!(radar.is_radar_active());
    }
}
