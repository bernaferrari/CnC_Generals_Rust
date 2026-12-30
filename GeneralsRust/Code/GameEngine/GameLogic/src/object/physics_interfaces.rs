//! Borrowed access to the one physics state owned by an installed module.
//!
//! The descriptor owns no mutable physics and adds no lock or allocation. The
//! lease holds the canonical module guard. Independently shared railroad and
//! injected physics keep their existing shared storage explicitly.

use crate::modules::PhysicsBehavior;
use crate::object::behavior::physics_update::PhysicsBehaviorUpdate;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, LockResult, Mutex, MutexGuard, PoisonError, TryLockError, TryLockResult};

pub(super) type PhysicsModule =
    crate::contain_module_overrides::ActiveBehaviorModule<PhysicsBehaviorUpdate>;

impl super::Object {
    /// Resolve one installed update proxy from its exact module entry, rejecting
    /// duplicate descriptors and registrations that only share a class name.
    pub(crate) fn installed_update_proxy_named(
        &self,
        name: &str,
    ) -> Result<game_engine::common::thing::update_module::UpdateModulePtr, String> {
        let mut entries = self
            .installed
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.name().as_str() == name
                    && (entry.mask().0
                        & game_engine::common::thing::module::ModuleInterfaceType::UPDATE.0)
                        != 0
            });
        let (index, _) = entries.next().ok_or("installed update descriptor absent")?;
        if entries.next().is_some() {
            return Err("duplicate installed update descriptors".into());
        }
        let mut registrations = self
            .installed
            .updates
            .iter()
            .filter(|registration| registration.module_index == Some(index));
        let proxy = registrations
            .next()
            .ok_or("installed update proxy absent")?;
        if registrations.next().is_some() {
            return Err("duplicate update proxy registrations".into());
        }
        Ok(proxy.module.clone())
    }
}

#[derive(Clone, Debug)]
pub struct PhysicsInterfaceHandle {
    kind: PhysicsInterfaceKind,
}

#[derive(Clone, Debug)]
enum PhysicsInterfaceKind {
    Module(Arc<Mutex<PhysicsModule>>),
    Shared(Arc<Mutex<dyn PhysicsBehavior>>),
}

/// Exclusive borrow of the original module's physics state. This contains the
/// actual storage guard; access cannot outlive the descriptor it borrows.
pub struct PhysicsInterfaceLease<'a> {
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
    pub(super) fn from_module(module: Arc<Mutex<PhysicsModule>>) -> Self {
        Self {
            kind: PhysicsInterfaceKind::Module(module),
        }
    }

    /// Borrow canonical physics state, reporting poison exactly as its storage
    /// does. No independently synchronized interface wrapper is involved.
    pub fn access(&self) -> LockResult<PhysicsInterfaceLease<'_>> {
        match &self.kind {
            PhysicsInterfaceKind::Module(module) => {
                map_access(module.lock(), PhysicsInterfaceLeaseKind::Module)
            }
            PhysicsInterfaceKind::Shared(physics) => {
                map_access(physics.lock(), PhysicsInterfaceLeaseKind::Shared)
            }
        }
    }

    /// Nonblocking canonical-state borrow. Busy module access is not a zero
    /// velocity or a successful dropped mutation.
    pub fn try_access(&self) -> TryLockResult<PhysicsInterfaceLease<'_>> {
        match &self.kind {
            PhysicsInterfaceKind::Module(module) => {
                map_try_access(module.try_lock(), PhysicsInterfaceLeaseKind::Module)
            }
            PhysicsInterfaceKind::Shared(physics) => {
                map_try_access(physics.try_lock(), PhysicsInterfaceLeaseKind::Shared)
            }
        }
    }

    /// Keep the same recovery policy as ModuleEntry::with_module.
    pub(crate) fn with_physics<R>(&self, f: impl FnOnce(&mut dyn PhysicsBehavior) -> R) -> R {
        let mut lease = self.access().unwrap_or_else(PoisonError::into_inner);
        f(&mut *lease)
    }

    /// CPP reset effects remain synchronous, but wake registration happens
    /// after the installed module loan ends so it can record its actual wake.
    pub(crate) fn reset_dynamic_physics_borrowed(&self) {
        match &self.kind {
            PhysicsInterfaceKind::Module(module) => {
                let wake = crate::lock_or_recover(module)
                    .behavior_mut()
                    .reset_dynamic_physics_borrowed();
                if let Some(wake) = wake {
                    wake.apply();
                }
            }
            PhysicsInterfaceKind::Shared(_) => {
                self.with_physics(|physics| physics.reset_dynamic_physics())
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

fn map_try_access<'a, G>(
    result: TryLockResult<G>,
    map: impl FnOnce(G) -> PhysicsInterfaceLeaseKind<'a>,
) -> TryLockResult<PhysicsInterfaceLease<'a>> {
    match result {
        Ok(guard) => Ok(PhysicsInterfaceLease { kind: map(guard) }),
        Err(TryLockError::WouldBlock) => Err(TryLockError::WouldBlock),
        Err(TryLockError::Poisoned(poisoned)) => Err(TryLockError::Poisoned(PoisonError::new(
            PhysicsInterfaceLease {
                kind: map(poisoned.into_inner()),
            },
        ))),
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
