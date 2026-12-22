//! Projectile flight updates, object/swept-tunnel contacts, garrison-hit kills,
//! callback resolution, and detonation actor retirement.
use super::*;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;

#[derive(Clone, Copy)]
enum RetiredProjectileActor {
    Destroy,
    KeepAfterDeath,
}

impl GameLogic {
    #[cfg(test)]
    /// Host-only owner: CombatSystem remains installed through every callback.
    pub(in crate::game_logic) fn update_owned_projectile_impacts(
        &mut self,
        dt: f32,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.update_owned_projectile_impacts_with_effects(dt, &mut Default::default())
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn update_owned_projectile_impacts_with_effects(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        self.update_travel_contacts(dt, effects, &Default::default())
    }

    pub(in crate::game_logic) fn update_travel_contacts(
        &mut self,
        dt: f32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        travel: &super::super::super::world_tick::FrameTravel,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        let ids = self.combat_system.projectile_update_ids();
        let limit = self.combat_system.historic_damage_limit();
        let mut retired = Vec::new();
        let mut error = None;
        for id in ids {
            let birth = self
                .combat_system
                .get_projectiles()
                .get(&id)
                .and_then(|shot| shot.projectile_actor_birth);
            let (retirement, result) = self.resolve_owned_projectile_callback(
                id,
                crate::game_logic::combat::ProjectileCallback::Update(dt),
                limit,
                effects,
                travel,
            );
            if let Some(actor) = retirement {
                retired.push((id, birth, actor));
            }
            if let Err(callback_error) = result {
                error = Some(callback_error);
                break;
            }
        }
        // Terminal effects can already have run when a callback fails. Finish
        // retirement at the batch boundary so a retry cannot replay them.
        // A callback can replace an ID, so retire only the selected incarnation.
        for &(id, birth, actor) in &retired {
            if let Err(destroy_error) =
                self.finish_owned_projectile_retirement(id, birth, actor, effects)
            {
                error.get_or_insert(destroy_error);
            }
        }
        if let Some(error) = error {
            return Err(error);
        }
        Ok(retired.into_iter().map(|(id, _, _)| id).collect())
    }

    fn finish_owned_projectile_retirement(
        &mut self,
        id: ObjectId,
        birth: Option<(u64, u64)>,
        retirement: RetiredProjectileActor,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if self.combat_system.retire_projectile_incarnation(id, birth)
            && matches!(retirement, RetiredProjectileActor::Destroy)
            && let Some((generation, epoch)) = birth
            && self.spawn_identity_matches(id, generation, epoch)
        {
            self.destroy_object_with_effects(id, effects)?;
        }
        Ok(())
    }

    fn projectile_has_physics(&self, shot: &generals_sim::combat::projectile::Projectile) -> bool {
        shot.missile_motion.is_some()
            || self
                .projectile_definitions
                .get(&shot.projectile_object_name)
                .is_some_and(|profile| {
                    profile
                        .behaviors
                        .iter()
                        .any(|module| module.physics.is_some())
                })
    }

    /// PhysicsUpdate.cpp:1141–1149 gives the projectile its contact before bounce.
    pub(in crate::game_logic) fn try_owned_projectile_contact(
        &mut self,
        projectile: ObjectId,
        other: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        let Some(shot) = self.combat_system.get_projectiles().get(&projectile) else {
            return Ok(false);
        };
        let Some(birth) = shot.projectile_actor_birth else {
            return Ok(false);
        };
        if !self.spawn_identity_matches(projectile, birth.0, birth.1) {
            return Ok(false);
        }
        let objects = self.objects.read();
        let actor = objects
            .lookup(&projectile)
            .expect("validated projectile actor");
        if self.motion_rules.enhanced()
            && !objects
                .lookup(&other)
                .is_some_and(|target| self.projectile_pair(actor, target))
        {
            return Ok(false);
        }
        // Object::onCollide reaches the flight through its PhysicsBehavior.
        let has_physics = self.projectile_has_physics(shot);
        if !has_physics
            || actor.status.no_collisions
            || !crate::game_logic::combat::accepts_owned_projectile_contact(
                shot,
                objects
                    .with_players(&self.players)
                    .with_team_factory(&self.team_factory),
                other,
                self.frame,
            )
        {
            return Ok(true);
        }
        let dumb = shot.is_dumb_flight();
        let (retired, result) = self.resolve_owned_projectile_callback(
            projectile,
            crate::game_logic::combat::ProjectileCallback::ObjectContact {
                target: other,
                pose: actor.get_position(),
                fraction: 1.,
            },
            self.combat_system.historic_damage_limit(),
            effects,
            &Default::default(),
        );
        if let Some(retirement) = retired {
            if dumb && self.spawn_identity_matches(projectile, birth.0, birth.1) {
                self.objects
                    .get_mut(&projectile)
                    .expect("validated projectile actor")
                    .status
                    .no_collisions = true;
            }
            let cleanup = self.finish_owned_projectile_retirement(
                projectile,
                Some(birth),
                retirement,
                effects,
            );
            result.and(cleanup)?;
        } else {
            result?;
        }
        Ok(true)
    }

    /// Leave endpoint overlaps to the ordinary partition callback. Sweep
    /// intervening space using the same hulls and tick as moving units.
    fn find_registered_projectile_swept_tunnel_contact(
        &self,
        id: ObjectId,
        travel: &super::super::super::world_tick::FrameTravel,
    ) -> Option<(f32, ObjectId, glam::Vec3)> {
        let shot = self.combat_system.get_projectiles().get(&id)?;
        let birth = shot.projectile_actor_birth?;
        if !self.spawn_identity_matches(id, birth.0, birth.1)
            || !shot.is_warhead_armed()
            || shot.missile_drawable_hidden()
        {
            return None;
        }
        let prev = shot.previous_position?;
        let curr = shot.position;
        let actor = self.objects.lookup(&id)?;
        if actor.status.no_collisions || actor.is_kind_of(KindOf::NoCollide) {
            return None;
        }
        if !self.projectile_has_physics(shot) {
            return None;
        }

        let (geom_a, angle_a) = super::super::super::world_tick::host_object_collide_geom(actor);
        let pad = geom_a.get_bounding_circle_radius().max(1.) + 16. + travel.reach;
        let reach = glam::Vec3::splat(pad);
        let lo = prev.min(curr) - reach;
        let hi = prev.max(curr) + reach;
        let objects_view = self
            .objects
            .read()
            .with_players(&self.players)
            .with_team_factory(&self.team_factory);
        let mut best: Option<(f32, ObjectId, glam::Vec3)> = None;

        self.partition_manager
            .visit_distinct_sweep_candidates(lo, hi, |raw_id| {
                let other_id = ObjectId(raw_id);
                if other_id == id || other_id == shot.shooter_id {
                    return;
                }
                let Some(other) = self.objects.lookup(&other_id) else {
                    return;
                };
                if !self.projectile_pair(actor, other) {
                    return;
                }
                let Some(t) = travel.crossing(actor, prev, curr, other) else {
                    return;
                };
                // Let normal PartitionManager handle contacts that already overlap at `curr`.
                if super::super::super::world_tick::host_geom_collides_at_pos(
                    curr, geom_a, angle_a, other,
                )
                .is_some()
                {
                    return;
                }
                if !crate::game_logic::combat::accepts_owned_projectile_contact(
                    shot,
                    objects_view,
                    other_id,
                    self.frame,
                ) {
                    return;
                }
                if best.is_none_or(|(time, old, _)| {
                    t < time - 1e-5 || ((t - time).abs() <= 1e-5 && other_id.0 < old.0)
                }) {
                    best = Some((t, other_id, prev.lerp(curr, t)));
                }
            });

        best
    }

    /// C++ DumbProjectileBehavior.cpp:463-494 / MissileAIUpdate.cpp:321-350.
    /// Containment-order victims re-check `isEffectivelyDead`/kindof at their
    /// own iteration step, the launcher scores each kill before the victim
    /// enters the owned Object::kill pipeline (invalid source,
    /// UNRESISTABLE/NORMAL, max-health amount), then the building-center FX
    /// plays once numKilled > 0. DumbProjectileBehavior.cpp:488 records the
    /// academy stat through the projectile's controlling player;
    /// MissileAIUpdate.cpp:341-349 deliberately omits it. Retail does not eject
    /// the corpses here: GarrisonContain.cpp:885-917 sweeps effectively-dead
    /// occupants from the contain list in the building's own update.
    fn execute_garrison_hit_kill_plan_with_effects(
        &mut self,
        plan: &crate::game_logic::weapon_bootstrap::GarrisonHitKillPlan,
        projectile_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let launcher_present = self.objects.get(&plan.launcher_id).is_some();
        let mut num_killed = 0usize;
        for occupant_id in plan.occupants.iter().copied() {
            if num_killed >= plan.kill_count {
                break;
            }
            let eligible = self
                .objects
                .get(&occupant_id)
                .is_some_and(|occupant| plan.admits(occupant));
            if !eligible {
                continue;
            }
            // C++ lines 475-478/333-336: scoreTheKill immediately before
            // victim->kill() for each victim, only when the launcher object
            // still exists; kills proceed regardless.
            if launcher_present {
                self.score_the_kill_experience_with_effects_and_interpreter(
                    plan.launcher_id,
                    occupant_id,
                    None,
                    effects,
                )?;
            }
            self.apply_owned_kill_with_effects(
                occupant_id,
                crate::game_logic::combat::DamageType::Unresistable,
                crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                effects,
            )?;
            num_killed += 1;
        }
        if num_killed == 0 {
            return Ok(());
        }
        // C++ line 486/344: FXList::doFXObj at the building, not the grenade.
        if !plan.fx_name.is_empty() {
            self.dispatch_fx_list_at_host_object_with_effects(
                &plan.fx_name,
                plan.container_id,
                None,
                effects,
            );
        }
        if plan.dumb_flavor {
            // C++ line 488: getObject()->getControllingPlayer() — the projectile
            // object's controlling player. The actor carries the launcher team
            // captured at spawn; source_owner_player_id is the same fact for
            // fixture shots without a registered actor.
            let owner_pid = self
                .objects
                .get(&projectile_id)
                .and_then(|actor| actor.owner_player_id)
                .or_else(|| {
                    self.combat_system
                        .get_projectiles()
                        .get(&projectile_id)
                        .and_then(|shot| shot.source_owner_player_id)
                });
            if let Some(pid) = owner_pid
                && let Some(player) = self.players.get_mut(&pid)
            {
                player.academy_stats.record_cleared_garrisoned_building();
            }
        }
        Ok(())
    }

    /// Weapon.cpp:1504-1508 and 1797-1816 compute the detonation weapon's
    /// bonus from the projectile's live conditions OR the launcher conditions
    /// captured by its flight module at launch.
    fn apply_detonation_weapon_bonus(&mut self, id: ObjectId) {
        let projectile_bonus = self
            .combat_system
            .get_projectiles()
            .get(&id)
            .and_then(|shot| {
                let mask = shot.launcher_bonus_mask | shot.projectile_bonus_mask;
                if shot.computed_bonus_mask == Some(mask) {
                    return None;
                }
                let definition = self
                    .weapon_definitions
                    .as_ref()?
                    .get(&shot.historic_weapon_key.to_ascii_lowercase())?;
                // Launch/detonation capture already ORed the projectile and launcher
                // masks, so this is the composed Weapon.cpp:1800-1810 mask. The
                // remaining ordering decision (GameData set then weapon ExtraBonus)
                // belongs to sim at Weapon.cpp:1812-1816.
                let flags = generals_sim::weapon::WeaponBonusConditionFlags::from_bits(mask);
                let bonus = generals_sim::weapon::compute_weapon_bonus_from_composed_flags(
                    flags,
                    Some(&self.solo_weapon_bonus_set),
                    definition.extra_bonus.as_ref(),
                );
                Some((
                    mask,
                    definition.get_primary_damage(&bonus),
                    definition.get_secondary_damage(&bonus),
                    definition.get_primary_damage_radius(&bonus),
                    definition.get_secondary_damage_radius(&bonus),
                ))
            });
        if let Some((mask, primary, secondary, primary_radius, secondary_radius)) = projectile_bonus
            && let Some(shot) = self.combat_system.projectile_mut(id)
        {
            shot.damage = primary;
            shot.secondary_damage = secondary;
            shot.explosion_radius = primary_radius;
            shot.secondary_damage_radius = secondary_radius;
            shot.computed_bonus_mask = Some(mask);
        }
    }

    fn sync_projectile_actor_pose(
        &mut self,
        id: ObjectId,
        birth: Option<(u64, u64)>,
        self_damage_on_detonation: bool,
        projectile_is_dumb: bool,
        detonation_pose: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if !(self_damage_on_detonation || projectile_is_dumb) {
            return;
        }
        let Some((generation, epoch)) = birth else {
            return;
        };
        if !self.spawn_identity_matches(id, generation, epoch) {
            return;
        }
        if let Some(projectile) = self.combat_system.get_projectiles().get(&id) {
            let actor = self
                .objects
                .get_mut(&id)
                .expect("validated projectile birth");
            let position = detonation_pose.unwrap_or(projectile.position);
            if let Some(transform) = projectile.dumb_flight_transform(position) {
                if actor.get_transform_matrix() != transform {
                    actor.set_transform_matrix_with_partition_owner(
                        transform,
                        self.frame,
                        effects,
                        &mut self.partition_manager,
                    );
                }
            } else if actor.get_position() != position {
                actor.set_position_with_partition_owner(
                    position,
                    self.frame,
                    effects,
                    &mut self.partition_manager,
                );
            }
            if projectile_is_dumb {
                let layer = projectile.flight_runtime.layer;
                self.set_owned_pathfinder_layer(id, layer);
            }
        }
    }

    /// One callback without holding the projectile arena across Body or OCL.
    /// The retirement decision is final even if an effect fails.
    fn resolve_owned_projectile_callback(
        &mut self,
        id: ObjectId,
        callback: crate::game_logic::combat::ProjectileCallback,
        historic_damage_limit: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        travel: &super::super::super::world_tick::FrameTravel,
    ) -> (
        Option<RetiredProjectileActor>,
        generals_sim::GameLogicResult<()>,
    ) {
        let projectile = self.combat_system.get_projectiles().get(&id);
        let birth = projectile.and_then(|projectile| projectile.projectile_actor_birth);
        let detonate_calls_kill =
            projectile.is_some_and(|projectile| projectile.detonate_calls_kill());
        let projectile_is_dumb = projectile.is_some_and(|p| p.missile_motion.is_none());
        let missile_calls_on_die =
            projectile.is_some_and(|p| p.missile_motion.is_some() && p.die_on_detonate);
        let self_damage_on_detonation = detonate_calls_kill || missile_calls_on_die;
        // MissileAIUpdate.cpp:413-430 owns the KILL_SELF retirement choice in
        // the flight lifecycle, independent of launch kinematics. Main executes
        // only the resulting Object::kill/destroy effect.
        let kill_at_missile_retirement = projectile.is_some_and(|projectile| {
            matches!(
                projectile.missile_kill_self_retirement_action(),
                Some(
                    generals_sim::combat::projectile::MissileKillSelfRetirementAction::KillWithNormalDeath
                )
            )
        });
        if let Some(birth) = birth {
            if !self.spawn_identity_matches(id, birth.0, birth.1) {
                return (Some(RetiredProjectileActor::Destroy), Ok(()));
            }
            if detonate_calls_kill && self.objects[&id].status.effectively_dead {
                return (Some(RetiredProjectileActor::KeepAfterDeath), Ok(()));
            }
        }
        self.apply_detonation_weapon_bonus(id);
        #[cfg(feature = "game_client")]
        let player = self.local_player_id();
        let terrain = crate::game_logic::game_logic::FlightTerrainView {
            logical: Some(self.world_services.terrain().as_ref()),
            grid: &self.pathfinding_system.grid,
            terrain: self.terrain.as_ref(),
        };
        #[cfg(feature = "game_client")]
        let impact = {
            let shroud = self.world_services.shroud();
            let fx_operation_environment = self.observe_object_fx_environment();
            Self::with_object_fx_services(
                &mut self.session_view,
                &mut self.queued_audio_events,
                player,
                shroud,
                effects,
                &fx_operation_environment,
                self.world_services.terrain(),
                &self.pathfinding_system.grid,
                &self.logic_random,
                |view| {
                    self.combat_system
                        .prepare_projectile_impact_with_runtime_garrison_mode(
                            id,
                            callback,
                            &mut self.objects,
                            Some(&mut self.countermeasures),
                            self.frame,
                            Some(&terrain),
                            Some(&mut self.partition_manager),
                            &mut self.ownership_events,
                            historic_damage_limit,
                            self.receiving_object_definitions.as_ref(),
                            true,
                            self.motion_rules.enhanced().then_some(&self.atmosphere),
                            view,
                        )
                },
            )
        };
        #[cfg(not(feature = "game_client"))]
        let impact = self
            .combat_system
            .prepare_projectile_impact_with_runtime_garrison_mode(
                id,
                callback,
                &mut self.objects,
                Some(&mut self.countermeasures),
                self.frame,
                Some(&terrain),
                Some(&mut self.partition_manager),
                &mut self.ownership_events,
                historic_damage_limit,
                self.receiving_object_definitions.as_ref(),
                true,
                self.motion_rules.enhanced().then_some(&self.atmosphere),
                &mut (),
            );

        self.sync_projectile_actor_pose(
            id,
            birth,
            self_damage_on_detonation,
            projectile_is_dumb,
            impact.detonation_pose,
            effects,
        );
        if matches!(
            callback,
            crate::game_logic::combat::ProjectileCallback::Update(_)
        ) && impact.detonation_pose.is_none()
            && impact.retired.is_empty()
            && impact.garrison_hit_kill.is_none()
            && let Some((fraction, target, hit_pos)) =
                self.find_registered_projectile_swept_tunnel_contact(id, travel)
        {
            if let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                let actor = self
                    .objects
                    .get_mut(&id)
                    .expect("validated projectile birth");
                actor.set_position_with_partition_owner(
                    hit_pos,
                    self.frame,
                    effects,
                    &mut self.partition_manager,
                );
            }
            let (tunnel_retirement, tunnel_result) = self.resolve_owned_projectile_callback(
                id,
                crate::game_logic::combat::ProjectileCallback::ObjectContact {
                    target,
                    pose: hit_pos,
                    fraction,
                },
                historic_damage_limit,
                effects,
                travel,
            );
            if projectile_is_dumb
                && tunnel_retirement.is_some()
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                self.objects
                    .get_mut(&id)
                    .expect("validated projectile birth")
                    .status
                    .no_collisions = true;
            }
            return (tunnel_retirement, tunnel_result);
        }

