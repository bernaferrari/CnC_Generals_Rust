//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/TechBuildingBehavior.cpp`.
//!
//! TechBuildingBehavior - Rust conversion of C++ TechBuildingBehavior
//!
//! Tech building basic behavior
//! Original Author: Colin Day, October 2002
//! Rust conversion: 2025

use crate::common::{Bool, ObjectID, UnsignedInt};
use crate::helpers::TheGameLogic;
use crate::modules::{
    BehaviorModuleInterface, DieModuleInterface, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::any::Any;
use std::sync::{Arc, RwLock, Weak};

use crate::common::ModelConditionFlags;
use crate::damage::DamageInfo;
use crate::effects::FXList;
use crate::player::{Player, player_list};

/// Wave 436: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub use generals_sim::object::tech_building_behavior::TechBuildingBehaviorModuleData;

impl crate::common::types::ModuleData for TechBuildingBehaviorModuleData {}

/// Main TechBuildingBehavior implementation
#[derive(Debug)]
pub struct TechBuildingBehavior {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    next_call_frame_and_phase: UnsignedInt,
}

impl TechBuildingBehavior {

    pub fn new_with_module_data(
        thing: Arc<RwLock<Object>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<TechBuildingBehaviorModuleData>() {
            return Err("Invalid module data type".into());
        }
        let now = TheGameLogic::get_frame();

        Ok(Self {
            object_id: thing
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: now.saturating_add(1),
        })
    }

    fn get_object_id(&self) -> crate::common::ObjectID {
        self.object_id
    }

    fn with_object<R>(
        &self,
        f: impl FnOnce(&Object) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 436: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return Err("Object not set".into());
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object(id, f)
            .ok_or_else(|| "Object not found".into())
    }

    fn with_object_mut<R>(
        &self,
        f: impl FnOnce(&mut Object) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 436: empty dual-world → Err.
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return Err("Object not set".into());
        }
        crate::object::registry::OBJECT_REGISTRY
            .with_object_mut(id, f)
            .ok_or_else(|| "Object not found".into())
    }

    fn reschedule_owner(&self) {
        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return;
        }
        let wake = self.next_call_frame_and_phase;
        let _ = crate::object::registry::OBJECT_REGISTRY.with_object(id, |guard| {
            guard.reschedule_installed_update(&self.module_data, wake);
        });
    }

    /// Handle capture events (when ownership changes)
    pub fn on_capture(
        &mut self,
        _old_owner: Option<&Player>,
        _new_owner: Option<&Player>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wake up next frame so we can re-evaluate our captured status
        let now = TheGameLogic::get_frame();
        self.next_call_frame_and_phase = now.saturating_add(1);
        self.reschedule_owner();
        Ok(())
    }
}

impl UpdateModuleInterface for TechBuildingBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        let guard = self.module_data.read();
        let data = guard.as_any().downcast_ref::<TechBuildingBehaviorModuleData>()
            .expect("TechBuildingBehavior module data");

        // Update our model condition for the captured status
        let is_playable_side = self
            .with_object(|obj_guard| {
                obj_guard.with_controlling_player(|p| p.is_playable_side())
            })?
            .unwrap_or(false);

        self.with_object_mut(|obj_guard| {
            if is_playable_side {
                obj_guard.set_model_condition_state(ModelConditionFlags::CAPTURED);
            } else {
                obj_guard.clear_model_condition_state(ModelConditionFlags::CAPTURED);
            }
        })?;
        let captured = is_playable_side;

        // If we have a pulse fx, and are owned, sleep only a little while, otherwise sleep forever
        if let Some(pulse_fx) = &data.pulse_fx {
            if data.pulse_fx_rate > 0 && captured {
                // Play the pulse FX
                FXList::new(pulse_fx.as_str()).do_fx_obj_ids(self.get_object_id(), None, None)?;
                return Ok(UpdateSleepTime::from_u32(data.pulse_fx_rate));
            }
        }

        // Now sleep forever
        Ok(UpdateSleepTime::Forever)
    }
}

impl DieModuleInterface for TechBuildingBehavior {
    fn on_die(
        &mut self,
        _damage_info: &DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Put us on the team of the neutral player so no player has any bonus from us
        let __player_list_arc = player_list();
            let neutral_team = __player_list_arc.read()
            .ok()
            .and_then(|list| list.get_neutral_player())
            .and_then(|neutral| neutral.read().ok().and_then(|n| n.get_default_team()));

        self.with_object_mut(
            |obj_guard| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                obj_guard.clear_model_condition_state(ModelConditionFlags::CAPTURED);
                if let Some(team) = neutral_team.clone() {
                    obj_guard.set_team(Some(team))?;
                }
                Ok(())
            },
        )??;

        Ok(())
    }
}

impl BehaviorModuleInterface for TechBuildingBehavior {
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_die(&mut self) -> Option<&mut dyn DieModuleInterface> {
        Some(self)
    }

    fn on_capture(
        &mut self,
        _old_owner: Option<&Arc<RwLock<Player>>>,
        _new_owner: Option<&Arc<RwLock<Player>>>,
    ) {
        let _ = self.on_capture(None, None);
    }
}


/// Module wrapper for TechBuildingBehavior.
pub struct TechBuildingBehaviorModule {
    behavior: TechBuildingBehavior,
    module_name_key: NameKeyType,
}

impl TechBuildingBehaviorModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: TechBuildingBehavior,
        module_name: &game_engine::common::rts::AsciiString,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut TechBuildingBehavior {
        &mut self.behavior
    }
}


impl Module for TechBuildingBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.behavior.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.behavior.module_data)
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

    /// C++ `UpdateModule` initial wake frame, reached through the typed
    /// `Module::get_initial_wake_frame()` accessor instead of the former
    /// `as_any().downcast_ref::<Self>()` chain in `initial_update_wake_frame`.
    fn get_initial_wake_frame(&mut self) -> Option<u32> {
        Some(self.initial_wake_frame())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::{INI, INIError};
    use generals_sim::object::tech_building_behavior::{parse_pulse_fx, parse_pulse_fx_rate};

    #[test]
    fn test_module_data_creation() {
        let data = TechBuildingBehaviorModuleData::new();
        assert!(data.pulse_fx.is_none());
        assert_eq!(data.pulse_fx_rate, 0);
    }

    #[test]
    fn test_module_data_default() {
        let data = TechBuildingBehaviorModuleData::default();
        assert!(data.pulse_fx.is_none());
        assert_eq!(data.pulse_fx_rate, 0);
    }

    #[test]
    fn tech_building_fields_use_cpp_ini_token_handling() {
        let mut ini = INI::new();
        let mut data = TechBuildingBehaviorModuleData::default();

        parse_pulse_fx(&mut ini, &mut data, &["=", "TechPulseFX"]).unwrap();
        parse_pulse_fx_rate(&mut ini, &mut data, &["=", "1000ms"]).unwrap();

        assert!(data.pulse_fx.is_none());
        assert_eq!(data.pulse_fx_rate, 30);
    }

    #[test]
    fn tech_building_rejects_missing_values_like_cpp_parsers() {
        let mut ini = INI::new();
        let mut data = TechBuildingBehaviorModuleData::default();

        assert!(matches!(
            parse_pulse_fx(&mut ini, &mut data, &["="]),
            Err(INIError::InvalidData)
        ));
        assert!(matches!(
            parse_pulse_fx_rate(&mut ini, &mut data, &["="]),
            Err(INIError::InvalidData)
        ));
    }
}
