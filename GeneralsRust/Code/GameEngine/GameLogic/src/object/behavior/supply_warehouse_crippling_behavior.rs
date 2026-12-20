//! SupplyWarehouseCripplingBehavior - Rust conversion of C++ SupplyWarehouseCripplingBehavior
//!
//! Behavior that Disables the building on ReallyDamaged edge state, and manages an Update timer to heal
//! Original Author: Graham Smallwood, September 2002
//! Rust conversion: 2025

use crate::common::{ModuleData, ObjectID, Real, UnsignedInt};
use std::sync::{Arc, RwLock, Weak};

/// Wave 395: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

// Forward declarations
use crate::common::TheGameLogic;
use crate::damage::{BODY_REALLYDAMAGED, BodyDamageType, DamageInfo};
use crate::modules::{
    BehaviorModuleInterface, BodyModuleInterface, DamageModuleInterface, DockUpdateInterface,
    MODULEINTERFACE_DAMAGE, MODULEINTERFACE_UPDATE, UPDATE_SLEEP_FOREVER, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::Object;
use crate::object::behavior::behavior_module::{BehaviorModuleData};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::rts::AsciiString;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::any::Any;

pub use generals_sim::object::supply_warehouse_crippling_behavior::SupplyWarehouseCripplingBehaviorModuleData;

/// Main SupplyWarehouseCripplingBehavior implementation
#[derive(Debug)]
pub struct SupplyWarehouseCripplingBehavior {
    // Base module data
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataView<SupplyWarehouseCripplingBehaviorModuleData>,

    // State tracking
    next_call_frame_and_phase: UnsignedInt,
    healing: generals_sim::resource_gathering::WarehouseHealingDeadlines,
}

impl SupplyWarehouseCripplingBehavior {
    pub fn new_with_module_data(
        thing: Arc<RwLock<Object>>,
        handle: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !handle.is::<SupplyWarehouseCripplingBehaviorModuleData>() {
            return Err("Invalid module data type".into());
        }
        let module_data = game_engine::common::thing::module::ModuleDataView::new(handle, |data| data.as_any().downcast_ref::<SupplyWarehouseCripplingBehaviorModuleData>().expect("SupplyWarehouseCripplingBehavior module data"));

        Ok(Self {
            object_id: thing
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: UPDATE_SLEEP_FOREVER.to_u32(),
            healing: Default::default(),
        })
    }

    fn get_object_id(&self) -> crate::common::ObjectID {
        self.object_id
    }

    fn with_object<R>(
        &self,
        f: impl FnOnce(&Object) -> R,
    ) -> Result<R, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Err("Object not found".into()).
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
        // Wave 395: empty dual-world → Err("Object not found".into()).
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

    fn get_object(&self) -> Result<Arc<RwLock<Object>>, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Err("Object not found".into()).
        if dual_world_registry_unavailable() {
            return Err("Object not found".into());
        }

        let id = self.get_object_id();
        if id == crate::common::INVALID_ID {
            return Err("Object not set".into());
        }
        crate::helpers::TheGameLogic::find_object_by_id(id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
            .ok_or_else(|| "Object not found".into())
    }

    /// Reset our ability to heal timer, as we took damage
    fn reset_self_heal_suppression(
        &mut self,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let data = self.module_data.read();
        let now = TheGameLogic::get_frame();

        self.healing.suppress_until(now + data.self_heal_suppression);

        Ok(())
    }

    /// Disable our object (when crippled)
    fn start_crippled_effects(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        self.with_object(|obj_guard| {
            obj_guard.with_dock_update_interface(|dock| {
                let _ = dock.set_dock_crippled(true);
            });
        })?;
        Ok(())
    }

    /// Enable our object (when healed from crippled state)
    fn stop_crippled_effects(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        self.with_object(|obj_guard| {
            obj_guard.with_dock_update_interface(|dock| {
                let _ = dock.set_dock_crippled(false);
            });
        })?;
        Ok(())
    }
}

impl UpdateModuleInterface for SupplyWarehouseCripplingBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Ok(UpdateSleepTime::Forever).
        if dual_world_registry_unavailable() {
            return Ok(UpdateSleepTime::Forever);
        }

        // Suppression is handled by sleeping the module, so if we're here, it's time to heal
        let data = self.module_data.read();
        let now = TheGameLogic::get_frame();

        self.healing.next_healing_frame = now + data.self_heal_delay;

        // Attempt healing
        self.with_object_mut(|obj_guard| obj_guard.attempt_healing(data.self_heal_amount, None))??;

        // Check if we're at full health
        let is_at_full_health = self
            .with_object(|obj_guard| {
                if let Some(body) = obj_guard.get_body_module() {
                    let body_guard = body.lock().ok()?;
                    Some(body_guard.get_health() >= body_guard.get_max_health())
                } else {
                    Some(false)
                }
            })?
            .unwrap_or(false);

        if is_at_full_health {
            // Sleep forever if at full health - can't heal anymore
            return Ok(UpdateSleepTime::Forever);
        }

        // Delay between heals is also handled by sleeping the module
        Ok(UpdateSleepTime::from_u32(
            self.healing.next_healing_frame.saturating_sub(now),
        ))
    }
}

