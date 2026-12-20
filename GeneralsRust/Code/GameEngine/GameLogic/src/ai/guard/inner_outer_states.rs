use super::targeting::{
    dual_world_registry_unavailable, get_guard_chase_unit_frames, guard_attack_should_exit,
    start_guard_attack_object_with_optional_ai,
};
use super::*;

/// Inner guard state - attack anything within area
#[derive(Debug)]
pub struct AIGuardInnerState {
    base: GuardState,
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
    enter_state: Option<AIEnterState>,
}

impl AIGuardInnerState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardInner"),
            exit_conditions: ExitConditions::new(),
            is_attacking: false,
            attack_state: None,
            enter_state: None,
        }
    }

    pub fn is_attack(&self) -> bool {
        self.is_attacking
    }

    fn classic_on_enter(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, None)
    }

    fn classic_on_enter_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_enter_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let owner = machine
            .friend_owner_arc()
            .ok_or_else(|| "guard inner missing owner".to_string())?;
        let nemesis_id = machine.friend_nemesis_to_attack();
        let Some(nemesis) = (nemesis_id != crate::common::INVALID_ID)
            .then(|| get_legacy_object(nemesis_id))
            .flatten()
        else {
            self.is_attacking = false;
            self.attack_state = None;
            self.enter_state = None;
            return Ok(StateReturnType::Success);
        };

        let is_enter_guard = owner
            .read()
            .map(|guard| guard.get_template().is_enter_guard())
            .unwrap_or(false);

        if is_enter_guard {
            let scratch = StateMachine::new(Some(Arc::downgrade(&owner)), "AIEnter");
            let mut enter_state = AIEnterState::new(&scratch);
            enter_state.preset_owner = Some(owner.clone());
            enter_state.preset_goal_id = nemesis
                .read()
                .ok()
                .map(|goal| goal.get_id())
                .unwrap_or(crate::common::INVALID_ID);
            if let Ok(goal) = nemesis.read() {
                enter_state.goal_position = *goal.get_position();
            }
            self.is_attacking = false;
            self.attack_state = None;
            self.enter_state = Some(enter_state);
            if let Some(enter_state) = self.enter_state.as_mut() {
                let result = if let Some(ai) = ai.as_deref_mut() {
                    enter_state.on_enter_with_ai(ai, nemesis_id, Coord3D::new(0.0, 0.0, 0.0))
                } else {
                    enter_state.on_enter()
                };
                if result == StateReturnType::Continue {
                    return Ok(StateReturnType::Continue);
                }
            }
            return Ok(StateReturnType::Success);
        }

        let mut center = machine.friend_position_to_guard();
        let target_to_guard = machine.friend_target_to_guard();
        if target_to_guard != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_to_guard) {
                if let Ok(target_guard) = target_arc.read() {
                    center = *target_guard.get_position();
                }
            }
        }

        {
            let radius = owner
                .read()
                .ok()
                .map(|g| AIGuardMachine::get_std_guard_range(g.get_id()))
                .unwrap_or(100.0);
            self.exit_conditions.set_center(center);
            self.exit_conditions.set_radius_sqr(radius * radius);
            self.exit_conditions.set_conditions(
                exit_conditions::ATTACK_EXIT_IF_OUTSIDE_RADIUS
                    | exit_conditions::ATTACK_EXIT_IF_NO_UNIT_FOUND,
            );
        }

        let nemesis_id = nemesis
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(nemesis_id);
        let (attack_state, result) = start_guard_attack_object_with_optional_ai(
            &owner,
            nemesis_id,
            false,
            false,
            ai.take(),
        )?;
        self.is_attacking = matches!(result, StateReturnType::Continue);
        self.attack_state = Some(attack_state);
        self.enter_state = None;

        if result == StateReturnType::Continue {
            Ok(StateReturnType::Continue)
        } else {
            Ok(StateReturnType::Success)
        }
    }

    fn classic_on_update(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, None)
    }

    fn classic_on_update_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_update_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        if let Some(attack_state) = self.attack_state.as_mut() {
            let target_to_guard = machine.friend_target_to_guard();
            if target_to_guard != crate::common::INVALID_ID {
                if let Some(target_arc) = get_legacy_object(target_to_guard) {
                    if let Ok(target_guard) = target_arc.read() {
                        self.exit_conditions
                            .set_center(*target_guard.get_position());
                    }
                }
            }
            if guard_attack_should_exit(&self.exit_conditions, attack_state.target_id) {
                return Ok(StateReturnType::Success);
            }
            return Ok(if let Some(ai) = ai.as_deref_mut() {
                attack_state.update_with_ai(ai)
            } else {
                attack_state.update()
            });
        }

        if let Some(enter_state) = self.enter_state.as_mut() {
            return Ok(if let Some(ai) = ai.as_deref_mut() {
                enter_state.update_with_ai(ai)
            } else {
                enter_state.update()
            });
        }

        Ok(StateReturnType::Success)
    }

    fn classic_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.classic_on_exit_with_optional_ai(_exit, None)
    }

    fn classic_on_exit_with_ai(
        &mut self,
        _exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        self.classic_on_exit_with_optional_ai(_exit, Some(ai))
    }

    fn classic_on_exit_with_optional_ai(
        &mut self,
        _exit: StateExitType,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String> {
        if let Some(mut attack_state) = self.attack_state.take() {
            if let Some(ai) = ai.as_deref_mut() {
                attack_state.on_exit_with_ai(_exit, ai);
            } else {
                attack_state.on_exit(_exit);
            }
        }
        if let Some(mut enter_state) = self.enter_state.take() {
            if let Some(ai) = ai.as_deref_mut() {
                enter_state.on_exit_with_ai(_exit, ai);
            } else {
                enter_state.on_exit(_exit);
            }
        }
        self.is_attacking = false;

        if let Some(owner) = self.base.owner_arc() {
            if let Ok(owner_guard) = owner.read() {
                if let Some(team_arc) = owner_guard.get_team() {
                    if let Ok(mut team_guard) = team_arc.write() {
                        team_guard.set_team_target_object(crate::common::INVALID_ID);
                    }
                }
            }
        }
        Ok(())
    }
}

