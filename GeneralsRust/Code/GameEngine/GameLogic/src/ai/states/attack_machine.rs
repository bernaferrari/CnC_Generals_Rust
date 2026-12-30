//! AIAttackFireWeaponState. The owner stays borrowed through a shot, but
//! target inspection ends before damage needs exclusive access to the victim.
use super::*;
use crate::attack::{AbleToAttackType, CanAttackResult};
use crate::common::{ObjectStatusMaskType, ObjectStatusTypes};
use crate::modules::ai_state_runtime::AiStateRuntime;
use crate::object::ObjectError;
use crate::weapon::{WeaponChoiceCriteria, WeaponSet, WeaponStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackSubStateId {
    PursueTarget = 0,
    ApproachTarget = 1,
    AimAtTarget = 2,
    FireWeapon = 3,
}

pub trait AttackExitConditionsInterface: Send + Sync {
    fn should_exit(&self, machine: &StateMachine) -> bool;
}

pub struct AttackStateMachine {
    goal: Weak<RwLock<Object>>,
    phase: AttackSubStateId,
    remaining_shots: Option<u32>,
    command: Option<CommandSourceType>,
    pub(crate) base: StateMachine,
    pub(crate) exit_conditions: Option<Box<dyn AttackExitConditionsInterface>>,
    pub(crate) follow: Bool,
    pub(crate) attacking_object: Bool,
    pub(crate) force_attacking: Bool,
}

impl std::fmt::Debug for AttackStateMachine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttackStateMachine")
            .field("base", &self.base)
            .field("follow", &self.follow)
            .field("attacking_object", &self.attacking_object)
            .field("force_attacking", &self.force_attacking)
            .finish()
    }
}

impl AttackStateMachine {
    pub fn new(
        owner: Weak<RwLock<Object>>,
        name: &str,
        follow: Bool,
        attacking_object: Bool,
        force_attacking: Bool,
    ) -> Self {
        Self {
            base: StateMachine::new(Some(owner), name),
            goal: Weak::new(),
            phase: AttackSubStateId::PursueTarget,
            remaining_shots: None,
            command: None,
            exit_conditions: None,
            follow,
            attacking_object,
            force_attacking,
        }
    }

    pub fn should_exit_attack(&self) -> bool {
        self.base.is_locked()
            || self
                .exit_conditions
                .as_ref()
                .is_some_and(|exit| exit.should_exit(&self.base))
    }

    pub fn set_goal_object(&mut self, id: Option<ObjectID>) {
        if self.base.is_locked() {
            return;
        }
        let goal = id.and_then(|id| resolve_goal(&self.base, id));
        self.leave_fire();
        self.goal = goal.as_ref().map(Arc::downgrade).unwrap_or_default();
        self.base.set_goal_object(goal.as_ref().map(Arc::downgrade));
    }

    pub fn get_goal_object_id(&self) -> ObjectID {
        self.base.get_goal_object_id()
    }

    pub fn set_goal_position(&mut self, pos: Coord3D) {
        self.base.set_goal_position(pos);
    }

    pub fn set_state(&mut self, state: AttackSubStateId) -> StateReturnType {
        if self.base.is_locked() {
            return StateReturnType::Failure;
        }
        if state != AttackSubStateId::FireWeapon {
            self.leave_fire();
        }
        self.phase = state;
        StateReturnType::Continue
    }

    pub fn update(&mut self) -> StateReturnType {
        self.step(None)
    }

    pub fn update_with_ai(&mut self, ai: &mut dyn AiStateRuntime) -> StateReturnType {
        self.step(Some(ai))
    }

    fn step(&mut self, mut ai: Option<&mut dyn AiStateRuntime>) -> StateReturnType {
        use StateReturnType::*;
        if self.should_exit_attack() {
            self.leave_fire();
            return Success;
        }
        let Some(owner) = self.base.get_owner() else {
            return Failure;
        };
        let Ok(mut owner) = owner.try_write() else {
            return Blocked;
        };
        let id = self.attacking_object.then(|| self.get_goal_object_id());
        let result = self.try_attack(
            &mut owner,
            id,
            ai.as_deref_mut().map(|a| a.get_last_command_source()),
        );
        if result != Continue {
            self.stop_firing(&mut owner);
        }
        drop(owner);
        if result == Blocked
            && let Some(ai) = ai
        {
            let pos = self.base.get_goal_position();
            let path = match id {
                Some(id) => ai.request_attack_path(id, &pos),
                None => ai.set_movement_target(&pos),
            };
            return if path.is_ok() { Continue } else { Failure };
        }
        result
    }

