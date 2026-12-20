use super::*;

/// Move away from repulsors state
/// Matches C++ AIMoveAwayFromRepulsorsState from AIStates.cpp lines 2263-2312.
#[derive(Debug)]
pub struct AIMoveAwayFromRepulsorsState {
    pub(crate) base: AIMoveToState,
    pub(crate) goal_position: Coord3D,
    pub(crate) ok_to_repath_times: i32,
    pub(crate) check_for_path: bool,
    /// Set when `goal_position` should be copied onto the machine.
    pub(crate) goal_dirty: bool,
    /// Enter clears the machine goal object; a later path publish does not.
    pub(crate) goal_clear_object: bool,
}

impl AIMoveAwayFromRepulsorsState {
    pub fn new(machine: &StateMachine) -> Self {
        let mut base = AIMoveToState::new(machine);
        base.base.name = "AIMoveAwayFromRepulsors".to_string();
        base.is_move_to = false;
        Self {
            base,
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            ok_to_repath_times: 1,
            check_for_path: true,
            goal_dirty: false,
            goal_clear_object: false,
        }
    }
}

impl StateImplementation for AIMoveAwayFromRepulsorsState {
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
        let clear_object = self.goal_clear_object;
        self.goal_clear_object = false;
        Some((self.goal_position, clear_object))
    }

    fn note_step_owner(&mut self, owner: std::sync::Arc<std::sync::RwLock<crate::object::Object>>) {
        self.base.base.bind_owner(&owner);
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        _goal_id: crate::common::ObjectID,
        _goal_pos: Coord3D,
    ) -> StateReturnType {
        if dual_world_registry_unavailable() {
            return StateReturnType::Failure;
        }
        self.base.set_adjusts_destination(false);
        let Some(owner) = self.base.base.get_machine_owner() else {
            return StateReturnType::Failure;
        };
        let Ok(owner_guard) = owner.read() else {
            return StateReturnType::Failure;
        };
        let ai_store = the_ai();
        let Some(enemy_id) = ai_store
            .read()
            .ok()
            .and_then(|store| {
                store
                    .find_closest_repulsor(owner_guard.get_id(), owner_guard.get_vision_range())
                    .ok()
            })
            .flatten()
        else {
            return StateReturnType::Failure;
        };
        let Some(enemy) = get_legacy_object(enemy_id) else {
            return StateReturnType::Failure;
        };
        let Ok(enemy_guard) = enemy.read() else {
            return StateReturnType::Failure;
        };
        let _ = ai.choose_locomotor_set(LocomotorSetType::Panic);
        let has_safe_path = ai.request_safe_path(enemy_id).unwrap_or(false);
        let owner_pos = *owner_guard.get_position();
        let enemy_pos = *enemy_guard.get_position();
        drop(enemy_guard);
        drop(owner_guard);
        if let Ok(mut owner_mut) = owner.write() {
            owner_mut.set_model_condition_state(ModelConditionFlags::PANICKING);
        }
        self.goal_position = if has_safe_path {
            owner_pos
        } else {
            let mut dx = owner_pos.x - enemy_pos.x;
            let mut dy = owner_pos.y - enemy_pos.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 0.001 {
                dx = 1.0;
                dy = 0.0;
            } else {
                dx /= len;
                dy /= len;
            }
            let flee_dist = {
                let Ok(owner_guard) = owner.read() else {
                    return StateReturnType::Failure;
                };
                owner_guard.get_vision_range()
            };
            Coord3D::new(
                owner_pos.x + dx * flee_dist,
                owner_pos.y + dy * flee_dist,
                owner_pos.z,
            )
        };
        self.base.goal_position = self.goal_position;
        self.goal_dirty = true;
        self.goal_clear_object = true;
        self.ok_to_repath_times = 1;
        self.check_for_path = true;
        self.base.set_repath_limit(1, false);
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
        let waiting = ai.is_waiting_for_path();
        if self.check_for_path && !waiting {
            if let Some(dest) = ai.get_path_destination() {
                self.goal_position = dest;
                self.base.goal_position = dest;
                self.goal_dirty = true;
                self.goal_clear_object = false;
                self.base.set_adjusts_destination(false);
                self.check_for_path = false;
                if let Some(owner) = self.base.base.get_machine_owner() {
                    if let Ok(owner_guard) = owner.read() {
                        let _ = self.base.start_from_borrowed_ai(ai, &owner_guard);
                    }
                }
            }
        }
        let close_enough = {
            let mut __close = 5.0;
            ai.with_cur_locomotor(&mut |loco| __close = loco.get_close_enough_dist());
            __close
        };
        if !waiting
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

impl AIMoveAwayFromRepulsorsState {
    fn enter_receiving_safe_path(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or("MoveAwayFromRepulsors owner missing")?;
        let (position, repulsor) = {
            let object = owner.read().map_err(|_| "repulsible owner poisoned")?;
            let world = ai.world().ok_or("receiving repulsor services missing")?;
            (
                *object.get_position(),
                world.closest_repulsor(&object, object.get_vision_range())?,
            )
        };
        let Some(repulsor) = repulsor else {
            return Ok(StateReturnType::Failure);
        };
        self.base.set_adjusts_destination(false);
        self.base.adjust_destinations = false;
        ai.choose_locomotor_set(LocomotorSetType::Panic)
            .map_err(|error| error.to_string())?;
        ai.remove_pathfinder_goal();
        // AIStates.cpp:2281 calls requestSafePath before entering the base
        // movement state. Its virtual computePath consumes the only retry.
        ai.request_safe_path(repulsor)?;
        owner
            .write()
            .map_err(|_| "repulsible owner poisoned")?
            .set_model_condition_state(ModelConditionFlags::PANICKING);

        self.goal_position = position;
        self.base.goal_position = position;
        self.goal_dirty = true;
        self.goal_clear_object = true;
        self.check_for_path = true;
        self.ok_to_repath_times = 0;
        self.base.set_repath_limit(0, false);
        self.base.waiting_for_path = true;
        self.base.ambient_playing_handle = 0;
        let _ = ai.set_path_extra_distance(0.0);
        ai.set_desired_speed(FAST_AS_POSSIBLE);
        ai.friend_starting_move();
        ai.with_cur_locomotor_mut(&mut |locomotor| locomotor.start_move());
        self.base.start_move_sound_with_ai(&owner, ai)?;
        Ok(StateReturnType::Continue)
    }
}

impl CppState for AIMoveAwayFromRepulsorsState {
    fn base_state(&self) -> &State {
        &self.base.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base.base
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_some() {
            self.enter_receiving_safe_path(ai)
        } else {
            self.cpp_on_enter()
        }
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_none() {
            return self.cpp_on_update();
        }
        if self.check_for_path && !ai.is_waiting_for_path() {
            let Some(destination) = ai.get_path_last_node() else {
                return Ok(StateReturnType::Failure);
            };
            self.goal_position = destination;
            self.base.goal_position = destination;
            self.check_for_path = false;
        }
        self.base.base.goal_position_copied = Some(self.goal_position);
        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or("MoveAwayFromRepulsors owner missing")?;
        self.base.finish_move_update(&owner, ai)
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        status: StateExitType,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<(), String> {
        if ai.world().is_none() {
            return self.cpp_on_exit(status);
        }
        self.base.cpp_on_exit_with_ai(status, ai)?;
        if let Some(owner) = self.base.base.get_machine_owner() {
            owner
                .write()
                .map_err(|_| "repulsible owner poisoned")?
                .clear_model_condition_state(ModelConditionFlags::PANICKING);
        }
        Ok(())
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        // Wave 257: empty dual-world → fail-closed state.
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }

        self.base.set_adjusts_destination(false);

        let owner = self
            .base
            .base
            .get_machine_owner()
            .ok_or_else(|| "move away from repulsors missing owner".to_string())?;
        let owner_guard = owner
            .read()
            .map_err(|_| "move away from repulsors owner lock poisoned".to_string())?;

        let ai_store = the_ai();
        let enemy_id = ai_store
            .read()
            .ok()
            .and_then(|ai| {
                ai.find_closest_repulsor(owner_guard.get_id(), owner_guard.get_vision_range())
                    .ok()
            })
            .flatten()
            .ok_or_else(|| "move away from repulsors missing enemy".to_string())?;
        let enemy = get_legacy_object(enemy_id)
            .ok_or_else(|| "move away from repulsors missing enemy object".to_string())?;
        let enemy_guard = enemy
            .read()
            .map_err(|_| "move away from repulsors enemy lock poisoned".to_string())?;

        let mut has_safe_path = false;
        if let Some(ai) = owner_guard.get_ai_update_interface() {
            if let Ok(mut ai_guard) = ai.lock() {
                let _ = ai_guard.choose_locomotor_set(LocomotorSetType::Panic);
                has_safe_path = ai_guard.request_safe_path(enemy_id).unwrap_or(false);
            }
        }

        if let Ok(mut owner_mut) = owner.write() {
            owner_mut.set_model_condition_state(ModelConditionFlags::PANICKING);
        }

        let owner_pos = *owner_guard.get_position();
        let enemy_pos = *enemy_guard.get_position();
        drop(enemy_guard);

        if has_safe_path {
            self.goal_position = owner_pos;
        } else {
            let mut dx = owner_pos.x - enemy_pos.x;
            let mut dy = owner_pos.y - enemy_pos.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len < 0.001 {
                dx = 1.0;
                dy = 0.0;
            } else {
                dx /= len;
                dy /= len;
            }

            let flee_dist = owner_guard.get_vision_range();
            self.goal_position = Coord3D::new(
                owner_pos.x + dx * flee_dist,
                owner_pos.y + dy * flee_dist,
                owner_pos.z,
            );
        }

        self.base.goal_position = self.goal_position;
        self.base.base.goal_position_copied = Some(self.goal_position);
        self.base.base.goal_object_id = INVALID_ID;
        self.goal_dirty = true;
        self.goal_clear_object = true;

        self.ok_to_repath_times = 1;
        self.check_for_path = true;
        self.base.set_repath_limit(1, false);

        let status = self.base.cpp_on_enter();
        self.base.goal_position = self.goal_position;
        self.goal_dirty = true;
        self.goal_clear_object = true;
        status
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(owner_guard) = owner.read() {
                if self.check_for_path
                    && !owner_guard.ai_fire_waiting_for_path
                    && let Some(dest) = owner_guard.ai_fire_path_destination
                {
                    self.goal_position = dest;
                    self.base.goal_position = dest;
                    self.goal_dirty = true;
                    self.goal_clear_object = false;
                    self.base.set_adjusts_destination(false);
                    self.check_for_path = false;
                }
            }
        }

        self.base.cpp_on_update()
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        self.base.cpp_on_exit(_exit)?;
        if let Some(owner) = self.base.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.write() {
                owner_guard.clear_model_condition_state(ModelConditionFlags::PANICKING);
            }
        }
        Ok(())
    }
}
