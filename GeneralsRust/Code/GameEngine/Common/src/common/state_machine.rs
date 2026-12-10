//! Finite state machine matching C++ `StateMachine.h` / `StateMachine.cpp`.
//!
//! Success / failure / condition / sleep transitions, lock, owner/goal, and
//! `updateStateMachine` recursion (max 20) are first-class. The older
//! `enter`/`exit`/`update(dt)` helpers remain as thin wrappers.

use crate::common::system::geometry::Coord3D;
use std::collections::HashMap;

/// State machine state ID (`StateID` in C++).
pub type StateId = u32;

pub const MACHINE_DONE_STATE_ID: StateId = 999_998;
pub const INVALID_STATE_ID: StateId = 999_999;
pub const EXIT_MACHINE_WITH_SUCCESS: StateId = 9_998;
pub const EXIT_MACHINE_WITH_FAILURE: StateId = 9_999;
pub const STATE_SLEEP_FOREVER_FRAMES: u32 = 0x3fff_ffff;
const MAX_STATE_TRANSITIONS: u32 = 20;

/// C++ `StateReturnType`. Positive values are sleep-frame counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateReturnType {
    Continue,
    Success,
    Failure,
    Sleep(u32),
}

impl StateReturnType {
    pub fn continue_state() -> Self {
        Self::Continue
    }

    pub fn sleep(frames: u32) -> Self {
        Self::Sleep(frames.max(1))
    }

    pub fn sleep_forever() -> Self {
        Self::Sleep(STATE_SLEEP_FOREVER_FRAMES)
    }

    pub fn is_sleep(self) -> bool {
        matches!(self, Self::Sleep(_))
    }

    pub fn sleep_frames(self) -> u32 {
        match self {
            Self::Sleep(n) => n,
            _ => 0,
        }
    }
}

/// C++ `StateExitType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateExitType {
    Normal,
    Reset,
}

/// Condition callback: C++ `StateTransFuncPtr`.
pub type StateTransFunc = fn(&dyn StateMachineState, *mut ()) -> bool;

#[derive(Clone)]
struct TransitionInfo {
    test: StateTransFunc,
    to_state_id: StateId,
    user_data: *mut (),
}

/// State machine events (legacy helper API).
pub trait StateMachineEvent {
    fn get_event_id(&self) -> u32;
}

/// C++ `State` abstraction.
pub trait StateMachineState {
    fn enter(&mut self);
    fn exit(&mut self);
    fn update(&mut self, dt: f32);
    fn handle_event(&mut self, event: &dyn StateMachineEvent) -> Option<StateId>;

    fn on_enter(&mut self) -> StateReturnType {
        self.enter();
        StateReturnType::Continue
    }

    fn on_exit(&mut self, _status: StateExitType) {
        self.exit();
    }

    fn update_state(&mut self) -> StateReturnType {
        self.update(1.0);
        StateReturnType::Continue
    }

    fn is_idle(&self) -> bool {
        false
    }
    fn is_attack(&self) -> bool {
        false
    }
    fn is_guard_idle(&self) -> bool {
        false
    }
    fn is_busy(&self) -> bool {
        false
    }
}

struct RegisteredState {
    state: Box<dyn StateMachineState>,
    success_state_id: StateId,
    failure_state_id: StateId,
    conditions: Vec<TransitionInfo>,
}

/// C++ `StateMachine`.
pub struct StateMachine {
    sleep_till: u32,
    default_state_id: StateId,
    default_state_inited: bool,
    transition_depth: u32,
    current_state_id: StateId,
    current_state: Option<StateId>,
    states: HashMap<StateId, RegisteredState>,
    locked: bool,
    owner_id: u32,
    goal_object_id: u32,
    goal_position: Coord3D,
    current_frame: u32,
}

