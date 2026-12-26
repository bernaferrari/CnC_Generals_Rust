//! Combat admission, specialty auto-fire delegation and reload readiness.
use super::*;

enum AdmissionOutcome {
    Skip,
    BaseDefense,
    SentryDrone,
    Input(CombatAttackInput),
}

impl GameLogic {
    #[cfg(test)]
    pub(super) fn prepare_combat_attack(
        &mut self,
        attacker_id: ObjectId,
    ) -> Option<CombatAttackInput> {
        self.prepare_combat_attack_with_effects(
            attacker_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("valid explicit standalone combat fixture")
    }

    fn classify_combat_attack(
        &self,
        attacker_id: ObjectId,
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
                    &attacker.template_name,
                    attacker.is_kind_of(KindOf::Structure),
                    attacker.is_kind_of(KindOf::FSBaseDefense),
                );
                if is_defense {
                    return AdmissionOutcome::BaseDefense;
                }
                // Strategy Center Bombardment turret: StrategyCenterGun auto-fire
                // only while Bombardment plan is active (C++ enableTurret residual).
                use crate::game_logic::host_strategy_center::{
                    HostBattlePlan, is_strategy_center_template,
                };
                if attacker.weapon.is_some()
                    && (attacker.plays(crate::game_logic::Role::StrategyCenter)
                        || attacker.is_kind_of(KindOf::FSStrategyCenter))
                {
                    // Player residual gate: active plan must be Bombardment.
                    let pid = self.player_id_for_team(attacker.team).unwrap_or(0);
                    if self.battle_plans.active_plan_for_player(pid)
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
            if attacker.target.is_none()
                && attacker.target_location.is_none()
                && attacker.weapon.is_some()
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
        // Neither object nor ground target: `update_combat_with_effects` maps
        // this combination to `CombatShotResult::NoShot` unconditionally, so
        // admission can skip without computing any rate of fire.
        if attacker.target.is_none() && attacker.target_location.is_none() {
            return AdmissionOutcome::Skip;
        }
        let current_time = self.frame as f32 * LOGIC_FRAME_TIMESTEP;

        // TARGET_FAERIE_FIRE is an attacker WeaponBonusCondition set by
        // FiringTracker after the first shot at a painted victim
        // (FiringTracker.cpp:66-81); the owned rates already carry it.
        // Rates are pure reads of the current bonuses; compute each slot lazily
        // the first time it is tested so single-slot units skip slots 1/2.
        let mut rate_cache: [Option<f32>; 3] = [None; 3];
        let mut ready = |slot: u8| {
            let index = usize::from(slot);
            let rate = rate_cache[index].get_or_insert_with(|| {
                self.receiving_weapon_bonus_fields_for_slot(attacker, slot).2
            });
            attacker.weapon_ready_vs_target_with_owned_rof(slot, self.frame, *rate)
        };
        let any_ready = if let Some(policy) = attacker.selected_weapon_choice() {
            if attacker.is_weapon_locked() {
                attacker.selected_weapon_slot().is_some_and(ready)
            } else if attacker.target_location.is_some() && attacker.target.is_none() {
                // WeaponSet.cpp:785-790 picks PRIMARY for an unlocked position shot.
                ready(0)
            } else {
                use game_engine::common::rts::action_manager::WeaponSlotType;
                (WeaponSlotType::Primary as u8..=WeaponSlotType::Tertiary as u8).any(|slot| {
                    policy.allows_automatic_choice(slot, attacker.last_command_source)
                        && ready(slot)
                })
            }
        } else {
            let secondary_explicit = attacker.active_weapon_slot == 1
                || (attacker.is_weapon_locked() && attacker.weapon_lock_slot == 1);
            let tertiary_explicit = attacker.active_weapon_slot == 2
                || (attacker.is_weapon_locked() && attacker.weapon_lock_slot == 2);
            ready(0)
                || ((secondary_explicit || attacker.thing().template.slot_allows_auto_choose(1))
                    && ready(1))
                || (tertiary_explicit && ready(2))
        };
        if !any_ready {
            return AdmissionOutcome::Skip;
        }
        let _ = attacker_id;
        AdmissionOutcome::Input(CombatAttackInput {
            attacker_id,
            current_time,
            attacker_team: attacker.team,
            target_id: attacker.target,
            target_location: attacker.target_location,
        })
    }

    pub(super) fn prepare_combat_attack_with_effects(
        &mut self,
        attacker_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<CombatAttackInput>> {
        enum GateOutcome {
            Skip,
            Ready(CombatAttackInput),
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
            if attacker.weapon.is_none()
                && attacker.secondary_weapon.is_none()
                && attacker.tertiary_weapon.is_none()
            {
                return Ok(None);
            }
            // HELD fixes position; actual container permission is checked
            // by its Contain interface below, independently of HELD.
            if attacker.status.weapons_jammed
                || attacker.status.under_construction
                || attacker.has_disabled_type_except_held()
            {
                return Ok(None);
            }
            // Nested AttackStateMachine residual owns aim/fire/approach for these units.
            if attacker.status.is_aiming_weapon
                || attacker.status.is_firing_weapon
                || !matches!(
                    attacker.attack_substate(),
                    crate::game_logic::AttackSubState::AimAtTarget
                )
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
            // Combat can run before an inactive host AI has cleared its attack
            // state. Apply the same controller-scoped pause at admission so an
            // already-targeted object cannot discharge during that interval.
            let owner_paused = match attacker.owner_player_id {
                None => false,
                Some(player_id) => {
                    if self.local_player_id == Some(player_id)
                        || self.is_host_ai_active(player_id)
                    {
                        false
                    } else {
                        self.players.contains_key(&player_id)
                    }
                }
            };
            if owner_paused {
                return Ok(None);
            }
            let is_ac = attacker.is_kind_of(KindOf::Aircraft)
                || attacker.object_type == ObjectType::Aircraft;
            let docked_sortie =
                ai_state == AIState::Docked && is_ac && attacker.target.is_some();
            if !docked_sortie
                && attacker.contained_by.is_some()
                && !self.passenger_allowed_to_fire(attacker_id)
            {
                return Ok(None);
            }
            if docked_sortie {
                GateOutcome::DockedSortie(std::sync::Arc::downgrade(
                    &attacker.visual_draw_identity_token,
                ))
            } else {
                let portable_rider = attacker.is_kind_of(KindOf::PortableStructure)
                    && attacker
                        .contained_by
                        .and_then(|id| self.objects.get(&id))
                        .is_some_and(|host| host.overlord_portable_occupant == Some(attacker_id));
                if ai_state == AIState::Docked || portable_rider {
                    GateOutcome::DockedPassenger
                } else if ai_state == AIState::Garrisoned {
                    GateOutcome::Garrisoned
                } else {
                    match self.classify_combat_attack(attacker_id, attacker, false) {
                        AdmissionOutcome::Skip => GateOutcome::Skip,
                        AdmissionOutcome::BaseDefense => GateOutcome::BaseDefense,
                        AdmissionOutcome::SentryDrone => GateOutcome::SentryDrone,
                        AdmissionOutcome::Input(input) => GateOutcome::Ready(input),
                    }
                }
            }
        };
        let outcome = match gate {
            GateOutcome::Skip => return Ok(None),
            GateOutcome::Ready(input) => return Ok(Some(input)),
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
                        &std::sync::Arc::downgrade(&attacker.visual_draw_identity_token),
                    )
                }) {
                    return Ok(None);
                }
                let paused = self.skirmish_ai_auto_engage_paused(attacker_id);
                let Some(attacker) = self.objects.get(&attacker_id) else {
                    return Ok(None);
                };
                self.classify_combat_attack(attacker_id, attacker, paused)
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
            AdmissionOutcome::Input(input) => Ok(Some(input)),
        }
    }
}