impl StateImplementation for AIGuardInnerState {
    /// Guard states are only stepped through their owner's machine, which
    /// always loans the machine via `update_with_owner`; there is no owner-free
    /// step to run here.
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_enter_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: ObjectID,
        _goal_pos: Coord3D,
        _waypoint: Option<crate::waypoint::WaypointId>,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _machine_locked: bool,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit_with_ai_and_owner(
        &mut self,
        status: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        owner: &mut dyn std::any::Any,
    ) {
        if GuardState::downcast_machine(owner).is_some() {
            let _ = self.classic_on_exit_with_ai(status, ai);
        }
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.classic_on_exit(status);
    }

    /// C++ `AIGuardInnerState::loadPostProcess` re-runs `onEnter` to rebuild
    /// the attack child against the owner's live fields.
    fn load_post_process_with_owner(
        &mut self,
        owner: &mut dyn std::any::Any,
    ) -> Result<(), String> {
        match GuardState::downcast_machine(owner) {
            Some(machine) => {
                let _ = self.classic_on_enter(machine);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<Object>>) {
        self.base.base.bind_owner(&owner);
    }

    fn get_machine_owner(&self) -> Result<std::sync::Arc<std::sync::RwLock<Object>>, String> {
        self.base
            .base
            .get_machine_owner()
            .ok_or_else(|| "state machine owner not attached".to_string())
    }

    fn get_machine_owner_id(&self) -> Result<crate::common::ObjectID, String> {
        if self.base.base.owner_id == crate::common::INVALID_ID {
            Err("state machine owner not attached".to_string())
        } else {
            Ok(self.base.base.owner_id)
        }
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn is_attack(&self) -> bool {
        self.is_attack()
    }

    fn is_busy(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}

/// Outer guard state - attack aggressive targets with timer
#[derive(Debug)]
pub struct AIGuardOuterState {
    base: GuardState,
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
}

impl AIGuardOuterState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardOuter"),
            exit_conditions: ExitConditions::new(),
            is_attacking: false,
            attack_state: None,
        }
    }

    pub fn is_attack(&self) -> bool {
        self.is_attacking
    }

    fn classic_on_enter(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, None)
    }

