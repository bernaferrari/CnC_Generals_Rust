//! One canonical tracker: CPP FiringTracker::xfer340–360 saves consecutive
//! shots, victim and coast. Mean/Fast are Object WeaponBonus conditions,
//! represented by `continuous_fire_level`. Reload/audio timers are not saved.
use super::super::Object;
use crate::save_load::snapshot::object_lifecycle::ObjectLifecycleError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FiringTrackerPersist {
    consecutive_shots: u32,
    consecutive_target: Option<crate::game_logic::ObjectId>,
    continuous_fire_level: u8,
    coast_until_frame: u32,
}

impl FiringTrackerPersist {
    pub(crate) fn present(object: &Object) -> bool {
        object.armament.firing.consecutive_shots_at_target != 0
            || object.armament.firing.consecutive_shot_target.is_some()
            || object.armament.discharge.continuous_fire_level != 0
            || object.armament.discharge.continuous_fire_coast_until_frame != 0
    }
    pub(crate) fn apply(self, object: &mut Object) {
        object.armament.firing.consecutive_shots_at_target = self.consecutive_shots;
        object.armament.firing.consecutive_shot_target = self.consecutive_target;
        object.armament.discharge.continuous_fire_level = self.continuous_fire_level;
        object.armament.discharge.continuous_fire_coast_until_frame = self.coast_until_frame;
        // CPP constructor clears this non-Xfer timer before load.
        object.armament.discharge.frame_to_force_reload = 0;
    }

    pub(crate) fn capture(object: &Object) -> Result<Self, ObjectLifecycleError> {
        let state = Self {
            consecutive_shots: object.armament.firing.consecutive_shots_at_target,
            consecutive_target: object.armament.firing.consecutive_shot_target,
            continuous_fire_level: object.armament.discharge.continuous_fire_level,
            coast_until_frame: object.armament.discharge.continuous_fire_coast_until_frame,
        };
        state.validate()?;
        Ok(state)
    }

    pub(crate) fn validate(&self) -> Result<(), ObjectLifecycleError> {
        if self.consecutive_shots > i32::MAX as u32
            || self.continuous_fire_level > 2
            || self.consecutive_target.is_some_and(|id| id.0 == 0)
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "firing tracker",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "firing_tracker_persist/tests.rs"]
mod tests;
