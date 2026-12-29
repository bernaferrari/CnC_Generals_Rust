//! Typed save projection of the live panic continuation.
use generals_sim::object::ai::PanicRuntime;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Save-time projection of existing Object movement fields needed by the
/// inherited C++ `AIInternalMoveToState::xfer`. These values are not stored a
/// second time in the live PanicRuntime; ObjectSnapshot::movement remains the
/// canonical path and target-position record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanicSaveState {
    pub(crate) panic: PanicRuntime,
    pub(crate) requested_destination: Option<Vec3>,
    pub(crate) path_goal_position: Option<Vec3>,
    pub(crate) waiting_for_path: bool,
    pub(crate) path_timestamp: u32,
    pub(crate) adjust_destinations: bool,
    pub(crate) path_extra_distance: f32,
    pub(crate) wander_width_factor: f32,
    pub(crate) retry_path: bool,
    pub(crate) try_one_more_repath: bool,
    pub(crate) is_blocked_and_stuck: bool,
    pub(crate) num_frames_blocked: u32,
}

impl PanicSaveState {
    pub(crate) fn capture(panic: &PanicRuntime, object: &super::Object) -> Self {
        Self {
            panic: *panic,
            requested_destination: object.motion.navigation.requested_destination,
            path_goal_position: object.motion.navigation.path_goal_position,
            waiting_for_path: object.motion.navigation.waiting_for_path,
            path_timestamp: object.motion.navigation.path_timestamp,
            adjust_destinations: object.adjust_destinations(),
            path_extra_distance: object.motion.navigation.path_extra_distance,
            wander_width_factor: object.motion.locomotor.wander_width_factor,
            retry_path: object.motion.blocking.retry_path,
            try_one_more_repath: object.motion.blocking.try_one_more_repath,
            is_blocked_and_stuck: object.motion.blocking.is_blocked_and_stuck,
            num_frames_blocked: object.motion.blocking.num_frames_blocked,
        }
    }

    pub(crate) fn restore_into(self, object: &mut super::Object) {
        object.unit_ai_runtime.set_panic(Some(self.panic));
        object.motion.navigation.requested_destination = self.requested_destination;
        object.motion.navigation.path_goal_position = self.path_goal_position;
        object.motion.navigation.waiting_for_path = self.waiting_for_path;
        object.motion.navigation.path_timestamp = self.path_timestamp;
        object.set_adjust_destinations(self.adjust_destinations);
        object.motion.navigation.path_extra_distance = self.path_extra_distance;
        object.motion.locomotor.wander_width_factor = self.wander_width_factor;
        object.motion.blocking.retry_path = self.retry_path;
        object.motion.blocking.try_one_more_repath = self.try_one_more_repath;
        object.motion.blocking.is_blocked_and_stuck = self.is_blocked_and_stuck;
        object.motion.blocking.num_frames_blocked = self.num_frames_blocked;
        object.orders.is_panicking = true;
    }
}
