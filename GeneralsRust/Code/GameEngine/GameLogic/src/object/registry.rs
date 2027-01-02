//! World-owned object lookup and deferred destruction. Compatibility callers
//! use the same registry as their GameLogic, even inside an update.

use crate::common::ObjectID;
use crate::object::Object;
use crate::scripting::engine::{ScriptEngineHandle, WeakScriptEngineHandle};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};

/// Shared handle to a registered object, resolved transiently by id. The
/// registry is the owner; callers must not store these handles (host-only runs
/// have an empty registry, so id-keyed lookups fail closed there — see the
/// Wave 276 gates in `ai/turret.rs`).
pub(crate) type SharedObjectHandle = Arc<RwLock<Object>>;

/// Internal storage for the registry.
#[derive(Default)]
struct RegistryStore {
    /// Strong handles: registry is the ID→Object authority until unregister/destroy.
    objects: HashMap<ObjectID, SharedObjectHandle>,
    destroy_list: VecDeque<(ObjectID, SharedObjectHandle)>,
    // The object template is fixed at construction. Include registrations
    // with a borrowed object until its first readable defense update.
    point_defense: BTreeSet<ObjectID>,
}

impl RegistryStore {
    fn register(
        &mut self,
        id: ObjectID,
        object: &Arc<RwLock<Object>>,
    ) -> Option<Arc<RwLock<Object>>> {
        self.objects.insert(id, Arc::clone(object))
    }

    fn unregister(&mut self, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
        self.point_defense.remove(&id);
        self.objects.remove(&id)
    }

    fn get(&self, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
        self.objects.get(&id).cloned()
    }
}

struct OwningGameLogic {
    logic: Weak<Mutex<crate::system::game_logic::GameLogic>>,
    partition: Weak<RwLock<crate::object::collide::partition_manager::PartitionManager>>,
}

/// Public façade matching the legacy `ObjectRegistry` API.
#[derive(Default)]
pub(crate) struct ObjectRegistry {
    store: RwLock<RegistryStore>,
    /// Wave 247: lock-free empty short-circuit for host/presentation path.
    /// Kept in sync under the same write lock as map mutations.
    live_count: AtomicUsize,
    /// GameLogic of the world that owns this registry (C++ `TheGameLogic` of
    /// that engine). Used by modules needing the driving instance.
    owning_logic: OnceLock<OwningGameLogic>,
    /// The owning world's `TheScriptEngine` slot (weak: the engine holds this
    /// registry for cave actions).
    owning_scripts: OnceLock<WeakScriptEngineHandle>,
}

