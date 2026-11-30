use super::*;

fn weapon_set_lock_share_from_definition(
    definition: &crate::assets::ObjectDefinition,
    condition: &str,
) -> Option<bool> {
    let set = definition.weapon_sets.iter().find(|set| {
        set.conditions.iter().any(|row| {
            row.split(|ch: char| ch.is_ascii_whitespace() || matches!(ch, ',' | '|'))
                .any(|token| {
                    let token = token.trim().trim_start_matches("WEAPONSET_");
                    token.eq_ignore_ascii_case(condition)
                })
        })
    })?;
    Some(set.attributes.iter().any(|(key, value)| {
        (key.eq_ignore_ascii_case("WeaponLockSharedAcrossSets")
            || key.eq_ignore_ascii_case("ShareWeaponLock"))
            && matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "yes" | "true" | "1"
            )
    }))
}

#[cfg(test)]
mod receiving_weapon_set_tests {
    use super::weapon_set_lock_share_from_definition;

    #[test]
    fn same_named_definitions_keep_their_own_lock_policy() {
        let definition = |enabled: &str| {
            let mut object = crate::assets::ObjectDefinition::new("SameUnit".into());
            object.weapon_sets.push(crate::assets::WeaponSetDefinition {
                conditions: vec!["WEAPONSET_VETERAN".into()],
                attributes: [("WeaponLockSharedAcrossSets".into(), enabled.into())].into(),
                ..Default::default()
            });
            object
        };
        let first = definition("Yes");
        let second = definition("No");
        assert_eq!(
            weapon_set_lock_share_from_definition(&first, "VETERAN"),
            Some(true)
        );
        assert_eq!(
            weapon_set_lock_share_from_definition(&second, "VETERAN"),
            Some(false)
        );
        assert_eq!(weapon_set_lock_share_from_definition(&first, "ELITE"), None);
    }
}

impl Object {
    /// Remaining distance along the optimized route, without copying waypoints.
    pub(crate) fn route_distance(
        path: &crate::game_logic::pathfinding::PathRoute,
        start: Option<usize>,
        pos: Vec3,
        flight: bool,
    ) -> f32 {
        let mut points = path.iter_from_raw(start).map(|(_, node)| &node.position);
        let Some(first) = points.next().copied() else { return 0.0 };
        if points.next().is_none() {
            return (Vec3::new(pos.x, 0.0, pos.z) - Vec3::new(first.x, 0.0, first.z)).length();
        }
        let pairs = || {
            let points = || path.iter_from_raw(start).map(|(_, node)| &node.position);
            points().zip(points().skip(1))
        };
        if flight {
            return pairs().map(|(a, b)| {
                let delta = Vec3::new(b.x - a.x, 0.0, b.z - a.z);
                let length = delta.length();
                if length <= 1.0e-8 { 0.0 } else {
                    ((b.x - pos.x) * delta.x + (b.z - pos.z) * delta.z).max(0.0) / length
                }
            }).sum();
        }
        let mut best_distance = f32::MAX;
        let mut best_index = 0;
        let mut best_t = 0.0;
        for (index, (a, b)) in pairs().enumerate() {
            let dx = b.x - a.x;
            let dz = b.z - a.z;
            let len2 = dx * dx + dz * dz;
            let t = if len2 <= 1.0e-8 { 0.0 } else {
                (((pos.x - a.x) * dx + (pos.z - a.z) * dz) / len2).clamp(0.0, 1.0)
            };
            let x = pos.x - (a.x + dx * t);
            let z = pos.z - (a.z + dz * t);
            let d2 = x * x + z * z;
            if d2 < best_distance {
                best_distance = d2;
                best_index = index;
                best_t = t;
            }
        }
        let remaining: f32 = pairs().enumerate().skip(best_index).map(|(index, (a, b))| {
            let length = ((b.x - a.x).powi(2) + (b.z - a.z).powi(2)).sqrt();
            if index == best_index { (1.0 - best_t) * length } else { length }
        }).sum();
        let off = best_distance.sqrt();
        if off > remaining && remaining > 1.0 { off } else { remaining }
    }

    /// WaveGuideUpdate audio observes this object's admitted definition and
    /// updates only its runtime clock/latches. No template or RNG registry.
    pub(crate) fn tick_wave_guide_audio(
        &mut self,
        random: &game_engine::common::random_value::SessionRandom,
        frame: u32,
    ) -> (Option<String>, Option<String>) {
        let Some(audio) = self.thing.template.wave_guide_audio.as_ref() else {
            return (None, None);
        };
        let Some(state) = self.wave_guide_data.as_mut() else {
            return (None, None);
        };
        crate::game_logic::host_wave_guide::wave_guide_audio_tick(state, audio, random, frame)
    }

    /// Explicit temporary exit movement suspending this object's Guard machine.
    pub(crate) fn has_guard_quick_exit_overlay(&self) -> bool {
        self.ai_state() == AIState::Moving
            && self.unit_ai_runtime.guard_phase().is_some()
            && self.unit_ai_runtime.quick_exit_deadline().is_some()
            && self.can_path_through_units
            && !self.adjust_destinations()
    }

    /// Native Panic and Guard Return update before the locomotor pass.
    /// Preserve their completed paths until the
    /// next state update can observe the same last-node success that C++
    /// `AIInternalMoveToState::update` returns before `doLocomotor`.
    pub(crate) fn has_active_selected_follow_path(&self) -> bool {
        self.unit_ai_runtime.follow_path_index().is_some() && !self.has_temporary_ai_move()
    }

    pub(crate) fn needs_internal_move_arrival_observation(&self) -> bool {
        self.has_active_selected_follow_path()
            || self.has_guard_quick_exit_overlay()
            || self.ai_state() == AIState::Panic
            || matches!(
                self.unit_ai_runtime.guard_phase(),
                Some(generals_sim::object::ai::GuardPhase::Return { .. })
            ) && matches!(
                self.ai_state(),
                AIState::GuardingArea | AIState::GuardingObject
            )
    }

    pub(crate) fn finish_locomotor_path_leg(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        match generals_sim::object::locomotor::select_locomotor_path_leg_finish(
            self.has_active_selected_follow_path(),
            self.needs_internal_move_arrival_observation(),
        ) {
            generals_sim::object::locomotor::LocomotorPathLegFinish::ClearTargetAndBraking => {
                self.movement.target_position = None;
                self.is_braking = false;
            }
            generals_sim::object::locomotor::LocomotorPathLegFinish::ObservedInternalMoveArrival => {
                self.movement.target_position = None;
                self.movement.velocity = glam::Vec3::ZERO;
                self.set_status_moving(false);
                self.is_braking = false;
            }
            generals_sim::object::locomotor::LocomotorPathLegFinish::StopMoving => {
                self.stop_moving(audio);
            }
        }
    }

    pub fn tick_timers(&mut self, dt: f32, audio: &mut crate::game_logic::ObjectAudio<'_>) -> bool {
        if self.cheer_timer > 0.0 {
            self.cheer_timer -= dt;
            if self.cheer_timer <= 0.0 {
                self.cheer_timer = 0.0;
            }
        }

        if self.prone_timer > 0.0 {
            self.prone_timer -= dt;
            if self.prone_timer <= 0.0 {
                self.prone_timer = 0.0;
                if let Some(bit) =
                    crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                        "PRONE",
                    )
                {
                    self.model_condition_bits &= !(1u128 << bit);
                    // Wave 487: clear prone model bit into GW.
                }
            }
        }

