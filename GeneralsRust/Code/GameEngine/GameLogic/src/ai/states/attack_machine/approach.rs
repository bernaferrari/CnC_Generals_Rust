use super::conditions::AttackGoal;
use super::*;

#[derive(Debug)]
pub struct AIAttackApproachTargetState {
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

impl AIAttackApproachTargetState {
    pub fn new(
        machine: &StateMachine,
        follow: Bool,
        attacking_object: Bool,
        force_attacking: Bool,
    ) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIAttackApproachTargetState".to_string();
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
            .ok_or_else(|| "attack approach missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack approach owner lock poisoned".to_string())?;
        if owner_guard.is_kind_of(KindOf::Immobile) {
            return Ok(false);
        }

        let mut force_repath = live_stuck.unwrap_or(owner_guard.ai_fire_blocked_and_stuck);
        if self.base.waiting_for_path {
            return Ok(true);
        }
        if !force_repath
            && live_no_path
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

        if let Some(victim) =
            AttackGoal::resolve(self.base.base.get_machine_goal_object_id(), target)
        {
            let victim = victim.read("attack approach victim lock poisoned")?;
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

            self.prev_victim_pos = *victim.get_position();
            if attack_can_pursue(&owner_guard, weapon, &victim) {
                return Ok(false);
            }

            self.base.set_adjusts_destination(true);
            if weapon.is_contact_weapon() {
                owner_guard.ai_pending_ignore_id = Some(victim.get_id());
                self.base.set_adjusts_destination(false);
                owner_guard.ai_pending_path_extra = Some(10.0 * PATHFIND_CELL_SIZE_F);
            }

            self.base.goal_position = self.prev_victim_pos;
            self.base.waiting_for_path = true;
            let victim_center = victim
                .get_geometry_info()
                .get_center_position(victim.get_position());
            owner_guard.ai_pending_attack_path = Some((victim.get_id(), victim_center));
            self.stop_if_in_range = false;
            return Ok(true);
        }

        self.base.set_adjusts_destination(true);
        self.stop_if_in_range = false;
        let Some(goal_position) = self.base.base.get_machine_goal_position() else {
            return Ok(false);
        };
        self.base.goal_position = goal_position;
        if !force_repath {
            return Ok(true);
        }
        self.base.waiting_for_path = true;
        owner_guard.ai_pending_attack_path = Some((INVALID_ID, self.base.goal_position));
        Ok(true)
    }

