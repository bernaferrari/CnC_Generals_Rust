//! Direct and area combat `DamageEvent` dispatch, shock impulses, tree
//! toppling, and Enhanced near-miss shock rings.
use super::*;

impl GameLogic {
    pub(super) fn apply_owned_combat_damage_with_effects(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        self.apply_delivered_damage(event, effects, false)
    }

    pub(super) fn apply_delivered_damage(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        beam: bool,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        use crate::game_logic::combat::DamageEvent;
        if let DamageEvent::Direct {
            target_id,
            damage,
            damage_type,
            death_type,
            shooter_id,
            damage_status_type,
            ..
        } = *event
        {
            if let Some(target) = self.objects.get(&target_id) {
                let at = target.get_position();
                if beam || crate::game_logic::atmosphere::thermal(damage_type) {
                    if !target.status.airborne_target
                        && !target.is_kind_of(crate::game_logic::KindOf::Projectile)
                    {
                        self.heat_surface(at, 4., damage, shooter_id);
                    }
                } else {
                    self.surface_impact(at, 4., damage_type, damage, false, self.claim_of(shooter_id));
                }
            }
            let context = DamageHitContext::new(self.objects.get(&shooter_id), None, damage_type)
                .with_damage_status(damage_status_type);
            let before = self
                .objects
                .get(&target_id)
                .map(|o| o.active_body_ledger.health.current)
                .unwrap_or(0.0);
            if let Some(result) = self.apply_owned_damage_with_effects(
                target_id,
                damage,
                (shooter_id.0 != generals_game_domain::primitives::INVALID_ID)
                    .then_some(shooter_id),
                damage_type,
                death_type,
                None,
                &context,
                effects,
            )? {
                // Preserve excluded special-body deferred death fallback. Ordinary
                // owned deaths have already set on_die_started and are never queued twice.
                if let Some(target) = self.objects.get(&target_id) {
                    self.weapons.combat_system.note_kill_for_on_die(
                        target_id,
                        before,
                        result.destroyed,
                        target.active_body_ledger.health.is_alive(),
                        target.status.death.started,
                    );
                }
                self.weapons.combat_system.queue_under_attack_if_dealt(
                    target_id,
                    damage_type,
                    result.actual_damage_dealt,
                );
                // Intended-only residual (PrimaryDamageRadius 0): count each
                // victim a Helix's Direct shot actually damaged, never asserted
                // at discharge time.
                if result.hp_lost > 0.0
                    && self
                        .objects
                        .get(&shooter_id)
                        .map(|shooter| shooter.transit.passengers.is_helix_transport)
                        .unwrap_or(false)
                {
                    #[cfg(test)] {
                    self.observations.combat.helix_minigun_units_hit =
                        self.observations.combat.helix_minigun_units_hit.saturating_add(1);
                    }
                }
                if result.destroyed {
                    log::debug!(
                        "Projectile destroyed object {} (damage: {:.1}, type: {:?})",
                        target_id,
                        damage,
                        damage_type
                    );
                }
                let mut applied = AppliedCombatDamage::default();
                applied.record(&result);
                Ok(applied)
            } else {
                Ok(AppliedCombatDamage::default())
            }
        } else {
            self.apply_owned_area_damage_with_effects(event, effects, beam, None)
        }
    }

    pub(super) fn apply_owned_area_damage_with_effects(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        beam: bool,
        contact: Option<(&crate::game_logic::game_logic::FrameTravel, f32)>,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        use crate::game_logic::combat::{AreaContact, AreaDamage, DamageEvent};
        let DamageEvent::Area {
            shooter_id,
            radius,
            secondary_radius,
            damage,
            secondary_damage,
            shock_wave_amount,
            shock_wave_radius,
            damage_type,
            death_type,
            shooter_owner_player_id,
            damage_status_type,
            ..
        } = event
        else {
            return Ok(AppliedCombatDamage::default());
        };
        // Weapon.cpp:1434 — mask from the live source (projectile controller
        // for moving detonations) before sourceID may become the launcher.
        let source_player_mask = shooter_owner_player_id
            .map(|pid| 1u32 << pid.min(31))
            .unwrap_or(0);
        let Some(area) = AreaDamage::new(event, self.objects.read()) else {
            return Ok(AppliedCombatDamage::default());
        };
        let contacts = area.contacts(self, contact);
        use crate::game_logic::combat::DamageType;
        // Preserve a Patriot's explosive payload. A beam with kinetic
        // armor tables has no projectile mass to throw up a second spray.
        let medium =
            if beam && matches!(damage_type, DamageType::ArmorPiercing | DamageType::Bullet) {
                DamageType::Laser
            } else {
                *damage_type
            };
        if beam && !crate::game_logic::atmosphere::thermal(medium) {
            self.heat_surface(area.origin(), *radius, *damage, *shooter_id);
        }
        let pressure = self.deliver_air_impact(
            area.origin(),
            radius.max(*secondary_radius),
            medium,
            damage.max(*secondary_damage),
            *shock_wave_amount,
            *shock_wave_radius,
            *shooter_id,
        );
        #[cfg(feature = "game_client")]
        if let Some(reach) = pressure
            && let Some(terrain) = effects
                .terrain
                .as_deref_mut()
                .and_then(|t| t.simulation_trees())
        {
            self.apply_terrain_tree_pressure(area.origin(), reach, terrain, |world, root, body, distance| {
                area.tree_load(world, root, None, body, distance, reach)
            });
        }
        let mut applied = AppliedCombatDamage::default();
        // A contaminated field hurts through the ground it taints. A second,
        // invisible circle of harm would make its visible edge a lie.
        if self.harms_through_ground(*damage_type, *shooter_id) {
            return Ok(applied);
        }
        for AreaContact {
            actor,
            distance_squared,
            position: contact_pos,
            exposure,
        } in contacts.hits
        {
            let victim_id = actor.id();
            let Some(victim) = self.objects.resolve(&actor) else {
                continue;
            };
            if let Some(reach) = pressure
                && victim.is_kind_of(crate::game_logic::KindOf::Shrubbery)
                && !victim.is_kind_of(crate::game_logic::KindOf::Structure)
                && !victim.is_kind_of(crate::game_logic::KindOf::Vehicle)
                && victim.transit.contained_by.is_none()
                && victim.is_alive()
                && (victim.display.collapse.topple_data.is_some()
                    || victim.plays(crate::game_logic::Role::Topples))
            {
                // A passive tree breaks at the roots instead of disappearing
                // on an HP kill. A second hit cannot reset an ongoing fall.
                if victim
                    .display.collapse.topple_data
                    .as_ref()
                    .is_none_or(|t| t.is_able_to_be_toppled())
                    && let Some(speed) = area.tree_load(
                        self,
                        contact_pos,
                        Some(victim_id),
                        &victim.physical_profile(self.battle.environment.ground_surface.as_ref(), self.timing.frame),
                        distance_squared.sqrt(),
                        reach,
                    ).and_then(generals_sim::environment::landscape::hinge_speed)
                {
                    self.topple_away_from_with_effects(victim_id, area.origin(), speed, effects)?;
                }
                continue;
            }
            let Some((mut damage, mut shock)) =
                area.impact(self, victim, distance_squared, contact_pos)
            else {
                continue;
            };
            if exposure < 1. {
                damage *= exposure;
                shock = shock.map(|f| f * exposure);
            }
            let before = victim.active_body_ledger.health.current;
            // Weapon.cpp:1470 attempts every admitted victim, including a
            // zero-damage hit. ActiveBody/Object decide whether that input has
            // no health effect while preserving DamageFX and object callbacks.
            let context = DamageHitContext::new(self.objects.get(shooter_id), None, *damage_type)
                .with_damage_status(*damage_status_type)
                .with_blast_offset(contact_pos - area.origin(), radius.max(*secondary_radius))
                .with_shock_wave_force(shock)
                .with_source_player_mask(source_player_mask);
            let result = self.apply_owned_damage_with_effects(
                victim_id,
                damage,
                (shooter_id.0 != generals_game_domain::primitives::INVALID_ID)
                    .then_some(*shooter_id),
                *damage_type,
                *death_type,
                None,
                &context,
                effects,
            )?;
            // C++ Object.cpp:1794–1860: body (including XP/onDie/FX), shock,
            // then under-attack accounting. No victim borrow crosses completion.
            if let Some(victim) = self.objects.resolve_mut(&actor) {
                if let Some(result) = &result {
                    self.weapons.combat_system.note_kill_for_on_die(
                        victim_id,
                        before,
                        result.destroyed,
                        victim.active_body_ledger.health.is_alive(),
                        victim.status.death.started,
                    );
                }
                if let Some(force) = shock {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.timing.frame,
                        &mut effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world,
                            &self.team_factory,
                        ),
                    );
                }
            }
            if let Some(result) = result {
                applied.record(&result);
                self.weapons.combat_system.queue_under_attack_if_dealt(
                    victim_id,
                    *damage_type,
                    result.actual_damage_dealt,
                );
            }
        }
        if self.rules.motion_rules.enhanced() {
            for (actor, force) in contacts.near_misses {
                if let Some(victim) = self.objects.resolve_mut(&actor)
                    && victim.is_alive()
                    && victim.transit.contained_by.is_none()
                    && !victim.status.airborne_target
                {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.timing.frame,
                        &mut effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world,
                            &self.team_factory,
                        ),
                    );
                }
            }
            if let Some(r) = pressure
                && r >= 18.
                && *damage >= 50.
            {
                let cut = r.min(70.) * (*damage / 240.).clamp(0.25, 1.);
                self.breach_banks(&[(area.origin(), cut)], effects);
            }
        }
        Ok(applied)
    }
}
