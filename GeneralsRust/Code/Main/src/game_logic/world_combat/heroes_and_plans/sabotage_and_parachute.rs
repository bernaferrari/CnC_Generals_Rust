//! Sabotage crate effects and mid-air eject parachute free-fall damage.
use super::*;

impl GameLogic {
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
        let modules = target.thing().template.powers.special_power_modules.clone();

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
                    target.abilities.special_powers.authored_special_power_timers.entry(module.source_index).or_default().0 = reload;
                }
            }
            target.refresh_special_power_aggregate_cooldown();
            let leftover: Vec<crate::command_system::SpecialPowerType> = target
                .abilities.special_powers.cooldowns
                .keys()
                .filter(|p| !recharged.contains(p))
                .cloned()
                .collect();
            for power in leftover {
                target.start_power_recharge(&power);
                if crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
                    &power,
                ) && !shared_resets.iter().any(|(p, _)| p == &power)
                {
                    let reload = crate::game_logic::host_special_power_enum::special_power_reload_seconds(
                        &power,
                    )
                    .unwrap_or(target.abilities.powers.special_power_cooldown)
                    .max(0.0);
                    shared_resets.push((power.clone(), reload));
                }
                recharged.push(power);
            }
            if recharged.is_empty() && modules.is_empty() {
                // Host residual single-slot when no modules / map entries exist.
                target.set_special_power_ready(false);
                if target.abilities.powers.special_power_cooldown <= 0.0 {
                    target.abilities.powers.special_power_cooldown = 10.0;
                }
                target.abilities.powers.special_power_cooldown_remaining = target.abilities.powers.special_power_cooldown;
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
            .special_ops.special_power_strikes
            .reset_timers_for_source_object(target_id);
        true
    }

    pub(crate) fn apply_internet_center_sabotage(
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
                c.status.spy_vision.reset_timers = true;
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
        // Also collect reverse contained_by (garrison / fail-open).
        for (id, o) in self.objects.registered() {
            if o.transit.contained_by == Some(center_id) && !occupants.contains(id) {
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

    #[cfg(test)]
    /// AmericaParachute FreeFallDamage: destroy chute mid-air.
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

    #[cfg(test)]
    pub(crate) fn destroy_eject_parachute_midair_with_effects(
        &mut self,
        id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_car_bomb::HIJACKER_PARACHUTE_NAME;
        use crate::game_logic::host_usa_pilot::{
            HostDeathType, should_apply_parachute_free_fall_damage,
        };

        let Some(obj) = self.objects.get(&id) else {
            return Ok(false);
        };
        let is_chute = obj
            .identity.template_name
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
                // Exit contain.
                if let Some(chute) = self.objects.get_mut(&id) {
                    let _ = chute.exit_transport_with_partition_owner(
                        rid,
                        &mut self.events.ownership_events,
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
            // Kill chute (if not already dying).
            if let Some(chute) = self.objects.get_mut(&id) {
                chute.clear_eject_parachuting();
                if chute.is_alive() {
                    let hp = chute.active_body_ledger.health.current.max(1.0);
                    {
                        chute.internal_change_health(-chute.active_body_ledger.health.current);
                    }
                    chute.status.destroyed = true;
                    chute.status.death.kind = HostDeathType::Normal;
                }
            }
            if any {
                self.weapons.bombs.car_bomb.record_airborne_parachute_free_fall();
            }
            return Ok(any);
        }

        // Legacy pilot/rider path (no separate chute Object).
        self.apply_rider_free_fall_damage_with_effects(id, obj.get_position(), presentation_effects)
    }

    pub(in super::super::super) fn apply_rider_free_fall_damage_with_effects(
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
        let max_hp = rider.active_body_ledger.health.maximum.max(rider.active_body_ledger.max_health);
        let dmg = free_fall_damage_amount(max_hp);

        let destroyed = if let Some(r) = self.objects.get_mut(&rider_id) {
            let containment_actor_id = r.id;
            Self::set_owned_containment_in_parts(
                &mut self.objects,
                &mut self.partition_manager,
                &mut self.roster.ai_groups,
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
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            let _ = r;
            if !self.set_owned_object_position_with_effects(containment_actor_id, eject_pos, self.timing.frame, presentation_effects) {
                return Ok(false);
            }
            let Some(r) = self.objects.get_mut(&containment_actor_id) else { return Ok(false) };
            // C++ ParachuteContain::onDie: chute gone, rider setAllowToFall + setIsInFreeFall.
            r.set_status_parachute_open(false);
            r.set_status_parachuting(false);
            r.motion.physics_motion.allow_to_fall = true;
            r.motion.physics_motion.is_in_freefall = true;
            r.status.airborne_target = true;
            r.set_status_masked(false);
            r.set_status_unselectable(false);
            r.set_status_no_collisions(false);
            // DAMAGE_FALLING / DEATH_SPLATTED residual if this kill finishes them.
            let receiving_damage_id = r.id;
            let killed = self.apply_settled_damage_owned_with_effects(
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
                r.motion.physics_motion.allow_to_fall = true;
                r.motion.physics_motion.is_in_freefall = true;
                r.status.airborne_target = true;
            }
            killed
        } else {
            return Ok(false);
        };

        self.special_ops.unit_abilities.usa_pilot.record_free_fall_damage();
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
}
