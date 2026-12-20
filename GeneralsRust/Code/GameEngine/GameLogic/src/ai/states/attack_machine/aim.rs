use super::conditions::{AttackGoal, attack_range_for_borrowed_owner};
use super::*;

#[derive(Debug)]
pub struct AIAttackAimAtTargetState {
    pub(crate) base: State,
    pub(crate) attacking_object: Bool,
    pub(crate) force_attacking: Bool,
    pub(crate) can_turn_in_place: Bool,
    pub(crate) set_locomotor: Bool,
}

impl AIAttackAimAtTargetState {
    pub fn new(machine: &StateMachine, attacking_object: Bool, force_attacking: Bool) -> Self {
        Self {
            base: State::new(machine, "AIAttackAimAtTarget"),
            attacking_object,
            force_attacking,
            can_turn_in_place: false,
            set_locomotor: false,
        }
    }
}

impl StateImplementation for AIAttackAimAtTargetState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.goal_object_id = id;
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.goal_position_copied = Some(pos);
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl AIAttackAimAtTargetState {
    fn enter_with_target(
        &mut self,
        attacker: Option<crate::modules::AiCommandTarget<'_>>,
    ) -> Result<StateReturnType, String> {
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack aim missing owner".to_string())?;
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack aim owner lock poisoned".to_string())?;
        let weapon = owner_guard
            .get_current_weapon()
            .map(|(weapon, _slot)| weapon)
            .ok_or_else(|| "attack aim missing weapon".to_string())?;

        let target_pos = self.base.get_machine_goal_position();
        let mut in_range = false;
        let mut preventing = false;
        self.set_locomotor = false;

        self.can_turn_in_place = owner_guard.ai_fire_can_turn_in_place;

        let mut used_contain = false;
        if let Some(container_id) = owner_guard.get_contained_by() {
            if let Some(container) = TheGameLogic::find_object_by_id(container_id) {
                if let Ok(container_guard) = container.read() {
                    if let Some(contain) = container_guard.get_contain() {
                        if let Ok(mut contain_guard) = contain.lock() {
                            if contain_guard.is_enclosing_container_for(&*owner_guard) {
                                used_contain = true;
                                let goal = self.base.get_machine_goal_object_id().and_then(|id| {
                                    crate::helpers::TheGameLogic::find_object_by_id(id).or_else(
                                        || crate::object::registry::OBJECT_REGISTRY.get_object(id),
                                    )
                                });
                                if let Some(target) = goal {
                                    in_range = contain_guard.attempt_best_fire_point_position(
                                        owner.read().map(|g| g.get_id()).unwrap_or(0),
                                        weapon,
                                        target.read().map(|g| g.get_id()).unwrap_or(0),
                                    );
                                } else if let Some(pos) = target_pos {
                                    in_range = contain_guard
                                        .attempt_best_fire_point_position_coord(
                                            owner.read().map(|g| g.get_id()).unwrap_or(0),
                                            weapon,
                                            &pos,
                                        );
                                }
                            }
                        }
                    }
                }
            }
        }

        if self.attacking_object {
            let target_id = self
                .base
                .get_machine_goal_object_id()
                .ok_or_else(|| "attack aim missing target".to_string())?;
            let target =
                AttackGoal::resolve(Some(target_id), attacker.map(|target| target.object))
                    .ok_or("attack aim missing target")?;
            let target = target.read("attack aim target lock poisoned")?;
            if !used_contain {
                in_range = weapon.is_within_attack_range_for_objects(
                    &owner_guard,
                    Some(&target),
                    None,
                );
            }
            let lent_base_targeter = attacker.is_some_and(|attacker| {
                attacker.base_targeter.is_some() && std::ptr::eq(attacker.object, &*target)
            });
            if !lent_base_targeter
                && let Some(ai) = target.get_ai_update_interface()
            {
                if let Ok(mut ai_guard) = ai.lock() {
                    ai_guard.add_targeter(owner_guard.get_id(), true);
                    preventing = ai_guard.is_temporarily_preventing_aim_success();
                }
            }

            if owner_guard.ai_fire_turrets_linked {
                for turret in [TurretType::Primary, TurretType::Secondary] {
                    owner_guard.ai_pending_turret_objects.push((
                        turret,
                        Some(target_id),
                        self.force_attacking,
                    ));
                }
            } else {
                let turret = owner_guard.ai_fire_which_turret;
                if turret != TurretType::Invalid {
                    owner_guard.ai_pending_turret_objects.push((
                        turret,
                        Some(target_id),
                        self.force_attacking,
                    ));
                } else if weapon.is_contact_weapon() && in_range && !preventing {
                    return Ok(StateReturnType::Success);
                }
            }
        } else if let Some(pos) = target_pos {
            if !used_contain {
                let goal_id = self.base.get_machine_goal_object_id().and_then(|id| {
                    crate::helpers::TheGameLogic::find_object_by_id(id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
                        .and_then(|target| target.read().ok().map(|guard| guard.get_id()))
                });
                in_range = if let Some(goal_id) = goal_id {
                    let target = TheGameLogic::find_object_by_id(goal_id)
                        .ok_or_else(|| "attack aim missing target".to_string())?;
                    let target = target
                        .read()
                        .map_err(|_| "attack aim target lock poisoned".to_string())?;
                    weapon.is_within_attack_range_for_objects(&owner_guard, Some(&target), None)
                } else {
                    weapon.is_within_attack_range_for_objects(&owner_guard, None, Some(&pos))
                };
            }
            if let Some(target) = self.base.get_machine_goal_object_id().and_then(|id| {
                crate::helpers::TheGameLogic::find_object_by_id(id)
                    .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
            }) {
                if let Ok(target_guard) = target.read() {
                    if let Some(ai) = target_guard.get_ai_update_interface() {
                        if let Ok(mut ai_guard) = ai.lock() {
                            ai_guard.add_targeter(owner_guard.get_id(), true);
                            preventing = ai_guard.is_temporarily_preventing_aim_success();
                        }
                    }
                }
                if owner_guard.ai_fire_turrets_linked {
                    for turret in [TurretType::Primary, TurretType::Secondary] {
                        owner_guard.ai_pending_turret_positions.push((turret, pos));
                    }
                } else {
                    let turret = owner_guard.ai_fire_which_turret;
                    if turret != TurretType::Invalid {
                        owner_guard.ai_pending_turret_positions.push((turret, pos));
                    } else if weapon.is_contact_weapon() && in_range && !preventing {
                        return Ok(StateReturnType::Success);
                    }
                }
            } else {
                return Ok(StateReturnType::Failure);
            }
        }

        owner_guard.set_status(ObjectStatusMaskType::IS_AIMING_WEAPON, true);
        Ok(StateReturnType::Continue)
    }
}

impl CppState for AIAttackAimAtTargetState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            attack_entry::aim_enter(self, ai)
        } else {
            self.enter_with_target(ai.borrowed_command_target())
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

        let owner = self
            .base
            .get_machine_owner()
            .ok_or_else(|| "attack aim missing owner".to_string())?;

        let mut owner_guard = owner
            .lock()
            .map_err(|_| "attack aim owner lock poisoned".to_string())?;

        if !owner_guard.has_any_weapon() {
            return Ok(StateReturnType::Failure);
        }

        let target_pos = if self.attacking_object {
            let target_id = self
                .base
                .get_machine_goal_object_id()
                .ok_or_else(|| "attack aim missing target".to_string())?;
            let target = crate::helpers::TheGameLogic::find_object_by_id(target_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(target_id))
                .ok_or_else(|| "attack aim missing target".to_string())?;
            let target_guard = target
                .lock()
                .map_err(|_| "attack aim target lock poisoned".to_string())?;
            if target_guard.is_effectively_dead() {
                return Ok(StateReturnType::Failure);
            }
            let turret = owner_guard.ai_fire_which_turret;
            if turret != TurretType::Invalid {
                owner_guard.ai_pending_turret_objects.push((
                    turret,
                    Some(target_id),
                    self.force_attacking,
                ));
                let turn_rate = if turret == TurretType::Primary {
                    owner_guard.ai_fire_primary_turn_rate
                } else {
                    owner_guard.ai_fire_secondary_turn_rate
                };
                if turn_rate != 0.0 {
                    return Ok(StateReturnType::Continue);
                }
            }
            *target_guard.get_position()
        } else if let Some(pos) = self.base.get_machine_goal_position() {
            let turret = owner_guard.ai_fire_which_turret;
            if turret != TurretType::Invalid {
                owner_guard.ai_pending_turret_positions.push((turret, pos));
                let turn_rate = if turret == TurretType::Primary {
                    owner_guard.ai_fire_primary_turn_rate
                } else {
                    owner_guard.ai_fire_secondary_turn_rate
                };
                if turn_rate != 0.0 {
                    return Ok(StateReturnType::Continue);
                }
            }
            pos
        } else {
            return Ok(StateReturnType::Failure);
        };

        let owner_pos = *owner_guard.get_position();
        let owner_angle = owner_guard.get_orientation();
        let dx = target_pos.x - owner_pos.x;
        let dy = target_pos.y - owner_pos.y;
        // C++ getRelativeAngle2D returns 0 when the target is on the unit.
        let rel_angle = if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            normalize_angle(dy.atan2(dx) - owner_angle)
        };

        const REL_THRESH: Real = 0.035;
        // C++ uses 0, then raises it to REL_THRESH, when there is no current weapon.
        let aim_delta = owner_guard
            .get_current_weapon()
            .map(|(weapon, _slot)| weapon.get_template().aim_delta)
            .unwrap_or(0.0)
            .max(REL_THRESH);

        if self.can_turn_in_place {
            if rel_angle.abs() > aim_delta {
                owner_guard.ai_pending_goal_orientation = Some(owner_angle + rel_angle);
                self.set_locomotor = true;
            }
        } else {
            owner_guard.ai_pending_goal_position = Some(target_pos);
        }

        if rel_angle.abs() < aim_delta {
            // C++ uses getMachineGoalObject even when this is not an object attack.
            if let Some(target) = self.base.get_machine_goal_object_id().and_then(|id| {
                crate::helpers::TheGameLogic::find_object_by_id(id)
                    .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
            }) {
                if let Ok(target_guard) = target.lock() {
                    if let Some(ai) = target_guard.get_ai_update_interface() {
                        if let Ok(mut ai_guard) = ai.lock() {
                            ai_guard.add_targeter(owner_guard.get_id(), true);
                            if ai_guard.is_temporarily_preventing_aim_success() {
                                return Ok(StateReturnType::Continue);
                            }
                        }
                    }
                }
            }
            return Ok(StateReturnType::Success);
        }

        if owner_guard.is_disabled_by_type(DisabledType::Held) {
            let target_id = if self.attacking_object {
                self.base.get_machine_goal_object_id().and_then(|id| {
                    crate::helpers::TheGameLogic::find_object_by_id(id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id))
                        .and_then(|target| {
                            target.read().ok().map(|target_guard| target_guard.get_id())
                        })
                })
            } else {
                None
            };
            let in_range = owner_guard
                .get_current_weapon()
                .is_some_and(|(weapon, _slot)| {
                    if self.attacking_object {
                        target_id.is_some_and(|id| {
                            attack_range_for_borrowed_owner(weapon, &owner_guard, id)
                        })
                    } else {
                        weapon.is_within_attack_range_for_objects(
                            &owner_guard,
                            None,
                            Some(&target_pos),
                        )
                    }
                });
            if !in_range {
                return Ok(StateReturnType::Failure);
            }
        }

        Ok(StateReturnType::Continue)
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<(), String> {
        if ai.world().is_some() {
            attack_entry::aim_exit(self, exit, ai)
        } else {
            self.cpp_on_exit(exit)
        }
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut guard) = owner.lock() {
                guard.set_status(ObjectStatusMaskType::IS_AIMING_WEAPON, false);
                if self.can_turn_in_place && self.set_locomotor {
                    guard.ai_pending_goal_none = true;
                }
            }
        }
        Ok(())
    }

    fn cpp_is_attack(&self) -> bool {
        true
    }
}
