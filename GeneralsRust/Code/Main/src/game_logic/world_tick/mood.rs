//! Host tick `impl GameLogic` — `mood`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

#[path = "volley.rs"]
mod volley;
pub(super) use volley::Volley;

impl GameLogic {
    pub fn sync_attack_priority_from_script_engine(&mut self) {
        self.with_script_execution(|execution, world| {
            world.sync_attack_priority_from_receiving_interpreter(execution.interpreter());
        })
        .expect("post-command priority import owns its receiving interpreter");
    }

    fn sync_attack_priority_from_receiving_interpreter(
        &mut self,
        interpreter: &generals_sim::scripting::interpreter::ScriptInterpreter,
    ) {
        let mut names = std::collections::BTreeSet::new();
        let mut need_default_name = Vec::new();
        let priorities = interpreter.attack_priorities();
        {
            let factory = self.team_factory.lock().ok();
            // Cache the last resolved team prototype's priority & initial attitude:
            // consecutive objects in registration order frequently share the same
            // default player team ("teamPlayer0", "teamPlayer1", etc.).
            let mut last_team_name = String::new();
            let mut last_team_resolved: Option<(String, i8)> = None;
            let mut has_last_team = false;
            self.objects.for_each_registered_entry_mut(|id, unit| {
                let assigned = priorities.assigned_set(id.0);
                match assigned {
                    Some(name) if !name.is_empty() => {
                        if !names.contains(name) {
                            names.insert(name.to_owned());
                        }
                        if unit.attack_priority_set.as_deref() != Some(name) {
                            unit.attack_priority_set = Some(name.to_owned());
                        }
                    }
                    Some(_) => {
                        unit.attack_priority_set = None;
                    }
                    None => {
                        if !unit.is_alive() || !unit.has_ai_update_interface() {
                            if unit.attack_priority_set.is_some() {
                                unit.attack_priority_set = None;
                            }
                            return;
                        }
                        let trimmed = unit.team_instance_name.trim();
                        if trimmed.is_empty() {
                            if unit.attack_priority_set.is_some() {
                                unit.attack_priority_set = None;
                            }
                            need_default_name.push(id);
                            return;
                        }
                        if !has_last_team || last_team_name.as_str() != trimmed {
                            last_team_name.clear();
                            last_team_name.push_str(trimmed);
                            has_last_team = true;
                            last_team_resolved = factory
                                .as_deref()
                                .and_then(|f| f.find_team_prototype(trimmed))
                                .map(|proto| {
                                    let prio_str = proto.get_attack_priority_name().as_str();
                                    let att = match proto.get_initial_team_attitude() {
                                        generals_sim::team::AttitudeType::Sleep => -2i8,
                                        generals_sim::team::AttitudeType::Passive => -1,
                                        generals_sim::team::AttitudeType::Normal => 0,
                                        generals_sim::team::AttitudeType::Alert => 1,
                                        generals_sim::team::AttitudeType::Aggressive => 2,
                                        generals_sim::team::AttitudeType::Invalid => 0,
                                    };
                                    (prio_str.to_owned(), att)
                                });
                        }
                        if let Some((prio_str, initial_att_i8)) = last_team_resolved.as_ref() {
                            if !prio_str.is_empty() {
                                if !names.contains(prio_str.as_str()) {
                                    names.insert(prio_str.clone());
                                }
                                if unit.attack_priority_set.as_deref() != Some(prio_str.as_str()) {
                                    unit.attack_priority_set = Some(prio_str.clone());
                                }
                            } else if unit.attack_priority_set.is_some() {
                                unit.attack_priority_set = None;
                            }
                            if unit.ai_attitude == 0 && *initial_att_i8 != 0 {
                                unit.set_ai_attitude_i8((*initial_att_i8).clamp(-2, 2));
                            }
                        } else if unit.attack_priority_set.is_some() {
                            unit.attack_priority_set = None;
                        }
                    }
                }
            });
        }

        for id in need_default_name {
            self.inherit_team_ai_defaults(id);
            if let Some(name) = self
                .objects
                .get(&id)
                .and_then(|unit| unit.attack_priority_set.as_ref())
            {
                if !names.contains(name.as_str()) {
                    names.insert(name.clone());
                }
            }
        }
        for name in names {
            if let Some(info) = priorities.get(&name).cloned() {
                self.publish_attack_priority(info);
            }
        }
    }

    /// Outside an interpreter loan, target evaluation reads the receiving
    /// interpreter. Script callbacks supply the live value explicitly instead.
    pub(crate) fn receiving_choose_victim_uses_normal(&self) -> bool {
        self.script_interpreter()
            .expect("target evaluation requires the receiving interpreter or an explicit callback policy")
            .frame()
            .choose_victim_always_uses_normal
    }

    pub(in crate::game_logic) fn publish_attack_priority(
        &mut self,
        info: std::sync::Arc<AttackPriorityInfo>,
    ) {
        self.combat_priorities
            .insert(info.name.to_ascii_lowercase(), info);
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn register_attack_priority_set(&mut self, info: AttackPriorityInfo) {
        self.publish_attack_priority(std::sync::Arc::new(info));
    }

    /// C++ AIUpdateInterface::setAttackInfo residual (by set name).
    pub fn set_unit_attack_priority_set(&mut self, unit_id: ObjectId, set_name: Option<&str>) {
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.attack_priority_set = set_name.map(|s| s.to_string());
        }
    }

    /// Resolve AttackPriorityInfo for a unit (None = default closest-only).
    pub fn attack_priority_info_for(&self, unit_id: ObjectId) -> Option<&AttackPriorityInfo> {
        let name = self.objects.get(&unit_id)?.attack_priority_set.as_ref()?;
        self.combat_priorities
            .get(&name.to_ascii_lowercase())
            .map(std::sync::Arc::as_ref)
    }

    /// Select the maximum template priority across the target and its occupants.
    pub fn attack_priority_for_target(
        &self,
        info: &AttackPriorityInfo,
        target: &crate::game_logic::object::Object,
    ) -> i32 {
        let mut pri = info.get_priority_for_template(&target.thing().template.name);
        if !target.contained_units().is_empty() {
            for cid in target.contained_units() {
                if let Some(c) = self.objects.get(&cid) {
                    let cp = info.get_priority_for_template(&c.thing().template.name);
                    if cp > pri {
                        pri = cp;
                    }
                }
            }
        }
        pri
    }

