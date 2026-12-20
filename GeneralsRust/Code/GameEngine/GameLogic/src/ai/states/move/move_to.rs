use super::*;

/// Move to state - move to a specific position or object
/// Matches C++ AIMoveToState from AIStates.cpp lines 1992-2115
#[derive(Debug)]
pub struct AIMoveToState {
    pub(crate) base: State,
    /// Goal position to move to
    pub(crate) goal_position: Coord3D,
    /// Last path goal position (for detecting if goal moved)
    pub(crate) path_goal_position: Coord3D,
    /// Timestamp when path was computed
    pub(crate) path_timestamp: u32,
    /// Timestamp when blocked repath occurred
    pub(crate) blocked_repath_timestamp: u32,
    /// Whether to adjust destinations for pathfinding
    pub(crate) adjust_destinations: bool,
    /// Optional override for adjust-destination behavior (used by Enter/Exit)
    pub(crate) adjust_destinations_override: Option<bool>,
    /// Whether waiting for pathfinder
    pub(crate) waiting_for_path: bool,
    /// Whether we can try one more repath
    pub(crate) try_one_more_repath: bool,
    /// Goal layer for movement
    pub(crate) goal_layer: u32,
    /// Whether this is truly a MoveTo (vs child class like AttackMove)
    pub(crate) is_move_to: bool,
    /// Handle for looping move sound
    pub(crate) ambient_playing_handle: u32,
    /// The owner's engine, whose TheAudio stops `ambient_playing_handle`.
    ambient_playing_audio: Option<TheAudio>,
    /// Optional repath limiter for derived states.
    pub(crate) repath_limit: Option<RepathLimit>,
    /// Owner when the caller already holds the state-machine mutex.
    pub(crate) preset_owner: Option<Arc<RwLock<crate::object::Object>>>,
}

pub(crate) const MIN_REPATH_TIME: u32 = 10;

#[derive(Debug, Clone, Copy)]
pub(crate) struct RepathLimit {
    pub(crate) remaining: i32,
    pub(crate) blocked_only: bool,
}

impl AIMoveToState {
    /// Create new move to state
    /// C++ constructor from AIStates.cpp line 1992
    pub fn new(machine: &StateMachine) -> Self {
        Self {
            base: State::new(machine, "AIMoveTo"),
            goal_position: Coord3D::new(0.0, 0.0, 0.0),
            path_goal_position: Coord3D::new(0.0, 0.0, 0.0),
            path_timestamp: 0,
            blocked_repath_timestamp: 0,
            adjust_destinations: true,
            adjust_destinations_override: None,
            waiting_for_path: false,
            try_one_more_repath: true,
            goal_layer: 0, // LAYER_INVALID. LAYER_GROUND is 1. Nothing assigns this yet.
            is_move_to: true,
            ambient_playing_handle: 0,
            ambient_playing_audio: None,
            repath_limit: None,
            preset_owner: None,
        }
    }

    pub fn set_adjusts_destination(&mut self, adjust: bool) {
        self.adjust_destinations_override = Some(adjust);
        self.adjust_destinations = adjust;
    }

    pub fn set_repath_limit(&mut self, remaining: i32, blocked_only: bool) {
        self.repath_limit = Some(RepathLimit {
            remaining,
            blocked_only,
        });
    }

    /// Compute path to goal - C++ AIInternalMoveToState::computePath() from AIStates.cpp line 1577
    pub(crate) fn compute_path(&mut self, ai: &mut dyn AiStateRuntime) -> Result<(), String> {
        self.waiting_for_path = true;
        ai.request_path(&self.goal_position, self.adjust_destinations)?;
        ai.friend_starting_move();
        Ok(())
    }

