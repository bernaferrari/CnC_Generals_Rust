use super::aggressor_state::guard_attack_aggressor_condition;
use super::*;

/// Main guard state machine
///
/// C++ `AIGuardMachine` owns `StateMachine* m_stateMachine` and the guard
/// configuration (`m_targetToGuard`, `m_nemesisToAttack`, ...) as plain
/// members; the states reached it through the machine pointer
/// (`getMachine()`). Ownership is inverted here: the machine is a plain owned
/// field, states carry no handles, and the machine itself is loaned to each
/// state hook via `StateImplementation::update_with_owner` /
/// `on_enter_with_owner` — exactly the `this` context C++ passed through the
/// `StateMachine::update` flow. Nothing in this module is shared for the
/// machine: no Arc or Mutex. It retains the exact weak owner supplied by its
/// creator, matching C++ `StateMachine::getOwner()` identity.
#[derive(Debug)]
pub struct AIGuardMachine {
    /// The guard's own state machine (C++ `m_stateMachine`). Owned, not
    /// shared: it is an owned value taken out for each step so the states can
    /// be loaned this whole machine.
    pub(super) state_machine: StateMachine,
    /// Exact owner identity; expires with the Object rather than resolving an
    /// unrelated object that happens to reuse the same ID.
    owner: Weak<RwLock<Object>>,
    owner_id: ObjectID,
    /// Object to guard by ID
    pub(super) target_to_guard: ObjectID,
    /// Area to guard
    area_to_guard: Option<Arc<PolygonTrigger>>,
    /// Position to guard
    position_to_guard: Coord3D,
    /// Nemesis to attack
    nemesis_to_attack: ObjectID,
    /// Guard mode
    guard_mode: GuardMode,
    /// Transition a state requested while the machine was loaned out.
    /// Applied by [`AIGuardMachine::update`] after the step returns,
    /// preserving the legacy guard callback order.
    pub(super) pending_state: Option<u32>,
}

impl AIGuardMachine {
    /// C++ `AIGuardMachine::AIGuardMachine(Object* owner)` defines the state
    /// graph but does not initialize it. The owner state supplies target/mode
    /// before calling `initDefaultState()`.
    pub fn new(owner: Weak<RwLock<Object>>) -> Self {
        let mut machine = Self {
            state_machine: StateMachine::empty(),
            owner: owner.clone(),
            owner_id: crate::common::INVALID_ID,
            target_to_guard: crate::common::INVALID_ID,
            area_to_guard: None,
            position_to_guard: Coord3D::new(0.0, 0.0, 0.0),
            nemesis_to_attack: crate::common::INVALID_ID,
            guard_mode: GuardMode::Normal,
            pending_state: None,
        };
        machine.build_state_machine();
        machine
    }

    /// Defines the guard states without entering one, matching the C++ ctor.
    fn build_state_machine(&mut self) {
        if !self.state_machine.is_empty() {
            return;
        }
        let mut machine = StateMachine::new(Some(self.owner.clone()), "AIGuardMachine");
        self.owner_id = machine.get_owner_id();
        self.define_guard_states(&mut machine);
        // Order matters: INNER is the default; like C++ the constructor only
        // defines states. The owner state initializes after it applies target/mode.
        self.state_machine = machine;
    }

    /// C++ `AIGuardMachine` ctor state definitions (`AIGuard.cpp:101-127`):
    /// define the six states, their success/failure links and the
    /// ATTACK_AGGRESSOR condition. States register directly (no legacy
    /// adapter) so their hooks can receive the loaned machine via
    /// `update_with_owner` / `on_enter_with_owner`.
    fn define_guard_states(&self, machine: &mut StateMachine) {
        let inner_id = GuardStateType::Inner as u32;
        let idle_id = GuardStateType::Idle as u32;
        let outer_id = GuardStateType::Outer as u32;
        let return_id = GuardStateType::Return as u32;
        let crate_id = GuardStateType::GetCrate as u32;
        let aggressor_id = GuardStateType::AttackAggressor as u32;

        let attack_aggressor_conditions = vec![StateConditionInfo::new(
            guard_attack_aggressor_condition,
            aggressor_id,
            StateTransitionUserData::new(),
            "has_attacked_me_and_i_can_return_fire",
        )];

        machine.define_state(
            inner_id,
            Box::new(AIGuardInnerState::new(machine)),
            Some(outer_id),
            Some(outer_id),
            Some(&attack_aggressor_conditions),
        );

        machine.define_state(
            return_id,
            Box::new(AIGuardReturnState::new(machine)),
            Some(idle_id),
            Some(inner_id),
            Some(&attack_aggressor_conditions),
        );

        machine.define_state(
            idle_id,
            Box::new(AIGuardIdleState::new(machine)),
            Some(inner_id),
            Some(return_id),
            Some(&attack_aggressor_conditions),
        );

        machine.define_state(
            outer_id,
            Box::new(AIGuardOuterState::new(machine)),
            Some(crate_id),
            Some(crate_id),
            None,
        );

        machine.define_state(
            crate_id,
            Box::new(AIGuardPickUpCrateState::new(machine)),
            Some(return_id),
            Some(return_id),
            None,
        );

        machine.define_state(
            aggressor_id,
            Box::new(AIGuardAttackAggressorState::new(machine)),
            Some(inner_id),
            Some(inner_id),
            None,
        );
    }

