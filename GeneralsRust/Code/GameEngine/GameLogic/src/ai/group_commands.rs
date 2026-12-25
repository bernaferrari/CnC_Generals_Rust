//! Stubbed AiGroup command methods (signatures preserved for callers).

use super::{
    AiCommandInterface, AiCommandParams, AiError, AiGroup, AttitudeType, CommandSourceType,
    Coord3D, ObjectId, Real,
};
use crate::modules::AIUpdateInterface;
use crate::object::Object;
use std::sync::{Arc, Mutex, RwLock};

impl AiGroup {
    pub fn get_id(&self) -> u32 {
        self.id
    }

    pub fn add(&mut self, _obj: ObjectId) {}

    pub fn remove(&mut self, _obj: ObjectId) -> bool {
        false
    }

    pub fn is_member(&self, _obj: ObjectId) -> bool {
        false
    }

    pub fn get_count(&self) -> usize {
        self.member_list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.member_list.is_empty()
    }

    pub fn recompute_group_speed(&mut self) {}

    pub fn set_attitude(&mut self, _attitude: AttitudeType) -> Result<(), AiError> {
        Ok(())
    }

    pub fn get_attitude(&self) -> Result<AttitudeType, AiError> {
        Ok(AttitudeType::Normal)
    }

    pub fn is_idle(&self) -> bool {
        true
    }

    pub fn is_busy(&self) -> bool {
        false
    }

    pub fn get_speed(&mut self) -> Real {
        self.speed
    }

    pub fn get_center(&self) -> Option<Coord3D> {
        None
    }

}

impl AiCommandInterface for AiGroup {
    fn ai_do_command(&mut self, _params: &AiCommandParams) -> Result<(), AiError> {
        Ok(())
    }
}
