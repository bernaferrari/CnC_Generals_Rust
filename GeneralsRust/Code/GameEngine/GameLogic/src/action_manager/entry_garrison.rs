use super::{CanEnterType, TheActionManager};
use crate::ai::CommandSourceType;
use crate::common::ObjectID;
use crate::object::Object;
use std::sync::{Arc, RwLock};

impl TheActionManager {
    pub fn can_enter_object(
        _obj: &Object,
        _object_to_enter: &Object,
        _command_source: CommandSourceType,
        _mode: CanEnterType,
    ) -> bool {
        false
    }

    pub fn can_enter_object_with_lookup(
        _obj: &Object,
        _object_to_enter: &Object,
        _command_source: CommandSourceType,
        _mode: CanEnterType,
        _lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
    ) -> bool {
        false
    }

    pub(crate) fn can_enter_object_in_world(
        _obj: &Object,
        _object_to_enter: &Object,
        _command_source: CommandSourceType,
        _mode: CanEnterType,
        _world: &crate::system::engine_stores::WorldServices,
    ) -> bool {
        false
    }

    pub fn can_enter_object_with_services(
        _obj: &Object,
        _object_to_enter: &Object,
        _command_source: CommandSourceType,
        _mode: CanEnterType,
        _lookup: &dyn Fn(ObjectID) -> Option<Arc<RwLock<Object>>>,
        _shrouded: &dyn Fn(&Object, &Object, CommandSourceType) -> bool,
        _wants_collision: &dyn Fn(&Object, &Object) -> bool,
        _valid_container: &dyn Fn(&dyn crate::modules::ContainModuleInterface, &Object, &Object, bool) -> bool,
    ) -> bool {
        false
    }

    pub fn can_garrison(
        _obj: &Object,
        _target: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }

    pub fn can_player_garrison(
        _player: &crate::player::Player,
        _target: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }
}
