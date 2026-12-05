//! Active `JetOrHeliReloadAmmoState` continuation for a parked aircraft.

use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirfieldRearm {
    duration: NonZeroU32,
    ready_frame: u32,
}

impl AirfieldRearm {
    pub fn begin(now: u32, duration: u32) -> Self {
        let duration = NonZeroU32::new(duration).unwrap_or(NonZeroU32::MIN);
        Self {
            duration,
            ready_frame: now.saturating_add(duration.get()),
        }
    }

    /// Convert the two frame fields retained by the legacy JetAI snapshot.
    pub fn from_frame_state(duration: u32, ready_frame: u32) -> Option<Self> {
        Some(Self {
            duration: NonZeroU32::new(duration)?,
            ready_frame,
        })
    }

    pub fn frame_state(self) -> (u32, u32) {
        (self.duration.get(), self.ready_frame)
    }

    pub fn ready_frame(self) -> u32 {
        self.ready_frame
    }

    /// C++ JetAIUpdate.cpp applies the same fraction to each WeaponSet slot.
    pub fn clip_fraction(self, now: u32) -> f32 {
        if now >= self.ready_frame {
            return 1.0;
        }
        let duration = self.duration.get();
        let remaining = self.ready_frame - now;
        duration.saturating_sub(remaining) as f32 / duration as f32
    }
}