    pub(crate) fn update_internal(&mut self, doing_ground_movement: bool) -> Result<StateReturnType, String> {
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack approach missing owner".to_string())?;

        if self
            .base
            .base
            .get_machine_goal_object_id()
            .and_then(|id| {
                crate::object::registry::OBJECT_REGISTRY
                    .with_object(id, |guard| guard.is_effectively_dead())
            })
            .unwrap_or(false)
        {
            if let Ok(mut owner_guard) = owner.lock() {
                owner_guard.ai_pending_victim_dead = true;
            }
            return Ok(StateReturnType::Failure);
        }

        // C++ AIStates.cpp:2650: m_stopIfInRange = !ai->isAttackPath() each frame.
        self.stop_if_in_range = !owner
            .lock()
            .map(|guard| guard.ai_fire_is_attack_path)
            .unwrap_or(false);

        if let Some(victim) = self.base.base.get_machine_goal_object_id().and_then(|id| {
            crate::helpers::TheGameLogic::find_object_by_id(id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
        }) {
            {
                let owner_guard = owner
                    .lock()
                    .map_err(|_| "attack approach owner lock poisoned".to_string())?;
                let victim_guard = victim
                    .read()
                    .map_err(|_| "attack approach victim lock poisoned".to_string())?;
                if owner_guard
                    .with_controlling_player(|player_guard| {
                        player_guard.get_player_type() == PlayerType::Computer
                    })
                    .unwrap_or(false)
                {
                    let hunt = owner_guard.ai_fire_state_id == Some(AIStateType::Hunt as u32);
                    if !hunt
                        && victim_guard.is_kind_of(KindOf::Aircraft)
                        && victim_guard.is_airborne_target()
                    {
                        return Ok(StateReturnType::Failure);
                    }
                }
                if victim_guard.test_status(ObjectStatusTypes::Stealthed)
                    && !victim_guard.test_status(ObjectStatusTypes::Detected)
                    && !victim_guard.test_status(ObjectStatusTypes::Disguised)
                {
                    return Ok(StateReturnType::Failure);
                }

                if let Some((weapon, _slot)) = owner_guard.get_current_weapon() {
                    if weapon.is_contact_weapon()
                        && weapon.is_within_attack_range_for_objects(
                            &owner_guard,
                            Some(&victim_guard),
                            None,
                        )
                    {
                        return Ok(StateReturnType::Success);
                    }
                    if self.stop_if_in_range
                        && weapon.is_within_attack_range_for_objects(
                            &owner_guard,
                            Some(&victim_guard),
                            None,
                        )
                        && !(doing_ground_movement
                            && !victim_guard.is_significantly_above_terrain()
                            && attack_view_blocked(
                                &owner_guard,
                                Some(&victim_guard),
                                victim_guard.get_position(),
                            ))
                    {
                        return Ok(StateReturnType::Success);
                    }
                }
            }

            if !self.compute_path()? {
                return Ok(StateReturnType::Success);
            }
            return Ok(StateReturnType::Continue);
        }

        {
            let owner_guard = owner
                .lock()
                .map_err(|_| "attack approach owner lock poisoned".to_string())?;
            if self.stop_if_in_range {
                if let Some((weapon, _slot)) = owner_guard.get_current_weapon() {
                    if weapon.is_within_attack_range_for_objects(
                        &owner_guard,
                        None,
                        Some(&self.base.goal_position),
                    ) && !(doing_ground_movement
                        && attack_view_blocked(&owner_guard, None, &self.base.goal_position))
                    {
                        return Ok(StateReturnType::Success);
                    }
                }
            }
        }

        if !self.compute_path()? {
            return Ok(StateReturnType::Failure);
        }
        Ok(StateReturnType::Continue)
    }
}

impl StateImplementation for AIAttackApproachTargetState {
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
        let prepared = match self.update_internal(ai.is_doing_ground_movement()) {
            Ok(code) => code,
            Err(_) => return StateReturnType::Failure,
        };
        if prepared != StateReturnType::Continue {
            return prepared;
        }
        let mut code = self.base.update_with_ai(ai);
        if self.follow && self.attacking_object {
            let keep_following = self
                .base
                .base
                .get_machine_owner()
                .and_then(|owner| {
                    owner
                        .read()
                        .ok()
                        .map(|owner_guard| !owner_guard.is_kind_of(KindOf::Immobile))
                })
                .unwrap_or(false)
                && self
                    .base
                    .base
                    .get_machine_goal_object_id()
                    .and_then(|id| {
                        crate::helpers::TheGameLogic::find_object_by_id(id)
                            .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
                    })
                    .and_then(|victim| {
                        victim
                            .read()
                            .ok()
                            .map(|victim_guard| !victim_guard.is_kind_of(KindOf::Immobile))
                    })
                    .unwrap_or(false);
            if keep_following {
                if code != StateReturnType::Continue {
                    self.is_initial_approach = false;
                }
                code = StateReturnType::Continue;
            }
        }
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

impl AIAttackApproachTargetState {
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
            .ok_or_else(|| "attack approach missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack approach owner lock poisoned".to_string())?;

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
            .unwrap_or(false)
        {
            return Ok(StateReturnType::Success);
        }

        self.prev_victim_pos = Coord3D::new(0.0, 0.0, 0.0);
        self.approach_timestamp = 0u32.wrapping_sub(ATTACK_MIN_RECOMPUTE_TIME);