    fn try_attack(
        &mut self,
        source: &mut Object,
        id: Option<ObjectID>,
        command: Option<CommandSourceType>,
    ) -> StateReturnType {
        use StateReturnType::*;
        if !source.attack_fire.attack_ok
            || source.is_destroyed()
            || source.is_effectively_dead()
            || source.test_status(ObjectStatusTypes::NoAttack)
            || !source.has_any_weapon()
        {
            return Failure;
        }
        let command = command
            .or(self.command)
            .unwrap_or(source.attack_fire.last_command_source);
        let order = if self.force_attacking {
            AbleToAttackType::ContinuedTargetForced
        } else {
            AbleToAttackType::ContinuedTarget
        };
        let admission = if let Some(id) = id {
            if id == INVALID_ID {
                return Failure;
            }
            let Some(actor) = source
                .owning_world_services()
                .and_then(|w| w.object_registry().get_object(id))
                .filter(|actor| self.goal.ptr_eq(&Arc::downgrade(actor)))
            else {
                return Success;
            };
            let Ok(target) = actor.try_read() else {
                return Interrupted;
            };
            if target.is_destroyed() || target.is_effectively_dead() {
                return Success;
            }
            self.base.set_goal_position(*target.get_position());
            let admission = source.get_able_to_attack_specific_object(order, &target, command);
            if admission == CanAttackResult::Possible && self.phase != AttackSubStateId::FireWeapon
            {
                source.choose_best_weapon_for_target(
                    &target,
                    WeaponChoiceCriteria::PreferMostDamage,
                    command,
                );
            }
            admission
        } else {
            source.get_able_to_use_weapon_against_position(
                order,
                &self.base.get_goal_position(),
                command,
            )
        };
        match admission {
            CanAttackResult::Possible => (),
            CanAttackResult::PossibleAfterMoving
                if self.follow || self.phase != AttackSubStateId::FireWeapon =>
            {
                return Blocked;
            }
            _ => return Failure,
        }
        let pos = self.base.get_goal_position();
        if self.phase != AttackSubStateId::FireWeapon
            || !source.test_status(ObjectStatusTypes::IsFiringWeapon)
        {
            self.phase = AttackSubStateId::FireWeapon;
            source.attack_fire.current_victim = id;
            source.attack_fire.original_victim_pos = Some(pos);
            source.set_status(
                ObjectStatusMaskType::from_status(ObjectStatusTypes::IsFiringWeapon),
                true,
            );
            source.pre_fire_current_weapon(id);
        }
        if id.is_none() && source.attack_fire.turrets_linked {
            let mut result = Failure;
            for slot in WeaponSet::SLOTS {
                match source.fire_linked_turret_slot_at_position(slot, &pos) {
                    Ok(()) => result = Success,
                    Err(ObjectError::WeaponNotReady) if result != Success => result = Continue,
                    _ => (),
                }
            }
            return result;
        }
        let Some((weapon, _)) = source.get_current_weapon() else {
            return Failure;
        };
        let Some(world) = source.owning_world_services() else {
            return Failure;
        };
        if weapon.peek_status_at(world.logic_frame()) == WeaponStatus::OutOfAmmo {
            return Failure;
        }
        let fired = match id {
            Some(id) => source.fire_current_weapon_at_target_id(id),
            None => source.fire_current_weapon_at_position(&pos),
        };
        match fired {
            Ok(()) if id.is_none() => Success,
            Ok(()) => {
                if let Some(left) = &mut self.remaining_shots {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        return Success;
                    }
                }
                Continue
            }
            Err(ObjectError::WeaponNotReady) => Continue,
            Err(_) => Failure,
        }
    }

    fn stop_firing(&mut self, source: &mut Object) {
        if self.phase == AttackSubStateId::FireWeapon {
            source.set_status(
                ObjectStatusMaskType::from_status(ObjectStatusTypes::IsFiringWeapon),
                false,
            );
            source.cancel_pre_attack_for_current_weapon();
            source.attack_fire.current_victim = None;
            source.attack_fire.original_victim_pos = None;
        }
        self.phase = AttackSubStateId::ApproachTarget;
    }

    fn leave_fire(&mut self) {
        if self.phase == AttackSubStateId::FireWeapon
            && let Some(owner) = self.base.get_owner()
            && let Ok(mut source) = owner.try_write()
        {
            self.stop_firing(&mut source);
        }
    }

    pub fn halt(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.leave_fire();
        self.base.halt()
    }

    pub fn load_post_process(&mut self) -> Result<(), String> {
        self.base
            .load_post_process()
            .map_err(|err| err.to_string())?;
        if self.attacking_object {
            self.set_goal_object(Some(self.get_goal_object_id()));
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct AIAttackObjectState {
    base: State,
    attack: AttackStateMachine,
}

impl AIAttackObjectState {
    pub fn new(machine: &StateMachine, force_attack: Bool, follow_target: Bool) -> Self {
        let mut attack = AttackStateMachine::new(
            machine.owner_reference().unwrap_or_default(),
            "AttackObject",
            follow_target,
            true,
            force_attack,
        );
        attack.set_goal_object(Some(machine.get_goal_object_id()));
        Self {
            base: State::new(machine, "AIAttackObject"),
            attack,
        }
    }
}

impl StateImplementation for AIAttackObjectState {
    fn is_attack(&self) -> bool {
        true
    }
    fn bind_goal_position(&mut self, pos: Coord3D) {
        if !self.attack.attacking_object {
            self.attack.set_goal_position(pos);
        }
    }
    fn bind_goal_object_id(&mut self, id: ObjectID) {
        if self.attack.attacking_object && id != self.attack.get_goal_object_id() {
            self.attack.set_goal_object(Some(id));
        }
    }
    fn update(&mut self) -> StateReturnType {
        self.attack.update()
    }
    fn update_with_ai(&mut self, ai: &mut dyn AiStateRuntime) -> StateReturnType {
        self.attack.update_with_ai(ai)
    }
    fn on_exit(&mut self, _: StateExitType) {
        self.attack.leave_fire();
    }
}

impl CppState for AIAttackObjectState {
    fn base_state(&self) -> &State {
        &self.base
    }
    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }
    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        Ok(self.on_enter())
    }
    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        Ok(self.update())
    }
    fn cpp_on_exit(&mut self, exit: StateExitType) -> Result<(), String> {
        self.on_exit(exit);
        Ok(())
    }
}