    pub fn find_closest_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
    ) -> Option<ObjectId> {
        self.scan_enemy(unit_id, range, qualifiers, None)
    }

    fn scan_enemy(
        &self,
        unit_id: ObjectId,
        range: f32,
        qualifiers: u32,
        volley: Option<&Volley>,
    ) -> Option<ObjectId> {
        use find_enemy_flags::*;
        let Some(me) = self.objects.get(&unit_id) else {
            return None;
        };
        if !me.is_alive() {
            return None;
        }
        if (qualifiers & CAN_ATTACK) != 0 && !me.can_attack() {
            return None;
        }
        let me_pos = me.get_position();
        let me_team = me.team;
        let attack_buildings = (qualifiers & ATTACK_BUILDINGS) != 0;
        let within_ar = (qualifiers & WITHIN_ATTACK_RANGE) != 0;
        let need_los = (qualifiers & CAN_SEE) != 0;
        let unfogged = (qualifiers & UNFOGGED) != 0;
        let ignore_insig = (qualifiers & IGNORE_INSIGNIFICANT_BUILDINGS) != 0;
        // AI.cpp PartitionFilterLiveMapEnemies compares the stored OFF_MAP
        // status, including boundary callbacks and sub-threshold movement.
        let me_off = me.status.off_map;
        // C++ AIAttackSquadState::chooseVictim: script flag forces DIFFICULTY_NORMAL
        // (closest), so Easy/Hard AI pick the same target.
        let force_normal = self.receiving_choose_victim_uses_normal();
        let prio = if force_normal {
            None
        } else {
            self.attack_priority_info_for(unit_id)
        };

        // Authored priorities and forced closest-target scripts always win.
        let volley = volley.filter(|_| !force_normal && prio.is_none());
        let mut best_dist: Option<(ObjectId, f32)> = None;
        let mut best_prio: Option<(ObjectId, i32, i32)> = None; // id, eff, actual
        // Lock the shroud manager at most ONCE per enemy scan instead of on every candidate.
        let shroud_guard = if unfogged {
            me.owner_player_id
                .and_then(|pid| self.world_services.shroud().lock().ok().map(|mgr| (pid, mgr)))
        } else {
            None
        };

        for (&oid, obj) in self.objects.registered() {
            if oid == unit_id {
                continue;
            }
            // C++ AI.cpp:492 PartitionFilterLiveMapEnemies: status bit only.
            if obj.status.effectively_dead || me_off != obj.status.off_map {
                continue;
            }
            // Cheap 2D bounding distance reject BEFORE acquiring TeamFactory RwLock
            // inside object_relationship — eliminates the dominant cost in large battles.
            let dist = me.distance_to_object(obj);
            // Nearest-only scans keep the first tie. Once a legal target is
            // known, farther candidates need no ownership, fog or weapon checks.
            // Script priorities can still promote a farther target.
            if dist > range || best_dist.is_some_and(|(_, best)| dist >= best) {
                continue;
            }
            let is_enemy = if me.is_undetected_defector() || obj.is_undetected_defector() {
                // C++ Object::getRelationship: self undetected → Neutral,
                // that undetected → Allies. Neither is ENEMIES.
                false
            } else if self.has_object_ownership_provenance(me, obj) {
                self.object_relationship(me, obj)
                    == game_engine::common::game_common::Relationship::Enemies
            } else {
                obj.is_targetable_by_enemy_of(me_team)
            };
            if !is_enemy {
                continue;
            }
            let is_bldg = obj.is_kind_of(crate::game_logic::KindOf::Structure)
                || obj.object_type == crate::game_logic::ObjectType::Building;
            if !attack_buildings && !self.host_reject_buildings_allows(unit_id, obj) {
                continue;
            }
            // C++ PartitionFilterInsignificantBuildings: drop non-FS structures
            // that are not MP_COUNT_FOR_VICTORY (civilian huts).
            if ignore_insig
                && is_bldg
                && obj.is_non_faction_structure()
                && !obj.is_kind_of(crate::game_logic::KindOf::MpCountForVictory)
            {
                continue;
            }
            let opos = obj.get_position();
            if within_ar
                && !me.is_within_attack_range_with_solo_set(obj, &self.solo_weapon_bonus_set)
            {
                continue;
            }
            if need_los {
                if self.attack_view_blocked(unit_id, Some(oid), opos) {
                    continue;
                }
            }
            if unfogged {
                // C++ PartitionFilterFreeOfFog: human idle AI only acquires
                // OBJECTSHROUD_CLEAR targets (AIUpdate.cpp:4608-4619).
                let clear = shroud_guard
                    .as_ref()
                    .and_then(|(pid, mgr)| mgr.get_host_object_shroud_status(*pid, oid.0))
                    .is_some_and(|status| {
                        matches!(status, generals_sim::object::ObjectShroudStatus::Clear)
                    });
                if !clear {
                    continue;
                }
            }
            if (qualifiers & CAN_ATTACK) != 0 {
                let r = self.get_able_to_attack_specific_object(
                    unit_id,
                    oid,
                    AbleToAttackType::NewTarget,
                    false,
                );
                if !matches!(
                    r,
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                ) {
                    continue;
                }
            }

            if self.partition_target_is_hidden(me, obj) {
                continue;
            }

            if let Some(info) = prio {
                let cur = self.attack_priority_for_target(info, obj);
                if cur == 0 {
                    continue; // C++ skip zero priority
                }
                let step = {
                    let value = self.ai_definitions.data().attack_priority_distance_modifier;
                    if value > 0.0 {
                        value
                    } else {
                        ATTACK_PRIORITY_DISTANCE_MODIFIER
                    }
                };
                let modifier = (dist / step) as i32;
                let mut mod_pri = cur - modifier;
                if mod_pri < 1 {
                    mod_pri = 1;
                }
                match best_prio {
                    Some((_, eff, act)) if mod_pri > eff || (mod_pri == eff && cur > act) => {
                        best_prio = Some((oid, mod_pri, cur));
                    }
                    None => best_prio = Some((oid, mod_pri, cur)),
                    _ => {}
                }
            } else {
                // The rank can only increase, so the cheap distance rejection
                // above remains valid and the real weapon range never changes.
                let dist = volley.map_or(dist, |v| v.rank(me, obj, dist));
                match best_dist {
                    Some((_, bd)) if dist < bd => best_dist = Some((oid, dist)),
                    None => best_dist = Some((oid, dist)),
                    _ => {}
                }
            }
        }
        if prio.is_some() {
            best_prio.map(|(id, _, _)| id)
        } else {
            best_dist.map(|(id, _)| id)
        }
    }

    fn partition_target_is_hidden(&self, source: &Object, target: &Object) -> bool {
        use std::convert::Infallible;

        let hidden = generals_sim::object::stealth_update::partition_stealth_hides(
            target.status.stealthed,
            target.status.detected,
            target.is_kind_of(KindOf::Disguiser),
            || Ok::<_, Infallible>(self.partition_disguise_is_enemy(source, target)),
            || Ok(self.partition_container_hides_enemy_occupants(source, target)),
        );
        hidden.unwrap_or_else(|never| match never {})
    }

    fn partition_disguise_is_enemy(&self, source: &Object, target: &Object) -> Option<bool> {
        if !target.status.disguised || target.disguise_as_template.is_none() {
            return None;
        }
        let observer = source.owner_player_id?;
        let apparent = target.disguise_as_player_id?;
        self.players.get(&observer)?;
        let apparent_team = self.players.get(&apparent)?.default_team_id;
        let relationship = Self::object_relationship_from_owner_to_team_identity(
            &self.team_factory,
            &self.players,
            Some(observer),
            Some(apparent),
            apparent_team,
            "",
        );
        Some(relationship == game_engine::common::game_common::Relationship::Enemies)
    }

    fn partition_container_hides_enemy_occupants(&self, source: &Object, target: &Object) -> bool {
        use game_engine::common::game_common::Relationship;
        if !target.is_garrison_contain() {
            return false;
        }
        let occupants = target.contained_units();
        let Some(first) = occupants.first().and_then(|id| self.objects.get(id)) else {
            return false;
        };
        if first.status.detected
            || !occupants.iter().all(|id| {
                self.objects.get(id).is_some_and(|member| member.status.stealthed)
            })
        {
            return false;
        }
        let (Some(observer), Some(controller)) = (source.owner_player_id, target.owner_player_id)
        else {
            return false;
        };
        let Some(observer_player) = self.players.get(&observer) else {
            return false;
        };
        let Some(controller_player) = self.players.get(&controller) else {
            return false;
        };
        let apparent = if let Some(garrison) = &target.building_data {
            if generals_sim::garrison::hide_returns_original_controller(
                garrison.hide_garrisoned_state,
                garrison.original_team_instance_id.is_some() || garrison.original_team.is_some(),
                true,
                true,
                Self::object_relationship_from_owner_to_team_identity(
                    &self.team_factory,
                    &self.players,
                    Some(controller),
                    Some(observer),
                    observer_player.default_team_id,
                    "",
                ),
            ) {
                if let Some(team_id) = garrison.original_team_instance_id {
                    self.team_factory
                        .with_read_without_flushing(|factory| factory.instances().find_by_id(team_id))
                        .ok()
                        .flatten()
                        .and_then(|team| team.read().ok()?.get_controlling_player_id())
                } else {
                    garrison.original_garrison_player_id
                }
            } else {
                Some(controller)
            }
        } else {
            Some(controller)
        };
        let Some(apparent) = apparent else {
            return false;
        };
        let apparent_player = if apparent == controller {
            controller_player
        } else if let Some(player) = self.players.get(&apparent) {
            player
        } else {
            return false;
        };
        Self::object_relationship_from_identities(
            &self.team_factory,
            &self.players,
            Some(observer),
            source.team_instance_id,
            "",
            Some(apparent),
            apparent_player.default_team_id,
            "",
        ) == Relationship::Enemies
    }

    /// Resolve the actor's admitted Team identity within this session.
    fn receiving_common_target_team(
        &self,
        object_id: ObjectId,
    ) -> Option<std::sync::Arc<std::sync::RwLock<gamelogic::team::Team>>> {
        let identity = self.objects.get(&object_id)?.team_instance_id?;
        self.team_factory.lock().ok()?.instances().find_by_id(identity)
    }

    #[cfg(test)]
    pub(crate) fn bind_common_target_fixture(&mut self, actor: ObjectId, name: &str) {
        use game_engine::common::dict::Dict;
        use game_engine::common::well_known_keys::{
            key_team_attack_common_target, key_team_is_singleton, key_team_name, key_team_owner,
        };

        let mut dict = Dict::new();
        dict.set_ascii_string(key_team_name(), name);
        dict.set_ascii_string(key_team_owner(), "");
        dict.set_bool(key_team_is_singleton(), false);
        dict.set_bool(key_team_attack_common_target(), true);
        // A TeamPrototype has one owning player shared by every instance
        // (TeamPrototype::m_owningPlayer, Team.h:634).
        let controller = self.objects.get(&actor).expect("actor").owner_player_id;
        let mut factory = self.team_factory.lock().expect("session TeamFactory");
        if factory.find_team_prototype(name).is_none() {
            factory
                .init_team_owned(name.into(), "".into(), false, Some(&dict), controller)
                .expect("Team prototype");
        }
        let team = factory.create_inactive_team(name).expect("Team instance");
        // Object::setOrRestoreTeam removes the object from its old Team's
        // member list before joining the new one (Object.cpp:836-840).
        let previous = self
            .objects
            .get(&actor)
            .expect("actor")
            .team_instance_id
            .and_then(|identity| factory.instances().find_by_id(identity));
        if let Some(previous) = previous {
            previous.write().expect("previous Team").remove_member(actor.0);
        }
        let mut team = team.write().expect("Team");
        let object = self.objects.get_mut(&actor).expect("actor");
        let _ = team.set_controlling_player_id_for_owned_members(object.owner_player_id);
        team.restore_owned_members(&[actor.0]);
        object.team_instance_id = Some(team.get_id());
        object.team_instance_name = name.into();
    }

    #[cfg(test)]
    pub(crate) fn fixture_common_target(&self, actor: ObjectId) -> Option<ObjectId> {
        let team = self
            .receiving_common_target_team(actor)
            .expect("actor Team");
        let raw = team.read().expect("Team").receiving_common_target();
        (raw != generals_game_domain::primitives::INVALID_ID).then_some(ObjectId(raw))
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_common_target(&self, actor: ObjectId, target: ObjectId) {
        self.receiving_common_target_team(actor)
            .expect("actor Team")
            .write()
            .expect("Team")
            .set_receiving_common_target(target.0);
    }

    #[cfg(test)]
    pub(crate) fn set_fixture_team_controller(&self, actor: ObjectId, player: u32) {
        let _ = self.receiving_common_target_team(actor)
            .expect("actor Team")
            .write()
            .expect("Team")
            .set_controlling_player_id_for_owned_members(Some(player));
    }

    pub(crate) fn team_wants_common_attack(&self, object_id: ObjectId) -> bool {
        let Some(team) = self.receiving_common_target_team(object_id) else {
            return false;
        };
        let name = match team.read() {
            Ok(team) => team.get_name().as_str().to_owned(),
            Err(_) => return false,
        };
        self.team_factory
            .lock()
            .ok()
            .and_then(|factory| {
                factory
                    .find_team_prototype(&name)
                    .map(|p| p.attack_common_target())
            })
            .unwrap_or(false)
    }

    pub(crate) fn host_team_common_target(&mut self, object_id: ObjectId) -> Option<ObjectId> {
        if !self.team_wants_common_attack(object_id) {
            return None;
        }
        let team = self.receiving_common_target_team(object_id)?;
        let raw = team.read().ok()?.receiving_common_target();
        if raw == generals_game_domain::primitives::INVALID_ID {
            return None;
        }
        let target_id = ObjectId(raw);
        let reject = match self.objects.get(&target_id) {
            None => true,
            Some(target) => {
                // Team::getTeamTargetObject checks the original lifetime bit.
                target.status.effectively_dead
                    || (target.status.stealthed
                        && !target.status.detected
                        && !target.status.disguised)
                    || target.contained_by.is_some()
                    || target.is_kind_of(KindOf::Aircraft)
            }
        };
        if reject {
            team.write()
                .ok()?
                .set_receiving_common_target(generals_game_domain::primitives::INVALID_ID);
            return None;
        }
        Some(target_id)
    }

    pub(crate) fn set_host_team_common_target(
        &mut self,
        object_id: ObjectId,
        target: Option<ObjectId>,
    ) {
        let Some(team) = self.receiving_common_target_team(object_id) else {
            return;
        };
        if target.is_none() {
            if let Ok(mut team) = team.write() {
                team.set_receiving_common_target(generals_game_domain::primitives::INVALID_ID);
            }
            return;
        }
        let owner_pid = team
            .read()
            .ok()
            .and_then(|team| team.get_controlling_player_id());
        if !owner_pid
            .and_then(|pid| self.players.get(&pid))
            .is_some_and(|p| !p.is_human && !p.is_observer)
        {
            return;
        }
        let controller_diff = owner_pid
            .and_then(|pid| self.host_ai_difficulty(pid))
            .unwrap_or_else(|| self.get_difficulty());
        if controller_diff == crate::ai::AIDifficulty::Easy {
            return;
        }
        if let Ok(mut team) = team.write() {
            team.set_receiving_common_target(target.unwrap().0);
        }
    }

    /// C++ `AIUpdateInterface::resetNextMoodCheckTime` (AIUpdate.cpp:4443).
    pub(crate) fn apply_pending_idle_mood_reset(&mut self, unit_id: ObjectId) {
        self.apply_pending_idle_mood_reset_with_effects(unit_id, &mut Default::default());
    }

    pub(crate) fn apply_pending_idle_mood_reset_with_effects(
        &mut self,
        unit_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let pending = self.objects.get(&unit_id).is_some_and(|obj| {
            matches!(obj.unit_ai_runtime.current_leaf_state(), AIState::Idle)
                && (obj.unit_ai_runtime.machine().idle_initialized || obj.idle_mood_reset_pending)
        });
        if !pending {
            return;
        }
        // C++ AIIdleState::doInitIdleState: updateGoal(current), then
        // goalPosition from the stored cell. Only frame <= 1 calls setPosition.
        // NO_STOP_AND_SLIDE leaves the later-frame arm empty. The second
        // updateGoal sees the same cell and does not stamp again.
        let prep = self.objects.get(&unit_id).map(|obj| {
            let pos = obj.get_position();
            (
                crate::game_logic::PathfindingGrid::is_doing_ground_movement_full(obj),
                pos.x != 0.0 || pos.y != 0.0 || pos.z != 0.0,
                obj.ultra_accurate,
                pos,
                obj.selection_radius,
                obj.pathfind_layer,
            )
        });
        if let Some((true, true, ultra, pos, radius, layer)) = prep {
            self.register_path_goal_on_layer(unit_id, pos, layer);
            let new_cell = self.objects.get(&unit_id).unwrap().pathfind_goal_cell;
            let goal = if !ultra && new_cell.0 >= 0 && new_cell.1 >= 0 && self.frame <= 1 {
                let grid = &self.pathfinding_system.grid;
                let (_, center) =
                    crate::game_logic::PathfindingGrid::radius_and_center(radius, grid.grid_size());
                Some(
                    ({
                        let ground_owner = self.world_services.terrain();
                        let ground_loan = ground_owner
                            .read()
                            .unwrap_or_else(|error| error.into_inner());
                        let ground_source =
                            crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                                ground_loan.geometry(),
                                self.map_loaded,
                                self.terrain.as_ref(),
                                &*grid,
                            );
                        grid.adjust_coord_to_ground_cell(
                            crate::game_logic::pathfinding::GridPos::new(new_cell.0, new_cell.1),
                            center,
                            &ground_source,
                        )
                    }),
                )
            } else {
                None
            };
            let mut snapped = None;
            if let Some(goal) = goal {
                if self.set_owned_object_position_with_effects(unit_id, goal, self.frame, effects) {
                    snapped = self
                        .objects
                        .get(&unit_id)
                        .map(|obj| (obj.get_position(), obj.pathfind_layer));
                }
            }
            if let Some((pos2, layer)) = snapped {
                self.register_path_goal_on_layer(unit_id, pos2, layer);
            }
        }
        // setCurrentVictim(NULL) clears m_currentVictimID (`target`), not the
        // path-request id.
        self.remove_self_as_jet_targeter_from_current_victim(unit_id);
        let Some(obj) = self.objects.get_mut(&unit_id) else {
            return;
        };
        obj.target = None;
        obj.set_locomotor_goal_none();
        obj.unit_ai_runtime.consume_idle_initialization();
        if obj.idle_mood_reset_pending {
            // Old generic transition callers remain behavior-preserved until
            // their operation-local World entry is transferred. The explicit
            // owned Idle command has already committed mood at entry.
            let delay = self.ai_definitions.data().force_idle_frames_count;
            obj.next_mood_check_time = self.frame.wrapping_add(delay);
            obj.randomly_offset_mood_check = true;
            obj.idle_mood_reset_pending = false;
        }
    }

    pub fn get_next_mood_target(
        &mut self,
        unit_id: ObjectId,
        called_by_ai: bool,
        called_during_idle: bool,
    ) -> Option<ObjectId> {
        self.mood_target(unit_id, called_by_ai, called_during_idle, None)
    }

    fn mood_target(
        &mut self,
        unit_id: ObjectId,
        called_by_ai: bool,
        called_during_idle: bool,
        volley: Option<&Volley>,
    ) -> Option<ObjectId> {
        let now = self.frame;
        let controller_is_human = self
            .objects
            .get(&unit_id)
            .and_then(|object| object.owner_player_id)
            .and_then(|owner| self.players.get(&owner))
            .map(|player| player.is_human);
        // Snapshot gates.
        let (
            alive,
            using_ability,
            attacking,
            stealthed,
            acquire_while_stealthed,
            auto_idle,
            attitude,
            last_dmg,
            last_dmg_healing,
            pos,
            team,
            rate,
            next_check,
        ) = {
            let o = self.objects.get(&unit_id)?;
            if o.is_kind_of(crate::game_logic::KindOf::Projectile) {
                return None;
            }
            (
                o.is_alive() && !o.status.destroyed,
                o.status.using_ability,
                o.status.attacking || o.ai_state() == AIState::Attacking,
                o.status.stealthed,
                o.stealth_update_data().is_some_and(|data| data.granted_by_special_power),
                o.auto_acquire_idle_bits,
                o.ai_attitude,
                o.last_damage_source,
                o.last_damage_info_type == Some(crate::game_logic::combat::DamageType::Healing),
                o.get_position(),
                o.team,
                o.mood_attack_check_rate,
                o.next_mood_check_time,
            )
        };
        if !alive || using_ability {
            return None;
        }
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
            AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
        };
        if called_during_idle && (auto_idle & AUTO_ACQUIRE_IDLE) == 0 {
            return None;
        }
        if called_during_idle && stealthed && !acquire_while_stealthed && (auto_idle & AUTO_ACQUIRE_IDLE_STEALTHED) == 0 {
            let container_may_fire = self
                .objects
                .get(&unit_id)
                .and_then(|o| o.contained_by)
                .and_then(|cid| self.objects.get(&cid))
                .is_some_and(|c| {
                    c.passengers_allowed_to_fire || (c.is_garrison_contain() && !c.is_subdued())
                });
            if !container_may_fire {
                return None;
            }
        }
        if attacking && (auto_idle & AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING) != 0 {
            return None;
        }

        // C++ AIUpdate.cpp:4520-4535 — team common victim before mood scan rate.
        if called_by_ai && attitude >= 0 {
            if let Some(team_victim) = self.host_team_common_target(unit_id) {
                // C++ getNextMoodTarget: caller can-attack vetoes this member
                // only. Team::getTeamTargetObject never clears on that check.
                let can = matches!(
                    self.get_able_to_attack_specific_object(
                        unit_id,
                        team_victim,
                        AbleToAttackType::NewTarget,
                        false,
                    ),
                    CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
                );
                if can {
                    return Some(team_victim);
                }
            }
        }
        if called_by_ai {
            if now < next_check && next_check != 0 {
                return None;
            }
            // Schedule next check.
            if let Some(o) = self.objects.get_mut(&unit_id) {
                let mut next = now.wrapping_add(rate);
                // C++ AIUpdate.cpp:4548-4552. One draw, then the flag clears.
                if o.randomly_offset_mood_check {
                    let half = (rate as i32) >> 1;
                    let jitter = self.logic_random.next_int(-half, half);
                    next = (next as i32).wrapping_add(jitter) as u32;
                    o.randomly_offset_mood_check = false;
                }
                o.next_mood_check_time = next;
            }
        }

        let mut range = self.adjusted_vision_range_for_mood(unit_id);
        if range <= 0.0 {
            return None;
        }
        // C++ AIUpdate.cpp:4571-4583. Non-healing always returns findObjectByID.
        // A null source is NULL. Only DAMAGE_HEALING continues into the scan.
        if attitude == -1 && controller_is_human == Some(false) && !last_dmg_healing {
            return last_dmg;
        }
        if let Some(container_id) = self.objects.get(&unit_id).and_then(|o| o.contained_by) {
            if let Some(container) = self.objects.get(&container_id) {
                range += container.selection_radius.max(0.0);
            }
        }

        // C++ findClosestEnemy flags residual.
        use find_enemy_flags::*;
        let mut flags = CAN_ATTACK;
        if let Some(o) = self.objects.get(&unit_id) {
            if self.aidata_attack_uses_line_of_sight()
                && o.is_kind_of(crate::game_logic::KindOf::AttackNeedsLineOfSight)
            {
                flags |= CAN_SEE;
            }
        }
        if called_by_ai && controller_is_human == Some(true) {
            flags |= WITHIN_ATTACK_RANGE | UNFOGGED;
        }
        if (auto_idle & AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS) != 0 {
            flags |= ATTACK_BUILDINGS;
        }
        if self.aidata_attack_ignore_insignificant_buildings() {
            flags |= IGNORE_INSIGNIFICANT_BUILDINGS;
        }
        let _ = (pos, team);
        self.scan_enemy(unit_id, range, flags, volley)
    }

    /// C++ `TheAI->getAiData()->m_attackIgnoreInsignificantBuildings`.
    fn aidata_attack_ignore_insignificant_buildings(&self) -> bool {
        self.ai_definitions
            .data()
            .attack_ignore_insignificant_buildings
    }

    /// C++ `TheAI->getAiData()->m_attackUsesLineOfSight` (default true).
    fn aidata_attack_uses_line_of_sight(&self) -> bool {
        self.ai_definitions.data().attack_uses_line_of_sight
    }

    /// Idle mood auto-acquire: if idle and mood allows, set attack target.
    #[cfg(test)]
    pub fn try_mood_auto_acquire(&mut self, unit_id: ObjectId) -> Option<ObjectId> {
        self.try_mood_auto_acquire_with_effects(unit_id, &mut Default::default())
            .expect("valid explicit standalone mood fixture")
    }

    pub fn try_mood_auto_acquire_with_effects(
        &mut self,
        unit_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        self.acquire_for_volley(unit_id, presentation_effects, None)
    }

    pub(super) fn acquire_for_volley(
        &mut self,
        unit_id: ObjectId,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        volley: Option<&Volley>,
    ) -> generals_sim::GameLogicResult<Option<ObjectId>> {
        let Some(eligible) = self.objects.get(&unit_id).map(|o| {
            let idle = matches!(o.ai_state(), AIState::Idle) && !o.status.attacking;
            let attack_moving = matches!(o.ai_state(), AIState::AttackMoving) || o.is_attack_path;
            let disabled_skip = o.status.disabled_paralyzed
                || o.status.disabled_unmanned
                || o.status.disabled_emp
                || o.status.disabled_subdued
                || o.status.disabled_hacked;
            (idle || attack_moving) && o.target.is_none() && o.is_alive() && !disabled_skip
        }) else {
            return Ok(None);
        };
        if !eligible {
            return Ok(None);
        }
        // C++ AIIdleState::update: MAA_Affect_Range_IgnoreAll (Sleep) does not acquire.
        {
            use mood_action_adjust::*;
            let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Idle);
            if (adj & AFFECT_RANGE_IGNORE_ALL) != 0 {
                return Ok(None);
            }
        }
        if !self.mood_allows_attack(unit_id) {
            return Ok(None);
        }
        let Some(victim) = self.mood_target(unit_id, true, true, volley) else {
            return Ok(None);
        };
        // Host-immediate attack enter + decision log inside attack_state_enter.
        if self.attack_state_enter_with_effects(unit_id, victim, presentation_effects)?
            == AttackMachineResult::Continue
        {
            Ok(Some(victim))
        } else {
            Ok(None)
        }
    }

    pub fn get_mood_matrix_action_adjustment(
        &self,
        unit_id: ObjectId,
        action: MoodMatrixAction,
    ) -> u32 {
        use mood_action_adjust::*;
        let Some(obj) = self.objects.get(&unit_id) else {
            return ACTION_OK;
        };
        // C++ getMoodMatrixValue returns an empty matrix without a controller;
        // getMoodMatrixActionAdjustment then retains its ACTION_OK default.
        let Some(player) = obj.owner_player_id.and_then(|id| self.players.get(&id)) else {
            return ACTION_OK;
        };
        // C++ exempts infantry mob members, as well as human controllers.
        if player.is_human
            || (obj.is_kind_of(KindOf::Infantry) && obj.is_kind_of(KindOf::IgnoredInGui))
        {
            return ACTION_OK;
        }
        // Attitude ordinals: -2 Sleep, -1 Passive, 0 Normal, 1 Alert, 2 Aggressive.
        let mood = obj.ai_attitude.clamp(-2, 2);
        match action {
            MoodMatrixAction::Idle => match mood {
                -2 => ACTION_OK | AFFECT_RANGE_IGNORE_ALL,
                -1 => ACTION_OK | AFFECT_RANGE_WAIT_FOR_ATTACK,
                0 => ACTION_OK,
                1 => ACTION_OK | AFFECT_RANGE_ALERT,
                _ => ACTION_OK | AFFECT_RANGE_AGGRESSIVE,
            },
            MoodMatrixAction::Move => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                -1 => ACTION_OK | AFFECT_RANGE_WAIT_FOR_ATTACK,
                0 => ACTION_OK,
                1 => ACTION_TO_ATTACK_MOVE | AFFECT_RANGE_ALERT,
                _ => ACTION_TO_ATTACK_MOVE | AFFECT_RANGE_AGGRESSIVE,
            },
            MoodMatrixAction::Attack => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                _ => ACTION_OK,
            },
            MoodMatrixAction::AttackMove => match mood {
                -2 => ACTION_TO_IDLE | AFFECT_RANGE_IGNORE_ALL,
                -1 | 0 => ACTION_OK,
                1 => ACTION_OK | AFFECT_RANGE_ALERT,
                _ => ACTION_OK | AFFECT_RANGE_AGGRESSIVE,
            },
        }
    }

    pub fn mood_adjusted_move_state(&self, unit_id: ObjectId, state: AIState) -> AIState {
        if state != AIState::Moving {
            return state;
        }
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Move);
        if (adj & mood_action_adjust::ACTION_TO_ATTACK_MOVE) != 0 {
            AIState::AttackMoving
        } else {
            state
        }
    }

    /// True when mood allows attack action (MAA_Action_Ok bit set, not forced to idle).
    pub fn mood_allows_attack(&self, unit_id: ObjectId) -> bool {
        use mood_action_adjust::*;
        let adj = self.get_mood_matrix_action_adjustment(unit_id, MoodMatrixAction::Attack);
        (adj & ACTION_OK) != 0 && (adj & ACTION_TO_IDLE) == 0
    }

    /// Object::isAbleToAttack delegates to the enclosing Contain interface.
    /// OpenContain forwards nested checks without a passenger ID, except that
    /// TransportContain delegates the original ID to an outer Overlord.
    pub(in crate::game_logic) fn passenger_allowed_to_fire(&self, passenger_id: ObjectId) -> bool {
        let Some(passenger) = self.objects.get(&passenger_id) else {
            return false;
        };
        let Some(mut container_id) = passenger.contained_by else {
            return true;
        };
        let mut checked_passenger = Some(passenger_id);
        // A malformed containment cycle must not make attack admission loop.
        for _ in 0..self.objects.registered_len() {
            let Some(container) = self.objects.get(&container_id) else {
                return false;
            };
            if container.is_garrison_contain() {
                return !container.status.disabled_subdued;
            }
            let overlord = container.is_overlord_style_container();
            let helix = container.is_helix_transport;
            let kind = container.get_template().contain_module.kind;
            let transport = kind.is_mobile_container()
                || kind == crate::game_logic::ContainModuleKind::InternetHack;
            if (overlord || helix) && container.contained_by.is_some() {
                return false;
            }
            if helix && checked_passenger.is_none() {
                return false;
            }
            if helix && checked_passenger.is_some()
                && checked_passenger == container.overlord_portable_occupant
            {
                return true;
            }
            if let Some(id) = checked_passenger {
                let Some(rider) = self.objects.get(&id) else {
                    return false;
                };
                if helix && !rider.is_kind_of(KindOf::Infantry) {
                    return false;
                }
                if overlord {
                    if !rider.is_kind_of(KindOf::Infantry)
                        && !rider.is_kind_of(KindOf::PortableStructure)
                    {
                        return false;
                    }
                } else if transport
                    && !rider.is_kind_of(KindOf::Infantry)
                {
                    return false;
                }
            }
            if let Some(outer_id) = container.contained_by {
                let outer_is_overlord = self.objects.get(&outer_id)
                    .is_some_and(|outer| outer.is_overlord_style_container() || outer.is_helix_transport);
                if !transport
                    || !outer_is_overlord
                {
                    if !container.passengers_allowed_to_fire {
                        return false;
                    }
                    checked_passenger = None;
                }
                container_id = outer_id;
            } else {
                return container.passengers_allowed_to_fire;
            }
        }
        false
    }

    pub fn get_able_to_attack_specific_object(
        &self,
        unit_id: ObjectId,
        victim_id: ObjectId,
        attack_type: AbleToAttackType,
        from_player: bool,
    ) -> CanAttackResult {
        let Some(source) = self.objects.get(&unit_id) else {
            return CanAttackResult::NotPossible;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return CanAttackResult::NotPossible;
        };
        if !self.passenger_allowed_to_fire(unit_id) {
            return CanAttackResult::NotPossible;
        }

        struct AdmissionHost<'a> {
            logic: &'a GameLogic,
            source: &'a Object,
            victim: &'a Object,
        }

        impl generals_sim::weapon::AttackTargetAdmissionHost for AdmissionHost<'_> {
            fn disguised_controller_non_enemy(&mut self) -> bool {
                // The host residual records only team appearance. Its existing
                // targetability helper answers the inverse of the C++ block:
                // true means the apparent controller is an enemy.
                !crate::game_logic::host_bomb_truck_disguise::is_auto_targetable_as_enemy(
                    self.victim.team,
                    self.victim.disguise_as_team,
                    true,
                    self.source.team,
                )
            }

            fn source_victim_relationship(
                &mut self,
            ) -> game_engine::common::game_common::Relationship {
                use game_engine::common::game_common::Relationship;

                if self
                    .logic
                    .has_object_ownership_provenance(self.source, self.victim)
                {
                    return self.logic.object_relationship(self.source, self.victim);
                }
                if self.source.team == self.victim.team {
                    Relationship::Allies
                } else if self.source.team != Team::Neutral && self.victim.team != Team::Neutral {
                    Relationship::Enemies
                } else {
                    Relationship::Neutral
                }
            }

            fn victim_enclosed_by_container(&mut self) -> bool {
                self.victim.contained_by.is_some_and(|container_id| {
                    self.logic
                        .objects
                        .get(&container_id)
                        .is_some_and(|container| {
                            container.is_enclosing_container_for(self.victim)
                        })
                })
            }

            fn apparent_controller_relationship(
                &mut self,
            ) -> Option<game_engine::common::game_common::Relationship> {
                self.logic
                    .host_apparent_controller_relationship(self.source, self.victim)
            }
        }

        let same_controlling_player = match (
            self.host_controlling_player_id(source),
            self.host_controlling_player_id(victim),
        ) {
            (Some(source_player), Some(victim_player)) => source_player == victim_player,
            _ => source.team == victim.team,
        };
        let facts = generals_sim::weapon::AttackTargetAdmissionFacts {
            source_effectively_dead: !source.is_alive(),
            victim_effectively_dead: !victim.is_alive(),
            source_destroyed: source.status.destroyed,
            victim_destroyed: victim.status.destroyed,
            same_object: unit_id == victim_id,
            same_controlling_player,
            victim_masked: victim.status.masked,
            victim_unattackable: victim.is_kind_of(KindOf::Unattackable),
            victim_no_attack_from_ai: victim.has_object_status_bit("NO_ATTACK_FROM_AI"),
            source_ignoring_stealth: source.status.ignoring_stealth,
            victim_disguiser_kind: victim.is_kind_of(KindOf::Disguiser),
            victim_disguised: victim.status.disguised,
            victim_stealthed: victim.status.stealthed,
            victim_detected: victim.status.detected,
            victim_mine: victim.is_kind_of(KindOf::Mine),
            victim_script_targetable: victim.is_script_targetable(),
        };
        let sim_attack_type = match attack_type {
            AbleToAttackType::NewTarget => {
                game_engine::common::game_common::AbleToAttackType::NewTarget
            }
            AbleToAttackType::NewTargetForced => {
                game_engine::common::game_common::AbleToAttackType::NewTargetForced
            }
            AbleToAttackType::ContinuedTarget => {
                game_engine::common::game_common::AbleToAttackType::ContinuedTarget
            }
            AbleToAttackType::ContinuedTargetForced => {
                game_engine::common::game_common::AbleToAttackType::ContinuedTargetForced
            }
            AbleToAttackType::TunnelNetworkGuard => {
                game_engine::common::game_common::AbleToAttackType::TunnelNetworkGuard
            }
        };
        // This host API historically exposes only a player/non-player split;
        // every false caller is an AI/mood/retaliation path, so it maps to
        // CMD_FROM_AI rather than inventing a script source.
        let command_source = if from_player {
            game_engine::common::game_common::CommandSourceType::FromPlayer
        } else {
            game_engine::common::game_common::CommandSourceType::FromAi
        };
        let mut host = AdmissionHost {
            logic: self,
            source,
            victim,
        };
        let admission = generals_sim::weapon::admit_attack_target(
            facts,
            sim_attack_type,
            command_source,
            &mut host,
        );
        if admission != CanAttackResult::Possible {
            return admission;
        }

        // Weapon legality / range residual.
        let result =
            self.get_able_to_use_weapon_against_target(unit_id, Some(victim_id), None, attack_type);
        // C++ ActionManager.cpp:740-748 — dozer DISARM InvalidShot → NOT_POSSIBLE.
        if result == CanAttackResult::InvalidShot && source.is_kind_of(KindOf::Dozer) {
            let disarm = source.slot_uses_disarm(source.active_weapon_slot)
                || source.weapon_name_for_slot(source.active_weapon_slot).is_none();
            if disarm {
                return CanAttackResult::NotPossible;
            }
        }
        result
    }

    /// Relationship fact used by the sim-owned WeaponSet admission chain.
    fn host_apparent_controller_relationship(
        &self,
        source: &Object,
        victim: &Object,
    ) -> Option<game_engine::common::game_common::Relationship> {
        self.host_controlling_player_id(source)?;
        let apparent_team = self.host_contain_apparent_controller_team(source, victim)?;
        Some(self.host_source_team_to_apparent_default(source, apparent_team))
    }

    fn host_controlling_player_id(&self, obj: &Object) -> Option<u32> {
        obj.owner_player_id.or_else(|| {
            self.players
                .values()
                .find(|p| p.team == obj.team)
                .map(|p| p.id)
        })
    }

    /// Leftover GarrisonContain / CaveContain `getApparentControllingPlayer`.
    /// OpenContain default is NULL.
    fn host_contain_apparent_controller_team(
        &self,
        source: &Object,
        victim: &Object,
    ) -> Option<Team> {
        let garrison = victim.is_garrison_contain();
        let cave = victim.is_cave_style_container();
        if !garrison && !cave {
            return None;
        }
        if garrison {
            let hide = victim
                .building_data
                .as_ref()
                .is_some_and(|bd| bd.hide_garrisoned_state);
            let original = victim
                .building_data
                .as_ref()
                .and_then(|bd| bd.original_team);
            let current_to_observer = match (
                self.host_controlling_player_id(victim),
                self.host_controlling_player_id(source),
            ) {
                (Some(cur), Some(obs)) => self.player_relationship(cur, obs),
                _ => game_engine::common::game_common::Relationship::Neutral,
            };
            if generals_sim::garrison::hide_returns_original_controller(
                hide,
                original.is_some(),
                self.host_controlling_player_id(victim).is_some(),
                self.host_controlling_player_id(source).is_some(),
                current_to_observer,
            ) {
                return original;
            }
        }
        Some(victim.team)
    }

    /// C++ `source->getTeam()->getRelationship(apparent->getDefaultTeam())`.
    fn host_source_team_to_apparent_default(
        &self,
        source: &Object,
        apparent_team: Team,
    ) -> game_engine::common::game_common::Relationship {
        let apparent_owner = self
            .players
            .values()
            .find(|p| p.team == apparent_team)
            .map(|p| p.id);
        match (self.host_controlling_player_id(source), apparent_owner) {
            (Some(src), Some(app)) => self.player_relationship(src, app),
            _ if source.team == apparent_team => game_engine::common::game_common::Relationship::Allies,
            _ if source.team == Team::Neutral || apparent_team == Team::Neutral => {
                game_engine::common::game_common::Relationship::Neutral
            }
            _ => game_engine::common::game_common::Relationship::Enemies,
        }
    }

    fn physical_slot_anti_mask(
        source: &Object,
        slot: u8,
        weapon: &crate::game_logic::Weapon,
        rule: Option<&generals_sim::weapon::WeaponDefinition>,
    ) -> u32 {
        use generals_sim::weapon::WeaponAntiMask;
        [
            WeaponAntiMask::AIRBORNE_VEHICLE,
            WeaponAntiMask::GROUND,
            WeaponAntiMask::PROJECTILE,
            WeaponAntiMask::SMALL_MISSILE,
            WeaponAntiMask::MINE,
            WeaponAntiMask::AIRBORNE_INFANTRY,
            WeaponAntiMask::BALLISTIC_MISSILE,
            WeaponAntiMask::PARACHUTE,
        ]
        .into_iter()
        .filter(|mask| {
            source.weapon_allows_target_mask_for_rule(weapon, Some(slot), rule, *mask)
        })
        .fold(0, |acc, mask| acc | mask)
    }

    fn physical_slot_damage_estimate(
        &self,
        source: &Object,
        victim: &Object,
        slot: u8,
    ) -> Option<(generals_sim::damage::DamageType, f32)> {
        use crate::game_logic::weapon_bootstrap::damage_estimate_from_rule;
        use generals_sim::damage::DamageType;

        let rule = source.weapon_rule_for_targeting(slot, self.weapon_definitions.as_ref());
        let (damage_type, est) = if let Some(rule) = rule {
            (rule.damage_type, damage_estimate_from_rule(rule, rule.primary_damage))
        } else {
            let weapon = source.weapon_slot(slot)?;
            if !source.weapon_allows_target_mask_for_rule(
                weapon, Some(slot), None, victim.weapon_target_anti_mask(),
            ) {
                return None;
            }
            (
                DamageType::Explosion,
                generals_sim::weapon::WeaponDamageEstimate {
                    primary_damage: weapon.damage,
                    ..Default::default()
                },
            )
        };
        let contain_count = if victim.thing().template.contain_module.kind
            == crate::game_logic::ContainModuleKind::None
        {
            0
        } else {
            self.objects
                .registered_values()
                .filter(|o| o.contained_by == Some(victim.id))
                .count() as u32
        };
        let dt = crate::game_logic::armor::map_store_damage_type(damage_type);
        let victim_est = crate::game_logic::weapon_bootstrap::host_estimate_victim_from_object(
            victim,
            contain_count,
            crate::game_logic::armor::adjust_damage(victim, dt, 1.0),
        );
        Some((
            damage_type,
            generals_sim::weapon::estimate_weapon_template_damage(&est, Some(&victim_est)),
        ))
    }

    /// C++ WeaponSet::getAbleToUseWeaponAgainstTarget residual.
    pub fn get_able_to_use_weapon_against_target(
        &self,
        unit_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> CanAttackResult {
        use game_engine::common::game_common::CommandSourceType;
        use generals_sim::weapon::{
            WeaponEligibilityHost, WeaponEligibilityPosition, WeaponEligibilityQuery,
            WeaponSetEligibilityFacts, WeaponSlotEligibilityFacts, WeaponSourceEligibilityFacts,
            WeaponVictimEligibilityFacts,
        };

        fn eligibility_pos(pos: glam::Vec3) -> WeaponEligibilityPosition {
            // Main uses XZ as its ground plane with Y-up; sim facts are x/y
            // ground plus height so the same C++ 2D arithmetic applies.
            WeaponEligibilityPosition::new(pos.x, pos.z, pos.y)
        }

        fn sim_attack_type(attack_type: AbleToAttackType) -> game_engine::common::game_common::AbleToAttackType {
            match attack_type {
                AbleToAttackType::NewTarget => game_engine::common::game_common::AbleToAttackType::NewTarget,
                AbleToAttackType::NewTargetForced => game_engine::common::game_common::AbleToAttackType::NewTargetForced,
                AbleToAttackType::ContinuedTarget => game_engine::common::game_common::AbleToAttackType::ContinuedTarget,
                AbleToAttackType::ContinuedTargetForced => game_engine::common::game_common::AbleToAttackType::ContinuedTargetForced,
                AbleToAttackType::TunnelNetworkGuard => game_engine::common::game_common::AbleToAttackType::TunnelNetworkGuard,
            }
        }

        fn host_attack_type(attack_type: game_engine::common::game_common::AbleToAttackType) -> AbleToAttackType {
            match attack_type {
                game_engine::common::game_common::AbleToAttackType::NewTarget => AbleToAttackType::NewTarget,
                game_engine::common::game_common::AbleToAttackType::NewTargetForced => AbleToAttackType::NewTargetForced,
                game_engine::common::game_common::AbleToAttackType::ContinuedTarget => AbleToAttackType::ContinuedTarget,
                game_engine::common::game_common::AbleToAttackType::ContinuedTargetForced => AbleToAttackType::ContinuedTargetForced,
                game_engine::common::game_common::AbleToAttackType::TunnelNetworkGuard => AbleToAttackType::TunnelNetworkGuard,
            }
        }

        fn victim_facts(victim: &Object) -> WeaponVictimEligibilityFacts {
            WeaponVictimEligibilityFacts {
                anti_mask: generals_sim::weapon::VictimAntiMaskFacts {
                    small_missile: victim.is_kind_of(KindOf::SmallMissile),
                    ballistic_missile: victim.is_kind_of(KindOf::BallisticMissile),
                    projectile: victim.is_kind_of(KindOf::Projectile),
                    mine: victim.is_kind_of(KindOf::Mine),
                    demo_trap: victim.is_kind_of(KindOf::DemoTrap),
                    airborne_target: victim.status.airborne_target,
                    vehicle: victim.is_kind_of(KindOf::Vehicle),
                    infantry: victim.is_kind_of(KindOf::Infantry),
                    parachute: victim.is_kind_of(KindOf::Parachute),
                },
                position: eligibility_pos(victim.get_position()),
                bounding_circle_radius: (*victim.geometry_info()).bounding_circle_radius(),
                bridge: victim.is_kind_of(KindOf::Bridge),
                structure: victim.is_kind_of(KindOf::Structure),
            }
        }

        struct PhysicalHost<'a> {
            logic: &'a GameLogic,
            source_id: ObjectId,
            victim_id: Option<ObjectId>,
            pos: glam::Vec3,
        }

        impl WeaponEligibilityHost for PhysicalHost<'_> {
            type MemberId = ObjectId;

            fn enclosing_garrison_goal(&mut self) -> Option<Option<WeaponEligibilityPosition>> {
                let source = self.logic.objects.get(&self.source_id)?;
                let container = self.logic.objects.get(&source.contained_by?)?;
                if !container.is_garrison_contain() || !container.is_enclosing_garrison_container() {
                    return None;
                }
                Some(
                    Object::enclosing_garrison_fire_goal(container, self.source_id, self.pos)
                        .map(eligibility_pos),
                )
            }

            fn bridge_attack_points(
                &mut self,
            ) -> Option<(WeaponEligibilityPosition, WeaponEligibilityPosition)> {
                let victim = self.logic.objects.get(&self.victim_id?)?;
                let pos = victim.get_position();
                let half = victim.selection_radius.max(20.0);
                Some((
                    eligibility_pos(glam::Vec3::new(pos.x - half, pos.y, pos.z)),
                    eligibility_pos(glam::Vec3::new(pos.x + half, pos.y, pos.z)),
                ))
            }

            fn contact_collision(&mut self) -> bool {
                let Some(source) = self.logic.objects.get(&self.source_id) else {
                    return false;
                };
                let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
                    return false;
                };
                source.contact_weapon_touches_structure(victim)
            }

            fn slot_within_target_pitch(&mut self, slot: generals_sim::weapon::WeaponSlotType) -> bool {
                let Some(source) = self.logic.objects.get(&self.source_id) else {
                    return false;
                };
                let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
                    return false;
                };
                source
                    .weapon_rule_for_targeting(slot as u8, self.logic.weapon_definitions.as_ref())
                    .is_none_or(|rule| source.is_native_weapon_within_target_pitch(rule, victim))
            }

            fn estimate_slot_damage(&mut self, slot: generals_sim::weapon::WeaponSlotType) -> f32 {
                let Some(source) = self.logic.objects.get(&self.source_id) else {
                    return 0.0;
                };
                let Some(victim) = self.victim_id.and_then(|id| self.logic.objects.get(&id)) else {
                    return 0.0;
                };
                self.logic
                    .physical_slot_damage_estimate(source, victim, slot as u8)
                    .map(|(_, estimate)| estimate)
                    .unwrap_or(0.0)
            }

            fn passenger_fire_members(&mut self) -> Option<Vec<ObjectId>> {
                let owner_id = self.logic.redirected_containment_owner(self.source_id);
                let owner = self.logic.objects.get(&owner_id)?;
                if ((owner.is_overlord_style_container() || owner.is_helix_transport)
                    && owner.contained_by.is_some())
                    || owner.contained_by.and_then(|id| self.logic.objects.get(&id))
                        .is_some_and(|outer| outer.is_overlord_style_container() && outer.contained_by.is_some())
                {
                    return None;
                }
                let ordinary = owner.passengers_allowed_to_fire
                    || (owner.is_garrison_contain() && !owner.is_subdued());
                let helix_rider = owner.is_helix_transport.then_some(owner.overlord_portable_occupant).flatten();
                if !ordinary && helix_rider.is_none() {
                    return None;
                }
                Some(
                    owner
                        .contained_units()
                        .into_iter()
                        .filter(|mid| ordinary || helix_rider == Some(*mid))
                        .collect(),
                )
            }

            fn passenger_member_can_attack(&mut self, member: ObjectId) -> bool {
                let owner_id = self.logic.redirected_containment_owner(self.source_id);
                self.logic.objects.get(&member).is_some_and(|m| {
                    m.can_attack()
                        || (m.contained_by == Some(owner_id) && m.is_alive()
                            && !m.status.under_construction && !m.status.sold
                            && !m.status.weapons_jammed && !m.has_disabled_type_except_held()
                            && [0, 1, 2].into_iter().any(|slot| m.weapon_slot(slot).is_some()))
                })
            }

            fn passenger_member_weapon_eligibility(
                &mut self,
                member: ObjectId,
                attack_type: game_engine::common::game_common::AbleToAttackType,
                _: CommandSourceType,
            ) -> CanAttackResult {
                self.logic.get_able_to_use_weapon_against_target(
                    member,
                    self.victim_id,
                    Some(self.pos),
                    host_attack_type(attack_type),
                )
            }

            fn spawn_members(&mut self) -> Option<Vec<ObjectId>> {
                let source = self.logic.objects.get(&self.source_id)?;
                if !source.is_spawns_are_the_weapons() {
                    return None;
                }
                Some(
                    source
                        .spawn_behavior.child_births()
                        .into_iter()
                        .filter(|(sid, birth)| {
                            let still_same_child = self
                                .logic
                                .objects
                                .get(&self.source_id)
                                .zip(self.logic.objects.get(sid))
                                .is_some_and(|(source, child)| {
                                    source.spawn_behavior_child_birth_matches(*sid, birth, child)
                                });
                            still_same_child
                                && self.logic.objects.get(sid).is_some_and(Object::can_attack)
                        })
                        .map(|(sid, _)| sid)
                        .collect(),
                )
            }

            fn spawn_member_weapon_eligibility(
                &mut self,
                member: ObjectId,
                attack_type: game_engine::common::game_common::AbleToAttackType,
                _: CommandSourceType,
            ) -> CanAttackResult {
                self.logic.get_able_to_use_weapon_against_target(
                    member,
                    self.victim_id,
                    Some(self.pos),
                    host_attack_type(attack_type),
                )
            }
        }

        let Some(source) = self.objects.get(&unit_id) else {
            return CanAttackResult::NotPossible;
        };
        let victim = victim_id.and_then(|id| self.objects.get(&id));
        if victim_id.is_some() && victim.is_none() {
            return CanAttackResult::NotPossible;
        }
        let target_pos = victim.map(|v| v.get_position()).or(pos);
        let Some(target_pos) = target_pos else {
            return CanAttackResult::NotPossible;
        };

        let solo_set = &self.solo_weapon_bonus_set;
        let mut slot_facts = [None, None, None];
        let mut total_anti_mask = 0u32;
        let mut has_damage_weapon = false;
        let mut has_pitch_limit = false;
        for slot in 0u8..3 {
            let Some(weapon) = source.weapon_slot(slot) else {
                continue;
            };
            has_damage_weapon = true;
            let rule = source.weapon_rule_for_targeting(slot, self.weapon_definitions.as_ref());
            total_anti_mask |= Self::physical_slot_anti_mask(source, slot, weapon, rule);
            has_pitch_limit |= rule.is_some_and(|rule| {
                rule.min_target_pitch > -std::f32::consts::PI
                    || rule.max_target_pitch < std::f32::consts::PI
            });
            let range_multiplier = source
                .weapon_bonus_fields_for_slot_with_solo_set(slot, solo_set)
                .1;
            let max_range = if source.leech_range_active_for_slot(slot) {
                f32::MAX
            } else {
                generals_sim::weapon::attack_range_with_multiplier(
                    weapon.range,
                    range_multiplier,
                ) + 1e-3
            };
            let damage_type = victim
                .and_then(|victim| self.physical_slot_damage_estimate(source, victim, slot))
                .map(|(damage_type, _)| damage_type)
                .unwrap_or(generals_sim::damage::DamageType::Explosion);
            slot_facts[slot as usize] = Some(WeaponSlotEligibilityFacts {
                attack_range: max_range,
                minimum_attack_range: generals_sim::weapon::minimum_attack_range(
                    weapon.min_range,
                ),
                contact_weapon: rule.is_some_and(|rule| rule.is_contact_weapon()),
                damage_type,
            });
        }

        let current_slot = if source.is_weapon_locked() {
            source.weapon_lock_slot
        } else {
            source.active_weapon_slot
        };
        let current_slot = match current_slot {
            0 => generals_sim::weapon::WeaponSlotType::Primary,
            1 => generals_sim::weapon::WeaponSlotType::Secondary,
            _ => generals_sim::weapon::WeaponSlotType::Tertiary,
        };
        let query = WeaponEligibilityQuery {
            attack_type: sim_attack_type(attack_type),
            // This host entry point predates threading CommandSourceType through
            // Main. The value is not inspected by the physical gates themselves;
            // it is only forwarded to recursive passenger/spawn queries.
            command_source: CommandSourceType::FromAi,
            victim: victim.map(victim_facts),
            position: eligibility_pos(target_pos),
            source: WeaponSourceEligibilityFacts {
                position: eligibility_pos(source.get_position()),
                bounding_circle_radius: (*source.geometry_info()).bounding_circle_radius(),
                immobile: source.is_kind_of(KindOf::Immobile),
                spawns_are_the_weapons: source.is_spawns_are_the_weapons(),
                contained: source.contained_by.is_some(),
                hero: source.is_kind_of(KindOf::Hero),
            },
            weapon_set: WeaponSetEligibilityFacts {
                current_slot,
                current_weapon_locked: source.is_weapon_locked(),
                specific_slot: None,
                total_anti_mask,
                has_damage_weapon,
                has_pitch_limit,
                weapons: slot_facts,
            },
        };
        let mut host = PhysicalHost {
            logic: self,
            source_id: unit_id,
            victim_id,
            pos: target_pos,
        };
        generals_sim::weapon::evaluate_weapon_eligibility(query, &mut host)
    }

    /// C++ WeaponSet.cpp:716-737 — occupied container passenger recurse.
    fn passenger_weapon_able_result(
        &self,
        source_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> Option<CanAttackResult> {
        let owner_id = self.redirected_containment_owner(source_id);
        let owner = self.objects.get(&owner_id)?;
        if ((owner.is_overlord_style_container() || owner.is_helix_transport)
            && owner.contained_by.is_some())
            || owner.contained_by.and_then(|id| self.objects.get(&id))
                .is_some_and(|outer| outer.is_overlord_style_container() && outer.contained_by.is_some())
        {
            return None;
        }
        let ordinary = owner.passengers_allowed_to_fire
            || (owner.is_garrison_contain() && !owner.is_subdued());
        let helix_rider = owner.is_helix_transport.then_some(owner.overlord_portable_occupant).flatten();
        if !ordinary && helix_rider.is_none() {
            return None;
        }
        let members = owner.contained_units();
        for mid in members {
            if !ordinary && helix_rider != Some(mid) {
                continue;
            }
            if !self.objects.get(&mid).is_some_and(|m| {
                m.can_attack()
                    || (m.contained_by == Some(owner_id) && m.is_alive()
                        && !m.status.under_construction && !m.status.sold
                        && !m.status.weapons_jammed && !m.has_disabled_type_except_held()
                        && [0, 1, 2].into_iter().any(|slot| m.weapon_slot(slot).is_some()))
            }) {
                continue;
            }
            let r = self.get_able_to_use_weapon_against_target(mid, victim_id, pos, attack_type);
            if matches!(
                r,
                CanAttackResult::Possible | CanAttackResult::PossibleAfterMoving
            ) {
                return Some(r);
            }
        }
        None
    }

    /// C++ WeaponSet.cpp:741-756 — hive/spawn slaves POSSIBLE.
    fn spawn_slaves_possible_against(
        &self,
        source_id: ObjectId,
        victim_id: Option<ObjectId>,
        pos: Option<glam::Vec3>,
        attack_type: AbleToAttackType,
    ) -> bool {
        let Some(source) = self.objects.get(&source_id) else {
            return false;
        };
        if !source.is_spawns_are_the_weapons() {
            return false;
        }
        let slaves = source.spawn_behavior.child_births();
        for (sid, birth) in slaves {
            let still_same_child = self
                .objects
                .get(&source_id)
                .zip(self.objects.get(&sid))
                .is_some_and(|(source, child)| {
                    source.spawn_behavior_child_birth_matches(sid, &birth, child)
                });
            if !still_same_child {
                continue;
            }
            if !self.objects.get(&sid).is_some_and(Object::can_attack) {
                continue;
            }
            if self.get_able_to_use_weapon_against_target(sid, victim_id, pos, attack_type)
                == CanAttackResult::Possible
            {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod common_target_parity {
    use super::*;
    use crate::game_logic::{
        GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate, Weapon,
    };

    #[test]
    fn set_common_target_skips_easy_and_human() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_player(Player::new(2, Team::USA, "Human", true));
        let mut ranger = ThingTemplate::new("W21Ranger");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Ranger".into(), ranger);
        let attacker = logic
            .create_object("W21Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad".into();
        }
        let victim = logic
            .create_object("W21Ranger", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
            .expect("vic");

        logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
        logic.admit_session_difficulty(0);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "Easy must not seed a shared victim"
        );

        logic.admit_session_difficulty(1);
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(2);
        }
        logic.set_fixture_team_controller(attacker, 2);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "human teams must not seed a shared victim"
        );

        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
        }
        logic.set_fixture_team_controller(attacker, 1);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert_eq!(
            logic.fixture_common_target(attacker),
            Some(victim),
            "computer Medium may share a victim"
        );
    }

    #[test]
    fn set_common_target_uses_controller_difficulty_not_session() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_ai_opponent(1, Team::USA, crate::ai::AIDifficulty::Easy);
        let mut ranger = ThingTemplate::new("W26RangerCtrl");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W26RangerCtrl".into(), ranger);
        let attacker = logic
            .create_object("W26RangerCtrl", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad".into();
        }
        let victim = logic
            .create_object("W26RangerCtrl", Team::GLA, glam::Vec3::new(12.0, 0.0, 0.0))
            .expect("vic");

        logic.bind_common_target_fixture(attacker, "USA_AttackSquad");
        logic.admit_session_difficulty(2);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "Easy controller in a Hard session must not seed a shared victim"
        );

        logic.set_ai_difficulty(1, crate::ai::AIDifficulty::Hard);
        logic.admit_session_difficulty(0);
        logic.set_host_team_common_target(attacker, Some(victim));
        assert_eq!(
            logic.fixture_common_target(attacker),
            Some(victim),
            "Hard controller in an Easy session may share a victim"
        );
    }

    #[test]
    fn get_common_target_clears_garrisoned_and_aircraft() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        let mut ranger = ThingTemplate::new("W21Ranger2");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Ranger2".into(), ranger);
        let mut jet = ThingTemplate::new("W21Jet");
        jet.add_kind_of(KindOf::Aircraft);
        jet.add_kind_of(KindOf::Attackable);
        logic.templates.insert("W21Jet".into(), jet);

        let attacker = logic
            .create_object("W21Ranger2", Team::USA, glam::Vec3::ZERO)
            .expect("atk");
        if let Some(o) = logic.host_object_mut(attacker) {
            o.owner_player_id = Some(1);
            o.team_instance_name = "USA_AttackSquad2".into();
        }
        let plane = logic
            .create_object("W21Jet", Team::GLA, glam::Vec3::new(20.0, 40.0, 0.0))
            .expect("plane");
        logic.bind_common_target_fixture(attacker, "USA_AttackSquad2");
        logic.set_fixture_common_target(attacker, plane);
        assert!(logic.host_team_common_target(attacker).is_none());
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "aircraft common target must be cleared"
        );

        let garrisoned = logic
            .create_object("W21Ranger2", Team::GLA, glam::Vec3::new(8.0, 0.0, 0.0))
            .expect("garr");
        if let Some(o) = logic.host_object_mut(garrisoned) {
            o.contained_by = Some(crate::game_logic::ObjectId(99));
        }
        logic.set_fixture_common_target(attacker, garrisoned);
        assert!(logic.host_team_common_target(attacker).is_none());
        assert!(
            logic.fixture_common_target(attacker).is_none(),
            "garrisoned common target must be cleared"
        );
    }

    #[test]
    fn detected_stealthed_idle_requires_stealthed_bit() {
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_STEALTHED,
        };
        let mut logic = GameLogic::new();
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            guard_outer_modifier_ai: 2.2,
            ..Default::default()
        });
        logic.frame = 100;
        let mut at = ThingTemplate::new("StealthScout");
        at.set_authored_ai_update_interface(Some(true));
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        at.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
        let mut granted_template = at.clone();
        granted_template.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
            granted_by_special_power: true,
            ..Default::default()
        });
        let aid = ObjectId(2601);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            o.ai_attitude = 0;
            o.vision_range = 200.0;
            o.next_mood_check_time = 0;
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
            o.status.stealthed = true;
            o.status.detected = true;
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 80.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            });
            o
        });
        let mut vt = ThingTemplate::new("StealthVic");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        let vid = ObjectId(2602);
        logic.objects.insert(vid, {
            let mut o = Object::new(vt, vid, Team::GLA);
            o.set_position(glam::Vec3::new(40.0, 0.0, 0.0));
            o
        });
        assert!(
            logic.get_next_mood_target(aid, true, true).is_none(),
            "DETECTED must not lift the STEALTHED idle veto"
        );
        if let Some(o) = logic.objects.get_mut(&aid) {
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_STEALTHED;
            o.next_mood_check_time = 0;
        }
        assert_eq!(
            logic.get_next_mood_target(aid, true, true),
            Some(vid),
            "Stealthed INI bit must allow idle acquire"
        );
        let granted_id = ObjectId(2603);
        let mut granted = Object::new(granted_template, granted_id, Team::USA);
        granted.set_position(glam::Vec3::ZERO);
        granted.ai_attitude = 0;
        granted.vision_range = 200.0;
        granted.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
        granted.status.stealthed = true;
        crate::fixture_content::arm_with_stats(&mut granted, Weapon {
            range: 80.0,
            damage: 10.0,
            can_target_ground: true,
            ..Default::default()
        });
        logic.objects.insert(granted_id, granted);
        assert_eq!(
            logic.get_next_mood_target(granted_id, true, true),
            Some(vid),
            "authored special-power stealth permits idle acquisition even before a grant"
        );
    }

    #[test]
    fn mood_scan_ignores_insignificant_buildings() {
        use game_engine::common::thing::ai_update_data::{
            AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
        };
        {
            let mut logic = GameLogic::new();
            logic.set_ai_definition_base(game_engine::common::ini::AIData {
                guard_outer_modifier_ai: 2.2,
                ..Default::default()
            });
            let mut definitions = logic.ai_definitions.data().clone();
            definitions.attack_ignore_insignificant_buildings = true;
            logic.set_ai_definition_base(definitions);
            logic.frame = 100;
            let mut at = ThingTemplate::new("MoodHutAtk");
            at.set_authored_ai_update_interface(Some(true));
            at.add_kind_of(KindOf::Infantry);
            at.add_kind_of(KindOf::Attackable);
            let aid = ObjectId(2701);
            logic.objects.insert(aid, {
                let mut o = Object::new(at, aid, Team::USA);
                o.set_position(glam::Vec3::ZERO);
                o.ai_attitude = 0;
                o.vision_range = 200.0;
                o.next_mood_check_time = 0;
                o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE | AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS;
                crate::fixture_content::arm_with_stats(&mut o, Weapon {
                    range: 80.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                });
                o
            });
            let mut hut_t = ThingTemplate::new("CivilianHut");
            hut_t.add_kind_of(KindOf::Structure);
            hut_t.add_kind_of(KindOf::Attackable);
            let hut = ObjectId(2702);
            logic.objects.insert(hut, {
                let mut o = Object::new(hut_t, hut, Team::GLA);
                o.set_position(glam::Vec3::new(30.0, 0.0, 0.0));
                o
            });
            assert!(
                logic.get_next_mood_target(aid, true, true).is_none(),
                "ATTACK_BUILDINGS + ignore-insig must skip civilian huts"
            );
            if let Some(o) = logic.objects.get_mut(&aid) {
                o.next_mood_check_time = 0;
            }
            let mut inf_t = ThingTemplate::new("MoodHutInf");
            inf_t.add_kind_of(KindOf::Infantry);
            inf_t.add_kind_of(KindOf::Attackable);
            let inf = ObjectId(2703);
            logic.objects.insert(inf, {
                let mut o = Object::new(inf_t, inf, Team::GLA);
                o.set_position(glam::Vec3::new(45.0, 0.0, 0.0));
                o
            });
            assert_eq!(
                logic.get_next_mood_target(aid, true, true),
                Some(inf),
                "ignore-insig must still acquire units"
            );
        }
    }

    #[test]
    fn find_closest_enemy_rejects_opposite_off_map() {
        use crate::game_logic::find_enemy_flags;
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("HuntOnMap");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        let aid = ObjectId(2710);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            });
            o
        });
        let mut et = ThingTemplate::new("HuntOffMapCargo");
        et.add_kind_of(KindOf::Aircraft);
        et.add_kind_of(KindOf::Attackable);
        let eid = ObjectId(2711);
        let (_, mx) = logic.world_bounds();
        let off = glam::Vec3::new(mx.x + 200.0, 0.0, mx.z + 200.0);
        logic.objects.insert(eid, {
            let mut o = Object::new(et, eid, Team::GLA);
            o.set_position(off);
            // Detached Object fixture: the owning boundary callback normally
            // writes this status when the object is admitted or moved.
            o.status.off_map = true;
            o
        });
        assert!(
            logic
                .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
                .is_none(),
            "on-map hunt must not acquire off-map cargo/A10"
        );
    }

    #[test]
    fn find_closest_enemy_ranks_by_bounding_sphere_2d() {
        use crate::game_logic::{HostGeometryInfo, HostGeometryType, ObjectType, find_enemy_flags};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("HuntHullRanker");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        at.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: true,
            height: 5.0,
            major_radius: 5.0,
            minor_radius: 5.0,
            authored: true,
        };
        let aid = ObjectId(2720);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            });
            o
        });

        let mut bt = ThingTemplate::new("HuntHullBuilding");
        bt.add_kind_of(KindOf::Structure);
        bt.add_kind_of(KindOf::Attackable);
        bt.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: false,
            height: 50.0,
            major_radius: 50.0,
            minor_radius: 50.0,
            authored: true,
        };
        let bid = ObjectId(2721);
        logic.objects.insert(bid, {
            let mut o = Object::new(bt, bid, Team::GLA);
            o.object_type = ObjectType::Building;
            o.set_position(glam::Vec3::new(200.0, 0.0, 0.0));
            o
        });

        let mut it = ThingTemplate::new("HuntHullInfantry");
        it.add_kind_of(KindOf::Infantry);
        it.add_kind_of(KindOf::Attackable);
        it.geometry_info = HostGeometryInfo {
            geom_type: HostGeometryType::Sphere,
            is_small: true,
            height: 5.0,
            major_radius: 5.0,
            minor_radius: 5.0,
            authored: true,
        };
        let iid = ObjectId(2722);
        logic.objects.insert(iid, {
            let mut o = Object::new(it, iid, Team::GLA);
            o.set_position(glam::Vec3::new(180.0, 0.0, 0.0));
            o
        });

        // Center: infantry 180 < building 200. Hull: building 145 < infantry 170.
        // C++ AI.cpp:624 applies PartitionFilterRejectBuildings without the
        // ATTACK_BUILDINGS qualifier, independently of distance ranking.
        assert_eq!(
            logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
            Some(iid)
        );
        assert_eq!(
            logic.find_closest_enemy(
                aid,
                9999.9,
                find_enemy_flags::CAN_ATTACK | find_enemy_flags::ATTACK_BUILDINGS,
            ),
            Some(bid),
            "FROM_BOUNDINGSPHERE_2D ranks nearer hull (building) over nearer center (infantry)"
        );
    }

    #[test]
    fn find_closest_enemy_uses_exact_disguise_player_on_the_same_faction() {
        use crate::game_logic::Player;
        use game_engine::common::game_common::Relationship;
        let mut logic = GameLogic::new();
        let mut observer = Player::new(1, Team::USA, "Observer", true);
        let mut enemy = Player::new(2, Team::China, "Enemy", false);
        let same_faction_enemy = Player::new(3, Team::USA, "EnemyUS", false);
        observer.set_map_relationship(2, Relationship::Enemies);
        observer.set_map_relationship(3, Relationship::Enemies);
        enemy.set_map_relationship(1, Relationship::Enemies);
        logic.add_player(observer);
        logic.add_player(enemy);
        logic.add_player(same_faction_enemy);

        let source_id = ObjectId(2740);
        let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
        source.owner_player_id = Some(1);
        source.set_position(glam::Vec3::ZERO);
        logic.objects.insert(source_id, source);

        let target_id = ObjectId(2741);
        let mut template = ThingTemplate::new("CloakedDisguiser");
        template.add_kind_of(KindOf::Disguiser);
        let mut target = Object::new(template, target_id, Team::China);
        target.owner_player_id = Some(2);
        target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        target.status.stealthed = true;
        target.status.disguised = true;
        target.disguise_as_template = Some("CopiedUSAUnit".into());
        target.disguise_as_team = Some(Team::USA);
        target.disguise_as_player_id = Some(1);
        logic.objects.insert(target_id, target);

        assert_eq!(logic.find_closest_enemy(source_id, 100.0, 0), None);
        logic.objects.get_mut(&target_id).unwrap().disguise_as_player_id = Some(3);
        assert_eq!(logic.find_closest_enemy(source_id, 100.0, 0), Some(target_id));
    }

    #[test]
    fn find_closest_enemy_checks_garrisons_apparent_owner_and_first_passenger() {
        use crate::game_logic::{
            BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
            find_enemy_flags,
        };
        use game_engine::common::game_common::Relationship;

        let mut logic = GameLogic::new();
        let mut observer = Player::new(1, Team::USA, "Observer", true);
        let mut enemy = Player::new(2, Team::China, "Enemy", false);
        observer.set_map_relationship(2, Relationship::Enemies);
        enemy.set_map_relationship(1, Relationship::Enemies);
        logic.add_player(observer);
        logic.add_player(enemy);

        let source_id = ObjectId(2742);
        let mut source = Object::new(ThingTemplate::new("ObserverUnit"), source_id, Team::USA);
        source.owner_player_id = Some(1);
        source.set_position(glam::Vec3::ZERO);
        logic.objects.insert(source_id, source);

        let first_id = ObjectId(2743);
        let second_id = ObjectId(2744);
        for id in [first_id, second_id] {
            let mut rider = Object::new(ThingTemplate::new("StealthRider"), id, Team::China);
            rider.owner_player_id = Some(2);
            rider.set_position(glam::Vec3::new(1000.0, 0.0, 0.0));
            rider.status.stealthed = true;
            rider.status.detected = id == second_id;
            logic.objects.insert(id, rider);
        }

        let target_id = ObjectId(2745);
        let mut template = ThingTemplate::new("OccupiedGarrison");
        template.add_kind_of(KindOf::Structure);
        template.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(4),
            ..Default::default()
        };
        let mut target = Object::new(template, target_id, Team::China);
        target.owner_player_id = Some(2);
        target.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
        let mut building = BuildingData::new(BuildingType::Bunker);
        building.garrisoned_units = vec![first_id, second_id];
        building.max_garrison = 4;
        target.building_data = Some(building);
        logic.objects.insert(target_id, target);

        let search = |logic: &GameLogic| {
            logic.find_closest_enemy(source_id, 100.0, find_enemy_flags::ATTACK_BUILDINGS)
        };
        assert_eq!(search(&logic), None, "a detected second rider does not reveal the garrison");
        logic.objects.get_mut(&first_id).unwrap().status.detected = true;
        assert_eq!(search(&logic), Some(target_id), "the first rider reveals the garrison");
        logic.objects.get_mut(&first_id).unwrap().status.detected = false;

        let building = logic.objects.get_mut(&target_id).unwrap().building_data.as_mut().unwrap();
        building.hide_garrisoned_state = true;
        building.original_team = Some(Team::USA);
        building.original_garrison_player_id = Some(1);
        assert_eq!(search(&logic), Some(target_id), "the apparent original owner is allied");
    }

    #[test]
    fn find_closest_enemy_skips_undetected_defector() {
        // C++ PartitionFilterLiveMapEnemies uses getRelationship == ENEMIES.
        use crate::game_logic::{Player, find_enemy_flags};
        use game_engine::common::game_common::Relationship;
        let mut logic = GameLogic::new();
        let mut usa = Player::new(0, Team::USA, "PlyrAmerica", true);
        let mut gla = Player::new(1, Team::GLA, "PlyrGLA", false);
        usa.set_map_relationship(1, Relationship::Enemies);
        gla.set_map_relationship(0, Relationship::Enemies);
        logic.add_player(usa);
        logic.add_player(gla);

        let mut at = ThingTemplate::new("HuntDefectorOwner");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        let aid = ObjectId(2730);
        logic.objects.insert(aid, {
            let mut o = Object::new(at, aid, Team::USA);
            o.owner_player_id = Some(0);
            o.set_position(glam::Vec3::ZERO);
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 9999.0,
                can_target_ground: true,
                damage: 5.0,
                ..Default::default()
            });
            o
        });

        let mut dt = ThingTemplate::new("FlashingDefector");
        dt.add_kind_of(KindOf::Infantry);
        dt.add_kind_of(KindOf::Attackable);
        let did = ObjectId(2731);
        logic.objects.insert(did, {
            let mut o = Object::new(dt, did, Team::GLA);
            o.owner_player_id = Some(1);
            o.set_position(glam::Vec3::new(20.0, 0.0, 0.0));
            o.begin_undetected_defection(0, 30, false);
            o
        });

        let mut et = ThingTemplate::new("LiveEnemy");
        et.add_kind_of(KindOf::Infantry);
        et.add_kind_of(KindOf::Attackable);
        let eid = ObjectId(2732);
        logic.objects.insert(eid, {
            let mut o = Object::new(et, eid, Team::GLA);
            o.owner_player_id = Some(1);
            o.set_position(glam::Vec3::new(80.0, 0.0, 0.0));
            o
        });

        assert_eq!(
            logic.find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK),
            Some(eid),
            "closer undetected defector must lose to farther live enemy"
        );

        if let Some(o) = logic.objects.get_mut(&aid) {
            o.begin_undetected_defection(0, 30, false);
        }
        assert!(
            logic
                .find_closest_enemy(aid, 9999.9, find_enemy_flags::CAN_ATTACK)
                .is_none(),
            "undetected defector hunter must not auto-acquire"
        );
    }

    #[test]
    fn idle_enter_delays_the_mood_check_then_jitters_once() {
        use game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_IDLE;
        let mut logic = GameLogic::new();
        // hq-6tx39: C++ resetNextMoodCheckTime uses AIData.forceIdleFramesCount.
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            force_idle_frames_count: 3,
            ..Default::default()
        });
        // The victim jet authors JetAIUpdate LockonTime: JetAIUpdate::addTargeter
        // keeps a targeter list only for a nonzero lockon (JetAIUpdate.cpp:1667).
        logic
            .admit_object_ini_sources([(
                "idle-mood.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        let jet_id = logic
            .create_object("TestStealthFighter", Team::GLA, glam::Vec3::new(500.0, 0.0, 500.0))
            .expect("jet");
        logic.frame = 50;
        let id = logic
            .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("ranger");
        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            // AIUpdateInterface::onObjectCreated runs initDefaultState after
            // Object caches m_ai (Object.cpp:426, AIUpdate.cpp:603-612), so
            // AIIdleState::onEnter resets the mood check at spawn
            // (AIStates.cpp:1297-1298, AIUpdate.cpp:4443-4448).
            assert_eq!(
                (o.next_mood_check_time, o.randomly_offset_mood_check),
                (53, true),
                "spawn starts in Idle and must arm resetNextMoodCheckTime"
            );
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(o.idle_mood_reset_pending);
            o.auto_acquire_idle_bits = AUTO_ACQUIRE_IDLE;
            o.mood_attack_check_rate = 30;
            o.requested_victim_id = Some(ObjectId(4));
            o.target = Some(jet_id);
            o.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
        }
        logic
            .host_object_mut(jet_id)
            .expect("jet")
            .jet_ai
            .targeted_by
            .push(id);
        logic.apply_pending_idle_mood_reset(id);
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(o.next_mood_check_time, 53);
        assert!(o.randomly_offset_mood_check);
        assert!(!o.idle_mood_reset_pending);
        assert_eq!(o.requested_victim_id, Some(ObjectId(4)));
        assert!(o.target.is_none());
        assert!(
            logic
                .host_object(jet_id)
                .expect("jet")
                .jet_ai
                .targeted_by
                .is_empty()
        );
        assert_eq!(
            o.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::None
        );
        assert!(logic.get_next_mood_target(id, true, true).is_none());
        assert!(logic.host_object(id).unwrap().randomly_offset_mood_check);

        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            assert!(!o.idle_mood_reset_pending, "already idle must not rearm");
        }

        logic.frame = 53;
        logic.logic_random.seed_random(0xC0FFEE);
        let jitter = logic.logic_random.next_int(-15, 15);
        logic.logic_random.seed_random(0xC0FFEE);
        assert!(logic.get_next_mood_target(id, true, true).is_none());
        let o = logic.host_object(id).expect("ranger");
        assert!(!o.randomly_offset_mood_check);
        assert_eq!(
            o.next_mood_check_time,
            (53i32 + 30).wrapping_add(jitter) as u32
        );
    }

    #[test]
    fn owned_idle_entry_commits_mood_now_and_doinit_consumes_only_receiving_leaf() {
        let mut logic = GameLogic::new();
        // AIData ForceIdleMSEC authored as 3 frames; the C++ default is 1
        // (AI.cpp:884).
        logic.set_ai_definition_base(game_engine::common::ini::AIData {
            force_idle_frames_count: 3,
            ..Default::default()
        });
        // setCurrentVictim(NULL) drops the targeter through the victim's own
        // AI (AIUpdate.cpp:4180-4183); JetAIUpdate keeps that list only for a
        // nonzero LockonTime (JetAIUpdate.cpp:1667).
        logic
            .admit_object_ini_sources([(
                "idle-entry.ini".into(),
                "Object Ranger\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\n\
                 Object TestStealthFighter\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = JetAIUpdate AI\n LockonTime = 1000\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        let jet_id = logic
            .create_object("TestStealthFighter", Team::GLA, glam::Vec3::new(500.0, 0.0, 500.0))
            .expect("jet");
        logic.frame = 50;
        let id = logic
            .create_object("Ranger", Team::USA, glam::Vec3::ZERO)
            .expect("ranger");
        let frame = logic.frame;
        if let Some(unit) = logic.host_object_mut(id) {
            unit.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            unit.target = Some(jet_id);
            unit.locomotor_goal_type = crate::game_logic::object::LocoGoalType::PositionOnPath;
        }
        logic
            .host_object_mut(jet_id)
            .expect("target")
            .jet_ai
            .targeted_by
            .push(id);

        assert!(
            logic
                .unit_command_set_ai_state(id, crate::game_logic::AIState::Idle)
                .expect("owned Idle entry")
        );
        {
            let unit = logic.host_object(id).expect("ranger");
            assert_eq!(unit.next_mood_check_time, 53);
            assert!(unit.randomly_offset_mood_check);
            assert!(!unit.idle_mood_reset_pending);
            assert!(unit.unit_ai_runtime.machine().idle_initialized);
        }

        logic.apply_pending_idle_mood_reset(id);
        let unit = logic.host_object(id).expect("ranger");
        assert_eq!(
            unit.next_mood_check_time, 53,
            "doInit does not re-enter Idle"
        );
        assert!(!unit.unit_ai_runtime.machine().idle_initialized);
        assert!(unit.target.is_none());
        assert_eq!(
            unit.locomotor_goal_type,
            crate::game_logic::object::LocoGoalType::None
        );
        assert!(
            logic
                .host_object(jet_id)
                .expect("target")
                .jet_ai
                .targeted_by
                .is_empty()
        );
    }

    #[test]
    fn idle_frame_one_snaps_onto_the_stored_goal_cell() {
        let mut logic = GameLogic::new();
        logic.frame = 1;
        let mut tmpl = ThingTemplate::new("Ranger");
        tmpl.add_kind_of(KindOf::Infantry);
        logic.templates.insert("Ranger".into(), tmpl);
        let start = glam::Vec3::new(3.0, 0.0, 3.0);
        let id = logic
            .create_object("Ranger", Team::USA, start)
            .expect("ranger");
        let binding = crate::game_logic::locomotor_bootstrap::fixture_locomotor_binding(
            "BasicHumanLocomotor",
        )
        .expect("authored infantry locomotor");
        let unit = logic.host_object_mut(id).expect("ranger");
        unit.locomotor_set_names = vec!["BasicHumanLocomotor".into()];
        unit.cur_locomotor_name = Some("BasicHumanLocomotor".into());
        crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(unit, &binding);
        let radius = logic.host_object(id).expect("ranger").selection_radius;
        let cell_size = logic.pathfinding_system.grid.grid_size();
        let (_, center) = crate::game_logic::PathfindingGrid::radius_and_center(radius, cell_size);
        let cell = logic
            .pathfinding_system
            .grid
            .cell_for_unit_position(start, center);
        let expected = ({
            let ground_owner = logic.world_services.terrain();
            let ground_loan = ground_owner
                .read()
                .unwrap_or_else(|error| error.into_inner());
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                logic.map_loaded,
                logic.terrain.as_ref(),
                &logic.pathfinding_system.grid,
            );
            logic
                .pathfinding_system
                .grid
                .adjust_coord_to_ground_cell(cell, center, &ground_source)
        });
        assert!(
            (expected.x - start.x).abs() > 0.1,
            "the fixture must not already sit on the cell point"
        );
        logic.apply_pending_idle_mood_reset(id);
        let (stored, snapped_pos) = {
            let o = logic.host_object(id).expect("ranger");
            (o.pathfind_goal_cell, o.get_position())
        };
        assert_eq!(stored, (cell.x, cell.y));
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), id.0);
        ({
            let ground_owner = logic.world_services.terrain();
            let ground_loan = ground_owner
                .read()
                .unwrap_or_else(|error| error.into_inner());
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                logic.map_loaded,
                logic.terrain.as_ref(),
                &logic.pathfinding_system.grid,
            );
            logic
                .pathfinding_system
                .grid
                .update_dynamic_obstacles(logic.objects.read(), &ground_source)
        });
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(cell),
            id.0,
            "the occupancy rebuild must keep the stored idle cell"
        );
        assert!(
            (snapped_pos.x - expected.x).abs() < 0.01 && (snapped_pos.z - expected.z).abs() < 0.01,
            "frame <= 1 must setPosition to the stored goal cell"
        );

        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        logic.set_fixture_object_position(id, start);
        logic.frame = 2;
        logic.apply_pending_idle_mood_reset(id);
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(o.get_position(), start, "later frames must not slide");
        assert_eq!(o.pathfind_goal_cell, (cell.x, cell.y));
        let far = glam::Vec3::new(80.0, 0.0, 80.0);
        let frame = logic.frame;
        if let Some(o) = logic.host_object_mut(id) {
            o.set_ai_state(
                crate::game_logic::AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            o.set_ai_state(
                crate::game_logic::AIState::Idle,
                frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
        }
        logic.set_fixture_object_position(id, far);
        logic.frame = 5;
        logic.apply_pending_idle_mood_reset(id);
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(cell), 0);
        let o = logic.host_object(id).expect("ranger");
        assert_ne!(o.pathfind_goal_cell, (cell.x, cell.y));
        let moved = crate::game_logic::pathfinding::GridPos::new(
            o.pathfind_goal_cell.0,
            o.pathfind_goal_cell.1,
        );
        assert_eq!(logic.pathfinding_system.grid.ground_goal_unit(moved), id.0);
    }

    #[test]
    fn finished_move_does_not_keep_the_old_idle_goal() {
        let mut logic = GameLogic::new();
        logic.frame = 1;
        let mut tmpl = ThingTemplate::new("Ranger");
        tmpl.add_kind_of(KindOf::Infantry);
        logic.templates.insert("Ranger".into(), tmpl);
        let start = glam::Vec3::new(3.0, 0.0, 3.0);
        let id = logic
            .create_object("Ranger", Team::USA, start)
            .expect("ranger");
        logic.apply_pending_idle_mood_reset(id);
        let idle_cell = {
            let o = logic.host_object(id).expect("ranger");
            crate::game_logic::pathfinding::GridPos::new(
                o.pathfind_goal_cell.0,
                o.pathfind_goal_cell.1,
            )
        };
        let far = glam::Vec3::new(80.0, 0.0, 80.0);
        if let Some(o) = logic.host_object_mut(id) {
            o.movement.set_path_coords(vec![start, far]);
            o.movement.target_position = Some(far);
        }
        ({
            let ground_owner = logic.world_services.terrain();
            let ground_loan = ground_owner
                .read()
                .unwrap_or_else(|error| error.into_inner());
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                logic.map_loaded,
                logic.terrain.as_ref(),
                &logic.pathfinding_system.grid,
            );
            logic
                .pathfinding_system
                .grid
                .update_dynamic_obstacles(logic.objects.read(), &ground_source)
        });
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
            0,
            "a live path must reserve its goal, not the old idle cell"
        );
        if let Some(o) = logic.host_object_mut(id) {
            o.movement.path.clear();
            o.movement.target_position = None;
        }
        logic.set_fixture_object_position(id, far);
        ({
            let ground_owner = logic.world_services.terrain();
            let ground_loan = ground_owner
                .read()
                .unwrap_or_else(|error| error.into_inner());
            let ground_source = crate::game_logic::pathfinding::PathfindingGround::for_terrain(
                ground_loan.geometry(),
                logic.map_loaded,
                logic.terrain.as_ref(),
                &logic.pathfinding_system.grid,
            );
            logic
                .pathfinding_system
                .grid
                .update_dynamic_obstacles(logic.objects.read(), &ground_source)
        });
        assert_eq!(
            logic.pathfinding_system.grid.ground_goal_unit(idle_cell),
            0,
            "after the move, the pre-move idle cell must not be reserved"
        );
        let o = logic.host_object(id).expect("ranger");
        assert_eq!(
            (o.pathfind_goal_cell.0, o.pathfind_goal_cell.1),
            (idle_cell.x, idle_cell.y),
            "the stale field is what the rebuild must ignore"
        );
    }

    #[test]
    fn ground_movement_keeps_the_cpp_exceptions() {
        use crate::game_logic::PathfindingGrid;
        let mut heli_template = ThingTemplate::new("AmericaVehicleComanche");
        heli_template.add_kind_of(KindOf::Aircraft);
        // Retail Comanche authors KindOf PRODUCED_AT_HELIPAD.
        heli_template.add_kind_of(KindOf::ProducedAtHelipad);
        let mut heli = Object::new(heli_template, ObjectId(1), Team::USA);
        heli.loco_appearance = crate::game_logic::object::LocomotorAppearance::Thrust;
        heli.cur_locomotor_name = Some("ComancheLocomotor".into());
        heli.locomotor_surfaces = crate::game_logic::object::LOCO_SURFACE_AIR;
        assert!(GameLogic::object_is_produced_at_helipad(&heli));
        assert!(
            !PathfindingGrid::is_doing_ground_movement(&heli),
            "an air-only locomotor is not ground movement"
        );
        heli.status.disabled_unmanned = true;
        assert!(PathfindingGrid::is_doing_ground_movement(&heli));
        assert!(PathfindingGrid::is_doing_ground_movement_full(&heli));

        let mut tank = Object::new(ThingTemplate::new("Tank"), ObjectId(2), Team::USA);
        tank.locomotor_set_names = vec!["Basic".into()];
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(
            !PathfindingGrid::is_doing_ground_movement_full(&tank),
            "a set with no current locomotor is not ground movement"
        );
        tank.cur_locomotor_name = Some("Basic".into());
        tank.status.disabled_held = true;
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
        tank.status.disabled_held = false;
        tank.set_position(glam::Vec3::new(0.0, 5.0, 0.0));
        tank.ground_height = 0.0;
        tank.physics_motion.allow_to_fall = true;
        assert!(!PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(!PathfindingGrid::is_doing_ground_movement_full(&tank));
        tank.physics_motion.allow_to_fall = false;
        assert!(PathfindingGrid::is_doing_ground_movement(&tank));
        assert!(PathfindingGrid::is_doing_ground_movement_full(&tank));
    }
}

