//! C++ AIGuard state machine and guard-area scan behavior.
use super::super::super::*;
use generals_sim::object::ai::GuardPhase;
/// C++ AIGuardInnerState.
pub(super) const GUARD_CHASE_PHASE_INNER: GuardChasePhase = GuardChasePhase::Inner;
/// C++ AIGuardOuterState.
const GUARD_CHASE_PHASE_OUTER: GuardChasePhase = GuardChasePhase::Outer;
/// C++ AIGuardAttackAggressorState.
const GUARD_CHASE_PHASE_AGGRESSOR: GuardChasePhase = GuardChasePhase::Aggressor;
pub(crate) fn host_guard_xy_dist_sq(a: glam::Vec3, b: glam::Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    dx * dx + dz * dz
}

pub(crate) fn host_same_map_status_off(
    pos: glam::Vec3,
    world_min: glam::Vec3,
    world_max: glam::Vec3,
) -> bool {
    // C++ Object::isOffMap — playable extent, not cargo-plane residual 0..500.
    crate::game_logic::host_deliver_payload::is_off_map_residual(
        pos,
        world_min.x,
        world_min.z,
        world_max.x,
        world_max.z,
    )
}

#[cfg(test)]
/// C++ `AIGuardIdleState::update` per-axis 2-cell (`delta*delta > 4*cell^2`).
pub(crate) fn host_guardee_moved_beyond_return_threshold(
    prev: glam::Vec3,
    now: glam::Vec3,
) -> bool {
    generals_sim::object::ai::guard_anchor_moved(prev, now)
}

fn host_guard_area_stamp_expired(frame: u32, changed: u32, scan_rate: u32) -> bool {
    // C++ AIGuard.cpp:248-257: frame > frameObjectsChangedTriggerAreas + scanRate
    // (no zero special case; matches GameLogic ai/guard.rs:126-136).
    frame > changed.saturating_add(scan_rate)
}

impl GameLogic {
    fn note_host_guard_area_occupancy(
        &self,
        trigger: &game_engine::polygon_trigger::PolygonTrigger,
    ) -> bool {
        let name = trigger.get_trigger_name().as_str();
        let mut current = std::collections::BTreeSet::new();
        for (id, object) in self.objects.registered() {
            if Self::host_point_in_guard_area(trigger, object.get_position()) {
                current.insert(id.0);
            }
        }
        let mut occupancy = self.battle.area_queries.host_guard_area_occupancy.borrow_mut();
        if occupancy.get(name) != Some(&current) {
            occupancy.insert(name.to_owned(), current);
            return true;
        }
        false
    }

    pub(crate) fn host_named_guard_area_polygon(
        &self,
        name: &str,
    ) -> Option<(glam::Vec3, f32, game_engine::polygon_trigger::PolygonTrigger)> {
        let trigger = crate::lock_or_recover(&self.host_trigger_world)
            .trigger_area_by_canonical_name(name)?;
        // C++ PolygonTrigger::getCenterPoint uses the integer bounds midpoint.
        // Its terrain singleton belongs to this map; resolve the height through
        // this driving world instead of the compatibility polygon helper.
        let bounds = trigger.get_bounds();
        let x = (bounds.lo.x + bounds.hi.x) as f32 / 2.0;
        let z = (bounds.lo.y + bounds.hi.y) as f32 / 2.0;
        let y = self
            .terrain_height_at(glam::Vec3::new(x, 0.0, z))
            .unwrap_or(0.0);
        let center = glam::Vec3::new(x, y, z);
        let radius = trigger.get_radius();
        Some((center, radius, trigger))
    }

    fn host_point_in_guard_area(
        trigger: &game_engine::polygon_trigger::PolygonTrigger,
        pos: glam::Vec3,
    ) -> bool {
        trigger.point_in_trigger(&glam::Vec2::new(pos.x, pos.z))
    }

