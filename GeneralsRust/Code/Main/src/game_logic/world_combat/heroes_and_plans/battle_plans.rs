//! Strategy Center battle plan bonuses, door transitions, and turret idle-scan.
use super::*;

impl GameLogic {
    /// Exact object scope for C++ `Player::iterateObjects` as represented by
    /// the host. `owner_player_id` is the current controlling owner when known;
    /// legacy hand-built fixtures fall back to their team.
    fn battle_plan_object_in_player_scope(
        object: &crate::game_logic::Object,
        player_id: u32,
        fallback_team: Team,
    ) -> bool {
        object
            .owner_player_id
            .map_or(object.team == fallback_team, |owner| owner == player_id)
    }

    /// Exact template `ThingTemplate::m_kindof` bits when the receiving object
    /// definition is bound; hand-built fixtures use their typed projection.
    fn battle_plan_object_kind_mask(object: &crate::game_logic::Object) -> u128 {
        if let Some(receiving) = object.thing().template.draw.receiving_client_template.as_ref() {
            receiving.authored_kind_of_bits()
        } else {
            object.kind_of_cpp_mask()
        }
    }

    /// C++ `localApplyBattlePlanBonusesToObject` (Player.cpp:3486-3560).
    ///
    /// The delta row is exactly the row passed by `changeBattlePlan`: zero
    /// integer fields clear their weapon-bonus bit, while scalars multiply
    /// persistent body/sight state. Projectiles validate their producer but
    /// never receive armor or sight scalar mutation.
    pub(in crate::game_logic) fn apply_battle_plan_bonus_delta_to_object(
        &mut self,
        id: ObjectId,
        bonus: generals_sim::battle_plan::BattlePlanBonuses,
    ) -> bool {
        use crate::game_logic::host_strategy_center::HostBattlePlan;

        let Some(object) = self.objects.get(&id) else {
            return false;
        };
        let is_projectile = object.is_kind_of(KindOf::Projectile);
        let validation_mask = if is_projectile {
            object
                .work.producer_id
                .and_then(|producer| self.objects.get(&producer))
                .map(Self::battle_plan_object_kind_mask)
        } else {
            Some(Self::battle_plan_object_kind_mask(object))
        };
        let Some(kind_mask) = validation_mask else {
            return false;
        };
        if (kind_mask & bonus.valid_kind_of) == 0
            || (kind_mask & bonus.invalid_kind_of) != 0
        {
            return false;
        }

        if !is_projectile {
            if bonus.armor_scalar != 1.0 {
                let object = self.objects.get_mut(&id).expect("validated object");
                object.armament.upgrades.body_damage_scalar *= bonus.armor_scalar;
            }
            if bonus.sight_range_scalar != 1.0 {
                let object = self.objects.get_mut(&id).expect("validated object");
                object.sensors.vision.vision_range *= bonus.sight_range_scalar;
                let shroud = object.sensors.vision.shroud_clearing_range * bonus.sight_range_scalar;
                object.set_shroud_clearing_range_with_partition_owner(
                    shroud,
                    &mut self.partition_manager,
                );
                let object = self.objects.get_mut(&id).expect("validated object");
                object.armament.upgrades.battle_plan_sight_scalar_applied *= bonus.sight_range_scalar;
                if (object.armament.upgrades.battle_plan_sight_scalar_applied - 1.0).abs() < 0.0001 {
                    object.armament.upgrades.battle_plan_sight_scalar_applied = 1.0;
                }
            }
        }

        // Player.cpp changes BOMBARDMENT, HOLDTHELINE, SEARCHANDDESTROY in
        // that order; each changed bit restarts busy weapons before the next bit.
        for condition in [
            HostBattlePlan::Bombardment,
            HostBattlePlan::HoldTheLine,
            HostBattlePlan::SearchAndDestroy,
        ] {
            let enabled = match condition {
                HostBattlePlan::Bombardment => bonus.bombardment > 0,
                HostBattlePlan::HoldTheLine => bonus.hold_the_line > 0,
                HostBattlePlan::SearchAndDestroy => bonus.search_and_destroy > 0,
            };
            let changed = {
                let object = self.objects.get_mut(&id).expect("validated object");
                let flag = match condition {
                    HostBattlePlan::Bombardment => &mut object.armament.bonuses.battle_plan_bombardment,
                    HostBattlePlan::HoldTheLine => &mut object.armament.bonuses.battle_plan_hold_the_line,
                    HostBattlePlan::SearchAndDestroy => {
                        &mut object.armament.bonuses.battle_plan_search_and_destroy
                    }
                };
                if *flag == enabled {
                    false
                } else {
                    *flag = enabled;
                    true
                }
            };
            if changed {
                self.notify_owned_weapon_bonus_change(id);
            }
        }
        true
    }

    /// C++ Player::applyBattlePlanBonusesForObject for a newly created object
    /// or an object entering this player's team (Player.cpp:3565-3568).
    pub(in crate::game_logic) fn apply_battle_plan_bonuses_for_object(
        &mut self,
        id: ObjectId,
    ) -> bool {
        let Some(object) = self.objects.get(&id) else {
            return false;
        };
        let Some(player_id) = self.player_owner_for_host_object(object) else {
            return false;
        };
        if self
            .special_ops.tactical_powers.battle_plans
            .num_battle_plans_active_for_player(player_id)
            <= 0
        {
            return false;
        }
        let Some(bonus) = self
            .special_ops.tactical_powers.battle_plans
            .current_battle_plan_bonuses_for_player(player_id)
        else {
            return false;
        };
        self.apply_battle_plan_bonus_delta_to_object(id, bonus)
    }

