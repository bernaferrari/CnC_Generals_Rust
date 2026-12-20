use super::*;

/// Move out of the way state
/// Matches C++ AIMoveOutOfTheWayState from AIStates.cpp lines 2125-2168.
#[derive(Debug)]
pub struct AIMoveOutOfTheWayState {
    pub(crate) base: AIMoveToState,
    live_stuck: Option<bool>,
    /// Set when `base.goal_position` should be copied onto the machine.
    goal_dirty: bool,
}

impl AIMoveOutOfTheWayState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIMoveOutOfTheWay".to_string();
        Self {
            base,
            live_stuck: None,
            goal_dirty: false,
        }
    }
}

impl StateImplementation for AIMoveOutOfTheWayState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.bind_goal_object_id(id);
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.bind_goal_position(pos);
    }

    fn take_published_goal(&mut self) -> Option<(Coord3D, bool)> {
        if !self.goal_dirty {
            return None;
        }
        self.goal_dirty = false;
        // Path destination only. Do not publish the pre-enter machine goal.
        Some((self.base.goal_position, false))
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
    ) -> StateReturnType {
        let Some(goal) = ai.get_path_destination() else {
            return StateReturnType::Failure;
        };
        self.base.goal_position = goal;
        self.goal_dirty = true;
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.write() {
                owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
            }
            if let Ok(owner_guard) = owner.read() {
                return self
                    .base
                    .start_from_borrowed_ai(ai, &owner_guard)
                    .map(|_| StateReturnType::Continue)
                    .unwrap_or(StateReturnType::Failure);
            }
        }
        StateReturnType::Failure
    }

    fn update(&mut self) -> StateReturnType {
        self.cpp_on_update().unwrap_or(StateReturnType::Failure)
    }

    fn update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> StateReturnType {
        let stuck = ai.is_blocked_and_stuck();
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.write() {
                if owner_guard.is_effectively_dead() {
                    return StateReturnType::Success;
                }
                if stuck {
                    owner_guard.ai_pending_path_through_units = Some(true);
                }
            }
        }
        self.base.update_with_ai(ai)
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }
}

impl CppState for AIMoveOutOfTheWayState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.move_aside_enter(None)
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.move_aside_enter(Some(ai))
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        self.move_aside_update(None)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.move_aside_update(Some(ai))
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<(), String> {
        // Generic temporary entry can fail before MoveOut's native path exists.
        // Its own C++ exit still destroys path, unlike base MoveTo's exit.
        self.base.cpp_on_exit_with_ai(exit, ai)?;
        ai.destroy_path();
        ai.set_can_path_through_units(false)
            .map_err(|e| e.to_string())?;
        ai.clear_move_out_of_way();
        Ok(())
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)?;
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.write() {
                owner_guard.ai_pending_destroy_path = true;
                owner_guard.ai_pending_path_through_units = Some(false);
                owner_guard.ai_pending_clear_move_out = true;
            }
        }
        Ok(())
    }
}

impl AIMoveOutOfTheWayState {
    fn move_aside_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.base.set_adjusts_destination(true);
        let has_ai = borrowed.is_some();
        let goal = if let Some(ai) = borrowed.as_mut() {
            ai.get_path_destination()
                .ok_or_else(|| "move out of the way missing path destination".to_string())?
        } else {
            let owner = self
                .base
                .base
                .get_machine_owner()
                .ok_or_else(|| "move out of the way missing owner".to_string())?;
            let owner_guard = owner
                .read()
                .map_err(|_| "move out of the way owner lock poisoned".to_string())?;
            let ai = owner_guard
                .get_ai_update_interface()
                .ok_or_else(|| "move out of the way missing AiStateRuntime".to_string())?;
            let ai_guard = ai
                .lock()
                .map_err(|_| "move out of the way AI lock poisoned".to_string())?;
            ai_guard
                .get_path_destination()
                .ok_or_else(|| "move out of the way missing path destination".to_string())?
        };
        // Machine is already locked on the update that entered this state.
        // Parent enter reads the copied goal while that lock is held.
        self.base.goal_position = goal;
        self.base.base.goal_position_copied = Some(goal);
        self.goal_dirty = true;
        let status = if has_ai {
            self.base.cpp_on_enter_with_ai(borrowed.expect("has_ai"))
        } else {
            self.base.cpp_on_enter()
        };
        // enter_move copies the still-unchanged machine goal. Publish the
        // path destination, not that origin.
        self.base.goal_position = goal;
        self.goal_dirty = true;
        status
    }

    fn move_aside_update(
        &mut self,
        borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let live_stuck = self.live_stuck.take();
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "move out of the way missing owner".to_string())?;
        if let Ok(mut owner_guard) = owner.write() {
            if owner_guard.is_effectively_dead() {
                return Ok(StateReturnType::Success);
            }
            if live_stuck.unwrap_or(owner_guard.ai_fire_blocked_and_stuck) {
                owner_guard.ai_pending_path_through_units = Some(true);
            }
        }
        if let Some(ai) = borrowed {
            self.base.cpp_on_update_with_ai(ai)
        } else {
            self.base.cpp_on_update()
        }
    }
}

/// Move and tighten state
/// Matches C++ AIMoveAndTightenState from AIStates.cpp lines 2181-2250.
#[derive(Debug)]
pub struct AIMoveAndTightenState {
    pub(crate) base: AIMoveToState,
    pub(crate) ok_to_repath_times: i32,
    pub(crate) check_for_path: bool,
}

impl AIMoveAndTightenState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIMoveAndTighten".to_string();
        Self {
            base,
            ok_to_repath_times: 1,
            check_for_path: true,
        }
    }
}

impl StateImplementation for AIMoveAndTightenState {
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
        self.base.set_adjusts_destination(false);
        self.ok_to_repath_times = 1;
        self.check_for_path = true;
        self.base.set_repath_limit(1, true);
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
        if self.check_for_path && !ai.is_waiting_for_path() && ai.get_path_destination().is_some() {
            self.base.set_adjusts_destination(true);
            self.check_for_path = false;
            if let Some(owner) = self.base.base.get_machine_owner() {
                if let Ok(owner_guard) = owner.read() {
                    let _ = self.base.start_from_borrowed_ai(ai, &owner_guard);
                }
            }
        }
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        if !ai.is_waiting_for_path()
            && ai.get_locomotor_distance_to_goal(self.base.base.get_machine_goal_position())
                <= close_enough
        {
            if let Some(owner) = self.base.base.get_machine_owner() {
                if let Ok(mut owner_guard) = owner.write() {
                    owner_guard.clear_model_condition_state(ModelConditionFlags::MOVING);
                }
            }
            return StateReturnType::Success;
        }
        StateReturnType::Continue
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl CppState for AIMoveAndTightenState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.base.set_adjusts_destination(false);
        self.ok_to_repath_times = 1;
        self.check_for_path = true;
        self.base.set_repath_limit(1, true);
        self.base.cpp_on_enter()
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        if self.check_for_path {
            if let Some(owner) = self.base.base.get_machine_owner() {
                if let Ok(owner_guard) = owner.read() {
                    if owner_guard.ai_fire_has_path_destination
                        && !owner_guard.ai_fire_waiting_for_path
                    {
                        self.base.set_adjusts_destination(true);
                        self.check_for_path = false;
                    }
                }
            }
        }

        self.base.cpp_on_update()
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)
    }
}
