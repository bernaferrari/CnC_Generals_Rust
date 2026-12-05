//! The installed PowerPlantUpdate module's per-object rod continuation.

/// C++ `PowerPlantUpdate::m_extended` plus the host wake-frame bookkeeping.
///
/// PowerPlantUpdate.cpp: `extendRods(TRUE)` sets `m_extended` immediately and
/// sleeps `RodsExtendTime` frames; `update()` then swaps
/// POWER_PLANT_UPGRADING for POWER_PLANT_UPGRADED and sleeps forever, while
/// `extendRods(FALSE)` retracts instantly. The host residual retains the
/// absolute completion frame explicitly (`0` = no pending completion).
///
/// The idle pair (`extended == false && done_frame == 0`) is the canonical
/// absent state in the sparse roster: roster writes normalize it to removal,
/// matching the legacy flat Object fields whose capture skipped exactly that
/// pair. `PowerPlantUpdate::xfer` v1 serializes `m_extended` through the
/// receiving world's typed PPRD rows, so this analogue needs no serde codec
/// of its own.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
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
