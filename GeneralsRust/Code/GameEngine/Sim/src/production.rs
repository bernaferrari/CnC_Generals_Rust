//! Integer production progress at the simulation update rate.

use crate::time::LOGIC_FRAMES_PER_SECOND;
use serde::{Deserialize, Serialize};

/// Receiving-world identity retained while a special-power construction
/// button is in placement mode. C++ stores the CommandButton pointer on the
/// producer's ProductionUpdate; the simulation roster records the exact
/// admitted button and target. ProductionUpdate.h marks that pointer
/// `NO NEED TO SAVE DATA ON THIS FIELD`, so this analogue has no serde codec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSpecialPowerConstructionButton {
    pub command_button_name: String,
    pub template_name: String,
    pub special_power_name: String,
    pub options_bits: u32,
}

/// The four C++ ProductionUpdate doors and the exit reserved for this cycle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProductionDoorState {
    /// DoorInfo phase per exit (0 idle, 1 opening, 2 waiting open, 4 closing).
    pub phases: [u8; 4],
    /// Absolute frame at which each door's phase reaches its deadline.
    pub phase_end_frames: [u32; 4],
    /// Reserved ExitDoorType index, starting at DOOR_1.
    pub active_index: u8,
    /// Per-exit DoorInfo::m_holdOpen.
    pub hold_opens: [bool; 4],
}

/// C++ `ProductionUpdate` recomputes this integer threshold on every update.
///
/// Units use `ThingTemplate::calcTimeToBuild`, which divides the integer base
/// frame count by the current low-power penalty rate and truncates.  Upgrades
/// use `UpgradeTemplate::calcTimeToBuild`, whose retail implementation ignores
/// power.  A zero authored duration remains immediately complete; positive
/// sub-frame durations use one update so the queue cannot divide by zero.
pub fn production_total_logic_frames(total_time: f32, is_upgrade: bool, power_factor: f32) -> u32 {
    if !total_time.is_finite() || total_time <= 0.0 {
        return 0;
    }

    // C++ assigns the product into an Int before applying the later modifiers.
    let base_frames = (total_time * LOGIC_FRAMES_PER_SECOND)
        .trunc()
        .clamp(1.0, u32::MAX as f32) as u32;
    if is_upgrade {
        return base_frames;
    }

    // ThingTemplate::calcTimeToBuild clamps the penalty rate to at least .01
    // and C++ `Int /= Real` truncates the resulting threshold.
    let rate = power_factor.clamp(0.01, 1.0);
    ((base_frames as f32 / rate)
        .trunc()
        .clamp(1.0, u32::MAX as f32)) as u32
}

/// Recover an integer counter from old float-only snapshots exactly once.
/// New queue entries have both zero progress and zero construction frames, so
/// this cannot turn a newly queued item into a partially complete one.
pub fn production_frames_from_legacy_progress(
    progress: f32,
    total_time: f32,
    total_frames: u32,
) -> u32 {
    if total_frames == 0 || !progress.is_finite() || !total_time.is_finite() || total_time <= 0.0 {
        return 0;
    }
    if progress >= total_time {
        return total_frames;
    }
    ((progress.max(0.0) / total_time).clamp(0.0, 1.0) * total_frames as f32).floor() as u32
}

/// Presentation/UI seconds retained for compatibility with existing queue
/// consumers.  Authority always uses the integer counter and threshold above.
pub fn production_progress_from_logic_frames(
    construction_frames: u32,
    total_frames: u32,
    total_time: f32,
) -> f32 {
    if !total_time.is_finite() || total_time <= 0.0 || total_frames == 0 {
        return total_time.max(0.0);
    }
    total_time * (construction_frames.min(total_frames) as f32 / total_frames as f32)
}
