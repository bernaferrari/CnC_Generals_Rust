//! AssistedTargetingUpdate - Rust conversion of C++ AssistedTargetingUpdate
//!
//! Handles AI-assisted attacks, laser feedback, and targeting outside normal range.
//! Author: Graham Smallwood, September 2002 (C++ version)
//! Rust conversion: 2025

use crate::ai::{AiCommandParams, AiCommandType, CommandSourceType};
use crate::common::{AsciiString, ModuleData, ObjectID, ThingTemplate, UnsignedInt};
use crate::helpers::{TheGameLogic, TheThingFactory};
use crate::modules::{
    AssistedTargetingUpdateInterface, BehaviorModuleInterface, UpdateModuleInterface,
    UpdateSleepTime,
};
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use crate::object::{OBJECT_REGISTRY, Object as GameObject};
use crate::weapon::{WeaponLockType, WeaponSlotType, WeaponStatus};
use generals_sim::weapon::AssistedTargeting;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer, XferVersion};
use game_engine::common::thing::module::{Module, ModuleData as EngineModuleData, NameKeyType};
use std::sync::{Arc, RwLock, Weak};

/// Wave 336: host-only path has no dual-world factory objects.
#[inline]
fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

#[derive(Clone, Debug)]
pub struct AssistedTargetingUpdateModuleData {
    pub base: BehaviorModuleData,
    pub targeting: AssistedTargeting,
    pub laser_from_assisted_name: AsciiString,
    pub laser_to_target_name: AsciiString,
}

impl Default for AssistedTargetingUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            targeting: AssistedTargeting::default(),
            laser_from_assisted_name: AsciiString::new(),
            laser_to_target_name: AsciiString::new(),
        }
    }
}

crate::impl_behavior_module_data_via_base!(AssistedTargetingUpdateModuleData, base);

impl AssistedTargetingUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, ASSISTED_TARGETING_UPDATE_FIELDS)
    }
}

pub struct AssistedTargetingUpdate {
    owner: Weak<RwLock<GameObject>>,
    object_id: ObjectID,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
    laser_from_assisted: Option<Arc<dyn ThingTemplate>>,
    laser_to_target: Option<Arc<dyn ThingTemplate>>,
}

impl AssistedTargetingUpdate {
    pub fn new_with_module_data(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<AssistedTargetingUpdateModuleData>() {
            return Err("Invalid module data".into());
        }

        Ok(Self {
            owner: Arc::downgrade(&object),
            object_id: object
                .read()
                .ok()
                .map(|g| g.get_id())
                .unwrap_or(crate::common::INVALID_ID),
            module_data,
            next_call_frame_and_phase: 0,
            laser_from_assisted: None,
            laser_to_target: None,
        })
    }

    fn refresh_laser_templates(&mut self) {
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<AssistedTargetingUpdateModuleData>()
            .expect("Invalid module data");
        self.laser_from_assisted = if data.laser_from_assisted_name.is_empty() {
            None
        } else {
            TheThingFactory::find_template(data.laser_from_assisted_name.as_str())
        };
        self.laser_to_target = if data.laser_from_assisted_name.is_empty() {
            None
        } else {
            TheThingFactory::find_template(data.laser_from_assisted_name.as_str())
        };
    }

    fn make_feedback_laser(
        &mut self,
        laser_template: &Arc<dyn ThingTemplate>,
        from_id: ObjectID,
        to_id: ObjectID,
    ) {
        // Wave 336: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(from_pos) = OBJECT_REGISTRY.with_object(from_id, |g| *g.get_position()) else {
            return;
        };
        let Some(to_pos) = OBJECT_REGISTRY.with_object(to_id, |g| *g.get_position()) else {
            return;
        };

        // C++ AssistedTargetingUpdate.cpp:96-97 — requires controlling player.
        let team = if let Some(me_arc) = self.owner.upgrade() {
            me_arc
                .read()
                .ok()
                .and_then(|me| me.with_controlling_player(|p| p.get_default_team()))
                .flatten()
        } else {
            None
        };

        let Some(team_arc) = team else {
            return;
        };
        let Ok(team_guard) = team_arc.read() else {
            return;
        };

        let Ok(factory) = TheThingFactory::get() else {
            return;
        };
        let Ok(laser) = factory.new_object(Arc::clone(laser_template), &team_guard) else {
            return;
        };
        drop(team_guard);

        let laser_id = laser.read().ok().map(|guard| guard.get_id()).unwrap_or(0);
        let mut modules = Vec::new();
        {
            let Ok(mut laser_guard) = laser.write() else {
                return;
            };
            let _ = laser_guard.set_position(&from_pos);
            if let Some(drawable) = laser_guard.get_drawable() {
                if let Ok(draw) = drawable.read() {
                    modules = draw.modules();
                }
            }
            if modules.is_empty() {
                modules = laser_guard.client_update_modules();
            }
        }