#[cfg(test)]
mod get_able_weapon_parity {
    use super::*;
    use crate::game_logic::{
        BuildingData, BuildingType, KindOf, Object, ObjectId, Team, ThingTemplate, Weapon,
    };
    use glam::Vec3;

    #[test]
    fn garrisoned_building_recurses_to_occupant_fire() {
        let mut logic = GameLogic::new();
        let mut bt = ThingTemplate::new("CivBunker");
        bt.add_kind_of(KindOf::Structure);
        bt.add_kind_of(KindOf::Immobile);
        let bid = ObjectId(4001);
        logic.objects.insert(bid, {
            let mut o = Object::new(bt, bid, Team::USA);
            o.set_position(Vec3::ZERO);
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.garrisoned_units = vec![ObjectId(4002)];
            bd.garrison_fire_points = vec![Vec3::new(70.0, 0.0, 0.0)];
            bd.garrison_point_occupant = vec![Some(ObjectId(4002))];
            o.building_data = Some(bd);
            o
        });
        let mut rt = ThingTemplate::new("AmericaRanger");
        rt.add_kind_of(KindOf::Infantry);
        rt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4002), {
            let mut o = Object::new(rt, ObjectId(4002), Team::USA);
            o.set_position(Vec3::ZERO);
            o.contained_by = Some(bid);
            o.movement.max_speed = 10.0;
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 40.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            });
            o
        });
        let mut vt = ThingTemplate::new("GlaRebel");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4003), {
            let mut o = Object::new(vt, ObjectId(4003), Team::GLA);
            o.set_position(Vec3::new(100.0, 0.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                bid,
                Some(ObjectId(4003)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::Possible,
            "garrisoned bunker with no own weapon must inherit occupant FIREPOINT shot"
        );
    }

    #[test]
    fn contained_infantry_oor_is_invalid_shot_not_after_moving() {
        let mut logic = GameLogic::new();
        let mut rt = ThingTemplate::new("GarrRangerOor");
        rt.add_kind_of(KindOf::Infantry);
        rt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4010), {
            let mut o = Object::new(rt, ObjectId(4010), Team::USA);
            o.set_position(Vec3::ZERO);
            o.contained_by = Some(ObjectId(4099));
            o.movement.max_speed = 10.0;
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 30.0,
                damage: 10.0,
                can_target_ground: true,
                ..Default::default()
            });
            o
        });
        let mut vt = ThingTemplate::new("GarrVicOor");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4011), {
            let mut o = Object::new(vt, ObjectId(4011), Team::GLA);
            o.set_position(Vec3::new(200.0, 0.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                ObjectId(4010),
                Some(ObjectId(4011)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::InvalidShot,
            "contained infantry cannot show walk-there cursor"
        );
    }

    #[test]
    fn pitch_limited_weapon_is_invalid_shot() {
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("PitchLimitedVehicle");
        at.add_kind_of(KindOf::Vehicle);
        logic.objects.insert(ObjectId(4020), {
            let mut o = Object::new(at, ObjectId(4020), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_slot_stats_and_fields(
                &mut o,
                [Some(Weapon {
                    range: 200.0,
                    damage: 10.0,
                    can_target_ground: true,
                    ..Default::default()
                }), None, None],
                [&["MinTargetPitch = -15", "MaxTargetPitch = 15"], &[], &[]],
            );
            o
        });
        let mut vt = ThingTemplate::new("HighInf");
        vt.add_kind_of(KindOf::Infantry);
        vt.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4021), {
            let mut o = Object::new(vt, ObjectId(4021), Team::GLA);
            o.set_position(Vec3::new(10.0, 50.0, 0.0));
            o
        });
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                ObjectId(4020),
                Some(ObjectId(4021)),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::InvalidShot,
            "pitch-limited tank gun must reject a steep loft"
        );
    }

    #[test]
    fn stinger_site_falls_through_to_hive_slaves() {
        // C++ WeaponSet::getAbleToUseWeaponAgainstTarget: a weaponless
        // SPAWNS_ARE_THE_WEAPONS site asks its live SpawnBehavior slaves.
        let mut logic = GameLogic::new();
        logic
            .admit_object_ini_sources([(
                "StingerSite.ini".into(),
                "Object FixtureStingerSite\n KindOf = STRUCTURE IMMOBILE SPAWNS_ARE_THE_WEAPONS\n Body = ActiveBody Body\n MaxHealth = 500\n InitialHealth = 500\n End\n Behavior = DefaultProductionExitUpdate Exit\n End\n Behavior = SpawnBehavior Spawn\n OneShot = Yes\n SpawnNumber = 1\n SpawnTemplateName = FixtureStingerSoldier\n End\nEnd\n\
                 Object FixtureStingerSoldier\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n\
                 Object FixtureStingerVictim\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n"
                    .into(),
            )])
            .unwrap();
        logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "Site", true));
        logic.add_player(crate::game_logic::Player::new(2, Team::USA, "Victim", false));
        for (player, other) in [(1, 2), (2, 1)] {
            logic
                .get_player_mut(player)
                .unwrap()
                .set_map_relationship(other, game_engine::common::game_common::Relationship::Enemies);
        }
        let site = logic
            .create_object_for_player("FixtureStingerSite", 1, Vec3::ZERO)
            .unwrap();
        let victim = logic
            .create_object_for_player("FixtureStingerVictim", 2, Vec3::new(80.0, 0.0, 0.0))
            .unwrap();
        logic.frame = 1;
        logic
            .update_spawn_behavior_with_effects(&mut Default::default())
            .unwrap();
        let slaves = logic.host_object(site).unwrap().spawn_behavior.child_births();
        assert_eq!(slaves.len(), 1, "the site spawned its slave");
        crate::fixture_content::arm_with_stats(
            logic.objects.get_mut(&slaves[0].0).unwrap(),
            Weapon {
                range: 200.0,
                damage: 10.0,
                ..Default::default()
            },
        );
        assert_eq!(
            logic.get_able_to_use_weapon_against_target(
                site,
                Some(victim),
                None,
                AbleToAttackType::NewTarget,
            ),
            CanAttackResult::Possible,
            "immobile SPAWNS_ARE_THE_WEAPONS site must inherit slave POSSIBLE"
        );
    }

    #[test]
    fn get_able_accepts_non_enclosing_firebase_crew() {
        use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AbleAtk");
        at.add_kind_of(KindOf::Infantry);
        at.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4101), {
            let mut o = Object::new(at, ObjectId(4101), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            });
            o
        });
        let mut fb = ThingTemplate::new("AmericaFireBase");
        fb.add_kind_of(KindOf::Structure);
        fb.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(4),
            is_enclosing_container: false,
            ..Default::default()
        };
        let bid = ObjectId(4102);
        logic.objects.insert(bid, {
            let mut o = Object::new(fb, bid, Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = 4;
            bd.garrisoned_units = vec![ObjectId(4103)];
            o.building_data = Some(bd);
            o
        });
        let mut crew = ThingTemplate::new("AbleCrew");
        crew.add_kind_of(KindOf::Infantry);
        crew.add_kind_of(KindOf::Attackable);
        logic.objects.insert(ObjectId(4103), {
            let mut o = Object::new(crew, ObjectId(4103), Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            o.set_contained_by_enclosing(Some(bid), false);
            o
        });
        assert_eq!(
            logic.get_able_to_attack_specific_object(
                ObjectId(4101),
                ObjectId(4103),
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::Possible,
            "Fire Base crew is non-enclosing and must stay targetable"
        );
    }

    #[test]
    fn get_able_rejects_enclosing_garrison_occupant() {
        use crate::game_logic::{ContainModuleKind, ContainModuleMetadata};
        let mut logic = GameLogic::new();
        let mut at = ThingTemplate::new("AbleAtk2");
        at.add_kind_of(KindOf::Infantry);
        logic.objects.insert(ObjectId(4111), {
            let mut o = Object::new(at, ObjectId(4111), Team::USA);
            o.set_position(Vec3::ZERO);
            crate::fixture_content::arm_with_stats(&mut o, Weapon {
                range: 100.0,
                damage: 10.0,
                ..Default::default()
            });
            o
        });
        let mut bunker = ThingTemplate::new("CivBunkerAble");
        bunker.add_kind_of(KindOf::Structure);
        bunker.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Garrison,
            slots: Some(5),
            is_enclosing_container: true,
            ..Default::default()
        };
        let bid = ObjectId(4112);
        logic.objects.insert(bid, {
            let mut o = Object::new(bunker, bid, Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            let mut bd = BuildingData::new(BuildingType::Bunker);
            bd.max_garrison = 5;
            bd.garrisoned_units = vec![ObjectId(4113)];
            o.building_data = Some(bd);
            o
        });
        let mut occ = ThingTemplate::new("AbleOcc");
        occ.add_kind_of(KindOf::Infantry);
        logic.objects.insert(ObjectId(4113), {
            let mut o = Object::new(occ, ObjectId(4113), Team::GLA);
            o.set_position(Vec3::new(10.0, 0.0, 0.0));
            o.set_contained_by_enclosing(Some(bid), true);
            o
        });
        assert_eq!(
            logic.get_able_to_attack_specific_object(
                ObjectId(4111),
                ObjectId(4113),
                AbleToAttackType::NewTarget,
                false,
            ),
            CanAttackResult::NotPossible,
            "enclosing garrison occupants stay untargetable"
        );
    }
}

#[test]
fn player_attack_rejects_neutral_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("TgtAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4201), {
        let mut o = Object::new(at, ObjectId(4201), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(&mut o, Weapon {
            range: 100.0,
            damage: 10.0,
            ..Default::default()
        });
        o
    });
    let mut nt = ThingTemplate::new("CivInfantry");
    nt.add_kind_of(KindOf::Infantry);
    nt.add_kind_of(KindOf::Attackable);
    logic.objects.insert(ObjectId(4202), {
        let mut o = Object::new(nt, ObjectId(4202), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "CMD_FROM_PLAYER must reject neutrals without SCRIPT_TARGETABLE"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore SCRIPT_TARGETABLE"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "leftover_sa objectTargetable must admit player attack on neutrals"
    );
    logic
        .objects
        .get_mut(&ObjectId(4202))
        .unwrap()
        .set_script_targetable(false);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4201),
            ObjectId(4202),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack still ignores SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_allows_non_allied_mine_without_script_targetable() {
    let mut logic = GameLogic::new();
    let mut at = ThingTemplate::new("MineAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4211), {
        let mut o = Object::new(at, ObjectId(4211), Team::USA);
        o.set_position(Vec3::ZERO);
        crate::fixture_content::arm_with_stats(&mut o, Weapon {
            range: 100.0,
            damage: 10.0,
            ..Default::default()
        });
        o
    });
    let mut mt = ThingTemplate::new("DemoTrap");
    mt.add_kind_of(KindOf::Mine);
    logic.objects.insert(ObjectId(4212), {
        let mut o = Object::new(mt, ObjectId(4212), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        o
    });
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4211),
            ObjectId(4212),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "non-allied mines stay player-targetable without SCRIPT_TARGETABLE"
    );
}

