//! Host tick `impl GameLogic` — turret targeting, parameters, idle mood, and rotate FX.
#![allow(unused_imports, non_snake_case)]
use super::super::super::*;
use super::{ENABLE_SWEEP_FRAME_COUNT, HostTurretExtra};

impl GameLogic {
    /// C++ `TurretAI::removeSelfAsTargeter` (TurretAI.cpp:528-543).
    fn remove_self_as_jet_targeter(&mut self, unit_id: ObjectId) {
        let Some(prev) = self.objects.get(&unit_id).and_then(|u| u.turret_ai.turret_target_id) else {
            return;
        };
        if let Some(tgt) = self.objects.get_mut(&prev) {
            tgt.add_jet_targeter(unit_id, false, self.frame);
        }
    }

    /// C++ `AIUpdateInterface::setCurrentVictim(NULL)` (AIUpdate.cpp:4169-4186).
    pub(in super::super::super) fn remove_self_as_jet_targeter_from_current_victim(
        &mut self,
        unit_id: ObjectId,
    ) {
        let Some(prev) = self.objects.get(&unit_id).and_then(|u| u.target) else {
            return;
        };
        if let Some(tgt) = self.objects.get_mut(&prev) {
            tgt.add_jet_targeter(unit_id, false, self.frame);
        }
    }

    /// C++ attack-state exit: `setCurrentVictim(NULL)` + `setTurretTargetObject(NULL)`.
    pub(in super::super::super) fn drop_jet_targeters_on_attack_exit(&mut self, unit_id: ObjectId) {
        self.remove_self_as_jet_targeter(unit_id);
        self.remove_self_as_jet_targeter_from_current_victim(unit_id);
    }

    /// hq-2qedt.2.3.4: C++ AIStates `getWhichTurretForCurWeapon()` →
    /// `setTurretTarget*(tur, ..)` (AIStates.cpp:2615-2620, AIUpdate.cpp:756-770).
    /// True when the active weapon slot is controlled by TURRET_ALT.
    fn cur_weapon_on_alt_turret(&self, unit_id: ObjectId) -> bool {
        self.objects
            .get(&unit_id)
            .is_some_and(|unit| {
                unit.which_turret_for_weapon_slot(unit.active_weapon_slot)
                    == generals_sim::weapon::TurretType::Secondary
            })
    }

    /// C++ AIUpdateInterface::setTurretTargetObject(getWhichTurretForCurWeapon(), ..):
    /// writes the TurretAI that controls the active weapon slot.
    pub fn set_turret_target_object(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        force_attacking: bool,
    ) {
        if self.cur_weapon_on_alt_turret(unit_id) && self.swap_alt_turret_slot(unit_id) {
            self.set_turret_target_object_on_slot0(unit_id, victim_id, force_attacking);
            self.swap_alt_turret_slot(unit_id);
            return;
        }
        self.set_turret_target_object_on_slot0(unit_id, victim_id, force_attacking);
    }

