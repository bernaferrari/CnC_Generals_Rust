use crate::common::ObjectID;
use crate::object::Object;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock, Weak};

#[derive(Default)]
struct LegacyObjectRegistry {
    objects: HashMap<ObjectID, Weak<RwLock<Object>>>,
}

impl LegacyObjectRegistry {

    fn unregister(&mut self, id: ObjectID) {
        self.objects.remove(&id);
    }

    fn len(&self) -> usize {
        self.objects.len()
    }
}

pub(crate) struct LegacyObjectRegistryFacade {
    store: RwLock<LegacyObjectRegistry>,
    /// Wave 248: lock-free empty short-circuit for host path (Main does not populate legacy).
    live_count: AtomicUsize,
}

impl Default for LegacyObjectRegistryFacade {
    fn default() -> Self {
        Self {
            store: RwLock::new(LegacyObjectRegistry::default()),
            live_count: AtomicUsize::new(0),
        }
    }
}

impl LegacyObjectRegistryFacade {
    #[inline]
    fn set_live_count(&self, n: usize) {
        self.live_count.store(n, Ordering::Release);
    }

    pub(crate) fn unregister_if_same(&self, id: ObjectID, actor: &Arc<RwLock<Object>>) {
        let mut store = crate::write_or_recover(&self.store);
        if store
            .objects
            .get(&id)
            .is_some_and(|entry| entry.ptr_eq(&Arc::downgrade(actor)))
        {
            store.unregister(id);
            self.set_live_count(store.len());
        }
    }
}

pub(crate) fn new_legacy_object_registry() -> Arc<LegacyObjectRegistryFacade> {
    Arc::new(LegacyObjectRegistryFacade::default())
}

