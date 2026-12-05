//! C++ `RiderChangeContain` runtime rider binding and scuttle state
//! (`RiderChangeContain.cpp`).

use serde::{Deserialize, Serialize};

/// Live `RiderChangeContain` state owned by a rider-change transport object.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiderChangeState {
    /// Active parsed `RiderChangeContain::RiderN` ordinal.
    #[serde(default)]
    pub active_slot: Option<u8>,
    /// Active RiderN model-condition mask retained to undo on exit/replace.
    #[serde(default)]
    pub model_condition_mask: u128,
    /// Active RiderN ObjectStatus mask retained to undo on exit/replace.
    #[serde(default)]
    pub object_status_mask: u64,
    /// Frozen active WeaponSet token for the current rider.
    #[serde(default)]
    pub weapon_set: Option<String>,
    /// Frozen active locomotor set token for the current rider.
    #[serde(default)]
    pub locomotor_set: Option<String>,
    /// Exact active primary locomotor name selected from the parsed RiderN set.
    #[serde(default)]
    pub locomotor_name: Option<String>,
    /// C++ `RiderChangeContain::m_scuttledOnFrame` (0 = not scuttled).
    #[serde(default)]
    pub scuttled_on_frame: u32,
}

impl RiderChangeState {
    /// Apply an entering rider's parsed slot, masks, and locomotor binding.
    pub fn install_rider(
        &mut self,
        slot: u8,
        model_condition_mask: u128,
        object_status_mask: u64,
        locomotor_set: String,
        locomotor_name: String,
    ) {
        self.active_slot = Some(slot);
        self.model_condition_mask |= model_condition_mask;
        self.object_status_mask |= object_status_mask;
        self.locomotor_set = Some(locomotor_set);
        self.locomotor_name = Some(locomotor_name);
    }

    /// Clear the retained model-condition and status masks for an exiting rider.
    pub fn clear_masks(&mut self, model_mask: u128, status_mask: u64) {
        self.model_condition_mask &= !model_mask;
        self.object_status_mask &= !status_mask;
    }

    /// Clear active slot and locomotor binding when the active rider exits.
    pub fn clear_active_binding(&mut self) {
        self.active_slot = None;
        self.locomotor_set = None;
        self.locomotor_name = None;
    }

    /// Clear the six WSFL-persisted fields before restoring a save record.
    pub fn clear_persisted(&mut self) {
        self.weapon_set = None;
        self.active_slot = None;
        self.model_condition_mask = 0;
        self.object_status_mask = 0;
        self.locomotor_set = None;
        self.locomotor_name = None;
    }

    /// Mark the bike scuttled at `frame` (clamped to >= 1 so 0 means unset).
    pub fn mark_scuttled(&mut self, frame: u32) {
        self.scuttled_on_frame = frame.max(1);
    }

    /// Ensure the scuttle timer is non-zero without overwriting an earlier frame.
    pub fn ensure_scuttled(&mut self) {
        self.scuttled_on_frame = self.scuttled_on_frame.max(1);
    }

    /// True once an ordinary rider exit has started the scuttle timer.
    pub fn is_scuttled(&self) -> bool {
        self.scuttled_on_frame != 0
    }

    /// True when `frame` has reached `scuttled_on_frame + delay_frames`.
    pub fn is_scuttle_due(&self, frame: u32, delay_frames: u32) -> bool {
        self.scuttled_on_frame != 0
            && frame >= self.scuttled_on_frame.saturating_add(delay_frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_is_unscuttled_and_empty() {
        let state = RiderChangeState::default();
        assert_eq!(state.active_slot, None);
        assert_eq!(state.model_condition_mask, 0);
        assert_eq!(state.object_status_mask, 0);
        assert_eq!(state.weapon_set, None);
        assert_eq!(state.locomotor_set, None);
        assert_eq!(state.locomotor_name, None);
        assert_eq!(state.scuttled_on_frame, 0);
        assert!(!state.is_scuttled());
        assert!(!state.is_scuttle_due(u32::MAX, 0));
    }

    #[test]
    fn install_clear_and_scuttle_lifecycle() {
        let mut state = RiderChangeState {
            weapon_set: Some("WEAPON_RIDER2".to_string()),
            ..Default::default()
        };
        state.install_rider(
            2,
            0b1011,
            0b0111,
            "RiderLocomotorSet".to_string(),
            "RiderLocomotor".to_string(),
        );
        assert_eq!(state.active_slot, Some(2));
        assert_eq!(state.model_condition_mask, 0b1011);
        assert_eq!(state.object_status_mask, 0b0111);
        assert_eq!(state.locomotor_set.as_deref(), Some("RiderLocomotorSet"));
        assert_eq!(state.locomotor_name.as_deref(), Some("RiderLocomotor"));

        state.clear_masks(0b0011, 0b0101);
        assert_eq!(state.model_condition_mask, 0b1000);
        assert_eq!(state.object_status_mask, 0b0010);
        state.clear_active_binding();
        assert_eq!(state.active_slot, None);
        assert_eq!(state.locomotor_set, None);
        assert_eq!(state.locomotor_name, None);

        state.mark_scuttled(0);
        assert_eq!(state.scuttled_on_frame, 1);
        assert!(state.is_scuttled());
        state.mark_scuttled(10);
        assert_eq!(state.scuttled_on_frame, 10);
        assert!(!state.is_scuttle_due(19, 10));
        assert!(state.is_scuttle_due(20, 10));
        assert!(state.is_scuttle_due(21, 10));
        state.ensure_scuttled();
        assert_eq!(state.scuttled_on_frame, 10);

        state.weapon_set = Some("WEAPON_RIDER3".to_string());
        state.active_slot = Some(3);
        state.model_condition_mask = 0x77;
        state.object_status_mask = 0x55;
        state.locomotor_set = Some("SET".to_string());
        state.locomotor_name = Some("LOCO".to_string());
        state.clear_persisted();
        assert_eq!(state.weapon_set, None);
        assert_eq!(state.active_slot, None);
        assert_eq!(state.model_condition_mask, 0);
        assert_eq!(state.object_status_mask, 0);
        assert_eq!(state.locomotor_set, None);
        assert_eq!(state.locomotor_name, None);
        assert_eq!(state.scuttled_on_frame, 10);
        assert!(state.is_scuttled());
    }
}