pub(super) fn resolve_goal(machine: &StateMachine, id: ObjectID) -> Option<Arc<RwLock<Object>>> {
    let owner = machine.get_owner()?;
    let owner = owner.try_read().ok()?;
    if id == INVALID_ID || id == owner.get_id() {
        return None;
    }
    owner
        .owning_world_services()?
        .object_registry()
        .get_object(id)
}

impl AIStateMachineDriver<'_> {
    /// Install just the requested attack. Replacing an existing order must
    /// run its exit hook before its state can be replaced in the state map.
    pub(super) fn start_attack(
        &mut self,
        state: AIStateType,
        params: Option<&AiCommandParams>,
    ) -> Result<(), crate::ai::AiError> {
        use crate::ai::AiError;
        if self.base.is_locked() {
            return Err(AiError::LockFailed);
        }
        let position_order = state == AIStateType::AttackPosition;
        let position = params.map_or_else(|| self.base.get_goal_position(), |p| p.pos);
        let target = if position_order {
            if ![position.x, position.y, position.z]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(AiError::InvalidTarget);
            }
            None
        } else {
            let id = params
                .map_or(Some(self.base.get_goal_object_id()), |p| p.obj)
                .ok_or(AiError::InvalidTarget)?;
            Some(resolve_goal(self.base, id).ok_or(AiError::InvalidTarget)?)
        };
        self.clear();
        self.base
            .set_goal_object(target.as_ref().map(Arc::downgrade));
        if position_order {
            self.base.set_goal_position(position);
        }
        let mut order = AIAttackObjectState::new(
            self.base,
            state == AIStateType::ForceAttackObject,
            state == AIStateType::AttackAndFollowObject,
        );
        order.attack.attacking_object = !position_order;
        order.attack.command = params.map(|p| p.cmd_source);
        order.attack.remaining_shots = params
            .and_then(|p| u32::try_from(p.int_value).ok())
            .filter(|&n| n > 0);
        self.base.define_state(
            state as u32,
            Box::new(order),
            Some(EXIT_MACHINE_WITH_SUCCESS),
            Some(EXIT_MACHINE_WITH_FAILURE),
            None,
        );
        if self
            .base
            .set_state_entering(state as u32, None)
            .is_failure()
        {
            return Err(AiError::InvalidCommand);
        }
        Ok(())
    }
}
