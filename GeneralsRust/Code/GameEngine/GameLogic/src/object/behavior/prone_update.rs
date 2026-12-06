//! ProneUpdate - Rust conversion of C++ ProneUpdate
//!
//! Update module to encapsulate what it means to be "prone".
//! Units go prone when damaged, based on damage-to-frames ratio.
//! Author: Graham Smallwood, March 2002 (C++ version)
//! Rust conversion: 2025

use crate::common::xfer::XferExt;
use crate::common::{
    AsciiString, ModelConditionFlags, ModuleData, ObjectStatusMaskType, Real, UnsignedInt,
    XferVersion,
};
use crate::modules::{
    BehaviorModuleInterface, UPDATE_SLEEP_NONE, UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object as GameObject;
use crate::object::behavior::behavior_module::{BehaviorModuleData, xfer_update_module_base_state};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::{Snapshotable, Xfer};
use game_engine::common::thing::module::{
    Module, ModuleData as EngineModuleData, NameKeyType, ProneControlInterface,
};
use std::sync::{Arc, RwLock, Weak};

#[derive(Clone, Debug)]
pub struct ProneUpdateModuleData {
    pub base: BehaviorModuleData,
    /// Conversion from damage dealt to number of frames we cower
    pub damage_to_frames_ratio: Real,
}

impl Default for ProneUpdateModuleData {
    fn default() -> Self {
        Self {
            base: BehaviorModuleData::default(),
            damage_to_frames_ratio: 1.0,
        }
    }
}

crate::impl_behavior_module_data_via_base!(ProneUpdateModuleData, base);

impl ProneUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PRONE_UPDATE_FIELDS)
    }
}

fn parse_damage_to_frames_ratio(
    _ini: &mut INI,
    data: &mut ProneUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    data.damage_to_frames_ratio = INI::parse_real(token)?;
    Ok(())
}

const PRONE_UPDATE_FIELDS: &[FieldParse<ProneUpdateModuleData>] = &[FieldParse {
    token: "DamageToFramesRatio",
    parse: parse_damage_to_frames_ratio,
}];

/// ProneUpdate module - Makes units go prone when damaged
pub struct ProneUpdate {
    owner: Weak<RwLock<GameObject>>,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
    /// UpdateModule scheduler state serialized by the C++ base class.
    next_call_frame_and_phase: UnsignedInt,
    /// Number of frames remaining in prone state
    prone_frames: i32,
}

impl ProneUpdate {
    pub fn new(
        object: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<ProneUpdateModuleData>() {
            return Err("Invalid module data".into());
        }

        Ok(Self {
            owner: Arc::downgrade(&object),
            module_data,
            next_call_frame_and_phase: 0,
            prone_frames: 0,
        })
    }

    /// Make this unit go prone based on damage taken
    /// damage_dealt: The actual damage dealt to the unit
    pub fn go_prone(&mut self, damage_dealt: i32) {
        let was_prone = self.prone_frames > 0;
        let ratio = {
            let guard = self.module_data.read();
            guard.as_any().downcast_ref::<ProneUpdateModuleData>().expect("ProneUpdate module data type").damage_to_frames_ratio
        };
        self.prone_frames = generals_sim::object::prone_update::frames_after_damage(
            self.prone_frames,
            damage_dealt,
            ratio,
        );

        if !was_prone && self.prone_frames > 0 {
            self.start_prone_effects();
        }
    }

    /// Start prone visual and gameplay effects
    fn start_prone_effects(&self) {
        let Some(me_arc) = self.owner.upgrade() else {
            return;
        };
        if let Ok(mut me) = me_arc.write() {
            // Set NO_ATTACK status so unit can't fire while prone
            me.set_status(ObjectStatusMaskType::NO_ATTACK, true);
            me.set_model_condition_state(ModelConditionFlags::PRONE);
        }
    }

    /// Stop prone visual and gameplay effects
    fn stop_prone_effects(&self) -> bool {
        let Some(me_arc) = self.owner.upgrade() else {
            return true;
        };
        let Ok(mut me) = me_arc.write() else {
            return false;
        };
        me.set_status(ObjectStatusMaskType::NO_ATTACK, false);
        me.clear_model_condition_state(ModelConditionFlags::PRONE);
        true
    }
}

impl UpdateModuleInterface for ProneUpdate {
    fn update_simple(&mut self) -> UpdateSleepTime {
        if generals_sim::object::prone_update::tick_frames(&mut self.prone_frames)
            && !self.stop_prone_effects()
        {
            self.prone_frames = 1;
        }
        UPDATE_SLEEP_NONE
    }
}

