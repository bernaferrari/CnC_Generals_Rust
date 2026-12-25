//! ID-keyed unit handles for AI resolve.

#![allow(unused_imports)]

use super::identity::Unit;
use super::imports::*;

#[inline]
pub(super) fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

/// ID-keyed unit handles for AI resolve (borrow for the duration of an op).
/// Transitional: factory/tests register Arcs; not a second gameplay authority.
#[derive(Debug)]
#[allow(dead_code)]
pub struct UnitRegistry {
    pub(super) units: std::collections::HashMap<ObjectID, Weak<RwLock<Unit>>>,
}

impl UnitRegistry {
    pub(super) fn register(&mut self, id: ObjectID, unit: &Arc<RwLock<Unit>>) {
        if id != INVALID_ID {
            self.units.insert(id, Arc::downgrade(unit));
        }
    }

    pub(super) fn unregister(&mut self, id: ObjectID) {
        self.units.remove(&id);
    }

    pub(super) fn get(&mut self, id: ObjectID) -> Option<Arc<RwLock<Unit>>> {
        if id == INVALID_ID {
            return None;
        }
        if let Some(weak) = self.units.get(&id) {
            if let Some(arc) = weak.upgrade() {
                return Some(arc);
            }
        }
        self.units.retain(|_, w| w.strong_count() > 0);
        None
    }
}

fn unit_registry() -> Arc<StdRwLock<UnitRegistry>> {
    Arc::clone(
        crate::system::engine_stores::active_services()
            .unit_registry(),
    )
}

pub fn new_unit_registry() -> Arc<StdRwLock<UnitRegistry>> {
    Arc::new(StdRwLock::new(UnitRegistry {
        units: std::collections::HashMap::new(),
    }))
}

