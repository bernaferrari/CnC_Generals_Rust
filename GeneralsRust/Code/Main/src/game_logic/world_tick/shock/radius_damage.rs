//! Apply radius damage and shock in the receiving world's victim order.
use super::*;

use crate::game_logic::combat::{Splash, SplashSource};
use generals_sim::combat::damage_admission::DamageHitWeaponFacts;

enum SplashMode {
    Instant,
    #[cfg(test)]
    Scatter,
}

impl GameLogic {
    #[cfg(test)]
    pub(crate) fn apply_shock_wave_at_impact(
        &mut self,
        impact: glam::Vec3,
        source_pos: glam::Vec3,
        search_radius: f32,
        rule: &generals_sim::weapon::WeaponDefinition,
        skip_id: Option<ObjectId>,
    ) -> u32 {
        use crate::game_logic::weapon_bootstrap::compute_shock_wave_force;

        let amount = rule.shock_wave_amount;
        let radius = rule.shock_wave_radius;
        let taper = rule.shock_wave_taper_off;
        if amount <= 0.0 || radius <= 0.0 || search_radius <= 0.0 {
            return 0;
        }
        let r2 = search_radius * search_radius;
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if skip_id == Some(*id) {
                    return None;
                }
                if !obj.is_alive() {
                    return None;
                }
                let p = obj.get_position();
                let dx = p.x - impact.x;
                let dz = p.z - impact.z;
                if dx * dx + dz * dz > r2 {
                    return None;
                }
                Some(*id)
            })
            .collect();
        let mut n = 0u32;
        for id in ids {
            let pos = match self.objects.lookup(&id) {
                Some(o) => o.get_position(),
                None => continue,
            };
            let Some(force) = compute_shock_wave_force(source_pos, pos, amount, radius, taper)
            else {
                continue;
            };
            if let Some(o) = self.objects.get_mut(&id) {
                if o.apply_shock_wave_impulse_with_operation(
                    force,
                    self.timing.frame,
                    &mut crate::game_logic::ScriptPresentationEffects::default()
                        .reborrow_for_world(&mut self.partition_manager, &self.host_trigger_world, &self.team_factory),
                ) {
                    n = n.saturating_add(1);
                }
            }
        }
        n
    }

    // Weapon.cpp:1283. Freeze enclosure, order and distances at iteration
    // start. Admission, pose and survival remain live at each actor's turn.
    fn splash_targets(
        &self,
        impact: Vec3,
        radius: f32,
        excluded: ObjectId,
        mode: SplashMode,
    ) -> Vec<(crate::game_logic::ActorHandle, f32)> {
        let filter_hidden = matches!(mode, SplashMode::Instant);
        let sheltered =
            filter_hidden.then(|| self.economy.infrastructure.tunnel_network.occupant_set());
        self.partition_manager
            .ids_in_radius_iterator_order(impact.x, impact.z, radius, |_| true)
            .into_iter()
            .filter_map(|raw| {
                let id = ObjectId(raw);
                let victim = self.objects.lookup(&id)?;
                if id == excluded || !victim.is_alive() || victim.is_eject_invulnerable() {
                    return None;
                }
                // A docking order can target a carrier before boarding.
                // Only actual containment shields the victim at impact.
                if let Some(occupants) = &sheltered
                    && (occupants.contains(&id)
                        || victim.transit.contained_by.is_some_and(|container| {
                            self.objects.get_registered(&id).is_some()
                                && self
                                    .objects
                                    .lookup(&container)
                                    .is_some_and(|c| c.is_enclosing_container_for(victim))
                        }))
                {
                    return None;
                }
                let distance = crate::game_logic::combat::splash_distance_squared(impact, victim);
                if !distance.is_finite() || distance >= radius * radius {
                    return None;
                }
                Some((self.objects.handle(id)?, distance))
            })
            .collect()
    }

    /// Execute residual radius splash victims with `dealDamageInternal`'s
    /// sim-owned victim admission, hit construction, cone, and shock force.
    /// Hosts retain partition enumeration, object lookup, Body/death execution,
    /// physics impulse execution, and presentation effects.
    fn execute_sim_admitted_radius_splash(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        excluded_victim: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        mode: SplashMode,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        let max_r = primary_radius.max(secondary_radius);
        if max_r <= 0.0 {
            if self.rules.motion_rules.enhanced()
                && let Some(rule) = native_rule
                && rule.shock_wave_amount > 0.
                && rule.shock_wave_radius > 0.
            {
                self.battle.environment.atmosphere.release_pressure(
                    impact,
                    attacker_id.0,
                    rule.shock_wave_radius,
                    rule.shock_wave_amount * 0.5,
                    false,
                );
            }
            return Ok(0);
        }
        let source = SplashSource::capture(self.objects.lookup(&attacker_id));
        let (shock_wave_amount, shock_wave_radius, shock_wave_taper_off) =
            native_rule.map_or((0.0, 0.0, 0.0), |rule| {
                (rule.shock_wave_amount, rule.shock_wave_radius, rule.shock_wave_taper_off)
            });
        let weapon_name = native_rule.map(|rule| rule.name.as_str());
        let radius_damage_angle = native_rule.map_or(std::f32::consts::PI, |rule| rule.radius_damage_angle);
        let affects = native_rule.map_or(generals_sim::weapon::WeaponAffectsMask::DEFAULT, |rule| rule.affects_mask.bits());
        let damage_type = native_rule.map_or(crate::game_logic::combat::DamageType::Explosive, |rule| {
            crate::game_logic::armor::map_store_damage_type(rule.damage_type)
        });
        let death_type = native_rule.map_or(crate::game_logic::host_usa_pilot::HostDeathType::Normal, |rule| {
            crate::game_logic::host_usa_pilot::HostDeathType::from_store(rule.death_type)
        });

        self.deliver_air_impact(
            impact,
            max_r,
            damage_type,
            primary_damage.max(secondary_damage),
            shock_wave_amount,
            shock_wave_radius,
            attacker_id,
        );
        if self.harms_through_ground(damage_type, attacker_id) {
            return Ok(0);
        }
        let splash = Splash {
            weapon: DamageHitWeaponFacts {
                source_id: attacker_id,
                primary_damage,
                secondary_damage,
                primary_radius,
                shock_wave_amount,
                shock_wave_radius,
                shock_wave_taper_off,
            },
            affects,
            angle: radius_damage_angle,
        };
        let fallback_team = match mode {
            SplashMode::Instant => None,
            #[cfg(test)]
            SplashMode::Scatter => Some(attacker_team),
        };
        let candidates = self.splash_targets(impact, max_r, excluded_victim, mode);
        let mut hits = 0u32;
        for (actor, distance_squared) in candidates {
            let id = actor.id();
            // An earlier onDie can remove or replace a later candidate.
            let Some(victim) = self.objects.resolve(&actor) else {
                continue;
            };
            if self.objects.lookup(&id).is_none() {
                continue;
            }
            if !victim.is_alive() || victim.is_eject_invulnerable() {
                continue;
            }
            let Some(impact_hit) =
                splash.instant_hit(self, &source, victim, distance_squared, fallback_team)
            else {
                continue;
            };
            let hit = impact_hit.plan;
            let shock = impact_hit.shock;
            let offset = victim.get_position() - impact;
            let context = crate::game_logic::object::DamageHitContext::new_selected(
                self.objects.lookup(&attacker_id),
                weapon_name,
                damage_type,
                native_rule,
            )
            .with_source_player_mask(hit.source_player_mask)
            .with_blast_offset(offset, max_r)
            .with_shock_wave_force(shock);
            // C++ Weapon::dealDamageInternal completes each attemptDamage:
            // body callbacks -> scoreTheKill -> onDie -> fresh-source FX.
            let result = self.apply_owned_damage_with_killer_team_with_effects(
                id,
                hit.amount,
                Some(hit.attributed_source_id),
                damage_type,
                death_type,
                None,
                &context,
                Some(attacker_team),
                effects,
            )?;
            if result.is_some() {
                hits = hits.saturating_add(1);
            }
            // Object.cpp:1794-1835: shock is post-Body for this victim, before
            // the next victim iteration. The host only executes the impulse.
            if let Some(force) = shock
                && let Some(victim) = self.objects.resolve_mut(&actor)
            {
                victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.timing.frame,
                        &mut effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world, &self.team_factory,
                        ),
                    );
            }
        }
        Ok(hits)
    }

    #[cfg(test)]
    pub(crate) fn apply_instant_hit_splash_at(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        intended_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.with_own_services_mut(|this| {
            this.apply_instant_hit_splash_at_with_effects(
                impact,
                primary_damage,
                secondary_damage,
                primary_radius,
                secondary_radius,
                attacker_id,
                attacker_team,
                intended_id,
                native_rule,
                &mut Default::default(),
            )
        })
    }

    pub(crate) fn apply_instant_hit_splash_at_with_effects(
        &mut self,
        impact: glam::Vec3,
        primary_damage: f32,
        secondary_damage: f32,
        primary_radius: f32,
        secondary_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        intended_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.execute_sim_admitted_radius_splash(
            impact,
            primary_damage,
            secondary_damage,
            primary_radius,
            secondary_radius,
            attacker_id,
            attacker_team,
            intended_id,
            native_rule,
            SplashMode::Instant,
            effects,
        )
    }

    #[cfg(test)]
    pub(crate) fn apply_scatter_miss_splash_at(
        &mut self,
        impact: glam::Vec3,
        weapon_damage: f32,
        splash_radius: f32,
        attacker_id: ObjectId,
        attacker_team: Team,
        skip_id: ObjectId,
        native_rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> generals_sim::GameLogicResult<u32> {
        self.with_own_services_mut(|this| {
            let (primary_radius, secondary_radius, secondary_damage) =
                native_rule.map_or((splash_radius, 0.0, 0.0), |rule| {
                    let (damage, _, _, _, radius) = this.objects.lookup(&attacker_id)
                        .map_or((1.0, 1.0, 1.0, 1.0, 1.0), |source| {
                            this.receiving_weapon_bonus_fields(source, Some(rule))
                        });
                    (
                        rule.primary_damage_radius * radius,
                        rule.secondary_damage_radius * radius,
                        rule.secondary_damage * damage,
                    )
                });
            this.execute_sim_admitted_radius_splash(
                impact,
                weapon_damage,
                secondary_damage,
                primary_radius,
                secondary_radius,
                attacker_id,
                attacker_team,
                skip_id,
                native_rule,
                SplashMode::Scatter,
                &mut Default::default(),
            )
        })
    }
}
