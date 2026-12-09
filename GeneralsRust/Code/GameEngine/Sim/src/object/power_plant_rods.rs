//! The installed PowerPlantUpdate module's per-object rod continuation.

use serde::{Deserialize, Serialize};

/// C++ `PowerPlantUpdate::m_extended` plus the host wake-frame bookkeeping.
///
/// PowerPlantUpdate.cpp: `extendRods(TRUE)` sets `m_extended` immediately and
/// sleeps `RodsExtendTime` frames; `update()` then swaps
/// POWER_PLANT_UPGRADING for POWER_PLANT_UPGRADED and sleeps forever, while
/// `extendRods(FALSE)` retracts instantly. The host residual retains the
/// absolute completion frame explicitly (`0` = no pending completion).
///
/// The idle pair (`extended == false && done_frame == 0`) is the canonical
/// absent state in the sparse roster: roster writes normalize it to removal.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PowerPlantRods {
    /// C++ `PowerPlantUpdate::m_extended` (PowerPlantUpdate.cpp:42,69,81,97).
    pub extended: bool,
    /// Absolute frame when POWER_PLANT_UPGRADING → UPGRADED (0 = idle).
    pub done_frame: u32,
}

impl PowerPlantRods {
    /// The canonical idle state occupies no sparse roster slot.
    pub fn is_idle(self) -> bool {
        !self.extended && self.done_frame == 0
    }
}