        if let Some(victim) =
            AttackGoal::resolve(self.base.base.get_machine_goal_object_id(), target)
        {
            let victim = victim.read("attack approach victim lock poisoned")?;
            let Some((weapon, _slot)) = owner_guard.get_current_weapon() else {
                return Ok(StateReturnType::Failure);
            };
            if weapon.is_within_attack_range_for_objects(&owner_guard, Some(&victim), None)
                && !attack_view_blocked(
                    &owner_guard,
                    Some(&victim),
                    victim.get_position(),
                )
            {
                return Ok(StateReturnType::Success);
            }

            if parent_state.or(owner_guard.ai_fire_state_id) != Some(AIStateType::GuardRetaliate as u32) {
                let is_human = owner_guard
                    .with_controlling_player(|player_guard| {
                        player_guard.get_player_type() == PlayerType::Human
                    })
                    .unwrap_or(false);
                if is_human
                    && owner_guard.ai_fire_last_command_source == CommandSourceType::FromAi
                    && !weapon.is_contact_weapon()
                {
                    return Ok(StateReturnType::Failure);
                }

                let is_computer = owner_guard
                    .with_controlling_player(|player_guard| {
                        player_guard.get_player_type() == PlayerType::Computer
                    })
                    .unwrap_or(false);
                if is_computer
                    && parent_state.or(owner_guard.ai_fire_state_id) != Some(AIStateType::Hunt as u32)
                    && victim.is_kind_of(KindOf::Aircraft)
                    && victim.is_airborne_target()
                {
                    return Ok(StateReturnType::Failure);
                }
            }

            if attack_can_pursue(&owner_guard, weapon, &victim) {
                return Ok(StateReturnType::Success);
            }
        } else {
            owner_guard.ai_pending_destroy_path = true;
        }

        let turret = owner_guard.ai_fire_which_turret;
        if turret != TurretType::Invalid {
            if self.attacking_object {
                if let Some(victim_id) = self.base.base.get_machine_goal_object_id() {
                    owner_guard.ai_pending_turret_objects.push((
                        turret,
                        Some(victim_id),
                        self.force_attacking,
                    ));
                }
            } else if let Some(goal_position) = self.base.base.get_machine_goal_position() {
                owner_guard
                    .ai_pending_turret_positions
                    .push((turret, goal_position));
            }
        }
        drop(owner_guard);

        if !self.compute_path_to_target(target)? {
            return Ok(StateReturnType::Failure);
        }

        self.base.set_adjusts_destination(false);
        let ret = match ai {
            Some(ai) => self.base.cpp_on_enter_with_ai(ai),
            None => self.base.cpp_on_enter(),
        };
        self.base.set_adjusts_destination(true);
        ret
    }
}

impl CppState for AIAttackApproachTargetState {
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
            attack_entry::approach_enter(self, ai)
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
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let mut code = self.update_internal(true)?;
        if code == StateReturnType::Continue {
            code = self.base.cpp_on_update()?;
        }

        if self.follow && self.attacking_object {
            let owner = self
                .base
                .base
                .get_machine_owner()
                .ok_or_else(|| "attack approach missing owner".to_string())?;
            let keep_following = if let Ok(owner_guard) = owner.read() {
                if let Some(victim) = self.base.base.get_machine_goal_object_id().and_then(|id| {
                    crate::helpers::TheGameLogic::find_object_by_id(id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
                }) {
                    if let Ok(victim_guard) = victim.read() {
                        !owner_guard.is_kind_of(KindOf::Immobile)
                            && !victim_guard.is_kind_of(KindOf::Immobile)
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            };

            if keep_following {
                if code != StateReturnType::Continue {
                    self.is_initial_approach = false;
                }
                code = StateReturnType::Continue;
            }
        }

        if self.is_initial_approach {
            let owner = self
                .base
                .base
                .get_machine_owner()
                .ok_or_else(|| "attack approach missing owner".to_string())?;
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
            attack_entry::approach_exit(self, exit, ai)
        } else {
            self.cpp_on_exit(exit)
        }
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)?;

        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.lock() {
                if owner_guard.ai_fire_ground_movement {
                    let dx = self.base.goal_position.x - owner_guard.get_position().x;
                    let dy = self.base.goal_position.y - owner_guard.get_position().y;
                    if dx * dx + dy * dy < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F * 0.125 {
                        let _ = owner_guard.set_position(&self.base.goal_position);
                    }
                }
                owner_guard.ai_pending_clear_ignore = true;
            }
        }

        self.is_initial_approach = false;
        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        true
    }
}
