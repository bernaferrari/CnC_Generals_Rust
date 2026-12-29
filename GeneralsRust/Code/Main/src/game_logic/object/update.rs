use generals_game_domain::math::PortableMath as _;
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
        generals_sim::object::path_progression::route_distance(path, start, pos, flight)
    }

    /// WaveGuideUpdate audio observes this object's admitted definition and
    /// updates only its runtime clock/latches. No template or RNG registry.
    pub(crate) fn tick_wave_guide_audio(
        &mut self,
        random: &game_engine::common::random_value::SessionRandom,
        frame: u32,
    ) -> (Option<String>, Option<String>) {
        let Some(audio) = self.thing.template.audio.wave_guide_audio.as_ref() else {
            return (None, None);
        };
        let Some(state) = self.display.collapse.wave_guide_data.as_mut() else {
            return (None, None);
        };
        crate::game_logic::host_wave_guide::wave_guide_audio_tick(state, audio, random, frame)
    }

    /// Explicit temporary exit movement suspending this object's Guard machine.
    pub(crate) fn has_guard_quick_exit_overlay(&self) -> bool {
        self.ai_state() == AIState::Moving
            && self.unit_ai_runtime.guard_phase().is_some()
            && self.unit_ai_runtime.quick_exit_deadline().is_some()
            && self.motion.collision.can_path_through_units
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
            || self.unit_ai_runtime.linked_waypoint().is_some()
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
            self.has_active_selected_follow_path() || self.unit_ai_runtime.linked_waypoint().is_some(),
            self.needs_internal_move_arrival_observation(),
        ) {
            generals_sim::object::locomotor::LocomotorPathLegFinish::ClearTargetAndBraking => {
                self.movement.target_position = None;
                self.motion.locomotor.is_braking = false;
            }
            generals_sim::object::locomotor::LocomotorPathLegFinish::ObservedInternalMoveArrival => {
                self.movement.target_position = None;
                self.set_physical_velocity(glam::Vec3::ZERO);
                self.set_status_moving(false);
                self.motion.locomotor.is_braking = false;
            }
            generals_sim::object::locomotor::LocomotorPathLegFinish::StopMoving => {
                self.stop_moving(audio);
            }
        }
    }

    pub fn tick_timers(&mut self, dt: f32, audio: &mut crate::game_logic::ObjectAudio<'_>) -> bool {
        self.tick_timers_with_ready_modules(dt, audio).0
    }

    /// Tick object timers and return `(legacy_aggregate_became_ready, newly_ready_public_module_indices)`.
    ///
    /// C++ `InGameUI.cpp:3503-3617` tracks `m_evaReadyPlayed` independently per
    /// `SuperweaponInfo` (object × special-power module), skipping while
    /// `OBJECT_STATUS_UNDER_CONSTRUCTION`, firing once when `isReady && !m_evaReadyPlayed`,
    /// and resetting the latch whenever `!isReady`.
    #[inline]
    pub fn tick_timers_with_ready_modules(
        &mut self,
        dt: f32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> (bool, Vec<u32>) {
        let _ = audio;
        if self.display.appearance.cheer_timer <= 0.0
            && self.display.appearance.prone_timer <= 0.0
            && self.display.appearance.emoticon.frames_left <= 0
            && self.abilities.special_powers.authored_special_power_timers.is_empty()
            && self.abilities.special_powers.cooldowns.is_empty()
            && self.abilities.powers.special_power_cooldown_remaining <= 0.0
            && self.thing.template.powers.special_power_modules.is_empty()
            && self.abilities.powers.special_power_ready
            && !self.abilities.powers.eva_superweapon_ready_pending
            && !self.status.under_construction
        {
            return (false, Vec::new());
        }
        if self.display.appearance.cheer_timer > 0.0 {
            self.display.appearance.cheer_timer -= dt;
            if self.display.appearance.cheer_timer <= 0.0 {
                self.display.appearance.cheer_timer = 0.0;
            }
        }

        if self.display.appearance.prone_timer > 0.0 {
            self.display.appearance.prone_timer -= dt;
            if self.display.appearance.prone_timer <= 0.0 {
                self.display.appearance.prone_timer = 0.0;
                if let Some(bit) =
                    crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                        "PRONE",
                    )
                {
                    self.model_condition_bits &= !(1u128 << bit);
                }
            }
        }

        if self.display.appearance.emoticon.frames_left > 0 {
            // dt is seconds; logic is 30Hz — consume fractional frames.
            let frames = (dt * 30.0).max(0.0);
            let next = self.display.appearance.emoticon.frames_left as f32 - frames;
            if next <= 0.0 {
                self.display.appearance.emoticon = Default::default();
            } else {
                self.display.appearance.emoticon.frames_left = next.ceil() as i32;
            }
        }

        let was_ready = self.abilities.powers.special_power_ready;
        // C++ SpecialPowerModule readiness is `(m_pausedCount==0) && (frame >=
        // m_availableOnFrame)` — an absolute frame comparison. Object::setDisabled
        // calls pauseAllSpecialPowers(TRUE) for every disable type except HELD
        // (Object.cpp:2093-2101,2335-2344), and clearDisabled balances that
        // refcount on the re-enable edge (Object.cpp:2253-2256). Since this
        // port stores remaining seconds rather than an absolute ready frame,
        // the equivalent behavior is simply not to decrement recharge time
        // while any non-HELD disabled type is active. Explicit script/upgrade
        // pauses remain independent per-timer refcounts.

        let countdown_frozen = self.has_disabled_type_except_held();
        if dt > 0.0 && !countdown_frozen {
            if let Some(timers) = self.abilities.special_powers.present_mut() {
                for (remaining, paused) in timers.authored_special_power_timers.values_mut() {
                    if *paused == 0 {
                        *remaining = (*remaining - dt).max(0.0);
                    }
                }
            }
        }
        if dt > 0.0 && !countdown_frozen && !self.abilities.special_powers.cooldowns.is_empty() {
            let paused: Vec<_> = self
                .abilities.special_powers.cooldowns
                .keys()
                .filter(|power| self.is_special_power_countdown_paused(power))
                .cloned()
                .collect();
            for (power, rem) in &mut self.abilities.special_powers.cooldowns {
                if !paused.iter().any(|p| p == power) {
                    *rem = (*rem - dt).max(0.0);
                }
            }
        }
        // Legacy single-timer (older paths / saves).
        if dt > 0.0 && !countdown_frozen && self.abilities.powers.special_power_cooldown_remaining > 0.0 {
            self.abilities.powers.special_power_cooldown_remaining =
                (self.abilities.powers.special_power_cooldown_remaining - dt).max(0.0);
        }
        self.refresh_special_power_aggregate_cooldown();
        let mut ready_modules = Vec::new();
        if !self.status.under_construction {
            for module in &self.thing.template.powers.special_power_modules {
                if !module.public_timer || module.shared_n_sync {
                    continue;
                }
                let Some(&(remaining, paused)) =
                    self.abilities.special_powers.authored_special_power_timers.get(&module.source_index)
                else {
                    continue;
                };
                let is_ready = remaining <= 0.0 && paused == 0 && !countdown_frozen;
                if is_ready {
                    if self
                        .abilities.special_powers.authored_superweapon_eva_ready_played
                        .insert(module.source_index)
                    {
                        ready_modules.push(module.source_index);
                    }
                } else {
                    self.abilities.special_powers.authored_superweapon_eva_ready_played
                        .remove(&module.source_index);
                }
            }
        }
        // C++ InGameUI.cpp:3531-3536, 3554-3617: skip ready EVA while
        // OBJECT_STATUS_UNDER_CONSTRUCTION; latch pending so the first tick
        // after construction completes announces once instead of losing the edge.
        if self.status.under_construction {
            if self.abilities.powers.special_power_ready {
                self.abilities.powers.eva_superweapon_ready_pending = true;
            }
            return (false, ready_modules);
        }
        let became_ready =
            self.abilities.powers.special_power_ready && (!was_ready || self.abilities.powers.eva_superweapon_ready_pending);
        if became_ready || !self.abilities.powers.special_power_ready {
            self.abilities.powers.eva_superweapon_ready_pending = false;
        }
        (became_ready, ready_modules)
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
        use crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherBuildingUpdateData;
        if self.abilities.powers.missile_launcher_building.is_none() {
            let Some(ini) = self.missile_launcher_ini() else {
                return (None, false);
            };
            self.abilities.powers.missile_launcher_building =
                Some(Box::new(HostMissileLauncherBuildingUpdateData::from_ini(ini)));
        }
        let power = self.installed_missile_launcher_power();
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
        let Some(data) = self.abilities.powers.missile_launcher_building.as_mut() else {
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
            .abilities.powers.missile_launcher_building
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
            let build_rate = 1.0 / self.thing.template.construction.build_time;
            self.work.construction.percent += build_rate * dt;

            // C++ DozerAIUpdate.cpp:1708+526: start 1 HP, then
            // +maxHealth / framesToBuild each logic frame — including the
            // completing frame. Completion (cpp:536-561) does not snap HP.
            let frames = (self.thing.template.construction.build_time * 30.0).max(1.0);
            let per_frame = self.active_body_ledger.health.maximum / frames;
            let logic_frames = (dt * 30.0).max(0.0);
            let target =
                (self.active_body_ledger.health.current.max(1.0) + per_frame * logic_frames).min(self.active_body_ledger.health.maximum);
            self.internal_change_health(target - self.active_body_ledger.health.current);

            if self.work.construction.percent >= 1.0 {
                self.work.construction.percent = 1.0;
                self.set_status_under_construction(false);
            }
        }
    }

    /// Leftover unused `UnitAIUpdate::get_locomotor_distance_to_goal` 3D gate:
    /// leftover `FLAG_CLOSE_ENOUGH_3D` or `KINDOF_PROJECTILE`.
    #[inline]
    pub fn host_uses_close_enough_dist_3d(&self) -> bool {
        self.motion.navigation.close_enough_dist_3d
            || self.is_kind_of(KindOf::Projectile)
            || self.identity.object_type == ObjectType::Projectile
    }

    /// Locomotor's authored arrival radius, with its original default.
    pub(in crate::game_logic) fn host_close_enough_dist(&self) -> f32 {
        generals_sim::object::locomotor::evaluate_close_enough_dist(self.motion.navigation.close_enough_dist)
    }

    /// Leftover unused `get_locomotor_distance_to_goal` metric to `goal`.
    /// 3D only when leftover flag or projectile; else 2D / aircraft flight-dist.
    pub fn host_locomotor_distance_to_goal(&self, current: Vec3, goal: Vec3) -> f32 {
        generals_sim::object::path_progression::evaluate_locomotor_distance_to_goal(
            current,
            goal,
            &self.movement.path,
            self.movement.path_cursor,
            generals_sim::object::path_progression::LocomotorDistanceFacts {
                close_enough_dist_3d: self.host_uses_close_enough_dist_3d(),
                doing_ground_movement:
                    crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(self),
                hover_appearance: matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Hover),
                path_extra_distance: self.motion.navigation.path_extra_distance,
            },
        )
    }

    /// C++ `AIFollowPathState`: length from the current goal to the next
    /// point, plus 4 cells when another point follows. Contact's 10 cells
    /// stay only while `is_attack_path` is still that approach.
    pub fn refresh_follow_path_extra_distance(&mut self) {
        if self.unit_ai_runtime.linked_waypoint().is_some() {
            return;
        }
        let decision = generals_sim::object::path_progression::evaluate_follow_path_extra_distance(
            &self.movement.path,
            self.movement.path_cursor,
            generals_sim::object::path_progression::FollowPathExtraDistanceFacts {
                active_selected_follow_path: self.has_active_selected_follow_path(),
                is_projectile: self.is_kind_of(crate::game_logic::KindOf::Projectile),
                is_attack_path: self.motion.navigation.is_attack_path,
                is_exact_path: self.motion.navigation.is_exact_path,
                current_extra_distance: self.motion.navigation.path_extra_distance,
            },
        );
        if decision.latch_precise_z_pos {
            self.set_precise_z_pos(true);
        }
        self.motion.navigation.path_extra_distance = decision.extra_distance;
    }

    /// C++ `AIFollowWaypointPathState::calcExtraPathDistance`: one tenth of a
    /// cell, plus the next five waypoint links.
    pub(crate) fn waypoint_link_extra_distance(&self) -> f32 {
        generals_sim::object::path_progression::waypoint_link_extra_distance(
            &self.movement.path,
            self.movement.path_cursor,
        )
    }
    pub fn update_movement(&mut self, dt: f32, audio: &mut crate::game_logic::ObjectAudio<'_>, frame: u32) {
        // C++ AIUpdate::doLocomotor returns immediately for KINDOF_IMMOBILE.
        if self.is_kind_of(KindOf::Immobile) {
            return;
        }
        if matches!(self.ai_state(), AIState::Docked | AIState::Garrisoned) {
            self.movement.target_position = None;
            self.set_physical_velocity(Vec3::ZERO);
            return;
        }

        // C++ Locomotor::setPhysicsOptions residual each move tick.
        self.set_locomotor_physics_options();

        // Stunned residual: no loco move while shock-stunned.
        if self.motion.shock.stun_frames > 0 {
            return;
        }
        if self.motion.locomotor.locomotor_goal_type == LocoGoalType::Angle {
            // C++ doLocomotor ANGLE — Face leftover-marches via
            // locoUpdate_moveTowardsAngle; do not maintain/follow a path.
            return;
        }

        if matches!(self.ai_state(), AIState::AttackMoving) && self.targeting.target.is_some() {
            let dest_walk = self.motion.navigation.requested_destination.map(|dest| {
                let near = |p: Vec3| {
                    let dx = p.x - dest.x;
                    let dz = p.z - dest.z;
                    dx * dx + dz * dz < 16.0
                };
                self.movement.path.last().copied().is_some_and(near)
                    || self.movement.target_position.is_some_and(near)
            });
            if dest_walk.unwrap_or(true) {
                self.set_physical_velocity(Vec3::ZERO);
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
        self.motion.locomotor.maintain_pos_valid = false;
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
                        self.motion.blocking.ignored_obstacle_id = None;
                        self.motion.navigation.queue_for_path_frame = 0;
                        self.set_locomotor_goal_none();
                    }
                    self.finish_locomotor_path_leg(audio);
                }
                return;
            }

            // C++ locoUpdate_moveTowardsPosition (treads-like host default).
            let max_speed = self.effective_max_speed().max(0.0);
            let mut desired_speed = max_speed * self.motion.locomotor.group_speed_factor.clamp(0.0, 1.0);
            // Cap by blocked speed (convert frame→sec: blocked is per-frame).
            if self.motion.blocking.is_blocked && self.motion.blocking.cur_max_blocked_speed.is_finite() {
                let blocked_per_sec = self.motion.blocking.cur_max_blocked_speed * 30.0;
                desired_speed = desired_speed.min(blocked_per_sec);
            }

            // C++ moveTowardsPositionLegs only (Locomotor.cpp:1596-1598).
            if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::LegsTwo) && self.motion.locomotor.downhill_only {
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

            // Legs wander: bias desired heading before rotate.
            let mut rotate_goal = target_pos;
            if matches!(
                self.motion.locomotor.loco_appearance,
                LocomotorAppearance::LegsTwo | LocomotorAppearance::Climber
            ) && self.motion.locomotor.wander_width_factor != 0.0
            {
                let actual = self.forward_speed_2d().abs();
                let wobble = self.tick_wander_angle_offset(actual);
                let us = self.get_position();
                let base = (-dz).p_atan2(dx) + wobble;
                rotate_goal = glam::Vec3::new(
                    us.x + base.p_cos() * 100.0,
                    us.y,
                    us.z + (-base.p_sin()) * 100.0,
                );
            }

            // C++ Locomotor.cpp:1288-1312 wheeled reverse / three-point turn:
            // MOVING_BACKWARDS and DOING_THREE_POINT_TURN are decided from the
            // TRUE-goal relAngle before rotating; when reversing nearby (no
            // three-point turn) the pivot aim is reflected by PI, so the unit
            // pivots toward the mirrored point behind it.
            let mut move_backwards = false;
            if matches!(
                self.motion.locomotor.loco_appearance,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
            ) {
                let current_angle = self.get_orientation();
                let desired_angle = (-dz).p_atan2(dx);
                let mut delta = desired_angle - current_angle;
                while delta > std::f32::consts::PI {
                    delta -= std::f32::consts::TAU;
                }
                while delta < -std::f32::consts::PI {
                    delta += std::f32::consts::TAU;
                }
                let geometry = self.geometry_info();
                let major_radius = if geometry.authored {
                    geometry.major_radius
                } else {
                    self.display.selection_radius.max(1.0)
                };
                let on_path_dist = dist_2d + self.motion.navigation.path_extra_distance.max(0.0);
                let reverse = generals_sim::object::locomotor_motion::evaluate_wheeled_reverse(
                    generals_sim::object::locomotor_motion::WheeledReverseFacts {
                        current_angle,
                        desired_angle,
                        angle_delta: delta,
                        on_path_dist,
                        major_radius,
                        can_move_backward: self.can_move_backward(),
                        actual_stopped: actual_speed_is_zero(self),
                        moving_backwards: self.motion.locomotor.moving_backwards,
                        doing_three_point_turn: self.motion.locomotor.doing_three_point_turn,
                    },
                );
                self.motion.locomotor.moving_backwards = reverse.moving_backwards;
                self.motion.locomotor.doing_three_point_turn = reverse.doing_three_point_turn;
                move_backwards = reverse.move_backwards;
                if reverse.use_reverse_aim {
                    // C++ Locomotor.cpp:1448-1452 backwardPos pivot target.
                    rotate_goal = glam::Vec3::new(
                        current_pos.x - (target_pos.x - current_pos.x),
                        current_pos.y,
                        current_pos.z - (target_pos.z - current_pos.z),
                    );
                }
            }

            // C++ rotateTowardsPosition.
            let (_turning, angle_diff) = self.rotate_towards_position(rotate_goal, dt);

            // Appearance-specific speed (C++ moveTowardsPosition*).
            let quarter_pi = std::f32::consts::FRAC_PI_4;
            let mut angle_coeff = angle_diff.abs() / quarter_pi;
            if angle_coeff > 1.0 {
                angle_coeff = 1.0;
            }

            // Wheels: can only turn while moving — cap to minTurnSpeed when turning.
            // C++ Locomotor.cpp:1315-1323; angle_diff is the post-reflection
            // relAngle when reversing (desiredAngle reflected by PI at :1309).
            if matches!(
                self.motion.locomotor.loco_appearance,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle
            ) {
                let turn_speed = self.wheeled_turn_speed_floor();
                let small_turn = std::f32::consts::PI / 20.0;
                if angle_diff.abs() > small_turn && desired_speed > turn_speed {
                    desired_speed = turn_speed;
                }
            }

            let mut goal_speed = match self.motion.locomotor.loco_appearance {
                LocomotorAppearance::LegsTwo
                | LocomotorAppearance::Climber
                | LocomotorAppearance::Treads => (1.0 - angle_coeff) * desired_speed,
                LocomotorAppearance::WheelsFour | LocomotorAppearance::Motorcycle => desired_speed,
                LocomotorAppearance::Hover
                | LocomotorAppearance::Wings
                | LocomotorAppearance::Thrust
                | LocomotorAppearance::Other => desired_speed,
            };

            // C++ appearance approach braking: wheels use the fixed braking
            // decrement with slowDownDist = (v/1.5)(v/braking + 1) + v
            // (Locomotor.cpp:1331-1430); treads keep their signed decrement
            // (:1186-1219); legs/climb/hover/other floor to minSpeed inside
            // calcSlowDownDist with no IS_BRAKING latch (:1648-1653,
            // :1776-1781, :2367-2375). No invented percentage curve.
            let mut actual_speed = self.forward_speed_2d();
            if move_backwards {
                // C++ Locomotor.cpp:1326-1328 signed actualSpeed reversal.
                actual_speed = -actual_speed;
            }
            let approach_dist = dist_2d + self.motion.navigation.path_extra_distance.max(0.0);
            // Treads near-goal tight turn (Locomotor.cpp:1190-1192), before IS_BRAKING.
            if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Treads)
                && dist_2d < 2.0 * PATHFIND_CELL_SIZE_F_RESIDUAL
                && angle_coeff > 0.05
            {
                goal_speed = self.forward_speed_2d() * 0.6;
            }
            goal_speed =
                self.apply_cpp_approach_brake(approach_dist, actual_speed, goal_speed, frame);

            // Wings/Thrust specialized (may set position itself).
            if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Thrust) {
                self.move_towards_thrust(target_pos, dist_2d, goal_speed, dt, frame);
                let _ = self.handle_behavior_z(self.get_position().y, Some(target_pos.y), frame);
            } else if matches!(self.motion.locomotor.loco_appearance, LocomotorAppearance::Wings) {
                // 2D other-like + preferred height via BehaviorZ.
                self.apply_forward_speed_force(goal_speed, dt, frame);
                let new_position = current_pos + self.movement.velocity * dt;
                self.set_position(new_position);
                let _ = self.handle_behavior_z(new_position.y, Some(target_pos.y), frame);
            } else {
                // Force/velocity apply (legs/wheels/treads/hover/other).
                self.apply_forward_speed_force(goal_speed, dt, frame);

                // Arm motive window so collide forces stay lateral while driving.
                if goal_speed.abs() > 0.1 {
                    self.motion.physics.motive_force_expires = frame.wrapping_add(MOTIVE_FRAMES_RESIDUAL);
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
                .motion.navigation.close_enough_dist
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
                    self.motion.locomotor.is_braking = false;
                    self.refresh_follow_path_extra_distance();
                } else {
                    if !matches!(self.ai_state(), AIState::Panic) {
                        self.note_waypoint_path_arrival();
                        self.motion.blocking.ignored_obstacle_id = None;
                        self.motion.navigation.queue_for_path_frame = 0;
                        self.set_locomotor_goal_none();
                    }
                    self.finish_locomotor_path_leg(audio);
                    self.motion.locomotor.is_braking = false;
                }
            }
        }
    }

    /// C++ SalvageCrateCollide::doWeaponSet.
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
                &self.identity.template_name,
                self.weapon_crate_upgrade(),
            ) {
                if let Some(weapon) = crate::game_logic::thing::ThingTemplate::weapon_from_store(&wname)
                {
                    let _ = self.replace_weapon_set_slot(0, Some(weapon));
                }
            }
        }
    }

    /// C++ SalvageCrateCollide::doArmorSet.
    pub fn apply_salvage_armor_upgrade(&mut self) {
        if self.armament.upgrades.armor_crate_upgrade >= 2 {
            return;
        }
        self.armament.upgrades.armor_crate_upgrade = self.armament.upgrades.armor_crate_upgrade.saturating_add(1);
        self.armament.upgrades.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_ONE");
        self.armament.upgrades.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_TWO");
        let tag = if self.armament.upgrades.armor_crate_upgrade >= 2 {
            "ARMORSET_CRATEUPGRADE_TWO"
        } else {
            "ARMORSET_CRATEUPGRADE_ONE"
        };
        self.armament.upgrades.applied_upgrades.insert(tag.to_string());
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
        match self.armament.upgrades.armor_crate_upgrade {
            1 => self.model_condition_bits |= 1u128 << one,
            n if n >= 2 => self.model_condition_bits |= 1u128 << two,
            _ => {}
        }
    }

    /// C++ ActiveBody::onVeterancyLevelChanged armor-set flag switch.
    fn set_veterancy_armor_set_flags(&mut self, level: VeterancyLevel) {
        // Sim owns the exclusive-flag matrix; the host only stores it.
        let (veteran, elite, hero) = generals_sim::object::veterancy::veterancy_level_flags(level);
        self.armament.upgrades.armor_set_veteran = veteran;
        self.armament.upgrades.armor_set_elite = elite;
        self.armament.upgrades.armor_set_hero = hero;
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
        if self.thing.template.weapons.weapon_lock_shared_across_sets {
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
        let sharing = if let Some(definition) = &self.thing.template.modules.receiving_object_definition {
            weapon_set_lock_share_from_definition(definition, condition)
        } else {
            let Some(manager) = crate::assets::get_asset_manager() else {
                return;
            };
            let Ok(guard) = manager.lock() else {
                return;
            };
            guard
                .get_object_definition(&self.identity.template_name)
                .and_then(|definition| weapon_set_lock_share_from_definition(definition, condition))
        };
        if let Some(sharing) = sharing {
            self.thing.template.weapons.weapon_lock_shared_across_sets = sharing;
        }
    }

    pub(crate) fn apply_salvage_level_gain_in(
        &mut self,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
        feedback: &mut crate::game_logic::VeterancyFeedback<'_>,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) {
        // C++ ExperienceTracker::gainExpForLevel(1, ...): grant exactly
        // required(next) - current in one addition. There is no minimum-1.0
        // clamp; the target computation is sim-owned.
        let Some((_target, needed)) = generals_sim::object::veterancy::gain_exp_for_level_target(
            self.veterancy.experience.level,
            self.veterancy.experience.current,
            1,
            self.thing.template.veterancy.veterancy_xp_thresholds,
        ) else {
            return;
        };
        self.gain_experience_inner(needed, health_bonus, audio, feedback, locomotors);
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
        // C++ ExperienceTracker::gainExpForLevel: one addition of
        // required(target) - current points and one old->final transition,
        // never a per-rank loop of intermediate promotions.
        let current = self.veterancy.experience.level;
        let Some((target, needed)) = generals_sim::object::veterancy::gain_exp_for_level_target(
            current,
            self.veterancy.experience.current,
            i32::from(levels),
            self.thing.template.veterancy.veterancy_xp_thresholds,
        ) else {
            return 0;
        };
        self.gain_experience_inner(needed, health_bonus, audio, feedback, locomotors);
        generals_sim::object::veterancy::level_index(target) as u8
            - generals_sim::object::veterancy::level_index(current) as u8
    }

    /// C++ ThingTemplate::isTrainable.
    pub fn is_trainable(&self) -> bool {
        self.thing.template.veterancy.is_trainable
    }

    /// C++ ExperienceTracker::isAcceptingExperiencePoints.
    pub fn is_accepting_experience_points(&self) -> bool {
        self.is_trainable() || self.veterancy.experience_sink.is_some()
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
            .experience_value_for_level(self.veterancy.experience.level)
    }

    /// C++ ThingTemplate::getSkillPointValue(victimLevel).
    /// Unset SkillPointValue uses ExperienceValue (`USE_EXP_VALUE_FOR_SKILL_VALUE`).
    pub fn kill_skill_point_value(&self) -> i32 {
        if self.status.under_construction {
            return 0;
        }
        self.thing
            .template
            .skill_point_value_for_level(self.veterancy.experience.level)
    }

    /// C++ ExperienceTracker::setExperienceSink.
    pub fn set_experience_sink(&mut self, sink: Option<ObjectId>) {
        self.veterancy.experience_sink = sink;
    }

    /// C++ Weapon.cpp:3021 / NeutronMissileUpdate.cpp:219: projectiles sink XP to launcher.
    pub fn note_producer(&mut self, source: ObjectId) {
        self.work.producer_id = Some(source);
        if self.is_kind_of(crate::game_logic::KindOf::Projectile) {
            self.set_experience_sink(Some(source));
        }
    }

    /// C++ ExperienceTracker::setExperienceScalar.
    pub fn set_experience_scalar(&mut self, scalar: f32) {
        self.veterancy.experience_scalar = if scalar.is_finite() { scalar } else { 1.0 };
    }

    /// C++ ExperienceScalarUpgrade::upgradeImplementation (get + AddXPScalar).
    pub fn add_experience_scalar(&mut self, add: f32) {
        if add.is_finite() && add != 0.0 {
            self.set_experience_scalar(self.veterancy.experience_scalar + add);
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

    #[cfg(test)]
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
        // Sim owns the ExperienceTracker arithmetic: scalar composition is
        // unconditional when scaling is enabled (C++ has no positivity
        // re-test), and the ordered scan recomputes the rank from Regular so
        // point loss can demote. The f32 ledger only keeps a finiteness
        // admission because C++ Int cannot be NaN.
        let scalar = if self.veterancy.experience_scalar.is_finite() {
            self.veterancy.experience_scalar
        } else {
            1.0
        };
        let decision = generals_sim::object::veterancy::accumulation_decision(
            self.veterancy.experience.current,
            self.veterancy.experience.level,
            amount,
            scalar,
            scale_for_bonus,
            self.thing.template.veterancy.veterancy_xp_thresholds,
        );
        if !decision.new_experience.is_finite() {
            return None;
        }
        // ExperienceTracker.cpp updates points before onVeterancyLevelChanged.
        // This object's ledger is authoritative at every callback observation.
        self.veterancy.experience.current = decision.new_experience;

        if decision.level_changed() {
            self.veterancy.experience.level = decision.new_level;
            Some((decision.previous_level, decision.new_level))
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

    /// C++ `TheGlobalData->m_healthBonus[new] / m_healthBonus[old]`,
    /// using the receiving match's admitted GameData.
    fn veterancy_health_bonus_scale_from_table(
        table: &[f32; game_engine::common::global_data::LEVEL_COUNT],
        previous_level: VeterancyLevel,
        new_level: VeterancyLevel,
    ) -> f32 {
        generals_sim::object::veterancy::veterancy_health_bonus_scale(
            &table[..],
            previous_level,
            new_level,
        )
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
        let old_max = if self.active_body_ledger.health.maximum > 0.0 {
            self.active_body_ledger.health.maximum
        } else {
            self.active_body_ledger.max_health.max(1.0)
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
                crate::game_logic::host_upgrade_module::apply_locomotor_set_upgrade_in(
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

        self.set_body_max_health(self.active_body_ledger.health.maximum.max(1.0));
        self.set_veterancy_armor_set_flags(new_level);
        self.validate_armor_and_damage_fx();
        if defer_weapon_conditions {
            return;
        }

        // C++ Object::onVeterancyLevelChanged: exclusive WEAPONSET + WEAPONBONUSCONDITION.
        self.set_veterancy_weapon_set_flags(new_level, frame);
        let (vet, elite, hero) = crate::game_logic::host_unit_training::veterancy_weapon_set_flags(new_level);
        self.armament.upgrades.weapon_bonus_veteran = vet;
        self.armament.upgrades.weapon_bonus_elite = elite;
        self.armament.upgrades.weapon_bonus_hero = hero;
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
            if let Some(weapon) = &mut self.armament.weapon {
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
        let previous = self.veterancy.experience.level;
        if previous == level {
            return None;
        }
        self.veterancy.experience.level = level;
        let thresholds = self.thing.template.veterancy.veterancy_xp_thresholds;
        self.veterancy.experience.current =
            generals_sim::object::veterancy::experience_required_for_level(level, thresholds);
        Some(previous)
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
        let previous = self.veterancy.experience.level;
        if previous == level {
            return false;
        }
        self.veterancy.experience.level = level;
        let thresholds = self.thing.template.veterancy.veterancy_xp_thresholds;
        self.veterancy.experience.current =
            generals_sim::object::veterancy::experience_required_for_level(level, thresholds);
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

    /// C++ ExperienceTracker::setMinVeterancyLevel (VeterancyGainCreate).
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
        let previous = self.veterancy.experience.level;
        let thresholds = self.thing.template.veterancy.veterancy_xp_thresholds;
        // C++ ExperienceTracker.cpp:65-78: no-op unless promoting; on promotion
        // XP is assigned the template minimum for the new level.
        let Some(seed) =
            generals_sim::object::veterancy::min_level_assignment(previous, level, thresholds)
        else {
            return false;
        };
        self.veterancy.experience.level = level;
        self.veterancy.experience.current = seed;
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
    #[cfg(test)]
    pub(crate) fn set_rider_change_veterancy_level(&mut self, level: VeterancyLevel) {
        self.set_rider_change_veterancy_level_inner(level, None, None, 0);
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

    pub(super) fn set_rider_change_veterancy_level_inner(
        &mut self,
        level: VeterancyLevel,
        health_bonus: Option<&[f32; game_engine::common::global_data::LEVEL_COUNT]>,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
        frame: u32,
    ) {
        let threshold = generals_sim::object::veterancy::experience_required_for_level(
            level,
            self.thing.template.veterancy.veterancy_xp_thresholds,
        );
        let previous = self.veterancy.experience.level;
        self.veterancy.experience.level = level;
        self.veterancy.experience.current = threshold.max(0.0);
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
