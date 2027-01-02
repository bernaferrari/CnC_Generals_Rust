//! Object module scheduling. The world lends callbacks its own indexed heap,
//! even when the outer GameLogic lock is held by the frame driver.
use super::GameLogic;
use crate::common::ObjectID;
use crate::lock_or_recover;
use crate::object::Object;
use game_engine::common::thing::update_module::{
    SleepyUpdatePhase as Phase, UpdateModulePtr,
};
use generals_game_domain::indexed_heap::IndexedHeap;
use std::sync::{Arc, Mutex, RwLock, Weak};

// Two copies of an authored behavior on an object are distinct. The entry
// retains the allocation for the entire lifetime of its key. Addresses never
// determine execution order and never enter save data or the simulation CRC.
#[derive(Clone, Copy, Eq, PartialEq, Hash)]
struct ModuleId(usize);

fn identity(module: &UpdateModulePtr) -> ModuleId {
    ModuleId(Arc::as_ptr(module).addr())
}

#[derive(Clone)]
struct Registration {
    owner: ObjectID,
    actor: Weak<RwLock<Object>>,
    module: UpdateModulePtr,
    phase: Phase,
}

type SharedSchedule = Arc<Mutex<Schedule>>;

#[derive(Default)]
pub(crate) struct Schedule {
    heap: IndexedHeap<ModuleId, Registration>,
    current: Option<ModuleId>,
}

impl Schedule {

    pub(crate) fn unregister(shared: &SharedSchedule, owner: ObjectID, module: UpdateModulePtr) {
        let key = identity(&module);
        let mut schedule = lock_or_recover(shared);
        if schedule
            .heap
            .get(key)
            .is_some_and(|entry| entry.value.owner == owner)
        {
            schedule.heap.erase(key);
        }
    }
}

// Clear the in-flight marker on successful completion, errors and unwinds.

impl GameLogic {

    pub(super) fn clear_schedule(&mut self) {
        let prior = std::mem::take(&mut *lock_or_recover(&self.schedule));
        drop(prior);
    }
}
