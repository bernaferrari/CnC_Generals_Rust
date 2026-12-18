//! C++ movement yield-negotiation state (`m_moveOutOfWay1/2` and friends).
//!
//! Units blocking one another negotiate yields through these residuals: the
//! AI move-away command records who we yield for and where to, physics
//! collision raises the move-away handshake, deadlock resolution borrows the
//! blocking unit's path, and stopped overlap separation remembers the partner.

use generals_game_domain::ObjectId;
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Movement yield-negotiation state owned by one object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MovementYieldState {
    /// C++ `m_moveOutOfWay1` residual (object id we're yielding for).
    #[serde(default)]
    pub move_away_from: Option<ObjectId>,
    /// C++ `m_moveOutOfWay2` residual (previous yield id).
    #[serde(default)]
    pub move_away_from_2: Option<ObjectId>,
    /// C++ `AI_MOVE_OUT_OF_THE_WAY` temporary state frames remaining.
    #[serde(default)]
    pub move_away_frames: u32,
    /// Desired yield position residual from `aiMoveAwayFromUnit`.
    #[serde(default)]
    pub move_away_destination: Option<Vec3>,
    /// Set by processCollision: GameLogic should call ai_move_away on this id.
    #[serde(default)]
    pub request_other_move_away: Option<ObjectId>,
    /// Deadlock yield: this unit leaves using the named unit's path.
    #[serde(default)]
    pub request_self_yield_from: Option<ObjectId>,
    /// Stopped overlap: physics tick separates this unit from the partner.
    #[serde(default)]
    pub unstack_partner: Option<ObjectId>,
}

impl MovementYieldState {
    /// C++ aiMoveAwayFromUnit-style arm: shift the current yield id into the
    /// previous-yield slot and record the new yield target.
    pub fn arm_move_away(&mut self, from: ObjectId, destination: Option<Vec3>, frames: u32) {
        self.move_away_from_2 = self.move_away_from;
        self.move_away_from = Some(from);
        self.move_away_destination = destination;
        self.move_away_frames = frames;
    }

    /// End this detour without consuming pending requests from other contacts.
    pub fn finish_move_away(&mut self) {
        self.move_away_from = None;
        self.move_away_from_2 = None;
        self.move_away_frames = 0;
        self.move_away_destination = None;
    }

    /// True while the temporary move-away state has frames remaining.
    pub fn is_moving_away(&self) -> bool {
        self.move_away_frames > 0
    }

    /// True when any handshake or yield residual is active (snapshot capture
    /// gate, mirroring the legacy any-field-set wire condition).
    pub fn is_active(&self) -> bool {
        self.move_away_from.is_some()
            || self.move_away_from_2.is_some()
            || self.move_away_frames > 0
            || self.move_away_destination.is_some()
            || self.request_other_move_away.is_some()
            || self.request_self_yield_from.is_some()
            || self.unstack_partner.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arm_move_away_shifts_current_id_into_previous_slot() {
        let mut state = MovementYieldState::default();
        state.arm_move_away(ObjectId(7), None, 30);
        state.arm_move_away(ObjectId(9), Some(Vec3::new(1.0, 2.0, 3.0)), 12);
        assert_eq!(state.move_away_from, Some(ObjectId(9)));
        assert_eq!(state.move_away_from_2, Some(ObjectId(7)));
        assert_eq!(state.move_away_destination, Some(Vec3::new(1.0, 2.0, 3.0)));
        assert_eq!(state.move_away_frames, 12);
    }

    #[test]
    fn first_arm_leaves_previous_slot_empty() {
        let mut state = MovementYieldState::default();
        state.arm_move_away(ObjectId(7), None, 30);
        assert_eq!(state.move_away_from_2, None);
    }

    #[test]
    fn activity_gate_follows_any_field_set() {
        let mut state = MovementYieldState::default();
        assert!(!state.is_active());
        state.unstack_partner = Some(ObjectId(3));
        assert!(state.is_active());
    }
}
