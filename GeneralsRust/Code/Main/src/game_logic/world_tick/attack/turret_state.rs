//! Host tick `impl GameLogic` — TurretAI state machine and aiming.
#![allow(unused_imports, non_snake_case)]
use generals_game_domain::math::PortableMath as _;
use super::super::super::*;
use super::super::mood::MoodScanSnapshot;
use super::{
    HostTurretExtra, HostTurretTargetKind, TURRET_REL_THRESH_RAD, host_template_is_bridge,
    nearer_bridge_attack_point, seed_host_turret_extra,
};

impl GameLogic {
    /// C++ TurretAI state machine (AIM/FIRE/HOLD/RECENTER/IDLE/IDLESCAN).
    #[cfg(test)]
    pub fn tick_turret_state_machine(
        &mut self,
        unit_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
    ) -> AttackAimResult {
        self.tick_turret_state_machine_with_effects(
            unit_id,
            current_time,
            logic_frame,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
            &mut None,
        )
        .expect("valid explicit standalone turret fixture")
    }

    fn tick_turret_state_machine_with_effects(
        &mut self,
        unit_id: ObjectId,
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        scan: &mut Option<MoodScanSnapshot>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        Ok({
            use crate::game_logic::object::TurretSubState;

            let (
                enabled,
                sub,
                tid,
                under_construction,
                pos_kind,
                prev_angle,
                has_target_pos,
                victim_team0,
                is_mood_target,
                force_attacking,
                strategy_center,
                idle_scan_authored,
            ) = {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                if !owner.is_alive() {
                    return Ok(AttackAimResult::Failure);
                }
                let enabled = owner.turrets.turret_ai.turret_enabled;
                let sub = owner.turrets.turret_ai.turret_substate;
                let tid = owner.turrets.turret_ai.turret_target_id;
                let under_construction = owner.status.under_construction;
                let turn_rate = owner.turrets.turret_ai.turret_turn_rate_rad;
                seed_host_turret_extra(&mut owner.turrets.turret_runtime, turn_rate);
                // C++ updateTurretAI: run when enabled OR current state is RECENTER.
                if !enabled && sub != TurretSubState::Recenter {
                    return Ok(AttackAimResult::Failure);
                }
                owner.turrets.turret_runtime.did_fire = false;
                if owner.turrets.turret_runtime.enable_sweep_until != 0
                    && logic_frame >= owner.turrets.turret_runtime.enable_sweep_until
                {
                    // window expired; keep stored until next notifyFired
                }
                let strategy_center = sub == TurretSubState::Idle
                    && owner.plays(crate::game_logic::Role::StrategyCenter);
                let idle_scan_authored = sub == TurretSubState::Idle
                    && !strategy_center
                    && (owner.turrets.turret_runtime.min_idle_scan_angle != 0.0
                        || owner.turrets.turret_runtime.max_idle_scan_angle != 0.0);
                if idle_scan_authored && owner.turrets.turret_ai.turret_idle_scan_next_frame == 0 {
                    // Leftover TurretAIIdleState::reset_idle_scan:
                    // GameLogicRandomValue(min, max), not index mix.
                    let min_iv = owner.turrets.turret_runtime.min_idle_scan_interval;
                    let max_iv = owner.turrets.turret_runtime.max_idle_scan_interval.max(min_iv);
                    let interval =
                        self.timing.logic_random.next_int(min_iv as i32, max_iv as i32) as u32;
                    owner.turrets.turret_ai.turret_idle_scan_next_frame =
                        logic_frame.saturating_add(interval);
                }
                (
                    enabled,
                    sub,
                    tid,
                    under_construction,
                    owner.turret_target_kind(),
                    owner.turrets.turret_ai.turret_angle_deg,
                    owner.turrets.turret_runtime.target_pos.is_some(),
                    owner.turrets.turret_runtime.victim_team,
                    owner.turrets.turret_ai.turret_mood_target,
                    owner.turrets.turret_ai.turret_force_attacking,
                    strategy_center,
                    idle_scan_authored,
                )
            };
            let _ = (enabled, idle_scan_authored);

            let result = match sub {
                TurretSubState::Idle => {
                    // Strategy Center idle-scan is owned by
                    // `tick_strategy_center_turret_idle_scan` (Bombardment ACTIVE).
                    // Do not double-step the generic SM.
                    self.turret_check_for_idle_mood_target(unit_id, current_time, scan);
                    if self
                        .objects
                        .get(&unit_id)
                        .map(|u| u.turrets.turret_ai.turret_substate == TurretSubState::Aim)
                        .unwrap_or(false)
                    {
                        return Ok(AttackAimResult::Continue);
                    }
                    let due = !strategy_center
                        && self
                            .objects
                            .get(&unit_id)
                            .map(|u| {
                                u.turrets.turret_ai.turret_idle_scan_next_frame != 0
                                    && logic_frame >= u.turrets.turret_ai.turret_idle_scan_next_frame
                            })
                            .unwrap_or(false);
                    if due {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::IdleScan;
                            u.turrets.turret_ai.turret_idle_scanning = true;
                            u.turrets.turret_ai.turret_idle_scan_next_frame = 0;
                        }
                        {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| {
                                e.idle_scan_entered = false;
                            })(&mut owner.turrets.turret_runtime)
                        };
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::IdleScan => {
                    if under_construction {
                        return Ok(AttackAimResult::Continue);
                    }
                    let (min_a, max_a, desired) = {
                        let Some(owner) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        (|e: &mut HostTurretExtra| {
                            if !e.idle_scan_entered {
                                e.idle_scan_entered = true;
                                if e.min_idle_scan_angle == 0.0 && e.max_idle_scan_angle == 0.0 {
                                    e.idle_scan_desired_rad = 0.0;
                                    return (0.0, 0.0, None);
                                }
                                // Leftover TurretAIIdleScanState::classic_on_enter:
                                // GameLogicRandomValueReal(0, max-min) + GameLogicRandomValue(0,1) sign.
                                let span = (e.max_idle_scan_angle - e.min_idle_scan_angle).max(0.0);
                                let mut off =
                                    e.min_idle_scan_angle + self.timing.logic_random.next_real(0.0, span);
                                if self.timing.logic_random.next_int(0, 1) == 0 {
                                    off = -off;
                                }
                                e.idle_scan_desired_rad = off;
                            }
                            (
                                e.min_idle_scan_angle,
                                e.max_idle_scan_angle,
                                Some(e.idle_scan_desired_rad),
                            )
                        })(&mut owner.turrets.turret_runtime)
                    };
                    if min_a == 0.0 && max_a == 0.0 {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turrets.turret_ai.turret_idle_scanning = false;
                            u.turrets.turret_ai.turret_holding = true;
                            u.turrets.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turrets.turret_ai.turret_recenter_frames.max(1));
                            u.turrets.turret_ai.turret_idle_scan_index = u.turrets.turret_ai.turret_idle_scan_index.saturating_add(1);
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    let Some(off) = desired else {
                        return Ok(AttackAimResult::Continue);
                    };
                    let (ang_ok, pitch_ok, from) = {
                        let Some(u) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        u.turrets.turret_ai.turret_idle_scan_desired_angle_deg =
                            (u.turrets.turret_ai.turret_natural_angle_deg.to_radians() + off).to_degrees();
                        let nat_a = u.turrets.turret_ai.turret_natural_angle_deg.to_radians() + off;
                        let nat_p = u.turrets.turret_ai.turret_natural_pitch_deg.to_radians();
                        let from = (u.turrets.turret_ai.turret_angle_deg, u.turrets.turret_ai.turret_pitch_deg);
                        let a = u.turn_turret_towards_angle_rad(nat_a, 0.5, 0.0);
                        let p = u.turn_turret_towards_pitch_rad(nat_p, 0.5);
                        (a, p, from)
                    };
                    if self.admit_turret_turn(unit_id, from) && ang_ok && pitch_ok {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turrets.turret_ai.turret_idle_scanning = false;
                            u.turrets.turret_ai.turret_holding = true;
                            u.turrets.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turrets.turret_ai.turret_recenter_frames.max(1));
                            u.turrets.turret_ai.turret_idle_scan_index = u.turrets.turret_ai.turret_idle_scan_index.saturating_add(1);
                        }
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::Aim => {
                    let has_pos = pos_kind == HostTurretTargetKind::Position && has_target_pos;
                    if tid.is_none() && !has_pos {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Hold;
                            u.turrets.turret_ai.turret_hold_until_frame =
                                logic_frame.saturating_add(u.turrets.turret_ai.turret_recenter_frames.max(1));
                            u.turrets.turret_ai.turret_holding = true;
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    if let Some(vid) = tid {
                        let Some((alive, team_now)) = self
                            .objects
                            .get(&vid)
                            .map(|v| (v.is_alive() && !v.status.destroyed, v.team))
                        else {
                            self.set_turret_target_object(unit_id, None, false);
                            return Ok(AttackAimResult::Continue);
                        };
                        if !alive {
                            self.set_turret_target_object(unit_id, None, false);
                            return Ok(AttackAimResult::Continue);
                        }
                        if victim_team0.is_some() && Some(team_now) != victim_team0 {
                            if is_mood_target {
                                self.set_turret_target_object(unit_id, None, false);
                            }
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turrets.turret_ai.turret_substate = TurretSubState::Hold;
                                u.turrets.turret_ai.turret_hold_until_frame =
                                    logic_frame.saturating_add(u.turrets.turret_ai.turret_recenter_frames.max(1));
                                u.turrets.turret_ai.turret_holding = true;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        if self.cannot_possibly_attack_object(unit_id, vid, force_attacking) {
                            if is_mood_target {
                                self.set_turret_target_object(unit_id, None, false);
                            }
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turrets.turret_ai.turret_substate = TurretSubState::Hold;
                                u.turrets.turret_ai.turret_hold_until_frame =
                                    logic_frame.saturating_add(u.turrets.turret_ai.turret_recenter_frames.max(1));
                                u.turrets.turret_ai.turret_holding = true;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| {
                                e.targeter_adds = e.targeter_adds.saturating_add(1);
                            })(&mut owner.turrets.turret_runtime)
                        };
                    }
                    match self.tick_turret_aim_with_effects(unit_id, 1.0, presentation_effects)? {
                        AttackAimResult::Success => {
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turrets.turret_ai.turret_substate = TurretSubState::Fire;
                            }
                            let _ = self.attack_fire_weapon_enter(unit_id);
                            AttackAimResult::Success
                        }
                        other => other,
                    }
                }
                TurretSubState::Fire => {
                    let has_pos = pos_kind == HostTurretTargetKind::Position && has_target_pos;
                    if tid.is_none() && !has_pos {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Aim;
                        }
                        return Ok(AttackAimResult::Continue);
                    }
                    if let Some(vid) = tid {
                        if self.out_of_weapon_range_object(unit_id, vid) {
                            self.attack_fire_weapon_exit(unit_id);
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turrets.turret_ai.turret_substate = TurretSubState::Aim;
                            }
                            return Ok(AttackAimResult::Continue);
                        }
                        // Explicit attack commands use the same Weapon.cpp
                        // discharge authority as every other object. The
                        // strategy-only manual-damage residual is confined to
                        // its legacy auto-acquire fallback and must not seize
                        // authored explicit attacks merely because mood target
                        // bookkeeping is set.
                        let strategy_mood = self.objects.get(&unit_id).is_some_and(|u| {
                            u.turrets.turret_ai.turret_mood_target
                                && (u.plays(crate::game_logic::Role::StrategyCenter) || u.is_kind_of(KindOf::FSStrategyCenter))
                        });
                        let fire = self.attack_fire_weapon_update_checked_with_effects(
                            unit_id,
                            vid,
                            current_time,
                            presentation_effects,
                        )?;
                        match fire {
                            AttackFireResult::Continue => AttackAimResult::Continue,
                            AttackFireResult::Success | AttackFireResult::Failure => {
                                if matches!(fire, AttackFireResult::Success) && !strategy_mood {
                                    // Strategy residual already notifies exactly once.
                                    self.notify_turret_fired(unit_id);
                                }
                                self.attack_fire_weapon_exit(unit_id);
                                if let Some(u) = self.objects.get_mut(&unit_id) {
                                    u.turrets.turret_ai.turret_substate = TurretSubState::Aim;
                                }
                                AttackAimResult::Continue
                            }
                        }
                    } else {
                        let pos = {
                            let Some(owner) = self.objects.get_mut(&unit_id) else {
                                return Ok(AttackAimResult::Failure);
                            };
                            (|e: &mut HostTurretExtra| e.target_pos)(&mut owner.turrets.turret_runtime)
                        };
                        let Some(pos) = pos else {
                            if let Some(u) = self.objects.get_mut(&unit_id) {
                                u.turrets.turret_ai.turret_substate = TurretSubState::Aim;
                            }
                            return Ok(AttackAimResult::Continue);
                        };
                        // It stays laid on the spot between shots, and only an
                        // attack order still standing there makes it fire.
                        let slot = self.objects.get(&unit_id).filter(|u| u.targeting.target_location.is_some()).and_then(|u| {
                            u.armament.selected_slot().filter(|&slot| {
                                u.is_within_attack_range_pos_for_slot_with_solo_set(slot, pos, &self.rules.combat_rules.solo_weapon_bonus_set)
                            })
                        });
                        if let Some(slot) = slot
                            && self.fire_at_ground(unit_id, pos, slot, presentation_effects)?
                        {
                            self.notify_turret_fired(unit_id);
                        }
                        self.attack_fire_weapon_exit(unit_id);
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Aim;
                        }
                        AttackAimResult::Continue
                    }
                }
                TurretSubState::Hold => {
                    self.turret_check_for_idle_mood_target(unit_id, current_time, scan);
                    if self
                        .objects
                        .get(&unit_id)
                        .map(|u| u.turrets.turret_ai.turret_substate == TurretSubState::Aim)
                        .unwrap_or(false)
                    {
                        return Ok(AttackAimResult::Continue);
                    }
                    let done = {
                        let Some(u) = self.objects.get(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        logic_frame >= u.turrets.turret_ai.turret_hold_until_frame && u.turrets.turret_ai.turret_hold_until_frame > 0
                    };
                    if done {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_holding = false;
                            u.turrets.turret_ai.turret_hold_until_frame = 0;
                            u.turrets.turret_ai.turret_substate = TurretSubState::Recenter;
                            u.turrets.turret_ai.turret_idle_recentering = true;
                        }
                    }
                    AttackAimResult::Continue
                }
                TurretSubState::Recenter => {
                    if under_construction {
                        return Ok(AttackAimResult::Continue);
                    }
                    let (ang_ok, pitch_ok, from) = {
                        let Some(u) = self.objects.get_mut(&unit_id) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        let nat_a = u.turrets.turret_ai.turret_natural_angle_deg.to_radians();
                        let nat_p = u.turrets.turret_ai.turret_natural_pitch_deg.to_radians();
                        let from = (u.turrets.turret_ai.turret_angle_deg, u.turrets.turret_ai.turret_pitch_deg);
                        let a = u.turn_turret_towards_angle_rad(nat_a, 0.5, 0.0);
                        let p = u.turn_turret_towards_pitch_rad(nat_p, 0.5);
                        (a, p, from)
                    };
                    if self.admit_turret_turn(unit_id, from) && ang_ok && pitch_ok {
                        if let Some(u) = self.objects.get_mut(&unit_id) {
                            u.turrets.turret_ai.turret_substate = TurretSubState::Idle;
                            u.turrets.turret_ai.turret_idle_recentering = false;
                            u.turrets.turret_ai.turret_rotating = false;
                            u.turrets.turret_ai.turret_idle_scan_next_frame = 0;
                        }
                        AttackAimResult::Success
                    } else {
                        AttackAimResult::Continue
                    }
                }
            };
            self.apply_turret_rotate_fx(unit_id, prev_angle, presentation_effects);
            result
        })
    }

    /// Swap `turret_ai`/`turret_runtime` with the ALT slot so the single-slot
    /// TurretAI body runs against m_turretAI[TURRET_ALT]. Self-inverse; returns
    /// false (no swap) when the object has no ALT turret.
    pub(super) fn swap_alt_turret_slot(&mut self, unit_id: ObjectId) -> bool {
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return false;
        };
        let (Some(ai), Some(rt)) = (u.turrets.alt_turret_ai.as_mut(), u.turrets.alt_turret_runtime.as_mut())
        else {
            return false;
        };
        std::mem::swap(&mut u.turrets.turret_ai, ai);
        std::mem::swap(&mut u.turrets.turret_runtime, rt);
        true
    }

    /// C++ TurretAI::updateTurretAI for one turret index (0=TURRET_MAIN,
    /// 1=TURRET_ALT); AIUpdate.cpp AIUpdateInterface::update ticks each
    /// m_turretAI[i] independently.
    fn tick_turret_state_machine_for_index_with_effects(
        &mut self,
        unit_id: ObjectId,
        turret_index: usize,
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        scan: &mut Option<MoodScanSnapshot>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        if turret_index == 0 {
            return self.tick_turret_state_machine_with_effects(
                unit_id,
                current_time,
                logic_frame,
                presentation_effects,
                scan,
            );
        }
        if turret_index != 1 || !self.swap_alt_turret_slot(unit_id) {
            return Ok(AttackAimResult::Failure);
        }
        let result = self.tick_turret_state_machine_with_effects(
            unit_id,
            current_time,
            logic_frame,
            presentation_effects,
            scan,
        );
        self.swap_alt_turret_slot(unit_id);
        result
    }

    /// Drive TurretAI SM for all turret-enabled objects (and disabled Recenter).
    #[cfg(test)]
    pub(crate) fn tick_all_turret_state_machines(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
    ) {
        self.tick_all_turret_state_machines_with_effects(
            object_ids,
            current_time,
            logic_frame,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid explicit standalone turret fixture")
    }

    pub(crate) fn tick_all_turret_state_machines_with_effects(
        &mut self,
        object_ids: &[ObjectId],
        current_time: f32,
        logic_frame: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::object::TurretSubState;
        use super::super::contact_policy::GroundRole;
        // The turret pass runs after locomotion. Target selection and
        // aiming do not translate candidates. Only build a roster if a
        // turret actually wants one, and discard it after this pass.
        let mut scan = None;
        for &id in object_ids {
            // AIUpdate.cpp: for each m_turretAI[i] (MAIN, then ALT) updateTurretAI.
            // Check both turret slots in a single roster lookup so non-turret
            // objects exit immediately without a second lookup.
            let (run_main, check_alt) = match self.objects.get_mut(&id) {
                Some(o) => {
                    let main_candidate = o.turrets.turret_ai.turret_enabled
                        || o.turrets.turret_ai.turret_substate == TurretSubState::Recenter;
                    let alt_candidate = o.turrets.alt_turret_runtime.is_some()
                        && o.turrets.alt_turret_ai.as_ref().is_some_and(|ai| {
                            ai.turret_enabled || ai.turret_substate == TurretSubState::Recenter
                        });
                    if (!main_candidate && !alt_candidate) || !o.is_alive() {
                        continue;
                    }
                    let disabled = o.status.disabled_paralyzed
                        || o.status.disabled_unmanned
                        || o.status.disabled_emp
                        || o.status.disabled_subdued
                        || o.status.disabled_hacked;
                    if disabled {
                        continue;
                    }
                    let due = |frame: Option<u32>| frame.is_some_and(|f| logic_frame >= f);
                    let primary = main_candidate && due(o.turrets.turret_runtime.gun_probe_frame);
                    let alternate = alt_candidate && o.turrets.alt_turret_runtime.as_ref()
                        .is_some_and(|rt| due(rt.gun_probe_frame));
                    if (primary || alternate) && self.rules.motion_rules.enhanced()
                        && GroundRole::of(o) == Some(GroundRole::Vehicle)
                        && let Some(assets) = presentation_effects.pristine_bones
                    {
                        use crate::assets::pristine_bones::GunProbe;
                        let draws = o.get_template()
                            .authored_draw_models_for_conditions(o.model_condition_bits);
                        let scale = o.display.appearance.drawable_instance_scale;
                        for (alt, rt) in [
                            (false, primary.then_some(&mut o.turrets.turret_runtime)),
                            (true, o.turrets.alt_turret_runtime.as_deref_mut().filter(|_| alternate)),
                        ] {
                            let Some(rt) = rt else { continue };
                            let weapons = rt.controlled_weapon_slots;
                            let mut pending = false;
                            let gun = draws.as_ref().and_then(|draws| draws.iter().find_map(|draw| {
                                match assets.barrel_bounds(draw, scale, alt, weapons) {
                                    GunProbe::Ready(shape) => shape,
                                    GunProbe::Pending => { pending = true; None }
                                }
                            }));
                            if let Some(gun) = gun {
                                self.work.frame_scratch.max_gun_reach = self.work.frame_scratch.max_gun_reach.max(gun.sweep_radius());
                            }
                            rt.gun = gun;
                            rt.gun_probe_frame = (pending && gun.is_none())
                                .then(|| logic_frame.saturating_add(15 + id.0 % 15));
                        }
                    }
                    (main_candidate, alt_candidate)
                }
                None => continue,
            };
            if run_main {
                let _ = self.tick_turret_state_machine_for_index_with_effects(
                    id,
                    0,
                    current_time,
                    logic_frame,
                    presentation_effects,
                    &mut scan,
                )?;
            }
            if check_alt {
                let still_should_alt = !run_main
                    || self.objects.get(&id).is_some_and(|o| {
                        let disabled = o.status.disabled_paralyzed
                            || o.status.disabled_unmanned
                            || o.status.disabled_emp
                            || o.status.disabled_subdued
                            || o.status.disabled_hacked;
                        o.is_alive()
                            && !disabled
                            && o.turrets.alt_turret_runtime.is_some()
                            && o.turrets.alt_turret_ai.as_ref().is_some_and(|ai| {
                                ai.turret_enabled || ai.turret_substate == TurretSubState::Recenter
                            })
                    });
                if still_should_alt {
                    let _ = self.tick_turret_state_machine_for_index_with_effects(
                        id,
                        1,
                        current_time,
                        logic_frame,
                        presentation_effects,
                        &mut scan,
                    )?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn tick_turret_aim(
        &mut self,
        unit_id: ObjectId,
        max_rate_modifier: f32,
    ) -> AttackAimResult {
        self.tick_turret_aim_with_effects(unit_id, max_rate_modifier, &mut Default::default())
            .expect("valid explicit standalone aim fixture")
    }

    pub fn tick_turret_aim_with_effects(
        &mut self,
        unit_id: ObjectId,
        max_rate_modifier: f32,

        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AttackAimResult> {
        Ok({
            let (victim_pos, has_object, victim_immobile, victim_ground, geom_h, unit_pos, target_id) = {
                let Some(u) = self.objects.get_mut(&unit_id) else {
                    return Ok(AttackAimResult::Failure);
                };
                seed_host_turret_extra(&mut u.turrets.turret_runtime, u.turrets.turret_ai.turret_turn_rate_rad);
                if !u.turrets.turret_ai.turret_enabled {
                    return Ok(AttackAimResult::Failure);
                }
                let kind = u.turret_target_kind();
                let pos_tgt = u.turrets.turret_runtime.target_pos;
                let target_id = u.turrets.turret_ai.turret_target_id;
                match (target_id, kind, pos_tgt) {
                    (Some(tid), _, _) => {
                        let unit_pos = u.get_position();
                        let geom_h = u.display.selection_radius.max(10.0);
                        let _ = u;
                        let Some(v) = self.objects.get(&tid) else {
                            return Ok(AttackAimResult::Failure);
                        };
                        if !v.is_alive() || v.status.destroyed {
                            return Ok(AttackAimResult::Failure);
                        }
                        let raw = if host_template_is_bridge(&v.identity.template_name)
                            || v.identity.template_name.eq_ignore_ascii_case("Bridge")
                        {
                            nearer_bridge_attack_point(unit_pos, v.get_position(), v.display.selection_radius)
                        } else {
                            v.get_position()
                        };
                        let aim = v.apply_sneaky_targeting_offset(raw, self.timing.frame);

                        (
                            aim,
                            true,
                            v.is_kind_of(KindOf::Immobile) || v.is_kind_of(KindOf::Structure),
                            !v.is_kind_of(KindOf::Aircraft),
                            geom_h,
                            unit_pos,
                            target_id,
                        )
                    }
                    (None, HostTurretTargetKind::Position, Some(p)) => (
                        p,
                        false,
                        true,
                        true,
                        u.display.selection_radius.max(10.0),
                        u.get_position(),
                        None,
                    ),
                    _ => return Ok(AttackAimResult::Failure),
                }
            };
            // TurretAI.cpp1028: targeter registration precedes prevention, with
            // canonical receiver loans released across authored Drawable construction.
            let target_preventing = if let Some(target_id) = target_id {
                if !self.admit_current_jet_targeter_with_effects(
                    target_id,
                    unit_id,
                    presentation_effects,
                )? {
                    return Ok(AttackAimResult::Failure);
                }
                self.objects
                    .get(&target_id)
                    .is_some_and(|target| target.is_temporarily_preventing_aim_success(self.timing.frame))
            } else {
                false
            };
            let now = self.timing.frame;
            let Some(u) = self.objects.get_mut(&unit_id) else {
                return Ok(AttackAimResult::Failure);
            };
            let (
                sweep,
                sweep_mod,
                sweep_on,
                allows_pitch,
                fire_pitch,
                min_pitch,
                ground_pitch,
                pitch_rate,
                preventing,
            ) = {
                let selected_slot = u.armament.selected_slot().unwrap_or(0) as usize;
                let e = &u.turrets.turret_runtime;
                let i = selected_slot.min(2);
                let sweep = e.fire_angle_sweep[i];
                let sweep_on =
                    sweep > 0.0 && e.enable_sweep_until != 0 && now < e.enable_sweep_until;
                (
                    sweep,
                    e.sweep_speed_mod[i],
                    sweep_on,
                    e.allows_pitch,
                    e.fire_pitch,
                    e.min_pitch,
                    e.ground_unit_pitch,
                    e.pitch_rate,
                    e.preventing_aim,
                )
            };
            u.turrets.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
            // PartitionManager.cpp:3516-3555 uses the signed XY cross product.
            // Swapping Y and Z reverses yaw. Keep body steering in host space,
            // but aim in the same Z-up space as the turret bone and launch pose.
            let rel_world = -u.relative_angle_2d_to(victim_pos);
            let mut aim_angle = rel_world;
            let mut rate_mod = max_rate_modifier.max(0.01);
            if sweep > 0.0 && sweep_on {
                let pos_sweep = (|e: &mut HostTurretExtra| e.positive_sweep)(&mut u.turrets.turret_runtime);
                if pos_sweep {
                    aim_angle += sweep;
                } else {
                    aim_angle -= sweep;
                }
                rate_mod *= sweep_mod.max(0.01);
            }
            let from = (u.turrets.turret_ai.turret_angle_deg, u.turrets.turret_ai.turret_pitch_deg);
            let mut turn_aligned =
                u.turn_turret_towards_angle_rad(aim_angle, rate_mod, TURRET_REL_THRESH_RAD);
            if sweep > 0.0 {
                if turn_aligned {
                    (|e: &mut HostTurretExtra| {
                        e.positive_sweep = !e.positive_sweep;
                    })(&mut u.turrets.turret_runtime);
                }
                let turret_rad = u.turrets.turret_ai.turret_angle_deg.to_radians();
                let angle_diff = Object::normalize_angle_rad(rel_world - turret_rad);
                turn_aligned = angle_diff.abs() < sweep;
            }

            let mut pitch_aligned = true;
            if allows_pitch {
                let desired = if fire_pitch > 0.0 {
                    fire_pitch
                } else {
                    let mut v = victim_pos - unit_pos;
                    v.y -= geom_h * 0.5;
                    let len = v.length();
                    let actual = if len > 0.0 { (v.y / len).p_asin() } else { 0.0 };
                    let mut desired = actual.max(min_pitch);
                    if ground_pitch > 0.0 && (!has_object || victim_immobile || victim_ground) {
                        let range = u
                            .armament.selected_slot()
                            .and_then(|s| {
                                u.armament.slot(s).map(|w| {
                                    u.attack_range_with_solo_set(w.range, &self.rules.combat_rules.solo_weapon_bonus_set)
                                })
                            })
                            .unwrap_or(1.0)
                            .max(1.0);
                        let dist = v.length();
                        desired = (actual + ground_pitch * (dist / range)).max(min_pitch);
                    }
                    desired
                };
                let pitch_mod = if u.turrets.turret_ai.turret_turn_rate_rad > 1e-6 {
                    (pitch_rate / u.turrets.turret_ai.turret_turn_rate_rad).max(0.01)
                } else {
                    1.0
                };
                pitch_aligned = u.turn_turret_towards_pitch_rad(desired, pitch_mod);
                (|e: &mut HostTurretExtra| {
                    e.play_pitch_sound = !pitch_aligned;
                })(&mut u.turrets.turret_runtime);
            }

            // TurretAI.cpp:1149. The hull stops once the edge of the target is
            // in reach. Measured to the middle, a big building would still be
            // too far for the gun, and both would wait for each other.
            let range_ok = {
                let Some(slot) = u.armament.selected_slot() else {
                    return Ok(AttackAimResult::Failure);
                };
                let owner = self.objects.get(&unit_id);
                match (owner, target_id.and_then(|id| self.objects.get(&id))) {
                    (Some(owner), Some(target)) => owner.is_within_attack_range_for_slot_with_solo_set(
                        slot, target, &self.rules.combat_rules.solo_weapon_bonus_set,
                    ),
                    (Some(owner), None) => owner.is_within_attack_range_pos_for_slot_with_solo_set(
                        slot, victim_pos, &self.rules.combat_rules.solo_weapon_bonus_set,
                    ),
                    _ => return Ok(AttackAimResult::Failure),
                }
            };

            if self.admit_turret_turn(unit_id, from) && turn_aligned && pitch_aligned && range_ok && !preventing && !target_preventing {
                AttackAimResult::Success
            } else {
                AttackAimResult::Continue
            }
        })
    }
}
