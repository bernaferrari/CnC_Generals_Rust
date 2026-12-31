//! Object module scheduling. The world lends callbacks its own indexed heap,
//! even when the outer GameLogic lock is held by the frame driver.
use super::{GameLogic, GameLogicError};
use crate::common::ObjectID;
use crate::lock_or_recover;
use crate::object::Object;
use crate::object::registry::{ObjectRegistry, SharedObjectHandle};
use game_engine::common::thing::update_module::{
    SleepyUpdatePhase as Phase, UpdateModulePtr, UpdateScheduleContext, UpdateSleepTime,
};
use generals_game_domain::indexed_heap::{IndexedHeap, IndexedHeapEntry};
use generals_sim::recurring::UPDATE_SLEEP_FOREVER;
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

fn priority(frame: u32, phase: Phase) -> u32 {
    (frame.min(UPDATE_SLEEP_FOREVER) << 2) | phase as u32
}

impl Schedule {
    pub(crate) fn len(&self) -> usize {
        self.heap.len()
    }

    pub(crate) fn register(
        shared: &SharedSchedule,
        owner: ObjectID,
        module: UpdateModulePtr,
        wake_frame: u32,
        now: u32,
        objects: &ObjectRegistry,
    ) -> Result<(), GameLogicError> {
        let actor = objects
            .get_object(owner)
            .ok_or(GameLogicError::ObjectNotFound(owner))?;
        let actor = Arc::downgrade(&actor);
        let key = identity(&module);
        // GameLogic.cpp:3872–3904. Unarmed registrations first run at frame 1.
        let wake = wake_frame.max(now).clamp(1, UPDATE_SLEEP_FOREVER);
        let existing = lock_or_recover(shared)
            .heap
            .get(key)
            .map(|entry| (entry.value.owner, entry.value.actor.ptr_eq(&actor)));
        if let Some((id, same_actor)) = existing {
            if id != owner || !same_actor {
                return Err(GameLogicError::InvalidState(format!(
                    "update for object {id} cannot be attached to {owner}"
                )));
            }
            Self::awaken(shared, &module, wake, now);
            return Ok(());
        }
        let phase = {
            let mut update = module.try_write().map_err(|error| {
                GameLogicError::InvalidState(format!("cannot register update for {owner}: {error}"))
            })?;
            let phase = update.get_update_phase();
            update.record_scheduled_wake(wake, phase);
            phase
        };
        lock_or_recover(shared).heap.push(IndexedHeapEntry {
            key,
            priority: priority(wake, phase),
            value: Registration {
                owner,
                actor,
                module,
                phase,
            },
        });
        Ok(())
    }

    pub(crate) fn awaken(shared: &SharedSchedule, module: &UpdateModulePtr, frame: u32, now: u32) {
        let key = identity(module);
        let frame = frame.max(now).min(UPDATE_SLEEP_FOREVER);
        let phase = {
            let mut schedule = lock_or_recover(shared);
            let Some(entry) = schedule.heap.get(key) else {
                return;
            };
            let old = entry.priority >> 2;
            // GameLogic.cpp:2964–2983. The current module's return value wins.
            // SLEEP_NONE must never postpone a sibling already due this frame.
            if schedule.current == Some(key)
                || old == frame
                || (now > 0 && old == now && frame == now.saturating_add(1))
            {
                return;
            }
            let phase = entry.value.phase;
            schedule.heap.reschedule(key, priority(frame, phase));
            phase
        };
        // A compatibility caller may still hold the proxy; the heap remains
        // authoritative and the next completed update writes its new clock.
        match module.try_write() {
            Ok(mut update) => update.record_scheduled_wake(frame, phase),
            Err(error) => log::warn!("could not mirror scheduled wake at frame {frame}: {error}"),
        }
    }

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
struct RunningUpdate(SharedSchedule);

impl Drop for RunningUpdate {
    fn drop(&mut self) {
        lock_or_recover(&self.0).current = None;
    }
}

struct Callback<'a> {
    schedule: &'a SharedSchedule,
    now: u32,
    loading_map: bool,
    destroy: bool,
}

impl UpdateScheduleContext for Callback<'_> {
    fn frame(&self) -> u32 {
        self.now
    }
    fn loading_map(&self) -> Option<bool> {
        Some(self.loading_map)
    }

    fn awaken(&mut self, module: &UpdateModulePtr, wake_frame: u32) {
        Schedule::awaken(self.schedule, module, wake_frame, self.now);
    }

    fn unregister(&mut self, module: &UpdateModulePtr) {
        let removed = lock_or_recover(self.schedule).heap.erase(identity(module));
        drop(removed);
    }

    fn stage_owner_destruction(&mut self) {
        self.destroy = true;
    }
}

