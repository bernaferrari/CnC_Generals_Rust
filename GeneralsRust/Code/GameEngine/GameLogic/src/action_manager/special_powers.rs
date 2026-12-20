use super::TheActionManager;
use crate::ai::CommandSourceType;
use crate::object::Object;
use crate::object::special_power_template::SpecialPowerTemplate;
use crate::object::special_power_types::SpecialPowerType;

impl TheActionManager {
    pub fn can_do_special_power_at_location(
        _obj: &Object,
        _loc: &crate::common::Coord3D,
        _command_source: CommandSourceType,
        _sp_template: &SpecialPowerTemplate,
        _object_in_way: Option<&Object>,
        _command_options: u32,
        _check_source_requirements: bool,
    ) -> bool {
        false
    }

    pub fn can_do_special_power_at_location_for_player(
        _power_type: SpecialPowerType,
        _loc: &crate::common::Coord3D,
        _player_index: crate::common::Int,
        _shroud_unknown_is_clear: bool,
    ) -> bool {
        false
    }

    pub fn can_do_special_power_at_object(
        _obj: &Object,
        _target: &Object,
        _command_source: CommandSourceType,
        _sp_template: &SpecialPowerTemplate,
        _command_options: u32,
        _check_source_requirements: bool,
    ) -> bool {
        false
    }

    pub fn can_do_special_power(
        _obj: &Object,
        _sp_template: &SpecialPowerTemplate,
        _command_source: CommandSourceType,
        _command_options: u32,
        _check_source_requirements: bool,
    ) -> bool {
        false
    }

    pub fn can_do_special_power_at_location_in_world(
        _obj: &Object,
        _loc: &crate::common::Coord3D,
        _command_source: CommandSourceType,
        _sp_template: &SpecialPowerTemplate,
        _object_in_way: Option<&Object>,
        _options: u32,
        _check_source_requirements: bool,
        _terrain: &crate::terrain::TerrainLogic,
        _partition: Option<&crate::object::collide::partition_manager::PartitionManager>,
    ) -> bool {
        false
    }

    pub fn can_override_special_power_destination(
        _obj: &Object,
        _loc: &crate::common::Coord3D,
        _sp_type: SpecialPowerType,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }
}
