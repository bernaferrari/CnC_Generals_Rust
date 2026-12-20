use super::targeting::{
    get_guard_chase_unit_frames, guard_attack_should_exit,
    start_guard_attack_object_with_optional_ai,
};
use super::*;

/// C++ `AIGuardAttackAggressorState::onEnter` (`AIGuard.cpp:791-796`):
/// last-damage `sourceID` always overwrites a pre-existing nemesis.
pub(super) fn last_damage_overrides_nemesis(
    last_damage_source: ObjectID,
    existing_nemesis: ObjectID,
) -> ObjectID {
    if last_damage_source != crate::common::INVALID_ID {
        last_damage_source
    } else {
        existing_nemesis
    }
}

/// Attack aggressor state - attack something that attacked us
#[derive(Debug)]
pub struct AIGuardAttackAggressorState {
    base: GuardState,
    exit_conditions: ExitConditions,
    is_attacking: bool,
    pub(super) attack_state: Option<AIAttackObjectState>,
}

impl AIGuardAttackAggressorState {
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: GuardState::new(machine, "AIGuardAttackAggressor"),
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
        let owner = machine
            .friend_owner_arc()
            .ok_or_else(|| "guard aggressor missing owner".to_string())?;

        // C++ AIGuard.cpp:791-798 — last damage source always overwrites nemesis.
        let last_damage_source = {
            let mut source = crate::common::INVALID_ID;
            if let Ok(owner_guard) = owner.read() {
                if let Some(body) = owner_guard.get_body_module() {
                    if let Ok(body_guard) = body.lock() {
                        if let Some(info) = body_guard.get_last_damage_info() {
                            source = if info.input.source_id != crate::common::INVALID_ID {
                                info.input.source_id
                            } else {
                                info.source_id
                            };
                        }
                    }
                }
            }
            source
        };
        let existing_nemesis = machine.friend_nemesis_to_attack();
        let nemesis_id = last_damage_overrides_nemesis(last_damage_source, existing_nemesis);
        if nemesis_id != crate::common::INVALID_ID {
            machine.friend_set_nemesis_to_attack(nemesis_id);
        }

        let Some(nemesis) = (if nemesis_id != crate::common::INVALID_ID {
            get_legacy_object(nemesis_id)
        } else {
            None
        }) else {
            self.is_attacking = false;
            self.attack_state = None;
            return Ok(StateReturnType::Success);
        };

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
        // C++ AIGuard.cpp:815 — AIAttackState(machine, follow=true, attackingObject, !force)
        let (attack_state, result) =
            start_guard_attack_object_with_optional_ai(&owner, nemesis_id, true, false, ai.take())?;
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

impl StateImplementation for AIGuardAttackAggressorState {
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

    /// C++ `AIGuardAttackAggressorState::loadPostProcess` re-runs `onEnter`.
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

/// Owner of the state currently being tested for a conditional transition
/// (C++ `getMachine()->getOwner()`), resolved through the exact retained weak owner.
fn guard_state_owner_arc(state: &dyn StateImplementation) -> Option<Arc<RwLock<Object>>> {
    state.get_machine_owner().ok()
}

fn has_attacked_me_from_owner(owner: &Arc<RwLock<Object>>) -> bool {
    if let Ok(owner_ref) = owner.try_read() {
        if let Some(body_module) = owner_ref.get_body_module() {
            if let Ok(mut body_guard) = body_module.lock() {
                let last_attacker = body_guard.get_clearable_last_attacker();
                if last_attacker == crate::common::INVALID_ID {
                    return false;
                }

                body_guard.clear_last_attacker();

                let Some(target_arc) = TheGameLogic::find_object_by_id(last_attacker) else {
                    return false;
                };
                let Ok(target_guard) = target_arc.read() else {
                    return false;
                };

                if owner_ref.relationship_to(&target_guard) != Relationship::Enemies {
                    return false;
                }

                if target_guard.is_effectively_dead() {
                    return false;
                }

                // C++ AIGuard.cpp:78 — isAbleToAttack before the specific-object test.
                if !owner_ref.is_able_to_attack() {
                    return false;
                }

                matches!(
                    owner_ref.get_able_to_attack_specific_object(
                        AbleToAttackType::NewTarget,
                        &target_guard,
                        CommandSourceType::FromAi,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                )
            } else {
                false
            }
        } else {
            false
        }
    } else {
        false
    }
}

/// C++ `AIGuardState`'s per-state `ATTACK_AGGRESSOR` condition. The states no
/// longer carry a machine handle, so the owner comes from the state's copied
/// owner id — the loaned-machine equivalent of `getMachine()->getOwner()`.
pub(super) fn guard_attack_aggressor_condition(
    state: &dyn StateImplementation,
    _user_data: &StateTransitionUserData,
) -> bool {
    guard_state_owner_arc(state)
        .as_ref()
        .is_some_and(has_attacked_me_from_owner)
}
