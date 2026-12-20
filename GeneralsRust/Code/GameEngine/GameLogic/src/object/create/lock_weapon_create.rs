//! LockWeaponCreate module - Locks the weapon choice to the slot specified on creation
//!
//! C++ Source: GameLogic/Object/Create/LockWeaponCreate.cpp

use std::sync::Arc;

use crate::object::create::CreateModule;
use crate::weapon::WeaponLockType;
use game_engine::common::thing::module::{CreateInterface, Thing as ThingTrait};

pub use game_engine::common::thing::module_data::create_die::LockWeaponCreateModuleData;


/// LockWeaponCreate module implementation
#[derive(Debug)]
pub struct LockWeaponCreate {
    base: CreateModule,
    module_data: game_engine::common::thing::module::ModuleDataHandle,
}

impl LockWeaponCreate {
    pub fn new(thing: Arc<dyn ThingTrait>, module_data: game_engine::common::thing::module::ModuleDataHandle) -> Self {
        Self {
            base: CreateModule::new(thing),
            module_data,
        }
    }
}

impl CreateInterface for LockWeaponCreate {
    fn on_create(&self) {}

    fn on_build_complete(&self) {
        self.base.on_build_complete();
    }

    fn on_build_complete_with_owner(&self, owner: &mut dyn std::any::Any) {
        self.base.on_build_complete();

        let Some(obj) = owner.downcast_mut::<crate::object::Object>() else {
            return;
        };
        if obj.get_id() == 0 {
            return;
        }

        let slot = self.module_data.read().as_any()
            .downcast_ref::<LockWeaponCreateModuleData>()
            .expect("LockWeaponCreate data type").slot_to_lock;
        obj.set_weapon_lock(slot, WeaponLockType::LockedPermanently);
    }

    fn should_do_on_build_complete(&self) -> bool {
        self.base.should_do_on_build_complete()
    }
}
