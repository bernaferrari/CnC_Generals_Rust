//! Accepted weapon shot materialization, laser beams, missile launches, and
//! due projectileless delayed-damage dispatch (`Weapon.cpp:397–405, 1010–1142, 1589–1604`).
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReceivingProjectileResolution {
    /// Empty/NONE or a name absent from the receiving ThingFactory catalog:
    /// Weapon.cpp:397-405 leaves m_projectileTmpl null and the ordinary
    /// projectileless branch runs.
    Projectileless,
    /// The first ProjectileUpdateInterface family is one this host materializes.
    Flight,
    /// The object template exists, but no behavior module supplies a
    /// ProjectileUpdateInterface; Weapon.cpp:1137-1142 places it at the target.
    PlaceAtDestination,
    /// The first C++ ProjectileUpdateInterface family has no receiving flight
    /// implementation here. This must fail closed instead of becoming a
    /// projectileless shot.
    Unsupported(crate::game_logic::projectile_definitions::ProjectileUpdateFamily),
}

#[derive(Default)]
struct MaterializedShot {
    damage: Option<crate::game_logic::combat::LiveProjectilelessDelayedDamage>,
    projectile: Option<ObjectId>,
}

impl GameLogic {
    #[cfg(test)]
    /// Complete one selected queued batch without detaching the CombatSystem.
    /// C++ ActiveBody.cpp:640–653 requires XP/onDie before fresh-source FX.
    /// Resolve only this accepted shot; earlier queued shots keep their phase.
    pub(in crate::game_logic) fn materialize_owned_passive_shot(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
    ) -> generals_sim::GameLogicResult<()> {
        self.materialize_owned_passive_shot_with_effects(pending, None, &mut Default::default())
    }

    pub(in crate::game_logic) fn materialize_owned_passive_shot_with_effects(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ready =
            self.materialize_owned_shot_with_effects(pending, accepted_rule, None, effects)?;
        self.update_projectile_weapon_bonus_upgrades(None);
        if let Some(shot) = ready.damage {
            let limit = self.weapons.combat_system.historic_damage_limit();
            self.deliver_projectileless_impact(&shot, limit, effects)?;
        }
        Ok(())
    }

    /// Prepare the accepted impact using the weapon fields frozen at fire time.
    fn deliver_projectileless_impact(
        &mut self,
        shot: &crate::game_logic::combat::LiveProjectilelessDelayedDamage,
        historic_limit: u32,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let events = self.weapons.combat_system.prepare_projectileless_delayed_shot(
            shot,
            self.objects.read(),
            self.timing.frame,
            historic_limit,
        );
        let p = &shot.pending;
        // LaserName and armor class are independent. A Crusader beam is
        // armor piercing. Use the accepted delivery, never the visual beam
        // object, its raised endpoint, or a later weapon selection.
        let beam = p.selected_weapon_is_laser;
        if events.is_empty() && beam && shot.damage_id.is_none() {
            self.heat_surface(shot.damage_pos, p.splash_radius, p.damage, p.shooter_id);
        }
        for event in events {
            self.apply_delivered_damage(&event, effects, beam)?;
        }
        Ok(())
    }

    /// Weapon.cpp:1010-1032: the authored LaserName beam is born before the
    /// same shot's Body damage, aimed at the already-resolved scatter aim.
    /// Non-projectile attached targets on the ground get the +10 raise.
    fn emit_accepted_weapon_laser(
        &mut self,
        shot: &crate::game_logic::combat::LiveProjectilelessDelayedDamage,
        target: Option<ObjectId>,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let rule = accepted_rule.or_else(|| {
            self.rules.combat_rules.weapon_definitions
                .as_ref()?
                .get(&shot.weapon_key().to_ascii_lowercase())
                .map(AsRef::as_ref)
        });
        let Some(rule) = rule.filter(|rule| rule.is_laser()) else {
            return;
        };
        let (name, bone) = (rule.laser_name.clone(), rule.laser_bone_name.clone());
        let (source, from, mut to) = shot.laser_endpoints();
        if target
            .and_then(|id| self.objects.lookup(&id))
            .is_some_and(|object| {
                !object.is_kind_of(crate::game_logic::KindOf::Projectile)
                    && !object.status.airborne_target
            })
        {
            to.y += 10.0;
        }
        self.weapons.weapon_fire.weapon_lasers.push(
            crate::game_logic::host_weapon_laser::WeaponLaserBeam::with_bone(
                name.clone(),
                bone,
                source,
                target,
                (from.x, from.y, from.z),
                (to.x, to.y, to.z),
                self.timing.frame,
            ),
        );
        let _ = self
            .spawn_weapon_laser_beam_object_with_effects(&name, source, target, from, to, effects);
    }