    fn set_turret_target_object_on_slot0(
        &mut self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        force_attacking: bool,
    ) {
        let initial_team = victim_id.and_then(|id| self.objects.get(&id).map(|victim| victim.team));
        // C++ setTurretTargetObject: nuke victim → removeSelfAsTargeter first.
        let clearing = match victim_id {
            None => true,
            Some(vid) => self
                .objects
                .get(&vid)
                .map(|v| !(v.is_alive() && !v.status.destroyed))
                .unwrap_or(true),
        };
        if clearing {
            self.remove_self_as_jet_targeter(unit_id);
        }

        if let Some(vid) = victim_id {
            let (alive, team) = self
                .objects
                .get(&vid)
                .map(|v| (v.is_alive() && !v.status.destroyed, Some(v.team)))
                .unwrap_or((false, None));
            if !alive {
                if let Some(u) = self.objects.get_mut(&unit_id) {
                    u.set_turret_target_object(None, false);
                    if u.turret_ai.turret_substate == crate::game_logic::object::TurretSubState::Hold {
                        u.turret_ai.turret_hold_until_frame =
                            self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                        u.turret_ai.turret_holding = true;
                    }
                }
                {
                    let Some(owner) = self.objects.get_mut(&unit_id) else {
                        return;
                    };
                    (|e: &mut HostTurretExtra| {
                        e.target_pos = None;
                        e.victim_team = None;
                    })(&mut owner.turret_runtime)
                };
                return;
            }
            {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return;
                };
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = team;
                })(&mut owner.turret_runtime)
            };
        } else {
            {
                let Some(owner) = self.objects.get_mut(&unit_id) else {
                    return;
                };
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = None;
                })(&mut owner.turret_runtime)
            };
        }
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.set_turret_target_object(victim_id, force_attacking);
            if u.turret_ai.turret_enabled {
                u.turret_runtime.victim_team = initial_team;
            }
            if victim_id.is_none()
                && u.turret_ai.turret_substate == crate::game_logic::object::TurretSubState::Hold
            {
                u.turret_ai.turret_hold_until_frame =
                    self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                u.turret_ai.turret_holding = true;
            }
        }
    }

    /// C++ TurretAI::setTurretTargetPosition (TurretAI.cpp:589-626), routed to
    /// the turret controlling the active weapon slot (hq-2qedt.2.3.4).
    pub fn set_turret_target_position(&mut self, unit_id: ObjectId, pos: Option<glam::Vec3>) {
        if self.cur_weapon_on_alt_turret(unit_id) && self.swap_alt_turret_slot(unit_id) {
            self.set_turret_target_position_on_slot0(unit_id, pos);
            self.swap_alt_turret_slot(unit_id);
            return;
        }
        self.set_turret_target_position_on_slot0(unit_id, pos);
    }

    fn set_turret_target_position_on_slot0(&mut self, unit_id: ObjectId, pos: Option<glam::Vec3>) {
        let enabled = self.objects.get(&unit_id).is_some_and(|u| u.turret_ai.turret_enabled);
        if !enabled {
            return;
        }
        // C++ always removeSelfAsTargeter before retargeting a position.
        self.remove_self_as_jet_targeter(unit_id);
        let Some(u) = self.objects.get_mut(&unit_id) else {
            return;
        };
        u.turret_ai.turret_target_id = None;
        u.turret_ai.turret_force_attacking = false;
        u.turret_ai.turret_mood_target = false;
        match pos {
            Some(p) => {
                if !matches!(
                    u.turret_ai.turret_substate,
                    crate::game_logic::object::TurretSubState::Aim
                        | crate::game_logic::object::TurretSubState::Fire
                ) {
                    u.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
                }
                (|e: &mut HostTurretExtra| {
                    e.target_pos = Some(p);
                    e.victim_team = None;
                })(&mut u.turret_runtime);
            }
            None => {
                if matches!(
                    u.turret_ai.turret_substate,
                    crate::game_logic::object::TurretSubState::Aim
                        | crate::game_logic::object::TurretSubState::Fire
                ) {
                    u.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Hold;
                    u.turret_ai.turret_hold_until_frame =
                        self.frame.saturating_add(u.turret_ai.turret_recenter_frames.max(1));
                    u.turret_ai.turret_holding = true;
                }
                (|e: &mut HostTurretExtra| {
                    e.target_pos = None;
                    e.victim_team = None;
                })(&mut u.turret_runtime);
            }
        }
    }

    /// C++ TurretAI::notifyFired → 3-frame sweep window (TurretAI.cpp:697-702).
    pub fn notify_turret_fired(&mut self, unit_id: ObjectId) {
        let now = self.frame;
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.did_fire = true;
                e.enable_sweep_until = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
                e.sweep_sound_until = now.saturating_add(ENABLE_SWEEP_FRAME_COUNT);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData TurretFireAngleSweep / TurretSweepSpeedModifier.
    pub fn set_turret_fire_angle_sweep(&mut self, unit_id: ObjectId, slot: u8, sweep_rad: f32) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                let i = (slot as usize).min(2);
                e.fire_angle_sweep[i] = sweep_rad.max(0.0);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData AllowsPitch / FirePitch / MinPhysicalPitch / GroundUnitPitch.
    pub fn set_turret_pitch_params(
        &mut self,
        unit_id: ObjectId,
        allows_pitch: bool,
        fire_pitch_rad: f32,
        min_pitch_rad: f32,
        ground_unit_pitch_rad: f32,
        pitch_rate_rad: f32,
    ) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                e.allows_pitch = allows_pitch;
                e.fire_pitch = fire_pitch_rad;
                e.min_pitch = min_pitch_rad;
                e.ground_unit_pitch = ground_unit_pitch_rad;
                e.pitch_rate = pitch_rate_rad.max(0.0);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAIData Min/MaxIdleScanAngle + Interval.
    pub fn set_turret_idle_scan_params(
        &mut self,
        unit_id: ObjectId,
        min_angle_rad: f32,
        max_angle_rad: f32,
        min_interval: u32,
        max_interval: u32,
    ) {
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.seeded = true;
                e.definition_overridden = true;
                e.min_idle_scan_angle = min_angle_rad.max(0.0);
                e.max_idle_scan_angle = max_angle_rad.max(e.min_idle_scan_angle);
                e.min_idle_scan_interval = min_interval;
                e.max_idle_scan_interval = max_interval.max(min_interval);
            })(&mut owner.turret_runtime)
        };
    }

    /// C++ TurretAI::friend_checkForIdleMoodTarget (TurretAI.cpp:855-876).
    /// Leftover `turret.rs` friend_check_for_idle_mood_target: PreferMostDamage FromAi.
    pub(super) fn turret_check_for_idle_mood_target(&mut self, unit_id: ObjectId, current_time: f32) {
        let strategy_center = self.objects.get(&unit_id).is_some_and(|u| {
            crate::game_logic::host_strategy_center::is_strategy_center_template(&u.template_name)
                || u.is_kind_of(KindOf::FSStrategyCenter)
        });
        if strategy_center {
            self.acquire_strategy_center_turret_mood_target(unit_id, current_time);
            return;
        }
        use mood_action_adjust::AFFECT_RANGE_IGNORE_ALL;
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Idle);
        if adj & AFFECT_RANGE_IGNORE_ALL != 0 {
            return;
        }
        let Some(enemy) = self.get_next_mood_target(unit_id, true, true) else {
            return;
        };
        // Leftover: choose_best_weapon_for_target PreferMostDamage FromAi, then
        // set idle-mood turret target. AIM/FIRE read selected_weapon_slot.
        let _ = self.choose_best_weapon_for_target_with_source(
            unit_id,
            Some(enemy),
            current_time,
            Some(crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI),
        );
        self.set_turret_target_object(unit_id, Some(enemy), false);
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.turret_ai.turret_mood_target = true;
        }
    }

    pub(super) fn apply_turret_rotate_fx(
        &mut self,
        unit_id: ObjectId,
        prev_angle_deg: f32,
        presentation_effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let (rotating, angle_deg, pitch_sound, pos, occupants, keep_loop) = {
            let Some(u) = self.objects.get(&unit_id) else {
                return;
            };
            let now = self.frame;
            let keep_loop = (|e: &HostTurretExtra| {
                e.fires_while_turning && e.sweep_sound_until != 0 && now < e.sweep_sound_until
            })(&u.turret_runtime);
            (
                u.turret_ai.turret_rotating,
                u.turret_ai.turret_angle_deg,
                (|e: &HostTurretExtra| e.play_pitch_sound)(&u.turret_runtime),
                u.get_position(),
                u.contained_units(),
                keep_loop,
            )
        };
        {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                e.play_rot_sound = rotating || keep_loop;
            })(&mut owner.turret_runtime)
        };
        if let Some(u) = self.objects.get_mut(&unit_id) {
            let bit = crate::game_logic::host_enum_table_residual::turret_rotate_model_bit();
            if rotating {
                u.model_condition_bits |= 1u128 << bit;
            } else {
                u.model_condition_bits &= !(1u128 << bit);
            }
        }
        // C++ TurretAI ctor: getPerUnitSound("TurretMoveLoop") — INI value, not slot key.
        let authored = self.objects.get(&unit_id).and_then(|unit| {
            crate::game_logic::audio_dispatch_impl::resolve_receiving_per_unit_sound(
                unit.get_template(),
                "TurretMoveLoop",
            )
        });
        let want_play = rotating || pitch_sound || keep_loop;
        let play = want_play && authored.is_some();
        let (started, stopped) = {
            let Some(owner) = self.objects.get_mut(&unit_id) else {
                return;
            };
            (|e: &mut HostTurretExtra| {
                if play && !e.move_loop_playing {
                    e.move_loop_playing = true;
                    (true, false)
                } else if !play && e.move_loop_playing {
                    e.move_loop_playing = false;
                    (false, true)
                } else {
                    if !play {
                        e.move_loop_playing = false;
                    }
                    (false, false)
                }
            })(&mut owner.turret_runtime)
        };
        if let Some(name) = authored {
            if started {
                self.queue_audio_event(
                    AudioEventRequest::new(&name)
                        .with_object(unit_id)
                        .with_position(pos)
                        .looping(),
                );
            } else if stopped {
                self.queue_audio_event(
                    AudioEventRequest::new(&name)
                        .with_object(unit_id)
                        .with_position(pos)
                        .stopping(),
                );
            }
        }
        // C++ Object::reactToTurretChange → Contain::containReactToTransformChange.
        if (angle_deg - prev_angle_deg).abs() > 0.01 {
            let frame = self.frame;
            for pid in occupants {
                self.set_owned_object_position_with_effects(pid, pos, frame, presentation_effects);
            }
        }
    }
}

impl GameLogic {
    pub(crate) fn resolve_owned_turret_targets_after_load(
        &mut self,
    ) -> crate::save_load::SaveLoadResult<()> {
        // Scalar TRAI/OXOB tails run after component decoding. Validate their
        // final combined goal before deriving any team or admitting the candidate.
        for owner in self.objects.registered_values() {
            if owner.turret_ai.turret_target_id.is_some() && owner.turret_runtime.target_pos.is_some() {
                return Err(crate::save_load::SaveLoadError::Corrupted(format!(
                    "object {} has both turret object and position goals",
                    owner.id.0
                )));
            }
        }
        let teams: Vec<_> = self
            .objects
            .registered()
            .map(|(id, owner)| {
                (
                    *id,
                    owner
                        .turret_ai.turret_target_id
                        .and_then(|target| self.objects.get(&target).map(|v| v.team)),
                )
            })
            .collect();
        for (id, team) in teams {
            if let Some(owner) = self.objects.get_mut(&id) {
                owner.turret_runtime.victim_team = team;
            }
        }
        Ok(())
    }
}
