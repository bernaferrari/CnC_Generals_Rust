//! Host KeepObjectDie residual (leave rubble in the world).
//!
//! C++: `KeepObjectDie::onDie` is intentionally empty. Its presence on a template
//! means the object has a die module, so the engine does **not** default to
//! `DestroyDie` (which calls `destroyObject` and removes it). Civilian /
//! tech buildings use `ModuleTag_IWantRubble` so rubble stays after death.
//!
//! Residual playability slice:
//! - Templates matching KeepObjectDie peels do not enqueue destroy/remove
//! - Death marks effectively-dead rubble (HP 0, rubble body state, unselectable)
//! - Object remains in the world store for presentation (RUBBLE mesh)
//!
//! Fail-closed: not full DieModule masks, garrison-contain built-in die, or
//! pathfind rubble cell registration.

use serde::{Deserialize, Serialize};

/// C++ KeepObjectDie residual runtime flag on Object.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostKeepObjectDieData {
    /// True once onDie residual has converted this object to lasting rubble.
    pub is_rubble: bool,
    /// Frame when rubble conversion happened (0 = never).
    pub rubble_frame: u32,
}

impl HostKeepObjectDieData {
    pub fn mark_rubble(&mut self, frame: u32) {
        self.is_rubble = true;
        self.rubble_frame = frame;
    }
}