    fn classic_on_enter_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_enter_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_enter_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        if matches!(machine.friend_guard_mode(), GuardMode::GuardWithoutPursuit) {
            return Ok(StateReturnType::Success);
        }

        let owner = machine
            .friend_owner_arc()
            .ok_or_else(|| "guard outer missing owner".to_string())?;
        // C++ AIGuard.cpp:496 — getNemesisID only. No goal-object fallback.
        let nemesis_id = machine.friend_nemesis_to_attack();
        let Some(nemesis) = (if nemesis_id != crate::common::INVALID_ID {
            get_legacy_object(nemesis_id)
        } else {
            None
        }) else {
            self.is_attacking = false;
            self.attack_state = None;
            return Ok(StateReturnType::Success);
        };

        let target_to_guard = machine.friend_target_to_guard();
        let mut center = machine.friend_position_to_guard();
        if target_to_guard != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_to_guard) {
                if let Ok(target_guard) = target_arc.read() {
                    center = *target_guard.get_position();
                }
            }
        }

        let mut range = {
            let ai_store = the_ai();
            let ai = ai_store
                .read()
                .map_err(|_| "guard outer AI lock poisoned".to_string())?;
            ai.get_adjusted_vision_range_for_object(
                owner
                    .read()
                    .map_err(|_| "guard outer owner lock poisoned".to_string())?
                    .get_id(),
                vision_factors::OWNER_TYPE | vision_factors::MOOD,
            )
            .unwrap_or_else(|_| {
                owner
                    .read()
                    .ok()
                    .map(|g| AIGuardMachine::get_std_guard_range(g.get_id()))
                    .unwrap_or(100.0)
            })
        };

        if let Some(area) = machine.friend_area_to_guard() {
            if range < area.get_radius() {
                range = area.get_radius();
            }
            center = crate::polygon_trigger::terrain_center(&area);
        }

        {
            self.exit_conditions.set_center(center);
            self.exit_conditions.set_radius_sqr(range * range);
            self.exit_conditions.set_attack_give_up_frame(
                TheGameLogic::get_frame().saturating_add(get_guard_chase_unit_frames()),
            );
            self.exit_conditions.set_conditions(
                exit_conditions::ATTACK_EXIT_IF_EXPIRED_DURATION
                    | exit_conditions::ATTACK_EXIT_IF_OUTSIDE_RADIUS
                    | exit_conditions::ATTACK_EXIT_IF_NO_UNIT_FOUND,
            );
        }

        let nemesis_id = nemesis
            .read()
            .ok()
            .map(|g| g.get_id())
            .unwrap_or(nemesis_id);
        let (attack_state, result) = start_guard_attack_object_with_optional_ai(
            &owner,
            nemesis_id,
            false,
            false,
            ai.take(),
        )?;
        self.is_attacking = matches!(result, StateReturnType::Continue);
        self.attack_state = Some(attack_state);

        if result == StateReturnType::Continue {
            Ok(StateReturnType::Continue)
        } else {
            Ok(StateReturnType::Success)
        }
    }

    fn classic_on_update(
        &mut self,
        machine: &mut AIGuardMachine,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, None)
    }

    fn classic_on_update_with_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.classic_on_update_with_optional_ai(machine, Some(ai))
    }

    fn classic_on_update_with_optional_ai(
        &mut self,
        machine: &mut AIGuardMachine,
        mut ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        // Wave 428: empty dual-world → Ok(Continue).
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Continue);
        }

        let Some(attack_state) = self.attack_state.as_mut() else {
            return Ok(StateReturnType::Success);
        };

        let target_to_guard = machine.friend_target_to_guard();
        if target_to_guard != crate::common::INVALID_ID {
            if let Some(target_arc) = get_legacy_object(target_to_guard) {
                if let Ok(target_guard) = target_arc.read() {
                    self.exit_conditions
                        .set_center(*target_guard.get_position());
                }
            }
        }

        let goal_id = attack_state.target_id;
        if goal_id != crate::common::INVALID_ID {
            if let Some(goal_pos) = crate::object::registry::OBJECT_REGISTRY
                .with_object(goal_id, |goal_guard| *goal_guard.get_position())
            {
                {
                    let delta = Coord3D::new(
                        self.exit_conditions.center.x - goal_pos.x,
                        self.exit_conditions.center.y - goal_pos.y,
                        self.exit_conditions.center.z - goal_pos.z,
                    );
                    let vision = machine
                        .friend_owner_arc()
                        .and_then(|owner| {
                            owner
                                .read()
                                .ok()
                                .map(|g| AIGuardMachine::get_std_guard_range(g.get_id()))
                        })
                        .unwrap_or(100.0);
                    if Vector3Ext::length_sqr(&delta) <= vision * vision {
                        self.exit_conditions.set_attack_give_up_frame(
                            TheGameLogic::get_frame().saturating_add(get_guard_chase_unit_frames()),
                        );
                    }
                }
            }
        }

        if guard_attack_should_exit(&self.exit_conditions, attack_state.target_id) {
            return Ok(StateReturnType::Success);
        }
        Ok(if let Some(ai) = ai.as_deref_mut() {
            attack_state.update_with_ai(ai)
        } else {
            attack_state.update()
        })
    }

    fn classic_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.classic_on_exit_with_optional_ai(_exit, None)
    }

    fn classic_on_exit_with_ai(
        &mut self,
        _exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        self.classic_on_exit_with_optional_ai(_exit, Some(ai))
    }

    fn classic_on_exit_with_optional_ai(
        &mut self,
        _exit: StateExitType,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<(), String> {
        if let Some(mut attack_state) = self.attack_state.take() {
            if let Some(ai) = ai {
                attack_state.on_exit_with_ai(_exit, ai);
            } else {
                attack_state.on_exit(_exit);
            }
        }
        self.is_attacking = false;
        Ok(())
    }
}

