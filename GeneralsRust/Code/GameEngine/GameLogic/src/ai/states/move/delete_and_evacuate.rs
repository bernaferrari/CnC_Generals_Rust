use super::*;

/// Move and delete state - move to a position then destroy self.
#[derive(Debug)]
pub struct AIMoveAndDeleteState {
    pub(crate) base: AIMoveToState,
    pub(crate) append_goal_position: bool,
}

impl AIMoveAndDeleteState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIMoveAndDelete".to_string();
        Self {
            base,
            append_goal_position: false,
        }
    }

    /// C++ `AIMoveAndDeleteState::update` (`AIStates.cpp:3721-3733`):
    /// enable invalid-position movement every frame and append `m_goalPosition`
    /// at ground height once the path has been generated.
    fn prepare_off_map_leg(&mut self, ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime) {
        let _ = ai.set_allow_invalid_position(true);
        if self.append_goal_position && !ai.is_waiting_for_path() && ai.get_path().is_some() {
            if let Some(world) = ai.world() {
                self.base.goal_position.z = world.terrain_layer_height(
                    self.base.goal_position.x,
                    self.base.goal_position.y,
                    crate::common::PathfindLayerEnum::Ground,
                );
            } else if let Ok(terrain) = get_terrain_logic().read() {
                self.base.goal_position.z = terrain.get_ground_height(
                    self.base.goal_position.x,
                    self.base.goal_position.y,
                    None,
                );
            }
            let _ = ai.append_goal_position_to_path(&self.base.goal_position);
            self.append_goal_position = false;
        }
    }
}

impl StateImplementation for AIMoveAndDeleteState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.bind_goal_position(pos);
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        goal_id: crate::common::ObjectID,
        goal_pos: Coord3D,
    ) -> StateReturnType {
        // C++ AIStates.cpp:3700, 3707 — disable destination adjustment and
        // append the off-map goal position once the path is available.
        self.base.set_adjusts_destination(false);
        self.append_goal_position = true;
        if goal_id != crate::common::INVALID_ID {
            if let Some(goal_obj) = crate::helpers::TheGameLogic::find_object_by_id(goal_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(goal_id))
            {
                if let Ok(goal_guard) = goal_obj.read() {
                    self.base.goal_position = *goal_guard.get_position();
                } else {
                    self.base.goal_position = goal_pos;
                }
            } else {
                self.base.goal_position = goal_pos;
            }
        } else {
            self.base.goal_position = goal_pos;
        }
        let Some(owner) = self.base.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        if let Ok(mut owner_guard) = owner.write() {
            if owner_guard.test_status(ObjectStatusTypes::Immobile) {
                return StateReturnType::Failure;
            }
            owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
        }
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        self.base
            .start_from_borrowed_ai(ai, &owner_guard)
            .map(|_| StateReturnType::Continue)
            .unwrap_or(StateReturnType::Failure)
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        let Some(owner) = self.base.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if owner_guard.is_effectively_dead() {
            return StateReturnType::Failure;
        }
        let owner_id = owner_guard.get_id();
        drop(owner_guard);
        self.prepare_off_map_leg(ai);
        let status = self.base.update_with_ai(ai);
        if status != StateReturnType::Continue {
            let _ = TheGameLogic::destroy_object_by_id(owner_id);
        }
        status
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl CppState for AIMoveAndDeleteState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_locks_machine(&self) -> bool {
        true
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        // C++ AIStates.cpp:3700, 3707
        self.base.set_adjusts_destination(false);
        self.append_goal_position = true;
        self.base.cpp_on_enter()
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        // C++ AIStates.cpp:3700, 3707
        self.base.set_adjusts_destination(false);
        self.append_goal_position = true;
        self.base.cpp_on_enter_with_ai(ai)
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "move+delete missing owner".to_string())?;
        let (owner_id, ai_arc) = {
            let owner_guard = owner
                .read()
                .map_err(|_| "move+delete owner lock poisoned".to_string())?;
            if owner_guard.is_effectively_dead() {
                return Ok(StateReturnType::Failure);
            }
            (owner_guard.get_id(), owner_guard.get_ai_update_interface())
        };
        if let Some(ai_arc) = ai_arc {
            if let Ok(mut ai_guard) = ai_arc.lock() {
                let mut adapter =
                    crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *ai_guard);
                self.prepare_off_map_leg(&mut adapter);
            }
        }
        let status = self.base.cpp_on_update()?;
        if status != StateReturnType::Continue {
            let _ = TheGameLogic::destroy_object_by_id(owner_id);
        }
        Ok(status)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "move+delete missing owner".to_string())?;
        let owner_id = {
            let owner_guard = owner
                .read()
                .map_err(|_| "move+delete owner lock poisoned".to_string())?;
            if owner_guard.is_effectively_dead() {
                return Ok(StateReturnType::Failure);
            }
            owner_guard.get_id()
        };
        self.prepare_off_map_leg(ai);
        let status = self.base.cpp_on_update_with_ai(ai)?;
        if status != StateReturnType::Continue {
            let _ = TheGameLogic::destroy_object_by_id(owner_id);
        }
        Ok(status)
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)
    }
}

