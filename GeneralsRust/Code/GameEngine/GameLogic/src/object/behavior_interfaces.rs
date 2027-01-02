//! Owned compatibility views of the classic Object behavior list.
//!
//! Helpers and template views contain no mutable gameplay state. Detached
//! views retain the authoritative ModuleEntry so callbacks may release the
//! Object borrow without resolving an ObjectId through another world.

use super::*;
use std::ops::{Deref, DerefMut};

#[derive(Clone)]
pub(crate) struct BehaviorInterfaceHandle {
    kind: BehaviorInterfaceKind,
}

#[derive(Clone)]
enum BehaviorInterfaceKind {
    Helper(CtorHelperBehavior),
    Template(TemplateModuleBehavior),
    #[cfg(any(test, feature = "internal"))]
    Injected(Arc<Mutex<dyn BehaviorModuleInterface>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BehaviorAccessError {
    Poisoned,
    Busy,
}

impl fmt::Display for BehaviorAccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Poisoned => "injected behavior mutex poisoned",
            Self::Busy => "injected behavior is already in use",
        })
    }
}

impl std::error::Error for BehaviorAccessError {}

pub(crate) struct BehaviorInterfaceLease<'a> {
    kind: BehaviorInterfaceLeaseKind<'a>,
}

enum BehaviorInterfaceLeaseKind<'a> {
    Owned(&'a mut dyn BehaviorModuleInterface),
    #[cfg(any(test, feature = "internal"))]
    Injected(std::sync::MutexGuard<'a, dyn BehaviorModuleInterface>),
}

impl Deref for BehaviorInterfaceLease<'_> {
    type Target = dyn BehaviorModuleInterface;

    fn deref(&self) -> &Self::Target {
        match &self.kind {
            BehaviorInterfaceLeaseKind::Owned(value) => &**value,
            #[cfg(any(test, feature = "internal"))]
            BehaviorInterfaceLeaseKind::Injected(value) => &**value,
        }
    }
}

impl DerefMut for BehaviorInterfaceLease<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match &mut self.kind {
            BehaviorInterfaceLeaseKind::Owned(value) => &mut **value,
            #[cfg(any(test, feature = "internal"))]
            BehaviorInterfaceLeaseKind::Injected(value) => &mut **value,
        }
    }
}

impl BehaviorInterfaceLease<'_> {
    /// Forward downcasts to the behavior, never the lease's blanket AsAny impl.
    pub(crate) fn as_any(&self) -> &dyn Any {
        crate::common::types::AsAny::as_any(&**self)
    }
}

impl BehaviorInterfaceHandle {

    #[cfg(any(test, feature = "internal"))]
    pub(super) fn injected(behavior: Arc<Mutex<dyn BehaviorModuleInterface>>) -> Self {
        Self {
            kind: BehaviorInterfaceKind::Injected(behavior),
        }
    }

    /// Borrow this owned view. Template callbacks still enter the one real
    /// module; the lease itself neither locks nor copies gameplay state.
    pub(crate) fn access(&mut self) -> Result<BehaviorInterfaceLease<'_>, BehaviorAccessError> {
        let kind = match &mut self.kind {
            BehaviorInterfaceKind::Helper(value) => BehaviorInterfaceLeaseKind::Owned(value),
            BehaviorInterfaceKind::Template(value) => BehaviorInterfaceLeaseKind::Owned(value),
            #[cfg(any(test, feature = "internal"))]
            BehaviorInterfaceKind::Injected(value) => BehaviorInterfaceLeaseKind::Injected(
                value.lock().map_err(|_| BehaviorAccessError::Poisoned)?,
            ),
        };
        Ok(BehaviorInterfaceLease { kind })
    }
}

/// C++ helper modules live on `m_behaviors` so destroy/damage/xfer walk them.
#[derive(Clone)]
struct CtorHelperBehavior {
    name: &'static str,
}

impl BehaviorModuleInterface for CtorHelperBehavior {
}

/// Template `ModuleEntry` listed after helpers on `get_behavior_modules()`.
#[derive(Clone)]
struct TemplateModuleBehavior {
    entry: Arc<ModuleEntry>,
}

impl BehaviorModuleInterface for TemplateModuleBehavior {

    fn get_destroy(&mut self) -> Option<&mut dyn crate::modules::DestroyModuleInterface> {
        if (self.entry.mask().0 & ModuleInterfaceType::DESTROY.0) != 0 {
            Some(self)
        } else {
            None
        }
    }

}

impl crate::modules::DestroyModuleInterface for TemplateModuleBehavior {
    fn on_destroy(&mut self, object_id: ObjectID) {
        let _ = object_id;
        self.entry.with_module(|module| module.on_delete());
    }
}

