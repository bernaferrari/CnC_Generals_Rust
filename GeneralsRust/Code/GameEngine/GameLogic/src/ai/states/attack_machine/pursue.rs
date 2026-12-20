use super::conditions::AttackGoal;
use super::*;

#[derive(Debug)]
pub struct AIAttackPursueTargetState {
    pub(crate) base: AIMoveToState,
    pub(crate) prev_victim_pos: Coord3D,
    pub(crate) approach_timestamp: UnsignedInt,
    pub(crate) follow: Bool,
    pub(crate) attacking_object: Bool,
    pub(crate) stop_if_in_range: Bool,
    pub(crate) is_initial_approach: Bool,
    pub(crate) force_attacking: Bool,
    live_no_path: Option<bool>,
    live_stuck: Option<bool>,
}

impl AIAttackPursueTargetState {
    pub fn new(
        machine: &StateMachine,
        follow: Bool,
        attacking_object: Bool,
        force_attacking: Bool,
    ) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIAttackPursueTargetState".to_string();
        base.is_move_to = false;
        Self {
            base,
            prev_victim_pos: Coord3D::new(0.0, 0.0, 0.0),
            approach_timestamp: 0,
            follow,
            attacking_object,
            stop_if_in_range: false,
            is_initial_approach: true,
            force_attacking,
            live_no_path: None,
            live_stuck: None,
        }
    }

    pub(crate) fn compute_path(&mut self) -> Result<bool, String> {
        self.compute_path_to_target(None)
    }

    fn compute_path_to_target(&mut self, target: Option<&Object>) -> Result<bool, String> {
        let live_no_path = self.live_no_path.take();
        let live_stuck = self.live_stuck.take();
        // Wave 257: empty dual-world → Ok(false).
        if dual_world_registry_unavailable() {
            return Ok(false);
        }

        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack pursue missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack pursue owner lock poisoned".to_string())?;
        if owner_guard.is_kind_of(KindOf::Immobile) {
            return Ok(false);
        }

        if live_stuck.unwrap_or(owner_guard.ai_fire_blocked_and_stuck) {
            return Ok(false);
        }
        if self.base.waiting_for_path {
            return Ok(true);
        }

        let mut force_repath = false;
        if live_no_path
            .unwrap_or(!owner_guard.ai_fire_has_path && !owner_guard.ai_fire_waiting_for_path)
        {
            force_repath = true;
        }
        if !force_repath
            && TheGameLogic::get_frame().saturating_sub(self.approach_timestamp)
                < ATTACK_MIN_RECOMPUTE_TIME
        {
            return Ok(true);
        }

        self.approach_timestamp = TheGameLogic::get_frame();

        let Some(victim_id) = self.base.base.get_machine_goal_object_id() else {
            return Ok(false);
        };
        let Some(victim) = AttackGoal::resolve(Some(victim_id), target) else {
            return Ok(false);
        };
        let victim = victim.read("attack pursue victim lock poisoned")?;
        if !force_repath
            && self.base.is_same_position(
                owner_guard.get_position(),
                &self.prev_victim_pos,
                victim.get_position(),
            )
        {
            return Ok(true);
        }

        let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
            return Ok(false);
        };
        if !attack_can_pursue(&owner_guard, weapon, &victim) {
            return Ok(false);
        }

        self.prev_victim_pos = *victim.get_position();
        self.base.set_adjusts_destination(true);
        self.base.goal_position = self.prev_victim_pos;
        self.base.waiting_for_path = true;
        owner_guard.ai_pending_path_goal = Some(self.base.goal_position);
        self.stop_if_in_range = false;

        Ok(true)
    }

    pub(crate) fn update_internal(
        &mut self,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack pursue missing owner".to_string())?;

        if self
            .base
            .base
            .get_machine_goal_object_id()
            .and_then(|id| {
                crate::object::registry::OBJECT_REGISTRY
                    .with_object(id, |guard| guard.is_effectively_dead())
            })
            .unwrap_or(true)
        {
            if let Ok(mut owner_guard) = owner.lock() {
                owner_guard.ai_pending_victim_dead = true;
            }
            return Ok(StateReturnType::Failure);
        }

        self.stop_if_in_range = false;

        let Some(victim_id) = self.base.base.get_machine_goal_object_id() else {
            return Ok(StateReturnType::Failure);
        };
        let Some(victim) = crate::helpers::TheGameLogic::find_object_by_id(victim_id)
            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(victim_id))
        else {
            return Ok(StateReturnType::Failure);
        };
        {
            let victim_guard = victim
                .read()
                .map_err(|_| "attack pursue victim lock poisoned".to_string())?;
            if victim_guard.test_status(ObjectStatusTypes::Stealthed)
                && !victim_guard.test_status(ObjectStatusTypes::Detected)
                && !victim_guard.test_status(ObjectStatusTypes::Disguised)
            {
                return Ok(StateReturnType::Failure);
            }
        }
        let doing_ground_movement = match ai.as_ref() {
            Some(ai) => ai.is_doing_ground_movement(),
            None => true,
        };

        if !self.compute_path()? {
            return Ok(StateReturnType::Failure);
        }

        let code = if let Some(ai) = ai {
            self.base.update_with_ai(ai)
        } else {
            self.base.cpp_on_update()?
        };
        if code != StateReturnType::Continue {
            return Ok(StateReturnType::Success);
        }

        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack pursue owner lock poisoned".to_string())?;
        let victim_guard = victim
            .read()
            .map_err(|_| "attack pursue victim lock poisoned".to_string())?;

        let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
            return Ok(StateReturnType::Failure);
        };
        let turret = owner_guard.ai_fire_which_turret;
        if turret == TurretType::Invalid {
            return Ok(StateReturnType::Success);
        }

        let view_blocked = doing_ground_movement
            && !victim_guard.is_significantly_above_terrain()
            && attack_view_blocked(
                &owner_guard,
                Some(&victim_guard),
                victim_guard.get_position(),
            );
        let victim_id = victim_guard.get_id();
        if !view_blocked
            && weapon.is_within_attack_range_for_objects(&owner_guard, Some(&victim_guard), None)
        {
            self.is_initial_approach = false;

            let mut desired_speed = victim_guard
                .get_physics()
                .and_then(|physics| {
                    physics
                        .access()
                        .ok()
                        .map(|guard| guard.get_forward_speed_2d())
                })
                .unwrap_or(FAST_AS_POSSIBLE);
            // C++ AIStates.cpp:3051-3054: victimSpeed *= 0.95 only when the goal
            // position (the source's own position) is within attack range.
            if weapon.is_goal_pos_within_attack_range(
                owner_guard.get_id(),
                owner_guard.get_position(),
                Some(victim_id),
                Some(victim_guard.get_position()),
            ) {
                desired_speed *= 0.95;
            }
            if owner_guard
                .can_crush_or_squish(&victim_guard, CrushSquishTestType::TestCrushOrSquish)
            {
                desired_speed = FAST_AS_POSSIBLE;
            }
            // Mutations after the immutable `weapon` borrow's last use (NLL).
            owner_guard.ai_pending_turret_objects.push((
                turret,
                Some(victim_id),
                self.force_attacking,
            ));
            owner_guard.ai_pending_desired_speed = Some(desired_speed.max(0.0));
        } else {
            owner_guard.ai_pending_desired_speed = Some(FAST_AS_POSSIBLE);
        }

        Ok(code)
    }
}

