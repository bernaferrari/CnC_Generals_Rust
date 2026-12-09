//! Host combat `impl GameLogic` — `heroes_and_plans`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
#![allow(unused_imports, non_snake_case)]
use super::super::*;

impl GameLogic {
    /// TempWeaponBonusHelper clears the previous condition before setting the
    /// replacement. Each bit transition synchronously notifies the weapon set.
    pub(in crate::game_logic) fn set_owned_frenzy_bonus(
        &mut self,
        id: ObjectId,
        level: Option<u8>,
        until: u32,
    ) {
        let Some(object) = self.objects.get(&id) else { return };
        let old = object.weapon_bonus_frenzy.then_some(object.weapon_bonus_frenzy_level);
        let level = level.map(|level| level.clamp(1, 3));
        if old != level {
            if old.is_some() {
                self.objects.get_mut(&id).unwrap().clear_weapon_bonus_frenzy();
                self.notify_owned_weapon_bonus_change(id);
            }
            if let Some(level) = level {
                self.objects.get_mut(&id).unwrap().apply_weapon_bonus_frenzy(level, until);
                self.notify_owned_weapon_bonus_change(id);
            }
        } else if let Some(level) = level {
            self.objects.get_mut(&id).unwrap().apply_weapon_bonus_frenzy(level, until);
        }
    }

