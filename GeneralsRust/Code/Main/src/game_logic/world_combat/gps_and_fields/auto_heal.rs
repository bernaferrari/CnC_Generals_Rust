//! Ambulance and default unit AutoHeal updates.
use super::*;

impl GameLogic {
    #[cfg(test)]
    /// Host USA Ambulance AutoHeal: heal damaged ally infantry + vehicles in radius.
    ///
    /// C++ AutoHealBehavior on AmericaVehicleMedic:
    /// - ModuleTag_22: HealingAmount=4, HealingDelay=1000ms, Radius=100, KindOf=INFANTRY.
    /// - ModuleTag_23: HealingAmount=5, HealingDelay=1000ms, Radius=100, KindOf=VEHICLE,
    ///   ForbiddenKindOf=AIRCRAFT, SkipSelfForHealing=Yes.
    /// Pulse every HealingDelay (not continuous HP/s). ALLOW_ALLIES (player relationship,
    /// leftover same-team fallback). Sole-benefactor lasts HealingDelay frames.
    pub fn update_ambulance_auto_heal(&mut self, dt: f32) -> generals_sim::GameLogicResult<()> {
        self.update_ambulance_auto_heal_with_effects(
            dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_ambulance_auto_heal_with_effects(
        &mut self,
        dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_heal::{
            AMBULANCE_HEAL_DELAY_FRAMES, AMBULANCE_INFANTRY_HEAL_AMOUNT,
            AMBULANCE_VEHICLE_HEAL_AMOUNT, HOST_AMBULANCE_HEAL_RADIUS, HostAmbulanceAutoHealData,
            ambulance_heal_is_ally, in_heal_radius_2d, is_ambulance_healer,
            is_legal_ambulance_infantry_heal_target, is_legal_ambulance_vehicle_heal_target,
        };
        use game_engine::common::game_common::Relationship;

        if dt <= 0.0 {
            return Ok(());
        }

        // Snapshot healers: alive ambulance/medic residual units.
        let healer_ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive()
                    || !obj.plays(crate::game_logic::Role::Ambulance)
                {
                    return None;
                }
                // C++ GameLogic.cpp:3678 gates the module update:
                // `!dis.any() || dis ∩ getDisabledTypesToProcess()`, and
                // AutoHealBehavior.h:115 processes exactly DISABLED_HELD, so an
                // EMP'd / underpowered / hacked / paralyzed healer does not
                // tick its heal clocks unless it is also HELD.
                if obj.has_disabled_type() && !obj.status.disabled.held {
                    return None;
                }
                Some(*id)
            })
            .collect();

        if healer_ids.is_empty() {
            return Ok(());
        }

        // C++ AutoHealBehavior.cpp:94-104: each module instance randomizes its
        // first wake frame at construction so ambulances do not pulse in
        // lockstep, then sleeps HealingDelay per module (AutoHealBehavior.cpp:269).
        // Clocks tick whether or not any candidate is in range — the module
        // update runs regardless of scan results.
        let mut due_healers: Vec<(ObjectId, Team, Option<u32>, f32, f32, bool, bool)> =
            Vec::with_capacity(healer_ids.len());
        for healer_id in healer_ids {
            if self
                .objects
                .get(&healer_id)
                .is_some_and(|obj| obj.condition.healing.ambulance_auto_heal.is_none())
            {
                let hi = AMBULANCE_HEAL_DELAY_FRAMES as i32;
                let infantry_frames = self.timing.logic_random.next_int(1, hi);
                let vehicle_frames = self.timing.logic_random.next_int(1, hi);
                if let Some(obj) = self.objects.get_mut(&healer_id) {
                    obj.condition.healing.ambulance_auto_heal =
                        Some(HostAmbulanceAutoHealData::new_randomized(
                            infantry_frames,
                            vehicle_frames,
                        ));
                }
            }
            let Some(obj) = self.objects.get_mut(&healer_id) else {
                continue;
            };
            let (infantry_due, vehicle_due) = match obj.condition.healing.ambulance_auto_heal.as_mut() {
                Some(clocks) => clocks.tick(dt),
                None => (false, false),
            };
            if !infantry_due && !vehicle_due {
                continue;
            }
            let pos = obj.get_position();
            due_healers.push((
                healer_id,
                obj.team,
                obj.owner_player_id,
                pos.x,
                pos.z,
                infantry_due,
                vehicle_due,
            ));
        }

        if due_healers.is_empty() {
            return Ok(());
        }

        // Snapshot damaged candidates: infantry (ModuleTag_22) or ground vehicles (ModuleTag_23).
        // C++ AutoHealBehavior.cpp:222-248 scans the partition manager; enclosed
        // riders are unregistered while contained (OpenContain.cpp:231-237) and
        // PartitionFilterSameMapStatus excludes off-map objects, so neither is
        // reachable by the radius scan.
        let candidates: Vec<(ObjectId, Team, Option<u32>, f32, f32, bool, bool, bool)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() {
                    return None;
                }
                if obj.transit.contained_by.is_some() || obj.status.off_map {
                    return None;
                }
                let is_infantry = obj.is_kind_of(KindOf::Infantry);
                let is_vehicle =
                    obj.is_kind_of(KindOf::Vehicle) || obj.identity.object_type == ObjectType::Vehicle;
                let is_aircraft = obj.is_kind_of(KindOf::Aircraft)
                    || obj.identity.object_type == ObjectType::Aircraft
                    || obj.status.airborne_target;
                if !is_infantry && !(is_vehicle && !is_aircraft) {
                    return None;
                }
                let damaged = obj.active_body_ledger.health.current + 0.01 < obj.active_body_ledger.health.maximum;
                if !damaged {
                    return None;
                }
                let pos = obj.get_position();
                Some((
                    *id,
                    obj.team,
                    obj.owner_player_id,
                    pos.x,
                    pos.z,
                    is_infantry,
                    is_vehicle,
                    is_aircraft,
                ))
            })
            .collect();

        if candidates.is_empty() {
            return Ok(());
        }

        let now = self.timing.frame as u32;
        let mut heal_ticks: u32 = 0;
        for (healer_id, healer_team, healer_owner, hx, hz, infantry_due, vehicle_due) in &due_healers
        {
            for (
                target_id,
                target_team,
                target_owner,
                tx,
                tz,
                is_infantry,
                is_vehicle,
                is_aircraft,
            ) in &candidates
            {
                // Each module pulses on its own clock: ModuleTag_22 heals
                // infantry, ModuleTag_23 heals ground vehicles.
                let module_due = if *is_infantry { *infantry_due } else { *vehicle_due };
                if !module_due {
                    continue;
                }
                let same_team = *healer_team == *target_team;
                let player_allies = match (healer_owner, target_owner) {
                    (Some(a), Some(b)) => {
                        Some(self.player_relationship(*a, *b) == Relationship::Allies)
                    }
                    _ => None,
                };
                let allies = ambulance_heal_is_ally(same_team, player_allies);
                let is_self = *healer_id == *target_id;
                let legal = if *is_infantry {
                    is_legal_ambulance_infantry_heal_target(true, true, true, allies, is_self)
                } else {
                    is_legal_ambulance_vehicle_heal_target(
                        *is_vehicle,
                        *is_aircraft,
                        true,
                        true,
                        allies,
                        is_self,
                    )
                };
                if !legal {
                    continue;
                }
                if !in_heal_radius_2d((*hx, *hz), (*tx, *tz), HOST_AMBULANCE_HEAL_RADIUS) {
                    continue;
                }
                let amount = if *is_infantry {
                    AMBULANCE_INFANTRY_HEAL_AMOUNT
                } else {
                    AMBULANCE_VEHICLE_HEAL_AMOUNT
                };
                if amount <= 0.0 {
                    continue;
                }
                if self
                    .objects
                    .get(target_id)
                    .is_some_and(|target| target.is_alive())
                    && self.attempt_owned_healing_from_sole_benefactor_with_effects(
                        *target_id,
                        amount,
                        *healer_id,
                        AMBULANCE_HEAL_DELAY_FRAMES,
                        now,
                        presentation_effects,
                    )?
                {
                    heal_ticks = heal_ticks.saturating_add(1);
                }
            }
        }

        for _ in 0..heal_ticks {
            self.record_ambulance_heal();
        }
        Ok(())
    }

    #[cfg(test)]
    /// Host leftover DefaultAutoHealBehavior: trainable units self-heal after StartHealingDelay.
    /// HELD / garrisoned units still pulse (C++ DISABLED_HELD).
    pub fn update_default_auto_heal(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_default_auto_heal_with_effects(
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn update_default_auto_heal_with_effects(
        &mut self,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let frame = self.timing.frame as u32;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            // CPP AutoHealBehavior::update uses the explicit dead flag, not
            // an inferred health predicate (construction can start at zero HP).
            .filter(|(_, o)| {
                !o.status.effectively_dead
                    && o.condition.healing.default_auto_heal.as_ref().is_some_and(|module| module.upgrade_active
                        || matches!(o.veterancy.experience.level, crate::game_logic::VeterancyLevel::Elite
                            | crate::game_logic::VeterancyLevel::Heroic))
                    // C++ GameLogic.cpp:3678 + AutoHealBehavior.h:115: the module
                    // update runs only when no disabled type is set or HELD is
                    // among them; a disabled (EMP / underpowered / hacked /
                    // paralyzed / subdued) unit does not self-heal.
                    && (!o.has_disabled_type() || o.status.disabled.held)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            let amount = {
                let Some(obj) = self.objects.get_mut(&id) else {
                    continue;
                };
                // C++ Object::onVeterancyLevelChanged → updateUpgradeModules →
                // UpgradeMux::attemptUpgrade: the module is TriggeredBy
                // Upgrade_Veterancy_ELITE + Upgrade_Veterancy_HEROIC, so reaching
                // elite/heroic rank activates it (upgradeImplementation wakes with
                // UPDATE_SLEEP_NONE). Retail demotion paths go through the explicit
                // undoUpgrade hook (unmanned enter); a module reset that way stays
                // inactive here because the rider-change reset drops the rank below
                // elite in the same breath, and reactivation requires a fresh
                // promotion — exactly the retail re-evaluation outcome.
                let veterancy = obj.veterancy.experience.level;
                // CPP AutoHealBehavior::update reads the receiving Body values,
                // including small/zero maxima; no bootstrap estimate belongs here.
                // Reads hoist above the module loan: the ledger facade borrows
                // the whole object through Deref.
                let health_current = obj.active_body_ledger.health.current;
                let health_maximum = obj.active_body_ledger.health.maximum;
                let Some(ah) = obj.condition.healing.default_auto_heal.as_mut() else {
                    continue;
                };
                if !ah.upgrade_active
                    && matches!(
                        veterancy,
                        crate::game_logic::VeterancyLevel::Elite
                            | crate::game_logic::VeterancyLevel::Heroic
                    )
                {
                    ah.activate(frame);
                }
                ah.prepare_heal_amount(frame, health_current, health_maximum)
            };
            if amount > 0.0 {
                // Radius-zero pulseHealObject uses the healer itself as source.
                // Release the module loan before the real synchronous callbacks.
                self.apply_owned_healing_with_effects(
                    id,
                    amount,
                    Some(id),
                    presentation_effects,
                )?;
                if let Some(ah) = self
                    .objects
                    .get_mut(&id)
                    .and_then(|o| o.condition.healing.default_auto_heal.as_mut())
                {
                    ah.complete_heal_pulse(self.timing.frame);
                }
            }
        }
        Ok(())
    }
}
