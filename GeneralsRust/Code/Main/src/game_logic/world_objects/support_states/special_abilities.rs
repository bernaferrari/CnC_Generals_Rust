//! C++ SpecialAbilityUpdate, capture, sabotage, laser, and RiderChange behavior.
use super::super::super::*;

/// C++ `SpecialAbilityUpdate::startPacking` / `onExit` always drop
/// `MODELCONDITION_RAISING_FLAG` so infantry capturers leave the flag pose.
pub(super) fn clear_raising_flag_model(object: &mut Object) {
    use crate::game_logic::host_enum_table_residual::raising_flag_model_bit;
    let bit = 1u128 << raising_flag_model_bit();
    if object.model_condition_bits & bit != 0 {
        object.model_condition_bits &= !bit;
    }
}

pub(super) enum SpecialAbilityTick {
    Waiting,
    Trigger,
    Finished,
}

use generals_sim::combat::laser_beam::LaserBeamKind;

mod pending;

include!("special_abilities/channels_and_audio.rs");
include!("special_abilities/fx_and_targeting.rs");
include!("special_abilities/leftover_lifecycle.rs");
include!("special_abilities/rider_change.rs");
include!("special_abilities/capture.rs");
include!("special_abilities/hacker_disable.rs");
