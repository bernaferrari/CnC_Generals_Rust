use std::sync::{Arc, RwLock, Weak};

use crate::GameLogicResult;
use crate::common::{Coord3D, INVALID_ID, ObjectID, Real, UnsignedInt};
use crate::modules::{
    BehaviorModuleInterface, ProjectileUpdateInterface, UPDATE_SLEEP_FOREVER,
    UpdateModuleInterface, UpdateSleepTime,
};
use crate::object::Object;
use crate::weapon::{WeaponSlotType, WeaponTemplate};
use game_engine::common::ini::ini_particle_sys::ParticleSystemTemplate;
use game_engine::common::thing::module::ModuleDataHandle;

pub use generals_sim::object::missile_ai_update::MissileAIUpdateModuleData;

#[derive(Debug, Clone, Default)]
pub struct MissileAIUpdate;

impl MissileAIUpdate {
    pub fn new(_data: ModuleDataHandle, _current_frame: UnsignedInt) -> Self {
        Self
    }

    pub fn projectile_handle_collision(&mut self, _other: Option<ObjectID>) -> bool {
        false
    }

    pub fn update(
        &mut self,
        _current_frame: UnsignedInt,
        _current_pos: Coord3D,
    ) -> GameLogicResult<()> {
        Ok(())
    }

    pub fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        _frames: UnsignedInt,
        _current_frame: UnsignedInt,
    ) {
    }

    pub fn projectile_now_jammed(&mut self) {}

    pub fn projectile_get_launcher_id(&self) -> ObjectID {
        INVALID_ID
    }
}

pub struct MissileAIUpdateBehavior {
    update: MissileAIUpdate,
}

impl MissileAIUpdateBehavior {
    pub fn new(
        _object: Arc<RwLock<Object>>,
        module_data: ModuleDataHandle,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        if !module_data.is::<MissileAIUpdateModuleData>() {
            return Err("Invalid MissileAIUpdateModuleData".into());
        }
        Ok(Self {
            update: MissileAIUpdate::new(module_data, 0),
        })
    }

    pub fn update_mut(&mut self) -> &mut MissileAIUpdate {
        &mut self.update
    }

    pub fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        _frames: UnsignedInt,
        _current_frame: UnsignedInt,
    ) {
    }
}

impl UpdateModuleInterface for MissileAIUpdateBehavior {
    fn update(&mut self) -> Result<UpdateSleepTime, Box<dyn std::error::Error + Send + Sync>> {
        Ok(UPDATE_SLEEP_FOREVER)
    }
}

impl ProjectileUpdateInterface for MissileAIUpdateBehavior {
    fn projectile_update(&mut self, _object_id: ObjectID, _delta_time: Real) {}

    fn projectile_get_launcher_id(&self) -> ObjectID {
        INVALID_ID
    }

    fn projectile_now_jammed(&mut self) {}

    fn set_frames_till_countermeasure_diversion_occurs(
        &mut self,
        _frames: UnsignedInt,
        _current_frame: UnsignedInt,
    ) {
    }
}

impl BehaviorModuleInterface for MissileAIUpdateBehavior {
    fn get_module_name(&self) -> &'static str {
        "MissileAIUpdate"
    }

    fn get_update(&mut self) -> Option<&mut dyn UpdateModuleInterface> {
        Some(self)
    }

    fn get_projectile_update_interface(&mut self) -> Option<&mut dyn ProjectileUpdateInterface> {
        Some(self)
    }
}
