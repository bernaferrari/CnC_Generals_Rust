use super::TheActionManager;
use crate::ai::CommandSourceType;
use crate::common::ObjectID;
use crate::object::Object;

impl TheActionManager {
    pub fn can_pick_up_prisoner(_obj: &Object, _prisoner: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_get_repaired_at(_obj: &Object, _repair_dest: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_transfer_supplies_at(_obj: &Object, _transfer_dest: &Object) -> bool { false }
    pub fn can_dock_at(_obj: &Object, _dock_dest: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_get_healed_at(_obj: &Object, _heal_dest: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_repair_object(_obj: &Object, _object_to_repair: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_resume_construction_of(_obj: &Object, _object_being_constructed: &Object, _command_source: CommandSourceType) -> bool { false }
    pub(crate) fn can_resume_construction_with_builder(_obj: &Object, _object_being_constructed: &Object, _command_source: CommandSourceType, _active_target: Option<ObjectID>) -> bool { false }
}