        if self.emoticon_frames_left > 0 {
            // dt is seconds; logic is 30Hz — consume fractional frames.
            let frames = (dt * 30.0).max(0.0);
            let next = self.emoticon_frames_left as f32 - frames;
            if next <= 0.0 {
                self.emoticon_frames_left = 0;
                self.emoticon_name.clear();
            } else {
                self.emoticon_frames_left = next.ceil() as i32;
            }
        }

        let was_ready = self.special_power_ready;
        // C++ SpecialPowerModule::getReadyFrame residual: while isDisabled (or
        // pauseCountdown), availableOnFrame slides with the logic frame — countdown
        // does not advance. SharedNSync player timers are separate and keep ticking.
        let freeze_special_power = self.is_disabled();
        // Under SPECIAL_POWER_AUTHORITY+shadow, GameWorld sole-ticks countdown;
        // host only refreshes ready aggregate after writeback (Wave 618 ready-log).

        if dt > 0.0 && !freeze_special_power {
            for (remaining, paused) in self.authored_special_power_timers.values_mut() {
                if *paused == 0 {
                    *remaining = (*remaining - dt).max(0.0);
                }
            }
        }
        if dt > 0.0 && !freeze_special_power && !self.special_power_cooldowns.is_empty() {
            let paused: Vec<_> = self
                .special_power_cooldowns
                .keys()
                .filter(|power| self.is_special_power_countdown_paused(power))
                .cloned()
                .collect();
            for (power, rem) in &mut self.special_power_cooldowns {
                if !paused.iter().any(|p| p == power) {
                    *rem = (*rem - dt).max(0.0);
                }
            }
        }
        // Legacy single-timer residual (older paths / saves).
        if dt > 0.0 && !freeze_special_power && self.special_power_cooldown_remaining > 0.0 {
            self.special_power_cooldown_remaining =
                (self.special_power_cooldown_remaining - dt).max(0.0);
        }
        self.refresh_special_power_aggregate_cooldown();
        let became_ready = !was_ready && self.special_power_ready;
        became_ready
    }

    /// C++ MissileLauncherBuildingUpdate::update — door bits keyed to ready-frame.
    /// Returns `(DoorOpenIdleAudio play, stop)` for GameLogic to queue.
    pub fn tick_missile_launcher_building(&mut self, now: u32) -> (Option<String>, bool) {
        self.tick_missile_launcher_building_with_fx(now, &mut Self::standalone_object_fx)
    }

    pub(in crate::game_logic) fn tick_missile_launcher_building_with_fx(
        &mut self,
        now: u32,
        dispatch: &mut dyn FnMut(&str, &Object, bool),
    ) -> (Option<String>, bool) {
        if self.status.under_construction {
            return (None, false);
        }
        use crate::game_logic::host_missile_launcher_building_update::{
            HostMissileLauncherBuildingUpdateData, missile_launcher_ini_for_template,
            missile_launcher_special_power,
        };
        if self.missile_launcher_building.is_none() {
            let Some(ini) = missile_launcher_ini_for_template(&self.template_name) else {
                return (None, false);
            };
            self.missile_launcher_building =
                Some(HostMissileLauncherBuildingUpdateData::from_ini(ini));
        }
        let power = missile_launcher_special_power(&self.template_name);
        let (ready_frame, is_ready) = if let Some(power) = power.as_ref() {
            let rem = self.special_power_countdown_seconds(power);
            let ready = rem <= 0.0 && self.is_special_power_ready(power);
            let ready_frame = if ready {
                now
            } else {
                now.saturating_add((rem * 30.0).ceil() as u32)
            };
            (ready_frame, ready)
        } else {
            (0, false)
        };
        let Some(data) = self.missile_launcher_building.as_mut() else {
            return (None, false);
        };
        let before = data.door_state;
        data.update(now, ready_frame, is_ready);
        // Leftover `TheFXList::do_fx_at_position` on every door-state enter
        // (C++ `FXList::doFXPos` at the building). `pending_fx` is the name.
        let pending_fx = data.pending_fx.take();
        let pending_idle = data.pending_idle_audio.take();
        let stop_idle = std::mem::take(&mut data.stop_idle_audio);
        if data.door_state != before || data.pending_initiate {
            // pending_initiate is consumed inside update; bits still need apply.
        }
        self.apply_missile_launcher_door_bits();
        if let Some(fx) = pending_fx {
            if !fx.is_empty() && !fx.eq_ignore_ascii_case("None") {
                dispatch(&fx, self, false);
            }
        }
        (pending_idle, stop_idle)
    }

    fn apply_missile_launcher_door_bits(&mut self) {
        use crate::game_logic::host_enum_table_residual::{
            door_1_closing_model_bit, door_1_opening_model_bit, door_1_waiting_open_model_bit,
            door_1_waiting_to_close_model_bit,
        };
        use crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherDoorState;
        let Some(state) = self
            .missile_launcher_building
            .as_ref()
            .map(|d| d.door_state)
        else {
            return;
        };
        let open_b = door_1_opening_model_bit();
        let wait_b = door_1_waiting_open_model_bit();
        let wait_close_b = door_1_waiting_to_close_model_bit();
        let close_b = door_1_closing_model_bit();
        self.model_condition_bits &= !(1u128 << open_b);
        self.model_condition_bits &= !(1u128 << wait_b);
        self.model_condition_bits &= !(1u128 << wait_close_b);
        self.model_condition_bits &= !(1u128 << close_b);
        match state {
            HostMissileLauncherDoorState::Opening => {
                self.model_condition_bits |= 1u128 << open_b;
            }
            HostMissileLauncherDoorState::Open => {
                self.model_condition_bits |= 1u128 << wait_b;
            }
            HostMissileLauncherDoorState::WaitingToClose => {
                self.model_condition_bits |= 1u128 << wait_close_b;
            }
            HostMissileLauncherDoorState::Closing => {
                self.model_condition_bits |= 1u128 << close_b;
            }
            HostMissileLauncherDoorState::Closed => {}
        }
    }

    pub fn update_construction(&mut self, dt: f32) {
        if self.status.under_construction {
            let build_rate = 1.0 / self.thing.template.build_time;
            self.construction_percent += build_rate * dt;

            // C++ DozerAIUpdate.cpp:1708+526: start 1 HP, then
            // +maxHealth / framesToBuild each logic frame — including the
            // completing frame. Completion (cpp:536-561) does not snap HP.
            let frames = (self.thing.template.build_time * 30.0).max(1.0);
            let per_frame = self.health.maximum / frames;
            let logic_frames = (dt * 30.0).max(0.0);
            let target =
                (self.health.current.max(1.0) + per_frame * logic_frames).min(self.health.maximum);
            self.internal_change_health(target - self.health.current);

            if self.construction_percent >= 1.0 {
                self.construction_percent = 1.0;
                self.set_status_under_construction(false);
            }
        }
    }

    /// Leftover unused `UnitAIUpdate::get_locomotor_distance_to_goal` 3D gate:
    /// leftover `FLAG_CLOSE_ENOUGH_3D` or `KINDOF_PROJECTILE`.
    #[inline]
    pub fn host_uses_close_enough_dist_3d(&self) -> bool {
        self.close_enough_dist_3d
            || self.is_kind_of(KindOf::Projectile)
            || self.object_type == ObjectType::Projectile
    }

    /// Locomotor's authored arrival radius, with its original default.
    pub(in crate::game_logic) fn host_close_enough_dist(&self) -> f32 {
        generals_sim::object::locomotor::evaluate_close_enough_dist(self.close_enough_dist)
    }

    /// Leftover unused `get_locomotor_distance_to_goal` metric to `goal`.
    /// 3D only when leftover flag or projectile; else 2D / aircraft flight-dist.
    pub fn host_locomotor_distance_to_goal(&self, current: Vec3, goal: Vec3) -> f32 {
        let last = self.movement.path.last().copied().unwrap_or(goal);
        if self.host_uses_close_enough_dist_3d() {
            return current.distance(last);
        }
        let treat_as_aircraft = !crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(
            self,
        ) || matches!(self.loco_appearance, LocomotorAppearance::Hover)
            || self.path_extra_distance
                > generals_sim::pathfinding::PATHFIND_CLOSE_ENOUGH;
        if !treat_as_aircraft {
            let last = self.movement.path.last().copied().unwrap_or(goal);
            let ldx = last.x - current.x;
            let ldz = last.z - current.z;
            let straight = (ldx * ldx + ldz * ldz).sqrt();
            let along = if self.movement.path.is_empty() {
                straight
            } else {
                Self::route_distance(&self.movement.path, self.movement.path_cursor.previous().or(self.movement.path_cursor.current()), current, false)
            };
            // C++ AIUpdate.cpp:2496-2499. Straight line is to the last node.
            // Short or shorter-than-straight remainders use that line.
            let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
            if along < cell || along * along < straight * straight {
                return straight;
            }
            return along;
        }
        let last = self.movement.path.last().copied().unwrap_or(goal);
        let adx = last.x - current.x;
        let adz = last.z - current.z;
        let straight = (adx * adx + adz * adz).sqrt();
        let flight = if self.movement.path.is_empty() {
            straight
        } else {
            Self::route_distance(&self.movement.path, self.movement.path_cursor.previous().or(self.movement.path_cursor.current()), current, true)
        };
        // C++ overwrites goalPos with the last node before dx/dy (AIUpdate.cpp:2475-2488).
        if flight * flight > straight * straight {
            straight
        } else {
            flight
        }
    }

    /// C++ `AIFollowPathState`: length from the current goal to the next
    /// point, plus 4 cells when another point follows. Contact's 10 cells
    /// stay only while `is_attack_path` is still that approach.
    pub fn refresh_follow_path_extra_distance(&mut self) {
        if self.has_active_selected_follow_path() {
            return;
        }
        self.note_projectile_last_segment_precise_z();
        let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        if self.is_attack_path && (self.path_extra_distance - 10.0 * cell).abs() < 0.01 {
            return;
        }
        if self.is_exact_path {
            self.path_extra_distance = self.waypoint_link_extra_distance();
            return;
        }
        let path = &self.movement.path;
        let mut points = path.iter_from_raw(self.movement.path_cursor.current()).map(|(_, node)| &node.position);
        self.path_extra_distance = match (points.next(), points.next()) {
            (Some(goal), Some(next)) => {
                let dx = next.x - goal.x;
                let dz = next.z - goal.z;
                let mut offset = (dx * dx + dz * dz).sqrt();
                if points.next().is_some() {
                    offset += 4.0 * cell;
                }
                offset
            }
            _ => 0.0,
        };
    }

    /// C++ `AIFollowPathState`: a projectile on the last segment uses precise Z.
    fn note_projectile_last_segment_precise_z(&mut self) {
        if !self.is_kind_of(crate::game_logic::KindOf::Projectile) {
            return;
        }
        let on_last = !self.movement.path.is_empty()
            && self.movement.path_cursor.current()
                .and_then(|i| self.movement.path.node(i))
                .and_then(|node| node.next_optimized)
                .is_none();
        if on_last {
            self.set_precise_z_pos(true);
        }
    }

    /// C++ `AIFollowWaypointPathState::calcExtraPathDistance`: one tenth of a
    /// cell, plus the next five waypoint links.
    pub(crate) fn waypoint_link_extra_distance(&self) -> f32 {
        let cell = crate::game_logic::PATHFIND_CELL_SIZE_F_RESIDUAL;
        let path = &self.movement.path;
        let mut points = path.iter_from_raw(self.movement.path_cursor.current()).map(|(_, node)| &node.position);
        let mut extra = cell / 10.0;
        if let Some(mut cur) = points.next() {
            for next in points.take(5) {
                let dx = next.x - cur.x;
                let dz = next.z - cur.z;
                extra += (dx * dx + dz * dz).sqrt();
                cur = next;
            }
        }
        extra
    }
    pub fn update_movement(&mut self, dt: f32, audio: &mut crate::game_logic::ObjectAudio<'_>, frame: u32) {
        // C++ AIUpdate::doLocomotor returns immediately for KINDOF_IMMOBILE.
        if self.is_kind_of(KindOf::Immobile) {
            return;
        }
        if matches!(self.ai_state(), AIState::Docked | AIState::Garrisoned) {
            self.movement.target_position = None;
            self.movement.velocity = Vec3::ZERO;
            return;
        }

        // C++ Locomotor::setPhysicsOptions residual each move tick.
        self.set_locomotor_physics_options();

        // Stunned residual: no loco move while shock-stunned.
        if self.shock_stun_frames > 0 {
            return;
        }
        if self.locomotor_goal_type == LocoGoalType::Angle {
            // C++ doLocomotor ANGLE — Face leftover-marches via
            // locoUpdate_moveTowardsAngle; do not maintain/follow a path.
            return;
        }

        if matches!(self.ai_state(), AIState::AttackMoving) && self.target.is_some() {
            let dest_walk = self.requested_destination.map(|dest| {
                let near = |p: Vec3| {
                    let dx = p.x - dest.x;
                    let dz = p.z - dest.z;
                    dx * dx + dz * dz < 16.0
                };
                self.movement.path.last().copied().is_some_and(near)
                    || self.movement.target_position.is_some_and(near)
            });
            if dest_walk.unwrap_or(true) {
                self.movement.velocity = Vec3::ZERO;
                self.set_status_moving(false);
                return;
            }
        }

        // C++ Locomotor::fixInvalidPosition runs only inside
        // locoUpdate_moveTowardsPosition (Locomotor.cpp:968-977), i.e. with a
        // move goal. Idle objects take maintainCurrentPosition instead and
        // must not be nudged along their facing.
        if self.movement.target_position.is_some() && self.fix_invalid_position(frame) {
            return;
        }

        if self.movement.target_position.is_none() {
            // C++ maintainCurrentPosition when no move order.
            // ground_y unknown here — use current y as layer residual.
            let gy = self.get_position().y;
            let _ = self.loco_maintain_current_position(gy, dt, frame);
            return;
        }

        // Moving: invalidate maintain pos residual.
        self.maintain_pos_valid = false;
        // C++ locoUpdate_moveTowardsPosition applyMotiveForce(0) (Locomotor.cpp:1010-1014).
        self.apply_motive_force(glam::Vec3::ZERO, frame);

        if let Some(target_pos) = self.movement.target_position {
            let current_pos = self.get_position();
            let dx = target_pos.x - current_pos.x;
            let dz = target_pos.z - current_pos.z;
            let dist_2d = (dx * dx + dz * dz).sqrt();

            if dist_2d < 1.0e-4 {
                // Advance path or stop.
                let next_waypoint = if self.movement.has_next_path_node() {
                    self.movement.path_cursor.advance(&self.movement.path);
                    self.movement.current_path_position()
                } else {
                    None
                };
                if let Some(waypoint) = next_waypoint {
                    self.movement.target_position = Some(waypoint);
                    self.set_adjust_destinations(
                        if self.movement.path_cursor.current().and_then(|i| self.movement.path.node(i)).and_then(|n| n.next_optimized).is_some() {
                            false
                        } else {
                            crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self)
                        },
                    );
                    self.refresh_follow_path_extra_distance();
                } else if matches!(self.ai_state(), AIState::AttackMoving) {
                    self.movement.clear_path();
                    self.movement.target_position = None;
                    self.set_status_moving(false);
                } else {
                    if !matches!(self.ai_state(), AIState::Panic) {
                        self.note_waypoint_path_arrival();
                        self.ignored_obstacle_id = None;
                        self.queue_for_path_frame = 0;
                        self.set_locomotor_goal_none();
                    }
                    self.finish_locomotor_path_leg(audio);
                }
                return;
            }

            // C++ locoUpdate_moveTowardsPosition residual (treads-like host default).
            let max_speed = self.effective_max_speed().max(0.0);
            let mut desired_speed = max_speed * self.group_speed_factor.clamp(0.0, 1.0);
            // Cap by blocked speed residual (convert frame→sec: blocked is per-frame).
            if self.is_blocked && self.cur_max_blocked_speed.is_finite() {
                let blocked_per_sec = self.cur_max_blocked_speed * 30.0;
                desired_speed = desired_speed.min(blocked_per_sec);
            }

            // C++ moveTowardsPositionLegs only (Locomotor.cpp:1596-1598).
            if matches!(self.loco_appearance, LocomotorAppearance::LegsTwo) && self.downhill_only {
                let goal_y = self
                    .movement
                    .path_cursor.current()
                    .and_then(|i| self.movement.path.node(i))
                    .map(|p| p.position.y)
                    .unwrap_or(target_pos.y);
                if self.downhill_only_blocks_goal(current_pos.y, goal_y) {
                    return;
                }
            }

            // Legs wander residual: bias desired heading before rotate.
            let mut rotate_goal = target_pos;
            if matches!(
                self.loco_appearance,
                LocomotorAppearance::LegsTwo | LocomotorAppearance::Climber
            ) && self.wander_width_factor != 0.0
            {
                let actual = self.forward_speed_2d().abs();
                let wobble = self.tick_wander_angle_offset(actual);
                let us = self.get_position();
                let base = (-dz).atan2(dx) + wobble;
                rotate_goal = glam::Vec3::new(
                    us.x + base.cos() * 100.0,
                    us.y,
                    us.z + (-base.sin()) * 100.0,
                );
            }

            // C++ rotateTowardsPosition residual.
            let (_turning, angle_diff) = self.rotate_towards_position(rotate_goal, dt);

            // Appearance-specific speed residual (C++ moveTowardsPosition*).
            let quarter_pi = std::f32::consts::FRAC_PI_4;
            let mut angle_coeff = angle_diff.abs() / quarter_pi;
            if angle_coeff > 1.0 {
                angle_coeff = 1.0;
            }

            // Wheels: can only turn while moving — cap to minTurnSpeed when turning.
            if matches!(
                self.loco_appearance,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
            ) {
                let turn_speed = self.wheeled_turn_speed_floor();
                let small_turn = std::f32::consts::PI / 20.0;
                if angle_diff.abs() > small_turn && desired_speed > turn_speed {
                    desired_speed = turn_speed;
                }
                // Reverse residual when goal is behind and can_move_backward.
                if self.can_move_backward
                    && actual_speed_is_zero(self)
                    && angle_diff.abs() > std::f32::consts::FRAC_PI_2
                {
                    self.moving_backwards = true;
                }
                if self.moving_backwards && angle_diff.abs() < std::f32::consts::FRAC_PI_2 {
                    self.moving_backwards = false;
                }
            }

            let mut goal_speed = match self.loco_appearance {
                LocomotorAppearance::LegsTwo
                | LocomotorAppearance::Climber
                | LocomotorAppearance::Treads => (1.0 - angle_coeff) * desired_speed,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle => desired_speed,
                LocomotorAppearance::Hover
                | LocomotorAppearance::Wings
                | LocomotorAppearance::Thrust
                | LocomotorAppearance::Other => desired_speed,
            };

            // Braking residual near destination (unless NO_SLOW_DOWN).
            let signed_speed = self.forward_speed_2d();
            let actual_speed = signed_speed.abs();
            let braking = self.braking.max(1.0e-3);
            let slow_down_dist = if matches!(self.loco_appearance, LocomotorAppearance::Treads) {
                // Same signed actualSpeed as Locomotor.cpp:1186-1188.
                (signed_speed / 1.5) * (signed_speed / braking)
            } else {
                calc_slow_down_dist(actual_speed, self.min_speed.max(0.0), braking)
            };
            let approach_dist = dist_2d + self.path_extra_distance.max(0.0);
            // Treads near-goal tight turn (Locomotor.cpp:1190-1192), before IS_BRAKING.
            if matches!(self.loco_appearance, LocomotorAppearance::Treads)
                && dist_2d < 2.0 * PATHFIND_CELL_SIZE_F_RESIDUAL
                && angle_coeff > 0.05
            {
                goal_speed = self.forward_speed_2d() * 0.6;
            }
            if !self.no_slow_down_as_approaching_dest {
                if approach_dist < slow_down_dist && !self.is_braking {
                    self.is_braking = true;
                    self.braking_factor = 1.1;
                }
                if approach_dist > PATHFIND_CELL_SIZE_F_RESIDUAL
                    && approach_dist > 2.0 * slow_down_dist
                {
                    self.is_braking = false;
                    self.braking_factor = 1.0;
                }
                if self.is_braking {
                    if matches!(self.loco_appearance, LocomotorAppearance::Treads) {
                        // C++ Locomotor.cpp:1212-1219 uses signed actualSpeed.
                        let signed = signed_speed;
                        let tread_slow = slow_down_dist;
                        if tread_slow > approach_dist {
                            goal_speed = (signed - braking).max(0.0);
                        } else if tread_slow > approach_dist * 0.75 {
                            goal_speed = (signed - braking / 2.0).max(0.0);
                        } else {
                            goal_speed = signed;
                        }
                    } else {
                        let floor = self.min_speed.max(0.0);
                        goal_speed = goal_speed
                            .min(actual_speed * 0.85 / self.braking_factor.max(1.0))
                            .max(floor);
                    }
                }
            }

            // Wings/Thrust specialized residual (may set position itself).
            if matches!(self.loco_appearance, LocomotorAppearance::Thrust) {
                self.move_towards_thrust(target_pos, dist_2d, goal_speed, dt, frame);
                let _ = self.handle_behavior_z(self.get_position().y, Some(target_pos.y), frame);
            } else if matches!(self.loco_appearance, LocomotorAppearance::Wings) {
                // 2D other-like + preferred height via BehaviorZ.
                self.apply_forward_speed_force(goal_speed, dt, frame);
                let new_position = current_pos + self.movement.velocity * dt;
                self.set_position(new_position);
                let _ = self.handle_behavior_z(new_position.y, Some(target_pos.y), frame);
            } else {
                // Force/velocity apply residual (legs/wheels/treads/hover/other).
                self.apply_forward_speed_force(goal_speed, dt, frame);

                // Arm motive window so collide forces stay lateral while driving.
                if goal_speed.abs() > 0.1 {
                    self.motive_force_expires = frame.wrapping_add(MOTIVE_FRAMES_RESIDUAL);
                }

                // Position integrate (host dt seconds).
                let new_position = current_pos + self.movement.velocity * dt;
                self.set_position(new_position);

                // C++ handleBehaviorZ residual after loco XY step.
                let ground_y = new_position.y; // caller/physics motion step samples terrain
                let _ = self.handle_behavior_z(ground_y, Some(target_pos.y), frame);
            }

            // Arrival residual.
            // C++ Locomotor::getCloseEnoughDist after SET_STOPPING_DISTANCE
            // (`setCloseEnoughDist`, ignore values < 0.5). Host default 2.0
            // is the pre-script residual arrival band.
            // Leftover get_locomotor_distance_to_goal: 3D only when
            // CloseEnoughDist3D or KINDOF_PROJECTILE; else 2D / flight-dist.
            let arrive_dist = self
                .close_enough_dist
                .filter(|d| d.is_finite() && *d >= 0.5)
                .unwrap_or(2.0);
            let distance_to_target = self.host_locomotor_distance_to_goal(current_pos, target_pos);
            if distance_to_target < arrive_dist {
                let next_waypoint = if self.movement.has_next_path_node() {
                    self.movement.path_cursor.advance(&self.movement.path);
                    self.movement.current_path_position()
                } else {
                    None
                };
                if let Some(waypoint) = next_waypoint {
                    self.movement.target_position = Some(waypoint);
                    self.set_adjust_destinations(
                        if self.movement.path_cursor.current().and_then(|i| self.movement.path.node(i)).and_then(|n| n.next_optimized).is_some() {
                            false
                        } else {
                            crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self)
                        },
                    );
                    self.is_braking = false;
                    self.refresh_follow_path_extra_distance();
                } else {
                    if !matches!(self.ai_state(), AIState::Panic) {
                        self.note_waypoint_path_arrival();
                        self.ignored_obstacle_id = None;
                        self.queue_for_path_frame = 0;
                        self.set_locomotor_goal_none();
                    }
                    self.finish_locomotor_path_leg(audio);
                    self.is_braking = false;
                }
            }
        }
    }

    /// C++ SalvageCrateCollide::doWeaponSet residual.
    pub fn apply_salvage_weapon_upgrade(&mut self, frame: u32) {
        use generals_sim::weapon::WeaponSetType;

        let first = WeaponSetType::CrateUpgradeOne as u8;
        let second = WeaponSetType::CrateUpgradeTwo as u8;
        if self.test_weapon_condition(second) {
            return;
        }
        let receiving = self.thing().template.has_receiving_weapon_sets();
        if self.test_weapon_condition(first) {
            self.set_weapon_condition_at_frame(first, false, frame);
            self.set_weapon_condition_at_frame(second, true, frame);
        } else {
            self.set_weapon_condition_at_frame(first, true, frame);
        }
        if !receiving {
            // Legacy synthetic fixtures have no receiving WeaponSet rows.
            let crate_condition = if self.weapon_crate_upgrade() >= 2 {
                "CRATEUPGRADE_TWO"
            } else {
                "CRATEUPGRADE_ONE"
            };
            self.adopt_weapon_set_lock_share_for_condition(crate_condition);
            self.release_weapon_lock_on_set_change();
            if let Some(wname) = crate::game_logic::host_car_bomb::crateupgrade_primary_weapon(
                &self.template_name,
                self.weapon_crate_upgrade(),
            ) {
                if let Some(weapon) = crate::game_logic::thing::ThingTemplate::weapon_from_store(&wname)
                {
                    let _ = self.replace_weapon_set_slot(0, Some(weapon));
                }
            }
        }
    }

    /// C++ SalvageCrateCollide::doArmorSet residual.
    pub fn apply_salvage_armor_upgrade(&mut self) {
        if self.armor_crate_upgrade >= 2 {
            return;
        }
        self.armor_crate_upgrade = self.armor_crate_upgrade.saturating_add(1);
        self.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_ONE");
        self.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_TWO");
        let tag = if self.armor_crate_upgrade >= 2 {
            "ARMORSET_CRATEUPGRADE_TWO"
        } else {
            "ARMORSET_CRATEUPGRADE_ONE"
        };
        self.applied_upgrades.insert(tag.to_string());
        self.validate_armor_and_damage_fx();
    }

    /// C++ ActiveBody::validateArmorAndDamageFX + crate model bits.
    pub(crate) fn validate_armor_and_damage_fx(&mut self) {
        use crate::game_logic::host_enum_table_residual::{
            armorset_crateupgrade_one_model_bit, armorset_crateupgrade_two_model_bit,
        };
        let one = armorset_crateupgrade_one_model_bit();
        let two = armorset_crateupgrade_two_model_bit();
        self.model_condition_bits &= !(1u128 << one);
        self.model_condition_bits &= !(1u128 << two);
        match self.armor_crate_upgrade {
            1 => self.model_condition_bits |= 1u128 << one,
            n if n >= 2 => self.model_condition_bits |= 1u128 << two,
            _ => {}
        }
    }

    /// C++ ActiveBody::onVeterancyLevelChanged armor-set flag switch.
    fn set_veterancy_armor_set_flags(&mut self, level: VeterancyLevel) {
        self.armor_set_veteran = false;
        self.armor_set_elite = false;
        self.armor_set_hero = false;
        match level {
            VeterancyLevel::Rookie => {}
            VeterancyLevel::Veteran => self.armor_set_veteran = true,
            VeterancyLevel::Elite => self.armor_set_elite = true,
            VeterancyLevel::Heroic => self.armor_set_hero = true,
        }
    }

    /// C++ `Object::onVeterancyLevelChanged` exclusive WEAPONSET + WEAPONBONUSCONDITION.
    pub(crate) fn set_veterancy_weapon_set_flags(&mut self, level: VeterancyLevel, frame: u32) {
        // Object.cpp updates the WeaponSet after each set/clear call. Preserve
        // that transient order because changing rows resets live Weapon state.
        match level {
            VeterancyLevel::Rookie => {
                self.set_veterancy_weapon_flag(0, false, frame);
                self.set_veterancy_weapon_flag(1, false, frame);
                self.set_veterancy_weapon_flag(2, false, frame);
            }
            VeterancyLevel::Veteran => {
                self.set_veterancy_weapon_flag(0, true, frame);
                self.set_veterancy_weapon_flag(1, false, frame);
                self.set_veterancy_weapon_flag(2, false, frame);
            }
            VeterancyLevel::Elite => {
                self.set_veterancy_weapon_flag(0, false, frame);
                self.set_veterancy_weapon_flag(1, true, frame);
                self.set_veterancy_weapon_flag(2, false, frame);
            }
            VeterancyLevel::Heroic => {
                self.set_veterancy_weapon_flag(0, false, frame);
                self.set_veterancy_weapon_flag(1, false, frame);
                self.set_veterancy_weapon_flag(2, true, frame);
            }
        }
    }

    fn set_veterancy_weapon_flag(&mut self, index: u8, enabled: bool, frame: u32) {
        self.set_weapon_condition_at_frame(index, enabled, frame);
    }


    /// C++ WeaponSet::updateWeaponSet: unless the incoming set has
    /// WeaponLockSharedAcrossSets, release permanent lock and return to PRIMARY.
    pub(in crate::game_logic::object) fn release_weapon_lock_on_set_change(&mut self) {
        if self.thing.template.weapon_lock_shared_across_sets {
            return;
        }
        self.release_weapon_lock(WeaponLockType::LockedPermanently);
        self.set_active_weapon_slot(0);
    }

    /// C++ checks `WeaponTemplateSet::isWeaponLockSharedAcrossSets` on the *new* set.
    pub(in crate::game_logic::object) fn adopt_weapon_set_lock_share_for_condition(
        &mut self,
        condition: &str,
    ) {
        let sharing = if let Some(definition) = &self.thing.template.receiving_object_definition {
            weapon_set_lock_share_from_definition(definition, condition)
        } else {
            let Some(manager) = crate::assets::get_asset_manager() else {
                return;
            };
            let Ok(guard) = manager.lock() else {
                return;
            };
            guard
                .get_object_definition(&self.template_name)
                .and_then(|definition| weapon_set_lock_share_from_definition(definition, condition))
        };
        if let Some(sharing) = sharing {
            self.thing.template.weapon_lock_shared_across_sets = sharing;
        }
    }

    /// C++ SalvageCrateCollide::doLevelGain residual.
    pub fn apply_salvage_level_gain(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) {
        self.apply_salvage_level_gain_in(audio, feedback, None, None);
    }

    pub(crate) fn apply_salvage_level_gain_in(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        use crate::game_logic::VeterancyLevel;
        let cur = self.experience.level;
        if matches!(cur, VeterancyLevel::Heroic) {
            return;
        }
        let need = match cur {
            VeterancyLevel::Rookie => self.thing.template.veterancy_xp_thresholds[0],
            VeterancyLevel::Veteran => self.thing.template.veterancy_xp_thresholds[1],
            VeterancyLevel::Elite => self.thing.template.veterancy_xp_thresholds[2],
            VeterancyLevel::Heroic => return,
        };
        let add = (need - self.experience.current).max(1.0);
        self.gain_experience_inner(add, health_bonus, audio, feedback, locomotors);
    }

    /// C++ ExperienceTracker::gainExpForLevel residual.
    ///
    /// Grants just enough XP to gain `levels` veterancy ranks (clamped to Heroic).
    /// `can_level_up` false skips (non-trainable residual).
    pub fn gain_exp_for_level(
        &mut self,
        levels: u8,
        can_level_up: bool,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) -> u8 {
        self.gain_exp_for_level_in(levels, can_level_up, audio, feedback, None, None)
    }

    pub(crate) fn gain_exp_for_level_in(
        &mut self,
        levels: u8,
        can_level_up: bool,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> u8 {
        if levels == 0 || !can_level_up {
            return 0;
        }
        use crate::game_logic::VeterancyLevel;
        let mut gained = 0u8;
        for _ in 0..levels {
            if matches!(self.experience.level, VeterancyLevel::Heroic) {
                break;
            }
            self.apply_salvage_level_gain_in(audio, feedback, health_bonus, locomotors);
            gained += 1;
        }
        gained
    }

    /// C++ ThingTemplate::isTrainable.
    pub fn is_trainable(&self) -> bool {
        self.thing.template.is_trainable
    }

    /// C++ ExperienceTracker::isAcceptingExperiencePoints.
    pub fn is_accepting_experience_points(&self) -> bool {
        self.is_trainable() || self.experience_sink.is_some()
    }

    /// C++ ExperienceTracker::getExperienceValue + UNDER_CONSTRUCTION gate.
    ///
    /// Ally / same-controller kills must pass `killer_is_ally_or_own = true`
    /// (C++ `getRelationship == ALLIES` and `controller == victimController`).
    pub fn kill_experience_value(&self) -> f32 {
        self.kill_experience_value_from_killer(false)
    }

    /// C++ ExperienceTracker::getExperienceValue(killer).
    pub fn kill_experience_value_from_killer(&self, killer_is_ally_or_own: bool) -> f32 {
        if killer_is_ally_or_own || self.status.under_construction {
            return 0.0;
        }
        self.thing
            .template
            .experience_value_for_level(self.experience.level)
    }

    /// C++ ThingTemplate::getSkillPointValue(victimLevel).
    /// Unset SkillPointValue uses ExperienceValue (`USE_EXP_VALUE_FOR_SKILL_VALUE`).
    pub fn kill_skill_point_value(&self) -> i32 {
        if self.status.under_construction {
            return 0;
        }
        self.thing
            .template
            .skill_point_value_for_level(self.experience.level)
    }

    /// C++ ExperienceTracker::setExperienceSink.
    pub fn set_experience_sink(&mut self, sink: Option<ObjectId>) {
        self.experience_sink = sink;
    }

    /// C++ Weapon.cpp:3021 / NeutronMissileUpdate.cpp:219: projectiles sink XP to launcher.
    pub fn note_producer(&mut self, source: ObjectId) {
        self.producer_id = Some(source);
        if self.is_kind_of(crate::game_logic::KindOf::Projectile) {
            self.set_experience_sink(Some(source));
        }
    }

    /// C++ ExperienceTracker::setExperienceScalar.
    pub fn set_experience_scalar(&mut self, scalar: f32) {
        self.experience_scalar = if scalar.is_finite() { scalar } else { 1.0 };
    }

    /// C++ ExperienceScalarUpgrade::upgradeImplementation (get + AddXPScalar).
    pub fn add_experience_scalar(&mut self, add: f32) {
        if add.is_finite() && add != 0.0 {
            self.set_experience_scalar(self.experience_scalar + add);
        }
    }

    pub fn gain_experience(
        &mut self,
        amount: f32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) {
        self.gain_experience_inner(amount, None, audio, feedback, None);
    }

    pub(crate) fn gain_experience_with_health_bonus_table(
        &mut self,
        amount: f32,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        self.gain_experience_inner(amount, Some(health_bonus), audio, feedback, locomotors);
    }

    fn gain_experience_inner(
        &mut self,
        amount: f32,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        let Some((previous_level, new_level)) = self.commit_experience_gain_for_world(amount, true)
        else {
            return;
        };
        self.apply_veterancy_bonuses_impl(
            previous_level,
            new_level,
            health_bonus,
            Some((audio, feedback)),
            locomotors,
            0,
        );
    }

    /// Commit the ExperienceTracker portion of addExperiencePoints before the
    /// receiving GameLogic runs Object::onVeterancyLevelChanged callbacks.
    /// Earned XP is retained across promotion; this deliberately does not
    /// replace it with the rank's minimum threshold.
    pub(crate) fn commit_experience_gain_for_world(
        &mut self,
        amount: f32,
        scale_for_bonus: bool,
    ) -> Option<(VeterancyLevel, VeterancyLevel)> {
        // C++ addExperiencePoints: untrainable objects keep no XP (sink
        // forwarding is handled by GameLogic::award_experience).
        if !self.is_trainable() {
            return None;
        }
        // C++ amountToGain *= m_experienceScalar when canScaleForBonus.
        let scalar = if scale_for_bonus
            && self.experience_scalar.is_finite()
            && self.experience_scalar > 0.0
        {
            self.experience_scalar
        } else {
            1.0
        };
        let amount = amount * scalar;
        if amount <= 0.0 || !amount.is_finite() {
            return None;
        }
        let projected = self.experience.current + amount;
        // ExperienceTracker.cpp updates points before onVeterancyLevelChanged.
        // This object's ledger is authoritative at every callback observation.
        self.experience.current = projected;

        // C++ parity: veterancy thresholds are per-template (Object::ExperienceValues
        // in INI).  Use template-defined thresholds, falling back to defaults.
        let thresholds = self.thing.template.veterancy_xp_thresholds;

        // Check for level up against the points already committed to this owner.
        let previous_level = self.experience.level;
        let new_level = if projected >= thresholds[2] {
            VeterancyLevel::Heroic
        } else if projected >= thresholds[1] {
            VeterancyLevel::Elite
        } else if projected >= thresholds[0] {
            VeterancyLevel::Veteran
        } else {
            VeterancyLevel::Rookie
        };

        if new_level != previous_level {
            self.experience.level = new_level;
            Some((previous_level, new_level))
        } else {
            None
        }
    }

    /// C++ parity (GameData.ini veterancy bonuses):
    ///   Veteran: +10% dmg, +20% RoF, +20% HP
    ///   Elite:   +20% dmg, +40% RoF, +30% HP
    ///   Heroic:  +30% dmg, +60% RoF, +50% HP
    /// Returns (health_multiplier, damage_multiplier, rof_multiplier).
    fn veterancy_bonuses(level: VeterancyLevel) -> (f32, f32, f32) {
        crate::game_logic::host_unit_training::veterancy_bonus_multipliers(level)
    }

    /// Wave 79: true when AdvancedTraining ExperienceScalar residual tag is present.
    pub fn has_advanced_training_xp_scalar(&self) -> bool {
        use crate::game_logic::host_unit_training::{
            UPGRADE_AMERICA_ADVANCED_TRAINING, is_advanced_training_upgrade,
        };
        self.has_upgrade_tag(UPGRADE_AMERICA_ADVANCED_TRAINING)
            || self.has_upgrade_tag("UpgradeAdvancedTraining")
            || self
                .applied_upgrades
                .iter()
                .any(|u| is_advanced_training_upgrade(u))
    }

    /// C++ `TheGlobalData->m_healthBonus[new] / m_healthBonus[old]`,
    /// using the receiving match's admitted GameData.
    fn veterancy_health_bonus_scale_from_table(
        table: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
    ) -> f32 {
        let idx = |level: VeterancyLevel| match level {
            VeterancyLevel::Rookie => 0usize,
            VeterancyLevel::Veteran => 1,
            VeterancyLevel::Elite => 2,
            VeterancyLevel::Heroic => 3,
        };
        table[idx(new_level)] / table[idx(previous_level)]
    }

    /// C++ ActiveBody::onVeterancyLevelChanged → setMaxHealth(..., PRESERVE_RATIO).
    fn apply_veterancy_max_health_scale(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
    ) {
        if previous_level == new_level {
            return;
        }
        // A detached Object has no session GameData; C++ GlobalData defaults
        // every health bonus to 1.0. Never discover another world's settings.
        let scale = health_bonus.map_or(1.0, |table| {
            Self::veterancy_health_bonus_scale_from_table(table, previous_level, new_level)
        });
        let old_max = if self.health.maximum > 0.0 {
            self.health.maximum
        } else {
            self.max_health.max(1.0)
        };
        let new_max = (old_max * scale).max(1.0);
        self.set_body_max_health_with_mode(new_max, super::MaxHealthChange::PreserveRatio);
    }

    #[cfg(test)]
    pub(crate) fn apply_veterancy_bonuses(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) {
        self.apply_veterancy_bonuses_in(previous_level, new_level, audio, feedback, None, None);
    }

    pub(crate) fn apply_veterancy_bonuses_in(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        self.apply_veterancy_bonuses_impl(
            previous_level,
            new_level,
            health_bonus,
            Some((audio, feedback)),
            locomotors,
            0,
        );
    }

    /// Rider/hijack transfers retain all Body/weapon state changes without
    /// authoring promotion audio or UI output (`provideFeedback = false`).
    pub(crate) fn apply_veterancy_bonuses_quiet_in(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        frame: u32,
    ) {
        self.apply_veterancy_bonuses_impl(
            previous_level,
            new_level,
            health_bonus,
            None,
            locomotors,
            frame,
        );
    }

    fn apply_veterancy_bonuses_impl(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        mut outputs: Option<(
            &mut crate::game_logic::ObjectAudio<'_>,
            &mut crate::game_logic::VeterancyFeedback<'_>,
        )>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        quiet_frame: u32,
    ) {
        // Standalone Object fallback. Live world producers with a receiving
        // callback continuation route giveUpgrade through GameLogic first.
        if let Some(name) = crate::game_logic::host_unit_training::veterancy_upgrade_name(new_level)
        {
            self.apply_upgrade_tag(name);
            let _ =
                crate::game_logic::host_upgrade_module_residuals::apply_locomotor_set_upgrade_in(
                    self, name, locomotors,
                );
        }

        self.apply_veterancy_bonuses_after_rank_upgrade_impl(
            previous_level,
            new_level,
            health_bonus,
            outputs,
            quiet_frame,
            false,
        );
    }

    /// Body half of C++ Object::onVeterancyLevelChanged, after the receiving
    /// GameLogic has completed the rank Upgrade callback.
    pub(crate) fn apply_veterancy_bonuses_after_rank_upgrade_in(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) {
        self.apply_veterancy_bonuses_after_rank_upgrade_impl(
            previous_level,
            new_level,
            Some(health_bonus),
            Some((audio, feedback)),
            0,
            true,
        );
    }

    /// Body half of C++ `onVeterancyLevelChanged(..., FALSE)`, after the
    /// receiving GameLogic has run rank Upgrade callbacks.
    pub(crate) fn apply_veterancy_bonuses_after_rank_upgrade_quiet_in(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        frame: u32,
    ) {
        self.apply_veterancy_bonuses_after_rank_upgrade_impl(
            previous_level,
            new_level,
            Some(health_bonus),
            None,
            frame,
            true,
        );
    }

    fn apply_veterancy_bonuses_after_rank_upgrade_impl(
        &mut self,
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        mut outputs: Option<(
            &mut crate::game_logic::ObjectAudio<'_>,
            &mut crate::game_logic::VeterancyFeedback<'_>,
        )>,
        quiet_frame: u32,
        defer_weapon_conditions: bool,
    ) {
        let frame = outputs
            .as_ref()
            .map(|(_, feedback)| feedback.logic_frame())
            .unwrap_or(quiet_frame);

        if let Some((audio, feedback)) = outputs.as_mut() {
            feedback.body_sound(self, previous_level, new_level, audio);
        }

        // C++ ActiveBody::setMaxHealth(m_maxHealth * (newBonus/oldBonus), PRESERVE_RATIO).
        // Scale the *current* body max so Composite Armor / difficulty HP survive rank-up.
        self.apply_veterancy_max_health_scale(previous_level, new_level, health_bonus);

        self.set_body_max_health(self.health.maximum.max(1.0));
        self.set_veterancy_armor_set_flags(new_level);
        self.validate_armor_and_damage_fx();
        if defer_weapon_conditions {
            return;
        }

        // C++ Object::onVeterancyLevelChanged: exclusive WEAPONSET + WEAPONBONUSCONDITION.
        self.set_veterancy_weapon_set_flags(new_level, frame);
        let (vet, elite, hero) = crate::game_logic::host_unit_training::veterancy_weapon_set_flags(new_level);
        self.weapon_bonus_veteran = vet;
        self.weapon_bonus_elite = elite;
        self.weapon_bonus_hero = hero;
        self.finish_veterancy_weapon_stats(previous_level, new_level);

        if let Some((audio, feedback)) = outputs.as_mut() {
            feedback.object_effects(self, previous_level, new_level, audio);
        }
    }

    pub(crate) fn finish_veterancy_weapon_stats(&mut self, previous_level: VeterancyLevel, new_level: VeterancyLevel) {
        let (_, old_damage_bonus, old_rof_bonus) = Self::veterancy_bonuses(previous_level);
        let (_, damage_bonus, rof_bonus) = Self::veterancy_bonuses(new_level);
        let rebound_authored = self.thing.template.has_receiving_weapon_sets()
            && self.selected_weapon_row_is_veterancy_specific();

        // In-place damage/ROF scale is the host residual for units that keep
        // the rookie WeaponSet. Authored VETERAN/ELITE/HERO sets already
        // replace the Weapon instances; GameData WeaponBonus then stacks at
        // fire time from the exclusive condition flags.
        if !rebound_authored {
            if let Some(weapon) = &mut self.weapon {
                let dmg_scale = if old_damage_bonus > 0.0 {
                    damage_bonus / old_damage_bonus
                } else {
                    1.0
                };
                weapon.damage *= dmg_scale;
                // C++ parity: RoF bonus reduces reload time (faster firing).
                // Scale relative to previous level so multi-level transitions work.
                let rof_scale = rof_bonus / old_rof_bonus;
                weapon.reload_time *= rof_scale;
            }
        }
    }

    /// C++ ExperienceTracker::setVeterancyLevel, including its default feedback.
    /// Equal levels preserve earned XP; a changed level resets to this actor's
    /// authored threshold, never another actor's current experience.
    pub(crate) fn begin_exact_veterancy_level_for_world_callback(
        &mut self,
        level: VeterancyLevel,
    ) -> Option<VeterancyLevel> {
        let previous = self.experience.level;
        if previous == level {
            return None;
        }
        self.experience.level = level;
        let thresholds = self.thing.template.veterancy_xp_thresholds;
        self.experience.current = match level {
            VeterancyLevel::Rookie => 0.0,
            VeterancyLevel::Veteran => thresholds[0],
            VeterancyLevel::Elite => thresholds[1],
            VeterancyLevel::Heroic => thresholds[2],
        };
        Some(previous)
    }

    pub(crate) fn set_exact_veterancy_level(
        &mut self,
        level: VeterancyLevel,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) -> bool {
        self.set_exact_veterancy_level_inner(level, None, audio, feedback, None)
    }

    pub(crate) fn set_exact_veterancy_level_with_health_bonus_table(
        &mut self,
        level: VeterancyLevel,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        self.set_exact_veterancy_level_inner(level, Some(health_bonus), audio, feedback, locomotors)
    }

    fn set_exact_veterancy_level_inner(
        &mut self,
        level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        let previous = self.experience.level;
        if previous == level {
            return false;
        }
        self.experience.level = level;
        let thresholds = self.thing.template.veterancy_xp_thresholds;
        self.experience.current = match level {
            VeterancyLevel::Rookie => 0.0,
            VeterancyLevel::Veteran => thresholds[0],
            VeterancyLevel::Elite => thresholds[1],
            VeterancyLevel::Heroic => thresholds[2],
        };
        self.apply_veterancy_bonuses_impl(
            previous,
            level,
            health_bonus,
            Some((audio, feedback)),
            locomotors,
            0,
        );
        true
    }

    /// C++ ExperienceTracker::setMinVeterancyLevel residual (VeterancyGainCreate).
    ///
    /// Never lowers rank. Seeds residual XP so gain_experience does not demote.
    /// Applies health / weapon bonuses when promoting.
    pub fn set_min_veterancy_level(
        &mut self,
        level: VeterancyLevel,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
    ) -> bool {
        self.set_min_veterancy_level_inner(level, None, audio, feedback, None)
    }

    pub(crate) fn set_min_veterancy_level_in(
        &mut self,
        level: VeterancyLevel,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        self.set_min_veterancy_level_inner(level, None, audio, feedback, locomotors)
    }

    pub(crate) fn set_min_veterancy_level_with_health_bonus_table(
        &mut self,
        level: VeterancyLevel,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        self.set_min_veterancy_level_inner(level, Some(health_bonus), audio, feedback, locomotors)
    }

    fn set_min_veterancy_level_inner(
        &mut self,
        level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        fn rank(level: VeterancyLevel) -> u8 {
            match level {
                VeterancyLevel::Rookie => 0,
                VeterancyLevel::Veteran => 1,
                VeterancyLevel::Elite => 2,
                VeterancyLevel::Heroic => 3,
            }
        }
        fn xp_seed(level: VeterancyLevel, thresholds: [f32; 3]) -> f32 {
            match level {
                VeterancyLevel::Rookie => 0.0,
                VeterancyLevel::Veteran => thresholds[0],
                VeterancyLevel::Elite => thresholds[1],
                VeterancyLevel::Heroic => thresholds[2],
            }
        }

        let previous = self.experience.level;
        let thresholds = self.thing.template.veterancy_xp_thresholds;
        // C++ ExperienceTracker.cpp:65-78: no-op unless promoting; on promotion
        // XP is assigned the template minimum for the new level.
        if rank(level) <= rank(previous) {
            return false;
        }
        self.experience.level = level;
        self.experience.current = xp_seed(level, thresholds);
        self.apply_veterancy_bonuses_impl(
            previous,
            level,
            health_bonus,
            Some((audio, feedback)),
            locomotors,
            0,
        );
        true
    }

    /// C++ `ExperienceTracker::setVeterancyLevel` used by
    /// `RiderChangeContain`.  Unlike `set_min_veterancy_level`, rider swaps
    /// may lower the bike back to Rookie before applying the new rider's rank,
    /// so this assigns the exact level and resets XP to this template's level
    /// threshold rather than carrying arbitrary source XP across templates.
    pub(crate) fn set_rider_change_veterancy_level(&mut self, level: VeterancyLevel) {
        self.set_rider_change_veterancy_level_at_frame(level, 0);
    }

    pub(crate) fn set_rider_change_veterancy_level_at_frame(
        &mut self,
        level: VeterancyLevel,
        frame: u32,
    ) {
        self.set_rider_change_veterancy_level_inner(level, None, None, frame);
    }

    pub(crate) fn set_rider_change_veterancy_level_with_health_bonus_table(
        &mut self,
        level: VeterancyLevel,
        health_bonus: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        frame: u32,
    ) {
        self.set_rider_change_veterancy_level_inner(level, Some(health_bonus), locomotors, frame);
    }

    fn set_rider_change_veterancy_level_inner(
        &mut self,
        level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        frame: u32,
    ) {
        let threshold = match level {
            VeterancyLevel::Rookie => 0.0,
            VeterancyLevel::Veteran => self.thing.template.veterancy_xp_thresholds[0],
            VeterancyLevel::Elite => self.thing.template.veterancy_xp_thresholds[1],
            VeterancyLevel::Heroic => self.thing.template.veterancy_xp_thresholds[2],
        };
        let previous = self.experience.level;
        self.experience.level = level;
        self.experience.current = threshold.max(0.0);
        if previous != level {
            self.apply_veterancy_bonuses_impl(
                previous,
                level,
                health_bonus,
                None,
                locomotors,
                frame,
            );
        }
    }
}
