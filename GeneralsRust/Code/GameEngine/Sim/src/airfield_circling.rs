//! Fuel damage and the airfield search interval for JetAI's circling state.

use crate::time::{LOGIC_FRAME_TIMESTEP, LOGIC_HZ};

/// JetAIUpdate.cpp applies the authored fraction of maximum body health per
/// second, in logic-frame increments.
pub fn fuel_damage_per_update(rate_per_second: f32, max_health: f32) -> f32 {
    if rate_per_second > 0.0 {
        rate_per_second * LOGIC_FRAME_TIMESTEP * max_health
    } else {
        0.0
    }
}

/// C++ JetAIUpdate.cpp decrements the counter on each circling update.
/// Its snapshot omits the counter, so the default requests an immediate search.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AirfieldSearchCadence {
    updates_remaining: u32,
}

impl AirfieldSearchCadence {
    pub const IDLE: Self = Self { updates_remaining: 0 };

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
