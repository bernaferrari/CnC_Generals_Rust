use super::*;

/// Wander around a point
/// Matches C++ AIWanderInPlaceState from AIStates.cpp lines 4617-4714.
#[derive(Debug)]
pub struct AIWanderInPlaceState {
    pub(crate) base: AIMoveToState,
    pub(crate) continuation: WanderInPlace,
    pub(crate) goal_dirty: bool,
}

impl AIWanderInPlaceState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIWanderInPlace".to_string();
        base.is_move_to = false;
        Self {
            base,
            continuation: WanderInPlace::default(),
            goal_dirty: false,
        }
    }

    pub(crate) fn choose_new_goal(&mut self, ai: &dyn AiStateRuntime) {
        let mut radius = None;
        ai.with_cur_locomotor(&mut |loco| radius = Some(loco.template.wander_about_point_radius));
        let offset = sample_wander_in_place_offset(radius, get_game_logic_random_value);
        self.continuation.hop = self.continuation.origin;
        self.continuation.hop.x += offset.x;
        self.continuation.hop.y += offset.y;
        self.goal_dirty = true;
    }
}

impl StateImplementation for AIWanderInPlaceState {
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
        Some((self.continuation.hop, false))
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
    ) -> StateReturnType {
        let owner = match self.base.base.get_machine_owner() {
            Some(owner) => owner,
            None => return StateReturnType::Failure,
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        self.continuation.origin = *owner_guard.get_position();
        let _ = ai.choose_locomotor_set(LocomotorSetType::Wander);
        self.choose_new_goal(ai);
        self.continuation.timer = 0;
        self.continuation.wait_frames = repulsor_scan_interval(owner_guard.get_id());
        self.base.goal_position = self.continuation.hop;
        drop(owner_guard);
        if let Ok(mut owner_guard) = owner.write() {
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
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        let arrived = !ai.is_waiting_for_path()
            && ai.get_locomotor_distance_to_goal(self.base.base.get_machine_goal_position())
                <= close_enough;
        if self.continuation.tick_repulsor_timer(owner_guard.is_kind_of(KindOf::CanBeRepulsed)) {
            let ai_store = the_ai();
            let enemy_id = ai_store
                .read()
                .ok()
                .and_then(|store| {
                    store
                        .find_closest_repulsor(
                            owner_guard.get_id(),
                            owner_guard.get_vision_range(),
                        )
                        .ok()
                })
                .flatten();
            if enemy_id.is_some() {
                return StateReturnType::Failure;
            }
        }
        if arrived {
            drop(owner_guard);
            if let Ok(mut owner_guard) = owner.write() {
                owner_guard.clear_model_condition_state(ModelConditionFlags::MOVING);
                owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
            }
            self.choose_new_goal(ai);
            self.base.goal_position = self.continuation.hop;
            let Ok(owner_guard) = owner.read() else {
                return StateReturnType::Failure;
            };
            return self
                .base
                .start_from_borrowed_ai(ai, &owner_guard)
                .map(|_| StateReturnType::Continue)
                .unwrap_or(StateReturnType::Failure);
        }
        StateReturnType::Continue
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl CppState for AIWanderInPlaceState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.wander_in_place_enter(None)
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            self.enter_receiving_wander(ai)
        } else {
            self.wander_in_place_enter(Some(ai))
        }
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        self.wander_in_place_update(None)
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            self.update_receiving_wander(ai)
        } else {
            self.wander_in_place_update(Some(ai))
        }
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        exit: StateExitType,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<(), String> {
        if ai.world().is_some() {
            self.base.cpp_on_exit_with_ai(exit, ai)
        } else {
            self.cpp_on_exit(exit)
        }
    }
}

impl AIWanderInPlaceState {
    fn enter_receiving_wander(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        let owner = self.base.base.get_machine_owner().ok_or("wander owner missing")?;
        {
            let object = owner.read().map_err(|_| "wander owner poisoned")?;
            self.continuation.origin = *object.get_position();
            self.continuation.wait_frames = repulsor_scan_interval(object.get_id());
        }
        self.continuation.timer = 0;
        ai.choose_locomotor_set(LocomotorSetType::Wander)
            .map_err(|error| error.to_string())?;
        self.queue_receiving_wander_segment(ai)
    }

