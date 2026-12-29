//! Who may attack this tick, and which units have a firing lane of their own.
use super::*;

enum AdmissionOutcome {
    Skip,
    BaseDefense,
    SentryDrone,
    Attack(AttackGoal),
}

impl GameLogic {
    fn classify_combat_attack(
        &self,
        attacker: &Object,
        auto_engage_paused: bool,
    ) -> AdmissionOutcome {
        let ai_state = attacker.ai_state();
        let idle_ok = matches!(
            ai_state,
            AIState::Idle | AIState::Attacking | AIState::Patrolling
        );
        if idle_ok && attacker.can_attack() && !auto_engage_paused {
            // Base-defense residual: Patriot / Gattling (and FSBaseDefense) auto-acquire
            // and fire at nearby enemies without a manual AttackObject order.
            // Respect skirmish AI pause so golden clear is not structure-counterfired.
            if attacker.is_constructed() {
                let is_defense = crate::game_logic::host_base_defense::is_base_defense_structure(
                    &attacker.identity.template_name,
                    attacker.is_kind_of(KindOf::Structure),
                    attacker.is_kind_of(KindOf::FSBaseDefense),
                );
                // One that has been given a target engages it like anybody else.
                let engaged = attacker.targeting.target.is_some()
                    && attacker.status.weapon.aiming | attacker.status.weapon.firing;
                if is_defense && !engaged {
                    return AdmissionOutcome::BaseDefense;
                }
                // Strategy Center Bombardment turret: StrategyCenterGun auto-fire
                // only while Bombardment plan is active (C++ enableTurret residual).
                use crate::game_logic::host_strategy_center::{
                    HostBattlePlan, is_strategy_center_template,
                };
                if attacker.armament.weapon.is_some()
                    && (attacker.plays(crate::game_logic::Role::StrategyCenter)
                        || attacker.is_kind_of(KindOf::FSStrategyCenter))
                {
                    // Player residual gate: active plan must be Bombardment.
                    let pid = self.player_id_for_team(attacker.team).unwrap_or(0);
                    if self.special_ops.tactical_powers.battle_plans.active_plan_for_player(pid)
                        == Some(HostBattlePlan::Bombardment)
                    {
                        // Strategy's ordinary turret Idle/Hold acquires the goal;
                        // its next AIM update rotates, and FIRE retains the existing
                        // residual discharge authority. Do not advance aim here.
                        return AdmissionOutcome::Skip;
                    }
                }
            }
            // Sentry Drone: with gun upgrade, AutoAcquireEnemiesWhenIdle
            // fires at nearest enemy without manual AttackObject.
            // Fail-closed: not full DeployStyle pack/unpack / turret-only-deployed.
            if attacker.targeting.target.is_none()
                && attacker.targeting.target_location.is_none()
                && attacker.armament.weapon.is_some()
                && attacker.is_alive()
            {
                use crate::game_logic::host_sentry_drone::{
                    is_sentry_drone_template, sentry_auto_fire_eligible,
                };
                let is_sentry = attacker.plays(crate::game_logic::Role::SentryDrone);
                if sentry_auto_fire_eligible(is_sentry, true, true, true, true) {
                    return AdmissionOutcome::SentryDrone;
                }
            }
        }
        match (attacker.targeting.target, attacker.targeting.target_location) {
            (Some(target), _) => AdmissionOutcome::Attack(AttackGoal::Unit(target)),
            (None, Some(spot)) => AdmissionOutcome::Attack(AttackGoal::Ground(spot)),
            (None, None) => AdmissionOutcome::Skip,
        }
    }

