//! GLA Angry Mob, SpawnBehavior aggregate, and member follow residual methods.
use super::*;

impl GameLogic {
    // -----------------------------------------------------------------------
    // GLA Angry Mob (nexus damages nearby enemies / SpawnBehavior members)
    // C++ SpawnBehavior: rapid-spawn SpawnNumber, replace on delay, last-member
    // death destroys nexus, computeAggregateStates MASKED.
    // Fail-closed: not full MobMemberSlavedUpdate / wander locomotor matrix.
    // -----------------------------------------------------------------------

    /// Host GLA Angry Mob residual registry (member expand + aggregate fire).
    pub fn angry_mobs(&self) -> &crate::game_logic::host_angry_mob::HostAngryMobRegistry {
        &self.special_ops.unit_abilities.angry_mobs
    }

    /// Bind an authored mob slave after canonical SpawnBehavior roster admission.
    pub(crate) fn on_canonical_spawn_child_created(
        &mut self,
        parent_id: ObjectId,
        child_id: ObjectId,
    ) {
        let is_mob_slave = self.objects.lookup(&child_id).is_some_and(|child| {
            self.objects.lookup(&parent_id).is_some_and(|parent| {
                parent.life.spawn_behavior.child_births().iter().any(|(id, birth)| {
                    *id == child_id && parent.spawn_behavior_child_birth_matches(*id, birth, child)
                })
            }) && child.get_template().draw.receiving_client_template.as_ref().is_some_and(|template| {
                template.behavior_modules().iter().any(|module| {
                    module.name.as_str().eq_ignore_ascii_case("MobMemberSlavedUpdate")
                })
            })
        });
        if !is_mob_slave {
            return;
        }
        if let Some(child) = self.objects.get_mut(&child_id) {
            child.squad.angry_mob_member = true;
            child.squad.angry_mob_nexus_id = Some(parent_id);
        }
        self.construct_mob_member_slaved_update_state(child_id);
        self.special_ops.unit_abilities.angry_mobs.record_member_spawned(1);
    }
    /// C++ SpawnBehavior::computeAggregateStates for an authored aggregate parent.
    pub(crate) fn compute_spawn_behavior_aggregate(&mut self, parent_id: ObjectId) {
        let epoch = self.view.visual_world_epoch;
        let Some((birth, children, parent_level, spawn_number)) = self.objects.lookup(&parent_id)
            .and_then(|parent| {
                let spec = Self::resolve_host_spawn_behavior_spec(parent)?;
                parent.life.spawn_behavior.schedule.aggregate_health.then(|| (
                    parent.display.visual_object_generation,
                    parent.life.spawn_behavior.child_births(),
                    parent.veterancy.experience.level,
                    spec.spawn_number,
                ))
            }) else { return; };
        let rank = crate::game_logic::host_unit_training::veterancy_rank;
        let mut sum_position = Vec3::ZERO;
        let mut sum_health = 0.0;
        let mut sum_max_health = 0.0;
        let mut count = 0u32;
        let mut self_tasking_count = 0u32;
        let mut somebody_is_selected = false;
        let mut somebody_is_not_selected = false;
        for (child_id, child_birth) in children.iter().copied() {
            if self.view.visual_world_epoch != epoch { return; }
            let Some(parent) = self.objects.lookup(&parent_id)
                .filter(|parent| parent.display.visual_object_generation == birth)
            else { return; };
            let Some(child) = self.objects.lookup(&child_id)
                .filter(|child| parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child))
            else { continue; };
            // C++ scans the first SlavedUpdate interface before the veterancy
            // propagation. Ordinary SlavedUpdate is never self-tasking; the
            // MobMemberSlavedUpdate runtime flag is the only true case.
            if child.squad.mob_member_self_tasking {
                self_tasking_count += 1;
            }
            let child_level = child.veterancy.experience.level;
            let target = if rank(child_level) > rank(parent_level) {
                Some((parent_id, child_level))
            } else if rank(child_level) < rank(parent_level) {
                Some((child_id, parent_level))
            } else {
                None
            };
            if let Some((id, level)) = target
                && let Err(error) = self.set_exact_veterancy_level_with_upgrade_callback(
                    id,
                    level,
                    &mut Default::default(),
                )
            {
                log::error!("{error}");
            }
            if self.view.visual_world_epoch != epoch { return; }
            let Some(parent) = self.objects.lookup(&parent_id)
                .filter(|parent| parent.display.visual_object_generation == birth)
            else { return; };
            let Some(child) = self.objects.lookup(&child_id)
                .filter(|child| parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child))
            else { continue; };
            sum_position += child.get_position();
            sum_health += child.active_body_ledger.health.current;
            sum_max_health += child.active_body_ledger.health.maximum;
            if child.status.selected {
                somebody_is_selected = true;
            } else {
                somebody_is_not_selected = true;
            }
            count += 1;
        }
        if self.view.visual_world_epoch != epoch { return; }
        let Some(parent) = self.objects.get_mut(&parent_id)
            .filter(|parent| parent.display.visual_object_generation == birth)
        else { return; };
        parent.life.spawn_behavior.schedule.self_tasking_spawn_count = self_tasking_count;
        let parent_selected = parent.status.selected;
        let _ = parent;

        // C++ selection propagation: when any live spawn is selected and
        // either the parent or another spawn is not, unselected spawns are
        // selected in m_spawnIDs order, followed by the parent. The direct UI
        // selection has no mass-selectable gate; the accompanying logical
        // selection does (GameLogic::selectObject with createNewSelection=false).
        if somebody_is_selected && (!parent_selected || somebody_is_not_selected) {
            let mut propagated = false;
            if somebody_is_not_selected {
                for (child_id, child_birth) in children.iter().copied() {
                    if self.view.visual_world_epoch != epoch { return; }
                    let valid_unselected = self
                        .objects
                        .lookup(&parent_id)
                        .zip(self.objects.lookup(&child_id))
                        .is_some_and(|(parent, child)| {
                            parent.display.visual_object_generation == birth
                                && parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child)
                                && !child.status.selected
                        });
                    if valid_unselected && self.admit_spawn_aggregate_drawable_selection(child_id) {
                        propagated = true;
                    }
                }
            }
            if self.view.visual_world_epoch != epoch { return; }
            let parent_needs_selection = self
                .objects
                .lookup(&parent_id)
                .is_some_and(|parent| parent.display.visual_object_generation == birth && !parent.status.selected);
            if parent_needs_selection && self.admit_spawn_aggregate_drawable_selection(parent_id) {
                propagated = true;
            }
            if propagated {
                let mut voice_ids = Vec::new();
                for (child_id, child_birth) in children.iter().copied() {
                    let valid_selected = self
                        .objects
                        .lookup(&parent_id)
                        .zip(self.objects.lookup(&child_id))
                        .is_some_and(|(parent, child)| {
                            parent.display.visual_object_generation == birth
                                && parent.spawn_behavior_child_birth_matches(child_id, &child_birth, child)
                                && child.status.selected
                        });
                    if valid_selected {
                        voice_ids.push(child_id);
                    }
                }
                if self.objects.lookup(&parent_id).is_some_and(|parent| {
                    parent.display.visual_object_generation == birth && parent.status.selected
                }) {
                    voice_ids.push(parent_id);
                }
                self.queue_create_selected_group_voice(&voice_ids);
            }
        }

        if self.view.visual_world_epoch != epoch { return; }
        let Some(parent) = self.objects.get_mut(&parent_id)
            .filter(|parent| parent.display.visual_object_generation == birth)
        else { return; };
        let offset = sum_position / count as f32 - parent.get_position();
        parent.display.appearance.health_box_offset = [offset.x, offset.y, offset.z];
        let percent = if count == 0 {
            0
        } else {
            let perfect_health = sum_max_health / count as f32 * spawn_number as f32;
            (100.0 * sum_health / perfect_health) as i32
        };
        parent.set_initial_health_percent(percent);
        // SpawnBehavior.cpp:996 uses Object::setStatus, not maskObject: this
        // sets the MASKED bit without the maskObject deselection side effect.
        parent.status.masked = true;
    }

    #[cfg(test)]
    /// MobMemberSlavedUpdate residual: members follow nexus position.
    pub fn update_angry_mob_member_follow(&mut self) {
        self.update_angry_mob_member_follow_with_effects(&mut Default::default())
    }

    pub(crate) fn update_angry_mob_member_follow_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        if let Err(error) = self.update_mob_member_slaved_updates_with_effects(effects) {
            log::error!("MobMemberSlavedUpdate failed: {error}");
        }
    }

    /// C++ `PartitionFilterLiveMapEnemies` / `findClosestEnemy`: ENEMIES only
    /// (`Object::getRelationship`). Missing owners fall back to leftover
    /// `is_angry_mob_hostile_team` (faction residual).
    fn angry_mob_relationship_enemies_from_maps(
        team_factory: &gamelogic::team::TeamFactoryHandle,
        players: &game_engine::common::fast_hash::FxHashMap<u32, crate::game_logic::Player>,
        objects: crate::game_logic::HostObjectRead<'_>,
        source_id: ObjectId,
        source_team: Team,
        target_id: ObjectId,
        target_team: Team,
    ) -> bool {
        use crate::game_logic::host_angry_mob::is_angry_mob_hostile_team;
        match (objects.lookup(&source_id), objects.lookup(&target_id)) {
            (Some(src), Some(tgt))
                if src.owner_player_id.is_some() && tgt.owner_player_id.is_some() =>
            {
                Self::object_relationship_from_owners(
                    team_factory,
                    players,
                    src.owner_player_id,
                    &src.identity.team_instance_name,
                    tgt.owner_player_id,
                    &tgt.identity.team_instance_name,
                ) == game_engine::common::game_common::Relationship::Enemies
            }
            _ => is_angry_mob_hostile_team(
                source_team == Team::Neutral,
                target_team == source_team,
                target_team == Team::Neutral,
            ),
        }
    }

    #[cfg(test)]
    pub fn update_angry_mobs(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_angry_mobs_with_effects(&mut Default::default())
    }

    pub(crate) fn update_angry_mobs_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_angry_mob::{ANGRY_MOB_FIRE_AUDIO, UPGRADE_GLA_ARM_THE_MOB};

        let frame = self.timing.frame;

        // Living residual nexus sources.
        let living: Vec<(ObjectId, Team, Vec3, u64)> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                if !obj.is_alive() || !obj.life.spawn_behavior.child_births().into_iter().any(|(child_id, birth)| {
                    self.objects.lookup(&child_id).is_some_and(|child| {
                        obj.spawn_behavior_child_birth_matches(child_id, &birth, child)
                            && child.squad.angry_mob_member
                            && child.squad.angry_mob_nexus_id == Some(*id)
                            && child.is_alive()
                    })
                }) {
                    return None;
                }
                if obj.unfinished_for_targeting() {
                    return None;
                }
                if obj.status.disabled.unmanned
                    || obj.status.disabled.hacked
                    || obj.status.disabled.emp
                    || obj.status.disabled.subdued
                {
                    return None;
                }
                Some((*id, obj.team, obj.get_position(), obj.display.visual_object_generation))
            })
            .collect();

        self.special_ops.unit_abilities.angry_mobs.sync_mobs(&living, frame);

        self.update_angry_mob_member_follow_with_effects(effects);

        if self.special_ops.unit_abilities.angry_mobs.active_count() == 0 {
            return Ok(());
        }

        // Candidates for residual aggregate fire.
        // C++ member weapons AntiAir=No (`Weapon.cpp:287` WEAPON_ANTI_GROUND).
        // Leftover `get_victim_anti_mask` already matches; live
        // `weapon_target_anti_mask` is the same exclusive mask. KindOf::Aircraft
        // is residual-air so jets without AIRBORNE_TARGET still miss.
        use crate::game_logic::host_angry_mob::angry_mob_possible_to_attack;
        let candidates: Vec<(ObjectId, Vec3, Team, bool, bool, bool, bool)> = self
            .objects
            .registered()
            .map(|(id, obj)| {
                let air_ok = angry_mob_possible_to_attack(
                    obj.is_kind_of(KindOf::Aircraft) || obj.identity.object_type == ObjectType::Aircraft,
                    obj.status.airborne_target,
                    obj.weapon_target_anti_mask(),
                );
                let combat_kind = air_ok
                    && (obj.is_kind_of(KindOf::Attackable)
                        || obj.is_kind_of(KindOf::Structure)
                        || obj.is_kind_of(KindOf::Infantry)
                        || obj.is_kind_of(KindOf::Vehicle)
                        || obj.identity.object_type == ObjectType::Building
                        || obj.identity.object_type == ObjectType::Infantry
                        || obj.identity.object_type == ObjectType::Vehicle);
                (
                    *id,
                    obj.get_position(),
                    obj.team,
                    obj.is_alive(),
                    combat_kind,
                    obj.status.under_construction,
                    crate::game_logic::host_angry_mob::angry_mob_skips_stealthed_undetected(
                        obj.status.stealthed,
                        obj.status.detected,
                        obj.status.disguised,
                    ),
                )
            })
            .collect();

        // ArmTheMob upgrade residual per team (any player on that team).
        let armed_teams: std::collections::HashSet<Team> = self
            .roster.players
            .values()
            .filter(|p| p.has_unlocked_upgrade(UPGRADE_GLA_ARM_THE_MOB))
            .map(|p| p.team)
            .collect();

        // C++ getNextMoodTarget → findClosestEnemy: player ENEMIES, not
        // faction Team. 2v2 GLA+China Allies skipped; FFA same-faction hits.
        let objects = self.objects.read();
        let players = &self.roster.players;
        let plans = self.special_ops.unit_abilities.angry_mobs.plan_due_ticks_with_enemies(
            frame,
            &candidates,
            |team| armed_teams.contains(&team),
            |mob_id, mob_team, tgt_id, tgt_team| {
                Self::angry_mob_relationship_enemies_from_maps(
                    &self.team_factory,
                    players,
                    objects,
                    mob_id,
                    mob_team,
                    tgt_id,
                    tgt_team,
                )
            },
            |mob_id| {
                let Some(parent) = objects.lookup(&mob_id) else { return Vec::new(); };
                parent.life.spawn_behavior.child_births().into_iter().filter_map(|(id, birth)| {
                    let child = objects.lookup(&id)?;
                    (parent.spawn_behavior_child_birth_matches(id, &birth, child)
                        && child.squad.angry_mob_member && child.is_alive()
                        && !child.status.destroyed && !child.status.effectively_dead)
                        .then(|| child.get_position())
                }).collect()
            },
        );

        for mut plan in plans {
            plan.hits.retain(|hit| {
                self.objects
                    .lookup(&hit.target_id)
                    .map(|o| o.is_alive() && !o.is_effectively_stealthed())
                    .unwrap_or(false)
            });
            let mut total_damage = 0.0_f32;
            let mut applications = 0_u32;
            let mut destroyed = 0_u32;
            let mut destroy_ids: Vec<(ObjectId, Team)> = Vec::new();
            let mut audio_pos: Option<Vec3> = None;

            // Rock/molotov lob residual toward primary hit target.
            if let Some(first) = plan.hits.first() {
                use crate::game_logic::host_angry_mob::angry_mob_projectile_kind_for_tick;
                let kind = angry_mob_projectile_kind_for_tick(frame);
                let from = self
                    .objects
                    .lookup(&plan.mob_id)
                    .map(|o| o.get_position())
                    .unwrap_or(Vec3::ZERO);
                let aim = self
                    .objects
                    .lookup(&first.target_id)
                    .map(|o| o.get_position())
                    .unwrap_or(from);
                let _ = self.spawn_angry_mob_projectile_with_effects(
                    plan.mob_id,
                    from,
                    aim,
                    Some(first.target_id),
                    kind,
                    effects,
                );
            }

            for hit in &plan.hits {
                if let Some(target) = self.objects.get_mut(&hit.target_id) {
                    if !target.is_alive() || target.is_effectively_stealthed() {
                        continue;
                    }
                    if audio_pos.is_none() {
                        audio_pos = Some(target.get_position());
                    }
                    let killed = {
                        let owned_victim_id = target.id;
                        let owned_damage_type = crate::game_logic::armor::damage_type_from_legacy_name(crate::game_logic::host_angry_mob::ANGRY_MOB_PISTOL_DAMAGE_TYPE);
                        self.apply_settled_damage_owned_with_effects(owned_victim_id, hit.damage, Some(plan.mob_id), owned_damage_type, crate::game_logic::armor::death_type_from_legacy_name(crate::game_logic::host_angry_mob::ANGRY_MOB_PISTOL_DEATH_TYPE), None, effects)
                    }?;
                    total_damage += hit.damage;
                    applications += 1;
                    if killed {
                        destroyed += 1;
                        destroy_ids.push((hit.target_id, plan.source_team));
                    }
                }
            }

            for (id, killer_team) in destroy_ids {
                let _ = self.mark_object_for_destruction_with_effects(id, Some(killer_team), effects);
            }

            let had_hits = applications > 0;
            self.special_ops.unit_abilities.angry_mobs.record_tick_complete(
                plan.mob_id,
                total_damage,
                applications,
                destroyed,
                frame,
                had_hits,
            );

            // Mark nexus as residual-attacking when it dealt damage (AI state residual).
            if had_hits {
                let first_target = plan.hits.first().map(|h| h.target_id);
                if let Some(mob) = self.objects.get_mut(&plan.mob_id) {
                    mob.set_status_attacking(true);
                    {
                        if let Some(tid) = first_target {
                            mob.targeting.target = Some(tid);
                        }
                        mob.set_ai_state(
                            AIState::Attacking,
                            self.timing.frame,
                            &mut crate::game_logic::ObjectAudio::queue(
                                &mut self.queued_audio_events,
                            ),
                        );
                    }
                }
                let muzzle = self
                    .objects
                    .lookup(&plan.mob_id)
                    .map(|m| m.get_position())
                    .unwrap_or(Vec3::ZERO);
                let impact = audio_pos.or(Some(muzzle));
                let _ = self.weapons.combat_particles.spawn_weapon_fire_fx(
                    muzzle,
                    impact,
                    frame,
                    plan.mob_id,
                    None,
                );
                self.queue_audio_event(
                    AudioEventRequest::new(ANGRY_MOB_FIRE_AUDIO)
                        .with_object(plan.mob_id)
                        .with_position(muzzle)
                        .with_priority(150),
                );
            }
        }
        Ok(())
    }
}
