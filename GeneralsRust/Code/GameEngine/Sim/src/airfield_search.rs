//! Search interval for JetAI's circling state.

use crate::time::LOGIC_HZ;

/// C++ JetAIUpdate.cpp decrements the counter on each circling update.
/// Its snapshot omits the counter, so the default requests an immediate search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AirfieldSearchCadence {
    updates_remaining: u32,
}

impl AirfieldSearchCadence {
    pub fn begin() -> Self {
        Self {
            updates_remaining: LOGIC_HZ,
        }
    }

    pub fn tick(&mut self) -> bool {
        self.updates_remaining = self.updates_remaining.saturating_sub(1);
        if self.updates_remaining != 0 {
            return false;
        }
        self.updates_remaining = LOGIC_HZ;
        true
    }
}