        let mut retirement = impact
            .retired
            .contains(&id)
            .then_some(RetiredProjectileActor::Destroy);
        // Weapon::handleProjectileDetonation runs FX/OCL and Body damage first.
        // The flight behavior then submits DEATH_DETONATED to its own Body.
        let epoch = self.visual_world_epoch;
        let artillery = impact.detonation_pose.and_then(|position| {
            self.special_power_strikes
                .artillery_strike_for_projectile(id)
                .map(|strike| (strike, position))
        });
        // C++ DumbProjectileBehavior.cpp:463-494 / MissileAIUpdate.cpp:321-350:
        // victim scoreTheKill + kill() interleaved in containment order, then
        // the building-center FX, then (dumb only) the academy stat. This runs
        // in place of the normal detonation the plan already suppressed.
        let garrison_result = if let Some(plan) = &impact.garrison_hit_kill {
            self.execute_garrison_hit_kill_plan_with_effects(plan, id, effects)
        } else {
            Ok(())
        };
        let flushed = match garrison_result {
            Ok(()) => self.flush_projectile_impact_fx_with_effects(effects),
            Err(error) => Err(error),
        };
        let result = flushed.and_then(|()| {
            let mut artillery_damage = AppliedCombatDamage::default();
            for mut event in impact.damage {
                if artillery.is_some() {
                    // DeliverPayload calls projectileFireAtObjectOrPosition without
                    // setting launcher ID. The shell still supplies the radius source.
                    use crate::game_logic::combat::DamageEvent;
                    match &mut event {
                        DamageEvent::Direct { shooter_id, .. }
                        | DamageEvent::Area { shooter_id, .. } => {
                            *shooter_id = ObjectId(generals_game_domain::primitives::INVALID_ID);
                        }
                    }
                }
                // Damage and impulse must see the same instant as the collision.
                // Never rewind live objects or change callback/registration order.
                let applied = match (&event, callback) {
                    (
                        crate::game_logic::combat::DamageEvent::Area { .. },
                        crate::game_logic::combat::ProjectileCallback::ObjectContact {
                            fraction,
                            ..
                        },
                    ) if fraction < 1. => {
                        self.apply_owned_area_damage_with_effects(&event, effects, false, |o| {
                            travel.position_at(o, fraction)
                        })?
                    }
                    _ => self.apply_owned_combat_damage_with_effects(&event, effects)?,
                };
                if artillery.is_some() {
                    artillery_damage.damage += applied.damage;
                    artillery_damage.hits += applied.hits;
                    artillery_damage.destroyed += applied.destroyed;
                }
            }
            if let Some((strike, position)) = artillery {
                self.artillery_barrage_flight_reg.record_impact();
                self.special_power_strikes.record_impact_wave(
                    strike,
                    artillery_damage.damage,
                    artillery_damage.hits,
                    artillery_damage.destroyed,
                    1,
                    false,
                    &[position],
                );
            }
            if let Some(death) = impact.virtual_death {
                self.dispatch_virtual_projectile_death(death, epoch, effects)?;
            }
            if impact.detonation_pose.is_some()
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                if detonate_calls_kill {
                    retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                }
                self.apply_projectile_actor_detonation(
                    id,
                    (generation, epoch),
                    self_damage_on_detonation,
                    effects,
                )?;
                if !self.spawn_identity_matches(id, generation, epoch) {
                    retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                }
            }
            // MissileAIUpdate::doKillSelfState — an authored DetonateCallsKill
            // retirement chooses Object::kill (forced NORMAL death) instead of
            // destroy so the actor's Die modules own corpse/removal. This is
            // distinct from the detonation-time DEATH_DETONATED self-hit.
            if kill_at_missile_retirement
                && matches!(retirement, Some(RetiredProjectileActor::Destroy))
                && let Some((generation, epoch)) = birth
                && self.spawn_identity_matches(id, generation, epoch)
            {
                retirement = Some(RetiredProjectileActor::KeepAfterDeath);
                let maximum = self.objects[&id].health.maximum;
                self.apply_owned_damage_with_effects(
                    id,
                    maximum,
                    None,
                    crate::game_logic::combat::DamageType::Unresistable,
                    crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                    None,
                    &DamageHitContext::for_kill(),
                    effects,
                )?;
            }
            Ok(())
        });
        (retirement, result)
    }

    fn apply_projectile_actor_detonation(
        &mut self,
        id: ObjectId,
        birth: (u64, u64),
        self_damage: bool,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        use crate::game_logic::host_usa_pilot::HostDeathType;

        let result = if self_damage {
            let maximum = self.objects[&id].health.maximum;
            self.apply_owned_damage_with_effects(
                id,
                maximum,
                None,
                DamageType::Unresistable,
                HostDeathType::Detonated,
                None,
                &DamageHitContext::default(),
                effects,
            )
            .map(|_| ())
        } else {
            Ok(())
        };
        // MissileAIUpdate::detonate hides its Drawable even when the weapon
        // leaves the actor alive for the contrail during KILL_SELF.
        if self.spawn_identity_matches(id, birth.0, birth.1) {
            self.objects
                .get_mut(&id)
                .expect("receiving projectile birth")
                .set_drawable_hidden(true);
        }
        result
    }
}