    /// C++ PartitionFilterRelationship borrows its owner and asks that exact
    /// object's relationship to each candidate. Missing owner provenance still
    /// retains the existing unbound-fixture faction fallback.
    pub(crate) fn host_guard_relationship(
        &self,
        owner: &Object,
        cand: &Object,
    ) -> game_engine::common::game_common::Relationship {
        use game_engine::common::game_common::Relationship;
        if owner.owner_player_id.is_some() && cand.owner_player_id.is_some() {
            return self.object_relationship(owner, cand);
        }
        if owner.is_undetected_defector() {
            return Relationship::Neutral;
        }
        if cand.is_undetected_defector() {
            return Relationship::Allies;
        }
        if owner.team == cand.team && owner.team != Team::Neutral {
            Relationship::Allies
        } else if owner.team == Team::Neutral || cand.team == Team::Neutral {
            Relationship::Neutral
        } else {
            Relationship::Enemies
        }
    }

    /// C++ `lookForInnerTarget`: polygon + flying + `ALLOW_ENEMIES`
    /// (EnterGuard: `ALLOW_NEUTRAL` + can-enter), using this world’s Teams.
    pub(super) fn scan_guard_inner_target(
        &self,
        object_id: ObjectId,
        scan_anchor: glam::Vec3,
        acquire_radius: f32,
        flying_only: bool,
        enter_guard: bool,
        hijack_guard: bool,
        polygon: Option<&game_engine::polygon_trigger::PolygonTrigger>,
    ) -> Option<ObjectId> {
        if acquire_radius <= 0.0 {
            return None;
        }
        if let Some(trigger) = polygon {
            let noted = self.note_host_guard_area_occupancy(trigger);
            if noted {
                self.battle.area_queries.frame_objects_changed_trigger_areas.set(self.timing.frame);
            }
            if host_guard_area_stamp_expired(
                self.timing.frame,
                self.battle.area_queries.frame_objects_changed_trigger_areas.get(),
                self.host_guard_enemy_scan_rate(),
            ) {
                return None;
            }
        }
        let (world_min, world_max) = self.world_bounds();
        let owner = self.objects.get(&object_id)?;
        let owner_off = host_same_map_status_off(owner.get_position(), world_min, world_max);
        let radius_sq = acquire_radius * acquire_radius;
        let mut best: Option<(ObjectId, f32)> = None;
        for (cand_id, cand) in self.objects.registered() {
            if *cand_id == object_id || !cand.is_alive() {
                continue;
            }
            let cand_pos = cand.get_position();
            if owner_off != host_same_map_status_off(cand_pos, world_min, world_max) {
                continue;
            }
            if let Some(trigger) = polygon {
                if !Self::host_point_in_guard_area(trigger, cand_pos) {
                    continue;
                }
            }
            let d_sq = host_guard_xy_dist_sq(scan_anchor, cand_pos);
            if d_sq > radius_sq {
                continue;
            }
            // C++ PartitionManager.cpp:5129-5132 (PartitionFilterIsFlying::allow):
            // check whether the candidate's active locomotor is airborne rather
            // than raw altitude/rappel status.
            if flying_only {
                let uses_air_loco = if cand.motion.locomotor.selected_locomotor_definition.is_some() {
                    cand.selected_locomotor_is_airborne()
                } else {
                    let surfaces = if cand.motion.locomotor.locomotor_surfaces != 0 {
                        cand.motion.locomotor.locomotor_surfaces
                    } else {
                        crate::game_logic::Object::default_locomotor_surfaces_for_template(
                            &cand.thing().template,
                        )
                    };
                    (surfaces & crate::game_logic::object::LOCO_SURFACE_AIR) != 0
                };
                if !uses_air_loco {
                    continue;
                }
            }
            use game_engine::common::game_common::Relationship;
            let rel = self.host_guard_relationship(owner, cand);
            if enter_guard {
                if hijack_guard {
                    if rel != Relationship::Enemies || !self.can_hijack_vehicle(object_id, cand) {
                        continue;
                    }
                } else if rel != Relationship::Neutral
                    || !self.can_unit_enter_normal_target(object_id, *cand_id)
                {
                    continue;
                }
            } else {
                if rel != Relationship::Enemies {
                    continue;
                }
                if !matches!(
                    self.get_able_to_attack_specific_object(
                        object_id,
                        *cand_id,
                        AbleToAttackType::NewTarget,
                        false,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
            }
            if best.map(|(_, bd)| d_sq < bd).unwrap_or(true) {
                best = Some((*cand_id, d_sq));
            }
        }
        best.map(|(id, _)| id)
    }

    /// End an interrupted C++ capture SpecialAbilityUpdate.  An order may be
    /// cancelled while approaching, unpacking, or preparing; in all cases the
    /// source must not retain a stale channel or `IS_USING_ABILITY` bit.
    fn host_guard_inner_outer_for(&self, object_id: ObjectId, guard_radius: f32) -> (f32, f32) {
        const GUARD_MIN_RADIUS: f32 = 80.0;
        let (std_inner, std_outer) = self.host_std_guard_ranges(object_id);
        let mood = self
            .objects
            .get(&object_id)
            .map(|o| o.orders.ai_attitude)
            .unwrap_or(0);
        let inner = if mood <= -2 {
            0.0
        } else if std_inner > 0.0 {
            std_inner
        } else if guard_radius > 0.0 {
            guard_radius
        } else {
            GUARD_MIN_RADIUS
        };
        let mut outer = if std_outer > 0.0 {
            std_outer
        } else {
            inner * 1.5
        };
        // C++ AIGuardOuterState::onEnter: range = max(vision, area->getRadius()).
        if let Some(name) = self
            .objects
            .get(&object_id)
            .and_then(|o| o.active_guard_area())
            .filter(|n| !n.is_empty())
        {
            if let Some((_, poly_r, _)) = self.host_named_guard_area_polygon(name) {
                if poly_r > outer {
                    outer = poly_r;
                }
            }
        }
        (inner, outer)
    }

    /// Restore the deadline established by C++ Guard Outer and Aggressor
    /// state entry after all saved objects have been admitted. The child
    /// attack state and its entry effects are not reconstructed here.
    pub(crate) fn restore_guard_chase_deadlines_after_load(&mut self) {
        let entries: Vec<_> =
            self.objects
                .registered_keys()
                .copied()
                .filter_map(|id| {
                    let object = self.objects.get(&id)?;
                    let phase = object.guard_chase_phase();
                    let root = object.unit_ai_runtime.root_state();
                    let nemesis = match (root, phase) {
                        (
                            AIState::GuardRetaliating,
                            GuardChasePhase::Outer | GuardChasePhase::RetaliateAggressor,
                        ) => object.guard_retaliate_victim(),
                        (
                            AIState::GuardingArea | AIState::GuardingObject,
                            GuardChasePhase::Outer,
                        ) if object.orders.guard_mode != GuardMode::WithoutPursuit => object.targeting.target,
                        (
                            AIState::GuardingArea | AIState::GuardingObject,
                            GuardChasePhase::Aggressor,
                        ) => object.condition.damage.last_damage_source.or(object.targeting.target),
                        _ => None,
                    }?;
                    self.objects.contains_key(&nemesis).then_some((id, phase))
                })
                .collect();
        for (id, phase) in entries {
            self.begin_guard_chase(id, phase);
        }
    }

    fn begin_guard_chase(&mut self, object_id: ObjectId, phase: GuardChasePhase) {
        let frames = self.host_guard_chase_unit_frames();
        let now = self.timing.frame;
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.set_guard_chase_phase(phase);
            o.set_guard_chase_give_up_frame(if phase == GUARD_CHASE_PHASE_INNER {
                None
            } else {
                Some(now.wrapping_add(frames))
            });
        }
    }

    fn begin_guard_chase_acquired(&mut self, object_id: ObjectId, target_id: ObjectId) {
        let (mut anchor, guard_radius) = {
            let Some(o) = self.objects.get(&object_id) else {
                return;
            };
            let anchor = if let Some(gid) = o.active_guard_target() {
                self.objects
                    .get(&gid)
                    .filter(|g| g.is_alive())
                    .map(|g| g.get_position())
                    .or(o.active_guard_position())
                    .unwrap_or_else(|| o.get_position())
            } else {
                o.active_guard_position()
                    .unwrap_or_else(|| o.get_position())
            };
            (anchor, o.orders.guard_radius)
        };
        if let Some(name) = self
            .objects
            .get(&object_id)
            .and_then(|o| o.active_guard_area())
            .filter(|n| !n.is_empty())
        {
            if let Some((c, _, _)) = self.host_named_guard_area_polygon(name) {
                anchor = c;
            }
        }
        let tgt_pos = self
            .objects
            .get(&target_id)
            .map(|t| t.get_position())
            .unwrap_or(anchor);
        let (inner, _) = self.host_guard_inner_outer_for(object_id, guard_radius);
        let phase = if inner > 0.0 && host_guard_xy_dist_sq(anchor, tgt_pos) > inner * inner {
            GUARD_CHASE_PHASE_OUTER
        } else {
            GUARD_CHASE_PHASE_INNER
        };
        self.begin_guard_chase(object_id, phase);
    }

    pub(super) fn engage_guard_target(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        aggressor: bool,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if self
            .objects
            .get(&object_id)
            .is_none_or(|unit| unit.unit_ai_runtime.machine_locked())
            || !matches!(
                self.get_able_to_attack_specific_object(
                    object_id,
                    target_id,
                    AbleToAttackType::NewTarget,
                    false,
                ),
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
            )
        {
            return Ok(false);
        }
        let replacing_attack = self.objects.get(&object_id).is_some_and(|unit| {
            unit.guard_chase_phase() != GuardChasePhase::None
                && unit.unit_ai_runtime.current_leaf_state() == AIState::Attacking
        });
        if replacing_attack {
            self.attack_state_exit(object_id);
            self.stop_attack_decision_aware(object_id);
            self.set_host_team_common_target(object_id, None);
        }
        if aggressor {
            self.begin_guard_chase(object_id, GUARD_CHASE_PHASE_AGGRESSOR);
        } else {
            self.begin_guard_chase_acquired(object_id, target_id);
        }
        if let Some(unit) = self.objects.get_mut(&object_id) {
            unit.set_force_attack(false);
        }
        let ok = self.attack_state_enter_with_effects(object_id, target_id, effects)?
            == AttackMachineResult::Continue;
        if ok {
            // C++ AIGuard.cpp:163,635-636: Return/Idle acquisition fails out to
            // AI_GUARD_INNER, so the nested Return/Idle continuation has exited.
            if let Some(runtime) = self.unit_ai_runtime_mut(object_id) {
                runtime.set_guard_phase(None);
            }
        } else {
            if self.objects.get(&object_id).is_some_and(|unit| {
                matches!(
                    unit.retained_ai_root_state(),
                    AIState::GuardingArea | AIState::GuardingObject
                )
            }) {
                self.end_guard_chase_attack(object_id);
            } else if let Some(unit) = self.objects.get_mut(&object_id) {
                unit.clear_guard_chase();
            }
        }
        Ok(ok)
    }

    pub(crate) fn end_guard_chase_attack(&mut self, object_id: ObjectId) {
        self.attack_state_exit(object_id);
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.clear_guard_chase();
        }
        self.stop_attack_decision_aware(object_id);
        // C++ Return/Idle onEnter re-seeds m_nextEnemyScanTime / m_nextReturnScanTime.
        if let Some(runtime) = self.unit_ai_runtime_mut(object_id) {
            runtime.set_guard_scan_deadline(None);
        }
        // C++ AIGuardInnerState::onExit / AttackAggressor::onExit:
        // getTeam()->setTeamTargetObject(NULL).
        self.set_host_team_common_target(object_id, None);
        // C++ INNER→OUTER→GET_CRATE→RETURN: InternalMoveTo the post.
        self.return_guard_to_post(object_id);
    }