        let mut found = false;
        for module in modules {
            module.with_module(|module| {
                if let Some(laser_update) = module.get_laser_update_interface() {
                    laser_update.init_laser(
                        Some(self.object_id),
                        Some(to_id),
                        Some(from_pos.to_array()),
                        Some(to_pos.to_array()),
                        String::new(),
                        0,
                    );
                    found = true;
                }
            });
        }
        if !found && laser_id != 0 {
            let _ = TheGameLogic::destroy_object_by_id(laser_id);
        }
    }
}

impl UpdateModuleInterface for AssistedTargetingUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        // C++ AssistedTargetingUpdate.cpp:121-132 — cache templates, sleep forever.
        self.refresh_laser_templates();
        UpdateSleepTime::Forever
    }
}

impl BehaviorModuleInterface for AssistedTargetingUpdate {
    fn get_module_name(&self) -> &'static str {
        "AssistedTargetingUpdate"
    }
    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }
    fn get_assisted_targeting_update_interface(
        &mut self,
    ) -> Option<&mut dyn AssistedTargetingUpdateInterface> {
        Some(self)
    }
}

impl AssistedTargetingUpdateInterface for AssistedTargetingUpdate {
    fn is_free_to_assist(&self) -> bool {
        let Some(me_arc) = self.owner.upgrade() else {
            return false;
        };
        // C++ Weapon::getStatus writes mutable m_status; own it via &mut
        // observe_status under the write guard (hq-2qedt.81).
        let Ok(mut me) = me_arc.write() else {
            return false;
        };

        if !me.is_able_to_attack() {
            return false;
        }

        // C++ checks the current weapon because assisted reload state is shared
        // across this object's weapons.
        me.weapon_set
            .get_current_weapon_mut()
            .map(|weapon| weapon.observe_status() == WeaponStatus::ReadyToFire)
            .unwrap_or(false)
    }

    fn assist_attack(&mut self, requesting_object_id: ObjectID, victim_object_id: ObjectID) {
        // Wave 336: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        let Some(me_arc) = self.owner.upgrade() else {
            return;
        };
        let Ok(mut me) = me_arc.write() else {
            return;
        };
        let Some(ai_arc) = me.get_ai() else {
            return;
        };
        let guard = self.module_data.read();
        let data = guard.downcast_ref::<AssistedTargetingUpdateModuleData>()
            .expect("Invalid module data");
        me.set_weapon_lock(
            WeaponSlotType::from_u32(u32::from(data.targeting.weapon_slot))
                .unwrap_or(WeaponSlotType::Primary),
            WeaponLockType::LockedTemporarily,
        );
        let me_id = me.get_id();
        drop(me);
        let mut params =
            AiCommandParams::new(AiCommandType::AttackObject, CommandSourceType::FromAi);
        params.obj = Some(victim_object_id);
        params.int_value = data.targeting.clip_size as i32;
        drop(guard);
        let _ = ai_arc.lock().ok().map(|mut ai| ai.execute_command(&params));

        let laser_from_assisted = self.laser_from_assisted.clone();
        let laser_to_target = self.laser_to_target.clone();
        if let Some(template) = laser_from_assisted.as_ref() {
            self.make_feedback_laser(template, requesting_object_id, me_id);
        }
        if let Some(template) = laser_to_target.as_ref() {
            self.make_feedback_laser(template, me_id, victim_object_id);
        }
    }
}

impl Snapshotable for AssistedTargetingUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("AssistedTargetingUpdate xfer version failed: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.refresh_laser_templates();
        Ok(())
    }
}

/// Glue that exposes AssistedTargetingUpdate through the common Module trait.
pub struct AssistedTargetingUpdateModule {
    behavior: AssistedTargetingUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl AssistedTargetingUpdateModule {
    pub fn new(
        behavior: AssistedTargetingUpdate,
        module_name: &AsciiString,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        assert!(game_engine::common::thing::module::ModuleDataHandle::ptr_eq(&behavior.module_data, &module_data));
        let module_name_key = NameKeyGenerator::name_to_key(module_name.as_str());
        Self {
            behavior,
            module_name_key,
            module_data,
        }
    }

    pub fn behavior_mut(&mut self) -> &mut AssistedTargetingUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for AssistedTargetingUpdateModule {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        self.behavior.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.behavior.load_post_process()
    }
}

impl Module for AssistedTargetingUpdateModule {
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
}

pub struct AssistedTargetingUpdateFactory;
impl AssistedTargetingUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(AssistedTargetingUpdate::new_with_module_data(thing, module_data)?))
    }
}

fn parse_clip_size(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.targeting.clip_size = tokens[0].parse::<i32>().map_err(|_| INIError::InvalidData)? as u32;
    Ok(())
}

fn parse_weapon_slot(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    // C++ INI::parseLookupList uses exactly the names in
    // TheWeaponSlotTypeNamesLookupList (WeaponSet.h:42-48):
    // PRIMARY/SECONDARY/TERTIARY. The *_WEAPON spellings are enum identifiers,
    // not authored INI tokens, and are invalid data.
    let slot = match tokens[0].to_ascii_uppercase().as_str() {
        "PRIMARY" => WeaponSlotType::Primary,
        "SECONDARY" => WeaponSlotType::Secondary,
        "TERTIARY" => WeaponSlotType::Tertiary,
        _ => return Err(INIError::InvalidData),
    };
    data.targeting.weapon_slot = slot as u8;
    Ok(())
}

