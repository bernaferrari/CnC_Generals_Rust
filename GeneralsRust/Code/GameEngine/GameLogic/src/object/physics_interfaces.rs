//! Borrowed access to the one physics state owned by an installed module.
//!
//! The descriptor owns no mutable physics and adds no lock or allocation. The
//! lease holds the canonical module guard. Independently shared railroad and
//! injected physics keep their existing shared storage explicitly.

use crate::modules::PhysicsBehavior;
use crate::object::behavior::physics_update::PhysicsBehaviorUpdate;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, LockResult, Mutex, MutexGuard, PoisonError};

pub(super) type PhysicsModule =
    crate::contain_module_overrides::ActiveBehaviorModule<PhysicsBehaviorUpdate>;

impl super::Object {
}

#[derive(Clone, Debug)]
pub(crate) struct PhysicsInterfaceHandle {
    kind: PhysicsInterfaceKind,
}

#[derive(Clone, Debug)]
enum PhysicsInterfaceKind {
    Module(Arc<Mutex<PhysicsModule>>),
    Shared(Arc<Mutex<dyn PhysicsBehavior>>),
}

/// Exclusive borrow of the original module's physics state. This contains the
/// actual storage guard; access cannot outlive the descriptor it borrows.
pub(crate) struct PhysicsInterfaceLease<'a> {
    kind: PhysicsInterfaceLeaseKind<'a>,
}

enum PhysicsInterfaceLeaseKind<'a> {
    Module(MutexGuard<'a, PhysicsModule>),
    Shared(MutexGuard<'a, dyn PhysicsBehavior + 'static>),
}

impl Deref for PhysicsInterfaceLease<'_> {
    type Target = dyn PhysicsBehavior;

    fn deref(&self) -> &Self::Target {
        match &self.kind {
            PhysicsInterfaceLeaseKind::Module(module) => module.behavior().physics_interface(),
            PhysicsInterfaceLeaseKind::Shared(physics) => &**physics,
        }
    }
}

impl DerefMut for PhysicsInterfaceLease<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match &mut self.kind {
            PhysicsInterfaceLeaseKind::Module(module) => {
                module.behavior_mut().physics_interface_mut()
            }
            PhysicsInterfaceLeaseKind::Shared(physics) => &mut **physics,
        }
    }
}

impl PhysicsInterfaceHandle {

    /// Borrow canonical physics state, reporting poison exactly as its storage
    /// does. No independently synchronized interface wrapper is involved.
    pub(crate) fn access(&self) -> LockResult<PhysicsInterfaceLease<'_>> {
        match &self.kind {
            PhysicsInterfaceKind::Module(module) => {
                map_access(module.lock(), PhysicsInterfaceLeaseKind::Module)
            }
            PhysicsInterfaceKind::Shared(physics) => {
                map_access(physics.lock(), PhysicsInterfaceLeaseKind::Shared)
            }
        }
    }
}

fn map_access<'a, G>(
    result: LockResult<G>,
    map: impl FnOnce(G) -> PhysicsInterfaceLeaseKind<'a>,
) -> LockResult<PhysicsInterfaceLease<'a>> {
    match result {
        Ok(guard) => Ok(PhysicsInterfaceLease { kind: map(guard) }),
        Err(poisoned) => Err(PoisonError::new(PhysicsInterfaceLease {
            kind: map(poisoned.into_inner()),
        })),
    }
}

impl From<Arc<Mutex<dyn PhysicsBehavior>>> for PhysicsInterfaceHandle {
    fn from(physics: Arc<Mutex<dyn PhysicsBehavior>>) -> Self {
        Self {
            kind: PhysicsInterfaceKind::Shared(physics),
        }
    }
}

impl<T: PhysicsBehavior + 'static> From<Arc<Mutex<T>>> for PhysicsInterfaceHandle {
    fn from(physics: Arc<Mutex<T>>) -> Self {
        let physics: Arc<Mutex<dyn PhysicsBehavior>> = physics;
        Self::from(physics)
    }
}