    /// C++ AIGuardReturnState::onEnter — walk to guardee / polygon center / post.
    pub(crate) fn return_guard_to_post(&mut self, object_id: ObjectId) {
        let Some(o) = self.objects.get(&object_id) else {
            return;
        };
        let (goal, state) = if let Some(gid) = o.active_guard_target() {
            let pos = self
                .objects
                .get(&gid)
                .filter(|g| g.is_alive())
                .map(|g| g.get_position())
                .or(o.active_guard_position())
                .unwrap_or_else(|| o.get_position());
            (pos, AIState::GuardingObject)
        } else if let Some(name) = o.active_guard_area().filter(|n| !n.is_empty()) {
            let center = self
                .host_named_guard_area_polygon(name)
                .map(|(c, _, _)| c)
                .or(o.active_guard_position())
                .unwrap_or_else(|| o.get_position());
            (center, AIState::GuardingArea)
        } else if let Some(pos) = o.active_guard_position() {
            (pos, AIState::GuardingArea)
        } else {
            return;
        };
        // Guarding the spot under a parked chassis needs no path. Snapping
        // that spot to the grid can send it into a turn just to stand still.
        let can_move = o.can_move();
        let at_post = can_move && self.rules.motion_rules.enhanced() && o.road_chassis()
            && o.active_guard_target().is_none() && o.active_guard_area().is_none()
            && !o.motion.navigation.waiting_for_path && o.movement.path.is_empty()
            && o.movement.target_position.is_none()
            && o.movement.velocity.with_y(0.).length_squared() < 0.0001
            && host_guard_xy_dist_sq(o.get_position(), goal) < 0.0001
            && PathfindingGrid::is_doing_ground_movement_full(o);
        if at_post {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.set_ai_state(
                    state,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                o.unit_ai_runtime.set_machine_goal_position(goal);
            }
            self.idle_guard_at_post(object_id, None);
            return;
        }
        let deadline = self.guard_initial_scan_deadline(true);
        if !can_move {
            if let Some(runtime) = self.unit_ai_runtime_mut(object_id) {
                runtime.set_machine_goal_position(goal);
                runtime.enter_guard_return(goal, deadline);
            }
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.set_ai_state(
                    state,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            return;
        }
        let mut goal = goal;
        // C++ AIGuardReturnState::onEnter (AIGuard.cpp:618-622) pre-adjusts the
        // goal only under isDoingGroundMovement, then setAdjustsDestination(true)
        // and AIInternalMoveToState::onEnter clears it for an ultra-accurate
        // locomotor (AIStates.cpp:1601-1605).
        let ground = self
            .objects
            .get(&object_id)
            .is_some_and(|o| crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(o));
        if ground {
            self.adjust_guard_goal(object_id, &mut goal);
        }
        // computePath calls requestPath(&m_goalPosition, getAdjustsDestination())
        // so m_isFinalGoal follows adjustsDestination (AIStates.cpp:1583).
        self.note_move_to_request_path(object_id);
        let installed = self.path_approach_with_state(object_id, goal, state.clone());
        if let Some(o) = self.objects.get_mut(&object_id) {
            o.set_ai_state(
                state,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            o.unit_ai_runtime.set_machine_goal_position(goal);
            o.unit_ai_runtime.enter_guard_return(goal, deadline);
        }
        if installed {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.motion.blocking.ignored_obstacle_id = None;
            }
        }
    }

    /// C++ AIGuardInner / Outer / AttackAggressor ExitConditions while Attacking.
    pub(super) fn tick_guard_chase_exits(&mut self, object_id: ObjectId) -> bool {
        let snapshot = match self.objects.get(&object_id) {
            Some(o) if o.guard_chase_phase() != GuardChasePhase::None => (
                o.guard_chase_phase(),
                o.guard_chase_give_up_frame(),
                o.targeting.target,
                o.active_guard_position(),
                o.active_guard_target(),
                o.orders.guard_radius,
                o.orders.guard_mode,
            ),
            _ => return false,
        };
        let (phase, give_up, target_id, guard_pos, guard_tgt, guard_radius, guard_mode) = snapshot;
        let Some(tid) = target_id else {
            self.end_guard_chase_attack(object_id);
            return true;
        };
        let Some(tgt) = self.objects.get(&tid) else {
            self.end_guard_chase_attack(object_id);
            return true;
        };
        if !tgt.is_alive() || tgt.status.destroyed {
            self.end_guard_chase_attack(object_id);
            return true;
        }
        let tgt_pos = tgt.get_position();
        let mut anchor = if let Some(gid) = guard_tgt {
            self.objects
                .get(&gid)
                .filter(|g| g.is_alive())
                .map(|g| g.get_position())
                .or(guard_pos)
                .unwrap_or(tgt_pos)
        } else {
            guard_pos.unwrap_or(tgt_pos)
        };
        // C++ AIGuardOuterState::onEnter uses polygon center as the chase leash.
        if let Some(name) = self
            .objects
            .get(&object_id)
            .and_then(|o| o.active_guard_area())
            .filter(|n| !n.is_empty())
        {
            if let Some((c, _, _)) = self.host_named_guard_area_polygon(name) {
                anchor = c;
            }
        }
        let (inner, outer) = self.host_guard_inner_outer_for(object_id, guard_radius);
        let dist_sq = host_guard_xy_dist_sq(anchor, tgt_pos);
        let without_pursuit = matches!(guard_mode, crate::game_logic::GuardMode::WithoutPursuit);
        let now = self.timing.frame;
        match phase {
            GUARD_CHASE_PHASE_INNER => {
                if inner > 0.0 && dist_sq > inner * inner {
                    if without_pursuit {
                        // C++ AIGuardOuterState::onEnter GUARDMODE_GUARD_WITHOUT_PURSUIT → SUCCESS.
                        self.end_guard_chase_attack(object_id);
                        return true;
                    }
                    self.begin_guard_chase(object_id, GUARD_CHASE_PHASE_OUTER);
                    if outer > 0.0 && dist_sq > outer * outer {
                        self.end_guard_chase_attack(object_id);
                        return true;
                    }
                }
                false
            }
            GUARD_CHASE_PHASE_OUTER => {
                let mut give_up = give_up;
                if inner > 0.0 && dist_sq <= inner * inner {
                    let frames = self.host_guard_chase_unit_frames();
                    give_up = Some(now.wrapping_add(frames));
                    if let Some(o) = self.objects.get_mut(&object_id) {
                        o.set_guard_chase_give_up_frame(give_up);
                    }
                }
                if give_up.is_none_or(|deadline| now >= deadline) {
                    self.end_guard_chase_attack(object_id);
                    return true;
                }

                if outer > 0.0 && dist_sq > outer * outer {
                    self.end_guard_chase_attack(object_id);
                    return true;
                }
                false
            }
            GUARD_CHASE_PHASE_AGGRESSOR => {
                if give_up.is_none_or(|deadline| now >= deadline) {
                    self.end_guard_chase_attack(object_id);
                    return true;
                }
                if inner > 0.0 && dist_sq > inner * inner {
                    self.end_guard_chase_attack(object_id);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// C++ hasAttackedMeAndICanReturnFire — consume last attacker and engage.
    pub(super) fn try_guard_last_attacker(
        &mut self,
        object_id: ObjectId,
        team: Team,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let last = self
            .objects
            .get_mut(&object_id)
            .and_then(|o| o.consume_clearable_last_attacker());
        let Some(aid) = last else {
            return Ok(false);
        };
        if aid == object_id {
            return Ok(false);
        }
        let Some(atk) = self.objects.get(&aid) else {
            return Ok(false);
        };
        if !atk.is_alive() || atk.status.destroyed || !atk.is_targetable_by_enemy_of(team) {
            return Ok(false);
        }
        if !matches!(
            self.get_able_to_attack_specific_object(
                object_id,
                aid,
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
        ) {
            return Ok(false);
        }
        self.engage_guard_target(object_id, aid, true, effects)
    }

    /// C++ Idle/Return `m_nextEnemyScanTime`. First visit matches onEnter
    /// `now + GameLogicRandomValue(0, rate)`; later looks add the AIData rate.
    pub(crate) fn guard_acquire_scan_due(&mut self, object_id: ObjectId, returning: bool) -> bool {
        let rate = if returning {
            self.host_guard_enemy_return_scan_rate()
        } else {
            self.host_guard_enemy_scan_rate()
        };
        if self.unit_ai_runtime(object_id).is_none() {
            return false;
        }
        // Draw entry jitter only when the owning machine has no deadline.
        let now = self.timing.frame;
        let delay = if self
            .unit_ai_runtime(object_id)
            .and_then(|r| r.guard_scan_deadline())
            .is_none()
        {
            self.guard_initial_scan_deadline(returning)
                .wrapping_sub(now)
        } else {
            0
        };
        self.unit_ai_runtime_mut(object_id)
            .is_some_and(|runtime| runtime.guard_scan_due(now, rate, |_| delay))
    }

    fn guard_initial_scan_deadline(&mut self, returning: bool) -> u32 {
        let rate = if returning {
            self.host_guard_enemy_return_scan_rate()
        } else {
            self.host_guard_enemy_scan_rate()
        };
        let draw = self.timing.logic_random.next_u32();
        let delay = if rate == u32::MAX {
            draw
        } else {
            draw % (rate + 1)
        };
        self.timing.frame.wrapping_add(delay)
    }

    pub(super) fn guard_quick_exit_active(&self, id: ObjectId) -> bool {
        self.unit_ai_runtime(id)
            .and_then(|r| r.quick_exit_deadline())
            .is_some_and(|until| {
                self.timing.frame <= until
                    && self.objects.get(&id).is_some_and(|u| {
                        u.motion.collision.can_path_through_units
                            && !u.adjust_destinations()
                            && u.motion.blocking.ignored_obstacle_id.is_none()
                            && u.movement.path.len() >= 2
                    })
            })
    }

    /// Return scans before its InternalMove succeeds, then exits movement and
    /// enters Idle exactly once. An absent/cancelled path is never arrival.
    pub(super) fn finish_guard_return_if_arrived(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        // AIInternalMoveToState::update forces computePath when no shared
        // route remains. This is an update of the retained state, not entry:
        // its captured goal and enemy-scan deadline must survive quick exit.
        let repath = self.objects.get(&id).and_then(|unit| {
            if unit.can_move()
                && unit.movement.path.is_empty()
                && !unit.motion.navigation.waiting_for_path
                && matches!(
                    unit.ai_state(),
                    AIState::GuardingArea | AIState::GuardingObject
                )
            {
                match unit.unit_ai_runtime.guard_phase() {
                    Some(GuardPhase::Return { goal }) => Some((goal, unit.ai_state().clone())),
                    _ => None,
                }
            } else {
                None
            }
        });
        if let Some((goal, state)) = repath {
            if !self.path_approach_with_state(id, goal, state) {
                return;
            }
        }
        let Some(unit) = self.objects.get(&id) else {
            return;
        };
        if !matches!(
            unit.ai_state(),
            AIState::GuardingArea | AIState::GuardingObject
        ) {
            return;
        }
        let Some(GuardPhase::Return { goal }) = unit.unit_ai_runtime.guard_phase() else {
            return;
        };
        if !Self::host_internal_move_reached_goal(unit) {
            return;
        }
        let ultra_snap = unit.motion.locomotor.ultra_accurate
            && PathfindingGrid::is_doing_ground_movement_full(unit)
            && host_guard_xy_dist_sq(unit.get_position(), goal)
                < PATHFIND_CELL_SIZE_F_RESIDUAL * PATHFIND_CELL_SIZE_F_RESIDUAL;
        let anchor = unit
            .active_guard_target()
            .and_then(|gid| self.objects.get(&gid).map(|g| g.get_position()));
        if ultra_snap {
            let frame = self.timing.frame;
            if !self.set_owned_object_position_with_effects(id, goal, frame, effects) {
                return;
            }
        }
        self.apply_arrival_goal_snap(id, Some(goal));
        self.idle_guard_at_post(id, anchor);
    }

    fn idle_guard_at_post(&mut self, id: ObjectId, anchor: Option<glam::Vec3>) {
        let deadline = self.guard_initial_scan_deadline(false);
        let Some(unit) = self.objects.get_mut(&id) else {
            return;
        };
        unit.stop_moving(&mut crate::game_logic::ObjectAudio::queue(
            &mut self.queued_audio_events,
        ));
        unit.set_locomotor_goal_none();
        unit.motion.blocking.ignored_obstacle_id = None;
        // The original idle anchor has no initialized constructor value.
        // Use an explicit entry observation and persist it for safe continuation.
        unit.unit_ai_runtime.enter_guard_idle(deadline, anchor);
    }

    #[cfg(test)]
    /// C++ EnterGuard / HijackGuard: board instead of shooting.
    pub(crate) fn try_guard_enter_or_hijack(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        hijack: bool,
        team: Team,
    ) -> bool {
        self.try_guard_enter_or_hijack_with_effects(
            object_id,
            target_id,
            hijack,
            team,
            &mut Default::default(),
        )
    }

    pub(crate) fn try_guard_enter_or_hijack_with_effects(
        &mut self,
        object_id: ObjectId,
        target_id: ObjectId,
        hijack: bool,
        team: Team,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        if hijack {
            let legal = self.objects.get(&target_id).is_some_and(|t| {
                t.is_alive()
                    && t.is_targetable_by_enemy_of(team)
                    && t.is_kind_of(KindOf::Vehicle)
                    && !t.is_hijacked()
            });
            if !legal {
                return false;
            }
            let pos = self.objects.get(&target_id).map(|t| t.get_position());
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.targeting.target = Some(target_id);
                o.set_ai_state(
                    AIState::SpecialAbility,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            self.queue_pending_special_ability_with_effects(
                object_id,
                crate::game_logic::PendingSpecialAbility::Hijack { target_id },
                effects,
            );
            if let Some(pos) = pos {
                self.path_approach_with_state_ignoring(
                    object_id,
                    pos,
                    AIState::SpecialAbility,
                    Some(target_id),
                );
            }
            true
        } else if self.can_unit_enter_normal_target(object_id, target_id) {
            if let Some(o) = self.objects.get_mut(&object_id) {
                o.targeting.target = Some(target_id);
                o.set_order_target_with_operation(
                    Some(target_id),
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut effects.reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                o.set_ai_state(
                    AIState::Entering,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                // C++ AIEnterState::onEnter ignoreObstacle(goalObject).
                o.motion.blocking.ignored_obstacle_id = Some(target_id);
            }
            if let Some(pos) = self.objects.get(&target_id).map(|t| t.get_position()) {
                self.path_approach_with_state_ignoring(
                    object_id,
                    pos,
                    AIState::Entering,
                    Some(target_id),
                );
            }
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod guard_follow_threshold_tests {
    use super::host_guardee_moved_beyond_return_threshold;
    use crate::game_logic::host_repair::PATHFIND_CELL_SIZE_F;

    #[test]
    fn idle_follows_guardee_per_axis_two_cells_not_euclidean_four() {
        let post = glam::Vec3::ZERO;
        let x_only = glam::Vec3::new(PATHFIND_CELL_SIZE_F * 2.5, 0.0, 0.0);
        assert!(
            host_guardee_moved_beyond_return_threshold(post, x_only),
            "2.5 cells on X alone must return-to-post"
        );
        let diagonal_under =
            glam::Vec3::new(PATHFIND_CELL_SIZE_F * 1.5, 0.0, PATHFIND_CELL_SIZE_F * 1.5);
        assert!(
            !host_guardee_moved_beyond_return_threshold(post, diagonal_under),
            "1.5 cells on both ground axes stays idle"
        );
        let exactly_two = glam::Vec3::new(PATHFIND_CELL_SIZE_F * 2.0, 0.0, 0.0);
        assert!(
            !host_guardee_moved_beyond_return_threshold(post, exactly_two),
            "exactly 2 cells is not greater than 4*cell*cell"
        );
    }
}
