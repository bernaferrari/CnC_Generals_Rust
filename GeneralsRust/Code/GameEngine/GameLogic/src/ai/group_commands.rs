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

    pub(crate) fn remove_owned_member(&mut self, _owner: &mut Object) -> bool {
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

    pub fn get_all_ids(&self) -> &Vec<ObjectId> {
        &self.member_list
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

    pub(crate) fn get_speed_with_borrowed_member(
        &mut self,
        _owner: &Arc<RwLock<Object>>,
        _installed_ai: &Arc<Mutex<dyn AIUpdateInterface>>,
        _speed: Real,
    ) -> Real {
        self.speed
    }

    pub fn get_center(&self) -> Option<Coord3D> {
        None
    }

    pub fn group_move_to_position(
        &self,
        _position: &Coord3D,
        _add_waypoint: bool,
        _cmd_source: CommandSourceType,
    ) {
    }

    pub fn group_tighten_to_position(
        &self,
        _position: &Coord3D,
        _add_waypoint: bool,
        _cmd_source: CommandSourceType,
    ) {
    }

    pub fn group_attack_move_to_position(
        &self,
        _position: &Coord3D,
        _cmd_source: CommandSourceType,
    ) {
    }

    pub fn get_special_power_source_object(
        &self,
        _special_power_id: u32,
    ) -> Option<Arc<RwLock<Object>>> {
        None
    }

    pub fn get_command_button_source_object(
        &self,
        _command_type: crate::commands::command::CommandType,
    ) -> Option<Arc<RwLock<Object>>> {
        None
    }
}

impl AiCommandInterface for AiGroup {
    fn ai_do_command(&mut self, _params: &AiCommandParams) -> Result<(), AiError> {
        Ok(())
    }
}
