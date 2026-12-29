use super::*;

impl Object {
    /// Install residual GLA Battle Bus transport:
    /// C++ TransportContain Slots=8, PassengersAllowedToFire=Yes,
    /// ArmedRidersUpgradeMyWeaponSet=Yes, AllowInsideKindOf=INFANTRY.
    pub fn install_battle_bus_transport(&mut self) {
        self.transit.passengers.is_battle_bus_transport = true;
        self.transit.passengers.max_transport = crate::game_logic::host_battle_bus::BATTLE_BUS_TRANSPORT_SLOTS;
        self.transit.passengers.passengers_allowed_to_fire = true;
        self.transit.passengers.armed_riders_upgrade_weapon_set = true;
        self.thing
            .template
            .transport.contain_module
            .weapon_bonus_passed_to_passengers =
            crate::game_logic::host_battle_bus::BATTLE_BUS_WEAPON_BONUS_PASSED_TO_PASSENGERS;
        if self.condition.damage.battle_bus_body.is_none() {
            self.condition.damage.battle_bus_body =
                Some(crate::game_logic::host_battle_bus::HostBattleBusBodyData::new());
        }
        // First-life max health (UndeadBody / ActiveBody).
        if self.active_body_ledger.health.maximum < crate::game_logic::host_battle_bus::BATTLE_BUS_MAX_HEALTH {
            self.active_body_ledger.health.maximum = crate::game_logic::host_battle_bus::BATTLE_BUS_MAX_HEALTH;
            self.active_body_ledger.health.current = crate::game_logic::host_battle_bus::BATTLE_BUS_MAX_HEALTH;
        }
    }

    /// True when this vehicle is a Battle Bus residual transport.
    pub fn is_battle_bus_style_container(&self) -> bool {
        self.transit.passengers.is_battle_bus_transport
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn start_battle_bus_second_life_with_body_fx(
        &mut self,
        frame: u32,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) {
        self.start_battle_bus_second_life_with_body_fx_with_operation(
            frame,
            source,
            body_fx,
            0,
            &mut Default::default(),
            None,
        )
    }

    pub(in crate::game_logic) fn start_battle_bus_second_life_with_body_fx_with_operation(
        &mut self,
        frame: u32,
        source: Option<&crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>,
        body_fx: &mut BodyStateFxReceiver<'_>,
        operation_frame: u32,
        operation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        logic_random: Option<&game_engine::common::random_value::SessionRandom>,
    ) {
        use crate::game_logic::host_battle_bus::{
            BATTLE_BUS_MC_BIT_SECOND_LIFE, BATTLE_BUS_SECOND_LIFE_MAX_HEALTH,
            BATTLE_BUS_THROW_FORCE, HostBattleBusBodyData, battle_bus_start_undeath_fx_name,
        };
        let body = self
            .condition.damage.battle_bus_body
            .get_or_insert_with(HostBattleBusBodyData::new);
        if body.is_second_life && !body.is_in_first_death {
            // Already converted.
            return;
        }
        body.begin_first_life_undeath(frame);
        // The receiving Body refresh in FULLY_HEAL must classify the restored
        // health with the BattleBus no-longer-destroyed status, matching the
        // state visible to C++ evaluateVisualCondition.
        self.status.destroyed = false;
        self.set_body_max_health_with_mode_and_body_fx(
            BATTLE_BUS_SECOND_LIFE_MAX_HEALTH,
            crate::game_logic::object::MaxHealthChange::FullyHeal,
            body_fx,
        );
        self.armament.upgrades.armor_set_second_life = true;
        self.status.effectively_dead = false;
        // C++ UndeadBody.cpp:91-104: always draws GameLogicRandomValue(1, total)
        // when selecting the SlowDeathBehavior for second life, even when total == 1,
        // advancing the deterministic logic RNG stream.
        if let Some(random) = logic_random {
            let _ = random.next_int(1, 1);
        }
        // C++ BattleBusSlowDeathBehavior::beginSlowDeath: "First do the special
        // effects" -- FXList::doFXObj(m_fxStartUndeath, me) runs before aiIdle
        // and before the physics stop/throw.
        let fx = battle_bus_start_undeath_fx_name(&self.identity.template_name);
        body_fx(
            self,
            BodyStateFx::ObjectPhase {
                name: fx,
                at_object: true,
            },
            source,
        );
        // C++ applyShock throwForce.z (up). Host is Y-up, so +Y.
        // scrubVelocity2D then throw — do not stop_moving (that zeroes the hop).
        let _ = self.apply_shock_wave_impulse_with_operation(
            glam::Vec3::new(0.0, BATTLE_BUS_THROW_FORCE, 0.0),
            operation_frame,
            operation_effects,
        );
        self.scrub_velocity_2d(0.);
        self.movement.target_position = None;
        self.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::callback(&mut |object, request| {
                body_fx(object, BodyStateFx::MovementStop(request), None)
            }),
        );
        self.targeting.target = None;
        self.status.attacking = false;
        let _ = BATTLE_BUS_MC_BIT_SECOND_LIFE; // set on land
    }

