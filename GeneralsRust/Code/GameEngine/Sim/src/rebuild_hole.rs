//! C++ `RebuildHoleBehavior` per-object runtime state.
//!
//! A GLA structure with an authored `RebuildHoleExposeDie` leaves a crater
//! ("hole") when destroyed. The hole's behavior instance carries the
//! reconstruction continuation: which template to rebuild, which object
//! spawned the hole, the generated unselectable worker, the scaffold under
//! reconstruction, and the worker respawn clock.
//!
//! C++ stores the worker clock as the countdown `m_workerWaitCounter`; the
//! host representation stores an absolute deadline frame instead, where `0`
//! is the unscheduled sentinel that never elapses. The observable delay is
//! unchanged.
//!
//! Field order inside [`RebuildHoleState`] deliberately matches the original
//! flat `Object` declaration order so a nested bincode encoding is
//! byte-identical to the flat one.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};

/// Rebuild-hole continuation state owned by one object.
///
/// `present` is the Rust residual of C++ RebuildHoleBehavior module presence:
/// the behavior only exists on the crater object, so a live object either
/// carries this state meaningfully (`present == true`) or holds inert
/// constructor defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebuildHoleState {
    /// C++ RebuildHoleBehavior module presence residual: this object is a
    /// rebuild hole. Set once when the crater spawns; never cleared while the
    /// object lives (the completed hole is destroyed, not converted back).
    #[serde(default)]
    pub present: bool,
    /// C++ `RebuildHoleBehavior::m_rebuildTemplate` as the template name the
    /// behavior's xfer persists (`xferAsciiString` of the template name).
    #[serde(default)]
    pub template_name: Option<String>,
    /// Absolute frame when the hole may spawn its reconstruction worker.
    /// C++ `m_workerWaitCounter` residual as an absolute deadline; `0` is the
    /// unscheduled sentinel and never elapses.
    #[serde(default)]
    pub ready_frame: u32,
    /// C++ `RebuildHoleBehavior::m_spawnerObjectID` (`INVALID_ID` as `None`):
    /// the original structure whose death exposed this hole.
    #[serde(default)]
    pub spawner_id: Option<ObjectId>,
    /// C++ `RebuildHoleBehavior::m_workerID` (`INVALID_ID` as `None`): the
    /// generated unselectable worker performing the reconstruction.
    #[serde(default)]
    pub worker_id: Option<ObjectId>,
    /// C++ `RebuildHoleBehavior::m_reconstructingID` (`INVALID_ID` as `None`):
    /// the scaffold this hole is currently reconstructing.
    #[serde(default)]
    pub reconstructing_id: Option<ObjectId>,
}

impl RebuildHoleState {
    /// Absolute worker deadline from a base frame and the authored respawn
    /// delay. The base clamps to at least frame 1 so a scheduled hole never
    /// collides with the `0 == unscheduled` sentinel, and the addition
    /// saturates instead of wrapping back into the past.
    pub fn worker_due_frame(base_frame: u32, respawn_delay: u32) -> u32 {
        base_frame.max(1).saturating_add(respawn_delay)
    }

    /// C++ `RebuildHoleBehavior::startRebuildProcess` state portion.
    ///
    /// The original stores the rebuild template and spawner id, then runs
    /// `newWorkerRespawnProcess`, which returns the worker identity to
    /// `INVALID_ID` and restarts the respawn clock; killing the previous
    /// worker object and unmasking the hole are host effects, not state.
    ///
    /// C++ does not clear `m_reconstructingID` here — it is invalidated one
    /// behavior update later when the dead scaffold fails lookup. The host
    /// restart clears it eagerly in the same frame; no reader observes the
    /// stale identity in between because the dying scaffold was already
    /// removed from the object store before this restart runs.
    pub fn begin_rebuild(
        &mut self,
        template_name: String,
        spawner_id: ObjectId,
        worker_due_frame: u32,
    ) {
        self.present = true;
        self.template_name = Some(template_name);
        self.spawner_id = Some(spawner_id);
        self.worker_id = None;
        self.reconstructing_id = None;
        self.ready_frame = worker_due_frame;
    }

    /// C++ `RebuildHoleBehavior::newWorkerRespawnProcess` state portion for
    /// the update-loop respawn restart: the generated worker identity returns
    /// to `INVALID_ID` and the respawn clock re-arms from `base_frame`.
    /// `maskObject(FALSE)` is host object status and intentionally not part
    /// of this state. The reconstructing identity is deliberately preserved:
    /// C++ keeps it so a later spawn can `aiResumeConstruction` on the still
    /// standing scaffold instead of starting a second one.
    pub fn restart_worker_respawn(&mut self, base_frame: u32, respawn_delay: u32) {
        self.worker_id = None;
        self.ready_frame = Self::worker_due_frame(base_frame, respawn_delay);
    }

