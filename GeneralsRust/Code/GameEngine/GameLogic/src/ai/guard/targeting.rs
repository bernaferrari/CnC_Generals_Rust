use super::*;

/// Wave 428: host-only path has no dual-world factory objects.
#[inline]
pub(super) fn dual_world_registry_unavailable() -> bool {
    crate::object::registry::OBJECT_REGISTRY.is_empty()
}

pub(super) fn guard_attack_should_exit(exit_conditions: &ExitConditions, goal_id: ObjectID) -> bool {
    exit_conditions.should_exit_for_goal(goal_id, TheGameLogic::get_frame())
}

pub(super) fn start_guard_attack_object_with_optional_ai(
    owner: &Arc<RwLock<Object>>,
    nemesis_id: ObjectID,
    follow: bool,
    force: bool,
    ai: Option<&mut dyn crate::modules::ai_state_runtime::AiStateRuntime>,
) -> Result<(AIAttackObjectState, StateReturnType), String> {
    let scratch = StateMachine::new(Some(Arc::downgrade(owner)), "AIAttackObject");
    let mut attack_state = AIAttackObjectState::new(&scratch, force, follow);
    attack_state.preset_owner = Some(owner.clone());
    attack_state.preset_goal_id = nemesis_id;
    let result = match ai {
        Some(ai) => attack_state.on_enter_with_ai(ai, nemesis_id, Coord3D::new(0.0, 0.0, 0.0)),
        None => attack_state.on_enter(),
    };
    Ok((attack_state, result))
}

/// C++ `AIGuardIdleState::update` (`AIGuard.cpp:722-730`): per-axis
/// `|d| > 2 * PATHFIND_CELL_SIZE` via `delta*delta > 4*cell*cell`.
pub(super) fn guardee_moved_beyond_return_threshold(
    guardee_pos: &Coord3D,
    current_pos: &Coord3D,
) -> bool {
    let limit_sqr = 4.0 * PATHFIND_CELL_SIZE_F * PATHFIND_CELL_SIZE_F;
    let dx = guardee_pos.x - current_pos.x;
    if dx * dx > limit_sqr {
        return true;
    }
    let dy = guardee_pos.y - current_pos.y;
    dy * dy > limit_sqr
}

pub(super) fn get_guard_enemy_scan_rate() -> u32 {
    let ai_store = the_ai();
    let Ok(ai_guard) = ai_store.read() else {
        return 30;
    };
    let data = ai_guard.get_ai_data();
    data.guard_enemy_scan_rate
}

pub(super) fn get_guard_chase_unit_frames() -> u32 {
    let ai_store = the_ai();
    let Ok(ai_guard) = ai_store.read() else {
        return 0;
    };
    let data = ai_guard.get_ai_data();
    data.guard_chase_unit_frames
}

pub(super) fn get_guard_enemy_return_scan_rate() -> u32 {
    let ai_store = the_ai();
    let Ok(ai_guard) = ai_store.read() else {
        return 60;
    };
    let data = ai_guard.get_ai_data();
    data.guard_enemy_return_scan_rate
}

