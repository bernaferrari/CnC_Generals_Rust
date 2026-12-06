//! C++ `PhysicsBehavior` collision-interaction residuals.
//!
//! These object identities coordinate overlap crushing, temporary collision
//! ignores, and slow-death contact reactions. The current-overlap slot is
//! consumed by the host's end-of-frame rotation into its previous-overlap
//! continuation; `last_collidee` deliberately has no such frame expiry.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// Collision/crushing interaction state owned by one object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollisionInteractionState {
    /// C++ `PhysicsBehavior::m_currentOverlap` (`INVALID_ID` as `None`).
    #[serde(default)]
    pub current_overlap: Option<ObjectId>,
    /// C++ `PhysicsBehavior::m_ignoreCollisionsWith` (`INVALID_ID` as `None`).
    #[serde(default)]
    pub ignore_collisions_with: Option<ObjectId>,
    /// C++ `PhysicsBehavior::m_lastCollidee`; may remain quite old.
    #[serde(default)]
    pub last_collidee: Option<ObjectId>,
}

impl CollisionInteractionState {
    /// C++ `PhysicsBehavior::setIgnoreCollisionsWith`: an object installs its
    /// id; a null object clears back to `INVALID_ID` (represented as `None`).
    pub fn set_ignore_collisions_with(&mut self, id: Option<ObjectId>) {
        self.ignore_collisions_with = id;
    }

    /// C++ `PhysicsBehavior::isIgnoringCollisionsWith`.
    /// The source explicitly rejects `INVALID_ID` before comparing.
    pub fn is_ignoring_collisions_with(&self, id: ObjectId) -> bool {
        id.0 != generals_game_domain::primitives::INVALID_ID
            && self.ignore_collisions_with == Some(id)
    }

    /// C++ `PhysicsBehavior::isCurrentlyOverlapped`.
    pub fn is_currently_overlapped(&self, id: ObjectId) -> bool {
        self.current_overlap == Some(id)
    }

    /// C++ `PhysicsBehavior::addOverlap`. The original only tests whether the
    /// incoming object is the current overlap; a different overlapping object
    /// replaces the existing id rather than being ignored.
    pub fn add_overlap(&mut self, id: ObjectId) {
        if !self.is_currently_overlapped(id) {
            self.current_overlap = Some(id);
        }
    }

    /// C++ physics-update frame transition for the current-overlap slot.
    ///
    /// Returns the id the caller must preserve as its previous-overlap value,
    /// then leaves current overlap cleared for the next collision pass.
    pub fn end_frame_overlap(&mut self) -> Option<ObjectId> {
        self.current_overlap.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_invalid_id_constructor_state() {
        let state = CollisionInteractionState::default();
        assert_eq!(state.current_overlap, None);
        assert_eq!(state.ignore_collisions_with, None);
        assert_eq!(state.last_collidee, None);
    }

    #[test]
    fn ignore_collision_id_installs_compares_and_clears() {
        let mut state = CollisionInteractionState::default();
        state.set_ignore_collisions_with(Some(ObjectId(7)));
        assert!(state.is_ignoring_collisions_with(ObjectId(7)));
        assert!(!state.is_ignoring_collisions_with(ObjectId(8)));
        state.set_ignore_collisions_with(None);
        assert!(!state.is_ignoring_collisions_with(ObjectId(7)));
    }

    #[test]
    fn invalid_id_never_counts_as_ignored() {
        let mut state = CollisionInteractionState::default();
        let invalid = ObjectId(generals_game_domain::primitives::INVALID_ID);
        state.ignore_collisions_with = Some(invalid);
        assert!(!state.is_ignoring_collisions_with(invalid));
    }

    #[test]
    fn distinct_overlap_replaces_current_slot() {
        let mut state = CollisionInteractionState::default();
        state.add_overlap(ObjectId(7));
        state.add_overlap(ObjectId(9));
        assert_eq!(state.current_overlap, Some(ObjectId(9)));
        assert!(!state.is_currently_overlapped(ObjectId(7)));
        assert!(state.is_currently_overlapped(ObjectId(9)));
    }

    #[test]
    fn end_frame_returns_current_and_clears_only_current_overlap() {
        let mut state = CollisionInteractionState::default();
        state.add_overlap(ObjectId(7));
        state.last_collidee = Some(ObjectId(11));
        assert_eq!(state.end_frame_overlap(), Some(ObjectId(7)));
        assert_eq!(state.current_overlap, None);
        assert_eq!(state.last_collidee, Some(ObjectId(11)));
        assert_eq!(state.end_frame_overlap(), None);
    }

    #[test]
    fn collidee_identity_has_no_frame_expiry() {
        let mut state = CollisionInteractionState::default();
        state.last_collidee = Some(ObjectId(7));
        assert_eq!(state.end_frame_overlap(), None);
        assert_eq!(state.last_collidee, Some(ObjectId(7)));
        state.last_collidee = Some(ObjectId(9));
        assert_eq!(state.last_collidee, Some(ObjectId(9)));
    }
}