impl ObjectRegistry {
    /// Bind the GameLogic that owns this registry. The first owner wins; a
    /// second, different owner is rejected.
    pub(crate) fn bind_owning_logic(
        &self,
        logic: &Arc<Mutex<crate::system::game_logic::GameLogic>>,
        partition: Weak<RwLock<crate::object::collide::partition_manager::PartitionManager>>,
    ) -> Result<(), &'static str> {
        let logic = Arc::downgrade(logic);
        let bound = self.owning_logic.get_or_init(|| OwningGameLogic {
            logic: logic.clone(),
            partition,
        });
        if Weak::ptr_eq(&bound.logic, &logic) {
            Ok(())
        } else {
            Err("ObjectRegistry already belongs to another GameLogic")
        }
    }

    /// Bind the script engine slot of the world that owns this registry.
    pub(crate) fn bind_owning_scripts(&self, scripts: &ScriptEngineHandle) {
        let _ = self.owning_scripts.set(scripts.downgrade());
    }

    pub(crate) fn owning_logic(&self) -> Option<Arc<Mutex<crate::system::game_logic::GameLogic>>> {
        self.owning_logic.get()?.logic.upgrade()
    }

    /// Read the actual GameLogic centre index even during its update. This
    /// link does not keep that spatial state alive after its owner retires.
    pub(crate) fn owning_partition(
        &self,
    ) -> Option<Arc<RwLock<crate::object::collide::partition_manager::PartitionManager>>> {
        self.owning_logic.get()?.partition.upgrade()
    }

    /// C++ `TheScriptEngine->removeObjectFromAttackPriority`-style cleanup on
    /// the owning world's engine only.
    fn clear_owned_attack_priority(&self, id: ObjectID) {
        let Some(scripts) = self.owning_scripts.get().and_then(WeakScriptEngineHandle::upgrade) else {
            return;
        };
        if let Ok(mut engine_guard) = scripts.try_write()
            && let Some(engine) = engine_guard.as_mut() {
                engine.clear_object_attack_priority_set(id);
            }
    }

    #[inline]
    fn set_live_count(&self, n: usize) {
        self.live_count.store(n, Ordering::Release);
    }

    /// Register a live object handle.
    pub(crate) fn register_object(&self, id: ObjectID, object: &SharedObjectHandle) {
        // Direct factory registrations can precede GameLogic admission.
        if let Ok(mut actor) = object.try_write() {
            actor.record_admission(object);
        }
        self.register_admitted(id, object);
    }

    pub(crate) fn register_admitted(&self, id: ObjectID, object: &SharedObjectHandle) {
        // Never borrow an actor while holding the registry guard.
        let candidate = object
            .try_read()
            .map_or(true, |actor| actor.point_defense_modules().next().is_some());
        let replaced = {
            let mut guard = crate::write_or_recover(&self.store);
            if candidate {
                guard.point_defense.insert(id);
            } else {
                guard.point_defense.remove(&id);
            }
            let replaced = guard.register(id, object);
            self.set_live_count(guard.objects.len());
            replaced
        };
        // Object::drop can query the registry through pathfinder cleanup.
        // Never run it while this registry's write lock is held.
        drop(replaced);
    }

    /// A queued object or projectile may outlive its numeric ID.
    pub(crate) fn unregister_if_same(&self, id: ObjectID, actor: &SharedObjectHandle) -> bool {
        self.unregister(id, Some(actor))
    }

    fn unregister(&self, id: ObjectID, expected: Option<&SharedObjectHandle>) -> bool {
        let removed = {
            let mut store = crate::write_or_recover(&self.store);
            if let Some(expected) = expected
                && !store.objects.get(&id).is_some_and(|live| Arc::ptr_eq(live, expected))
            {
                return false;
            }
            let removed = store.unregister(id);
            self.set_live_count(store.objects.len());
            removed
        };
        // Drop outside the lock, before clearing the actor's script priority.
        drop(removed);
        self.clear_owned_attack_priority(id);
        true
    }

    /// Callbacks can already hold GameLogic. Queue exact handles in the
    /// world registry, and never hold its lock while notifying an actor.
    pub(crate) fn queue_destroy(&self, id: ObjectID, actor: &SharedObjectHandle) {
        let mut store = crate::write_or_recover(&self.store);
        store.destroy_list.push_back((id, Arc::clone(actor)));
    }

    /// The world and its GameLogic share one index, including during update.
    pub(crate) fn get_object(&self, id: ObjectID) -> Option<SharedObjectHandle> {
        if self.is_empty() {
            return None;
        }
        self.store.read().ok()?.get(id)
    }

    /// Borrow-first object access without keeping an Arc at the call site.
    /// Prefer this over `get_object(id).read()` when the registry handle need
    /// not outlive the callback. Intermediate step toward retiring Arc stores.
    pub(crate) fn with_object<R>(&self, id: ObjectID, f: impl FnOnce(&Object) -> R) -> Option<R> {
        let arc = self.get_object(id)?;
        let guard = arc.read().ok()?;
        Some(f(&guard))
    }

    /// Mutable borrow-first object access without keeping an Arc at the call site.
    pub(crate) fn with_object_mut<R>(&self, id: ObjectID, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        let arc = self.get_object(id)?;
        let mut guard = arc.write().ok()?;
        Some(f(&mut guard))
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.live_count.load(Ordering::Acquire) == 0
    }

    pub(crate) fn get_all_object_ids(&self) -> Vec<ObjectID> {
        if self.is_empty() {
            return Vec::new();
        }
        crate::read_or_recover(&self.store)
            .objects
            .keys()
            .copied()
            .collect()
    }

    /// Clear all registered handles.
    pub(crate) fn clear(&self) {
        let removed = if let Ok(mut guard) = self.store.write() {
            let removed = std::mem::take(&mut *guard);
            self.set_live_count(0);
            removed
        } else {
            RegistryStore::default()
        };
        // Destructors may re-enter ObjectRegistry while unwinding their
        // world-side registrations, so release the lock before dropping them.
        drop(removed);
    }
}

/// Call-site-compatible proxy; resolves the published world's registry.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ObjectRegistryGlobal;

pub(crate) static OBJECT_REGISTRY: ObjectRegistryGlobal = ObjectRegistryGlobal;

impl ObjectRegistryGlobal {
    fn try_get(self) -> Option<std::sync::Arc<ObjectRegistry>> {
        crate::system::engine_stores::try_active_services()
            .map(|services| std::sync::Arc::clone(services.object_registry()))
    }

    fn get(self) -> std::sync::Arc<ObjectRegistry> {
        self.try_get().unwrap_or_else(|| {
            panic!(
                "ObjectRegistry requires with_world_services / install_services (no process bag)"
            )
        })
    }

    pub(crate) fn get_object(self, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
        self.try_get()?.get_object(id)
    }

    pub(crate) fn with_object<R>(self, id: ObjectID, f: impl FnOnce(&Object) -> R) -> Option<R> {
        self.get().with_object(id, f)
    }

    pub(crate) fn with_object_mut<R>(self, id: ObjectID, f: impl FnOnce(&mut Object) -> R) -> Option<R> {
        self.get().with_object_mut(id, f)
    }

    pub(crate) fn is_empty(self) -> bool {
        // Host matches never admit crate Objects; unbound ⇒ empty (fail closed).
        self.try_get().map(|registry| registry.is_empty()).unwrap_or(true)
    }

    pub(crate) fn get_all_object_ids(self) -> Vec<ObjectID> {
        self.get().get_all_object_ids()
    }
}

/// Process-wide mutex for tests that clear/register objects on the shared
/// [`OBJECT_REGISTRY`] / GameLogic singleton. Parallel weapon collision tests
/// otherwise clobber each other mid-assertion.
#[cfg(test)]
pub(crate) fn test_isolation_lock() -> &'static std::sync::Mutex<()> {
    test_isolation_lock_cell::LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

#[cfg(test)]
mod test_isolation_lock_cell {
    use std::sync::{Mutex, OnceLock};
    pub(super) static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
}