impl GameLogic {
    pub fn get_number_sleepy_updates(&self) -> usize {
        lock_or_recover(&self.schedule).len()
    }

    pub fn register_sleepy_update_module(
        &mut self,
        owner: ObjectID,
        module: UpdateModulePtr,
        wake_frame: u32,
    ) {
        if let Err(error) = Schedule::register(
            &self.schedule,
            owner,
            module,
            wake_frame,
            self.get_frame(),
            &self.objects,
        ) {
            log::error!("{error}");
        }
    }

    pub fn friend_awaken_update_module(&mut self, module: &UpdateModulePtr, wake_frame: u32) {
        Schedule::awaken(&self.schedule, module, wake_frame, self.get_frame());
    }

    pub fn unregister_update_module(&mut self, owner: ObjectID, module: UpdateModulePtr) {
        Schedule::unregister(&self.schedule, owner, module);
    }

    pub(super) fn clear_schedule(&mut self) {
        let prior = std::mem::take(&mut *lock_or_recover(&self.schedule));
        drop(prior);
    }

    pub(super) fn remove_scheduled_owner(&mut self, id: ObjectID, actor: &SharedObjectHandle) {
        let actor = Arc::downgrade(actor);
        // GameLogic.cpp:2479–2497 removes in reverse heap order.
        let mut schedule = lock_or_recover(&self.schedule);
        let keys: Vec<_> = schedule
            .heap
            .iter()
            .rev()
            .filter(|entry| entry.value.owner == id && entry.value.actor.ptr_eq(&actor))
            .map(|entry| entry.key)
            .collect();
        let removed: Vec<_> = keys
            .into_iter()
            .filter_map(|key| schedule.heap.erase(key))
            .collect();
        drop(schedule);
        drop(removed);
    }

    pub(super) fn run_due_updates(&mut self) -> Result<(), GameLogicError> {
        let now = self.get_frame();
        loop {
            let registration = {
                let mut schedule = lock_or_recover(&self.schedule);
                let Some(entry) = schedule.heap.peek() else {
                    return Ok(());
                };
                let wake = entry.priority >> 2;
                if wake > now || wake == UPDATE_SLEEP_FOREVER {
                    return Ok(());
                }
                let registration = entry.value.clone();
                schedule.current = Some(entry.key);
                registration
            };
            // Never run behavior code with the schedule or object locked.
            let _running = RunningUpdate(Arc::clone(&self.schedule));
            self.dispatch_update(&registration, now)?;
        }
    }

    fn dispatch_update(
        &mut self,
        registration: &Registration,
        now: u32,
    ) -> Result<(), GameLogicError> {
        let Registration {
            owner,
            actor,
            module,
            phase,
        } = registration;
        let Some(object) = self
            .find_object_by_id(*owner)
            .filter(|handle| actor.ptr_eq(&Arc::downgrade(handle)))
        else {
            Schedule::unregister(&self.schedule, *owner, module.clone());
            return Ok(());
        };
        let disabled = object
            .try_read()
            .map_err(|error| {
                GameLogicError::InvalidState(format!("cannot read update owner {owner}: {error}"))
            })?
            .get_disabled_flags();
        let mut callback = Callback {
            schedule: &self.schedule,
            now,
            loading_map: self.is_loading_map(),
            destroy: false,
        };
        let mut update = module.try_write().map_err(|error| {
            GameLogicError::InvalidState(format!("cannot dispatch update for {owner}: {error}"))
        })?;
        let delay =
            if disabled.any() && !disabled.intersects(update.get_disabled_types_to_process()) {
                UpdateSleepTime::None
            } else {
                update.update_scheduled(&mut callback).map_err(|error| {
                    GameLogicError::InvalidState(format!("update for {owner} failed: {error}"))
                })?
            };
        let wake = now
            .saturating_add(delay.to_u32().max(1))
            .min(UPDATE_SLEEP_FOREVER);
        // C++ keeps the current slot in the heap until after update(). A
        // callback which unregistered itself must not be added back here.
        let retained = lock_or_recover(&self.schedule)
            .heap
            .complete_root_update(identity(module), priority(wake, *phase));
        if retained {
            update.record_scheduled_wake(wake, *phase);
        }
        drop(update);
        if callback.destroy
            && self
                .find_object_by_id(*owner)
                .is_some_and(|live| Arc::ptr_eq(&live, &object))
        {
            self.destroy_object(*owner);
        }
        Ok(())
    }
}
