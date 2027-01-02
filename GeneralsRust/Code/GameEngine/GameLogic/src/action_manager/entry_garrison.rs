use super::{CanEnterType, TheActionManager};
use crate::ai::CommandSourceType;
use crate::common::ObjectID;
use crate::object::Object;
use std::sync::{Arc, RwLock};

impl TheActionManager {
    pub fn can_garrison(
        _obj: &Object,
        _target: &Object,
        _command_source: CommandSourceType,
    ) -> bool {
        false
    }
}