#[test]
fn player_attack_rejects_hidden_garrison_without_script_targetable() {
    use crate::game_logic::{
        BuildingData, BuildingType, ContainModuleKind, ContainModuleMetadata, Player,
    };
    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    usa.alliance_team = 1;
    let mut gla = Player::new(1, Team::GLA, "GLA", false);
    gla.alliance_team = 2;
    let civ = Player::new(9, Team::Neutral, "Civilian", false);
    logic.add_player(usa);
    logic.add_player(gla);
    logic.add_player(civ);

    let mut at = ThingTemplate::new("HideAtk");
    at.add_kind_of(KindOf::Infantry);
    logic.objects.insert(ObjectId(4301), {
        let mut o = Object::new(at, ObjectId(4301), Team::USA);
        o.set_position(Vec3::ZERO);
        o.owner_player_id = Some(0);
        crate::fixture_content::arm_with_stats(&mut o, Weapon {
            range: 100.0,
            damage: 10.0,
            ..Default::default()
        });
        o
    });

    let mut bunker = ThingTemplate::new("CivBunkerHide");
    bunker.add_kind_of(KindOf::Structure);
    bunker.add_kind_of(KindOf::Attackable);
    bunker.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        is_enclosing_container: true,
        ..Default::default()
    };
    logic.objects.insert(ObjectId(4302), {
        let mut o = Object::new(bunker, ObjectId(4302), Team::Neutral);
        o.set_position(Vec3::new(10.0, 0.0, 0.0));
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        bd.original_team = Some(Team::Neutral);
        bd.hide_garrisoned_state = true;
        o.building_data = Some(bd);
        o.set_team_and_owner(Team::GLA, Some(1), &mut logic.ownership_events);
        o
    });

    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::NotPossible,
        "FROM_PLAYER must reject hide-garrison whose apparent controller is the original non-enemy owner"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            false,
        ),
        CanAttackResult::Possible,
        "AI/script attacks ignore apparent-controller hide"
    );
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTargetForced,
            true,
        ),
        CanAttackResult::Possible,
        "force attack skips leftover apparent_controller_blocks_player"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .apply_object_panel_flag("Player Targetable", true);
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "SCRIPT_TARGETABLE admits player attack on hidden garrison"
    );
    logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .set_script_targetable(false);
    if let Some(bd) = logic
        .objects
        .get_mut(&ObjectId(4302))
        .unwrap()
        .building_data
        .as_mut()
    {
        bd.hide_garrisoned_state = false;
    }
    assert_eq!(
        logic.get_able_to_attack_specific_object(
            ObjectId(4301),
            ObjectId(4302),
            AbleToAttackType::NewTarget,
            true,
        ),
        CanAttackResult::Possible,
        "visible occupant-owned garrison stays player-attackable"
    );
}

