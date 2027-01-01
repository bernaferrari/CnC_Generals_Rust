//! Base AI continuation and state transitions owned by each simulation actor.
//!
//! State lives as long as the owning Object. The existing OXOB adapter retains
//! its three optional deadline fields; AIGuardState saves the active phase and anchor.

use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use generals_game_domain::ObjectId;
use glam::Vec3;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct UnitAiState {
    machine: machine::Machine,
    #[serde(default)]
    panic: Option<Box<PanicRuntime>>,
    #[serde(default)]
    transport_movement: Option<Box<TransportMovement>>,
    // The index is saved with its explicit FollowPath module. C++ does not
    // transfer the state's constructor-owned retry count (AIStates.cpp:3215).
    #[serde(skip)]
    follow_path_index: Option<u32>,
    // The map owns the links. The typed world order record saves the active node.
    #[serde(skip)]
    linked_waypoint: Option<u32>,
    #[serde(skip, default = "initial_follow_path_retries")]
    follow_path_retries: u8,
}

/// Panic and transport orders are independent of the base machine. Both
/// are written back every update while active, so reuse the same allocation.
fn set_continuation<T>(slot: &mut Option<Box<T>>, next: Option<T>) {
    match (slot.as_deref_mut(), next) {
        (Some(active), Some(value)) => *active = value,
        (_, value) => *slot = value.map(Box::new),
    }
}

const fn initial_follow_path_retries() -> u8 {
    10
}

impl Default for UnitAiState {
    fn default() -> Self {
        Self {
            machine: machine::Machine::Dormant { auto_acquire: true },
            panic: None,
            transport_movement: None,
            follow_path_index: None,
            linked_waypoint: None,
            follow_path_retries: initial_follow_path_retries(),
        }
    }
}

/// The guard machine owns its continuation as one value. Hunt, wander and
/// temporary quick exit have independent lifetimes and are kept separate.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct GuardRuntime {
    scan: Option<u32>,
    phase: Option<GuardPhase>,
    updated_frame: Option<u32>,
    anchor: Option<Vec3>,
    #[serde(default)]
    chase_phase: GuardChasePhase,
    #[serde(default)]
    chase_give_up_frame: Option<u32>,
}

/// Saved data of the actor's distinct C++ AIGuardRetaliateMachine.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GuardRetaliateRuntime {
    /// C++ AIGuardRetaliateMachine::m_nemesisToAttack.
    victim: Option<ObjectId>,
    /// C++ AIGuardRetaliateMachine::m_positionToGuard.
    anchor: Option<Vec3>,
}

/// Active non-combat states of the object's C++ AIGuardMachine.
/// Return captures its movement goal at entry; Idle observes the guardee only
/// at its scan deadline. Distance from the post does not select either state.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum GuardPhase {
    Return { goal: Vec3 },
    Idle,
}