    pub(in crate::game_logic) fn notify_owned_weapon_bonus_change(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else { return };
        let rates = self.receiving_weapon_rates_of_fire(object);
        if let Some(object) = self.objects.get_mut(&id) {
            object.on_owned_weapon_bonus_change(self.frame, &rates, &self.logic_random);
        }
    }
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
        if let Some(receiving) = object.thing().template.receiving_client_template.as_ref() {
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
                .producer_id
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
                object.body_damage_scalar *= bonus.armor_scalar;
            }
            if bonus.sight_range_scalar != 1.0 {
                let object = self.objects.get_mut(&id).expect("validated object");
                object.vision_range *= bonus.sight_range_scalar;
                let shroud = object.shroud_clearing_range * bonus.sight_range_scalar;
                object.set_shroud_clearing_range_with_partition_owner(
                    shroud,
                    &mut self.partition_manager,
                );
                let object = self.objects.get_mut(&id).expect("validated object");
                object.battle_plan_sight_scalar_applied *= bonus.sight_range_scalar;
                if (object.battle_plan_sight_scalar_applied - 1.0).abs() < 0.0001 {
                    object.battle_plan_sight_scalar_applied = 1.0;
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
                    HostBattlePlan::Bombardment => &mut object.weapon_bonus_battle_plan_bombardment,
                    HostBattlePlan::HoldTheLine => &mut object.weapon_bonus_battle_plan_hold_the_line,
                    HostBattlePlan::SearchAndDestroy => {
                        &mut object.weapon_bonus_battle_plan_search_and_destroy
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
            .battle_plans
            .num_battle_plans_active_for_player(player_id)
            <= 0
        {
            return false;
        }
        let Some(bonus) = self
            .battle_plans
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
            .battle_plans
            .num_battle_plans_active_for_player(player_id)
            <= 0
        {
            return false;
        }
        let Some(bonus) = self
            .battle_plans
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
            .battle_plans
            .door_state_for_center(center_id)
            .and_then(|state| {
                (state.status == HostBattlePlanTransition::Active)
                    .then_some((state.player_id, state.door_plan?))
            })
        else {
            self.battle_plans.clear_door_for_center(center_id);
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
            .battle_plans
            .active_center_battle_plan_count_for_player(player_id, plan);
        self.battle_plans.clear_door_for_center(center_id);
        if count_before_delete == 1 {
            let inverted = plan.bonuses().inverted_for_removal();
            self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
        }
        if self.battle_plans.active_plan_for_player(player_id) == Some(plan) {
            let replacement = self
                .battle_plans
                .door_states()
                .iter()
                .filter(|state| {
                    state.player_id == player_id
                        && state.status == HostBattlePlanTransition::Active
                })
                .find_map(|state| state.door_plan);
            if let Some(replacement) = replacement {
                self.battle_plans.set_active_plan(player_id, replacement);
            } else {
                self.battle_plans.clear_active_plan(player_id);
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
    /// C++ TurretAI state machine residual:
    /// IDLE → IDLESCAN → HOLD → RECENTER → IDLE.
    ///
    /// Host residual:
    /// - After Min/MaxIdleScanInterval, rotate toward NaturalTurretAngle ± offset
    ///   (MaxIdleScanAngle **60**); pitch holds NaturalTurretPitch.
    /// - On scan complete: HoldTurret for RecenterTime (**60** frames default).
    /// - After hold: idle-recenter to natural angles, then schedule next scan.
    /// - Busy gun (attacking / target / pack recenter) cancels mid residual.
    pub(in super::super) fn tick_strategy_center_turret_idle_scan(&mut self) {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlan, HostBattlePlanTransition, STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG,
            hold_turret_elapsed, hold_turret_until_frame, idle_scan_desired_angle_deg,
            idle_scan_interval_frames, is_strategy_center_template, step_turret_toward_angles,
            step_turret_toward_natural, turret_angles_are_natural, turret_angles_at,
        };

        let frame = self.frame;
        // Bombardment ACTIVE centers (door residual WaitingToClose / Active).
        let centers: Vec<ObjectId> = self
            .battle_plans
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
            if !obj.is_alive() || !is_strategy_center_template(&obj.template_name) {
                continue;
            }
            if obj.weapon.is_none() {
                continue;
            }
            let busy = obj.status.attacking
                || obj.target.is_some()
                || matches!(
                    obj.ai_state(),
                    AIState::Attacking | AIState::AttackMoving | AIState::AttackingGround
                );
            // Snapshot residual state.
            let mut scanning = obj.turret_ai.turret_idle_scanning;
            let mut holding = obj.turret_ai.turret_holding;
            let mut idle_recentering = obj.turret_ai.turret_idle_recentering;
            let mut hold_until = obj.turret_ai.turret_hold_until_frame;
            let mut desired = obj.turret_ai.turret_idle_scan_desired_angle_deg;
            let mut next_frame = obj.turret_ai.turret_idle_scan_next_frame;
            let mut scan_index = obj.turret_ai.turret_idle_scan_index;
            let mut angle = obj.turret_ai.turret_angle_deg;
            let mut pitch = obj.turret_ai.turret_pitch_deg;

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
                        frame.saturating_add(idle_scan_interval_frames(&self.logic_random));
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
                            frame.saturating_add(idle_scan_interval_frames(&self.logic_random));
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
                desired = idle_scan_desired_angle_deg(&self.logic_random);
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
                obj.turret_ai.turret_idle_scanning = scanning;
                obj.turret_ai.turret_holding = holding;
                obj.turret_ai.turret_idle_recentering = idle_recentering;
                obj.turret_ai.turret_hold_until_frame = hold_until;
                obj.turret_ai.turret_idle_scan_desired_angle_deg = desired;
                obj.turret_ai.turret_idle_scan_next_frame = next_frame;
                obj.turret_ai.turret_idle_scan_index = scan_index;
                obj.turret_ai.turret_angle_deg = angle;
                obj.turret_ai.turret_pitch_deg = pitch;
            }
        }
        for _ in 0..scan_started {
            self.battle_plans.record_turret_idle_scan_start();
        }
        for _ in 0..scan_completed {
            self.battle_plans.record_turret_idle_scan_complete();
        }
        for _ in 0..hold_started {
            self.battle_plans.record_turret_hold_start();
        }
        for _ in 0..hold_completed {
            self.battle_plans.record_turret_hold_complete();
        }
        for _ in 0..idle_recenter_started {
            self.battle_plans.record_turret_idle_recenter_start();
        }
        for _ in 0..idle_recenter_completed {
            self.battle_plans.record_turret_idle_recenter_complete();
        }
    }

    /// C++ SabotageInternetCenterCrateCollide residual deepen.
    ///
    /// - `disableInternetCenterSpyVision` on every team FSInternetCenter
    /// - `setDisabledUntil(DISABLED_HACKED)` on the sabotaged center
    /// - `disableHacker` on contained occupants
    ///
    /// Returns (internet_centers_spy_disabled, hackers_disabled).

    /// C++ SabotageSuperweaponCrateCollide::executeCrateBehavior
    /// (`SabotageSuperweaponCrateCollide.cpp:117-126`): walk every behavior
    /// module, `getSpecialPower()`, `startPowerRecharge()` on each.
    ///
    /// Leftover `start_power_recharge_at` SharedNSync is
    /// `player.reset_or_start_special_power_ready_frame` (now + ReloadTime).
    /// Fire gate and HUD read that player timer, not the object module frame.
    pub(crate) fn apply_superweapon_sabotage_recharge(&mut self, target_id: ObjectId) -> bool {
        let Some(target) = self.objects.get(&target_id) else {
            return false;
        };
        if !target.is_alive() {
            return false;
        }
        let owner_id = self.player_owner_for_host_object(target);
        let modules = target.thing().template.special_power_modules.clone();

        let mut recharged: Vec<crate::command_system::SpecialPowerType> = Vec::new();
        let mut shared_resets: Vec<(crate::command_system::SpecialPowerType, f32)> = Vec::new();
        let mut authored_shared = Vec::new();
        {
            let Some(target) = self.objects.get_mut(&target_id) else {
                return false;
            };
            // C++ walks every behavior module and startPowerRecharge()s each
            // SpecialPowerModuleInterface (Spy + Emergency Repair + CIA, etc.).
            for module in &modules {
                if let Some(power) = module.command_power.as_ref() {
                    if !recharged.contains(power) {
                        recharged.push(power.clone());
                    }
                }
                let reload = module.reload_time_frames as f32 / 30.0;
                if module.shared_n_sync {
                    authored_shared.push((module.special_power_template.to_ascii_lowercase(), reload));
                } else {
                    target.authored_special_power_timers.entry(module.source_index).or_default().0 = reload;
                }
            }
            target.refresh_special_power_aggregate_cooldown();
            let leftover: Vec<crate::command_system::SpecialPowerType> = target
                .special_power_cooldowns
                .keys()
                .filter(|p| !recharged.contains(p))
                .cloned()
                .collect();
            for power in leftover {
                target.start_power_recharge(&power);
                if crate::game_logic::host_special_power_enum_residual::special_power_uses_shared_synced_timer(
                    &power,
                ) && !shared_resets.iter().any(|(p, _)| p == &power)
                {
                    let reload = crate::game_logic::host_special_power_enum_residual::special_power_reload_seconds(
                        &power,
                    )
                    .unwrap_or(target.special_power_cooldown)
                    .max(0.0);
                    shared_resets.push((power.clone(), reload));
                }
                recharged.push(power);
            }
            if recharged.is_empty() && modules.is_empty() {
                // Host residual single-slot when no modules / map entries exist.
                target.set_special_power_ready(false);
                if target.special_power_cooldown <= 0.0 {
                    target.special_power_cooldown = 10.0;
                }
                target.special_power_cooldown_remaining = target.special_power_cooldown;
            }
        }
        if let Some(pid) = owner_id {
            if let Some(player) = self.get_player_mut(pid) {
                for (template, reload) in authored_shared {
                    if let Some(remaining) = player.authored_special_power_timers.get_mut(&template) {
                        *remaining = reload;
                    } else {
                        player.authored_special_power_timers.insert(template, 0.0);
                    }
                }
                for (power, reload) in shared_resets {
                    player.reset_shared_special_power_timer(&power, reload);
                }
            }
        }
        let _ = self
            .special_power_strikes
            .reset_timers_for_source_object(target_id);
        true
    }

    pub(crate) fn apply_internet_center_sabotage_residual(
        &mut self,
        center_id: ObjectId,
        owner_team: Team,
        until_frame: u32,
    ) -> (u32, u32) {
        // 1) All team internet centers: SpyVision disabled until frame.
        let center_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && o.team == owner_team
                    // C++ `disableInternetCenterSpyVision` queries the exact
                    // `KINDOF_FS_INTERNET_CENTER`; an InternetHackContain
                    // alone is not that sabotage target.
                    && o.is_kind_of(KindOf::FSInternetCenter)
            })
            .map(|(id, _)| *id)
            .collect();
        let mut centers = 0u32;
        for cid in &center_ids {
            if let Some(c) = self.objects.get_mut(cid) {
                c.apply_spy_vision_disabled_until(until_frame);
                // C++ SpyVisionUpdate::setDisabledUntilFrame → m_resetTimersNextUpdate.
                c.status.spy_vision_reset_timers = true;
                centers = centers.saturating_add(1);
            }
        }

        // 2) Sabotaged center DISABLED_HACKED (visual fluff residual).
        let mut hackers = 0u32;
        let mut occupants: Vec<ObjectId> = self
            .objects
            .get(&center_id)
            .map(|c| c.contained_units())
            .unwrap_or_default();
        // Also collect reverse contained_by residual (garrison / fail-open).
        for (id, o) in self.objects.registered() {
            if o.contained_by == Some(center_id) && !occupants.contains(id) {
                occupants.push(*id);
            }
        }
        if self.apply_owned_hacked_disabled(center_id, until_frame) {
            if let Some(target) = self.objects.get_mut(&center_id) {
                target.apply_spy_vision_disabled_until(until_frame);
            }
        }

        // 3) Contained hackers DISABLED_HACKED residual.
        for hid in occupants {
            if self.apply_owned_hacked_disabled(hid, until_frame) {
                hackers = hackers.saturating_add(1);
            }
        }
        (centers.max(1), hackers) // at least the primary center counted
    }

    /// AmericaParachute FreeFallDamage residual: destroy chute mid-air.
    ///
    /// C++ ParachuteContain::onDie while significantly above terrain applies
    /// FreeFallDamagePercent (**0.5**) max-health DAMAGE_FALLING residual and
    /// leaves the rider freefalling (chute closed). Fail-closed: not full
    /// physics fling / DEATH_SPLATTED SlowDeath matrix.
    ///
    /// `id` may be:
    /// - a parachuting pilot/rider (legacy host residual path), or
    /// - an AmericaParachute container (C++ onDie on the chute Object).
    ///
    /// Returns true when residual applied to at least one rider/pilot.
    pub fn destroy_eject_parachute_midair(&mut self, id: ObjectId) -> generals_sim::GameLogicResult<bool> {
        self.destroy_eject_parachute_midair_with_effects(
            id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn destroy_eject_parachute_midair_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
        use crate::game_logic::host_usa_pilot::{
            HostDeathType, PILOT_FREE_FALL_DAMAGE_AUDIO, free_fall_damage_amount,
            should_apply_parachute_free_fall_damage,
        };

        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        let is_chute = obj
            .template_name
            .eq_ignore_ascii_case(HIJACKER_PARACHUTE_NAME);
        let height = obj.get_position().y;
        let chute_parachuting = obj.is_parachuting() || is_chute;
        if !should_apply_parachute_free_fall_damage(chute_parachuting, height) {
            return Ok(false);
        }

        // Container path: removeAllContained + FreeFallDamage each rider.
        if is_chute {
            let riders = obj.contained_units();
            let chute_pos = obj.get_position();
            let mut any = false;
            for rid in riders {
                // Exit contain residual.
                if let Some(chute) = self.objects.get_mut(&id) {
                    let _ = chute.exit_transport_with_partition_owner(
                        rid,
                        &mut self.ownership_events,
                        &mut self.partition_manager,
                    );
                }
                let applied = self.apply_rider_free_fall_damage_with_effects(
                    rid,
                    chute_pos,
                    presentation_effects,
                )?;
                any |= applied;
            }
            // Kill chute residual (if not already dying).
            if let Some(chute) = self.objects.get_mut(&id) {
                chute.clear_eject_parachuting();
                if chute.is_alive() {
                    let hp = chute.health.current.max(1.0);
                    {
                        chute.internal_change_health(-chute.health.current);
                    }
                    chute.status.destroyed = true;
                    chute.status.death_type = HostDeathType::Normal;
                }
            }
            if any {
                self.car_bomb.record_airborne_parachute_free_fall();
            }
            return Ok(any);
        }

        // Legacy pilot/rider path (no separate chute Object).
        self.apply_rider_free_fall_damage_with_effects(id, obj.get_position(), presentation_effects)
    }

    /// Apply FreeFallDamagePercent residual to one rider and leave freefalling.
    pub(in super::super) fn apply_rider_free_fall_damage(
        &mut self,
        rider_id: ObjectId,
        eject_pos: glam::Vec3,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_rider_free_fall_damage_with_effects(
            rider_id,
            eject_pos,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn apply_rider_free_fall_damage_with_effects(
        &mut self,
        rider_id: ObjectId,
        eject_pos: glam::Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_usa_pilot::{
            HostDeathType, PILOT_FREE_FALL_DAMAGE_AUDIO, free_fall_damage_amount,
            should_apply_parachute_free_fall_damage,
        };

        let Some(rider) = self.objects.get(&rider_id) else {
            return Ok(false);
        };
        // Rider may still be parachuting from chute; height from eject pos.
        let height = eject_pos.y.max(rider.get_position().y);
        if !should_apply_parachute_free_fall_damage(true, height) {
            return Ok(false);
        }
        let max_hp = rider.health.maximum.max(rider.max_health);
        let dmg = free_fall_damage_amount(max_hp);

        let destroyed = if let Some(r) = self.objects.get_mut(&rider_id) {
            let containment_actor_id = r.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.ai_groups,
                &mut self.pathfinding_system,
                containment_actor_id,
                None,
                true,
            );
            let r = self
                .objects
                .get_mut(&containment_actor_id)
                .expect("containment operation preserves this birth");
            r.set_ai_state(
                AIState::Idle,
                self.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            let _ = r;
            if !self.set_owned_object_position_with_effects(containment_actor_id, eject_pos, self.frame, presentation_effects) {
                return Ok(false);
            }
            let Some(r) = self.objects.get_mut(&containment_actor_id) else { return Ok(false) };
            // C++ ParachuteContain::onDie: chute gone, rider setAllowToFall + setIsInFreeFall.
            r.set_status_parachute_open(false);
            r.set_status_parachuting(false);
            r.physics_motion.allow_to_fall = true;
            r.physics_motion.is_in_freefall = true;
            r.status.airborne_target = true;
            r.set_status_masked(false);
            r.set_status_unselectable(false);
            r.set_status_no_collisions(false);
            // DAMAGE_FALLING / DEATH_SPLATTED residual if this kill finishes them.
            let receiving_damage_id = r.id;
            let killed = self.apply_residual_damage_owned_with_effects(
                receiving_damage_id,
                dmg,
                None,
                crate::game_logic::combat::DamageType::Falling,
                HostDeathType::Splatted,
                None,
                presentation_effects,
            )?;
            let r = self
                .objects
                .get_mut(&receiving_damage_id)
                .expect("bounded residual victim remains installed");
            if !killed {
                r.physics_motion.allow_to_fall = true;
                r.physics_motion.is_in_freefall = true;
                r.status.airborne_target = true;
            }
            killed
        } else {
            return Ok(false);
        };

        self.usa_pilot.record_free_fall_damage();
        self.queue_audio_event(
            AudioEventRequest::new(PILOT_FREE_FALL_DAMAGE_AUDIO)
                .with_object(rider_id)
                .with_position(eject_pos)
                .with_priority(160),
        );
        if destroyed {
            let _ = self.mark_object_for_destruction_with_effects(rider_id, None, presentation_effects);
        }
        Ok(true)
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
        let has_target = c.target.is_some();
        let now_secs = self.frame as f32 * LOGIC_FRAME_TIMESTEP;
        let last_fire_age = c.weapon.as_ref().map(|w| {
            let age_secs = (now_secs - w.last_fire_time).max(0.0);
            (age_secs * 30.0).floor() as u32
        });
        let natural = strategy_center_turret_is_natural_with_angles(
            is_attacking,
            has_target,
            last_fire_age,
            c.turret_ai.turret_angle_deg,
            c.turret_ai.turret_pitch_deg,
        );
        let busy = is_attacking
            || has_target
            || last_fire_age.is_some_and(|a| a < BATTLE_PLAN_TURRET_RECENTER_FRAMES);
        let frames = strategy_center_turret_recenter_frames(
            busy,
            c.turret_ai.turret_angle_deg,
            c.turret_ai.turret_pitch_deg,
        );
        (natural, frames)
    }

    /// Tick BattlePlanUpdate pack/unpack door residual (AnimationTime frames).
    ///
    /// Advances OPENING → WAITING_TO_CLOSE (BecameActive → setBattlePlan) and
    /// CLOSING → IDLE → UNPACKING. Packing start clears army effects
    /// (setBattlePlan NONE + paralyze). Recenter residual may delay pack.
    /// While recentering, steps Strategy Center turret pitch/yaw toward natural.
    /// Also ticks TurretAI idle-scan residual for Bombardment ACTIVE centers.
    pub(in super::super) fn tick_battle_plan_door_residuals(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.tick_battle_plan_door_residuals_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(in super::super) fn tick_battle_plan_door_residuals_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlanDoorEvent, step_turret_toward_natural,
        };

        // Step Bombardment turret angles toward natural while recenter residual runs.
        let centering: Vec<ObjectId> = self
            .battle_plans
            .door_states()
            .iter()
            .filter(|s| s.centering_turret)
            .map(|s| s.center_id)
            .collect();
        for cid in centering {
            if let Some(obj) = self.objects.get_mut(&cid) {
                // Pack recenter cancels idle-scan / Hold / idle-recenter residual.
                obj.turret_ai.turret_idle_scanning = false;
                obj.turret_ai.turret_holding = false;
                obj.turret_ai.turret_hold_until_frame = 0;
                obj.turret_ai.turret_idle_recentering = false;
                let (a, p) = step_turret_toward_natural(obj.turret_ai.turret_angle_deg, obj.turret_ai.turret_pitch_deg);
                obj.turret_ai.turret_angle_deg = a;
                obj.turret_ai.turret_pitch_deg = p;
            }
        }

        // TurretAI idle-scan residual (Bombardment ACTIVE, idle gun).
        self.tick_strategy_center_turret_idle_scan();
        // TurretAI idle mood-target residual (friend_checkForIdleMoodTarget).
        self.tick_strategy_center_turret_mood_target(presentation_effects)?;

        let frame = self.frame;
        // C++ ACTIVE update checks `m_currentPlan != m_desiredPlan` every
        // frame. Selections made during UNPACKING therefore pack only after
        // the newly activated plan has had one ACTIVE update boundary, not by
        // restarting or replacing the opening door animation.
        let switch_requests: Vec<(ObjectId, u32, crate::game_logic::host_strategy_center::HostBattlePlan)> = self
            .battle_plans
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
            events.extend(self.battle_plans.begin_door_residual(
                center_id,
                player_id,
                desired,
                frame,
                turret_natural,
                recenter_frames,
            ));
        }
        events.extend(self.battle_plans.tick_door_residuals(frame));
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
                    self.battle_plans.record_delayed_active_apply();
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
                        .battle_plans
                        .door_state_for_center(center_id)
                        .and_then(|s| s.door_plan)
                        == Some(
                            crate::game_logic::host_strategy_center::HostBattlePlan::SearchAndDestroy,
                        );
                    self.apply_battle_plan_set_battle_plan(player_id, None, Some(center_id), true);
                    self.battle_plans.record_pack_clear();
                    if stop_idle {
                        self.queue_search_and_destroy_idle_audio(center_id, true);
                    }
                }
                HostBattlePlanDoorEvent::BeganRecenter { .. } => {
                    // Counter already recorded in begin_door_residual.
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
            .battle_plans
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

    /// C++ BattlePlanUpdate::setBattlePlan residual (army + building effects).
    ///
    /// Army bonuses now follow retail Player::changeBattlePlan: each plan has
    /// an independent per-player count, only 0→1 applies the positive delta,
    /// and only 1→0 applies the inverted delta. Building effects remain scoped
    /// to the Strategy Center whose BattlePlanUpdate changed state.
    pub(in super::super) fn apply_battle_plan_set_battle_plan(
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

        let frame = self.frame;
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
            if let Some(prev) = self.battle_plans.active_plan_for_player(player_id) {
                let inverted = prev.bonuses().inverted_for_removal();
                self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
            }
            if plan.is_none() {
                self.battle_plans.clear_active_plan(player_id);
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
                        self.battle_plans
                            .record_effect_application(0, false, paralyzed);
                    }
                }
                return;
            }
            let Some(new_plan) = plan else { return };
            let bonus = new_plan.bonuses();
            let buffs = self.apply_battle_plan_delta_to_player_objects(player_id, team, bonus);
            self.battle_plans.set_active_plan(player_id, new_plan);
            self.battle_plans
                .record_effect_application(buffs, false, 0);
            return;
        };

        // The center that started PACKING still carries its old `door_plan` as
        // animation bookkeeping, while its status no longer counts as ACTIVE.
        // That is exactly the host projection of m_planAffectingArmy becoming
        // NONE before the door closes.
        let previous_plan = if plan.is_none() {
            self.battle_plans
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
                        let ratio = if center.max_health > 0.0 {
                            center.health.current / center.max_health
                        } else {
                            1.0
                        };
                        center.max_health /=
                            STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR.max(0.01);
                        center.health.maximum = center.max_health;
                        {
                            let new_hp = (center.max_health * ratio).clamp(0.0, center.max_health);
                            Self::write_object_health_authority_aware(
                                center,
                                new_hp,
                                &mut self.health_events,
                            );
                        }
                    }
                    HostBattlePlan::SearchAndDestroy => {
                        center.detector.range = 0.0;

                        center.detector.enabled = false;

                        center.detector.rate_frames = 0;

                        center.detector.next_scan_frame = 0;
                        disabled_stealth_detector = true;
                        // C++ BattlePlanUpdate.cpp:745-749 divide vision/shroud by scalar.
                        let (vision, shroud) = remove_strategy_center_search_and_destroy_sight(
                            center.vision_range,
                            center.shroud_clearing_range,
                        );
                        center.vision_range = vision;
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
                        center.turret_ai.turret_enabled = false;
                        center.turret_ai.turret_idle_scanning = false;
                        center.turret_ai.turret_holding = false;
                        center.turret_ai.turret_hold_until_frame = 0;
                        center.turret_ai.turret_idle_recentering = false;
                        center.turret_ai.turret_idle_scan_next_frame = 0;
                    }
                }
            }
            if self
                .battle_plans
                .active_center_battle_plan_count_for_player(player_id, prev)
                == 0
            {
                let inverted = prev.bonuses().inverted_for_removal();
                self.apply_battle_plan_delta_to_player_objects(player_id, team, inverted);
            }

            // active_by_player is legacy single-plan presentation/bookkeeping.
            // Replace it with any still-active center plan rather than treating
            // it as the authority for independent plan membership.
            if self.battle_plans.active_plan_for_player(player_id) == Some(prev) {
                let replacement = self
                    .battle_plans
                    .door_states()
                    .iter()
                    .filter(|state| {
                        state.player_id == player_id
                            && state.status == HostBattlePlanTransition::Active
                    })
                    .find_map(|state| state.door_plan);
                if let Some(replacement) = replacement {
                    self.battle_plans.set_active_plan(player_id, replacement);
                } else {
                    self.battle_plans.clear_active_plan(player_id);
                }
            }
        }
        if disabled_stealth_detector {
            self.battle_plans.record_stealth_detector_disable();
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
                    self.battle_plans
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
            let is_center = is_strategy_center_template(&center.template_name)
                || center.is_kind_of(KindOf::FSStrategyCenter);
            if is_center && center.is_alive() {
                match plan {
                    HostBattlePlan::HoldTheLine => {
                        let ratio = if center.max_health > 0.0 {
                            center.health.current / center.max_health
                        } else {
                            1.0
                        };
                        center.max_health *= STRATEGY_CENTER_HOLD_THE_LINE_MAX_HEALTH_SCALAR;
                        center.health.maximum = center.max_health;
                        {
                            let new_hp =
                                (center.max_health * ratio).clamp(0.0, center.max_health);
                            Self::write_object_health_authority_aware(
                                center,
                                new_hp,
                                &mut self.health_events,
                            );
                        }
                        building_bonus = true;
                    }
                    HostBattlePlan::SearchAndDestroy => {
                            if strategy_center_stealth_detector_enabled_for_plan(plan) {
                                center.detector.range =
                                    strategy_center_stealth_detection_range_when_enabled();
                                center.detector.enabled = true;

                                // DetectionRate residual: 500ms → 15 frames.
                                // setSDEnabled(true) → first scan immediate (next=0).
                                center.detector.rate_frames =
                                    crate::game_logic::host_strategy_center::STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES;
                                center.detector.next_scan_frame = 0;
                                enabled_stealth_detector = true;
                            }
                            // C++ BattlePlanUpdate.cpp:804-810 multiply vision/shroud by 2.0.
                            let (vision, shroud) = apply_strategy_center_search_and_destroy_sight(
                                center.vision_range,
                                center.shroud_clearing_range,
                            );
                            center.vision_range = vision;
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
                            center.turret_ai.turret_enabled = true;
                            center.turret_ai.turret_turn_rate_rad =
                                STRATEGY_CENTER_TURRET_TURN_DEG_PER_FRAME.to_radians();
                            center.turret_ai.turret_angle_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
                            center.turret_ai.turret_pitch_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
                            center.turret_ai.turret_natural_angle_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_ANGLE_DEG;
                            center.turret_ai.turret_natural_pitch_deg =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG;
                            center.turret_runtime.pitch_rate = center.turret_ai.turret_turn_rate_rad;
                            center.turret_runtime.allows_pitch = true;
                            center.turret_runtime.fire_pitch =
                                STRATEGY_CENTER_NATURAL_TURRET_PITCH_DEG.to_radians();
                            let _ = center.replace_weapon_set_slot(0, Some(
                                crate::game_logic::host_strategy_center::strategy_center_gun_weapon(
                                ),
                            ));
                            let _ = center.replace_weapon_set_slot(1, None);
                            // TurretAI idle-scan residual: schedule first idle scan
                            // via leftover GameLogicRandomValue(min, max).
                            center.turret_ai.turret_idle_scan_index = 0;
                            center.turret_ai.turret_idle_scanning = false;
                            center.turret_ai.turret_holding = false;
                            center.turret_ai.turret_hold_until_frame = 0;
                            center.turret_ai.turret_idle_recentering = false;
                            center.turret_ai.turret_idle_scan_next_frame = frame.saturating_add(
                                crate::game_logic::host_strategy_center::idle_scan_interval_frames(
                                    &self.logic_random,
                                ),
                            );
                            building_bonus = true;
                        }
                    }
                }
            }
        if enabled_stealth_detector {
            self.battle_plans.record_stealth_detector_enable();
        }

        // Apply the army delta only when this center caused the exact retail
        // 0→1 transition for this plan. A second same-plan center raises the
        // count to 2 without re-multiplying persistent scalar state.
        let mut buffs = 0;
        if self
            .battle_plans
            .active_center_battle_plan_count_for_player(player_id, plan)
            == 1
        {
            let bonus = plan.bonuses();
            buffs = self.apply_battle_plan_delta_to_player_objects(player_id, team, bonus);
        }

        self.battle_plans.set_active_plan(player_id, plan);
        self.battle_plans
            .record_effect_application(buffs, building_bonus, 0);
        let _ = frame;
    }

    /// Activate Frenzy / Rage residual: temporary ally attack buff in radius.
    ///
    /// Matches retail SuperweaponFrenzy → Frenzy_InvisibleMarker WeaponBonusUpdate:
    /// - Radius residual 200 (RadiusCursorRadius / BonusRange)
    /// - BonusDuration 10000/20000/30000 ms by level (FRENZY_ONE/TWO/THREE)
    /// - DAMAGE 110% / 120% / 130% while buffed
    /// - Allies (player relationship ALLOW_ALLIES), CAN_ATTACK residual, not STRUCTURE
    /// - iterateContained: garrison/transport passengers of an in-range ally
    ///   container get the buff even when the container is STRUCTURE
    ///
    /// Fail-closed: not full OCL marker object / science upgrade matrix / particle.
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_frenzy(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
    ) -> bool {
        self.activate_frenzy_with_effects(
            player_id,
            location,
            caster_id,
            level,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_frenzy_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_frenzy::HostFrenzyLevel,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_frenzy::{
            FRENZY_ACTIVATE_AUDIO, HOST_FRENZY_RADIUS, HostFrenzy, in_frenzy_radius_2d,
            is_legal_frenzy_target,
        };
        use game_engine::common::game_common::Relationship;
        use std::collections::HashSet;

        let frame = self.frame;
        let duration = level.duration_frames();
        let until = frame.saturating_add(duration);
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .unwrap_or_else(|| match player_id {
                0 => Team::USA,
                1 => Team::China,
                2 => Team::GLA,
                _ => Team::Neutral,
            });
        let caster_owner = caster_id
            .and_then(|cid| self.objects.get(&cid))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(player_id));
        let caster_team_instance = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team_instance_name.clone()))
            .unwrap_or_default();

        // Snapshot in-range objects (include STRUCTURE so contained walk can fire).
        let candidates: Vec<(ObjectId, bool, bool, bool, bool, Vec<ObjectId>)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let pos = obj.get_position();
                if !in_frenzy_radius_2d(center, (pos.x, pos.z), HOST_FRENZY_RADIUS) {
                    return None;
                }
                let is_structure = obj.is_kind_of(KindOf::Structure);
                let obj_owner = self.player_owner_for_host_object(obj);
                let is_ally = match (caster_owner, obj_owner) {
                    (Some(_), Some(_)) => {
                        GameLogic::object_relationship_from_owners(
                            &self.team_factory,
                            &self.players,
                            caster_owner,
                            &caster_team_instance,
                            obj.owner_player_id,
                            &obj.team_instance_name,
                        ) == Relationship::Allies
                    }
                    _ => obj.team == caster_team && caster_team != Team::Neutral,
                };
                let can_attack = obj.can_attack()
                    || obj.weapon.is_some()
                    || obj.secondary_weapon.is_some()
                    || obj.tertiary_weapon.is_some();
                let under_construction =
                    obj.status.under_construction || obj.construction_percent + 0.001 < 1.0;
                Some((
                    *id,
                    is_structure,
                    is_ally,
                    can_attack,
                    under_construction,
                    obj.contained_units(),
                ))
            })
            .collect();

        let mut buffs: u32 = 0;
        let mut applied: HashSet<ObjectId> = HashSet::new();
        let mut contained_ids: Vec<ObjectId> = Vec::new();
        for (id, is_structure, is_ally, can_attack, under_construction, occupants) in candidates {
            if is_ally {
                contained_ids.extend(occupants);
            }
            if !is_legal_frenzy_target(is_structure, true, is_ally, can_attack, under_construction)
            {
                continue;
            }
            if !applied.insert(id) {
                continue;
            }
            if !self.objects.get(&id).is_some_and(|target| target.is_alive()) {
                continue;
            }
            self.set_owned_frenzy_bonus(id, Some(level.as_u8()), until);
            buffs = buffs.saturating_add(1);
        }

        // C++ WeaponBonusUpdate iterateContained — KindOf only (container already Allies).
        for occ_id in contained_ids {
            if !applied.insert(occ_id) {
                continue;
            }
            let Some(occ) = self.objects.get(&occ_id) else {
                continue;
            };
            if !occ.is_alive() {
                continue;
            }
            let is_structure = occ.is_kind_of(KindOf::Structure);
            let can_attack = occ.can_attack()
                || occ.weapon.is_some()
                || occ.secondary_weapon.is_some()
                || occ.tertiary_weapon.is_some();
            let under_construction =
                occ.status.under_construction || occ.construction_percent + 0.001 < 1.0;
            if !is_legal_frenzy_target(is_structure, true, true, can_attack, under_construction) {
                continue;
            }
            self.set_owned_frenzy_bonus(occ_id, Some(level.as_u8()), until);
            buffs = buffs.saturating_add(1);
        }

        let frenzy_id = self.frenzies.alloc_id();
        self.frenzies.record_activation(HostFrenzy {
            id: frenzy_id,
            player_id,
            location,
            radius: HOST_FRENZY_RADIUS,
            level,
            activate_frame: frame,
            expire_frame: until,
            caster_id,
            buffs,
        });

        self.queue_audio_event(
            AudioEventRequest::new(FRENZY_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        // C++ SUPERWEAPON_Frenzy* OCL Frenzy_InvisibleMarker + DeletionUpdate residual.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305).
        let _ = self.spawn_frenzy_invisible_marker_with_effects(
            caster_team,
            location,
            level,
            caster_id,
            presentation_effects,
        );

        true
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
    /// - Turret natural-position pitch/yaw residual (NaturalTurretAngle **-90** /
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

        let frame = self.frame;
        let audio = plan.activate_audio();
        let audio_pos = strategy_center_id
            .and_then(|id| self.objects.get(&id).map(|o| o.get_position()))
            .unwrap_or(Vec3::ZERO);

        // No Strategy Center object: fail-closed immediate apply (no door residual).
        let Some(center_id) = strategy_center_id else {
            self.apply_battle_plan_set_battle_plan(player_id, Some(plan), None, false);
            let selection_id = self.battle_plans.alloc_id();
            self.battle_plans.record_selection(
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
        let selection_id = self.battle_plans.alloc_id();
        self.battle_plans.record_selection(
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

        // Start door residual (UNPACKING or PACKING / recenter).
        let door_events = self.battle_plans.begin_door_residual(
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
                        .battle_plans
                        .door_state_for_center(cid)
                        .and_then(|s| s.door_plan)
                        == Some(
                            crate::game_logic::host_strategy_center::HostBattlePlan::SearchAndDestroy,
                        );
                    self.apply_battle_plan_set_battle_plan(pid, None, Some(cid), true);
                    self.battle_plans.record_pack_clear();
                    if stop_idle {
                        self.queue_search_and_destroy_idle_audio(cid, true);
                    }
                }
                HostBattlePlanDoorEvent::BeganRecenter { .. } => {
                    // Counter recorded in begin_door_residual.
                }
                HostBattlePlanDoorEvent::BecameActive { .. } => {
                    // Not emitted from begin_door_residual.
                }
            }
        }
        self.stamp_battle_plan_door_model_conditions();

        let _ = self.combat_particles.spawn(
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
        if let Some(player) = self.players.get(&player_id) {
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

    /// Host Emergency Repair residual registry (activate + honesty).
    pub fn emergency_repairs(
        &self,
    ) -> &crate::game_logic::host_emergency_repair::HostEmergencyRepairRegistry {
        &self.emergency_repairs
    }

    /// Host Cleanup Area residual registry (activate + honesty).
    pub fn cleanup_areas(&self) -> &crate::game_logic::host_cleanup_area::HostCleanupAreaRegistry {
        &self.cleanup_areas
    }

    /// Activate Cleanup Area: C++ CleanupAreaPower → setCleanupAreaParameters.
    /// Never recharges. Ambulance drives to the click, then sprays until clean.
    pub fn activate_cleanup_area(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_AREA_ACTIVATE_AUDIO, HOST_CLEANUP_AREA_RADIUS, HOST_CLEANUP_MAX_MOVE_DISTANCE,
            HostCleanupArea, HostCleanupAreaOrder, is_cleanup_area_caster,
        };

        let Some(cid) = caster_id else {
            return false;
        };
        let Some(caster) = self.objects.get(&cid) else {
            return false;
        };
        if !caster.is_alive()
            || caster.is_disabled()
            || !is_cleanup_area_caster(&caster.template_name)
        {
            return false;
        }
        let from = caster.get_position();

        // C++ CleanupHazardUpdate::setCleanupAreaParameters: store pos/range, aiMoveToPosition.
        self.cleanup_areas
            .set_cleanup_area_parameters(HostCleanupAreaOrder {
                caster_id: cid,
                player_id,
                location,
                move_range: HOST_CLEANUP_MAX_MOVE_DISTANCE,
                next_shot_frame: self.frame,
            });
        // C++ CleanupHazardUpdate::setCleanupAreaParameters issues
        // `aiMoveToPosition(pos, CMD_FROM_AI)` — explicitly AI-sourced so a
        // later player/script order is detectable and aborts the cleanup.
        self.unit_command_ai_move_to(cid, location);

        let entry_id = self.cleanup_areas.alloc_id();
        self.cleanup_areas.record_activation(HostCleanupArea {
            id: entry_id,
            player_id,
            location,
            radius: HOST_CLEANUP_AREA_RADIUS,
            activate_frame: self.frame,
            caster_id: Some(cid),
            radiation_cleared: 0,
            toxin_cleared: 0,
            mines_cleared: 0,
        });
        self.queue_audio_event(
            AudioEventRequest::new(CLEANUP_AREA_ACTIVATE_AUDIO)
                .with_position(from)
                .with_priority(170),
        );
        true
    }

    /// C++ CleanupHazardUpdate::update — drive first, then scan/spray until clean.
    pub fn update_cleanup_area_orders(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_cleanup_area_orders_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_cleanup_area_orders_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_cleanup_area::{
            HOST_CLEANUP_ARRIVE_DISTANCE, HOST_CLEANUP_SCAN_RANGE,
            HOST_CLEANUP_WEAPON_ATTACK_RANGE, HOST_CLEANUP_WEAPON_DELAY_FRAMES,
        };

        let frame = self.frame;
        let orders = self.cleanup_areas.take_orders();
        let mut keep = Vec::new();
        for mut order in orders {
            let Some(caster) = self.objects.get(&order.caster_id) else {
                continue;
            };
            if !caster.is_alive() {
                continue;
            }
            if caster.is_disabled() {
                keep.push(order);
                continue;
            }
            let cpos = caster.get_position();
            let dest = caster.movement.target_position;
            let ai = caster.ai_state().clone();
            let caster_team = caster.team;

            // Player cancel residual: a new move far from the click is not AI cleanup.
            if let Some(d) = dest {
                let dx = d.x - order.location.x;
                let dz = d.z - order.location.z;
                let max = order.move_range + HOST_CLEANUP_SCAN_RANGE;
                if dx * dx + dz * dz > max * max
                    && matches!(ai, AIState::Moving | AIState::AttackMoving)
                {
                    continue;
                }
            }

            let arriving = {
                let dx = cpos.x - order.location.x;
                let dz = cpos.z - order.location.z;
                dx * dx + dz * dz <= HOST_CLEANUP_ARRIVE_DISTANCE * HOST_CLEANUP_ARRIVE_DISTANCE
            };
            // C++ fireWhenReady only attacks when idle/busy. Drive first while Moving.
            let can_spray =
                arriving || matches!(ai, AIState::Idle | AIState::SpecialAbility) || dest.is_none();
            if !can_spray {
                keep.push(order);
                continue;
            }

            let scan_r = HOST_CLEANUP_SCAN_RANGE + order.move_range;
            let hazard = self.find_cleanup_hazard_near(order.location, scan_r, caster_team);
            if let Some(hpos) = hazard {
                let dx = cpos.x - hpos.x;
                let dz = cpos.z - hpos.z;
                let attack = HOST_CLEANUP_WEAPON_ATTACK_RANGE;
                if dx * dx + dz * dz > attack * attack {
                    // C++ CleanupHazardUpdate moves are CMD_FROM_AI (cpp:165).
                    self.unit_command_ai_move_to(order.caster_id, hpos);
                    keep.push(order);
                    continue;
                }
                if frame >= order.next_shot_frame {
                    if self
                        .spawn_cleanup_stream_projectile_with_effects(
                            order.caster_id,
                            cpos,
                            hpos,
                            order.player_id,
                            presentation_effects,
                        )
                        .is_none()
                    {
                        self.apply_cleanup_area_at_with_effects(
                            order.player_id,
                            hpos,
                            Some(order.caster_id),
                            presentation_effects,
                        )?;
                    }
                    order.next_shot_frame = frame.saturating_add(HOST_CLEANUP_WEAPON_DELAY_FRAMES);
                }

                keep.push(order);
            } else if arriving {
                // Area is clean and we are at the click — C++ m_moveRange = 0.
            } else {
                // C++ CleanupHazardUpdate.cpp:165 `aiMoveToPosition(&m_pos, CMD_FROM_AI)`.
                self.unit_command_ai_move_to(order.caster_id, order.location);
                keep.push(order);
            }
        }
        self.cleanup_areas.restore_orders(keep);
        Ok(())
    }

    /// Closest toxin/radiation field or enemy/neutral mine around `center`.
    fn find_cleanup_hazard_near(
        &self,
        center: Vec3,
        radius: f32,
        caster_team: Team,
    ) -> Option<Vec3> {
        let r2 = radius * radius;
        let mut best: Option<(f32, Vec3)> = None;
        let consider = |pos: Vec3, best: &mut Option<(f32, Vec3)>| {
            let dx = pos.x - center.x;
            let dz = pos.z - center.z;
            let d2 = dx * dx + dz * dz;
            if d2 <= r2 && best.map(|(bd, _)| d2 < bd).unwrap_or(true) {
                *best = Some((d2, pos));
            }
        };
        for field in self.special_power_strikes.toxin_fields() {
            consider(field.position, &mut best);
        }
        for field in self.special_power_strikes.radiation_fields() {
            consider(field.position, &mut best);
        }
        for obj in self.objects.registered_values() {
            if !obj.is_alive() {
                continue;
            }
            let Some(mine) = obj.mine_data.as_ref() else {
                continue;
            };
            if mine.detonated || obj.team == caster_team {
                continue;
            }
            consider(obj.get_position(), &mut best);
        }
        best.map(|(_, p)| p)
    }

    /// Apply CleanupArea hazard/mine clear residual at impact (post-projectile or instant).
    pub fn apply_cleanup_area_at(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> generals_sim::GameLogicResult<bool> {
        self.apply_cleanup_area_at_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_cleanup_area_at_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_AREA_ACTIVATE_AUDIO, CLEANUP_AREA_HAZARD_AUDIO, CLEANUP_AREA_MINE_AUDIO,
            HOST_CLEANUP_AREA_RADIUS, HostCleanupArea,
        };

        let frame = self.frame;
        let radius = HOST_CLEANUP_AREA_RADIUS;

        // Clear residual radiation + toxin fields in radius.
        let radiation_cleared = self
            .special_power_strikes
            .clear_radiation_fields_in_radius(location, radius);
        let toxin_cleared = self
            .special_power_strikes
            .clear_toxin_fields_in_radius(location, radius);

        // Clear residual enemy/neutral mines in radius (safe disarm, no splash).
        let mut mines_to_clear: Vec<ObjectId> = Vec::new();
        for (id, obj) in self.objects.registered() {
            if !obj.is_alive() {
                continue;
            }
            let Some(mine) = obj.mine_data.as_ref() else {
                continue;
            };
            if mine.detonated {
                continue;
            }
            // Never clear own/ally residual mines.
            if let Some(cid) = caster_id {
                if let Some(caster) = self.objects.get(&cid) {
                    if obj.team == caster.team {
                        continue;
                    }
                }
            }
            let pos = obj.get_position();
            let dx = pos.x - location.x;
            let dz = pos.z - location.z;
            if dx * dx + dz * dz <= radius * radius {
                mines_to_clear.push(*id);
            }
        }

        let mut mines_cleared = 0_u32;
        for mine_id in mines_to_clear {
            let clearer = caster_id.unwrap_or(ObjectId(0));
            if self.clear_mine_internal_with_effects(mine_id, clearer, presentation_effects)? {
                mines_cleared = mines_cleared.saturating_add(1);
            }
        }

        // Bookkeeping entry (even if nothing cleared — activation honesty).
        let entry_id = self.cleanup_areas.alloc_id();
        self.cleanup_areas.record_activation(HostCleanupArea {
            id: entry_id,
            player_id,
            location,
            radius,
            activate_frame: frame,
            caster_id,
            radiation_cleared,
            toxin_cleared,
            mines_cleared,
        });

        self.queue_audio_event(
            AudioEventRequest::new(CLEANUP_AREA_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(170),
        );
        if radiation_cleared > 0 || toxin_cleared > 0 {
            self.queue_audio_event(
                AudioEventRequest::new(CLEANUP_AREA_HAZARD_AUDIO)
                    .with_position(location)
                    .with_priority(150),
            );
        }
        if mines_cleared > 0 {
            self.queue_audio_event(
                AudioEventRequest::new(CLEANUP_AREA_MINE_AUDIO)
                    .with_position(location)
                    .with_priority(150),
            );
        }

        Ok(true)
    }

    /// Spawn CleanupStreamProjectile residual (MissileAI non-seek cleanup stream).
    pub fn spawn_cleanup_stream_projectile(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        player_id: u32,
    ) -> Option<ObjectId> {
        self.spawn_cleanup_stream_projectile_with_effects(
            source_id,
            from,
            aim,
            player_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_cleanup_stream_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        player_id: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_STREAM_MISSILE_FUEL_FRAMES, CLEANUP_STREAM_MISSILE_IGNITION_DELAY_FRAMES,
            CLEANUP_STREAM_MISSILE_MAX_HEALTH, HOST_CLEANUP_PROJECTILE,
            HOST_CLEANUP_PROJECTILE_STREAM,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        if self.receiving_module_content.is_some() {
            // Projectile rows can be absent from map seeding. Lazy
            // creation must still use this world's already admitted definition.
            if !self.ensure_host_spawn_template(HOST_CLEANUP_PROJECTILE) {
                return None;
            }
        } else if !self.templates.contains_key(HOST_CLEANUP_PROJECTILE) {
            if let Some(authored) =
                Self::build_template_from_asset_definition(HOST_CLEANUP_PROJECTILE)
            {
                self.templates
                    .insert(HOST_CLEANUP_PROJECTILE.to_string(), authored);
            } else {
                let mut t = ThingTemplate::new(HOST_CLEANUP_PROJECTILE);
                t.add_kind_of(KindOf::Projectile)
                    .set_health(CLEANUP_STREAM_MISSILE_MAX_HEALTH)
                    .set_cost(0, 0);
                t.body_initial_health = Some(CLEANUP_STREAM_MISSILE_MAX_HEALTH);
                self.templates
                    .insert(HOST_CLEANUP_PROJECTILE.to_string(), t);
            }
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let mut start = from;
        start.y = start.y.max(2.0);
        let pid = self.create_object_with_script_effects(
            HOST_CLEANUP_PROJECTILE,
            team,
            start,
            None,
            presentation_effects,
        )?;
        let expires = self
            .frame
            .saturating_add(CLEANUP_STREAM_MISSILE_FUEL_FRAMES.max(1));
        let ignites = self
            .frame
            .saturating_add(CLEANUP_STREAM_MISSILE_IGNITION_DELAY_FRAMES);
        if let Some(projectile) = self.objects.get_mut(&pid) {
            projectile.note_producer(source_id);
            self.objects.replace_cleanup_stream_flight(
                pid,
                Some(generals_sim::object::CleanupStreamFlight {
                    aim,
                    travelled: 0.0,
                    fuel_expires_frame: expires,
                    ignition_frame: ignites,
                    shooter: source_id,
                    player_id,
                }),
            );
        }
        self.projectile_streams.add_projectile(
            source_id,
             0,
            HOST_CLEANUP_PROJECTILE_STREAM,
            start,
            None,
            Some(aim),
            self.frame,
        );
        self.cleanup_stream_missiles_spawned =
            self.cleanup_stream_missiles_spawned.saturating_add(1);
        Some(pid)
    }

    pub fn update_cleanup_stream_projectiles(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_cleanup_stream_projectiles_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_cleanup_stream_projectiles_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_cleanup_area::{
            CLEANUP_STREAM_MISSILE_TURN_DISTANCE, HOST_CLEANUP_PROJECTILE_STREAM,
            cleanup_stream_missile_step_speed,
        };
        if !self.objects.has_cleanup_stream_flights() {
            return Ok(());
        }
        let frame = self.frame;
        let flying: Vec<_> = self.objects.registered()
            .filter(|(_, object)| object.is_alive())
            .filter_map(|(&id, _)| self.objects.cleanup_stream_flight(id).map(|flight| (id, flight)))
            .collect();
        let mut impact: Vec<(ObjectId, Option<ObjectId>, glam::Vec3, u32)> = Vec::new();
        let mut stream_pts: Vec<(ObjectId, glam::Vec3, glam::Vec3)> = Vec::new();
        for (id, flight) in flying {
            let Some(projectile) = self.objects.get(&id) else {
                continue;
            };
            let source = projectile.producer_id;
            let pos = projectile.get_position();
            let aim = flight.aim;
            let fuel_done = flight.fuel_expires_frame <= frame;
            let ignited = flight.ignition_frame <= frame;
            let can_steer = flight.travelled >= CLEANUP_STREAM_MISSILE_TURN_DISTANCE;
            let speed = cleanup_stream_missile_step_speed(ignited && can_steer);
            let to_aim = aim - pos;
            let dist = to_aim.length();
            let step_speed = if dist > 0.001 { speed.min(dist) } else { speed };
            let vel = if dist > 0.001 {
                to_aim.normalize() * step_speed
            } else {
                glam::Vec3::new(0.0, -step_speed, 0.0)
            };
            let step = vel.length().max(step_speed);
            let new_pos = pos + vel;
            if let Some(o) = self.objects.get_mut(&id) {
                o.movement.velocity = vel;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, new_pos, self.frame, presentation_effects) {
                    continue;
                }
                let Some(active) = self.objects.cleanup_stream_flight_mut(id) else {
                    continue;
                };
                active.travelled += step;
                let Some(o) = self.objects.get_mut(&id) else { continue };
                o.set_orientation_with_partition_owner(
                    vel.z.atan2(vel.x),
                    &mut self.partition_manager,
                );
            }
            stream_pts.push((flight.shooter, new_pos, aim));
            let near = dist <= speed + 0.001 || (aim - new_pos).length() < 6.0;
            if fuel_done || near {
                impact.push((id, source, if near { aim } else { new_pos }, flight.player_id));
            }
        }
        for (sid, pos, aim) in stream_pts {
            self.projectile_streams.add_projectile(
                sid,
                 0,
                HOST_CLEANUP_PROJECTILE_STREAM,
                pos,
                None,
                Some(aim),
                frame,
            );
        }
        for (id, source, pos, player_id) in impact {
            self.objects.replace_cleanup_stream_flight(id, None);
            let team = self.objects.get(&id).map(|o| o.team);
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                let _ = o;
                if !self.set_owned_object_position_with_effects(id, pos, self.frame, presentation_effects) {
                    continue;
                }
            }
            self.apply_cleanup_area_at_with_effects(
                player_id,
                pos,
                source,
                presentation_effects,
            )?;
            self.mark_object_for_destruction_with_effects(id, team, presentation_effects)?;
        }
        Ok(())
    }

    /// Spawn Angry Mob rock/molotov DumbProjectile Bezier residual.
    pub fn spawn_angry_mob_projectile(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        intended: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
    ) -> Option<ObjectId> {
        self.spawn_angry_mob_projectile_with_effects(
            source_id,
            from,
            aim,
            intended,
            kind,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn spawn_angry_mob_projectile_with_effects(
        &mut self,
        source_id: ObjectId,
        from: glam::Vec3,
        aim: glam::Vec3,
        intended: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<ObjectId> {
        use crate::game_logic::host_angry_mob::{
            ANGRY_MOB_PROJ_MAX_HEALTH, angry_mob_projectile_flight_frames,
        };
        use crate::game_logic::{KindOf, ThingTemplate};

        let name = kind.projectile_name();
        if self.receiving_module_content.is_some() {
            if !self.ensure_host_spawn_template(name) {
                return None;
            }
        } else if !self.templates.contains_key(name) {
            if let Some(authored) = Self::build_template_from_asset_definition(name) {
                self.templates.insert(name.to_string(), authored);
            } else {
                let mut t = ThingTemplate::new(name);
                t.add_kind_of(KindOf::Projectile)
                    .set_health(ANGRY_MOB_PROJ_MAX_HEALTH)
                    .set_cost(0, 0);
                t.body_initial_health = Some(ANGRY_MOB_PROJ_MAX_HEALTH);
                self.templates.insert(name.to_string(), t);
            }
        }
        let team = self
            .objects
            .get(&source_id)
            .map(|o| o.team)
            .unwrap_or(Team::Neutral);
        let mut start = from;
        start.y = start.y.max(2.0);
        let pid =
            self.create_object_with_script_effects(name, team, start, None, presentation_effects)?;
        if let Some(projectile) = self.objects.get_mut(&pid) {
            projectile.note_producer(source_id);
            let flight_frames = std::num::NonZeroU32::new(
                angry_mob_projectile_flight_frames(start, aim, kind),
            )
            .unwrap_or(std::num::NonZeroU32::MIN);
            self.objects.replace_angry_mob_flight(
                pid,
                Some(generals_sim::angry_mob::AngryMobProjectileFlight {
                    kind,
                    from: start,
                    aim,
                    launch_frame: self.frame,
                    flight_frames,
                    intended_target: intended,
                }),
            );
        }
        self.angry_mob_projectiles_spawned = self.angry_mob_projectiles_spawned.saturating_add(1);
        Some(pid)
    }

    pub fn update_angry_mob_projectiles(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_angry_mob_projectiles_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_angry_mob_projectiles_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_angry_mob::{
            AngryMobProjectileKind, angry_mob_projectile_bezier_point,
        };
        if !self.objects.has_angry_mob_flights() {
            return Ok(());
        }
        let frame = self.frame;
        let flying: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, object)| {
                (object.is_alive() && self.objects.angry_mob_flight(*id).is_some()).then_some(*id)
            })
            .collect();
        let mut impact: Vec<(
            ObjectId,
            Option<ObjectId>,
            Option<ObjectId>,
            glam::Vec3,
            AngryMobProjectileKind,
        )> = Vec::new();
        for id in flying {
            let (Some(object), Some(flight)) =
                (self.objects.get(&id), self.objects.angry_mob_flight(id))
            else {
                continue;
            };
            let source = object.producer_id;
            let elapsed = frame.saturating_sub(flight.launch_frame);
            let duration = flight.flight_frames.get();
            let t = (elapsed as f32 / duration as f32).clamp(0.0, 1.0);
            let position = angry_mob_projectile_bezier_point(flight.from, flight.aim, t, flight.kind);
            if !self.set_owned_object_position_with_effects(id, position, frame, presentation_effects) {
                continue;
            }
            if elapsed >= duration {
                impact.push((id, source, flight.intended_target, flight.aim, flight.kind));
            }
        }
        for (id, source, intended, pos, kind) in impact {
            let team = self.objects.get(&id).map(|o| o.team);
            if let Some(o) = self.objects.get_mut(&id) {
                // Wave 752: under damage authority, do not zero host HP mid-frame
                // (dual with GW HP writeback). Project lethal via damage log + flags.
                {
                    o.internal_change_health(-o.health.current);
                }
                o.status.destroyed = true;
                o.status.effectively_dead = true;
                self.objects.replace_angry_mob_flight(id, None);
                if !self.set_owned_object_position_with_effects(id, pos, self.frame, presentation_effects) {
                    continue;
                }
            }
            let _ = self.apply_angry_mob_projectile_at_with_effects(
                pos,
                source,
                intended,
                kind,
                presentation_effects,
            )?;
            let _ = self.mark_object_for_destruction_with_effects(id, team, presentation_effects);
        }
        Ok(())
    }

    /// Apply rock/molotov splash residual at impact.
    pub fn apply_angry_mob_projectile_at(
        &mut self,
        impact: glam::Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        self.apply_angry_mob_projectile_at_with_effects(
            impact,
            source,
            intended_target,
            kind,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_angry_mob_projectile_at_with_effects(
        &mut self,
        impact: glam::Vec3,
        source: Option<ObjectId>,
        intended_target: Option<ObjectId>,
        kind: crate::game_logic::host_angry_mob::AngryMobProjectileKind,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(u32, bool)> {
        use crate::game_logic::host_angry_mob::{
            ANGRY_MOB_MOLOTOV_DAMAGE_TYPE, ANGRY_MOB_MOLOTOV_DEATH_TYPE,
            ANGRY_MOB_ROCK_DAMAGE_TYPE, ANGRY_MOB_ROCK_DEATH_TYPE, AngryMobProjectileKind,
            angry_mob_possible_to_attack, angry_mob_projectile_damage_at,
            is_legal_angry_mob_damage_target,
        };

        let source_team = source
            .and_then(|sid| self.objects.get(&sid).map(|o| o.team))
            .unwrap_or(Team::Neutral);
        let radius = kind.radius();
        let mut hits = 0u32;
        let mut any_destroyed = false;
        let victims: Vec<(ObjectId, f32)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if source.map(|s| s == *id).unwrap_or(false) {
                    return None;
                }
                if self.objects.angry_mob_flight(*id).is_some() {
                    return None;
                }
                if !angry_mob_possible_to_attack(
                    obj.is_kind_of(KindOf::Aircraft) || obj.object_type == ObjectType::Aircraft,
                    obj.status.airborne_target,
                    obj.weapon_target_anti_mask(),
                ) {
                    return None;
                }
                let combat_kind = obj.is_kind_of(KindOf::Attackable)
                    || obj.is_kind_of(KindOf::Structure)
                    || obj.is_kind_of(KindOf::Infantry)
                    || obj.is_kind_of(KindOf::Vehicle);
                let same_team = obj.team == source_team;
                if !is_legal_angry_mob_damage_target(
                    obj.is_alive(),
                    same_team,
                    false,
                    obj.status.under_construction,
                    combat_kind,
                ) {
                    return None;
                }
                // RadiusDamageAffects ALLIES ENEMIES NEUTRALS residual — all teams.
                let _ = source_team;
                let _ = intended_target;
                let d = (obj.get_position() - impact).length();
                if d > radius + 0.001 {
                    return None;
                }
                Some((*id, d))
            })
            .collect();
        for (vid, dist) in victims {
            let dmg = angry_mob_projectile_damage_at(kind, dist);
            if dmg <= 0.0 {
                continue;
            }
            if let Some(v) = self.objects.get_mut(&vid) {
                let (dt_name, death_name) = match kind {
                    AngryMobProjectileKind::Molotov => {
                        (ANGRY_MOB_MOLOTOV_DAMAGE_TYPE, ANGRY_MOB_MOLOTOV_DEATH_TYPE)
                    }
                    AngryMobProjectileKind::Rock => {
                        (ANGRY_MOB_ROCK_DAMAGE_TYPE, ANGRY_MOB_ROCK_DEATH_TYPE)
                    }
                };
                let receiving_damage_id = v.id;
                let destroyed = self.apply_residual_damage_owned_with_effects(
                    receiving_damage_id,
                    dmg,
                    source,
                    crate::game_logic::armor::damage_type_from_legacy_name(
                        dt_name,
                    ),
                    crate::game_logic::armor::death_type_from_legacy_name(
                        death_name,
                    ),
                    None,
                    presentation_effects,
                )?;
                let v = self
                    .objects
                    .get_mut(&receiving_damage_id)
                    .expect("bounded residual victim remains installed");
                hits = hits.saturating_add(1);
                if destroyed {
                    any_destroyed = true;
                    let team = v.team;
                    let _ = self.mark_object_for_destruction_with_effects(
                        vid,
                        Some(team),
                        presentation_effects,
                    );
                }
            }
        }
        Ok((hits, any_destroyed))
    }

    /// Activate Emergency Repair residual: SingleBurst heal of ally vehicles in radius.
    ///
    /// Matches retail SuperweaponEmergencyRepair → RepairVehiclesInArea_InvisibleMarker:
    /// - Radius residual 100 (RadiusCursorRadius / AutoHealBehavior Radius)
    /// - HealingAmount 100/200/300 by level (Level1/2/3)
    /// - KindOf VEHICLE, PartitionFilterRelationship ALLOW_ALLIES, damaged only
    ///
    /// ALLOW_ALLIES is player relationship (same controller or allied players),
    /// not faction `Team` identity.
    ///
    /// Fail-closed: not full OCL marker / science upgrade matrix / RepairCloud particles.
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_emergency_repair(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_emergency_repair::HostEmergencyRepairLevel,
    ) -> generals_sim::GameLogicResult<bool> {
        self.activate_emergency_repair_with_effects(
            player_id,
            location,
            caster_id,
            level,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_emergency_repair_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        level: crate::game_logic::host_emergency_repair::HostEmergencyRepairLevel,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_emergency_repair::{
            EMERGENCY_REPAIR_ACTIVATE_AUDIO, HOST_EMERGENCY_REPAIR_RADIUS, HostEmergencyRepair,
            emergency_repair_is_ally, in_emergency_repair_radius_2d,
            is_legal_emergency_repair_target,
        };
        use game_engine::common::game_common::Relationship;

        let frame = self.frame;
        let heal_amount = level.heal_amount();
        let center = (location.x, location.z);

        let caster_team = caster_id
            .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
            .or_else(|| self.players.get(&player_id).map(|p| p.team))
            .unwrap_or(Team::Neutral);
        let caster_owner = caster_id
            .and_then(|cid| self.objects.get(&cid))
            .and_then(|c| self.player_owner_for_host_object(c))
            .or(Some(player_id));

        let candidates: Vec<(ObjectId, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                let pos = obj.get_position();
                if !in_emergency_repair_radius_2d(
                    center,
                    (pos.x, pos.z),
                    HOST_EMERGENCY_REPAIR_RADIUS,
                ) {
                    return None;
                }
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
                let player_allies = match (caster_owner, self.player_owner_for_host_object(obj)) {
                    (Some(a), Some(b)) => {
                        Some(self.player_relationship(a, b) == Relationship::Allies)
                    }
                    _ => None,
                };
                let is_ally = emergency_repair_is_ally(
                    obj.team == caster_team && caster_team != Team::Neutral,
                    player_allies,
                );
                let under_construction =
                    obj.status.under_construction || obj.construction_percent + 0.001 < 1.0;
                let is_damaged = obj.health.current + 0.01 < obj.health.maximum;
                Some((*id, is_vehicle, is_ally, under_construction, is_damaged))
            })
            .collect();

        let mut heals: u32 = 0;
        let mut heal_amount_total: f32 = 0.0;
        for (id, is_vehicle, is_ally, under_construction, is_damaged) in candidates {
            if !is_legal_emergency_repair_target(
                is_vehicle,
                true,
                is_ally,
                under_construction,
                is_damaged,
            ) {
                continue;
            }
            let Some(target) = self.objects.get(&id) else {
                continue;
            };
            if !target.is_alive() {
                continue;
            }
            let before = target.health.current;
            if self
                .apply_owned_healing_with_effects(id, heal_amount, None, presentation_effects)?
                .is_none()
            {
                continue;
            }
            let restored = self
                .objects
                .get(&id)
                .map_or(0.0, |target| (target.health.current - before).max(0.0));
            if restored > 0.01 {
                heals = heals.saturating_add(1);
                heal_amount_total += restored;
            }
        }

        let entry_id = self.emergency_repairs.alloc_id();
        self.emergency_repairs
            .record_activation(HostEmergencyRepair {
                id: entry_id,
                player_id,
                location,
                radius: HOST_EMERGENCY_REPAIR_RADIUS,
                level,
                activate_frame: frame,
                caster_id,
                heals,
                heal_amount_total,
            });

        self.queue_audio_event(
            AudioEventRequest::new(EMERGENCY_REPAIR_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        // C++ OCL RepairVehiclesInArea_InvisibleMarker + DeletionUpdate 0 residual.
        // The invoker object threads the exact controlling player into the
        // CreateObject nugget ownership (ObjectCreationList.cpp:1302-1305);
        // the heal filter above separately used player relationship.
        let _ = self.spawn_emergency_repair_marker_with_effects(
            caster_team,
            location,
            level,
            caster_id,
            presentation_effects,
        );

        Ok(true)
    }

    /// Host GPS Scrambler residual registry (activate + honesty).
    pub fn gps_scramblers(
        &self,
    ) -> &crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry {
        &self.gps_scramblers
    }



}