#[cfg(test)]
mod mood_matrix_cluster {
    use super::*;
    use crate::game_logic::{
        GameLogic, KindOf, Object, ObjectId, Player, Team, ThingTemplate,
    };
    use crate::game_logic::mood_action_adjust::{ACTION_OK, ACTION_TO_IDLE, AFFECT_RANGE_IGNORE_ALL};

    /// Cluster proof for hq-24ekcg (+ human/mob exemptions used by hq-5ep2s callers):
    /// controlling PlayerType and IGNORED_IN_GUI infantry force ACTION_OK.
    #[test]
    fn ai_update_cluster_mood_matrix_human_and_mob_exemptions() {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "USA AI", false));
        logic.add_player(Player::new(2, Team::USA, "Human", true));

        let mut ai_t = ThingTemplate::new("MoodAiTank");
        ai_t.set_authored_ai_update_interface(Some(true));
        ai_t.add_kind_of(KindOf::Vehicle);
        let ai_id = ObjectId(5101);
        logic.objects.insert(ai_id, {
            let mut o = Object::new(ai_t, ai_id, Team::USA);
            o.owner_player_id = Some(1);
            o.ai_attitude = -2; // Sleep would otherwise force idle on Attack
            o
        });

        let sleep_attack = logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack);
        assert_eq!(
            sleep_attack & ACTION_TO_IDLE,
            ACTION_TO_IDLE,
            "AI sleep mood must rewrite Attack to idle"
        );

        // Human controller exemption.
        if let Some(o) = logic.objects.get_mut(&ai_id) {
            o.owner_player_id = Some(2);
        }
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Attack),
            ACTION_OK,
            "human controller must keep ACTION_OK regardless of Sleep"
        );

        // Mob infantry exemption (Infantry + IGNORED_IN_GUI) under AI controller.
        let mut mob_t = ThingTemplate::new("MoodMob");
        mob_t.set_authored_ai_update_interface(Some(true));
        mob_t.add_kind_of(KindOf::Infantry);
        mob_t.add_kind_of(KindOf::IgnoredInGui);
        let mob_id = ObjectId(5102);
        logic.objects.insert(mob_id, {
            let mut o = Object::new(mob_t, mob_id, Team::USA);
            o.owner_player_id = Some(1);
            o.ai_attitude = -2;
            o
        });
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(mob_id, MoodMatrixAction::Move),
            ACTION_OK,
            "IGNORED_IN_GUI infantry must skip mood rewrite"
        );

        // No controller → ACTION_OK default.
        if let Some(o) = logic.objects.get_mut(&ai_id) {
            o.owner_player_id = None;
            o.ai_attitude = 2;
        }
        assert_eq!(
            logic.get_mood_matrix_action_adjustment(ai_id, MoodMatrixAction::Idle),
            ACTION_OK
        );
        let _ = AFFECT_RANGE_IGNORE_ALL; // keep import used if attitude paths change
    }
}
