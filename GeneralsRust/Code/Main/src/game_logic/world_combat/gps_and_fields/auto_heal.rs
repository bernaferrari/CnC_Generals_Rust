//! Ambulance and default unit AutoHeal updates.
use super::*;

/// The radius pass snapshots ownership and position before any healing callback.
struct HealActor {
    id: ObjectId,
    team: Team,
    owner: Option<u32>,
    position: (f32, f32),
}

impl HealActor {
    fn observe(object: &crate::game_logic::Object) -> Self {
        let pos = object.get_position();
        Self {
            id: object.id,
            team: object.team,
            owner: object.owner_player_id,
            position: (pos.x, pos.z),
        }
    }
}

struct HealPulse {
    healer: HealActor,
    infantry_due: bool,
    vehicle_due: bool,
}

#[derive(Clone, Copy)]
enum PatientKind {
    Infantry,
    GroundVehicle,
}

impl PatientKind {
    fn damaged(object: &crate::game_logic::Object) -> Option<Self> {
        if !object.is_alive() || object.transit.contained_by.is_some() || object.status.off_map {
            return None;
        }
        let health = &object.active_body_ledger.health;
        let damaged = health.current + 0.01 < health.maximum;
        if !damaged {
            return None;
        }
        if object.is_kind_of(KindOf::Infantry) {
            return Some(Self::Infantry);
        }
        let vehicle = object.is_kind_of(KindOf::Vehicle)
            || object.identity.object_type == ObjectType::Vehicle;
        let aircraft = object.is_kind_of(KindOf::Aircraft)
            || object.identity.object_type == ObjectType::Aircraft
            || object.status.airborne_target;
        (vehicle && !aircraft).then_some(Self::GroundVehicle)
    }

    fn due(self, pulse: &HealPulse) -> bool {
        match self {
            Self::Infantry => pulse.infantry_due,
            Self::GroundVehicle => pulse.vehicle_due,
        }
    }

    fn amount(self, allied: bool, same_object: bool) -> Option<f32> {
        use crate::game_logic::host_heal::{
            AMBULANCE_INFANTRY_HEAL_AMOUNT, AMBULANCE_VEHICLE_HEAL_AMOUNT,
            is_legal_ambulance_infantry_heal_target, is_legal_ambulance_vehicle_heal_target,
        };
        match self {
            Self::Infantry => {
                is_legal_ambulance_infantry_heal_target(true, true, true, allied, same_object)
                    .then_some(AMBULANCE_INFANTRY_HEAL_AMOUNT)
            }
            Self::GroundVehicle => {
                is_legal_ambulance_vehicle_heal_target(true, false, true, true, allied, same_object)
                    .then_some(AMBULANCE_VEHICLE_HEAL_AMOUNT)
            }
        }
    }
}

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
            AMBULANCE_HEAL_DELAY_FRAMES, HOST_AMBULANCE_HEAL_RADIUS, HostAmbulanceAutoHealData,
            ambulance_heal_is_ally, in_heal_radius_2d,
        };
        use game_engine::common::game_common::Relationship;

        if dt <= 0.0 {
            return Ok(());
        }

        // GameLogic.cpp:3678, AutoHealBehavior.h:115. HELD is the one
        // disable which permits both ambulance module clocks to advance.
        let mut pulses = Vec::new();
        for healer in self.objects.registered_values_mut() {
            if !healer.is_alive()
                || !healer.plays(crate::game_logic::Role::Ambulance)
                || (healer.has_disabled_type() && !healer.status.disabled.held)
            {
                continue;
            }
            // AutoHealBehavior.cpp:94-104, 269. Initialize infantry first,
            // then vehicle, exactly once in registration order.
            let clocks = healer
                .condition
                .healing
                .ambulance_auto_heal
                .get_or_insert_with(|| {
                    let hi = AMBULANCE_HEAL_DELAY_FRAMES as i32;
                    HostAmbulanceAutoHealData::new_randomized(
                        self.timing.logic_random.next_int(1, hi),
                        self.timing.logic_random.next_int(1, hi),
                    )
                });
            let (infantry_due, vehicle_due) = clocks.tick(dt);
            if infantry_due || vehicle_due {
                pulses.push(HealPulse {
                    healer: HealActor::observe(healer),
                    infantry_due,
                    vehicle_due,
                });
            }
        }
        if pulses.is_empty() {
            return Ok(());
        }

        // AutoHealBehavior.cpp:222-248. Contained and off-map objects are
        // outside the partition scan. Keep membership stable for this pulse.
        let candidates: Vec<_> = self
            .objects
            .registered_values()
            .filter_map(|target| {
                let kind = PatientKind::damaged(target)?;
                Some((HealActor::observe(target), kind))
            })
            .collect();
        let now = self.timing.frame;
        let mut heal_ticks = 0_u32;
        for pulse in pulses {
            let healer = &pulse.healer;
            for (target, kind) in &candidates {
                if !kind.due(&pulse)
                    || !in_heal_radius_2d(
                        healer.position,
                        target.position,
                        HOST_AMBULANCE_HEAL_RADIUS,
                    )
                {
                    continue;
                }
                let player_allies = healer
                    .owner
                    .zip(target.owner)
                    .map(|(a, b)| self.player_relationship(a, b) == Relationship::Allies);
                let allied = ambulance_heal_is_ally(healer.team == target.team, player_allies);
                let Some(amount) = kind.amount(allied, healer.id == target.id) else {
                    continue;
                };
                if amount > 0.0
                    && self
                        .objects
                        .get(&target.id)
                        .is_some_and(|target| target.is_alive())
                    && self.attempt_owned_healing_from_sole_benefactor_with_effects(
                        target.id,
                        amount,
                        healer.id,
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
        let frame = self.timing.frame;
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