    /// Materialize the batch selected at the existing queue boundary. Shots
    /// accepted reentrantly remain queued for the next boundary.
    pub(in crate::game_logic) fn materialize_owned_queued_projectiles_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let pending = self.weapons.combat_system.take_pending_projectiles();
        for shot in pending {
            if let Some(immediate) = self
                .materialize_owned_shot_with_effects(shot, None, None, effects)?
                .damage
            {
                self.weapons.combat_system.defer_projectileless_shot(immediate);
            }
        }
        Ok(())
    }

    /// Resolve the projectile object name exactly as the receiving ThingFactory
    /// template would be inspected by Weapon.cpp:397-405 and 1118-1142. The
    /// supported flight profile is only payload data after that resolution; it
    /// is not evidence that the object template exists.
    fn receiving_projectile_resolution(
        &self,
        name: &str,
        has_flight_profile: bool,
    ) -> ReceivingProjectileResolution {
        use crate::game_logic::projectile_definitions::{
            ProjectileTemplateResolution, ProjectileUpdateFamily,
        };

        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return ReceivingProjectileResolution::Projectileless;
        }
        match self.rules.combat_rules.projectile_definitions.template_resolution(name) {
            ProjectileTemplateResolution::Absent => ReceivingProjectileResolution::Projectileless,
            ProjectileTemplateResolution::NoProjectileUpdateInterface => {
                ReceivingProjectileResolution::PlaceAtDestination
            }
            ProjectileTemplateResolution::ProjectileUpdate(family) => match family {
                ProjectileUpdateFamily::MissileAI | ProjectileUpdateFamily::DumbProjectile
                    if has_flight_profile =>
                {
                    ReceivingProjectileResolution::Flight
                }
                family => ReceivingProjectileResolution::Unsupported(family),
            },
        }
    }

    fn create_accepted_projectile_actor(
        &mut self,
        name: &str,
        team: Team,
        owner: Option<u32>,
        position: Vec3,
        team_id: Option<u32>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<(ObjectId, (u64, u64))> {
        match self
            .create_projectile_with_birth_checked(name, team, owner, position, team_id, effects)
        {
            Ok(Some(birth)) => Ok(birth),
            Ok(None) => Err(generals_sim::GameLogicError::Configuration(format!(
                "Could not create projectile {name}"
            ))),
            Err(error) => {
                if let Some((id, birth)) = error.committed
                    && self.spawn_identity_matches(id, birth.0, birth.1)
                {
                    self.destroy_object_with_effects(id, effects)?;
                }
                Err(error.error)
            }
        }
    }

    /// Weapon.cpp:1080-1088: producer binding precedes
    /// `Player::applyBattlePlanBonusesForObject(projectile)` and completion binding.
    fn bind_receiving_projectile_actor(
        &mut self,
        id: ObjectId,
        shooter_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let actor = self
            .objects
            .get_mut(&id)
            .expect("receiving projectile birth");
        actor.work.producer_id = Some(shooter_id);
        self.apply_battle_plan_bonuses_for_object(id);
        self.bind_weapon_projectile_completion(shooter_id, id, effects);
    }

    /// DeliverPayloadAIUpdate dispatches an existing payload template with a
    /// separate warhead. Ordinary Weapon fire FX, scatter, and barrels do not run.
    pub(in crate::game_logic) fn release_visible_missile(
        &mut self,
        mut shot: crate::game_logic::combat::PendingProjectile,
        payload_template: &str,
        inherited_velocity_per_frame: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(profile) = self.rules.combat_rules.projectile_definitions.get(payload_template) else {
            return Ok(None);
        };
        if !matches!(
            profile.flight,
            crate::game_logic::weapon_bootstrap::HostProjectileFlight::Missile(_)
        ) {
            return Ok(None);
        }
        shot.projectile_object_name = payload_template.to_owned();
        shot.projectile_lifecycle = Some(profile.lifecycle);
        shot.selected_weapon_is_laser = false;
        shot.stream_binding = None;
        shot.fire_fx_name.clear();
        shot.fire_ocl_name.clear();
        shot.scatter_radius = 0.0;
        Ok(self
            .materialize_owned_shot_with_effects(shot, None, inherited_velocity_per_frame, effects)?
            .projectile)
    }

    fn materialize_owned_shot_with_effects(
        &mut self,
        pending: crate::game_logic::combat::PendingProjectile,
        accepted_rule: Option<&generals_sim::weapon::WeaponDefinition>,
        inherited_velocity_per_frame: Option<Vec3>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<MaterializedShot> {
        use crate::game_logic::combat::{MaterializedWeaponShot, ProjectilePlacement};
        use crate::game_logic::weapon_bootstrap::HostProjectileFlight;

        let projectile_name = pending.projectile_object_name.clone();
        let profile = self.rules.combat_rules.projectile_definitions.get(&projectile_name);
        let resolution = self.receiving_projectile_resolution(&projectile_name, profile.is_some());
        if let ReceivingProjectileResolution::Unsupported(family) = resolution {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Projectile template '{projectile_name}' uses unsupported ProjectileUpdateInterface '{}' (C++ Weapon.cpp:1118-1135); receiving port boundary",
                family.class_name(),
            )));
        }
        let missile = profile
            .is_some_and(|profile| matches!(profile.flight, HostProjectileFlight::Missile(_)));
        let at_destination = matches!(
            resolution,
            ReceivingProjectileResolution::PlaceAtDestination
        );
        let profile_lifecycle = profile.map(|profile| profile.lifecycle);
        if !missile
            && matches!(
                pending.projectile_lifecycle,
                Some(crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::Missile { .. })
            )
        {
            return Err(generals_sim::GameLogicError::Configuration(format!(
                "Missile {projectile_name} has no receiving flight profile"
            )));
        }
        let source = pending.source_context;
        let source_object = self.objects.get(&pending.shooter_id);
        let team = source
            .map(|context| context.source_team)
            .or_else(|| source_object.map(|object| object.team))
            .unwrap_or(crate::game_logic::Team::Neutral);
        let owner = match source {
            Some(context) => context.source_owner_player_id,
            None => source_object.and_then(|object| object.owner_player_id),
        };
        let transform = source
            .and_then(|context| context.launch_transform)
            .or_else(|| {
                source_object.map(|object| {
                    let mut matrix = object.get_transform_matrix();
                    matrix.w_axis = pending.shooter_pos.extend(1.0);
                    matrix
                })
            });
        let velocity = source
            .map(|context| context.source_velocity)
            .or_else(|| source_object.map(|object| object.movement.velocity))
            .unwrap_or_default();
        let position = transform.map_or(pending.shooter_pos, |matrix| matrix.w_axis.truncate());
        // Weapon fire effects are emitted by the shared materializer even
        // when no aim remains. Do not run newObject/onCreate until the same
        // live-target-or-captured-position test can produce an aim.
        let has_aim = pending.target_pos.is_some()
            || pending
                .target_id
                .is_some_and(|id| self.objects.lookup(&id).is_some());
        let detonate_calls_kill = pending
            .projectile_lifecycle
            .or(profile_lifecycle)
            .is_some_and(
                crate::game_logic::weapon_bootstrap::HostProjectileLifecycle::detonate_calls_kill,
            );
        let authored_flight = profile.is_some();
        let shooter_id = pending.shooter_id;
        let birth = if (authored_flight || detonate_calls_kill) && has_aim {
            if missile && transform.is_none() {
                return Err(generals_sim::GameLogicError::Configuration(format!(
                    "Missile {projectile_name} has no launch transform"
                )));
            }
            Some(self.create_accepted_projectile_actor(
                &projectile_name,
                team,
                owner,
                position,
                source.and_then(|context| context.projectile_team_id),
                effects,
            )?)
        } else {
            None
        };
        let placement = if at_destination {
            ProjectilePlacement::AtDestination
        } else if let Some((id, _)) = birth {
            ProjectilePlacement::ReceivingFlight(id)
        } else {
            ProjectilePlacement::StandaloneFlight
        };
        let accepted = crate::game_logic::combat::materialize_accepted_projectile(
            &mut self.weapons.combat_system,
            self.objects.read(),
            Some(&mut self.special_ops.countermeasures),
            self.timing.frame,
            pending,
            self.rules.combat_rules.projectile_definitions.get(&projectile_name),
            self.rules.combat_rules.projectile_definitions.geometry(&projectile_name),
            Some(&self.partition_manager),
            &mut self.roster.object_ids,
            placement,
            &self.timing.logic_random,
            Some(self.services.world_services.terrain()),
        );
        let ready = match accepted {
            Some(MaterializedWeaponShot::ImmediateDamage(damage)) => Some(damage),
            Some(MaterializedWeaponShot::Laser { damage, target }) => {
                // Weapon.cpp:1010-1032 births the beam before Body damage.
                self.emit_accepted_weapon_laser(&damage, target, accepted_rule, effects);
                Some(damage)
            }
            Some(MaterializedWeaponShot::PlaceProjectile(at)) => {
                let (id, birth) = self.create_accepted_projectile_actor(
                    &projectile_name,
                    team,
                    owner,
                    Vec3::ZERO,
                    source.and_then(|context| context.projectile_team_id),
                    effects,
                )?;
                if self.spawn_identity_matches(id, birth.0, birth.1) {
                    self.bind_receiving_projectile_actor(id, shooter_id, effects);
                    let actor = self
                        .objects
                        .get_mut(&id)
                        .expect("receiving projectile birth");
                    actor.set_position_with_partition_owner(
                        at,
                        self.timing.frame,
                        effects,
                        &mut self.partition_manager,
                    );
                }
                return Ok(MaterializedShot::default());
            }
            None => None,
        };
        if let Some((id, birth)) = birth {
            let valid = self.spawn_identity_matches(id, birth.0, birth.1);
            if valid {
                // Weapon.cpp:1080-1081 — producer binds at fire time, before
                // the launch pose and flight callbacks.
                self.bind_receiving_projectile_actor(id, shooter_id, effects);
            }
            if !missile
                && valid
                && let Some(projectile) = self.weapons.combat_system.projectile_mut(id)
            {
                projectile.projectile_actor_birth = Some(birth);
                let actor = self
                    .objects
                    .get_mut(&id)
                    .expect("receiving projectile birth");
                actor.set_experience_sink(Some(shooter_id));
                if let Some(pose) = transform {
                    actor.set_transform_matrix_with_partition_owner(
                        pose,
                        self.timing.frame,
                        effects,
                        &mut self.partition_manager,
                    );
                }
                return Ok(MaterializedShot {
                    damage: ready,
                    projectile: Some(id),
                });
            }
            let motion = if missile && valid {
                match (
                    self.rules.combat_rules.projectile_definitions.get(&projectile_name),
                    transform,
                    self.weapons.combat_system.get_projectiles().get(&id),
                    self.objects.get_mut(&id),
                ) {
                    (Some(profile), Some(transform), Some(projectile), Some(actor)) => {
                        let launch_target = projectile.flight_runtime.original_target_pos;
                        let transform = if self.rules.motion_rules.enhanced() {
                            crate::game_logic::gunnery::scatter_launch(transform, launch_target, id.0 as u32)
                        } else { transform };
                        crate::game_logic::combat::launch_missile_motion(
                            actor,
                            profile,
                            transform,
                            velocity,
                            inherited_velocity_per_frame,
                            launch_target,
                            projectile.speed,
                            self.timing.frame,
                        )
                        .map(|launched| {
                            if self.rules.motion_rules.enhanced() {
                                crate::game_logic::gunnery::sharpen_seeker(actor);
                            }
                            // MissileAIUpdate.cpp:228-245 applies the motive
                            // force before installing the computed launch
                            // transform. The force direction is already fixed
                            // in the sim launch plan, so this ordering is
                            // observational rather than input-dependent.
                            actor.set_transform_matrix_with_partition_owner(
                                launched.pose,
                                self.timing.frame,
                                effects,
                                &mut self.partition_manager,
                            );
                            (launched.motion, launched.position, launched.velocity)
                        })
                    }
                    _ => None,
                }
            } else {
                None
            };
            if let Some((motion, position, velocity)) = motion {
                if let Some(projectile) = self.weapons.combat_system.projectile_mut(id) {
                    projectile.position = position;
                    projectile.velocity = velocity;
                    projectile.missile_motion = Some(motion);
                    projectile.projectile_actor_birth = Some(birth);
                    return Ok(MaterializedShot {
                        damage: ready,
                        projectile: Some(id),
                    });
                }
            } else {
                let had_projectile = self.weapons.combat_system.remove_projectile(id);
                if self.spawn_identity_matches(id, birth.0, birth.1) {
                    self.destroy_object_with_effects(id, effects)?;
                }
                if had_projectile || !valid {
                    return Err(generals_sim::GameLogicError::Configuration(format!(
                        "Could not launch projectile {projectile_name}"
                    )));
                }
            }
        }
        Ok(MaterializedShot {
            damage: ready,
            projectile: None,
        })
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn apply_owned_projectileless_delayed_damage(
        &mut self,
    ) -> generals_sim::GameLogicResult<()> {
        self.apply_owned_projectileless_delayed_damage_with_effects(&mut Default::default())
    }

    pub(in crate::game_logic) fn apply_owned_projectileless_delayed_damage_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Weapon.cpp:1589-1604 — the original walks m_weaponDDI by iterator,
        // erasing each due entry only after dealDamageInternal returns. A
        // Body callback (e.g. TransitionDamageFX firing a retaliation weapon)
        // appends to the same installed queue and is still visited by this
        // walk. Entries remaining after an error also stay queued rather
        // than being discarded with an eagerly extracted batch.
        let limit = self.weapons.combat_system.historic_damage_limit();
        let mut cursor = 0;
        while let Some(shot) = self
            .weapons.combat_system
            .take_due_projectileless_shot(self.timing.frame, &mut cursor)
        {
            self.deliver_projectileless_impact(&shot, limit, effects)?;
        }
        Ok(())
    }
}
