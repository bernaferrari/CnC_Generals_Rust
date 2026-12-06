//! Time and grant state owned by one StealthUpdate instance.

use serde::{Deserialize, Serialize};

pub const STEALTH_UPDATE_PULSE_PHASE_RATE: f32 = 0.2;

/// The module's simulation state. Object status, scheduler state and disguise
/// targets are owned by the object and the systems that act on them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StealthUpdateRuntime {
    pub allowed_frame: u32,
    pub detection_expires_frame: u32,
    /// StealthUpdate::xfer leaves the next Black Market scan at its birth value.
    #[serde(skip)]
    pub next_black_market_check_frame: u32,
    pub frames_granted: u32,
    pub enabled: bool,
    pub pulse_phase_rate: f32,
    pub pulse_phase: f32,
}

impl Default for StealthUpdateRuntime {
    fn default() -> Self {
        Self {
            allowed_frame: 0,
            detection_expires_frame: 0,
            next_black_market_check_frame: 0,
            frames_granted: 0,
            enabled: false,
            pulse_phase_rate: STEALTH_UPDATE_PULSE_PHASE_RATE,
            pulse_phase: 0.0,
        }
    }
}

impl StealthUpdateRuntime {
    pub fn grant(&mut self, frame: u32, frames: u32) {
        self.enabled = true;
        self.allowed_frame = frame;
        self.frames_granted = frames;
    }

    pub fn revoke_grant(&mut self) {
        self.enabled = false;
        self.allowed_frame = u32::MAX;
        self.frames_granted = 0;
    }

    /// Returns the expired-grant edge. Zero denotes a permanent or absent grant.
    pub fn tick_grant(&mut self) -> bool {
        if self.frames_granted == 0 {
            return false;
        }
        self.frames_granted -= 1;
        self.frames_granted == 0
    }

    pub fn saved_state(self) -> Self {
        Self {
            next_black_market_check_frame: 0,
            ..self
        }
    }
}


/// C++ PartitionManager.cpp:5469–5535. Resolve the exceptional facts only for
/// the branch that reads them. A disguiser without a proven apparent player
/// does not count as hidden for enemy acquisition.
pub fn partition_stealth_hides<E>(
    stealthed: bool,
    detected: bool,
    disguiser: bool,
    disguise_is_enemy: impl FnOnce() -> Result<Option<bool>, E>,
    enemy_occupants_are_hidden: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    if stealthed && !detected {
        if !disguiser {
            return Ok(true);
        }
        Ok(disguise_is_enemy()? == Some(false))
    } else {
        enemy_occupants_are_hidden()
    }
}