    // ---- loan-safe accessors -------------------------------------------------
    //
    // `friend_*` methods run while a step has loaned `self` to a state, so
    // they must never touch `state_machine` (it is an empty placeholder during
    // the loan). Transitions are queued through
    // [`AIGuardMachine::friend_request_state`] and applied by `update`.

    pub(super) fn friend_request_state(&mut self, state: u32) {
        self.pending_state = Some(state);
    }

    pub(super) fn friend_owner_arc(&self) -> Option<Arc<RwLock<Object>>> {
        self.owner.upgrade()
    }

    pub(super) fn friend_target_to_guard(&self) -> ObjectID {
        self.target_to_guard
    }

    pub(super) fn friend_position_to_guard(&self) -> Coord3D {
        self.position_to_guard
    }

    pub(super) fn friend_area_to_guard(&self) -> Option<Arc<PolygonTrigger>> {
        self.area_to_guard.clone()
    }

    pub(super) fn friend_guard_mode(&self) -> GuardMode {
        self.guard_mode
    }

    pub(super) fn friend_nemesis_to_attack(&self) -> ObjectID {
        self.nemesis_to_attack
    }

    pub(super) fn friend_set_nemesis_to_attack(&mut self, id: ObjectID) {
        self.nemesis_to_attack = id;
    }

    // ---- public API ----------------------------------------------------------

    pub fn set_target_to_guard(&mut self, object: Option<&Arc<RwLock<Object>>>) {
        self.target_to_guard = if let Some(obj) = object {
            if let Ok(obj_ref) = obj.try_read() {
                obj_ref.get_id()
            } else {
                crate::common::INVALID_ID
            }
        } else {
            crate::common::INVALID_ID
        };
    }

    pub fn get_position_to_guard(&self) -> &Coord3D {
        &self.position_to_guard
    }

    pub fn set_target_position_to_guard(&mut self, pos: &Coord3D) {
        self.position_to_guard = *pos;
    }

    pub fn set_area_to_guard(&mut self, area: Option<Arc<PolygonTrigger>>) {
        self.area_to_guard = area;
    }

    pub fn set_nemesis_id(&mut self, id: ObjectID) {
        self.nemesis_to_attack = id;
    }

    pub fn get_nemesis_id(&self) -> ObjectID {
        self.nemesis_to_attack
    }

    pub fn get_guard_mode(&self) -> GuardMode {
        self.guard_mode
    }

    pub fn set_guard_mode(&mut self, guard_mode: GuardMode) {
        self.guard_mode = guard_mode;
    }

    pub fn init_default_state(&mut self) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.init_default_state_with_owner(self);
        self.state_machine = machine;
        result
    }

    pub(crate) fn init_default_state_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.init_default_state_with_ai_and_owner(ai, self);
        self.state_machine = machine;
        result
    }

    pub fn set_state(&mut self, state: GuardStateType) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.set_current_state_with_owner(state as u32, self);
        self.state_machine = machine;
        result
    }

    pub(crate) fn set_state_with_ai(
        &mut self,
        state: GuardStateType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.set_current_state_with_ai_and_owner(state as u32, ai, self);
        self.state_machine = machine;
        result
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.state_machine.halt()
    }

    pub fn is_in_attack_state(&self) -> bool {
        self.state_machine.is_in_attack_state()
    }

    pub fn is_in_guard_idle_state(&self) -> bool {
        self.state_machine.is_in_guard_idle_state()
    }

    /// One machine step. Child states request transitions through
    /// [`AIGuardMachine::friend_request_state`] while the machine is already
    /// loaned to them; the request is applied only after the child update
    /// returns, preserving the legacy guard callback order.
    pub fn update(&mut self) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.update_with_owner(self);
        if let Some(state_id) = self.pending_state.take() {
            let _ = machine.set_current_state_with_owner(state_id, self);
        }
        self.state_machine = machine;
        result
    }

    pub(crate) fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        if self.state_machine.is_empty() {
            return StateReturnType::Failure;
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine.update_with_ai_and_owner(ai, self);
        if let Some(state_id) = self.pending_state.take() {
            let _ = machine.set_current_state_with_ai_and_owner(state_id, ai, self);
        }
        self.state_machine = machine;
        result
    }

    pub fn get_std_guard_range(obj_id: ObjectID) -> f32 {
        let ai_store = the_ai();
        let ai = ai_store.read().ok();
        ai.and_then(|ai| {
            ai.get_adjusted_vision_range_for_object(
                obj_id,
                vision_factors::OWNER_TYPE | vision_factors::MOOD | vision_factors::GUARD_INNER,
            )
            .ok()
        })
        .unwrap_or(100.0)
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        if self.state_machine.is_empty() {
            return Ok(());
        }
        let mut machine = std::mem::replace(&mut self.state_machine, StateMachine::empty());
        let result = machine
            .load_post_process_with_owner(self)
            .map_err(|e| format!("guard load_post_process: {e}"));
        self.state_machine = machine;
        result
    }
}