    /// Host update-loop gate for the worker spawn: an unscheduled hole
    /// (`ready_frame == 0`) never becomes due, and the exact deadline frame
    /// is already due (C++ decrements the counter and spawns the frame it
    /// reaches zero).
    pub fn worker_due(&self, now: u32) -> bool {
        self.ready_frame != 0 && now >= self.ready_frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_cpp_constructor_state() {
        // C++ RebuildHoleBehavior::RebuildHoleBehavior: m_workerID,
        // m_reconstructingID and m_spawnerObjectID are INVALID_ID,
        // m_workerWaitCounter is 0, m_rebuildTemplate is NULL.
        let state = RebuildHoleState::default();
        assert!(!state.present);
        assert_eq!(state.template_name, None);
        assert_eq!(state.ready_frame, 0);
        assert_eq!(state.spawner_id, None);
        assert_eq!(state.worker_id, None);
        assert_eq!(state.reconstructing_id, None);
    }

    #[test]
    fn worker_due_frame_never_schedules_onto_zero_sentinel() {
        // Frame 0 must clamp to 1 before the delay is added: an absolute
        // deadline of 0 would read as unscheduled and never elapse.
        assert_eq!(RebuildHoleState::worker_due_frame(0, 600), 601);
        assert_eq!(RebuildHoleState::worker_due_frame(12, 600), 612);
    }

    #[test]
    fn worker_due_frame_saturates_instead_of_wrapping() {
        assert_eq!(
            RebuildHoleState::worker_due_frame(u32::MAX - 3, 600),
            u32::MAX
        );
    }

    #[test]
    fn zero_ready_frame_is_never_due() {
        let state = RebuildHoleState::default();
        assert!(!state.worker_due(0));
        assert!(!state.worker_due(u32::MAX));
    }

    #[test]
    fn deadline_frame_is_due_exactly_and_after() {
        let mut state = RebuildHoleState::default();
        state.ready_frame = 600;
        assert!(!state.worker_due(599));
        assert!(state.worker_due(600));
        assert!(state.worker_due(601));
    }

    #[test]
    fn begin_rebuild_installs_template_spawner_and_clock() {
        let mut state = RebuildHoleState::default();
        state.worker_id = Some(ObjectId(22));
        state.reconstructing_id = Some(ObjectId(33));
        state.begin_rebuild("GLABarracks".to_string(), ObjectId(11), 780);
        assert!(state.present);
        assert_eq!(state.template_name.as_deref(), Some("GLABarracks"));
        assert_eq!(state.spawner_id, Some(ObjectId(11)));
        assert_eq!(state.ready_frame, 780);
        // newWorkerRespawnProcess returns the generated worker to INVALID_ID.
        assert_eq!(state.worker_id, None);
    }

    #[test]
    fn begin_rebuild_clears_reconstructing_eagerly() {
        // C++ invalidates m_reconstructingID one update after the dead
        // scaffold fails lookup; the host restart clears it in the same frame
        // because the scaffold is already gone from the object store.
        let mut state = RebuildHoleState::default();
        state.reconstructing_id = Some(ObjectId(33));
        state.begin_rebuild("GLABarracks".to_string(), ObjectId(11), 780);
        assert_eq!(state.reconstructing_id, None);
    }

    #[test]
    fn restart_worker_respawn_clears_worker_and_rearms_clock() {
        let mut state = RebuildHoleState::default();
        state.worker_id = Some(ObjectId(22));
        state.ready_frame = 100;
        state.restart_worker_respawn(200, 600);
        assert_eq!(state.worker_id, None);
        assert_eq!(state.ready_frame, 800);
    }

    #[test]
    fn restart_worker_respawn_preserves_reconstruction_continuation() {
        // C++ newWorkerRespawnProcess does not touch m_reconstructingID: the
        // surviving scaffold must remain resumable, and the template/spawner
        // identities are reconstruction-long.
        let mut state = RebuildHoleState::default();
        state.template_name = Some("GLABarracks".to_string());
        state.spawner_id = Some(ObjectId(11));
        state.reconstructing_id = Some(ObjectId(33));
        state.worker_id = Some(ObjectId(22));
        state.restart_worker_respawn(200, 600);
        assert_eq!(state.reconstructing_id, Some(ObjectId(33)));
        assert_eq!(state.template_name.as_deref(), Some("GLABarracks"));
        assert_eq!(state.spawner_id, Some(ObjectId(11)));
    }

    #[test]
    fn serde_round_trip_preserves_full_continuation() {
        // C++ RebuildHoleBehavior::xfer persists worker id, reconstructing id,
        // spawner id, worker-wait clock, and the rebuild template name; the
        // typed state must survive a serde round trip exactly.
        let state = RebuildHoleState {
            present: true,
            template_name: Some("GLABarracks".to_string()),
            ready_frame: 780,
            spawner_id: Some(ObjectId(11)),
            worker_id: Some(ObjectId(22)),
            reconstructing_id: Some(ObjectId(33)),
        };
        let encoded = serde_json::to_string(&state).unwrap();
        let restored: RebuildHoleState = serde_json::from_str(&encoded).unwrap();
        assert_eq!(restored, state);
    }
}