    fn queue_receiving_wander_segment(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        let mut radius = None;
        ai.with_cur_locomotor(&mut |loco| radius = Some(loco.template.wander_about_point_radius));
        let world = ai.world_mut().ok_or("receiving wander services missing")?;
        let offset = try_sample_wander_in_place_offset(radius, |min, max| {
            world.mood_random_offset(min, max)
        })?;
        self.continuation.hop = self.continuation.origin + Coord3D::new(offset.x, offset.y, 0.0);
        self.base.enter_authored_segment(ai, self.continuation.hop)
    }

    fn update_receiving_wander(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.base.base.goal_position_copied = Some(self.continuation.hop);
        let status = self.base.cpp_on_update_with_ai(ai)?;
        let owner = self.base.base.get_machine_owner().ok_or("wander owner missing")?;
        {
            let object = owner.read().map_err(|_| "wander owner poisoned")?;
            if self.continuation.tick_repulsor_timer(object.is_kind_of(KindOf::CanBeRepulsed)) {
                let world = ai.world().ok_or("receiving wander services missing")?;
                if world.closest_repulsor(&object, object.get_vision_range())?.is_some() {
                    return Ok(StateReturnType::Failure);
                }
            }
        }
        if status != StateReturnType::Continue {
            self.queue_receiving_wander_segment(ai)?;
        }
        Ok(StateReturnType::Continue)
    }

    fn wander_in_place_enter(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "wander in place missing owner".to_string())?;
        let has_ai = borrowed.is_some();
        {
            let owner_guard = owner
                .read()
                .map_err(|_| "wander in place owner lock poisoned".to_string())?;
            self.continuation.origin = *owner_guard.get_position();
            self.continuation.timer = 0;
            self.continuation.wait_frames = repulsor_scan_interval(owner_guard.get_id());
            if let Some(ai) = borrowed.as_mut() {
                let _ = ai.choose_locomotor_set(LocomotorSetType::Wander);
                self.choose_new_goal(*ai);
            } else {
                let held_ai = owner_guard
                    .get_ai_update_interface()
                    .ok_or_else(|| "wander in place missing AiStateRuntime".to_string())?;
                if let Ok(mut ai_guard) = held_ai.lock() {
                    let _ = ai_guard.choose_locomotor_set(LocomotorSetType::Wander);
                    self.choose_new_goal(
                        &crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *ai_guard),
                    );
                }
            }
        }
        if has_ai {
            self.base
                .cpp_on_enter_with_ai(borrowed.expect("wander in place ai"))
        } else {
            self.base.cpp_on_enter()
        }
    }

    fn wander_in_place_update(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        let has_ai = borrowed.is_some();
        let status = if let Some(ai) = borrowed.as_mut() {
            self.base.cpp_on_update_with_ai(*ai)?
        } else {
            self.base.cpp_on_update()?
        };
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "wander in place missing owner".to_string())?;
        let repulsed = {
            let owner_guard = owner
                .read()
                .map_err(|_| "wander in place owner lock poisoned".to_string())?;
            if self.continuation.tick_repulsor_timer(owner_guard.is_kind_of(KindOf::CanBeRepulsed)) {
                let ai_store = the_ai();
                let enemy_id = ai_store
                    .read()
                    .ok()
                    .and_then(|ai| {
                        ai.find_closest_repulsor(
                            owner_guard.get_id(),
                            owner_guard.get_vision_range(),
                        )
                        .ok()
                    })
                    .flatten();
                if enemy_id.is_some() {
                    return Ok(StateReturnType::Failure);
                }
            }
            if !has_ai {
                Some(
                    owner_guard
                        .get_ai_update_interface()
                        .ok_or_else(|| "wander in place missing AiStateRuntime".to_string())?,
                )
            } else {
                None
            }
        };
        if status != StateReturnType::Continue {
            if let Some(ai) = borrowed.as_mut() {
                self.choose_new_goal(*ai);
                let _ = self.base.cpp_on_enter_with_ai(*ai);
            } else if let Some(ai) = repulsed {
                if let Ok(mut ai_guard) = ai.try_lock() {
                    self.choose_new_goal(
                        &crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *ai_guard),
                    );
                    drop(ai_guard);
                    let _ = self.base.cpp_on_enter();
                }
            }
            return Ok(StateReturnType::Continue);
        }
        Ok(StateReturnType::Continue)
    }
}