    #[cfg(not(feature = "game_client"))]
    pub(crate) fn finish_battle_bus_slow_death_with_fx(
        &mut self,
        current_frame: u32,
        passenger_count: usize,
        dispatch: &mut dyn FnMut(&str, &Object, bool),
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) -> (bool, bool) {
        let result = self.advance_battle_bus_landing(current_frame, passenger_count);
        if result.0 {
            let fx = crate::game_logic::host_battle_bus::battle_bus_hit_ground_fx_name(
                &self.identity.template_name,
            );
            dispatch(&fx, self, true);
            self.complete_battle_bus_landing(current_frame, audio);
        }
        result
    }

    pub(crate) fn advance_battle_bus_landing(
        &mut self,
        current_frame: u32,
        passenger_count: usize,
    ) -> (bool, bool) {
        if self.condition.damage.battle_bus_body.is_none() {
            return (false, false);
        }
        // C++ Thing::isAboveTerrain is strict `heightAboveTerrain > 0`.
        let above = self.get_position().y - self.motion.surface.ground_height > 0.0;
        let landed = self
            .condition.damage.battle_bus_body
            .as_mut()
            .map(|b| b.try_land_first_death(current_frame, above))
            .unwrap_or(false);
        if landed {
            // The original landing branch returns before the empty-hulk check.
            return (true, false);
        }
        let empty_kill = self
            .condition.damage.battle_bus_body
            .as_mut()
            .map(|b| b.tick_empty_hulk(passenger_count, current_frame))
            .unwrap_or(false);
        (false, empty_kill)
    }

    /// BattleBusSlowDeathBehavior applies SECOND_LIFE and stops motion after
    /// hit-ground FX, before the caller applies HELD.
    pub(crate) fn complete_battle_bus_landing(
        &mut self,
        current_frame: u32,
        audio: &mut crate::game_logic::ObjectAudio<'_>,
    ) {
        use crate::game_logic::host_battle_bus::BATTLE_BUS_MC_BIT_SECOND_LIFE;
        self.model_condition_bits |= 1u128 << BATTLE_BUS_MC_BIT_SECOND_LIFE;
        self.stop_moving(audio);
        if self.ai_state() != AIState::Idle {
            self.set_ai_state(AIState::Idle, current_frame, audio);
        }
        self.refresh_model_condition_bits();
    }

    /// True when UndeadBody should intercept a lethal hit (first life only).
    /// `raw_amount` is C++ `DamageInfo.in.m_amount` (PRE-armor).
    pub fn battle_bus_should_intercept_lethal(
        &self,
        damage_type: crate::game_logic::combat::DamageType,
        raw_amount: f32,
    ) -> bool {
        if !self.transit.passengers.is_battle_bus_transport {
            return false;
        }
        // C++ UndeadBody.cpp:58-62 — only DAMAGE_UNRESISTABLE and
        // !IsHealthDamagingDamage (Damage.h:110-127) skip second-life
        // intercept. DAMAGE_PENALTY is ordinary HP and must trigger it.
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::Unresistable
        ) || !damage_type.is_health_damaging()
        {
            return false;
        }
        let second = self
            .condition.damage.battle_bus_body
            .as_ref()
            .map(|b| b.is_second_life)
            .unwrap_or(false);
        !second && raw_amount >= self.active_body_ledger.health.current && self.active_body_ledger.health.current > 0.0
    }
}