impl Default for StateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl StateMachine {
    pub fn new() -> Self {
        Self {
            sleep_till: 0,
            default_state_id: INVALID_STATE_ID,
            default_state_inited: false,
            transition_depth: 0,
            current_state_id: 0,
            current_state: None,
            states: HashMap::new(),
            locked: false,
            owner_id: 0,
            goal_object_id: 0,
            goal_position: Coord3D {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            current_frame: 0,
        }
    }

    pub fn add_state(&mut self, id: StateId, state: Box<dyn StateMachineState>) {
        // C++ StateMachine.cpp:482: first defined state becomes the default
        // unless set_default_state() was already called explicitly.
        if self.default_state_id == INVALID_STATE_ID {
            self.default_state_id = id;
        }
        self.states.insert(
            id,
            RegisteredState {
                state,
                success_state_id: INVALID_STATE_ID,
                failure_state_id: INVALID_STATE_ID,
                conditions: Vec::new(),
            },
        );
    }

    pub fn define_state(
        &mut self,
        id: StateId,
        state: Box<dyn StateMachineState>,
        success: StateId,
        failure: StateId,
    ) {
        self.add_state(id, state);
        self.friend_on_success(id, success);
        self.friend_on_failure(id, failure);
    }

    /// C++ `State::friend_onSuccess`.
    pub fn friend_on_success(&mut self, id: StateId, to_state_id: StateId) {
        if let Some(state) = self.states.get_mut(&id) {
            state.success_state_id = to_state_id;
        }
    }

    /// C++ `State::friend_onFailure`.
    pub fn friend_on_failure(&mut self, id: StateId, to_state_id: StateId) {
        if let Some(state) = self.states.get_mut(&id) {
            state.failure_state_id = to_state_id;
        }
    }

    /// C++ `State::friend_onCondition`.
    pub fn friend_on_condition(
        &mut self,
        id: StateId,
        test: StateTransFunc,
        to_state_id: StateId,
        user_data: *mut (),
    ) {
        if let Some(state) = self.states.get_mut(&id) {
            state.conditions.push(TransitionInfo {
                test,
                to_state_id,
                user_data,
            });
        }
    }

    pub fn set_default_state(&mut self, id: StateId) {
        self.default_state_id = id;
    }

    pub fn lock(&mut self) {
        self.locked = true;
    }

    pub fn unlock(&mut self) {
        self.locked = false;
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    pub fn set_owner_id(&mut self, owner_id: u32) {
        self.owner_id = owner_id;
    }

    pub fn get_owner_id(&self) -> u32 {
        self.owner_id
    }

    pub fn set_goal_object_id(&mut self, id: u32) {
        self.goal_object_id = id;
    }

    pub fn get_goal_object_id(&self) -> u32 {
        self.goal_object_id
    }

    pub fn set_goal_position(&mut self, pos: Coord3D) {
        self.goal_position = pos;
    }

    pub fn get_goal_position(&self) -> Coord3D {
        self.goal_position
    }

    pub fn set_current_frame(&mut self, frame: u32) {
        self.current_frame = frame;
    }

    pub fn set_state(&mut self, id: StateId) {
        if self.locked {
            return;
        }
        let _ = self.internal_set_state(id, StateExitType::Normal);
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        // C++ StateMachine.cpp:641-708: a second init returns Failure without re-entering.
        if self.default_state_inited {
            return StateReturnType::Failure;
        }
        self.default_state_inited = true;
        self.internal_set_state(self.default_state_id, StateExitType::Normal)
    }

    pub fn reset_to_default_state(&mut self) -> StateReturnType {
        // C++ StateMachine.cpp:352-389: reset fails before init or while locked,
        // then calls internalClear() (zeroing goal_object_id and goal_position)
        // before re-entering the default state.
        if !self.default_state_inited || self.locked {
            return StateReturnType::Failure;
        }
        if let Some(current_id) = self.current_state {
            if let Some(current) = self.states.get_mut(&current_id) {
                current.state.on_exit(StateExitType::Reset);
            }
        }
        self.current_state = None;
        self.current_state_id = 0;
        self.sleep_till = 0;
        self.goal_object_id = 0;
        self.goal_position = Coord3D::default();
        self.internal_set_state(self.default_state_id, StateExitType::Reset)
    }

    fn internal_set_state(&mut self, mut id: StateId, exit: StateExitType) -> StateReturnType {
        // C++ StateMachine.cpp:543: anytime the state changes, stop sleeping.
        self.sleep_till = 0;

        let done = id == MACHINE_DONE_STATE_ID;
        if !done {
            // C++ StateMachine.cpp:551-559: INVALID falls back to the machine
            // default state; if that is also invalid, fail BEFORE exiting the
            // current state.
            if id == INVALID_STATE_ID {
                id = self.default_state_id;
                if id == INVALID_STATE_ID {
                    return StateReturnType::Failure;
                }
            }
            // C++ internalGetState: an unknown id recovers to the default state.
            if !self.states.contains_key(&id) {
                if self.states.contains_key(&self.default_state_id) {
                    id = self.default_state_id;
                } else {
                    return StateReturnType::Failure;
                }
            }
        }

        if let Some(current_id) = self.current_state {
            if let Some(current) = self.states.get_mut(&current_id) {
                current.state.on_exit(exit);
            }
        }

        if done {
            self.current_state = None;
            self.current_state_id = MACHINE_DONE_STATE_ID;
            return StateReturnType::Continue;
        }

        self.current_state = Some(id);
        self.current_state_id = id;

        let enter_status = if let Some(new_state) = self.states.get_mut(&id) {
            new_state.state.on_enter()
        } else {
            StateReturnType::Failure
        };
        if let StateReturnType::Sleep(frames) = enter_status {
            self.sleep_till = self.current_frame.saturating_add(frames);
            let remaining = self.sleep_till.saturating_sub(self.current_frame);
            self.friend_check_for_sleep_transitions(StateReturnType::Sleep(remaining))
        } else {
            self.friend_check_for_transitions(enter_status)
        }
    }

    /// C++ `StateMachine::updateStateMachine` driven with an explicit live logic frame.
    pub fn update_state_machine_at(&mut self, current_frame: u32) -> StateReturnType {
        self.current_frame = current_frame;
        self.update_state_machine()
    }

    /// C++ `StateMachine::updateStateMachine`.
    pub fn update_state_machine(&mut self) -> StateReturnType {
        if self.sleep_till > self.current_frame {
            return self.friend_check_for_sleep_transitions(StateReturnType::Sleep(
                self.sleep_till - self.current_frame,
            ));
        }
        // C++ StateMachine.cpp:404-408: clear m_sleepTill once sleep expires so
        // frame rewinds / resets cannot resume sleeping against a stale deadline.
        self.sleep_till = 0;

        let status = if let Some(current_id) = self.current_state {
            if let Some(current) = self.states.get_mut(&current_id) {
                current.state.update_state()
            } else {
                StateReturnType::Failure
            }
        } else {
            StateReturnType::Failure
        };

        if let StateReturnType::Sleep(frames) = status {
            self.sleep_till = self.current_frame.saturating_add(frames);
            let remaining = self.sleep_till.saturating_sub(self.current_frame);
            return self.friend_check_for_sleep_transitions(StateReturnType::Sleep(remaining));
        }

        self.friend_check_for_transitions(status)
    }

    fn friend_check_for_transitions(&mut self, status: StateReturnType) -> StateReturnType {
        // C++ StateMachine.cpp:92-101 & :185-194: accumulate depth across nested
        // internal_set_state -> friend_check_for_transitions calls, aborting at 20.
        if self.transition_depth >= MAX_STATE_TRANSITIONS {
            return StateReturnType::Failure;
        }
        self.transition_depth += 1;
        let result = self.friend_check_for_transitions_inner(status);
        self.transition_depth -= 1;
        result
    }

    fn friend_check_for_transitions_inner(&mut self, status: StateReturnType) -> StateReturnType {
        if status.is_sleep() {
            return self.friend_check_for_sleep_transitions(status);
        }

        let Some(current_id) = self.current_state else {
            return status;
        };
        let Some(registered) = self.states.get(&current_id) else {
            return status;
        };

        match status {
            StateReturnType::Success => {
                let next = registered.success_state_id;
                // C++ StateMachine.cpp:108-122: machine-exit ids transition to
                // MACHINE_DONE_STATE_ID; every other id — including INVALID —
                // goes through internalSetState unconditionally, which maps
                // INVALID to the machine default state.
                if next == EXIT_MACHINE_WITH_SUCCESS {
                    let _ = self.internal_set_state(MACHINE_DONE_STATE_ID, StateExitType::Normal);
                    return StateReturnType::Success;
                }
                if next == EXIT_MACHINE_WITH_FAILURE {
                    let _ = self.internal_set_state(MACHINE_DONE_STATE_ID, StateExitType::Normal);
                    return StateReturnType::Failure;
                }
                self.internal_set_state(next, StateExitType::Normal)
            }
            StateReturnType::Failure => {
                let next = registered.failure_state_id;
                if next == EXIT_MACHINE_WITH_SUCCESS {
                    let _ = self.internal_set_state(MACHINE_DONE_STATE_ID, StateExitType::Normal);
                    return StateReturnType::Success;
                }
                if next == EXIT_MACHINE_WITH_FAILURE {
                    let _ = self.internal_set_state(MACHINE_DONE_STATE_ID, StateExitType::Normal);
                    return StateReturnType::Failure;
                }
                self.internal_set_state(next, StateExitType::Normal)
            }
            StateReturnType::Continue => {
                let conditions = registered.conditions.clone();
                for cond in conditions {
                    let fired = {
                        let Some(cur) = self.states.get(&current_id) else {
                            return status;
                        };
                        (cond.test)(cur.state.as_ref(), cond.user_data)
                    };
                    if fired {
                        if cond.to_state_id == EXIT_MACHINE_WITH_SUCCESS {
                            return StateReturnType::Success;
                        }
                        if cond.to_state_id == EXIT_MACHINE_WITH_FAILURE {
                            return StateReturnType::Failure;
                        }
                        return self.internal_set_state(cond.to_state_id, StateExitType::Normal);
                    }
                }
                StateReturnType::Continue
            }
            StateReturnType::Sleep(_) => status,
        }
    }

    fn friend_check_for_sleep_transitions(&mut self, status: StateReturnType) -> StateReturnType {
        // C++ StateMachine.cpp:185-194: guard sleep-transition recursion with
        // the shared transition depth counter so sleep-transition cycles return
        // Failure at MAX_STATE_TRANSITIONS instead of recursing forever.
        if self.transition_depth >= MAX_STATE_TRANSITIONS {
            return StateReturnType::Failure;
        }
        self.transition_depth += 1;
        let result = self.friend_check_for_sleep_transitions_inner(status);
        self.transition_depth -= 1;
        result
    }

    fn friend_check_for_sleep_transitions_inner(
        &mut self,
        status: StateReturnType,
    ) -> StateReturnType {
        let Some(current_id) = self.current_state else {
            return status;
        };
        let Some(registered) = self.states.get(&current_id) else {
            return status;
        };
        let conditions = registered.conditions.clone();
        for cond in conditions {
            let fired = {
                let Some(cur) = self.states.get(&current_id) else {
                    return status;
                };
                (cond.test)(cur.state.as_ref(), cond.user_data)
            };
            if fired {
                if cond.to_state_id == EXIT_MACHINE_WITH_SUCCESS {
                    return StateReturnType::Success;
                }
                if cond.to_state_id == EXIT_MACHINE_WITH_FAILURE {
                    return StateReturnType::Failure;
                }
                return self.internal_set_state(cond.to_state_id, StateExitType::Normal);
            }
        }
        status
    }

    /// Legacy dt-based update used by older callers.
    pub fn update(&mut self, dt: f32) {
        if self.is_sleeping(self.current_frame) {
            return;
        }
        if let Some(current_id) = self.current_state {
            if let Some(current) = self.states.get_mut(&current_id) {
                current.state.update(dt);
            }
        }
    }

    pub fn handle_event(&mut self, event: &dyn StateMachineEvent) {
        if let Some(current_id) = self.current_state {
            let next = self
                .states
                .get_mut(&current_id)
                .and_then(|current| current.state.handle_event(event));
            if let Some(new_state_id) = next {
                self.set_state(new_state_id);
            }
        }
    }

    pub fn get_current_state(&self) -> Option<StateId> {
        self.current_state
    }

    pub fn get_current_state_id(&self) -> StateId {
        self.current_state_id
    }

    pub fn internal_get_state(&mut self, id: StateId) -> Option<StateId> {
        if self.states.contains_key(&id) {
            Some(id)
        } else {
            None
        }
    }

    pub fn set_sleep_till(&mut self, frame: u32) {
        self.sleep_till = frame;
    }

    pub fn get_sleep_till(&self) -> u32 {
        self.sleep_till
    }

    pub fn is_sleeping(&self, current_frame: u32) -> bool {
        self.sleep_till > current_frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SleepOnEnterState;
    impl StateMachineState for SleepOnEnterState {
        fn enter(&mut self) {}
        fn exit(&mut self) {}
        fn update(&mut self, _dt: f32) {}
        fn handle_event(&mut self, _event: &dyn StateMachineEvent) -> Option<StateId> {
            None
        }
        fn on_enter(&mut self) -> StateReturnType {
            StateReturnType::Sleep(5)
        }
        fn update_state(&mut self) -> StateReturnType {
            StateReturnType::Sleep(5)
        }
    }

    struct ContinueState;
    impl StateMachineState for ContinueState {
        fn enter(&mut self) {}
        fn exit(&mut self) {}
        fn update(&mut self, _dt: f32) {}
        fn handle_event(&mut self, _event: &dyn StateMachineEvent) -> Option<StateId> {
            None
        }
        fn on_enter(&mut self) -> StateReturnType {
            StateReturnType::Continue
        }
        fn update_state(&mut self) -> StateReturnType {
            StateReturnType::Continue
        }
    }

    fn always_true(_state: &dyn StateMachineState, _user_data: *mut ()) -> bool {
        true
    }

    #[test]
    fn reset_to_default_state_clears_goal_object_and_position() {
        let mut sm = StateMachine::new();
        sm.define_state(
            1,
            Box::new(ContinueState),
            EXIT_MACHINE_WITH_SUCCESS,
            EXIT_MACHINE_WITH_FAILURE,
        );
        sm.set_default_state(1);
        assert_eq!(sm.reset_to_default_state(), StateReturnType::Failure);
        assert_eq!(sm.init_default_state(), StateReturnType::Continue);
        assert_eq!(sm.init_default_state(), StateReturnType::Failure);

        sm.set_goal_object_id(42);
        sm.set_goal_position(Coord3D::new(10.0, 20.0, 30.0));
        assert_eq!(sm.reset_to_default_state(), StateReturnType::Continue);
        assert_eq!(sm.get_goal_object_id(), 0);
        assert_eq!(sm.get_goal_position(), Coord3D::default());
    }

    #[test]
    fn sleep_transition_cycle_aborts_at_max_depth() {
        let mut sm = StateMachine::new();
        sm.define_state(
            1,
            Box::new(SleepOnEnterState),
            EXIT_MACHINE_WITH_SUCCESS,
            EXIT_MACHINE_WITH_FAILURE,
        );
        sm.define_state(
            2,
            Box::new(SleepOnEnterState),
            EXIT_MACHINE_WITH_SUCCESS,
            EXIT_MACHINE_WITH_FAILURE,
        );
        sm.friend_on_condition(1, always_true, 2, std::ptr::null_mut());
        sm.friend_on_condition(2, always_true, 1, std::ptr::null_mut());
        sm.set_default_state(1);

        assert_eq!(sm.init_default_state(), StateReturnType::Failure);
        assert_eq!(sm.transition_depth, 0);
    }
}