impl BehaviorModuleInterface for ProneUpdate {
    fn get_module_name(&self) -> &'static str {
        "ProneUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_prone_control_interface(&mut self) -> Option<&mut dyn ProneControlInterface> {
        Some(self)
    }
}

impl ProneControlInterface for ProneUpdate {
    fn go_prone(&mut self, damage_dealt: i32) {
        ProneUpdate::go_prone(self, damage_dealt);
    }
}

impl Snapshotable for ProneUpdate {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let mut version: XferVersion = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| format!("Failed to xfer version: {:?}", e))?;
        xfer_update_module_base_state(xfer, &mut self.next_call_frame_and_phase)?;
        xfer.xfer_i32(&mut self.prone_frames)
            .map_err(|e| format!("Failed to xfer prone_frames: {:?}", e))?;
        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Glue that exposes ProneUpdate through the common Module trait.
pub struct ProneUpdateModule {
    behavior: ProneUpdate,
    module_name_key: NameKeyType,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl ProneUpdateModule {
    pub fn new(
        behavior: ProneUpdate,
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

    pub fn behavior_mut(&mut self) -> &mut ProneUpdate {
        &mut self.behavior
    }
}

impl Snapshotable for ProneUpdateModule {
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

impl Module for ProneUpdateModule {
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

    fn get_prone_control_interface(&mut self) -> Option<&mut dyn ProneControlInterface> {
        Some(self)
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

impl ProneControlInterface for ProneUpdateModule {
    fn go_prone(&mut self, damage_dealt: i32) {
        self.behavior.go_prone(damage_dealt);
    }
}

/// Interface for ProneUpdate behavior
pub trait ProneUpdateInterface {
    fn go_prone(&mut self, damage_dealt: i32);
}

impl ProneUpdateInterface for ProneUpdate {
    fn go_prone(&mut self, damage_dealt: i32) {
        ProneUpdate::go_prone(self, damage_dealt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prone_effects_keep_exact_owner_and_do_not_rebind_after_owner_expires() {
        const SAME_ID: crate::common::ObjectID = 0x5052_4F4E;
        let owner = Arc::new(RwLock::new(GameObject::new_test(SAME_ID, 100.0)));
        let foreign = Arc::new(RwLock::new(GameObject::new_test(SAME_ID, 200.0)));
        crate::object::registry::OBJECT_REGISTRY.register_object(SAME_ID, &foreign);
        let module_data = game_engine::common::thing::module::ModuleDataHandle::new(ProneUpdateModuleData::default());

        let mut prone = ProneUpdate::new(Arc::clone(&owner), module_data.clone()).unwrap();
        prone.go_prone(1);
        assert!(
            owner
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );
        assert!(
            !foreign
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );
        prone.update_simple();
        assert!(
            !owner
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );
        assert!(
            !foreign
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );

        let expiring_owner = Arc::new(RwLock::new(GameObject::new_test(SAME_ID, 300.0)));
        let mut expired = ProneUpdate::new(Arc::clone(&expiring_owner), module_data).unwrap();
        drop(expiring_owner);
        expired.go_prone(1);
        assert!(
            !foreign
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );
        expired.update_simple();
        assert!(
            !foreign
                .read()
                .unwrap()
                .test_status(crate::common::ObjectStatusTypes::NoAttack)
        );

        crate::object::registry::OBJECT_REGISTRY.unregister_object(SAME_ID);
    }

    #[test]
    fn prone_update_exposes_typed_control_interface() {
        let data = game_engine::common::thing::module::ModuleDataHandle::new(ProneUpdateModuleData {
            damage_to_frames_ratio: 2.0,
            ..ProneUpdateModuleData::default()
        });
        let behavior = ProneUpdate {
            owner: Weak::new(),
            module_data: data.clone(),
            next_call_frame_and_phase: 0,
            prone_frames: 0,
        };
        let mut module = ProneUpdateModule::new(behavior, &AsciiString::from("ProneUpdate"), data);

        let control = module
            .get_prone_control_interface()
            .expect("ProneUpdate should expose ProneControlInterface");
        control.go_prone(5);

        assert_eq!(module.behavior.prone_frames, 10);
    }
}

pub struct ProneUpdateFactory;
impl ProneUpdateFactory {
    pub fn create_behavior(
        thing: Arc<RwLock<GameObject>>,
        module_data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Result<Box<dyn BehaviorModuleInterface>, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Box::new(ProneUpdate::new(thing, module_data)?))
    }
}