impl DamageModuleInterface for SupplyWarehouseCripplingBehavior {
    fn receive_damage(&mut self, _object_id: ObjectID, _damage: &DamageInfo) -> Real {
        0.0
    }

    /// Damage has been dealt, this is an opportunity to react to that damage
    fn on_damage(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Wave 395: empty dual-world → Ok(()).
        if dual_world_registry_unavailable() {
            return Ok(());
        }

        let now = TheGameLogic::get_frame();

        self.reset_self_heal_suppression()?;

        // We got hit, time to get up for work after a quick snooze
        let sleep_time = self.healing.healing_suppressed_until_frame.saturating_sub(now);
        self.next_call_frame_and_phase = now.saturating_add(sleep_time);
        if let Some(obj) = (if self.object_id == crate::common::INVALID_ID {
            None
        } else {
            crate::helpers::TheGameLogic::find_object_by_id(self.object_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(self.object_id))
        }) {
            if let Ok(obj_guard) = obj.read() {
                obj_guard.reschedule_installed_update(self.module_data.handle(), self.next_call_frame_and_phase);
            }
        }

        Ok(())
    }

    fn on_healing(
        &mut self,
        _damage_info: &mut DamageInfo,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // No special handling for healing events
        Ok(())
    }

    fn on_body_damage_state_change(
        &mut self,
        _damage_info: &DamageInfo,
        old_state: BodyDamageType,
        new_state: BodyDamageType,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if new_state == BODY_REALLYDAMAGED {
            self.start_crippled_effects()?;
        } else if old_state == BODY_REALLYDAMAGED && new_state != BODY_REALLYDAMAGED {
            self.stop_crippled_effects()?;
        }

        Ok(())
    }
}

impl BehaviorModuleInterface for SupplyWarehouseCripplingBehavior {
    fn get_interface_mask() -> u32 {
        MODULEINTERFACE_UPDATE | MODULEINTERFACE_DAMAGE
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_damage(&mut self) -> Option<&mut dyn DamageModuleInterface> {
        Some(self)
    }
}

/// Module wrapper for SupplyWarehouseCripplingBehavior.
pub struct SupplyWarehouseCripplingBehaviorModule {
    behavior: SupplyWarehouseCripplingBehavior,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl SupplyWarehouseCripplingBehaviorModule {
    pub fn initial_wake_frame(&self) -> UnsignedInt {
        self.behavior.next_call_frame_and_phase
    }

    pub fn new(
        behavior: SupplyWarehouseCripplingBehavior,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }
}


impl Module for SupplyWarehouseCripplingBehaviorModule {
    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.module_data)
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

    #[test]
    fn test_module_data_creation() {
        let data = SupplyWarehouseCripplingBehaviorModuleData::new();
        assert_eq!(data.self_heal_suppression, 0);
        assert_eq!(data.self_heal_delay, 0);
        assert_eq!(data.self_heal_amount, 0.0);
    }

    #[test]
    fn test_module_data_default() {
        let data = SupplyWarehouseCripplingBehaviorModuleData::default();
        assert_eq!(data.self_heal_suppression, 0);
        assert_eq!(data.self_heal_delay, 0);
        assert_eq!(data.self_heal_amount, 0.0);
    }

    #[test]
    fn field_parsers_use_cpp_ini_token_handling() {
        let mut ini = INI::new();
        let mut data = SupplyWarehouseCripplingBehaviorModuleData::default();

        let fields = generals_sim::object::supply_warehouse_crippling_behavior::SUPPLY_WAREHOUSE_CRIPPLING_FIELDS;
        (fields[0].parse)(&mut ini, &mut data, &["=", "1000ms"]).unwrap();
        (fields[1].parse)(&mut ini, &mut data, &["=", "2s"]).unwrap();
        (fields[2].parse)(&mut ini, &mut data, &["=", "15.5"]).unwrap();

        assert_eq!(
            data.self_heal_suppression,
            INI::parse_duration_unsigned_int("1000ms").unwrap()
        );
        assert_eq!(
            data.self_heal_delay,
            INI::parse_duration_unsigned_int("2s").unwrap()
        );
        assert_eq!(data.self_heal_amount, 15.5);
    }

    #[test]
    fn field_parsers_reject_missing_values() {
        let mut ini = INI::new();
        let mut data = SupplyWarehouseCripplingBehaviorModuleData::default();

        let fields = generals_sim::object::supply_warehouse_crippling_behavior::SUPPLY_WAREHOUSE_CRIPPLING_FIELDS;
        let suppression_err = (fields[0].parse)(&mut ini, &mut data, &["="]).unwrap_err();
        let delay_err = (fields[1].parse)(&mut ini, &mut data, &["="]).unwrap_err();
        let amount_err = (fields[2].parse)(&mut ini, &mut data, &["="]).unwrap_err();

        assert!(matches!(suppression_err, INIError::InvalidData));
        assert!(matches!(delay_err, INIError::InvalidData));
        assert!(matches!(amount_err, INIError::InvalidData));
    }
}
