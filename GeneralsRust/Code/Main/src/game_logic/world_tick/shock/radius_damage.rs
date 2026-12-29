//! Apply radius damage and shock in the receiving world's victim order.
use super::*;

// C++ Weapon.cpp uses source->getRelationship(victim) only for
// DOESNT_AFFECT_SIMILAR, then reverses the query for the radius mask.
fn receiving_shock_splash_source_to_victim_relationship(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    source_owner: Option<u32>,
    source_team_id: Option<u32>,
    source_team_instance: &str,
    source_is_defector: bool,
    victim: &crate::game_logic::object::Object,
) -> game_engine::common::game_common::Relationship {
    use game_engine::common::game_common::Relationship;

    if source_is_defector {
        Relationship::Neutral
    } else if victim.is_undetected_defector() {
        Relationship::Allies
    } else {
        GameLogic::object_relationship_from_identities(
            team_factory,
            players,
            source_owner,
            source_team_id,
            source_team_instance,
            victim.owner_player_id,
            victim.identity.team_instance_id,
            &victim.identity.team_instance_name,
        )
    }
}

fn receiving_shock_splash_victim_to_source_relationship(
    team_factory: &gamelogic::team::TeamFactoryHandle,
    players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
    source_owner: Option<u32>,
    source_team_id: Option<u32>,
    source_team_instance: &str,
    source_is_defector: bool,
    victim: &crate::game_logic::object::Object,
) -> game_engine::common::game_common::Relationship {
    use game_engine::common::game_common::Relationship;

    if victim.is_undetected_defector() {
        Relationship::Neutral
    } else if source_is_defector {
        Relationship::Allies
    } else {
        GameLogic::object_relationship_from_identities(
            team_factory,
            players,
            victim.owner_player_id,
            victim.identity.team_instance_id,
            &victim.identity.team_instance_name,
            source_owner,
            source_team_id,
            source_team_instance,
        )
    }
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
        filter_enclosing_hidden: bool,
        team_relationship_fallback: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<u32> {
        use game_engine::common::game_common::Relationship;
        use generals_sim::combat::damage_admission::{
            DamageHitWeaponFacts, DamageSourceFacts, RadiusVictimAdmission,
        };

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
        let (
            shooter_template,
            attacker_owner,
            attacker_team_id,
            attacker_team_instance,
            attacker_producer,
            attacker_is_defector,
        ) = self
            .objects
            .lookup(&attacker_id)
            .map(|a| {
                (
                    a.identity.template_name.clone(),
                    a.owner_player_id,
                    a.identity.team_instance_id,
                    a.identity.team_instance_name.clone(),
                    a.work.producer_id,
                    a.is_undetected_defector(),
                )
            })
            .unwrap_or_default();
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
        // Weapon.cpp:1283 iterateObjectsInRange — partition fastest-iterator
        // order, never HostObjectStore registration order. Distances freeze at
        // iterator creation; admission and pose are live at each victim's turn.
        let tunnel_held: std::collections::HashSet<u32> = if filter_enclosing_hidden {
            self.economy.infrastructure.tunnel_network
                .occupant_player_ids()
                .into_iter()
                .flat_map(|pid| self.economy.infrastructure.tunnel_network.contained_for_player(pid))
                .map(|id| id.0)
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        let ordered_ids =
            self.partition_manager
                .ids_in_radius_iterator_order(impact.x, impact.z, max_r, |_| true);
        let candidates: Vec<(ObjectId, f32)> = ordered_ids
            .into_iter()
            .filter_map(|raw| {
                let id = ObjectId(raw);
                if id == excluded_victim {
                    return None;
                }
                let obj = self.objects.lookup(&id)?;
                if !obj.is_alive() || obj.is_eject_invulnerable() {
                    return None;
                }
                if tunnel_held.contains(&id.0) {
                    return None;
                }
                // The enclosing-container test is frozen at candidate
                // collection, before any victim callback can change riders.
                if filter_enclosing_hidden
                    && obj.transit.contained_by.is_some_and(|container| {
                        self.objects.get_registered(&id).is_some()
                            && self
                                .objects
                                .lookup(&container)
                                .is_some_and(|container| container.is_enclosing_container_for(obj))
                    })
                {
                    return None;
                }
                let distance_squared =
                    crate::game_logic::combat::splash_distance_squared(impact, obj);
                (distance_squared < max_r * max_r).then_some((id, distance_squared))
            })
            .collect();

        let host_to_cpp = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let cpp_to_host = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        let mut hits = 0u32;
        for (id, distance_squared) in candidates {
            let (hit, shock, offset) = {
                let Some(obj) = self.objects.lookup(&id) else {
                    continue;
                };
                // Earlier victims may synchronously kill another snapshotted
                // candidate through onDie. Re-fetch instead of replaying that hit.
                if !obj.is_alive() || obj.is_eject_invulnerable() {
                    continue;
                }
                let victim_pos = obj.get_position();
                let source = self.objects.lookup(&attacker_id);
                let source_present = source.is_some();
                let (source_pos, source_x_axis) =
                    crate::game_logic::combat::splash_cone_source(source);
                let source_to_victim = || {
                    let relationship = receiving_shock_splash_source_to_victim_relationship(
                        &self.team_factory,
                        &self.roster.players,
                        attacker_owner,
                        attacker_team_id,
                        &attacker_team_instance,
                        attacker_is_defector,
                        obj,
                    );
                    if team_relationship_fallback
                        && attacker_owner.is_none()
                        && obj.owner_player_id.is_none()
                        && relationship == Relationship::Neutral
                    {
                        // C++ Team-only fallback when neither object has an owner.
                        if attacker_team == obj.team {
                            Relationship::Allies
                        } else if attacker_team != Team::Neutral && obj.team != Team::Neutral {
                            Relationship::Enemies
                        } else {
                            Relationship::Neutral
                        }
                    } else {
                        relationship
                    }
                };
                let victim_to_source = || {
                    let relationship = receiving_shock_splash_victim_to_source_relationship(
                        &self.team_factory,
                        &self.roster.players,
                        attacker_owner,
                        attacker_team_id,
                        &attacker_team_instance,
                        attacker_is_defector,
                        obj,
                    );
                    if team_relationship_fallback
                        && attacker_owner.is_none()
                        && obj.owner_player_id.is_none()
                        && relationship == Relationship::Neutral
                    {
                        // C++ Team-only fallback when neither object has an owner.
                        if obj.team == attacker_team {
                            Relationship::Allies
                        } else if obj.team != Team::Neutral {
                            Relationship::Enemies
                        } else {
                            Relationship::Neutral
                        }
                    } else {
                        relationship
                    }
                };
                // Weapon.cpp:1313-1376. Sim owns KILLS_SELF precedence,
                // self/producer, similar/airborne gates, relationship-mask order,
                // and the lazy fact order. The excluded direct victim never enters
                // this residual splash executor, so no candidate is primary here.
                let admission =
                    generals_sim::combat::damage_admission::evaluate_radius_victim_admission(
                        affects,
                        source_present,
                        attacker_id,
                        id,
                        false,
                        attacker_producer,
                        || {
                            crate::game_logic::weapon_bootstrap::receiving_splash_templates_equivalent(
                            &self.definitions.templates,
                            &shooter_template,
                            &obj.identity.template_name,
                        )
                        },
                        source_to_victim,
                        || obj.is_significantly_above_terrain(),
                        victim_to_source,
                    );
                let kills_self = match admission {
                    RadiusVictimAdmission::Admit => false,
                    RadiusVictimAdmission::KillSelf => true,
                    RadiusVictimAdmission::Skip => continue,
                };
                let source_position_cpp = source_pos.map(host_to_cpp);
                let source_x_axis_cpp = source_x_axis.map(host_to_cpp);
                // Weapon.cpp:1393-1408. The cone uses source and victim positions
                // live at this victim's turn.
                if !generals_sim::combat::damage_admission::radius_damage_cone_allows(
                    radius_damage_angle,
                    source_position_cpp,
                    source_x_axis_cpp,
                    host_to_cpp(victim_pos),
                ) {
                    continue;
                }
                let source_facts = if source_present {
                    source_position_cpp.map(|position| DamageSourceFacts {
                        position,
                        x_axis: source_x_axis_cpp.unwrap_or(Vec3::ZERO),
                        producer_id: attacker_producer,
                        controlling_player_mask: attacker_owner
                            .map(|pid| 1u32 << pid.min(31))
                            .unwrap_or(0),
                        projectile_launcher_id: None,
                    })
                } else {
                    None
                };
                // Weapon.cpp:1378-1468. Amount-band selection, KILLS_SELF,
                // shock-vector input construction, attribution, and mask inputs
                // are sim-owned. C++ attempts even a zero-damage victim hit.
                let hit = generals_sim::combat::damage_admission::build_damage_victim_hit(
                    id,
                    host_to_cpp(victim_pos),
                    distance_squared,
                    kills_self,
                    source_facts,
                    DamageHitWeaponFacts {
                        source_id: attacker_id,
                        primary_damage,
                        secondary_damage,
                        primary_radius,
                        shock_wave_amount,
                        shock_wave_radius,
                        shock_wave_taper_off,
                    },
                );
                let shock = generals_sim::combat::damage_admission::evaluate_shockwave_force(
                    hit.shock_wave_vector,
                    shock_wave_amount,
                    hit.shock_wave_radius,
                    hit.shock_wave_taper_off,
                )
                .map(cpp_to_host);
                (hit, shock, victim_pos - impact)
            };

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
            if let Some(force) = shock {
                if let Some(victim) = self.objects.get_mut(&id) {
                    let _ = victim.apply_shock_wave_impulse_with_operation(
                        force,
                        self.timing.frame,
                        &mut effects.reborrow_for_world(
                            &mut self.partition_manager,
                            &self.host_trigger_world, &self.team_factory,
                        ),
                    );
                }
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
            true,
            false,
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
                false,
                true,
                &mut Default::default(),
            )
        })
    }
}
