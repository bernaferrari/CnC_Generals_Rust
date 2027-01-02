//! Stubbed AiGroup command methods (signatures preserved for callers).

use super::{ AiGroup, ObjectId,
};

impl AiGroup {
    pub(crate) fn get_id(&self) -> u32 {
        self.id
    }

    pub(crate) fn remove(&mut self, _obj: ObjectId) -> bool {
        false
    }
}