impl StateImplementation for AIAttackPursueTargetState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.base.goal_object_id = id;
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.base.goal_position_copied = Some(pos);
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        self.live_no_path = Some(ai.get_path().is_none() && !ai.is_waiting_for_path());
        self.live_stuck = Some(ai.is_blocked_and_stuck());
        let code = match self.update_internal(Some(ai)) {
            Ok(code) => code,
            Err(_) => return StateReturnType::Failure,
        };
        if self.is_initial_approach {
            if let Some(owner) = self.base.base.get_machine_owner() {
                if let Ok(mut owner_guard) = owner.lock() {
                    let turret = owner_guard.ai_fire_which_turret;
                    if turret != TurretType::Invalid {
                        if let Some(mood_id) = owner_guard.ai_fire_mood_target {
                            owner_guard.ai_pending_turret_objects.push((
                                turret,
                                Some(mood_id),
                                self.force_attacking,
                            ));
                        }
                    }
                }
            }
        }
        code
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl AIAttackPursueTargetState {
    fn enter_with_target(
        &mut self,
        ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let target = ai.as_deref().and_then(|ai| ai.command_target());
        let parent_state = ai.as_deref().and_then(|ai| ai.get_parent_state_id());
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack pursue missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack pursue owner lock poisoned".to_string())?;

        if owner_guard.is_kind_of(KindOf::Projectile) {
            return Ok(StateReturnType::Success);
        }
        if self
            .base
            .base
            .get_machine_goal_object_id()
            .and_then(|id| {
                target.filter(|target| target.get_id() == id).map_or_else(
                    || crate::object::registry::OBJECT_REGISTRY
                        .with_object(id, |actor| actor.is_effectively_dead()),
                    |target| Some(target.is_effectively_dead()),
                )
            })
            .unwrap_or(true)
        {
            return Ok(StateReturnType::Success);
        }
        if !self.attacking_object {
            return Ok(StateReturnType::Success);
        }

        self.base.set_adjusts_destination(false);

        if parent_state.or(owner_guard.ai_fire_state_id) != Some(AIStateType::GuardRetaliate as u32) {
            let is_human = owner_guard
                .with_controlling_player(|player_guard| {
                    player_guard.get_player_type() == PlayerType::Human
                })
                .unwrap_or(false);
            if is_human && owner_guard.ai_fire_last_command_source == CommandSourceType::FromAi {
                return Ok(StateReturnType::Success);
            }
        }

        self.prev_victim_pos = Coord3D::new(0.0, 0.0, 0.0);
        self.approach_timestamp = 0u32.wrapping_sub(ATTACK_MIN_RECOMPUTE_TIME);

        let Some(victim_id) = self.base.base.get_machine_goal_object_id() else {
            return Ok(StateReturnType::Success);
        };
        let Some(victim) = AttackGoal::resolve(Some(victim_id), target) else {
            return Ok(StateReturnType::Success);
        };
        let victim = victim.read("attack pursue victim lock poisoned")?;
        let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
            return Ok(StateReturnType::Failure);
        };
        if !attack_can_pursue(&owner_guard, weapon, &victim) {
            return Ok(StateReturnType::Success);
        }
        let turret = owner_guard.ai_fire_which_turret;
        if turret == TurretType::Invalid {
            return Ok(StateReturnType::Success);
        }
        owner_guard
            .ai_pending_turret_objects
            .push((turret, Some(victim_id), self.force_attacking));
        drop(victim);
        drop(owner_guard);

        if !self.compute_path_to_target(target)? {
            return Ok(StateReturnType::Success);
        }

        match ai {
            Some(ai) => self.base.cpp_on_enter_with_ai(ai),
            None => self.base.cpp_on_enter(),
        }
    }
}

impl CppState for AIAttackPursueTargetState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            attack_entry::pursue_enter(self, ai)
        } else if ai.command_target().is_some() {
            self.enter_with_target(Some(ai))
        } else {
            self.cpp_on_enter()
        }
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.enter_with_target(None)
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        let code = self.update_internal(None)?;

        if self.is_initial_approach {
            let owner = self
                .base
                .base
                .get_machine_owner()
                .ok_or_else(|| "attack pursue missing owner".to_string())?;
            if let Ok(mut owner_guard) = owner.lock() {
                let turret = owner_guard.ai_fire_which_turret;
                if turret != TurretType::Invalid {
                    if let Some(mood_id) = owner_guard.ai_fire_mood_target {
                        owner_guard.ai_pending_turret_objects.push((
                            turret,
                            Some(mood_id),
                            self.force_attacking,
                        ));
                    }
                }
            }
        }

        Ok(code)
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        if ai.world().is_some() {
            attack_entry::pursue_exit(self, exit, ai)
        } else {
            self.cpp_on_exit(exit)
        }
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)?;
        self.is_initial_approach = false;
        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        true
    }
}