fn parse_laser_from_assisted(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.laser_from_assisted_name = AsciiString::from(tokens[0]);
    Ok(())
}

fn parse_laser_to_target(
    _ini: &mut INI,
    data: &mut AssistedTargetingUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    if tokens.is_empty() {
        return Err(INIError::InvalidData);
    }
    data.laser_to_target_name = AsciiString::from(tokens[0]);
    Ok(())
}

const ASSISTED_TARGETING_UPDATE_FIELDS: &[FieldParse<AssistedTargetingUpdateModuleData>] = &[
    FieldParse {
        token: "AssistingClipSize",
        parse: parse_clip_size,
    },
    FieldParse {
        token: "AssistingWeaponSlot",
        parse: parse_weapon_slot,
    },
    FieldParse {
        token: "LaserFromAssisted",
        parse: parse_laser_from_assisted,
    },
    FieldParse {
        token: "LaserToTarget",
        parse: parse_laser_to_target,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;
    use crate::weapon::{WeaponTemplate, WeaponTemplateSet};

    #[test]
    fn is_free_to_assist_uses_current_weapon_not_assist_slot() {
        let object = Arc::new(RwLock::new(Object::new_test(0xA5515701, 100.0)));
        let mut set = WeaponTemplateSet::new();
        let mut template = WeaponTemplate::new("ReadyPrimary".to_string());
        template.clip_size = 1;
        set.set_weapon_template(WeaponSlotType::Primary, Arc::new(template));
        {
            let mut object_guard = object.write().unwrap();
            // C++ isFreeToAssist first requires an attack-capable owner.
            object_guard.set_status(
                crate::common::ObjectStatusMaskType::from_status(
                    crate::common::ObjectStatusTypes::CanAttack,
                ),
                true,
            );
            assert!(object_guard.is_able_to_attack());
            object_guard.weapon_set.add_weapon_template_set(set);
            object_guard.refresh_weapon_set().unwrap();
            assert!(object_guard.get_current_weapon().is_some());
            assert_eq!(
                object_guard
                    .get_current_weapon()
                    .map(|(weapon, _slot)| weapon.peek_status_at(crate::helpers::TheGameLogic::get_frame())),
                Some(WeaponStatus::ReadyToFire)
            );
            assert!(
                object_guard
                    .get_weapon_in_slot(WeaponSlotType::Secondary)
                    .is_none()
            );
        }

        let module_data = game_engine::common::thing::module::ModuleDataHandle::new(AssistedTargetingUpdateModuleData {
            targeting: AssistedTargeting { clip_size: 1, weapon_slot: WeaponSlotType::Secondary as u8 },
            ..Default::default()
        });
        let assisted = AssistedTargetingUpdate::new_with_module_data(Arc::clone(&object), module_data).unwrap();

        let peer = Arc::new(RwLock::new(Object::new_test(0xA5515701, 100.0)));
        let _peer_loan = peer.write().unwrap();
        assert!(assisted.is_free_to_assist());
        drop(object);
        assert!(
            !assisted.is_free_to_assist(),
            "retired owner cannot bind to the same-ID peer"
        );
    }

    #[test]
    fn assisting_weapon_slot_parse_accepts_exact_ini_names_only() {
        let mut ini = INI::new();
        let mut data = AssistedTargetingUpdateModuleData::default();
        parse_weapon_slot(&mut ini, &mut data, &["secondary"]).unwrap();
        assert_eq!(data.targeting.weapon_slot, WeaponSlotType::Secondary as u8);
        parse_weapon_slot(&mut ini, &mut data, &["TERTIARY"]).unwrap();
        assert_eq!(data.targeting.weapon_slot, WeaponSlotType::Tertiary as u8);
        assert!(
            parse_weapon_slot(&mut ini, &mut data, &["SECONDARY_WEAPON"]).is_err(),
            "C++ parseLookupList recognizes only PRIMARY/SECONDARY/TERTIARY"
        );
    }

    #[test]
    fn assisted_targeting_is_free_to_assist_observes_status_under_write_guard() {
        // hq-2qedt.81: C++ isFreeToAssist calls Weapon::getStatus, which writes
        // mutable m_status; Rust must own that write via &mut observe_status,
        // not a read-lock get_status AtomicU8 side-effect.
        let src = include_str!("assisted_targeting_update.rs");
        let body_start = src.find("fn is_free_to_assist(&self) -> bool {").unwrap();
        let body_end = body_start + src[body_start..].find("fn assist_attack").unwrap();
        let body = &src[body_start..body_end];
        assert!(body.contains("me_arc.write()"), "must take write guard");
        assert!(!body.contains("me_arc.read()"), "must not use read guard");
        assert!(body.contains("observe_status"), "must observe via &mut owner");
        assert!(!body.contains(".get_status()"), "must not use legacy &self get_status");
    }
}