    pub(super) fn prepare_combat_attack_with_effects(
        &mut self,
        attacker_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<AttackGoal>> {
        enum GateOutcome {
            Skip,
            Ready(AttackGoal),
            BaseDefense,
            SentryDrone,
            DockedSortie(std::sync::Weak<()>),
            DockedPassenger,
            Garrisoned,
        }
        let gate = {
            let Some(attacker) = self.objects.get(&attacker_id) else {
                return Ok(None);
            };
            // Need at least one weapon slot bound.
            if attacker.armament.weapon.is_none()
                && attacker.armament.secondary_weapon.is_none()
                && attacker.armament.tertiary_weapon.is_none()
            {
                return Ok(None);
            }
            // HELD fixes position; actual container permission is checked
            // by its Contain interface below, independently of HELD.
            if attacker.status.weapon.jammed
                || attacker.status.under_construction
                || attacker.has_disabled_type_except_held()
            {
                return Ok(None);
            }
            // Interaction orders set `target` without being attacks.
            let ai_state = attacker.ai_state();
            if matches!(
                ai_state,
                AIState::Capturing
                    | AIState::SpecialAbility
                    | AIState::Repairing
                    | AIState::Entering
                    | AIState::Exiting
                    | AIState::Docking
                    | AIState::Constructing
                    | AIState::Gathering
                    | AIState::ReturningResources
                    | AIState::SeekingRepair
                    | AIState::SeekingHealing
                    | AIState::FacingObject
                    | AIState::FacingPosition
            ) {
                return Ok(None);
            }
            if self.skirmish_ai_auto_engage_paused(attacker_id) {
                return Ok(None);
            }
            let is_ac = attacker.is_kind_of(KindOf::Aircraft)
                || attacker.identity.object_type == ObjectType::Aircraft;
            let docked_sortie =
                ai_state == AIState::Docked && is_ac && attacker.targeting.target.is_some();
            if !docked_sortie
                && attacker.transit.contained_by.is_some()
                && !self.passenger_allowed_to_fire(attacker_id)
            {
                return Ok(None);
            }
            if docked_sortie {
                GateOutcome::DockedSortie(std::sync::Arc::downgrade(
                    &attacker.display.visual_draw_identity_token,
                ))
            } else {
                let portable_rider = attacker.is_kind_of(KindOf::PortableStructure)
                    && attacker
                        .transit.contained_by
                        .and_then(|id| self.objects.get(&id))
                        .is_some_and(|host| host.transit.passengers.overlord_portable_occupant == Some(attacker_id));
                if ai_state == AIState::Docked || portable_rider {
                    GateOutcome::DockedPassenger
                } else if ai_state == AIState::Garrisoned {
                    GateOutcome::Garrisoned
                } else {
                    match self.classify_combat_attack(attacker, false) {
                        AdmissionOutcome::Skip => GateOutcome::Skip,
                        AdmissionOutcome::BaseDefense => GateOutcome::BaseDefense,
                        AdmissionOutcome::SentryDrone => GateOutcome::SentryDrone,
                        AdmissionOutcome::Attack(goal) => GateOutcome::Ready(goal),
                    }
                }
            }
        };
        let outcome = match gate {
            GateOutcome::Skip => return Ok(None),
            GateOutcome::Ready(goal) => return Ok(Some(goal)),
            GateOutcome::BaseDefense => AdmissionOutcome::BaseDefense,
            GateOutcome::SentryDrone => AdmissionOutcome::SentryDrone,
            GateOutcome::DockedPassenger => {
                self.try_transport_passenger_fire_with_effects(
                    attacker_id,
                    presentation_effects,
                )?;
                return Ok(None);
            }
            GateOutcome::Garrisoned => {
                let done = self.try_garrison_fire_with_effects(attacker_id, presentation_effects);
                self.carry_on("try_garrison_fire_with_effects", done)?;
                return Ok(None);
            }
            GateOutcome::DockedSortie(attacker_birth) => {
                let _ = self.try_runway_takeoff_from_airfield_with_effects(
                    attacker_id,
                    presentation_effects,
                );
                if !self.objects.get(&attacker_id).is_some_and(|attacker| {
                    std::sync::Weak::ptr_eq(
                        &attacker_birth,
                        &std::sync::Arc::downgrade(&attacker.display.visual_draw_identity_token),
                    )
                }) {
                    return Ok(None);
                }
                let paused = self.skirmish_ai_auto_engage_paused(attacker_id);
                let Some(attacker) = self.objects.get(&attacker_id) else {
                    return Ok(None);
                };
                self.classify_combat_attack(attacker, paused)
            }
        };
        match outcome {
            AdmissionOutcome::Skip => Ok(None),
            AdmissionOutcome::BaseDefense => {
                // Residual owns base-defense fire (nearest-in-range each shot).
                // Manual AttackObject is not required; structures never chase.
                self.try_base_defense_fire_with_effects(
                    attacker_id,
                    presentation_effects,
                )?;
                Ok(None)
            }
            AdmissionOutcome::SentryDrone => {
                self.try_sentry_drone_fire_with_effects(
                    attacker_id,
                    presentation_effects,
                )?;
                Ok(None)
            }
            AdmissionOutcome::Attack(goal) => Ok(Some(goal)),
        }
    }
}
