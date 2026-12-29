//! Crate creation on death, AI crate notification, pickup behaviors, and script name transfer.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl GameLogic {
    pub fn transfer_script_object_name(&mut self, from_id: ObjectId, to_id: ObjectId) -> bool {
        let Some(name) = self.objects.get(&from_id).map(|object| object.identity.name.clone()) else {
            return false;
        };
        self.transfer_receiving_script_name(&name, to_id)
    }
    pub fn execute_shroud_crate_behavior(&mut self, picker_id: ObjectId) -> bool {
        // C++ ShroudCrateCollide: other->getControllingPlayer()->getPlayerIndex().
        // getControllingPlayer() always exists for a live game object; the host
        // resolves it via owner id or the faction's unique active player.
        let Some(player_id) = self
            .objects
            .get(&picker_id)
            .filter(|p| p.is_alive())
            .and_then(|p| self.player_owner_for_host_object(p))
        else {
            return false;
        };
        self.partition_manager.reveal_map_for_player(
            &mut crate::lock_or_recover(self.services.world_services.shroud()),
            player_id,
        );
        true
    }
    pub fn execute_heal_crate_behavior(&mut self, picker_id: ObjectId) -> usize {
        // C++ HealCrateCollide: other->getControllingPlayer()->healAllObjects().
        let Some(picker_player) = self
            .objects
            .get(&picker_id)
            .filter(|p| p.is_alive())
            .and_then(|p| self.player_owner_for_host_object(p))
        else {
            return 0;
        };
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && !o.status.destroyed
                    && self.player_owner_for_host_object(o) == Some(picker_player)
            })
            .map(|(id, _)| *id)
            .collect();
        let mut n = 0usize;
        for id in ids {
            if let Some(o) = self.objects.get_mut(&id) {
                let max = o.active_body_ledger.health.maximum;
                if o.active_body_ledger.health.current < max {
                    Self::write_object_health_authority_aware(o, max, &mut self.feedback.health_events);
                    n += 1;
                }
            }
        }
        n
    }

    #[cfg(test)]
    /// C++ UnitCrateCollide::executeCrateBehavior.
    ///
    /// Missing ThingTemplate → FALSE. Spawn on picker player default team
    /// via `findPositionAround` maxRadius 20.
    pub fn execute_unit_crate_behavior(
        &mut self,
        picker_id: ObjectId,
        unit_type: &str,
        count: u32,
    ) -> usize {
        self.execute_unit_crate_behavior_with_effects(
            picker_id,
            unit_type,
            count,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .unwrap_or(0)
    }

    /// Returns `Some(spawned)` when the unit template exists (matching C++
    /// `UnitCrateCollide::executeCrateBehavior` returning `TRUE`, even for
    /// `count == 0`), or `None` when the picker is invalid or `unit_type` is
    /// missing (matching C++ returning `FALSE` so the crate is not consumed).
    pub(crate) fn execute_unit_crate_behavior_with_effects(
        &mut self,
        picker_id: ObjectId,
        unit_type: &str,
        count: u32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Option<usize> {
        let (team, origin, ori) = match self.objects.get(&picker_id) {
            Some(p) if p.is_alive() => (p.team, p.get_position(), p.get_orientation()),
            _ => return None,
        };
        // C++ UnitCrateCollide: TheThingFactory->findTemplate NULL → FALSE.
        // Check admitted receiving templates, registered host templates, or real
        // asset object definitions — never synthesize a visual fallback template.
        if unit_type.is_empty() {
            return None;
        }
        let template_exists = if self.definitions.object_content.receiving_module_content.is_some() {
            self.ensure_host_spawn_template(unit_type)
        } else if self.definitions.templates.contains_key(unit_type)
            || self
                .definitions.templates
                .keys()
                .any(|name| name.eq_ignore_ascii_case(unit_type))
        {
            self.ensure_host_spawn_template(unit_type)
        } else if let Some(assets) = self.application_assets() {
            Self::build_template_from_asset_definition_with_assets(&assets, unit_type).is_some()
                && self.ensure_host_spawn_template(unit_type)
        } else {
            false
        };
        if !template_exists {
            return None;
        }
        if count == 0 {
            return Some(0);
        }
        let occupied: Vec<(glam::Vec3, f32)> = self
            .objects
            .registered_values()
            .filter(|o| o.is_alive() && !o.status.destroyed)
            .map(|o| (o.get_position(), o.thing().geometry.radius.max(1.0)))
            .collect();
        let mut spawned = 0usize;
        for i in 0..count {
            let pos = crate::game_logic::host_supply_gather::find_position_around_xz(
                origin,
                &occupied,
                i,
                picker_id.0,
            );
            if let Some(nid) = self.create_object_with_script_effects(
                unit_type,
                team,
                pos,
                None,
                presentation_effects,
            ) {
                if let Some(o) = self.objects.get_mut(&nid) {
                    o.set_orientation_with_partition_owner(ori, &mut self.partition_manager);
                }
                spawned += 1;
            }
        }
        Some(spawned)
    }

    /// C++ `VeterancyCrateCollide::executeCrateBehavior`: crate AIUpdate
    /// `getGoalObject() == picker`. No AI / no matching goal → inert.
    pub fn veterancy_crate_ai_goal_matches(&self, crate_id: ObjectId, picker_id: ObjectId) -> bool {
        let Some(crate_obj) = self.objects.get(&crate_id) else {
            return false;
        };
        crate_obj.targeting.target == Some(picker_id)
    }

    /// Retail zero-range `VeterancyCrateCollide::executeCrateBehavior`.
    pub(in crate::game_logic) fn complete_pilot_promotion(
        &mut self,
        pilot_id: ObjectId,
        vehicle_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        if !self.objects.get(&pilot_id).is_some_and(|pilot| {
            pilot.targeting.target == Some(vehicle_id)
                && pilot.thing().template.destruction.veterancy_crate_collide.is_some()
                && pilot.has_ai_update_interface()
        }) {
            return Ok(false);
        }
        let Some(levels) = self.pilot_promotion_levels(pilot_id, vehicle_id) else {
            return Ok(false);
        };

        let pilot_birth =
            std::sync::Arc::downgrade(&self.objects[&pilot_id].display.visual_draw_identity_token);
        let vehicle = &self.objects[&vehicle_id];
        let vehicle_birth = std::sync::Arc::downgrade(&vehicle.display.visual_draw_identity_token);
        let current_rank = crate::game_logic::host_usa_pilot::veterancy_rank(vehicle.veterancy.experience.level);
        let thresholds = vehicle.get_template().veterancy.veterancy_xp_thresholds;
        let next_rank = usize::from(current_rank + levels).min(thresholds.len());
        let needed = thresholds[next_rank - 1] - vehicle.veterancy.experience.current;

        // ExperienceTracker::gainExpForLevel(levels, !isPilot) commits
        // only the XP needed for the final rank, then runs one transition.
        self.award_unscaled_experience_with_effects(vehicle_id, needed, effects)?;
        if !self.object_birth_matches(pilot_id, &pilot_birth) {
            return Ok(true);
        }
        if self.object_birth_matches(vehicle_id, &vehicle_birth) {
            let _ = self.transfer_script_object_name(pilot_id, vehicle_id);
        }
        self.destroy_object_with_effects(pilot_id, effects)?;
        Ok(true)
    }

    pub fn execute_veterancy_crate_behavior(
        &mut self,
        crate_id: ObjectId,
        picker_id: ObjectId,
        effect_range: f32,
        levels: u8,
    ) -> usize {
        if !self.veterancy_crate_ai_goal_matches(crate_id, picker_id) {
            return 0;
        }

        let (origin, picker_player, picker_off_map) = match self.objects.get(&picker_id) {
            Some(p) if p.is_alive() => (
                p.get_position(),
                self.player_owner_for_host_object(p),
                p.status.off_map,
            ),
            _ => return 0,
        };
        // C++ getLevelsToGain: Regular + AddsOwnerVeterancy is 0 → crate invalid.
        if levels == 0 {
            return 0;
        }
        let range_sq = effect_range.max(0.0) * effect_range.max(0.0);
        let targets: Vec<ObjectId> = if effect_range <= 0.0 {
            vec![picker_id]
        } else {
            self.objects
                .registered()
                .filter(|(_, o)| {
                    // C++ VeterancyCrateCollide.cpp:125-135 composes exactly
                    // PartitionFilterSamePlayer + PartitionFilterSameMapStatus.
                    // Controlling-player identity is not faction/team equality,
                    // and the scan has no structure/under-construction/rank
                    // prefilter: gainExpForLevel itself rejects untrainable or
                    // max-rank objects.
                    self.player_owner_for_host_object(o) == picker_player
                        && o.status.off_map == picker_off_map
                        && {
                            let p = o.get_position();
                            let dx = p.x - origin.x;
                            let dz = p.z - origin.z;
                            dx * dx + dz * dz <= range_sq
                        }
                })
                .map(|(id, _)| *id)
                .collect()
        };
        let mut n = 0usize;
        let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
        for tid in targets {
            let gained = self
                .with_object_veterancy_feedback_and_locomotors(
                    tid,
                    |object, audio, feedback, locomotors| {
                        if object.is_trainable() {
                            object.gain_exp_for_level_in(
                                levels,
                                true,
                                audio,
                                feedback,
                                Some(&health_bonus),
                                locomotors,
                            )
                        } else {
                            0
                        }
                    },
                )
                .unwrap_or(0);
            if gained > 0 {
                n += 1;
            }
        }
        n
    }
    pub fn execute_salvage_crate_behavior(
        &mut self,
        picker_id: ObjectId,
        money_provided: u32,
    ) -> (&'static str, u32) {
        use crate::game_logic::VeterancyLevel;
        use crate::game_logic::host_gamedata_lobby::{
            SALVAGE_LEVEL_CHANCE, SALVAGE_WEAPON_CHANCE,
        };

        let Some(picker) = self.objects.get_mut(&picker_id) else {
            return ("none", 0);
        };
        // Armor salvager path (no percent).
        if picker.is_kind_of(KindOf::ArmorSalvager) && picker.armament.upgrades.armor_crate_upgrade < 2 {
            picker.apply_salvage_armor_upgrade();
            return ("armor", 0);
        }
        // Weapon salvager path. C++ testWeaponChance: a 100% chance passes
        // WITHOUT consuming a draw ("don't waste a random number for a 100%").
        if picker.is_kind_of(KindOf::WeaponSalvager) && picker.weapon_crate_upgrade() < 2 {
            let passed = if SALVAGE_WEAPON_CHANCE >= 1.0 - f32::EPSILON {
                true
            } else {
                self.timing.logic_random.next_real(0.0, 1.0) < SALVAGE_WEAPON_CHANCE
            };
            if passed {
                picker.apply_salvage_weapon_upgrade(self.timing.frame);
                return ("weapon", 0);
            }
        }
        // C++ SalvageCrateCollide::eligibleForLevel: not HEROIC and isTrainable.
        // Untrainable pickers fall through to doMoney instead of burning the crate.
        let can_level =
            picker.is_trainable() && !matches!(picker.veterancy.experience.level, VeterancyLevel::Heroic);
        if can_level {
            // C++ testLevelChance: same 100% no-draw rule.
            let passed = if SALVAGE_LEVEL_CHANCE >= 1.0 - f32::EPSILON {
                true
            } else {
                self.timing.logic_random.next_real(0.0, 1.0) < SALVAGE_LEVEL_CHANCE
            };
            if passed {
                let health_bonus = self.rules.combat_rules.veterancy_health_bonus;
                self.with_object_veterancy_feedback_and_locomotors(
                    picker_id,
                    |picker, audio, feedback, locomotors| {
                        picker.apply_salvage_level_gain_in(
                            audio,
                            feedback,
                            Some(&health_bonus),
                            locomotors,
                        )
                    },
                );
                return ("level", 0);
            }
        }
        // Money fallback. C++ doMoney rolls GameLogicRandomValue(min, max) at
        // pickup time; a fixed registered amount (dollar crates) is not a roll.
        let money = if money_provided > 0 {
            money_provided
        } else {
            crate::game_logic::host_create_crate_die::salvage_money_draw(&self.timing.logic_random)
        };
        ("money", money)
    }
    pub fn try_create_crates_on_die(
        &mut self,
        victim_id: ObjectId,
        victim_pos: glam::Vec3,
        victim_team: Team,
        crate_data: &[String],
        killer_id: Option<ObjectId>,
    ) -> usize {
        self.try_create_crates_on_die_with_effects(
            victim_id,
            victim_pos,
            victim_team,
            crate_data,
            killer_id,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    pub(crate) fn try_create_crates_on_die_with_effects(
        &mut self,
        victim_id: ObjectId,
        victim_pos: glam::Vec3,
        victim_team: Team,
        crate_data: &[String],
        killer_id: Option<ObjectId>,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> usize {
        if crate_data.is_empty() {
            return 0;
        }
        // CreateCrateDie::onDie asks the live killer for its relationship to
        // this victim before doing any rolls. Preserve Team identity and the
        // Object-level undetected-defector rules at that observation point.
        if let (Some(killer), Some(victim)) = (
            killer_id.and_then(|id| self.objects.get(&id)),
            self.objects.get(&victim_id),
        ) {
            if self.object_relationship(killer, victim) == game_engine::common::game_common::Relationship::Allies {
                return 0;
            }
        }
        let victim_vet = self
            .objects
            .get(&victim_id)
            .map(|v| format!("{:?}", v.veterancy.experience.level));
        let killer_kind_names: Vec<String> = killer_id
            .and_then(|kid| self.objects.get(&kid))
            .map(|k| {
                k.thing()
                    .template
                    .kind_of
                    .iter()
                    .map(|ko| format!("{ko:?}"))
                    .collect()
            })
            .unwrap_or_default();
        let killer_kind_refs: Vec<&str> = killer_kind_names.iter().map(|s| s.as_str()).collect();
        let killer_sciences: Vec<String> = killer_id
            .and_then(|kid| self.objects.get(&kid).and_then(|k| k.owner_player_id))
            .and_then(|pid| {
                self.roster.players
                    .get(&pid)
                    .map(|p| p.unlocked_sciences.iter().cloned().collect())
            })
            .unwrap_or_default();
        let victim_owner = self.objects.get(&victim_id).and_then(|v| v.owner_player_id);
        let rng = self.timing.logic_random.clone();
        let mut spawned = 0usize;
        for (i, name) in crate_data.iter().enumerate() {
            let gates = crate::game_logic::host_create_crate_die::CrateDieGates {
                victim_veterancy: victim_vet.as_deref(),
                killer_kindof_names: &killer_kind_refs,
                killer_sciences: &killer_sciences,
            };
            let request = {
                let gameplay = self.services.world_services.common().ini.gameplay_defs.read();
                let definitions = &gameplay.crate_system;
                crate::game_logic::host_create_crate_die::try_roll_crate_spawn_gated(
                    &definitions,
                    name,
                    &rng,
                    Some(&gates),
                )
            };
            let Some(req) = request else {
                continue;
            };

            // Spawn offset (fail-closed vs findPositionAround).
            let ang = (victim_id.0.wrapping_add(i as u32) as f32) * 0.7;
            let pos = glam::Vec3::new(
                victim_pos.x + ang.p_cos() * 5.0,
                victim_pos.y,
                victim_pos.z + ang.p_sin() * 5.0,
            );
            // Ensure template exists.
            if !self.definitions.templates.contains_key(&req.object_name) {
                let mut t = ThingTemplate::new(&req.object_name);
                t.add_kind_of(crate::game_logic::KindOf::Crate);
                // Crates are non-combat pickups.
                self.definitions.templates.insert(req.object_name.clone(), t);
            } else if let Some(existing) = self.definitions.templates.get_mut(&req.object_name) {
                existing.add_kind_of(crate::game_logic::KindOf::Crate);
            }
            let crate_team = if req.owned_by_maker {
                victim_team
            } else {
                Team::Neutral
            };
            let Some(crate_id) = self.create_object_with_script_effects(
                &req.object_name,
                crate_team,
                pos,
                None,
                presentation_effects,
            ) else {
                continue;
            };
            // C++ CreateCrateDie.cpp:213 — newCrate->setOrientation consumes
            // one GameLogicRandomValueReal(0, 2*PI) per successfully spawned
            // crate, before the decal/layer presentation setup.
            let orientation =
                self.timing.logic_random.next_real(0.0, 2.0 * std::f32::consts::PI);
            if let Some(crate_obj) = self.objects.get_mut(&crate_id) {
                crate_obj.set_orientation_with_partition_owner(
                    orientation,
                    &mut self.partition_manager,
                );
            }
            if req.owned_by_maker {
                if let Some(crate_obj) = self.objects.get_mut(&crate_id) {
                    crate_obj.owner_player_id = victim_owner;
                }
            }
            if let Some(crate_obj) = self.objects.get_mut(&crate_id) {
                crate_obj.apply_crate_terrain_decal();
            }

            if req.is_shroud_crate {
                self.economy.income.host_money_crates.register_shroud_crate(crate_id);
            } else if req.is_heal_crate {
                self.economy.income.host_money_crates.register_heal_crate(crate_id);
            } else if req.is_unit_crate {
                self.economy.income.host_money_crates.register_unit_crate(
                    crate_id,
                    &req.unit_crate_type,
                    req.unit_crate_count,
                );
            } else if req.is_veterancy {
                self.economy.income.host_money_crates.register_level_up_crate(
                    crate_id,
                    req.veterancy_effect_range,
                    req.veterancy_levels,
                );
            } else if req.object_name.eq_ignore_ascii_case("SalvageCrate") {
                self.economy.income.host_money_crates
                    .register_salvage_crate(crate_id, req.money_provided);
            } else {
                self.economy.income.host_money_crates.register(
                    crate_id,
                    req.money_provided,
                    req.building_pickup,
                    if req.building_pickup { 25 } else { 0 },
                );
            }
            let gates =
                crate::game_logic::host_money_crate::crate_collision_gates(&req.object_name);
            self.economy.income.host_money_crates.apply_crate_collide_gates(crate_id, gates);
            if let Some(kid) = killer_id {
                let _ = self.notify_computer_killer_of_crate(kid, crate_id);
            }
            spawned += 1;
        }
        spawned
    }
    pub fn notify_computer_killer_of_crate(
        &mut self,
        killer_id: ObjectId,
        crate_id: ObjectId,
    ) -> bool {
        let killer_team = match self.objects.get(&killer_id) {
            Some(k) if k.is_alive() => k.team,
            _ => return false,
        };
        // Computer = non-local player.
        let is_computer = self
            .roster.players
            .values()
            .find(|p| p.team == killer_team)
            .map(|p| !self.is_local_player(p.id))
            .unwrap_or(true); // no player record → treat as AI
        if !is_computer {
            return false;
        }
        self.notify_unit_crate(killer_id, crate_id)
    }
}
