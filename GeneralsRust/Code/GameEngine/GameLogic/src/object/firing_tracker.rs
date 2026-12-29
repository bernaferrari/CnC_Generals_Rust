//! Compatibility shim for legacy Object/FiringTracker naming, plus Object hooks
//! that drive the ctor-helper tracker (update, pre-attack stretch, shockwave pose).

pub use crate::helpers::FiringTracker;

use super::object_impl_imports::*;
use super::*;

impl Object {
    /// Drive the object-owned FiringTracker UpdateModule (C++ ctor helper on `m_behaviors`).
    pub(super) fn update_firing_tracker(&mut self, frame: u32) {
        let Some(mut tracker) = self.installed.helpers.firing_tracker.take() else {
            return;
        };
        let _ = tracker.update_for_owner(self, frame);
        self.installed.helpers.firing_tracker = Some(tracker);
    }

}
