use super::TheActionManager;
use crate::ai::CommandSourceType;
use crate::object::Object;

impl TheActionManager {
    pub fn can_convert_object_to_car_bomb(_obj: &Object, _object_to_convert: &Object, _command_source: CommandSourceType) -> bool { false }
    pub(crate) fn can_convert_object_to_car_bomb_in_world(_obj: &Object, _object_to_convert: &Object, _command_source: CommandSourceType, _world: &crate::system::engine_stores::WorldServices) -> bool { false }
    pub fn can_hijack_vehicle(_obj: &Object, _object_to_hijack: &Object, _command_source: CommandSourceType) -> bool { false }
    pub(crate) fn can_hijack_vehicle_in_world(_obj: &Object, _object_to_hijack: &Object, _command_source: CommandSourceType, _world: &crate::system::engine_stores::WorldServices) -> bool { false }
    pub fn can_sabotage_building(_obj: &Object, _object_to_sabotage: &Object, _command_source: CommandSourceType) -> bool { false }
    pub(crate) fn can_sabotage_building_in_world(_obj: &Object, _object_to_sabotage: &Object, _command_source: CommandSourceType, _world: &crate::system::engine_stores::WorldServices) -> bool { false }
    pub fn can_make_object_defector(_obj: &Object, _object_to_make_defector: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_capture_building(_obj: &Object, _object_to_capture: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_disable_vehicle_via_hacking(_obj: &Object, _object_to_hack: &Object, _command_source: CommandSourceType, _check_source_requirements: bool) -> bool { false }
    pub fn can_steal_cash_via_hacking(_obj: &Object, _object_to_hack: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_disable_building_via_hacking(_obj: &Object, _object_to_hack: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_snipe_vehicle(_obj: &Object, _object_to_snipe: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_bribe_unit(_obj: &Object, _object_to_bribe: &Object, _command_source: CommandSourceType) -> bool { false }
    pub fn can_cut_building_power(_obj: &Object, _building: &Object, _command_source: CommandSourceType) -> bool { false }
}
