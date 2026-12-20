//! Port of `GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Behavior/WeaponBonusUpdate.cpp`.
//!
//! WeaponBonusUpdate - Weapon damage and range bonuses
//! Author: EA Pacific (C++ version) | Rust conversion: 2025

use crate::common::{AsciiString, ObjectID, UnsignedInt};
use crate::helpers::ThePartitionManager;
use crate::modules::{BehaviorModuleInterface, UpdateModuleInterface, UpdateSleepTime};
use crate::object::Object as GameObject;
use crate::object::registry::OBJECT_REGISTRY;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::sync::{Arc, RwLock};

pub use generals_sim::object::weapon_bonus_update::WeaponBonusUpdateModuleData;

/// Wave 409: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Debug)]
pub struct WeaponBonusUpdate {
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
}

impl WeaponBonusUpdate {
    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<WeaponBonusUpdateModuleData>() {
            return Err("Invalid module data".into());
        }
        let next_call_frame_and_phase = crate::helpers::TheGameLogic::get_frame().saturating_add(1);

        Ok(Self {
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase,
        })
    }
}

impl UpdateModuleInterface for WeaponBonusUpdate {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        // Wave 409: empty dual-world → Forever.
        if dual_world_registry_unavailable() {
            return Ok(UpdateSleepTime::Forever);
        }

        if self.object_id == crate::common::INVALID_ID {
            return Ok(UpdateSleepTime::Forever);
        }
        let guard = self.module_data.read();
        let data = guard
            .as_any()
            .downcast_ref::<WeaponBonusUpdateModuleData>()
            .expect("WeaponBonusUpdate module data");
        let sleep = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.object_id, |obj| {
                let Some(condition) = data.bonus_condition_type else {
                    return UpdateSleepTime::from_u32(data.bonus_delay);
                };
                let Some(partition) = ThePartitionManager::get() else {
                    return UpdateSleepTime::from_u32(data.bonus_delay);
                };

                let candidates =
                    partition.get_objects_in_range(obj.get_position(), data.bonus_range);
                let same_map_status = obj.is_off_map();
                for id in candidates {
                    let required = data.required_affect_kind_of;
                    let forbidden = data.forbidden_affect_kind_of;
                    let duration = data.bonus_duration;
                    let _ = OBJECT_REGISTRY.with_object_mut(id, |target| {
                        if target.is_effectively_dead() {
                            return;
                        }

                        let relationship = obj.relationship_to(target);
                        if !matches!(relationship, crate::common::Relationship::Allies) {
                            return;
                        }

                        if target.is_off_map() != same_map_status {
                            return;
                        }

                        if target.is_kind_of_multi(required, forbidden) {
                            target.do_temp_weapon_bonus(condition, duration);
                        }

                        if let Some(contain) = target.get_contain() {
                            if let Ok(contain_guard) = contain.lock() {
                                for contained_id in contain_guard.get_contained_objects().iter() {
                                    let _ = OBJECT_REGISTRY.with_object_mut(
                                        *contained_id,
                                        |contained| {
                                            if contained.is_kind_of_multi(required, forbidden) {
                                                contained.do_temp_weapon_bonus(condition, duration);
                                            }
                                        },
                                    );
                                }
                            }
                        }
                    });
                }

                UpdateSleepTime::from_u32(data.bonus_delay)
            })
            .unwrap_or(UpdateSleepTime::Forever);
        Ok(sleep)
    }
}

impl BehaviorModuleInterface for WeaponBonusUpdate {
    fn get_module_name(&self) -> &'static str {
        "WeaponBonusUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
}

/// Glue that exposes WeaponBonusUpdate through the common Module trait.
pub struct WeaponBonusUpdateModule {
    behavior: WeaponBonusUpdate,
    module_name_key: NameKeyType,
}

impl WeaponBonusUpdateModule {
    pub fn new(behavior: WeaponBonusUpdate, module_name: &AsciiString) -> Self {
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut WeaponBonusUpdate {
        &mut self.behavior
    }
}

impl Module for WeaponBonusUpdateModule {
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
}

pub struct WeaponBonusUpdateFactory;
impl WeaponBonusUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(WeaponBonusUpdate::new_with_module_data(
            thing,
            module_data,
        )?))
    }
}