impl StateImplementation for AIGuardOuterState {
    fn update(&mut self) -> StateReturnType {
        StateReturnType::Failure
    }

    fn on_enter_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_owner(&mut self, owner: &mut dyn std::any::Any) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update(machine)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_enter_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: ObjectID,
        _goal_pos: Coord3D,
        _waypoint: Option<crate::waypoint::WaypointId>,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_enter_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn update_with_ai_and_owner(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _machine_locked: bool,
        owner: &mut dyn std::any::Any,
    ) -> StateReturnType {
        match GuardState::downcast_machine(owner) {
            Some(machine) => self
                .classic_on_update_with_ai(machine, ai)
                .unwrap_or(StateReturnType::Failure),
            None => StateReturnType::Failure,
        }
    }

    fn on_exit_with_ai_and_owner(
        &mut self,
        status: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        owner: &mut dyn std::any::Any,
    ) {
        if GuardState::downcast_machine(owner).is_some() {
            let _ = self.classic_on_exit_with_ai(status, ai);
        }
    }

    fn on_exit(&mut self, status: StateExitType) {
        let _ = self.classic_on_exit(status);
    }

    /// C++ `AIGuardOuterState::loadPostProcess` re-runs `onEnter`.
    fn load_post_process_with_owner(
        &mut self,
        owner: &mut dyn std::any::Any,
    ) -> Result<(), String> {
        match GuardState::downcast_machine(owner) {
            Some(machine) => {
                let _ = self.classic_on_enter(machine);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<Object>>) {
        self.base.base.bind_owner(&owner);
    }

    fn get_machine_owner(&self) -> Result<std::sync::Arc<std::sync::RwLock<Object>>, String> {
        self.base
            .base
            .get_machine_owner()
            .ok_or_else(|| "state machine owner not attached".to_string())
    }

    fn get_machine_owner_id(&self) -> Result<crate::common::ObjectID, String> {
        if self.base.base.owner_id == crate::common::INVALID_ID {
            Err("state machine owner not attached".to_string())
        } else {
            Ok(self.base.base.owner_id)
        }
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn is_attack(&self) -> bool {
        self.is_attack()
    }

    fn is_busy(&self) -> bool {
        true
    }

    fn get_name(&self) -> &str {
        self.base.state().get_name()
    }

    fn get_id(&self) -> StateId {
        self.base.state().get_id()
    }

    fn set_id(&mut self, id: StateId) {
        self.base.state_mut().set_id(id);
    }
}
