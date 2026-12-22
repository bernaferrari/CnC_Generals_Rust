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
                    self.surface_impact(at, 4., damage_type, damage, false);
                }
            }
            let context = DamageHitContext::new(self.objects.get(&shooter_id), None, damage_type)
                .with_damage_status(damage_status_type);
            let before = self
                .objects
                .get(&target_id)
                .map(|o| o.health.current)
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
                    self.combat_system.note_kill_for_on_die(
                        target_id,
                        before,
                        result.destroyed,
                        target.health.is_alive(),
                        target.status.on_die_started,
                    );
                }
                self.combat_system.queue_under_attack_if_dealt(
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
                        .map(|shooter| shooter.is_helix_transport)
                        .unwrap_or(false)
                {
                    #[cfg(test)] {
                    self.helix_minigun_residual_units_hit =
                        self.helix_minigun_residual_units_hit.saturating_add(1);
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
            self.apply_owned_area_damage_with_effects(event, effects, beam, Object::get_position)
        }
    }

    pub(super) fn apply_owned_area_damage_with_effects(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        beam: bool,
        position_at_contact: impl Fn(&Object) -> glam::Vec3,
    ) -> generals_sim::GameLogicResult<AppliedCombatDamage> {
        use crate::game_logic::combat::{AreaDamage, DamageEvent};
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
        let area = AreaDamage::new(event, self.objects.read()).expect("Area event");
        let candidates = area.candidates(self.objects.read(), position_at_contact);
        // Snapshot all paths before excavation or the first casualty. A shell
        // cannot shelter its own target, and every receiver sees the same wall.
        let air_cache = (self.motion_rules.enhanced() && !candidates.is_empty())
            .then(|| self.build_structure_air_cache());
        let exposures: Vec<_> = candidates.iter().map(|(id, _, _)| {
            self.objects.get(id).map_or(1., |victim| {
                self.blast_exposure_with_cache(
                    area.origin(),
                    *radius,
                    victim,
                    *shooter_id,
                    air_cache.as_ref(),
                )
            })
        }).collect();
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
            self.apply_terrain_tree_pressure(&area, reach, terrain);
        }
        let mut applied = AppliedCombatDamage::default();
        let mut reached: Vec<ObjectId> = candidates.iter().map(|c| c.0).collect();
        for ((victim_id, distance_squared, contact_pos), exposure) in candidates.into_iter().zip(exposures) {
            let Some(victim) = self.objects.get(&victim_id) else {
                continue;
            };
            if let Some(reach) = pressure
                && victim.is_kind_of(crate::game_logic::KindOf::Shrubbery)
                && !victim.is_kind_of(crate::game_logic::KindOf::Structure)
                && !victim.is_kind_of(crate::game_logic::KindOf::Vehicle)
                && victim.contained_by.is_none()
                && victim.is_alive()
                && (victim.topple_data.is_some()
                    || crate::game_logic::host_topple::is_topple_capable_template(
                        &victim.template_name,
                    ))
            {
                // A passive tree breaks at the roots instead of disappearing
                // on an HP kill. A second hit cannot reset an ongoing fall.
                if victim
                    .topple_data
                    .as_ref()
                    .is_none_or(|t| t.is_able_to_be_toppled())
                    && let Some(speed) = area.tree_load(
                        self,
                        contact_pos,
                        Some(victim_id),
                        &victim.physical_profile(self.ground_surface.as_ref(), self.frame),
                        distance_squared.sqrt(),
                        reach,
                    ).and_then(generals_sim::environment::landscape::hinge_speed)
                {
                    self.topple_away_from_with_effects(victim_id, area.origin(), speed, effects)?;
                }
                continue;
            }
            let Some((mut damage, mut shock)) = area.impact(
                victim_id,
                victim,
                distance_squared,
                contact_pos,
                &self.players,
                &self.team_factory,
                &self.templates,
            ) else {
                continue;
            };
            if exposure < 1. {
                damage *= exposure;
                shock = shock.map(|f| f * exposure);
            }
            let before = victim.health.current;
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
            if let Some(victim) = self.objects.get_mut(&victim_id) {
                if let Some(result) = &result {
                    self.combat_system.note_kill_for_on_die(
                        victim_id,
                        before,
                        result.destroyed,
                        victim.health.is_alive(),
                        victim.status.on_die_started,
                    );
                }
                if let Some(force) = shock {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.frame,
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
                self.combat_system.queue_under_attack_if_dealt(
                    victim_id,
                    *damage_type,
                    result.actual_damage_dealt,
                );
            }
        }
        if self.motion_rules.enhanced() {
            reached.sort_unstable();
            self.apply_near_miss_shock(event, &reached, effects);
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

    /// Enhanced: infantry just outside the authored reach of a shock-wave
    /// weapon still feel it. They take the original shock toss (stun, flail,
    /// get up) at a strength that fades to nothing at 1.75x the reach. No
    /// damage, and only for weapons that author a shock wave at all.
    fn apply_near_miss_shock(
        &mut self,
        event: &crate::game_logic::combat::DamageEvent,
        reached: &[ObjectId],
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        use crate::game_logic::combat::DamageEvent;
        let DamageEvent::Area {
            position,
            radius,
            secondary_radius,
            shock_wave_amount,
            shock_wave_radius,
            shooter_id,
            ..
        } = event
        else {
            return;
        };
        let Some((inner, ring)) = near_miss_ring(
            *radius,
            *secondary_radius,
            *shock_wave_amount,
            *shock_wave_radius,
        ) else {
            return;
        };
        let air_cache = self.motion_rules.enhanced().then(|| self.build_structure_air_cache());
        let mut shaken: Vec<(ObjectId, glam::Vec3)> = self
            .objects
            .read()
            .registered()
            .filter(|(id, o)| {
                o.is_alive()
                    && o.is_kind_of(crate::game_logic::KindOf::Infantry)
                    && o.contained_by.is_none()
                    && !o.status.airborne_target
                    && reached.binary_search(id).is_err()
            })
            .filter_map(|(id, o)| {
                let away = (o.get_position() - *position).with_y(0.);
                let d = away.length();
                (d >= inner && d < ring && d > 0.).then(|| {
                    let strength = *shock_wave_amount * 0.35 * (1. - (d - inner) / (ring - inner))
                        * self.blast_exposure_with_cache(
                            *position,
                            ring,
                            o,
                            *shooter_id,
                            air_cache.as_ref(),
                        );
                    // Object.cpp:1811-1822 shape: outward push plus equal lift.
                    let push = away / d * strength;
                    (*id, push.with_y(push.length()))
                })
            })
            .collect();
        shaken.sort_by_key(|(id, _)| *id);
        for (id, force) in shaken {
            if let Some(victim) = self.objects.get_mut(&id) {
                let _ = victim.apply_shock_wave_impulse_with_operation(
                    force,
                    self.frame,
                    &mut effects.reborrow_for_world(
                        &mut self.partition_manager,
                        &self.host_trigger_world,
                        &self.team_factory,
                    ),
                );
            }
        }
    }
}

/// Inner and outer distance of the Enhanced near-miss ring, or `None` when
/// the weapon authors no shock wave.
fn near_miss_ring(
    radius: f32,
    secondary: f32,
    amount: f32,
    shock_radius: f32,
) -> Option<(f32, f32)> {
    let inner = radius.max(secondary).max(shock_radius);
    (amount > 0. && shock_radius > 0. && inner > 0.).then_some((inner, inner * 1.75))
}