    /// C++ Player::removeBattlePlanBonusesForObject for team departure
    /// (Player.cpp:3573-3588): invert the player's accumulated scalars and
    /// clear all three plan weapon-bonus bits.
    pub(in crate::game_logic) fn remove_battle_plan_bonuses_for_object(
        &mut self,
        id: ObjectId,
    ) -> bool {
        let Some(object) = self.objects.get(&id) else {
            return false;
        };
        let Some(player_id) = self.player_owner_for_host_object(object) else {
            return false;
        };
        if self
            .special_ops.tactical_powers.battle_plans
            .num_battle_plans_active_for_player(player_id)
            <= 0
        {
            return false;
        }
        let Some(bonus) = self
            .special_ops.tactical_powers.battle_plans
            .current_battle_plan_bonuses_for_player(player_id)
            .map(|bonus| bonus.inverted_for_team_departure())
        else {
            return false;
        };
        self.apply_battle_plan_bonus_delta_to_object(id, bonus)
    }

    /// C++ BattlePlanUpdate::onDelete (BattlePlanUpdate.cpp:184-189): a
    /// deleted center decrements only the plan still affecting the army. No
    /// paralyze or building restoration occurs because the building itself is
    /// being deleted.
    pub(in crate::game_logic) fn apply_battle_plan_update_on_delete(
        &mut self,
        center_id: ObjectId,
    ) {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlanTransition,
        };
        let Some((player_id, plan)) = self
            .special_ops.tactical_powers.battle_plans
            .door_state_for_center(center_id)
            .and_then(|state| {
                (state.status == HostBattlePlanTransition::Active)
                    .then_some((state.player_id, state.door_plan?))
            })
        else {
            self.special_ops.tactical_powers.battle_plans.clear_door_for_center(center_id);
            return;
        };
        let team = self
            .objects
            .get(&center_id)
            .map(|object| object.team)
            .unwrap_or(crate::game_logic::Team::USA);
        // This ACTIVE center was necessarily inside the pre-delete count.
        // Capture that count before removing its row: after the final row is
        // gone the legacy no-center fallback must not make the count look
        // unchanged and suppress the retail 1→0 inversion.
        let count_before_delete = self
            .special_ops.tactical_powers.battle_plans
            .active_center_battle_plan_count_for_player(player_id, plan);
        self.special_ops.tactical_powers.battle_plans.clear_door_for_center(center_id);
        if count_before_delete == 1 {
            let inverted = plan.bonuses().inverted_for_removal();
            self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
        }
        if self.special_ops.tactical_powers.battle_plans.active_plan_for_player(player_id) == Some(plan) {
            let replacement = self
                .special_ops.tactical_powers.battle_plans
                .door_states()
                .iter()
                .filter(|state| {
                    state.player_id == player_id
                        && state.status == HostBattlePlanTransition::Active
                })
                .find_map(|state| state.door_plan);
            if let Some(replacement) = replacement {
                self.special_ops.tactical_powers.battle_plans.set_active_plan(player_id, replacement);
            } else {
                self.special_ops.tactical_powers.battle_plans.clear_active_plan(player_id);
            }
        }
    }

    /// Apply one retail 0→1 or 1→0 transition delta to every object controlled
    /// by `player_id`. Returns the number of objects that qualified for the row.
    fn apply_battle_plan_delta_to_player_objects(
        &mut self,
        player_id: u32,
        fallback_team: Team,
        bonus: generals_sim::battle_plan::BattlePlanBonuses,
    ) -> u32 {
        let candidates: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                Self::battle_plan_object_in_player_scope(obj, player_id, fallback_team)
                    .then_some(*id)
            })
            .collect();
        let mut applied = 0u32;
        for id in candidates {
            if self.apply_battle_plan_bonus_delta_to_object(id, bonus) {
                applied = applied.saturating_add(1);
            }
        }
        applied
    }

    /// Tick TurretAI idle-scan / HoldTurret / idle-recenter residual for
    /// Bombardment ACTIVE Strategy Centers.
    ///
    /// C++ TurretAI state machine:
    /// IDLE → IDLESCAN → HOLD → RECENTER → IDLE.
    ///
    /// Host residual:
    /// - After Min/MaxIdleScanInterval, rotate toward NaturalTurretAngle ± offset
    ///   (MaxIdleScanAngle **60**); pitch holds NaturalTurretPitch.
    /// - On scan complete: HoldTurret for RecenterTime (**60** frames default).
    /// - After hold: idle-recenter to natural angles, then schedule next scan.
    /// - Busy gun (attacking / target / pack recenter) cancels mid residual.
    pub(in super::super::super) fn tick_strategy_center_turret_idle_scan(&mut self) {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlan, HostBattlePlanTransition, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
            hold_turret_elapsed, hold_turret_until_frame, idle_scan_desired_angle_deg,
            idle_scan_interval_frames, is_strategy_center_template, step_turret_toward_angles,
            step_turret_toward_natural, turret_angles_are_natural, turret_angles_at,
        };

        let frame = self.timing.frame;
        // Bombardment ACTIVE centers (door residual WaitingToClose / Active).
        let centers: Vec<ObjectId> = self
            .special_ops.tactical_powers.battle_plans
            .door_states()
            .iter()
            .filter(|s| {
                s.status == HostBattlePlanTransition::Active
                    && s.door_plan == Some(HostBattlePlan::Bombardment)
                    && !s.centering_turret
            })
            .map(|s| s.center_id)
            .collect();

        let mut scan_started = 0u32;
        let mut scan_completed = 0u32;
        let mut hold_started = 0u32;
        let mut hold_completed = 0u32;
        let mut idle_recenter_started = 0u32;
        let mut idle_recenter_completed = 0u32;
        for cid in centers {
            let Some(obj) = self.objects.get(&cid) else {
                continue;
            };
            if !obj.is_alive() || !obj.plays(crate::game_logic::Role::StrategyCenter) {
                continue;
            }
            if obj.armament.weapon.is_none() {
                continue;
            }
            let busy = obj.status.attacking
                || obj.targeting.target.is_some()
                || matches!(
                    obj.ai_state(),
                    AIState::Attacking | AIState::AttackMoving | AIState::AttackingGround
                );
            // Snapshot residual state.
            let mut scanning = obj.turrets.turret_ai.turret_idle_scanning;
            let mut holding = obj.turrets.turret_ai.turret_holding;
            let mut idle_recentering = obj.turrets.turret_ai.turret_idle_recentering;
            let mut hold_until = obj.turrets.turret_ai.turret_hold_until_frame;
            let mut desired = obj.turrets.turret_ai.turret_idle_scan_desired_angle_deg;
            let mut next_frame = obj.turrets.turret_ai.turret_idle_scan_next_frame;
            let mut scan_index = obj.turrets.turret_ai.turret_idle_scan_index;
            let mut angle = obj.turrets.turret_ai.turret_angle_deg;
            let mut pitch = obj.turrets.turret_ai.turret_pitch_deg;

            if busy {
                // Busy residual: cancel mid-scan / hold / idle-recenter.
                // Keep next_frame so scan can resume after coast when set by fire path.
                scanning = false;
                holding = false;
                idle_recentering = false;
                hold_until = 0;
            } else if idle_recentering {
                // HOLD → RECENTER residual: step toward natural pitch/yaw.
                let (a, p) = step_turret_toward_natural(angle, pitch);
                angle = a;
                pitch = p;
                if turret_angles_are_natural(angle, pitch) {
                    idle_recentering = false;
                    // Back to IDLE: schedule next idle-scan residual.
                    next_frame =
                        frame.saturating_add(idle_scan_interval_frames(&self.timing.logic_random));
                    idle_recenter_completed = idle_recenter_completed.saturating_add(1);
                }
            } else if holding {
                // HoldTurret residual: freeze angles until RecenterTime elapses.
                if hold_turret_elapsed(frame, hold_until) {
                    holding = false;
                    hold_until = 0;
                    idle_recentering = true;
                    hold_completed = hold_completed.saturating_add(1);
                    idle_recenter_started = idle_recenter_started.saturating_add(1);
                    // First recenter step this frame.
                    let (a, p) = step_turret_toward_natural(angle, pitch);
                    angle = a;
                    pitch = p;
                    if turret_angles_are_natural(angle, pitch) {
                        idle_recentering = false;
                        next_frame =
                            frame.saturating_add(idle_scan_interval_frames(&self.timing.logic_random));
                        idle_recenter_completed = idle_recenter_completed.saturating_add(1);
                    }
                }
            } else if scanning {
                let (a, p) = step_turret_toward_angles(
                    angle,
                    pitch,
                    desired,
                    STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
                );
                angle = a;
                pitch = p;
                if turret_angles_at(
                    angle,
                    pitch,
                    desired,
                    STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
                ) {
                    // Scan complete residual → HoldTurret (do not reschedule yet).
                    scanning = false;
                    scan_index = scan_index.saturating_add(1);
                    holding = true;
                    hold_until = hold_turret_until_frame(frame);
                    next_frame = 0;
                    scan_completed = scan_completed.saturating_add(1);
                    hold_started = hold_started.saturating_add(1);
                }
            } else if next_frame > 0 && frame >= next_frame {
                // Start idle-scan residual toward natural + offset.
                desired = idle_scan_desired_angle_deg(&self.timing.logic_random);
                scanning = true;
                scan_started = scan_started.saturating_add(1);
                // First step this frame.
                let (a, p) = step_turret_toward_angles(
                    angle,
                    pitch,
                    desired,
                    STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
                );
                angle = a;
                pitch = p;
                if turret_angles_at(
                    angle,
                    pitch,
                    desired,
                    STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
                ) {
                    scanning = false;
                    scan_index = scan_index.saturating_add(1);
                    holding = true;
                    hold_until = hold_turret_until_frame(frame);
                    next_frame = 0;
                    scan_completed = scan_completed.saturating_add(1);
                    hold_started = hold_started.saturating_add(1);
                }
            }

            if let Some(obj) = self.objects.get_mut(&cid) {
                obj.turrets.turret_ai.turret_idle_scanning = scanning;
                obj.turrets.turret_ai.turret_holding = holding;
                obj.turrets.turret_ai.turret_idle_recentering = idle_recentering;
                obj.turrets.turret_ai.turret_hold_until_frame = hold_until;
                obj.turrets.turret_ai.turret_idle_scan_desired_angle_deg = desired;
                obj.turrets.turret_ai.turret_idle_scan_next_frame = next_frame;
                obj.turrets.turret_ai.turret_idle_scan_index = scan_index;
                obj.turrets.turret_ai.turret_angle_deg = angle;
                obj.turrets.turret_ai.turret_pitch_deg = pitch;
            }
        }
        for _ in 0..scan_started {
            self.special_ops.tactical_powers.battle_plans.record_turret_idle_scan_start();
        }
        for _ in 0..scan_completed {
            self.special_ops.tactical_powers.battle_plans.record_turret_idle_scan_complete();
        }
        for _ in 0..hold_started {
            self.special_ops.tactical_powers.battle_plans.record_turret_hold_start();
        }
        for _ in 0..hold_completed {
            self.special_ops.tactical_powers.battle_plans.record_turret_hold_complete();
        }
        for _ in 0..idle_recenter_started {
            self.special_ops.tactical_powers.battle_plans.record_turret_idle_recenter_start();
        }
        for _ in 0..idle_recenter_completed {
            self.special_ops.tactical_powers.battle_plans.record_turret_idle_recenter_complete();
        }
    }

    /// C++ `BattlePlanUpdate::setStatus` SearchAndDestroy idle loop.
    /// Play on TRANSITIONSTATUS_ACTIVE; remove when leaving ACTIVE.
    fn queue_search_and_destroy_idle_audio(&mut self, center_id: ObjectId, stop: bool) {
        use crate::game_logic::host_strategy_center::BATTLE_PLAN_SEARCH_AND_DESTROY_IDLE_AUDIO;
        let pos = self
            .objects
            .get(&center_id)
            .map(|o| o.get_position())
            .unwrap_or(Vec3::ZERO);
        let mut req = AudioEventRequest::new(BATTLE_PLAN_SEARCH_AND_DESTROY_IDLE_AUDIO)
            .with_object(center_id)
            .with_position(pos)
            .with_priority(170);
        if stop {
            req = req.stopping();
        } else {
            req = req.looping();
        }
        self.queue_audio_event(req);
    }

    /// Turret facts used by the ACTIVE Bombardment pack gate.
    fn battle_plan_turret_pack_facts(&self, center_id: ObjectId) -> (bool, u32) {
        use crate::game_logic::host_strategy_center::{
            BATTLE_PLAN_TURRET_RECENTER_FRAMES, strategy_center_turret_is_natural_with_angles,
            strategy_center_turret_recenter_frames,
        };
        let Some(c) = self.objects.get(&center_id) else {
            return (true, BATTLE_PLAN_TURRET_RECENTER_FRAMES);
        };
        let is_attacking = c.status.attacking || matches!(c.ai_state(), AIState::Attacking);
        let has_target = c.targeting.target.is_some();
        let now_secs = self.timing.frame as f32 * LOGIC_FRAME_TIMESTEP;
        let last_fire_age = c.armament.weapon.as_ref().map(|w| {
            let age_secs = (now_secs - w.last_fire_time).max(0.0);
            (age_secs * 30.0).floor() as u32
        });
        let natural = strategy_center_turret_is_natural_with_angles(
            is_attacking,
            has_target,
            last_fire_age,
            c.turrets.turret_ai.turret_angle_deg,
            c.turrets.turret_ai.turret_pitch_deg,
        );
        let busy = is_attacking
            || has_target
            || last_fire_age.is_some_and(|a| a < BATTLE_PLAN_TURRET_RECENTER_FRAMES);
        let frames = strategy_center_turret_recenter_frames(
            busy,
            c.turrets.turret_ai.turret_angle_deg,
            c.turrets.turret_ai.turret_pitch_deg,
        );
        (natural, frames)
    }

    #[cfg(test)]
    /// Tick BattlePlanUpdate pack/unpack door (AnimationTime frames).
    ///
    /// Advances OPENING → WAITING_TO_CLOSE (BecameActive → setBattlePlan) and
    /// CLOSING → IDLE → UNPACKING. Packing start clears army effects
    /// (setBattlePlan NONE + paralyze). Recenter residual may delay pack.
    /// While recentering, steps Strategy Center turret pitch/yaw toward natural.
    /// Also ticks TurretAI idle-scan residual for Bombardment ACTIVE centers.
    pub(in super::super::super) fn tick_battle_plan_door(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.tick_battle_plan_door_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super::super) fn tick_battle_plan_door_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlanDoorEvent, step_turret_toward_natural,
        };

        // Step Bombardment turret angles toward natural while recenter residual runs.
        let centering: Vec<ObjectId> = self
            .special_ops.tactical_powers.battle_plans
            .door_states()
            .iter()
            .filter(|s| s.centering_turret)
            .map(|s| s.center_id)
            .collect();
        for cid in centering {
            if let Some(obj) = self.objects.get_mut(&cid) {
                // Pack recenter cancels idle-scan / Hold / idle-recenter.
                obj.turrets.turret_ai.turret_idle_scanning = false;
                obj.turrets.turret_ai.turret_holding = false;
                obj.turrets.turret_ai.turret_hold_until_frame = 0;
                obj.turrets.turret_ai.turret_idle_recentering = false;
                let (a, p) = step_turret_toward_natural(obj.turrets.turret_ai.turret_angle_deg, obj.turrets.turret_ai.turret_pitch_deg);
                obj.turrets.turret_ai.turret_angle_deg = a;
                obj.turrets.turret_ai.turret_pitch_deg = p;
            }
        }

        // TurretAI idle-scan (Bombardment ACTIVE, idle gun).
        self.tick_strategy_center_turret_idle_scan();
        // TurretAI idle mood-target (friend_checkForIdleMoodTarget).
        self.tick_strategy_center_turret_mood_target(presentation_effects)?;

        let frame = self.timing.frame;
        // C++ ACTIVE update checks `m_currentPlan != m_desiredPlan` every
        // frame. Selections made during UNPACKING therefore pack only after
        // the newly activated plan has had one ACTIVE update boundary, not by
        // restarting or replacing the opening door animation.
        let switch_requests: Vec<(ObjectId, u32, crate::game_logic::host_strategy_center::HostBattlePlan)> = self
            .special_ops.tactical_powers.battle_plans
            .door_states()
            .iter()
            .filter_map(|state| {
                let desired = state.desired_plan?;
                (state.status == crate::game_logic::host_strategy_center::HostBattlePlanTransition::Active
                    && !state.centering_turret
                    && state.door_plan != Some(desired))
                .then_some((state.center_id, state.player_id, desired))
            })
            .collect();
        let mut events = Vec::new();
        for (center_id, player_id, desired) in switch_requests {
            let (turret_natural, recenter_frames) = self.battle_plan_turret_pack_facts(center_id);
            events.extend(self.special_ops.tactical_powers.battle_plans.begin_door(
                center_id,
                player_id,
                desired,
                frame,
                turret_natural,
                recenter_frames,
            ));
        }
        events.extend(self.special_ops.tactical_powers.battle_plans.tick_door(frame));
        for event in events {
            match event {
                HostBattlePlanDoorEvent::BeganUnpacking {
                    center_id,
                    player_id,
                    plan,
                } => {
                    self.announce_battle_plan_unpack(center_id, player_id, plan);
                }
                HostBattlePlanDoorEvent::Audio { center_id, event } => {
                    let pos = self
                        .objects
                        .get(&center_id)
                        .map(|o| o.get_position())
                        .unwrap_or(Vec3::ZERO);
                    self.queue_audio_event(
                        AudioEventRequest::new(event)
                            .with_position(pos)
                            .with_priority(170),
                    );
                }
                HostBattlePlanDoorEvent::BecameActive {
                    center_id,
                    player_id,
                    plan,
                } => {
                    self.apply_battle_plan_set_battle_plan(
                        player_id,
                        Some(plan),
                        Some(center_id),
                        false, // paralyze only on NONE
                    );
                    self.special_ops.tactical_powers.battle_plans.record_delayed_active_apply();
                    if plan
                        == crate::game_logic::host_strategy_center::HostBattlePlan::SearchAndDestroy
                    {
                        self.queue_search_and_destroy_idle_audio(center_id, false);
                    }
                }
                HostBattlePlanDoorEvent::BeganPacking {
                    center_id,
                    player_id,
                } => {
                    // C++ setStatus(PACKING) → setBattlePlan(NONE) + paralyzeTroop.
                    let stop_idle = self
                        .special_ops.tactical_powers.battle_plans
                        .door_state_for_center(center_id)
                        .and_then(|s| s.door_plan)
                        == Some(
                            crate::game_logic::host_strategy_center::HostBattlePlan::SearchAndDestroy,
                        );
                    self.apply_battle_plan_set_battle_plan(player_id, None, Some(center_id), true);
                    self.special_ops.tactical_powers.battle_plans.record_pack_clear();
                    if stop_idle {
                        self.queue_search_and_destroy_idle_audio(center_id, true);
                    }
                }
                HostBattlePlanDoorEvent::BeganRecenter { .. } => {
                    // Counter already recorded in begin_door.
                }
            }
        }
        self.stamp_battle_plan_door_model_conditions();
        Ok(())
    }

    /// C++ BattlePlanUpdate::setStatus door OPENING/CLOSING/WAITING_TO_CLOSE.
    fn stamp_battle_plan_door_model_conditions(&mut self) {
        use crate::game_logic::host_enum_table_residual::{
            door_1_closing_model_bit, door_1_opening_model_bit, door_1_waiting_to_close_model_bit,
            door_2_closing_model_bit, door_2_opening_model_bit, door_2_waiting_to_close_model_bit,
            door_3_closing_model_bit, door_3_opening_model_bit, door_3_waiting_to_close_model_bit,
        };
        use crate::game_logic::host_strategy_center::HostBattlePlanDoor;
        let stamps: Vec<(ObjectId, HostBattlePlanDoor)> = self
            .special_ops.tactical_powers.battle_plans
            .door_states()
            .iter()
            .map(|s| (s.center_id, s.door))
            .collect();
        let clear = (1u128 << door_1_opening_model_bit())
            | (1u128 << door_1_closing_model_bit())
            | (1u128 << door_1_waiting_to_close_model_bit())
            | (1u128 << door_2_opening_model_bit())
            | (1u128 << door_2_closing_model_bit())
            | (1u128 << door_2_waiting_to_close_model_bit())
            | (1u128 << door_3_opening_model_bit())
            | (1u128 << door_3_closing_model_bit())
            | (1u128 << door_3_waiting_to_close_model_bit());
        for (id, door) in stamps {
            let Some(obj) = self.objects.get_mut(&id) else {
                continue;
            };
            obj.model_condition_bits &= !clear;
            let set_bit = match door {
                HostBattlePlanDoor::Door1Opening => Some(door_1_opening_model_bit()),
                HostBattlePlanDoor::Door1WaitingToClose => {
                    Some(door_1_waiting_to_close_model_bit())
                }
                HostBattlePlanDoor::Door1Closing => Some(door_1_closing_model_bit()),
                HostBattlePlanDoor::Door2Opening => Some(door_2_opening_model_bit()),
                HostBattlePlanDoor::Door2WaitingToClose => {
                    Some(door_2_waiting_to_close_model_bit())
                }
                HostBattlePlanDoor::Door2Closing => Some(door_2_closing_model_bit()),
                HostBattlePlanDoor::Door3Opening => Some(door_3_opening_model_bit()),
                HostBattlePlanDoor::Door3WaitingToClose => {
                    Some(door_3_waiting_to_close_model_bit())
                }
                HostBattlePlanDoor::Door3Closing => Some(door_3_closing_model_bit()),
                HostBattlePlanDoor::None => None,
            };
            if let Some(bit) = set_bit {
                obj.model_condition_bits |= 1u128 << bit;
            }
        }
    }

    /// C++ BattlePlanUpdate::setBattlePlan (army + building effects).
    ///
    /// Army bonuses now follow retail Player::changeBattlePlan: each plan has
    /// an independent per-player count, only 0→1 applies the positive delta,
    /// and only 1→0 applies the inverted delta. Building effects remain scoped
    /// to the Strategy Center whose BattlePlanUpdate changed state.
    pub(in super::super::super) fn apply_battle_plan_set_battle_plan(
        &mut self,
        player_id: u32,
        plan: Option<crate::game_logic::host_strategy_center::HostBattlePlan>,
        strategy_center_id: Option<ObjectId>,
        paralyze_on_none: bool,
    ) {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlan, HostBattlePlanTransition,
            STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR,
            apply_strategy_center_search_and_destroy_sight, battle_plan_paralyze_until_frame,
            is_strategy_center_template, remove_strategy_center_search_and_destroy_sight,
            strategy_center_stealth_detection_range_when_enabled,
            strategy_center_stealth_detector_enabled_for_plan,
        };

        let frame = self.timing.frame;
        let paralyze_until = battle_plan_paralyze_until_frame(frame);

        let team = strategy_center_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .unwrap_or_else(|| match player_id {
                0 => Team::USA,
                1 => Team::China,
                2 => Team::GLA,
                _ => Team::Neutral,
            });

        // The no-center immediate path is a host/test convenience rather than a
        // retail BattlePlanUpdate object. Preserve its historical exclusive-plan
        // behavior, but route removal through the same inverted scalar mechanics.
        let Some(center_id) = strategy_center_id else {
            if let Some(prev) = self.special_ops.tactical_powers.battle_plans.active_plan_for_player(player_id) {
                let inverted = prev.bonuses().inverted_for_removal();
                self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
            }
            if plan.is_none() {
                self.special_ops.tactical_powers.battle_plans.clear_active_plan(player_id);
                if paralyze_on_none {
                    let candidates: Vec<ObjectId> = self
                        .objects
                        .registered()
                        .filter_map(|(id, obj)| {
                            if !Self::battle_plan_object_in_player_scope(obj, player_id, team) {
                                return None;
                            }
                            crate::game_logic::host_strategy_center::is_legal_battle_plan_member_cpp_mask(
                                Self::battle_plan_object_kind_mask(obj),
                            )
                            .then_some(*id)
                        })
                        .collect();
                    let mut paralyzed: u32 = 0;
                    for id in candidates {
                        if self.apply_owned_paralyzed_disabled(id, paralyze_until) {
                            paralyzed = paralyzed.saturating_add(1);
                        }
                    }
                    if paralyzed > 0 {
                        self.special_ops.tactical_powers.battle_plans
                            .record_effect_application(0, false, paralyzed);
                    }
                }
                return;
            }
            let Some(new_plan) = plan else { return };
            let bonus = new_plan.bonuses();
            let buffs = self.apply_battle_plan_delta_to_player_objects(player_id, team, bonus);
            self.special_ops.tactical_powers.battle_plans.set_active_plan(player_id, new_plan);
            self.special_ops.tactical_powers.battle_plans
                .record_effect_application(buffs, false, 0);
            return;
        };

        // The center that started PACKING still carries its old `door_plan` as
        // animation bookkeeping, while its status no longer counts as ACTIVE.
        // That is exactly the host projection of m_planAffectingArmy becoming
        // NONE before the door closes.
        let previous_plan = if plan.is_none() {
            self.special_ops.tactical_powers.battle_plans
                .door_state_for_center(center_id)
                .and_then(|state| state.door_plan)
        } else {
            None
        };

        // Reverse the previous center-local building residual, then apply the
        // independent player-level 1→0 army inversion when this was the last
        // ACTIVE center contributing that plan.
        let mut disabled_stealth_detector = false;
        if let Some(prev) = previous_plan {
            if let Some(center) = self.objects.get_mut(&center_id) {
                match prev {
                    HostBattlePlan::HoldTheLine => {
                        let ratio = if center.active_body_ledger.max_health > 0.0 {
                            center.active_body_ledger.health.current / center.active_body_ledger.max_health
                        } else {
                            1.0
                        };
                        center.active_body_ledger.max_health /=
                            STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR.max(0.01);
                        center.active_body_ledger.health.maximum = center.active_body_ledger.max_health;
                        {
                            let new_hp = (center.active_body_ledger.max_health * ratio).clamp(0.0, center.active_body_ledger.max_health);
                            Self::write_object_health_authority_aware(
                                center,
                                new_hp,
                                &mut self.feedback.health_events,
                            );
                        }
                    }
                    HostBattlePlan::SearchAndDestroy => {
                        center.sensors.detector.range = 0.0;

                        center.sensors.detector.enabled = false;

                        center.sensors.detector.rate_frames = 0;

                        center.sensors.detector.next_scan_frame = 0;
                        disabled_stealth_detector = true;
                        // C++ BattlePlanUpdate.cpp:745-749 divide vision/shroud by scalar.
                        let (vision, shroud) = remove_strategy_center_search_and_destroy_sight(
                            center.sensors.vision.vision_range,
                            center.sensors.vision.shroud_clearing_range,
                        );
                        center.sensors.vision.vision_range = vision;
                        center.set_shroud_clearing_range_with_partition_owner(
                            shroud,
                            &mut self.partition_manager,
                        );
                    }
                    HostBattlePlan::Bombardment => {
                        let _ = center.replace_weapon_set_slot(0, None);
                        let _ = center.replace_weapon_set_slot(1, None);
                        center.stop_attack(&mut crate::game_logic::ObjectAudio::queue(
                            &mut self.queued_audio_events,
                        ));
                        // C++ enableTurret(false) when leaving Bombardment.
                        center.turrets.turret_ai.turret_enabled = false;
                        center.turrets.turret_ai.turret_idle_scanning = false;
                        center.turrets.turret_ai.turret_holding = false;
                        center.turrets.turret_ai.turret_hold_until_frame = 0;
                        center.turrets.turret_ai.turret_idle_recentering = false;
                        center.turrets.turret_ai.turret_idle_scan_next_frame = 0;
                    }
                }
            }
            if self
                .special_ops.tactical_powers.battle_plans
                .active_center_battle_plan_count_for_player(player_id, prev)
                == 0
            {
                let inverted = prev.bonuses().inverted_for_removal();
                self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
            }

            // active_by_player is legacy single-plan presentation/bookkeeping.
            // Replace it with any still-active center plan rather than treating
            // it as the authority for independent plan membership.
            if self.special_ops.tactical_powers.battle_plans.active_plan_for_player(player_id) == Some(prev) {
                let replacement = self
                    .special_ops.tactical_powers.battle_plans
                    .door_states()
                    .iter()
                    .filter(|state| {
                        state.player_id == player_id
                            && state.status == HostBattlePlanTransition::Active
                    })
                    .find_map(|state| state.door_plan);
                if let Some(replacement) = replacement {
                    self.special_ops.tactical_powers.battle_plans.set_active_plan(player_id, replacement);
                } else {
                    self.special_ops.tactical_powers.battle_plans.clear_active_plan(player_id);
                }
            }
        }
        if disabled_stealth_detector {
            self.special_ops.tactical_powers.battle_plans.record_stealth_detector_disable();
        }

        // PLANSTATUS_NONE: paralyze troops residual (C++ setBattlePlan NONE).
        if plan.is_none() {
            if paralyze_on_none {
                let candidates: Vec<ObjectId> = self
                    .objects
                    .registered()
                    .filter_map(|(id, obj)| {
                        if !Self::battle_plan_object_in_player_scope(obj, player_id, team) {
                            return None;
                        }
                        crate::game_logic::host_strategy_center::is_legal_battle_plan_member_cpp_mask(
                            Self::battle_plan_object_kind_mask(obj),
                        )
                        .then_some(*id)
                    })
                    .collect();
                let mut paralyzed: u32 = 0;
                for id in candidates {
                    if self.apply_owned_paralyzed_disabled(id, paralyze_until) {
                        paralyzed = paralyzed.saturating_add(1);
                    }
                }
                if paralyzed > 0 {
                    self.special_ops.tactical_powers.battle_plans
                        .record_effect_application(0, false, paralyzed);
                }
            }
            return;
        }

        let plan = match plan {
            Some(p) => p,
            None => return,
        };

        // Strategy Center building residual bonuses. These are center-local and
        // therefore apply for every center even when another center already
        // contributes the same army plan count.
        let mut building_bonus = false;
        let mut enabled_stealth_detector = false;
        if let Some(center) = self.objects.get_mut(&center_id) {
            let is_center = center.plays(crate::game_logic::Role::StrategyCenter)
                || center.is_kind_of(KindOf::FSStrategyCenter);
            if is_center && center.is_alive() {
                match plan {
                    HostBattlePlan::HoldTheLine => {
                        let ratio = if center.active_body_ledger.max_health > 0.0 {
                            center.active_body_ledger.health.current / center.active_body_ledger.max_health
                        } else {
                            1.0
                        };
                        center.active_body_ledger.max_health *= STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR;
                        center.active_body_ledger.health.maximum = center.active_body_ledger.max_health;
                        {
                            let new_hp =
                                (center.active_body_ledger.max_health * ratio).clamp(0.0, center.active_body_ledger.max_health);
                            Self::write_object_health_authority_aware(
                                center,
                                new_hp,
                                &mut self.feedback.health_events,
                            );
                        }
                        building_bonus = true;
                    }
                    HostBattlePlan::SearchAndDestroy => {
                            if strategy_center_stealth_detector_enabled_for_plan(plan) {
                                center.sensors.detector.range =
                                    strategy_center_stealth_detection_range_when_enabled();
                                center.sensors.detector.enabled = true;

                                // DetectionRate residual: 500ms → 15 frames.
                                // setSDEnabled(true) → first scan immediate (next=0).
                                center.sensors.detector.rate_frames =
                                    crate::game_logic::host_strategy_center::STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES;
                                center.sensors.detector.next_scan_frame = 0;
                                enabled_stealth_detector = true;
                            }
                            // C++ BattlePlanUpdate.cpp:804-810 multiply vision/shroud by 2.0.
                            let (vision, shroud) = apply_strategy_center_search_and_destroy_sight(
                                center.sensors.vision.vision_range,
                                center.sensors.vision.shroud_clearing_range,
                            );
                            center.sensors.vision.vision_range = vision;
                            center.set_shroud_clearing_range_with_partition_owner(
                                shroud,
                                &mut self.partition_manager,
                            );
                            building_bonus = true;
                        }
                        HostBattlePlan::Bombardment => {
                            use crate::game_logic::host_strategy_center::{
                                STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG,
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
                                STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME,
                            };

                            // C++ AIUpdateInterface already owns the authored Strategy
                            // Center TurretAI; BattlePlanUpdate only enableTurret(true)'s
                            // it after unpack ACTIVE.  Hand-built host templates carry no
                            // typed AI module, so seed the same retail facts here rather
                            // than leaving the generic TurretAiState defaults behind.
                            center.turrets.turret_ai.turret_enabled = true;
                            center.turrets.turret_ai.turret_turn_rate_rad =
                                STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME.to_radians();
                            center.turrets.turret_ai.turret_angle_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
                            center.turrets.turret_ai.turret_pitch_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
                            center.turrets.turret_ai.turret_natural_angle_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
                            center.turrets.turret_ai.turret_natural_pitch_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
                            center.turrets.turret_runtime.pitch_rate = center.turrets.turret_ai.turret_turn_rate_rad;
                            center.turrets.turret_runtime.allows_pitch = true;
                            center.turrets.turret_runtime.fire_pitch =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG.to_radians();
                            let _ = center.replace_weapon_set_slot(0, Some(
                                crate::game_logic::host_strategy_center::strategy_center_gun_weapon(
                                ),
                            ));
                            let _ = center.replace_weapon_set_slot(1, None);
                            // TurretAI idle-scan: schedule first idle scan
                            // via leftover GameLogicRandomValue(min, max).
                            center.turrets.turret_ai.turret_idle_scan_index = 0;
                            center.turrets.turret_ai.turret_idle_scanning = false;
                            center.turrets.turret_ai.turret_holding = false;
                            center.turrets.turret_ai.turret_hold_until_frame = 0;
                            center.turrets.turret_ai.turret_idle_recentering = false;
                            center.turrets.turret_ai.turret_idle_scan_next_frame = frame.saturating_add(
                                crate::game_logic::host_strategy_center::idle_scan_interval_frames(
                                    &self.timing.logic_random,
                                ),
                            );
                            building_bonus = true;
                        }
                    }
                }
            }
        if enabled_stealth_detector {
            self.special_ops.tactical_powers.battle_plans.record_stealth_detector_enable();
        }

        // Apply the army delta only when this center caused the exact retail
        // 0→1 transition for this plan. A second same-plan center raises the
        // count to 2 without re-multiplying persistent scalar state.
        let mut buffs = 0;
        if self
            .special_ops.tactical_powers.battle_plans
            .active_center_battle_plan_count_for_player(player_id, plan)
            == 1
        {
            let bonus = plan.bonuses();
            buffs = self.apply_battle_plan_delta_to_player_objects(player_id, team, bonus);
        }

        self.special_ops.tactical_powers.battle_plans.set_active_plan(player_id, plan);
        self.special_ops.tactical_powers.battle_plans
            .record_effect_application(buffs, building_bonus, 0);
        let _ = frame;
    }

    /// Select a USA Strategy Center battle plan residual (intent → door residual).
    ///
    /// C++ BattlePlanUpdate::initiateIntentToDoSpecialPower sets desired plan;
    /// army buffs / building bonuses / turret / StealthDetector apply only when
    /// door residual reaches ACTIVE (setBattlePlan after unpack). Plan switch
    /// packs first (setBattlePlan NONE + paralyze), then unpacks new plan.
    ///
    /// Residual slice:
    /// - Bombardment: DAMAGE 120% + StrategyCenterGun after ACTIVE
    /// - HoldTheLine: armor 0.9 + center max-health ×2 after ACTIVE
    /// - SearchAndDestroy: RANGE 120% + building vision/shroud ×2 + StealthDetector 500 after ACTIVE
    /// - BattlePlanChangeParalyzeTime: 150 frames on PACKING (NONE transition)
    /// - AnimationTime **7000**ms → **210** frames pack/unpack
    /// - Bombardment non-natural turret → recenter (angle-based or **30** frame coast)
    /// - Turret natural-position pitch/yaw (NaturalTurretAngle **-90** /
    ///   NaturalTurretPitch **45** / rates **60** deg/s)
    ///
    /// Fail-closed: not full TurretAI idle-scan state machine /
    /// VisionObjectName spawn (createVisionObject disabled retail).
    /// Returns true when the residual selection was recorded.
    pub fn activate_battle_plan(
        &mut self,
        player_id: u32,
        plan: crate::game_logic::host_strategy_center::HostBattlePlan,
        strategy_center_id: Option<ObjectId>,
    ) -> bool {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlanDoorEvent, HostBattlePlanSelection,
        };

        let frame = self.timing.frame;
        let audio = plan.activate_audio();
        let audio_pos = strategy_center_id
            .and_then(|id| self.objects.get(&id).map(|o| o.get_position()))
            .unwrap_or(Vec3::ZERO);

        // No Strategy Center object: fail-closed immediate apply (no door residual).
        let Some(center_id) = strategy_center_id else {
            self.apply_battle_plan_set_battle_plan(player_id, Some(plan), None, false);
            let selection_id = self.special_ops.tactical_powers.battle_plans.alloc_id();
            self.special_ops.tactical_powers.battle_plans.record_selection(
                HostBattlePlanSelection {
                    id: selection_id,
                    player_id,
                    plan,
                    activate_frame: frame,
                    strategy_center_id: None,
                    buffs: 0,
                    building_bonus: false,
                    paralyzed: 0,
                },
                true,
            );
            self.queue_audio_event(
                AudioEventRequest::new(audio)
                    .with_position(audio_pos)
                    .with_priority(180),
            );
            return true;
        };

        // Turret natural residual for Bombardment pack gate (pitch/yaw + busy).
        let (turret_natural, recenter_frames) = self.battle_plan_turret_pack_facts(center_id);

        // Record selection intent (buffs deferred until BecameActive).
        let selection_id = self.special_ops.tactical_powers.battle_plans.alloc_id();
        self.special_ops.tactical_powers.battle_plans.record_selection(
            HostBattlePlanSelection {
                id: selection_id,
                player_id,
                plan,
                activate_frame: frame,
                strategy_center_id: Some(center_id),
                buffs: 0,
                building_bonus: false,
                paralyzed: 0,
            },
            false, // not active until unpack complete
        );

        // Start door (UNPACKING or PACKING / recenter).
        let door_events = self.special_ops.tactical_powers.battle_plans.begin_door(
            center_id,
            player_id,
            plan,
            frame,
            turret_natural,
            recenter_frames,
        );
        for event in door_events {
            match event {
                HostBattlePlanDoorEvent::BeganUnpacking {
                    center_id: cid,
                    player_id: pid,
                    plan: unpack_plan,
                } => {
                    self.announce_battle_plan_unpack(cid, pid, unpack_plan);
                }
                HostBattlePlanDoorEvent::Audio {
                    center_id: cid,
                    event: name,
                } => {
                    let pos = self
                        .objects
                        .get(&cid)
                        .map(|o| o.get_position())
                        .unwrap_or(audio_pos);
                    self.queue_audio_event(
                        AudioEventRequest::new(name)
                            .with_position(pos)
                            .with_priority(170),
                    );
                }
                HostBattlePlanDoorEvent::BeganPacking {
                    center_id: cid,
                    player_id: pid,
                } => {
                    // Immediate pack clear + paralyze (setBattlePlan NONE).
                    let stop_idle = self
                        .special_ops.tactical_powers.battle_plans
                        .door_state_for_center(cid)
                        .and_then(|s| s.door_plan)
                        == Some(
                            crate::game_logic::host_strategy_center::HostBattlePlan::SearchAndDestroy,
                        );
                    self.apply_battle_plan_set_battle_plan(pid, None, Some(cid), true);
                    self.special_ops.tactical_powers.battle_plans.record_pack_clear();
                    if stop_idle {
                        self.queue_search_and_destroy_idle_audio(cid, true);
                    }
                }
                HostBattlePlanDoorEvent::BeganRecenter { .. } => {
                    // Counter recorded in begin_door.
                }
                HostBattlePlanDoorEvent::BecameActive { .. } => {
                    // Not emitted from begin_door.
                }
            }
        }
        self.stamp_battle_plan_door_model_conditions();

        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            audio_pos,
            frame,
            Some(center_id),
            None,
        );

        true
    }

    /// C++ `BattlePlanUpdate::setStatus(TRANSITIONSTATUS_UNPACKING)`
    /// (`BattlePlanUpdate.cpp:513-578`): play the player-colored
    /// `RADAR_EVENT_BATTLE_PLAN` blip, post the localized
    /// `MESSAGE:BattlePlan*Initiated` UI message, and queue the plan's
    /// announcement audio.
    fn announce_battle_plan_unpack(
        &mut self,
        center_id: ObjectId,
        player_id: u32,
        plan: crate::game_logic::host_strategy_center::HostBattlePlan,
    ) {
        let pos = self
            .objects
            .get(&center_id)
            .map(|o| o.get_position())
            .unwrap_or(Vec3::ZERO);
        if let Some(player) = self.roster.players.get(&player_id) {
            self.host_create_player_radar_event(
                crate::game_logic::host_radar::pack_player_color_argb(player.color_rgb),
                pos,
                game_engine::common::system::radar::RadarEventType::BattlePlan,
            );
        }
        self.queue_radar_label_at(
            plan.message_label(),
            Vec::new(),
            pos,
            radar_notifications::RadarKind::Ally,
        );
        self.queue_audio_event(
            AudioEventRequest::new(plan.activate_audio())
                .with_position(pos)
                .with_priority(180),
        );
    }
}