/// Move and evacuate state - move to a position then evacuate transport.
#[derive(Debug)]
pub struct AIMoveAndEvacuateState {
    pub(crate) base: AIMoveToState,
    pub(crate) origin: Coord3D,
}

impl AIMoveAndEvacuateState {
    pub fn new(machine: &StateMachine, name: &str) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = name.to_string();
        Self {
            base,
            origin: Coord3D::new(0.0, 0.0, 0.0),
        }
    }
}

impl StateImplementation for AIMoveAndEvacuateState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.bind_goal_position(pos);
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        goal_id: crate::common::ObjectID,
        goal_pos: Coord3D,
    ) -> StateReturnType {
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(owner_guard) = owner.read() {
                self.origin = *owner_guard.get_position();
            }
        }
        self.base.set_adjusts_destination(true);
        if goal_id != crate::common::INVALID_ID {
            if let Some(goal_obj) = crate::helpers::TheGameLogic::find_object_by_id(goal_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(goal_id))
            {
                if let Ok(goal_guard) = goal_obj.read() {
                    self.base.goal_position = *goal_guard.get_position();
                } else {
                    self.base.goal_position = goal_pos;
                }
            } else {
                self.base.goal_position = goal_pos;
            }
        } else {
            self.base.goal_position = goal_pos;
        }
        let Some(owner) = self.base.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        if let Ok(mut owner_guard) = owner.write() {
            if owner_guard.test_status(ObjectStatusTypes::Immobile) {
                return StateReturnType::Failure;
            }
            owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
        }
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        self.base
            .start_from_borrowed_ai(ai, &owner_guard)
            .map(|_| StateReturnType::Continue)
            .unwrap_or(StateReturnType::Failure)
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        let Some(owner) = self.base.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        if owner_guard.is_effectively_dead() {
            return StateReturnType::Failure;
        }
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        if ai.is_waiting_for_path()
            || ai.get_locomotor_distance_to_goal(self.base.base.get_machine_goal_position())
                > close_enough
        {
            return StateReturnType::Continue;
        }
        drop(owner_guard);
        if let Ok(mut owner_guard) = owner.write() {
            owner_guard.ai_pending_evacuate = true;
            if let Some(team) = owner_guard.get_team() {
                if let Ok(mut team_guard) = team.write() {
                    team_guard.set_active();
                }
            }
        }
        StateReturnType::Success
    }

    fn on_exit_with_ai(
        &mut self,
        status: StateExitType,
        _ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) {
        let _ = self.base.cpp_on_exit(status);
    }

    fn locks_machine(&self) -> bool {
        true
    }

    fn exit_restore_goal(&self) -> Option<Coord3D> {
        Some(self.origin)
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl CppState for AIMoveAndEvacuateState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn cpp_locks_machine(&self) -> bool {
        true
    }

    fn cpp_exit_restore_goal(&self) -> Option<Coord3D> {
        Some(self.origin)
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "move+evacuate missing machine owner".to_string())?;
        if let Ok(owner_guard) = owner.read() {
            self.origin = *owner_guard.get_position();
        }

        self.base.set_adjusts_destination(true);
        self.base.cpp_on_enter()
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        let status = self.base.cpp_on_update()?;
        if status != StateReturnType::Continue {
            let owner = self
                .base
                .base
                .get_machine_owner()
                .ok_or_else(|| "move+evacuate missing machine owner".to_string())?;
            if let Ok(mut owner_guard) = owner.write() {
                if owner_guard.is_effectively_dead() {
                    return Ok(StateReturnType::Failure);
                }
                owner_guard.ai_pending_evacuate = true;
                if let Some(team) = owner_guard.get_team() {
                    if let Ok(mut team_guard) = team.write() {
                        team_guard.set_active();
                    }
                }
            };
        }
        Ok(status)
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        Ok(())
    }
}