/// C++ AIWander state data belongs to the admitted object's machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WanderInPlace {
    pub origin: Vec3,
    pub hop: Vec3,
    pub timer: i32,
    pub wait_frames: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WanderPath {
    pub timer: i32,
    pub wait_frames: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum WanderState {
    InPlace(WanderInPlace),
    Path(WanderPath),
}

impl UnitAiState {
    pub fn guard_retaliate_victim(&self) -> Option<ObjectId> {
        self.machine.retaliate.victim
    }
    pub fn guard_retaliate_anchor(&self) -> Option<Vec3> {
        self.machine.retaliate.anchor
    }
    pub fn set_guard_retaliate_victim(&mut self, victim: Option<ObjectId>) {
        self.machine
            .set_optional(victim, |machine| &mut machine.retaliate.victim);
    }
    pub fn set_guard_retaliate_anchor(&mut self, anchor: Option<Vec3>) {
        self.machine
            .set_optional(anchor, |machine| &mut machine.retaliate.anchor);
    }

    pub fn guard_chase_phase(&self) -> GuardChasePhase {
        self.machine.guard.chase_phase
    }

    pub fn guard_chase_give_up_frame(&self) -> Option<u32> {
        self.machine.guard.chase_give_up_frame
    }

    pub fn set_guard_chase_phase(&mut self, phase: GuardChasePhase) {
        if phase == GuardChasePhase::None {
            self.clear_guard_chase();
        } else {
            self.machine.edit().guard.chase_phase = phase;
        }
    }

    pub fn set_guard_chase_give_up_frame(&mut self, frame: Option<u32>) {
        self.machine
            .set_optional(frame, |machine| &mut machine.guard.chase_give_up_frame);
    }

    pub fn clear_guard_chase(&mut self) {
        if let Some(machine) = self.machine.started_mut() {
            machine.guard.chase_phase = GuardChasePhase::None;
            machine.guard.chase_give_up_frame = None;
        }
    }

    pub fn guard_phase(&self) -> Option<GuardPhase> {
        self.machine.guard.phase
    }

    pub fn set_guard_phase(&mut self, phase: Option<GuardPhase>) {
        self.machine
            .set_optional(phase, |machine| &mut machine.guard.phase);
    }

    /// Entry replaces the Return phase and its own scan deadline, while
    /// retaining the observed Idle anchor and this frame's update stamp.
    pub fn enter_guard_return(&mut self, goal: Vec3, deadline: u32) {
        let guard = &mut self.machine.edit().guard;
        guard.phase = Some(GuardPhase::Return { goal });
        guard.scan = Some(deadline);
    }

    /// Enter C++ AIGuardIdleState after movement exit. The caller performs the
    /// entry RNG draw before borrowing the object; this operation installs the
    /// resulting continuation together without resetting this frame's visit.
    pub fn enter_guard_idle(&mut self, deadline: u32, anchor: Option<Vec3>) {
        let guard = &mut self.machine.edit().guard;
        guard.phase = Some(GuardPhase::Idle);
        guard.scan = Some(deadline);
        guard.anchor = anchor;
    }

    pub fn guard_updated_frame(&self) -> Option<u32> {
        self.machine.guard.updated_frame
    }

    pub fn set_guard_updated_frame(&mut self, frame: Option<u32>) {
        self.machine
            .set_optional(frame, |machine| &mut machine.guard.updated_frame);
    }

    pub fn begin_guard_update(&mut self, frame: u32) -> bool {
        if self.machine.guard.updated_frame == Some(frame) {
            return false;
        }
        self.machine.edit().guard.updated_frame = Some(frame);
        true
    }

    pub fn set_guard_anchor(&mut self, anchor: Option<Vec3>) {
        self.machine
            .set_optional(anchor, |machine| &mut machine.guard.anchor);
    }

    pub fn wander(&self) -> Option<WanderState> {
        self.machine.wander
    }

    pub fn wander_in_place(&self) -> Option<WanderInPlace> {
        match self.machine.wander {
            Some(WanderState::InPlace(state)) => Some(state),
            _ => None,
        }
    }

    pub fn wander_path(&self) -> Option<WanderPath> {
        match self.machine.wander {
            Some(WanderState::Path(state)) => Some(state),
            _ => None,
        }
    }

    pub fn set_wander(&mut self, state: Option<WanderState>) {
        self.machine
            .set_optional(state, |machine| &mut machine.wander);
    }

    pub fn set_wander_timer(&mut self, timer: i32) {
        match self
            .machine
            .started_mut()
            .and_then(|state| state.wander.as_mut())
        {
            Some(WanderState::InPlace(state)) => state.timer = timer,
            Some(WanderState::Path(state)) => state.timer = timer,
            None => {}
        }
    }

    pub fn guard_scan_deadline(&self) -> Option<u32> {
        self.machine.guard.scan
    }

    pub fn hunt_scan_deadline(&self) -> Option<u32> {
        self.machine.hunt_scan
    }

    pub fn quick_exit_deadline(&self) -> Option<u32> {
        self.machine.quick_exit
    }

    pub fn guard_anchor(&self) -> Option<Vec3> {
        self.machine.guard.anchor
    }

    pub fn set_guard_scan_deadline(&mut self, deadline: Option<u32>) {
        self.machine
            .set_optional(deadline, |machine| &mut machine.guard.scan);
    }

    pub fn set_hunt_scan_deadline(&mut self, deadline: Option<u32>) {
        self.machine
            .set_optional(deadline, |machine| &mut machine.hunt_scan);
    }

    pub fn set_quick_exit_deadline(&mut self, deadline: Option<u32>) {
        self.machine
            .set_optional(deadline, |machine| &mut machine.quick_exit);
    }

    pub fn clear_guard(&mut self) {
        if let Some(machine) = self.machine.started_mut() {
            machine.guard = GuardRuntime::default();
        }
    }

    pub fn clear_hunt(&mut self) {
        self.set_hunt_scan_deadline(None);
    }

    pub fn guard_scan_due(
        &mut self,
        now: u32,
        rate: u32,
        first_jitter: impl FnOnce(u32) -> u32,
    ) -> bool {
        match self.machine.guard.scan {
            Some(next) if now < next => return false,
            None => {
                let next = now.wrapping_add(first_jitter(rate));
                if now < next {
                    self.machine.edit().guard.scan = Some(next);
                    return false;
                }
            }
            Some(_) => {}
        }
        self.machine.edit().guard.scan = Some(now.wrapping_add(rate));
        true
    }

    pub fn hunt_scan_due(&mut self, now: u32, first_jitter: impl FnOnce(u32) -> u32) -> bool {
        scan_due(&mut self.machine.edit().hunt_scan, now, 30, first_jitter)
    }

    /// C++ AIGuardIdleState::update tracks each ground axis independently.
    pub fn observe_guard_anchor(&mut self, anchor: Vec3) -> bool {
        let Some(previous) = self.machine.guard.anchor else {
            self.machine.edit().guard.anchor = Some(anchor);
            return false;
        };
        if guard_anchor_moved(previous, anchor) {
            self.machine.edit().guard.anchor = Some(anchor);
            return true;
        }
        false
    }

    /// True when the unit's retained AI state or continuation prevents settling
    /// into the resting ground-unit set.
    pub fn prevents_sleep(&self) -> bool {
        let machine = self.machine();
        machine.projected_state() != AIState::Idle
            || machine.root_state() == AIState::Hunting
            || self.transport_movement().pending_evacuate
            || self.temporary_move().is_some()
            || machine.face_active
            || machine.idle_initialized
            || self.panic().is_some()
            || self.wander().is_some()
            || self.linked_waypoint().is_some()
            || self.is_ai_dead()
    }
}

fn scan_due(
    deadline: &mut Option<u32>,
    now: u32,
    rate: u32,
    first_jitter: impl FnOnce(u32) -> u32,
) -> bool {
    match *deadline {
        Some(next) if now < next => return false,
        None => {
            let next = now.saturating_add(first_jitter(rate));
            if now < next {
                *deadline = Some(next);
                return false;
            }
        }
        Some(_) => {}
    }
    *deadline = Some(now.saturating_add(rate));
    true
}

pub fn guard_anchor_moved(previous: Vec3, current: Vec3) -> bool {
    let cell = PATHFIND_CELL_SIZE_F;
    let limit_squared = 4.0 * cell * cell;
    let dx = previous.x - current.x;
    if dx * dx > limit_squared {
        return true;
    }
    let dz = previous.z - current.z;
    dz * dz > limit_squared
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn untouched_ai_retains_both_template_policies_without_allocating() {
        assert!(std::mem::size_of::<UnitAiState>() <= 56);
        for acquire in [true, false] {
            let mut unit = UnitAiState::with_auto_acquire(acquire);
            let initial = unit.capture_machine();
            assert_eq!(initial.auto_acquire_when_idle, acquire);
            assert_eq!(initial.ai_state, AIState::Idle);
            unit.set_auto_acquire(!acquire);
            assert_eq!(unit.machine().auto_acquire_when_idle, !acquire);
            unit.set_auto_acquire(acquire);
            assert!(!unit.consume_idle_initialization());
            assert!(unit.take_temporary_move().is_none());
            assert!(unit.take_tighten_repath().is_none());
            unit.enter_root(AIState::Idle);
            unit.cancel_tighten_path_check();
            unit.set_machine_goal_object(None);
            unit.set_machine_goal_position(Vec3::ZERO);
            unit.set_adjust_destinations(true);
            unit.clear_guard();
            unit.set_hunt_scan_deadline(None);
            unit.set_quick_exit_deadline(None);
            unit.set_guard_scan_deadline(None);
            assert_eq!(unit.machine(), &initial);
            let encoded = serde_json::to_value(&unit).unwrap();
            assert_eq!(encoded["machine"], serde_json::to_value(&initial).unwrap());
            let restored: UnitAiState = serde_json::from_value(encoded).unwrap();
            assert_eq!(restored.machine(), &initial);
            assert!(matches!(restored.machine, machine::Machine::Dormant { .. }));
            assert!(matches!(unit.machine, machine::Machine::Dormant { .. }));
        }
    }

    #[test]
    fn machine_restore_preserves_active_state_and_releases_pristine_state() {
        let mut unit = UnitAiState::with_auto_acquire(false);
        let pristine = unit.capture_machine();
        unit.enter_root(AIState::GuardingArea);
        unit.enter_guard_idle(17, Some(Vec3::X));
        assert!(unit.enter_child(AIState::Moving));
        unit.set_machine_goal_position(Vec3::Y);
        let mut copy = unit.clone();
        copy.set_machine_goal_position(Vec3::Z);
        assert_eq!(unit.machine().goals.position, Vec3::Y);
        let saved = unit.capture_machine();
        assert!(!saved.auto_acquire_when_idle);
        let restored: UnitAiState =
            serde_json::from_value(serde_json::to_value(&unit).unwrap()).unwrap();
        assert_eq!(restored.machine(), &saved);
        assert_eq!(restored.parent_state(), Some(AIState::GuardingArea));
        let mut invalid = saved.clone();
        invalid.goals.position = Vec3::NAN;
        assert!(unit.restore_machine(invalid).is_err());
        assert_eq!(unit.machine(), &saved);
        unit.restore_machine(pristine.clone()).unwrap();
        assert!(matches!(unit.machine, machine::Machine::Dormant { .. }));
        let mut signed_zero = pristine;
        signed_zero.goals.position.x = -0.0;
        unit.restore_machine(signed_zero).unwrap();
        assert_eq!(
            unit.machine().goals.position.x.to_bits(),
            (-0.0_f32).to_bits()
        );
    }

    #[test]
    fn guard_idle_entry_replaces_return_continuation_without_revisiting_frame() {
        let mut state = UnitAiState::default();
        state.enter_guard_return(Vec3::ONE, 7);
        state.set_guard_anchor(Some(Vec3::ZERO));
        state.set_hunt_scan_deadline(Some(99));
        state.set_quick_exit_deadline(Some(101));
        assert!(state.begin_guard_update(42));
        state.enter_guard_idle(60, Some(Vec3::splat(2.0)));
        assert_eq!(state.guard_phase(), Some(GuardPhase::Idle));
        assert_eq!(state.guard_scan_deadline(), Some(60));
        assert_eq!(state.guard_anchor(), Some(Vec3::splat(2.0)));
        assert!(!state.begin_guard_update(42));
        state.clear_guard();
        assert_eq!(state.guard_phase(), None);
        assert_eq!(state.guard_scan_deadline(), None);
        assert_eq!(state.guard_anchor(), None);
        assert!(state.begin_guard_update(42));
        assert_eq!(state.hunt_scan_deadline(), Some(99));
        assert_eq!(state.quick_exit_deadline(), Some(101));
    }

    #[test]
    fn scan_deadlines_keep_first_entry_rng_and_exact_frame_consumption() {
        let draws = Cell::new(0);
        let mut state = UnitAiState::default();
        let jitter = |rate| {
            assert_eq!(rate, 30);
            draws.set(draws.get() + 1);
            7
        };
        assert!(!state.hunt_scan_due(5, jitter));
        assert_eq!(state.hunt_scan_deadline(), Some(12));
        assert!(!state.hunt_scan_due(11, jitter));
        assert!(state.hunt_scan_due(12, jitter));
        assert_eq!(state.hunt_scan_deadline(), Some(42));
        assert_eq!(draws.get(), 1);
        state.clear_hunt();
        assert!(!state.hunt_scan_due(20, jitter));
        assert_eq!(state.hunt_scan_deadline(), Some(27));
        assert_eq!(draws.get(), 2);
        assert!(state.guard_scan_due(20, 15, |_| 0));
        assert_eq!(state.guard_scan_deadline(), Some(35));
        assert_eq!(state.hunt_scan_deadline(), Some(27));
    }

    #[test]
    fn prevents_sleep_tracks_every_active_ai_continuation() {
        let base = UnitAiState::default();
        assert!(!base.prevents_sleep());

        let mut s = UnitAiState::default();
        s.enter_root(AIState::Moving);
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.enter_hunt();
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.set_transport_movement(TransportMovement {
            pending_evacuate: true,
            ..Default::default()
        });
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.begin_temporary_move(TemporaryAiMove {
            deadline: 10,
            goal: Vec3::ZERO,
            saved_destination: None,
            saved_path_goal: None,
        });
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.set_face_active(true);
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.record_idle_entry_body(5, 2);
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.set_panic(Some(PanicRuntime::new(1, glam::Vec2::ZERO, 1)));
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.set_wander(Some(WanderState::InPlace(WanderInPlace::default())));
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.set_linked_waypoint(Some(3));
        assert!(s.prevents_sleep());

        let mut s = UnitAiState::default();
        s.mark_ai_dead();
        assert!(s.prevents_sleep());
    }
}

mod machine;
pub use machine::FollowPathLeg;
pub use machine::{BaseAiContinuation, GuardTargetType, TemporaryAiMove};

mod states;
pub use states::{AIState, AttackSubState, GUARD_CHASE_PHASE_RETALIATE, GuardChasePhase};

mod waypoint_motion;
pub use waypoint_motion::{
    PanicRuntime, repulsor_scan_interval, sample_wander_group_offset,
    sample_wander_in_place_offset, step_repulsor_timer, try_sample_wander_in_place_offset,
};

mod transport_movement;
pub use transport_movement::{TransportMovement, TransportReturnState};