pub(super) fn scan_guard_inner_target(
    owner_arc: &Arc<RwLock<Object>>,
    pos: &Coord3D,
    guard_mode: GuardMode,
    area: Option<&PolygonTrigger>,
) -> Option<ObjectID> {
    let Ok(owner_guard) = owner_arc.read() else {
        return None;
    };

    if !owner_guard.is_able_to_attack() {
        return None;
    }

    let is_enter_guard = owner_guard.get_template().is_enter_guard();
    let is_hijack_guard = owner_guard.get_template().is_hijack_guard();

    let mut vision_range = AIGuardMachine::get_std_guard_range(owner_guard.get_id());
    let mut center = *pos;
    if let Some(area) = area {
        let scan_rate = get_guard_enemy_scan_rate();
        let changed = TheGameLogic::get_frame_objects_changed_trigger_areas();
        // C++ AIGuard.cpp:250-253: frame > changed + scanRate returns false.
        // A zero stamp is not special; after scanRate frames the area scan stops.
        let check_frame = changed.saturating_add(scan_rate);
        if TheGameLogic::get_frame() > check_frame {
            return None;
        }
        vision_range = area.get_radius();
        center = crate::polygon_trigger::terrain_center(&area);
    }
    let flying_only = matches!(guard_mode, GuardMode::GuardFlyingUnitsOnly);
    let Some(partition) = ThePartitionManager::get() else {
        return None;
    };

    partition.get_closest_object_2d(&center, vision_range, |candidate| {
        if candidate.get_id() == owner_guard.get_id() {
            return false;
        }
        if candidate.is_effectively_dead() {
            return false;
        }
        if owner_guard.is_off_map() != candidate.is_off_map() {
            return false;
        }
        // C++ PartitionManager.cpp:5129-5132 (PartitionFilterIsFlying::allow):
        // GUARDMODE_GUARD_FLYING_UNITS_ONLY admits objects whose active locomotor
        // is airborne (independently of altitude/rappel state).
        if flying_only && !candidate.is_using_airborne_locomotor() {
            return false;
        }
        if let Some(area) = area {
            let position = candidate.get_position();
            if !area.point_in_trigger(&Coord2D::new(position.x, position.y)) {
                return false;
            }
        }

        if is_enter_guard {
            if is_hijack_guard {
                if owner_guard.relationship_to(candidate) != Relationship::Enemies {
                    return false;
                }
                return TheActionManager::can_enter_object(
                    &owner_guard,
                    candidate,
                    CommandSourceType::FromAi,
                    CanEnterType::DontCheckCapacity,
                ) && TheActionManager::can_hijack_vehicle(
                    &owner_guard,
                    candidate,
                    CommandSourceType::FromAi,
                );
            }

            if owner_guard.relationship_to(candidate) != Relationship::Neutral {
                return false;
            }
            return TheActionManager::can_enter_object(
                &owner_guard,
                candidate,
                CommandSourceType::FromAi,
                CanEnterType::DontCheckCapacity,
            );
        }

        if owner_guard.relationship_to(candidate) != Relationship::Enemies {
            return false;
        }
        matches!(
            owner_guard.get_able_to_attack_specific_object(
                AbleToAttackType::NewTarget,
                candidate,
                CommandSourceType::FromAi,
            ),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        )
    })
}

impl ExitConditions {
    pub fn new() -> Self {
        Self {
            conditions_to_consider: 0,
            center: Coord3D::new(0.0, 0.0, 0.0),
            radius_sqr: 0.0,
            attack_give_up_frame: 0,
        }
    }

    pub fn should_exit(&self, machine: &StateMachine) -> bool {
        // Wave 428: empty dual-world → false.
        if dual_world_registry_unavailable() {
            return false;
        }

        let goal_object_id = machine.get_goal_object_id();

        if goal_object_id == crate::common::INVALID_ID {
            return (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_NO_UNIT_FOUND)
                != 0;
        }

        if (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_EXPIRED_DURATION) != 0 {
            if machine.get_current_frame() >= self.attack_give_up_frame {
                return true;
            }
        }

        if (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_OUTSIDE_RADIUS) != 0 {
            if let Some(outside) =
                crate::object::registry::OBJECT_REGISTRY.with_object(goal_object_id, |obj_ref| {
                    let obj_pos = obj_ref.get_position();
                    let delta = Coord3D::new(
                        obj_pos.x - self.center.x,
                        obj_pos.y - self.center.y,
                        0.0, // Don't account for Z in distance calculation
                    );
                    Vector3Ext::length_sqr(&delta) > self.radius_sqr
                })
            {
                if outside {
                    return true;
                }
            }
        }

        false
    }

    pub fn should_exit_for_goal(&self, goal_object_id: ObjectID, frame: u32) -> bool {
        if dual_world_registry_unavailable() {
            return false;
        }
        if goal_object_id == crate::common::INVALID_ID {
            return (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_NO_UNIT_FOUND)
                != 0;
        }
        if (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_EXPIRED_DURATION) != 0
            && frame >= self.attack_give_up_frame
        {
            return true;
        }
        if (self.conditions_to_consider & exit_conditions::ATTACK_EXIT_IF_OUTSIDE_RADIUS) != 0 {
            if let Some(true) =
                crate::object::registry::OBJECT_REGISTRY.with_object(goal_object_id, |obj_ref| {
                    let obj_pos = obj_ref.get_position();
                    let delta =
                        Coord3D::new(obj_pos.x - self.center.x, obj_pos.y - self.center.y, 0.0);
                    Vector3Ext::length_sqr(&delta) > self.radius_sqr
                })
            {
                return true;
            }
        }
        false
    }

    pub fn set_conditions(&mut self, conditions: u32) {
        self.conditions_to_consider = conditions;
    }

    pub fn set_center(&mut self, center: Coord3D) {
        self.center = center;
    }

    pub fn set_radius_sqr(&mut self, radius_sqr: f32) {
        self.radius_sqr = radius_sqr;
    }

    pub fn set_attack_give_up_frame(&mut self, frame: u32) {
        self.attack_give_up_frame = frame;
    }
}
