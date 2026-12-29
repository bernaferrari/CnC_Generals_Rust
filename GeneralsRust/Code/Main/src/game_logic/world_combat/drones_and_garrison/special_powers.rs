use super::super::super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

impl GameLogic {
    #[cfg(test)]
    pub fn baikonur_launches(
        &self,
    ) -> &crate::game_logic::host_baikonur_launch::HostBaikonurLaunchRegistry {
        &self.special_ops.tactical_powers.baikonur_launches
    }

    /// C++ BaikonurLaunchPower::doSpecialPower residual — DOOR_1_OPENING on tower.
    pub fn activate_baikonur_launch_door(&mut self, source_id: ObjectId) -> bool {
        use crate::game_logic::host_enum_table_residual::door_1_opening_model_bit;
        let Some(obj) = self.objects.get_mut(&source_id) else {
            return false;
        };
        if obj.is_disabled() {
            return false;
        }
        let bit = door_1_opening_model_bit();
        obj.model_condition_bits |= 1u128 << bit;
        obj.refresh_model_condition_bits();
        self.special_ops.tactical_powers.baikonur_launches.record_launch_door();
        true
    }

    #[cfg(test)]
    /// C++ BaikonurLaunchPower::doSpecialPowerAtLocation residual —
    /// spawn BaikonurRocketDetonation + NeutronMissileSlowDeath multi-blast.
    pub fn activate_baikonur_detonation(
        &mut self,
        source_id: ObjectId,
        location: glam::Vec3,
    ) -> bool {
        self.activate_baikonur_detonation_with_effects(
            source_id,
            location,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_baikonur_detonation_with_effects(
        &mut self,
        source_id: ObjectId,
        location: glam::Vec3,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();

        use crate::game_logic::host_baikonur_launch::{
            BAIKONUR_DETONATION_OBJECT, BAIKONUR_NUKE_FX,
        };
        let Some(src) = self.objects.get(&source_id) else {
            return false;
        };
        if src.is_disabled() {
            return false;
        }
        let team = src.team;
        // Ensure detonation template exists.
        if !self.definitions.templates.contains_key(BAIKONUR_DETONATION_OBJECT) {
            let mut t = crate::game_logic::ThingTemplate::new(BAIKONUR_DETONATION_OBJECT);
            t.set_health(1.0);
            t.add_kind_of(crate::game_logic::KindOf::Immobile);
            self.definitions.templates
                .insert(BAIKONUR_DETONATION_OBJECT.to_string(), t);
        }
        let det_id = match self.create_object_with_script_effects(
            BAIKONUR_DETONATION_OBJECT,
            team,
            location,
            None,
            presentation_effects,
        ) {
            Some(id) => id,
            None => return false,
        };
        // Arm Neutron multi-blast residual at detonation (same as nuke impact).
        #[cfg(feature = "game_client")]
        {
            let player = self.local_player_id();
            let frame = self.timing.frame;
            let receiver = &mut self.special_ops.special_power_strikes;
            Self::with_object_fx_services(
                &mut self.view.session_view,
                &mut self.queued_audio_events,
                player,
                self.services.world_services.shroud(),
                presentation_effects,
                &fx_operation_environment,
                self.services.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.timing.logic_random,
                |view| {
                    receiver.spawn_neutron_slow_death_field_with_view(
                        det_id, team, location, frame, 0, view,
                    )
                },
            );
        }
        #[cfg(not(feature = "game_client"))]
        {
            let _ = self
                .special_power_strikes
                .spawn_neutron_slow_death_field(det_id, team, location, self.frame, 0);
        }
        // Presentation FX residual name on detonation object.
        #[cfg(feature = "game_client")]
        let fx_operation_environment = self.observe_object_fx_environment();
        if let Some(d) = self.objects.get_mut(&det_id) {
            d.life.death_effects.pending_death_fx = Some(BAIKONUR_NUKE_FX.to_string());
            // Lifetime 0 residual — mark for quick completion after blasts.
            d.ensure_lifetime_update_with_hulk_override(
                self.timing.frame,
                self.view.draw_effects.native_hulk_max_lifetime_override,
            );
        }
        self.special_ops.tactical_powers.baikonur_launches
            .record_detonation(location.x, location.z);
        // Queue audio.
        self.queue_audio_event(
            crate::game_logic::AudioEventRequest::new("BaikonurRocketDetonation")
                .with_object(det_id)
                .with_position(location)
                .with_priority(200),
        );
        true
    }

    #[cfg(test)]
    /// Activate EmpPulse: temporarily disable vehicles/structures in radius.
    ///
    /// Matches retail SuperweaponEMPPulse → EMPPulseEffectSpheroid EMPUpdate:
    /// - Radius residual 200 (RadiusCursorRadius / default EffectRadius)
    /// - DisabledDuration 30000 ms → 900 logic frames (DISABLED_EMP)
    /// - Vehicles + faction structures disabled; airborne aircraft killed residual
    ///
    /// Fail-closed: not full OCL bomb / spheroid drawable / spark particle path.
    /// Returns true when the residual activation was recorded (even if 0 targets).
    pub fn activate_emp_pulse(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.activate_emp_pulse_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn activate_emp_pulse_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        // C++ SUPERWEAPON_EMPPulse DeliverPayload: cargo plane + bomb first.
        if let Some(cid) = caster_id {
            if self
                .spawn_emp_pulse_flight_with_effects(cid, location, player_id, presentation_effects)
                .is_some()
            {
                return true;
            }
        }
        self.apply_emp_pulse_at_with_effects(player_id, location, caster_id, presentation_effects)
    }

    #[cfg(test)]
    /// Apply EMP disable field residual at location (bomb impact / fail-open path).
    ///
    /// C++ EMPUpdate ctor sets `m_tintEnvPlayFrame = now + StartFadeTime` and
    /// only calls `doDisableAttack` on that exact frame. Spawn the spheroid now;
    /// disable waits StartFadeTime (9 frames).
    pub fn apply_emp_pulse_at(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.apply_emp_pulse_at_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_emp_pulse_at_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_emp_pulse::EMP_PULSE_ACTIVATE_AUDIO;

        let frame = self.timing.frame;
        let spheroid_id = if let Some(pid) = caster_id {
            self.spawn_emp_pulse_spheroid_with_effects(location, pid, presentation_effects)
        } else {
            let caster = self.objects.registered_keys().next().copied();
            caster.and_then(|pid| {
                self.spawn_emp_pulse_spheroid_with_effects(location, pid, presentation_effects)
            })
        };
        if let Some(sid) = spheroid_id
            && !self.objects.get(&sid).is_some_and(Object::has_native_emp_update)
        {
            self.special_ops.tactical_powers.emp_pulses
                .begin_spheroid(sid, player_id, location, caster_id, frame);
        }

        self.queue_audio_event(
            AudioEventRequest::new(EMP_PULSE_ACTIVATE_AUDIO)
                .with_position(location)
                .with_priority(180),
        );
        let _ = self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            location,
            frame,
            caster_id,
            None,
        );

        true
    }

    /// C++ EMPUpdate::doDisableAttack (FROM_BOUNDINGSPHERE_3D).
    /// `curVictim != object` skips the EMPPulseEffectSpheroid, not the caster.
    /// Pulse spheroid DoesNotAffectMyOwnBuildings=No — own buildings disable.
    pub fn apply_emp_pulse_disable_field_at(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
    ) -> bool {
        self.apply_emp_pulse_disable_field_at_with_effects(
            player_id,
            location,
            caster_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn apply_emp_pulse_disable_field_at_with_effects(
        &mut self,
        player_id: u32,
        location: Vec3,
        caster_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_emp_pulse::{
            EMP_PULSE_DISABLED_DURATION_FRAMES, HOST_EMP_PULSE_RADIUS, HostEmpPulse,
            in_emp_pulse_radius_from_bounding_sphere_3d, is_emp_hardened_name,
            is_legal_emp_disable_target, emp_bounding_sphere_radius,
            should_emp_kill_airborne, should_emp_skip_hardened_airborne,
        };

        let frame = self.timing.frame;
        let until = frame.saturating_add(EMP_PULSE_DISABLED_DURATION_FRAMES);
        self.surface_impact(location, HOST_EMP_PULSE_RADIUS,
            crate::game_logic::combat::DamageType::EMP, 160., false, Default::default());

        let candidates: Vec<(ObjectId, bool, bool, bool, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                // C++ EMPUpdate.cpp:192 — skip the spheroid (`object`), not caster_id.
                if obj.effects.area_effect.emp_pulse_spheroid {
                    return None;
                }
                let pos = obj.get_position();
                let sphere = emp_bounding_sphere_radius(
                    obj.thing().geometry.radius,
                    obj.thing().geometry.bounds_min,
                    obj.thing().geometry.bounds_max,
                    obj.display.selection_radius,
                );
                if !in_emp_pulse_radius_from_bounding_sphere_3d(
                    location,
                    pos,
                    sphere,
                    HOST_EMP_PULSE_RADIUS,
                ) {
                    return None;
                }
                let is_vehicle = obj.is_kind_of(KindOf::Vehicle);
                let is_structure = obj.is_kind_of(KindOf::Structure);
                let is_faction_structure = is_structure && obj.is_faction_structure();
                let is_aircraft = obj.is_kind_of(KindOf::Aircraft);
                let is_airborne = obj.status.airborne_target;
                let is_spawns = obj.is_spawns_are_the_weapons();
                let under_construction = obj.unfinished_for_targeting();
                let emp_hardened = obj.plays(crate::game_logic::Role::EmpHardened);
                Some((
                    *id,
                    is_vehicle,
                    is_faction_structure,
                    is_aircraft,
                    is_airborne,
                    is_spawns,
                    under_construction,
                    emp_hardened,
                ))
            })
            .collect();

        let mut disables: u32 = 0;
        let mut airborne_kills: u32 = 0;
        let mut destroy_ids: Vec<ObjectId> = Vec::new();
        let mut spark_ids: Vec<ObjectId> = Vec::new();

        for (
            id,
            is_vehicle,
            is_faction_structure,
            is_aircraft,
            is_airborne,
            is_spawns,
            under_construction,
            emp_hardened,
        ) in candidates
        {
            if should_emp_kill_airborne(is_aircraft, is_airborne, emp_hardened) {
                destroy_ids.push(id);
                airborne_kills = airborne_kills.saturating_add(1);
                continue;
            }
            // C++ EMPUpdate.cpp:240-241 — EMP_HARDENED airborne continue.
            if should_emp_skip_hardened_airborne(is_aircraft, is_airborne, emp_hardened) {
                continue;
            }

            if !is_legal_emp_disable_target(
                is_vehicle,
                is_faction_structure,
                is_spawns,
                true,
                under_construction,
                emp_hardened,
            ) {
                continue;
            }

            if !self
                .objects
                .get(&id)
                .is_some_and(|target| target.is_alive())
            {
                continue;
            }
            self.apply_owned_emp_disabled(id, until);
            disables = disables.saturating_add(1);
            spark_ids.push(id);
        }

        for id in destroy_ids {
            let killer_team = caster_id
                .and_then(|cid| self.objects.get(&cid).map(|o| o.team))
                .unwrap_or(Team::Neutral);
            let _ = self.mark_object_for_destruction_with_effects(
                id,
                Some(killer_team),
                presentation_effects,
            );
        }
        // C++ doDisableAttack EMPSparks on disabled victims (not airborne kills).
        for vid in spark_ids {
            self.spawn_emp_sparks_on_victim(
                vid,
                EMP_PULSE_DISABLED_DURATION_FRAMES,
                presentation_effects,
            );
        }

        let pulse_id = self.special_ops.tactical_powers.emp_pulses.alloc_id();
        self.special_ops.tactical_powers.emp_pulses.record_activation(HostEmpPulse {
            id: pulse_id,
            player_id,
            location,
            radius: HOST_EMP_PULSE_RADIUS,
            activate_frame: frame,
            disable_until_frame: until,
            caster_id,
            disables,
            airborne_kills,
        });
        true
    }

    pub(crate) fn apply_due_emp_pulse_disables_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let now = self.timing.frame;
        self.special_ops.tactical_powers.emp_pulses.tick_spheroids(now);
        let visual: Vec<(ObjectId, f32)> = self
            .special_ops.tactical_powers.emp_pulses
            .spheroids()
            .iter()
            .map(|s| (s.id, s.current_scale))
            .collect();
        for (id, scale) in visual {
            if let Some(o) = self.objects.get_mut(&id) {
                if o.effects.area_effect.emp_pulse_spheroid {
                    // EMPUpdate.cpp:120-121 changes Drawable scale, not physical geometry.
                    o.display.appearance.drawable_instance_scale = scale;
                    o.display.visuals.visual_draw_state_revision = o.display.visuals.visual_draw_state_revision.wrapping_add(1);
                }
            }
        }
        let due = self.special_ops.tactical_powers.emp_pulses.due_disable_spheroids(now);
        for sph in due {
            self.special_ops.tactical_powers.emp_pulses.mark_disable_applied(sph.id);
            let _ = self.apply_emp_pulse_disable_field_at_with_effects(
                sph.player_id,
                sph.location,
                sph.caster_id,
                presentation_effects,
            );
        }
    }

    #[cfg(test)]
    /// Host China Frenzy ("Rage") residual registry (activate + counters).
    pub fn frenzies(&self) -> &crate::game_logic::host_frenzy::HostFrenzyRegistry {
        &self.special_ops.tactical_powers.frenzies
    }

    /// Host USA Strategy Center battle-plan residual registry (select + honesty).
    pub fn battle_plans(&self) -> &crate::game_logic::host_strategy_center::HostBattlePlanRegistry {
        &self.special_ops.tactical_powers.battle_plans
    }

    /// C++ `Player::xfer` (`Player.cpp:4480-4507`) restores `m_battlePlanBonuses`.
    pub fn restore_battle_plans(
        &mut self,
        registry: crate::game_logic::host_strategy_center::HostBattlePlanRegistry,
    ) {
        self.special_ops.tactical_powers.battle_plans = registry;
    }

    /// Strategy-specific selection at the existing turret Idle/Hold boundary.
    /// C++ friend_checkForIdleMoodTarget assigns a goal, never yaw or pitch.
    pub(in crate::game_logic) fn acquire_strategy_center_turret_mood_target(
        &mut self,
        cid: ObjectId,
        current_time: f32,
    ) {
        use crate::game_logic::host_strategy_center::{
            HostAiAttitude, strategy_center_mood_target_eligible_with_attitude,
            strategy_center_mood_target_enemy_legal_with_vision, strategy_center_mood_vision_range,
        };
        if !self.strategy_center_bombardment_turret_active(cid) {
            return;
        }
        let Some(obj) = self.objects.get(&cid) else {
            return;
        };
        let team = obj.team;
        let fire_pos = obj.get_position();
        let has_mood = obj.turrets.turret_ai.turret_mood_target;
        let attitude = HostAiAttitude::from_i8(obj.orders.ai_attitude);
        let last_dmg = obj.condition.damage.last_damage_source;
        // Partition / AI vision: VisionRange **400**.
        // Bombardment ACTIVE path: S&D sight scalar does not apply (plans
        // are mutually exclusive). Host residual still uses the vision
        // filter helper so reduced-vision / S&D matrix stays host-testable.
        let vision_range = strategy_center_mood_vision_range(false);
        // "Busy" for acquire: only non-mood attacking (pack recenter / explicit
        // non-mood attack). Mood-set Attacking is the hold state, not busy.
        let busy_non_mood = !has_mood
            && (obj.status.attacking
                || matches!(
                    obj.ai_state(),
                    AIState::Attacking | AIState::AttackMoving | AIState::AttackingGround
                ));

        // Passive WaitForAttack: only retaliate vs last_damage_source residual.
        let passive_last = last_dmg.is_some();
        if !strategy_center_mood_target_eligible_with_attitude(
            true,
            true,
            busy_non_mood,
            has_mood,
            attitude,
            passive_last,
        ) {
            return;
        }

        // Find residual mood target: Passive uses last damage source only
        // (C++ getNextMoodTarget Passive branch); else nearest legal enemy.
        // Partition vision residual gates acquire distance.
        let mut best: Option<(ObjectId, f32, f32, f32)> = None; // id, dist, x, z
        if attitude.idle_mood_wait_for_attack() {
            if let Some(tid) = last_dmg {
                if tid != cid {
                    if let Some(other) = self.objects.get(&tid) {
                        let op = other.get_position();
                        let dx = op.x - fire_pos.x;
                        let dz = op.z - fire_pos.z;
                        let dist = (dx * dx + dz * dz).sqrt();
                        let is_air =
                            other.is_kind_of(KindOf::Aircraft) || other.status.airborne_target;
                        if strategy_center_mood_target_enemy_legal_with_vision(
                            other.is_alive(),
                            other.team == team,
                            other.team == Team::Neutral,
                            other.status.under_construction,
                            is_air,
                            dist,
                            vision_range,
                        ) {
                            best = Some((tid, dist, op.x, op.z));
                        }
                    }
                }
            }
        } else {
            // Pure residual acquire: nearest legal enemy in mood vision (XZ).
            let candidates: Vec<_> = self
                .objects
                .registered()
                .map(|(&oid, other)| {
                    generals_sim::target_acquisition::AcquisitionCandidate {
                        id: oid,
                        team: other.team,
                        position: other.get_position(),
                        is_alive: other.is_alive(),
                        is_neutral: other.team == Team::Neutral,
                        under_construction: other.status.under_construction,
                        combat_kind: true,
                        effectively_stealthed: other.is_effectively_stealthed(),
                        is_air: other.is_kind_of(KindOf::Aircraft) || other.status.airborne_target,
                        eject_invulnerable: other.is_eject_invulnerable(),
                    }
                })
                .collect();
            best = generals_sim::target_acquisition::pick_nearest_target_xz(
                Some(cid),
                (fire_pos.x, fire_pos.z),
                candidates,
                vision_range,
                |c| {
                    let dist = {
                        let dx = c.position.x - fire_pos.x;
                        let dz = c.position.z - fire_pos.z;
                        (dx * dx + dz * dz).sqrt()
                    };
                    // The XZ query has no implicit stealth filter. Preserve
                    // the old specialty query / C++ free-acquire rejection
                    // before installing the goal, not only later in FIRE.
                    strategy_center_mood_target_enemy_legal_with_vision(
                        c.is_alive,
                        c.team == team,
                        c.is_neutral,
                        c.under_construction,
                        c.is_air,
                        dist,
                        vision_range,
                    ) && !(c.effectively_stealthed && c.team != team)
                },
            )
            .map(|(id, dist, _)| {
                let p = self
                    .objects
                    .get(&id)
                    .map(|o| o.get_position())
                    .unwrap_or(fire_pos);
                (id, dist, p.x, p.z)
            });
        }
        if let Some((tid, _, _, _)) = best {
            // C++ TurretAI.cpp:870-874: install target, choose weapon, mark mood.
            // The current Idle/Hold invocation ends before the next AIM step.
            self.set_turret_target_object(cid, Some(tid), false);
            let _ = self.choose_best_weapon_for_target(cid, Some(tid), current_time);
            let mut entered_attack = false;
            if let Some(o) = self.objects.get_mut(&cid) {
                o.note_attack_target_with_operation(
                    tid,
                    &mut self.events.attack_events,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    self.timing.frame,
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                );
                o.turrets.turret_ai.turret_mood_target = true;
                o.turrets.turret_ai.turret_idle_scanning = false;
                o.turrets.turret_ai.turret_holding = false;
                o.turrets.turret_ai.turret_hold_until_frame = 0;
                o.turrets.turret_ai.turret_idle_recentering = false;
                entered_attack = !matches!(
                    o.ai_state(),
                    AIState::Patrolling | AIState::AttackMoving | AIState::Attacking
                );
                if entered_attack {
                    o.set_ai_state(
                        AIState::Attacking,
                        self.timing.frame,
                        &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                    );
                }
            }
            {}
            self.special_ops.tactical_powers.battle_plans.record_turret_mood_target_acquire();
        }
    }

    /// Retain or clear Strategy mood ownership at the existing late AI boundary.
    /// Acquisition is the turret Idle/Hold operation; AIM alone changes angles.
    pub(in crate::game_logic) fn tick_strategy_center_turret_mood_target(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_strategy_center::{
            HostBattlePlan, HostBattlePlanTransition, is_strategy_center_template,
            strategy_center_gun_in_range, strategy_center_mood_target_enemy_legal_with_vision,
            strategy_center_mood_target_in_vision,
            strategy_center_mood_target_should_clear_with_vision,
            strategy_center_mood_vision_range,
        };

        // Bombardment ACTIVE centers.
        let mut centers: Vec<ObjectId> = self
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

        // Kind-only host Strategy fixtures can have an active plan without a
        // door record. Keep the same ownership clear path as their Idle hook,
        // after the existing registered-center order above.
        for (&cid, obj) in self.objects.registered() {
            if obj.turrets.turret_ai.turret_mood_target
                && (obj.plays(crate::game_logic::Role::StrategyCenter)
                    || obj.is_kind_of(KindOf::FSStrategyCenter))
                && self.special_ops.tactical_powers.battle_plans.door_state_for_center(cid).is_none()
                && self
                    .special_ops.tactical_powers.battle_plans
                    .active_plan_for_player(self.player_id_for_team(obj.team).unwrap_or(0))
                    == Some(HostBattlePlan::Bombardment)
            {
                centers.push(cid);
            }
        }

        let mut clears = 0u32;
        for cid in centers {
            let Some(obj) = self.objects.get(&cid) else {
                continue;
            };
            if !obj.is_alive()
                || !(obj.plays(crate::game_logic::Role::StrategyCenter)
                    || obj.is_kind_of(KindOf::FSStrategyCenter))
            {
                continue;
            }
            if obj.armament.weapon.is_none() {
                continue;
            }
            let team = obj.team;
            let fire_pos = obj.get_position();
            let has_mood = obj.turrets.turret_ai.turret_mood_target;
            // Partition / AI vision: VisionRange **400**.
            // Bombardment ACTIVE path: S&D sight scalar does not apply (plans
            // are mutually exclusive). Host residual still uses the vision
            // filter helper so reduced-vision / S&D matrix stays host-testable.
            let vision_range = strategy_center_mood_vision_range(false);
            // Retain/clear bookkeeping at the pre-existing late Strategy boundary.
            if has_mood {
                let tgt = obj.targeting.target;
                let mut clear = tgt.is_none() || tgt != obj.turrets.turret_ai.turret_target_id;
                if let Some(tid) = tgt {
                    if let Some(t) = self.objects.get(&tid) {
                        let tp = t.get_position();
                        let dx = tp.x - fire_pos.x;
                        let dz = tp.z - fire_pos.z;
                        let dist = (dx * dx + dz * dz).sqrt();
                        let is_air = t.is_kind_of(KindOf::Aircraft) || t.status.airborne_target;
                        let legal = strategy_center_mood_target_enemy_legal_with_vision(
                            t.is_alive(),
                            t.team == team,
                            t.team == Team::Neutral,
                            t.status.under_construction,
                            is_air,
                            dist,
                            vision_range,
                        );
                        let in_range = strategy_center_gun_in_range(dist);
                        let in_vision = strategy_center_mood_target_in_vision(dist, vision_range);
                        clear |= strategy_center_mood_target_should_clear_with_vision(
                            true,
                            t.is_alive(),
                            in_range,
                            in_vision,
                        ) || !legal;
                    } else {
                        clear = true;
                    }
                }
                if clear {
                    self.set_turret_target_object(cid, None, false);
                    let was_attacking = if let Some(o) = self.objects.get_mut(&cid) {
                        o.turrets.turret_ai.turret_mood_target = false;
                        o.set_status_attacking(false);
                        o.targeting.target = None;
                        matches!(o.ai_state(), AIState::Attacking)
                    } else {
                        false
                    };
                    if was_attacking {
                        self.set_ai_state_decision_aware_with_effects(
                            cid,
                            AIState::Idle,
                            presentation_effects,
                        )?;
                    }
                    clears = clears.saturating_add(1);
                } else {
                    // AIM owns continuous rate-limited rotation. Keep only the
                    // established host engagement bookkeeping in this late pass.
                    if let Some(o) = self.objects.get_mut(&cid) {
                        o.set_status_attacking(true);
                        let entered_attack = o.ai_state() != AIState::Attacking;
                        if entered_attack {
                            o.set_ai_state(
                                AIState::Attacking,
                                self.timing.frame,
                                &mut crate::game_logic::ObjectAudio::queue(
                                    &mut self.queued_audio_events,
                                ),
                            );
                        }
                        {}
                    }
                }
            }
        }
        for _ in 0..clears {
            self.special_ops.tactical_powers.battle_plans.record_turret_mood_target_clear();
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "game_client"))]
#[path = "baikonur_fx_owner_tests.rs"]
mod baikonur_fx_owner_tests;
