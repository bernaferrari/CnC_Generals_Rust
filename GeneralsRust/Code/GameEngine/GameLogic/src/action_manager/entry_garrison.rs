use super::{CanEnterType, TheActionManager};
use crate::ai::CommandSourceType;
use crate::common::ObjectID;
use crate::object::Object;
use std::sync::{Arc, RwLock};

impl TheActionManager {

    pub(crate) fn can_enter_object_in_world(
        _obj: &Object,
        _object_to_enter: &Object,
        _command_source: CommandSourceType,
        _mode: CanEnterType,
        _world: &crate::system::engine_stores::WorldServices,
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

}