    pub(crate) fn start_from_borrowed_ai(
        &mut self,
        ai: &mut dyn AiStateRuntime,
        owner_guard: &Object,
    ) -> Result<(), String> {
        self.ambient_playing_handle = 0;
        self.adjust_destinations = self.adjust_destinations_override.unwrap_or(true);
        if owner_guard.test_status(ObjectStatusTypes::Parachuting)
            || !ai.is_allowed_to_adjust_destination()
        {
            self.adjust_destinations = false;
        }
        self.compute_path(ai)?;
        let _ = ai.set_path_extra_distance(0.0);
        ai.set_desired_speed(FAST_AS_POSSIBLE);
        ai.friend_starting_move();
        ai.with_cur_locomotor_mut(&mut |loco| loco.start_move());
        self.start_move_sound(owner_guard);
        if owner_guard.get_formation_id() != FormationID::NONE {
            if let Some(group_id) = owner_guard.get_group_id() {
                let ai_store = the_ai();
                if let Ok(ai_lock) = ai_store.read() {
                    if let Some(group) = ai_lock.find_group(group_id) {
                        if let Ok(mut group_guard) = group.write() {
                            ai.set_desired_speed(group_guard.get_speed());
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Force repath by resetting path state
    pub(crate) fn force_repath(&mut self) {
        self.path_goal_position = Coord3D::new(-100.0, -100.0, -100.0);
        self.path_timestamp = 0;
    }

    /// Check if position has changed enough to require repath
    /// C++ isSamePosition() from AIStates.cpp line 183
    pub(crate) fn is_same_position(
        &self,
        our_pos: &Coord3D,
        prev_target_pos: &Coord3D,
        cur_target_pos: &Coord3D,
    ) -> bool {
        // Calculate difference
        let diff_x = cur_target_pos.x - prev_target_pos.x;
        let diff_y = cur_target_pos.y - prev_target_pos.y;

        // Calculate distance to target
        let to_target_x = cur_target_pos.x - our_pos.x;
        let to_target_y = cur_target_pos.y - our_pos.y;

        // Tolerance is (dist/10)^2
        const TOLERANCE_FACTOR: f32 = 1.0 / (10.0 * 10.0);
        let tolerance_sqr =
            (to_target_x * to_target_x + to_target_y * to_target_y) * TOLERANCE_FACTOR;

        // Check if moved beyond tolerance
        diff_x * diff_x + diff_y * diff_y <= tolerance_sqr
    }
    fn movement_sound(owner_guard: &Object) -> Option<(AudioEventRts, bool)> {
        let mut use_damaged = false;
        if let Some(body) = owner_guard.get_body_module() {
            if let Ok(body_guard) = body.lock() {
                use_damaged = body_guard.get_damage_state() > BodyDamageType::Damaged;
            }
        }
        let template = owner_guard.get_template();
        let mut start_sound = if use_damaged {
            template.get_sound_move_start_damaged()
        } else {
            template.get_sound_move_start()
        };
        let looping = start_sound.get_event_name().is_empty();
        if looping {
            start_sound = if use_damaged {
                template.get_sound_move_loop_damaged()
            } else {
                template.get_sound_move_loop()
            };
        }
        if start_sound.get_event_name().is_empty() {
            return None;
        }
        start_sound.set_object_id(owner_guard.get_id());
        Some((start_sound, looping))
    }

    pub(super) fn start_move_sound_with_world(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        world: &mut dyn AiWorld,
    ) -> Result<(), String> {
        let event = {
            let owner = owner.read().map_err(|_| "movement sound owner poisoned")?;
            Self::movement_sound(&owner)
        };
        if let Some((event, looping)) = event {
            let handle = world.add_audio_event(&event);
            if looping {
                self.ambient_playing_handle = handle;
                self.ambient_playing_audio = None;
            }
        }
        Ok(())
    }

    pub(crate) fn start_move_sound_with_ai(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<(), String> {
        if let Some(world) = ai.world_mut() {
            return self.start_move_sound_with_world(owner, world);
        }
        let (event, audio) = {
            let owner = owner.read().map_err(|_| "movement sound owner poisoned")?;
            (Self::movement_sound(&owner), TheAudio::of_object(&owner))
        };
        if let Some((event, looping)) = event {
            let handle = audio.as_ref().map(|audio| audio.add_audio_event(&event)).unwrap_or(0);
            if looping {
                self.ambient_playing_handle = handle;
                self.ambient_playing_audio = audio;
            }
        }
        Ok(())
    }

    pub(super) fn finish_move_update(
        &mut self,
        owner: &Arc<RwLock<Object>>,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if self.waiting_for_path {
            self.path_timestamp = ai
                .world()
                .map(|world| world.frame())
                .unwrap_or_else(TheGameLogic::get_frame);
            if ai.is_waiting_for_path() {
                return Ok(StateReturnType::Continue);
            }
            if ai.get_path().is_none() {
                return Ok(StateReturnType::Failure);
            }
            self.waiting_for_path = false;
            self.path_goal_position = self.goal_position;
            let parachuting = owner
                .read()
                .map_err(|_| "movement owner poisoned")?
                .test_status(crate::common::ObjectStatusTypes::Parachuting);
            if self.adjust_destinations && !parachuting && ai.is_allowed_to_adjust_destination() {
                if let (Some(last), Some(ordinal)) =
                    (ai.get_path_last_node(), ai.installed_path_last_layer())
                {
                    let _ = ai.update_goal_position(
                        &last,
                        crate::common::PathfindLayerEnum::from_u32(u32::from(ordinal)),
                    );
                }
            } else {
                ai.remove_pathfinder_goal();
            }
            if !ai.get_retry_path() {
                self.try_one_more_repath = false;
            }
        }
        let adjustment = ai.get_mood_matrix_action_adjustment(MoodMatrixAction::Move);
        if self.is_move_to && (adjustment & mood_matrix_adjustment::ACTION_TO_ATTACK_MOVE) != 0 {
            owner
                .write()
                .map_err(|_| "movement owner poisoned")?
                .ai_pending_attack_move = Some(self.goal_position);
        }
        let mut goal_moved = false;
        if let Some(goal_obj) =
            self.base
                .get_machine_goal_object_id()
                .and_then(|id| match ai.world() {
                    Some(world) => world.object(id),
                    None => crate::helpers::TheGameLogic::find_object_by_id(id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id)),
                })
        {
            let goal_guard = goal_obj
                .read()
                .map_err(|_| "goal object lock poisoned".to_string())?;
            let owner_guard = owner.read().map_err(|_| "movement owner poisoned")?;
            let mut new_goal = *goal_guard.get_position();
            if owner_guard.is_kind_of(KindOf::Projectile) {
                let half_height = goal_guard
                    .get_geometry_info()
                    .get_max_height_above_position()
                    * 0.5;
                new_goal.z += half_height;
                // C++ AIStates.cpp:2078-2081: boost by the height deficit
                // between the aim point and the missile's own position.
                let z_delta = new_goal.z - owner_guard.get_position().z;
                if z_delta > 0.0 {
                    new_goal.z += z_delta;
                }
            }
            if owner_guard.is_kind_of(KindOf::Projectile)
                && owner_guard.get_physics().is_some()
                && goal_guard.get_physics().is_some()
                && !goal_guard.is_kind_of(KindOf::Immobile)
            {
                let our_pos = owner_guard.get_position();
                let delta = new_goal - *our_pos;
                let my_speed = owner_guard
                    .get_physics()
                    .map(|p| p.get_velocity().length())
                    .unwrap_or(5.0)
                    .max(5.0);
                let goal_speed = goal_guard
                    .get_physics()
                    .map(|p| p.get_velocity().length())
                    .unwrap_or(0.0);
                let lead_distance = 0.5 * delta.length() * goal_speed / my_speed;
                // C++ AIStates.cpp:2093-2098: the lead is applied along the goal
                // object's facing unit-direction vector (transform X axis,
                // Thing::getUnitDirectionVector3D), not its velocity direction.
                let mut dir = goal_guard.get_transform_matrix().x_axis.truncate();
                if dir.length_squared() > 1e-6 {
                    dir = dir.normalize();
                }
                new_goal.x += dir.x * lead_distance;
                new_goal.y += dir.y * lead_distance;
                new_goal.z += dir.z * lead_distance;
            }
            self.goal_position = new_goal;
            if !self.is_same_position(
                owner_guard.get_position(),
                &self.path_goal_position,
                &new_goal,
            ) {
                goal_moved = true;
            }
        } else {
            // C++ AIStates.cpp:2102-2109: position-goal missiles re-read the
            // machine goal position each frame and boost the aim height by the
            // height deficit so they can clear hills.
            let owner_guard = owner.read().map_err(|_| "movement owner poisoned")?;
            if owner_guard.is_kind_of(KindOf::Projectile) {
                if let Some(machine_goal) = self.base.get_machine_goal_position() {
                    let mut new_goal = machine_goal;
                    let z_delta = new_goal.z - owner_guard.get_position().z;
                    if z_delta > 0.0 {
                        new_goal.z += z_delta;
                    }
                    self.goal_position = new_goal;
                    if !self.is_same_position(
                        owner_guard.get_position(),
                        &self.path_goal_position,
                        &new_goal,
                    ) {
                        goal_moved = true;
                    }
                }
            }
        }
        let frames_blocked = ai.get_num_frames_blocked();
        let blocked = ai.is_blocked_and_stuck() || frames_blocked > 2 * LOGICFRAMES_PER_SECOND;
        let now = ai
            .world()
            .map(|world| world.frame())
            .unwrap_or_else(TheGameLogic::get_frame);
        if blocked {
            self.blocked_repath_timestamp = now;
        }
        let mut set_condition_flag = ModelConditionFlags::MOVING;
        let (owner_position, owner_layer) = {
            let guard = owner
                .read()
                .map_err(|_| "movement owner poisoned")?;
            (*guard.get_position(), guard.get_layer())
        };
        let cliff = match ai.world() {
            Some(world) => world.cliff_at(&owner_position, owner_layer)?,
            None => is_cliff_at(&owner_position, owner_layer),
        };
        if cliff {
            let moving_backwards = {
                let mut __back = false;
                ai.with_cur_locomotor(&mut |loco| __back = loco.is_moving_backwards());
                __back
            };
            set_condition_flag = if moving_backwards {
                ModelConditionFlags::RAPPELLING
            } else {
                ModelConditionFlags::CLIMBING
            };
        }
        {
            let mut owner_guard = owner.write().map_err(|_| "movement owner poisoned")?;
            if cliff {
                let opposite = if set_condition_flag == ModelConditionFlags::CLIMBING {
                    ModelConditionFlags::RAPPELLING
                } else {
                    ModelConditionFlags::CLIMBING
                };
                owner_guard.clear_model_condition_state(opposite);
            }
            if frames_blocked > LOGICFRAMES_PER_SECOND / 4 {
                owner_guard.clear_model_condition_state(ModelConditionFlags::MOVING);
            } else {
                if set_condition_flag == ModelConditionFlags::MOVING {
                    owner_guard.clear_model_condition_state(ModelConditionFlags::CLIMBING);
                    owner_guard.clear_model_condition_state(ModelConditionFlags::RAPPELLING);
                }
                owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
                if set_condition_flag != ModelConditionFlags::MOVING {
                    owner_guard.set_model_condition_state(set_condition_flag);
                }
            }
        }
        let null_path = ai.get_path().is_none();
        let projectile = owner
            .read()
            .map_err(|_| "movement owner poisoned")?
            .is_kind_of(KindOf::Projectile);
        let quick_projectile = projectile && ai.can_compute_quick_path();
        if quick_projectile {
            self.path_timestamp = 0;
        }
        let force_recompute = null_path || blocked || quick_projectile;
        let time_up = now.saturating_sub(self.path_timestamp) > MIN_REPATH_TIME;
        if !null_path {
            ai.set_locomotor_goal_position_on_path();
        }
        if force_recompute || time_up {
            let goal_changed = !self.is_same_position(
                &*owner
                    .read()
                    .map_err(|_| "movement owner poisoned")?
                    .get_position(),
                &self.path_goal_position,
                &self.goal_position,
            );
            if force_recompute || goal_changed {
                if let Some(limit) = self.repath_limit.as_mut() {
                    if !(limit.blocked_only && !blocked) {
                        if limit.remaining <= 0 {
                            return Ok(StateReturnType::Failure);
                        }
                        limit.remaining -= 1;
                        self.compute_path(ai)?;
                        if ai.get_path().is_none() {
                            return Ok(StateReturnType::Continue);
                        }
                        ai.set_locomotor_goal_position_on_path();
                    }
                } else {
                    self.compute_path(ai)?;
                    if ai.get_path().is_none() {
                        return Ok(StateReturnType::Continue);
                    }
                    ai.set_locomotor_goal_position_on_path();
                }
            }
        }
        let mut close_enough = None;
        ai.with_cur_locomotor(&mut |loco| close_enough = Some(loco.get_close_enough_dist()));
        // C++ AIStates.cpp:1887-1921: with no active locomotor, skip arrival check and Continue.
        let Some(close_enough) = close_enough else {
            return Ok(StateReturnType::Continue);
        };
        if ai.get_locomotor_distance_to_goal(self.base.get_machine_goal_position()) < close_enough {
            if ai.is_doing_ground_movement() {
                let final_position = ai.get_path_last_node().unwrap_or(self.goal_position);
                let position = *owner
                    .read()
                    .map_err(|_| "movement owner poisoned")?
                    .get_position();
                let dx = position.x - final_position.x;
                let dy = position.y - final_position.y;
                let tolerance = 4.0 * PATHFIND_CELL_SIZE_F;
                if dx * dx + dy * dy > tolerance * tolerance {
                    return Ok(StateReturnType::Continue);
                }
            }
            if self.adjust_destinations {
                ai.set_locomotor_goal_none();
            }
            return Ok(StateReturnType::Success);
        }
        Ok(StateReturnType::Continue)
    }
}

impl StateImplementation for AIMoveToState {
    fn on_enter(&mut self) -> StateReturnType {
        self.cpp_on_enter().unwrap_or(StateReturnType::Failure)
    }

    fn bind_goal_object_id(&mut self, id: crate::common::ObjectID) {
        self.base.goal_object_id = id;
    }

    fn bind_goal_position(&mut self, pos: Coord3D) {
        self.base.goal_position_copied = Some(pos);
    }

    fn on_enter_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
        goal_id: crate::common::ObjectID,
        goal_pos: Coord3D,
    ) -> StateReturnType {
        if dual_world_registry_unavailable() {
            return StateReturnType::Failure;
        }
        if goal_id != crate::common::INVALID_ID {
            if let Some(goal_obj) = crate::helpers::TheGameLogic::find_object_by_id(goal_id)
                .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(goal_id))
            {
                if let Ok(goal_guard) = goal_obj.read() {
                    self.goal_position = *goal_guard.get_position();
                } else {
                    self.goal_position = goal_pos;
                }
            } else {
                self.goal_position = goal_pos;
            }
        } else {
            self.goal_position = goal_pos;
        }
        let Some(owner) = self.base.get_machine_owner() else {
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
        self.start_from_borrowed_ai(ai, &owner_guard)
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
        let owner = if let Some(owner) = self.preset_owner.clone() {
            owner
        } else {
            let Some(owner) = self.base.get_machine_owner() else {
                return StateReturnType::Failure;
            };
            owner
        };
        self.finish_move_update(&owner, ai)
            .unwrap_or(StateReturnType::Failure)
    }

    fn on_exit(&mut self, _status: StateExitType) {
        let _ = self.cpp_on_exit(_status);
    }

}

impl CppState for AIMoveToState {
    fn base_state(&self) -> &State {
        &self.base
    }

    fn base_state_mut(&mut self) -> &mut State {
        &mut self.base
    }

    fn cpp_on_enter(&mut self) -> Result<StateReturnType, String> {
        self.enter_move(None)
    }

    fn cpp_on_enter_with_ai(
        &mut self,
        ai_ref: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        self.enter_move(Some(ai_ref))
    }

    fn cpp_on_update(&mut self) -> Result<StateReturnType, String> {
        if dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }
        let owner = if let Some(owner) = self.preset_owner.clone() {
            owner
        } else {
            self.base
                .get_machine_owner()
                .ok_or_else(|| "AIMoveToState missing owner".to_string())?
        };
        let owner_guard = owner.read().map_err(|_| "AIMoveToState owner poisoned")?;
        let ai_arc = owner_guard
            .get_ai_update_interface()
            .ok_or_else(|| "AIMoveToState missing AiStateRuntime".to_string())?;
        drop(owner_guard);
        let mut ai_guard = ai_arc
            .lock()
            .map_err(|_| "AIMoveToState AI lock poisoned".to_string())?;
        return self.finish_move_update(
            &owner,
            &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *ai_guard),
        );
    }

    fn cpp_on_update_with_ai(
        &mut self,
        ai: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime,
    ) -> Result<StateReturnType, String> {
        if ai.world().is_none() && dual_world_registry_unavailable() {
            return Ok(StateReturnType::Failure);
        }
        let owner = if let Some(owner) = self.preset_owner.clone() {
            owner
        } else {
            self.base
                .get_machine_owner()
                .ok_or_else(|| "AIMoveToState missing owner".to_string())?
        };
        self.finish_move_update(&owner, ai)
    }

    fn start_move_sound(&mut self, owner: &Object) {
        if let Some((event, looping)) = Self::movement_sound(owner) {
            if let Some(audio) = TheAudio::of_object(owner) {
                let handle = audio.add_audio_event(&event);
                if looping {
                    self.ambient_playing_handle = handle;
                    self.ambient_playing_audio = Some(audio);
                }
            }
        }
    }

    fn cpp_on_exit_with_ai(
        &mut self,
        _exit: StateExitType,
        ai: &mut dyn AiStateRuntime,
    ) -> Result<(), String> {
        // AIInternalMoveToState::onExit: sound, endingMove, exact ground
        // finalization. It does not destroyPath or reset path extra distance.
        if self.ambient_playing_handle != 0 {
            let audio = self.ambient_playing_audio.take();
            if let Some(world) = ai.world_mut() {
                world.remove_audio_event(self.ambient_playing_handle);
            } else if let Some(audio) = audio {
                audio.remove_audio_event(self.ambient_playing_handle);
            }
            self.ambient_playing_handle = 0;
        }
        ai.friend_ending_move();
        let ground = ai.is_doing_ground_movement();
        let mut ultra = false;
        ai.with_cur_locomotor(&mut |loco| ultra = loco.is_ultra_accurate());
        if ground && ultra {
            if let Some(owner_arc) = self.base.get_machine_owner() {
                let owner = owner_arc
                    .read()
                    .map_err(|_| "movement exit owner poisoned".to_string())?;
                let dx = self.goal_position.x - owner.get_position().x;
                let dy = self.goal_position.y - owner.get_position().y;
                if owner.get_team().is_some()
                    && dx * dx + dy * dy < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F
                {
                    let owner_id = owner.get_id();
                    drop(owner);
                    if let Some(world) = ai.world_mut() {
                        let admitted =
                            world.object(owner_id).ok_or("movement exit owner absent")?;
                        if !Arc::ptr_eq(&owner_arc, &admitted) {
                            return Err("movement exit owner replaced".into());
                        }
                        let mut owner = owner_arc
                            .write()
                            .map_err(|_| "movement exit owner poisoned")?;
                        world.set_object_position(&mut owner, &self.goal_position)?;
                    } else {
                        ai.set_final_position(&self.goal_position);
                    }
                }
            }
        }
        Ok(())
    }

    fn cpp_on_exit(&mut self, _exit: StateExitType) -> Result<(), String> {
        if self.ambient_playing_handle != 0 {
            if let Some(audio) = self.ambient_playing_audio.take() {
                audio.remove_audio_event(self.ambient_playing_handle);
            }
            self.ambient_playing_handle = 0;
        }
        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(mut owner_guard) = owner.write() {
                let airborne = matches!(
                    owner_guard.ai_fire_loco_appearance,
                    Some(
                        LocomotorAppearance::Hover
                            | LocomotorAppearance::Thrust
                            | LocomotorAppearance::Wings
                    )
                );
                if owner_guard.ai_fire_ultra_accurate && !airborne {
                    let dx = self.goal_position.x - owner_guard.get_position().x;
                    let dy = self.goal_position.y - owner_guard.get_position().y;
                    if dx * dx + dy * dy < PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F {
                        let _ = owner_guard.set_position(&self.goal_position);
                    }
                }
                owner_guard.ai_pending_ending_move = true;
                owner_guard.ai_pending_destroy_path = true;
                owner_guard.clear_model_condition_state(ModelConditionFlags::MOVING);
            }
        }
        Ok(())
    }
}

impl AIMoveToState {
    pub(crate) fn enter_authored_segment(
        &mut self,
        ai: &mut dyn AiStateRuntime,
        goal: Coord3D,
    ) -> Result<StateReturnType, String> {
        self.enter_move_impl(Some(ai), Some(goal))
    }
    fn enter_move(
        &mut self,
        borrowed: Option<&mut dyn AiStateRuntime>,
    ) -> Result<StateReturnType, String> {
        self.enter_move_impl(borrowed, None)
    }
    fn enter_move_impl(
        &mut self,
        mut borrowed: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
        authored_goal: Option<Coord3D>,
    ) -> Result<StateReturnType, String> {
        if borrowed.as_deref().and_then(|ai| ai.world()).is_none()
            && dual_world_registry_unavailable()
        {
            return Ok(StateReturnType::Failure);
        }

        if let Some(owner) = self.base.get_machine_owner() {
            if let Ok(owner_guard) = owner.read() {
                if owner_guard.test_status(ObjectStatusTypes::Immobile) {
                    return Ok(StateReturnType::Failure);
                }
            }
        }

        self.adjust_destinations = self.adjust_destinations_override.unwrap_or(true);
        self.ambient_playing_handle = 0;

        if let Some(goal) = authored_goal {
            self.goal_position = goal;
            self.base.goal_position_copied = Some(goal);
        } else {
            let goal_id = self.base.get_machine_goal_object_id();
            let known = borrowed.as_deref().and_then(|ai| {
                goal_id.and_then(|id| ai.command_target_matching(id))
            });
            let goal_obj = if known.is_none() {
                goal_id.and_then(|id| match borrowed.as_deref().and_then(|ai| ai.world()) {
                    Some(world) => world.object(id),
                    None => crate::helpers::TheGameLogic::find_object_by_id(id)
                        .or_else(|| crate::object::registry::OBJECT_REGISTRY.get_object(id)),
                })
            } else {
                None
            };
            let goal_guard = goal_obj
                .as_ref()
                .map(|goal| goal.read().map_err(|_| "goal object lock poisoned".to_string()))
                .transpose()?;
            if let Some(goal_guard) = known.or(goal_guard.as_deref()) {
                // C++ AIStates.cpp:2013-2019: if the goal object is the obstacle
                // currently ignored by AI, disable destination adjustment so the
                // unit can path directly into the target's footprint.
                let ignored_obstacle_id = if let Some(ai) = borrowed.as_deref() {
                    ai.get_ignored_obstacle_id()
                } else {
                    self.preset_owner
                        .as_ref()
                        .cloned()
                        .or_else(|| self.base.get_machine_owner())
                        .and_then(|owner| {
                            owner
                                .read()
                                .ok()
                                .and_then(|guard| guard.get_ai_update_interface())
                        })
                        .and_then(|ai_arc| {
                            ai_arc.lock().ok().map(|ai| ai.get_ignored_obstacle_id())
                        })
                        .unwrap_or(crate::common::INVALID_ID)
                };
                if ignored_obstacle_id != crate::common::INVALID_ID
                    && goal_guard.get_id() == ignored_obstacle_id
                {
                    self.adjust_destinations = false;
                }
                self.goal_position = *goal_guard.get_position();
                if let Some(owner) = self.base.get_machine_owner() {
                    if let Ok(owner_guard) = owner.read() {
                        if owner_guard.is_kind_of(KindOf::Projectile) {
                            let half_height = goal_guard
                                .get_geometry_info()
                                .get_max_height_above_position()
                                * 0.5;
                            self.goal_position.z += half_height;
                            if goal_guard.get_position().z < self.goal_position.z {
                                self.goal_position.z += half_height;
                            }
                        }
                    }
                }
            } else if let Some(goal_pos) = self.base.get_machine_goal_position() {
                self.goal_position = goal_pos;
            }
        }

        let owner = if let Some(owner) = self.preset_owner.clone() {
            owner
        } else {
            self.base
                .get_machine_owner()
                .ok_or_else(|| "AIMoveToState missing owner".to_string())?
        };
        let (owner_position, owner_layer) = {
            let guard = owner
                .read()
                .map_err(|_| "movement entry owner poisoned")?;
            (*guard.get_position(), guard.get_layer())
        };
        let cliff = match borrowed.as_deref().and_then(|ai| ai.world()) {
            Some(world) => world.cliff_at(&owner_position, owner_layer)?,
            None => is_cliff_at(&owner_position, owner_layer),
        };
        let mut owner_guard = owner
            .lock()
            .map_err(|_| "AIMoveToState owner lock poisoned".to_string())?;
        owner_guard.set_model_condition_state(ModelConditionFlags::MOVING);
        if cliff {
            owner_guard.set_model_condition_state(ModelConditionFlags::CLIMBING);
            owner_guard.clear_model_condition_state(ModelConditionFlags::RAPPELLING);
        }
        let parachuting = owner_guard.test_status(ObjectStatusTypes::Parachuting);
        let formation_group = (authored_goal.is_none()
            && owner_guard.get_formation_id() != FormationID::NONE)
            .then(|| owner_guard.get_group_id())
            .flatten();
        let installed_ai = owner_guard.get_ai_update_interface();
        let formation_member_ai = installed_ai.clone();
        drop(owner_guard);
        let ai_arc;
        let mut locked_ai;
        let ai_guard: &mut dyn crate::modules::ai_state_runtime::AiStateRuntime =
            if let Some(ai_ref) = borrowed.as_mut() {
                *ai_ref
            } else {
                ai_arc = installed_ai
                    .ok_or_else(|| "AIMoveToState missing AiStateRuntime".to_string())?;
                locked_ai = ai_arc
                    .lock()
                    .map_err(|_| "AIMoveToState AI lock poisoned".to_string())?;
                &mut crate::modules::ai_state_runtime::AiUpdateRuntimeAdapter(&mut *locked_ai)
            };

        if parachuting {
            self.adjust_destinations = false;
        } else if !ai_guard.is_allowed_to_adjust_destination() {
            self.adjust_destinations = false;
        }

        ai_guard.set_adjusts_destination(self.adjust_destinations);
        self.compute_path(&mut *ai_guard)?;
        let _ = ai_guard.set_path_extra_distance(0.0);
        ai_guard.set_desired_speed(FAST_AS_POSSIBLE);

        // C++ AIInternalMoveToState::onEnter (AIStates.cpp:1604-1605): startMove.
        ai_guard.friend_starting_move();
        ai_guard.with_cur_locomotor_mut(&mut |loco| loco.start_move());

        self.start_move_sound_with_ai(&owner, ai_guard)?;

        if formation_group.is_some() && ai_guard.world().is_some() {
            return Err("supplied AIEnter does not admit formation group movement".into());
        }
        if let Some(group_id) = formation_group {
            // Capture the same getter the existing group algorithm uses before
            // its lock; the caller's installed AI is already borrowed here.
            let member_speed = ai_guard.get_speed();
            {
                let ai_store = the_ai();
                if let Ok(ai_lock) = ai_store.read() {
                    if let Some(group) = ai_lock.find_group(group_id) {
                        if let Ok(mut group_guard) = group.write() {
                            let speed = if let Some(installed) = formation_member_ai.as_ref() {
                                group_guard.get_speed_with_borrowed_member(
                                    &owner,
                                    installed,
                                    member_speed,
                                )
                            } else {
                                group_guard.get_speed()
                            };
                            ai_guard.set_desired_speed(speed);
                        }
                    }
                }
            }
        }

        Ok(StateReturnType::Continue)
    }
}
