//! C++ `HijackerUpdate` runtime state (`HijackerUpdate.cpp:29-222`).

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// Live `HijackerUpdate` continuation owned by a hijacker object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HijackerState {
    /// C++ `HijackerUpdate::m_targetID`.
    #[serde(default)]
    pub vehicle_id: Option<ObjectId>,
    /// C++ `HijackerUpdate::m_isInVehicle`.
    #[serde(default)]
    pub in_vehicle: bool,
    /// C++ `HijackerUpdate::m_update`.
    #[serde(default)]
    pub update_active: bool,
    /// C++ `HijackerUpdate::m_wasTargetAirborne`.
    #[serde(default)]
    pub was_airborne: bool,
    /// C++ `HijackerUpdate::m_ejectPos`.
    #[serde(default)]
    pub eject_pos: Option<[f32; 3]>,
}

impl HijackerState {
    /// C++ `HijackerUpdate` enter-vehicle setup before `Object::leaveGroup`.
    pub fn enter_vehicle(&mut self, vehicle_id: ObjectId) {
        self.vehicle_id = Some(vehicle_id);
        self.in_vehicle = true;
        self.update_active = true;
    }

    /// Record the hijacked vehicle's airborne state and eject position for this frame.
    pub fn record_vehicle_pose(&mut self, airborne: bool, eject_pos: [f32; 3]) {
        self.was_airborne = airborne;
        self.eject_pos = Some(eject_pos);
    }

    /// C++ `HijackerUpdate::update` clears `m_wasTargetAirborne` when not riding.
    pub fn clear_airborne_when_idle(&mut self) {
        self.was_airborne = false;
    }

    /// C++ `HijackerUpdate::update` completion after ejecting from a missing target.
    /// Intentionally retains `eject_pos`, matching the original field writes.
    pub fn clear_on_eject(&mut self) {
        self.vehicle_id = None;
        self.in_vehicle = false;
        self.update_active = false;
        self.was_airborne = false;
    }

    /// Clear every field before applying a fresh save-load record.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// True when any field differs from default (used by SABL snapshot capture).
    pub fn has_persisted_state(&self) -> bool {
        self.vehicle_id.is_some()
            || self.in_vehicle
            || self.update_active
            || self.was_airborne
            || self.eject_pos.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_has_no_persisted_state() {
        let state = HijackerState::default();
        assert_eq!(state.vehicle_id, None);
        assert!(!state.in_vehicle);
        assert!(!state.update_active);
        assert!(!state.was_airborne);
        assert_eq!(state.eject_pos, None);
        assert!(!state.has_persisted_state());
    }

    #[test]
    fn enter_record_and_eject_preserve_cpp_semantics() {
        let mut state = HijackerState::default();
        state.enter_vehicle(ObjectId(52));
        assert_eq!(state.vehicle_id, Some(ObjectId(52)));
        assert!(state.in_vehicle);
        assert!(state.update_active);
        assert!(state.has_persisted_state());

        let pose = [-0.0, f32::MIN_POSITIVE, 6.0];
        state.record_vehicle_pose(true, pose);
        assert!(state.was_airborne);
        let Some(stored) = state.eject_pos else {
            panic!("eject position");
        };
        assert_eq!(stored[0].to_bits(), (-0.0f32).to_bits());
        assert_eq!(stored[1].to_bits(), f32::MIN_POSITIVE.to_bits());
        assert_eq!(stored[2].to_bits(), 6.0f32.to_bits());

        state.clear_on_eject();
        assert_eq!(state.vehicle_id, None);
        assert!(!state.in_vehicle);
        assert!(!state.update_active);
        assert!(!state.was_airborne);
        let Some(retained) = state.eject_pos else {
            panic!("C++ retains eject position");
        };
        assert_eq!(retained[0].to_bits(), (-0.0f32).to_bits());
        assert_eq!(retained[1].to_bits(), f32::MIN_POSITIVE.to_bits());
        assert_eq!(retained[2].to_bits(), 6.0f32.to_bits());
    }

    #[test]
    fn reset_clears_all_fields() {
        let mut state = HijackerState {
            vehicle_id: Some(ObjectId(7)),
            in_vehicle: true,
            update_active: true,
            was_airborne: true,
            eject_pos: Some([-0.0, f32::MIN_POSITIVE, 3.0]),
        };
        state.reset();
        assert_eq!(state, HijackerState::default());
        assert!(!state.has_persisted_state());
    }
}
