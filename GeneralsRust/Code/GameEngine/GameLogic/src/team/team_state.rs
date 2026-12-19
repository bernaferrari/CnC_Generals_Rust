// Sighted state, update_state, and relationship overrides
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

fn host_hook_member_ids(q: &crate::scripting::HostScriptQuery, team_name: &str) -> Vec<u32> {
    q.host_script_team_member_ids(team_name)
}

fn host_hook_member_count(q: &crate::scripting::HostScriptQuery, team_name: &str) -> Int {
    host_hook_member_ids(q, team_name).len() as Int
}

fn host_hook_live_count(q: &crate::scripting::HostScriptQuery, team_name: &str) -> Int {
    host_hook_member_ids(q, team_name)
        .into_iter()
        .filter_map(|id| q.host_script_query_object_by_id(id))
        .filter(|obj| obj.alive && !obj.effectively_dead)
        .count() as Int
}

fn host_object_counts_as_team_ai(obj: &crate::scripting::HostScriptQueryObject) -> bool {
    // C++ Team::updateState OnIdle only counts members with AIUpdateInterface.
    !obj.kind_structure && !obj.kind_projectile && !obj.kind_inert && !obj.kind_mine
}

fn host_hook_idle_state(q: &crate::scripting::HostScriptQuery, team_name: &str) -> (bool, bool) {
    let mut is_idle = true;
    let mut any_alive = false;
    for id in host_hook_member_ids(q, team_name) {
        let Some(obj) = q.host_script_query_object_by_id(id) else {
            continue;
        };
        if !obj.alive || obj.effectively_dead {
            continue;
        }
        if !host_object_counts_as_team_ai(&obj) {
            continue;
        }
        any_alive = true;
        if !obj.idle {
            is_idle = false;
        }
    }
    (is_idle, any_alive)
}

fn host_hook_is_enemy(
    looker: &crate::scripting::HostScriptQueryObject,
    cand: &crate::scripting::HostScriptQueryObject,
) -> bool {
    if !looker.owner_player.is_empty()
        && looker.owner_player.eq_ignore_ascii_case(&cand.owner_player)
    {
        return false;
    }
    const HOST_NEUTRAL_TEAM: u32 = 3;
    if looker.team == HOST_NEUTRAL_TEAM || cand.team == HOST_NEUTRAL_TEAM {
        return false;
    }
    looker.team != cand.team
}

fn host_hook_enemy_sighted(q: &crate::scripting::HostScriptQuery, team_name: &str) -> (bool, bool) {
    let members = host_hook_member_ids(q, team_name);
    let mut candidates = members.clone();
    for faction in 0..4 {
        candidates.extend(q.host_script_team_unit_ids(faction));
    }
    candidates.sort_unstable();
    candidates.dedup();

    let mut any_alive = false;
    for mid in &members {
        let Some(looker) = q.host_script_query_object_by_id(*mid) else {
            continue;
        };
        if !looker.alive || looker.effectively_dead {
            continue;
        }
        any_alive = true;
        let range_sq = looker.vision_range * looker.vision_range;
        for cid in &candidates {
            if *cid == looker.id {
                continue;
            }
            let Some(cand) = q.host_script_query_object_by_id(*cid) else {
                continue;
            };
            if !cand.alive || cand.effectively_dead {
                continue;
            }
            let dx = cand.x - looker.x;
            let dz = cand.z - looker.z;
            if dx * dx + dz * dz > range_sq {
                continue;
            }
            if host_hook_is_enemy(&looker, &cand) {
                return (true, true);
            }
        }
    }
    (false, any_alive)
}

impl Team {
    fn compute_enemy_sighted_state(&self) -> (Bool, Bool) {
        let Some(partition) = ThePartitionManager::get() else {
            return (false, false);
        };

        let mut any_alive_in_team = false;
        for &object_id in &self.members {
            let Some(found_enemy) = OBJECT_REGISTRY
                .with_object(object_id, |source| {
                    if source.is_effectively_dead() {
                        return None;
                    }
                    any_alive_in_team = true;

                    let source_pos = *source.get_position();
                    let vision_range = source.get_vision_range();
                    let source_off_map = source.is_off_map();

                    for candidate_id in partition.get_objects_in_range(&source_pos, vision_range) {
                        if candidate_id == object_id {
                            continue;
                        }
                        let is_enemy = OBJECT_REGISTRY
                            .with_object(candidate_id, |candidate| {
                                if candidate.is_effectively_dead() {
                                    return false;
                                }
                                if candidate.is_off_map() != source_off_map {
                                    return false;
                                }

                                // C++ Team.cpp:1823-1833: ALLOW_ENEMIES + Alive + SameMapStatus only.
                                // PartitionFilterStealthedAndUndetected exists in C++ and is unused here.
                                source.relationship_to(candidate) == Relationship::Enemies
                            })
                            .unwrap_or(false);
                        if is_enemy {
                            return Some(true);
                        }
                    }
                    Some(false)
                })
                .flatten()
            else {
                continue;
            };
            if found_enemy {
                return (true, true);
            }
        }

        (false, any_alive_in_team)
    }

    /// Check if team was just created
    pub fn is_created(&self) -> Bool {
        self.script_state.created
    }

    /// Note that a team member entered/exited trigger area
    pub fn set_entered_exited(&mut self) {
        self.script_state.entered_or_exited = true;
    }

    /// Check if member entered/exited trigger area
    pub fn did_enter_or_exit(&self) -> Bool {
        self.script_state.entered_or_exited
    }

    /// Standalone update adapter. The factory is borrowed here, so the caller
    /// delivers collected effects after its team and factory guards end.
    pub fn update_state(&mut self, q: &crate::scripting::HostScriptQuery) {
        let Some(world) = q.world() else {
            return;
        };
        let registry = world.object_registry();
        let registry_empty = registry.is_empty();
        let host_census = registry_empty && q.host_script_query_has_any();
        let mut step = TeamStateStep::Start;
        while step != TeamStateStep::Done {
            let mut observation = TeamStateObservation::default();
            match step {
                TeamStateStep::AfterCreate if !self.script_on_destroyed.is_empty() => {
                    observation.member_count = if host_census {
                        host_hook_member_count(q, self.name.as_str())
                    } else {
                        self.members.len() as Int
                    };
                }
                TeamStateStep::Sighted if self.needs_enemy_sighting_observation(&step) => {
                    (observation.enemy_sighted, observation.any_live_member) = if host_census {
                        host_hook_enemy_sighted(q, self.name.as_str())
                    } else {
                        crate::system::engine_stores::with_world_services(world, || {
                            self.compute_enemy_sighted_state()
                        })
                    };
                }
                TeamStateStep::Destroyed if !self.script_on_destroyed.is_empty() => {
                    observation.live_count = if host_census {
                        host_hook_live_count(q, self.name.as_str())
                    } else if registry_empty {
                        // Preserve standalone behavior for lists without a registry or host census.
                        self.members.len() as Int
                    } else {
                        self.members
                            .iter()
                            .filter(|&&id| {
                                registry.with_object(id, |object| !object.is_effectively_dead())
                                    == Some(true)
                            })
                            .count() as Int
                    };
                }
                TeamStateStep::Idle if !self.script_on_idle.is_empty() => {
                    (observation.all_ai_idle, observation.any_live_ai) = if host_census {
                        host_hook_idle_state(q, self.name.as_str())
                    } else {
                        let statuses = self.members.iter().filter_map(|&id| {
                            registry
                                .with_object(id, |object| {
                                    (!object.is_effectively_dead()
                                        && object.get_ai_update_interface().is_some())
                                    .then(|| object.is_idle())
                                })
                                .flatten()
                        });
                        statuses.fold((true, false), |(all_idle, _), idle| {
                            (all_idle && idle, true)
                        })
                    };
                }
                _ => {}
            }
            if let Some(script) = self.advance_owned_state(&mut step, observation) {
                queue_team_script_event(world, self.id, &script);
            }
        }
    }

    pub(crate) fn has_object_death_script(&self) -> bool {
        !self.script_on_unit_destroyed.is_empty()
    }

    /// Script named by this team's template for a member's onDie callback.
    /// The driving world executes it after releasing the Team borrow.
    pub fn object_death_script(&self) -> Option<&str> {
        let name = self.script_on_unit_destroyed.as_str();
        (!name.is_empty() && name != "<none>").then_some(name)
    }

    pub(crate) fn notify_team_of_object_death(
        &self,
        world: &crate::system::engine_stores::WorldServices,
    ) {
        queue_team_script_event(world, self.id, self.script_on_unit_destroyed.as_str());
    }

    /// Get relationship with another team
    /// Matches C++ Team.cpp:1447 Team::getRelationship
    pub fn get_relationship(&self, that_team: &Team) -> Relationship {
        // C++ Team.cpp:1447-1474 checks the override maps first with no same-team
        // shortcut: a scripted override targeting a same-TeamID team must win.
        // Check for team-specific relationship override first
        if let Some(ref relations) = self.team_relations {
            if let Some(&relationship) = relations.map.get(&that_team.get_id()) {
                return relationship;
            }
        }

        // Check for player-specific override
        if let Some(ref player_relations) = self.player_relations {
            if let Some(that_player_id) = that_team.get_controlling_player_id() {
                if let Some(&relationship) = player_relations.get(&(that_player_id as Int)) {
                    return relationship;
                }
            }
        }

        // Fall back to controlling player's relationship with that team.
        if let Some(my_player_id) = self.get_controlling_player_id() {
            let __player_list_arc = player_list();
            if let Ok(players) = __player_list_arc.read() {
                if let Some(my_player_arc) = players.get_player(my_player_id as Int).cloned() {
                    if let Ok(my_player) = my_player_arc.read() {
                        return my_player.get_relationship_with_team(that_team);
                    }
                }
            }
        }

        Relationship::Neutral
    }

    /// Get relationship between this team and a player
    pub fn get_relationship_with_player(&self, player_index: Int) -> Relationship {
        // Check for player-specific override
        if let Some(ref player_relations) = self.player_relations {
            if let Some(&relationship) = player_relations.get(&player_index) {
                return relationship;
            }
        }

        if let Some(my_player_id) = self.get_controlling_player_id() {
            let __player_list_arc = player_list();
            if let Ok(players) = __player_list_arc.read() {
                if let (Some(my_player_arc), Some(that_player_arc)) = (
                    players.get_player(my_player_id as Int).cloned(),
                    players.get_player(player_index).cloned(),
                ) {
                    if let (Ok(my_player), Ok(that_player)) =
                        (my_player_arc.read(), that_player_arc.read())
                    {
                        return my_player.get_relationship(&that_player);
                    }
                }
            }
        }

        Relationship::Neutral
    }

    /// Set override team relationship
    pub fn set_override_team_relationship(&mut self, team_id: TeamID, relationship: Relationship) {
        if team_id == TEAM_ID_INVALID {
            return;
        }
        if self.team_relations.is_none() {
            self.team_relations = Some(TeamRelationMap::new());
        }
        if let Some(ref mut relations) = self.team_relations {
            relations.map.insert(team_id, relationship);
            if let Some(ref flag) = self.factory_has_relationship_overrides {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    /// Remove override team relationship
    pub fn remove_override_team_relationship(&mut self, team_id: TeamID) -> Bool {
        if let Some(ref mut relations) = self.team_relations {
            if relations.map.is_empty() {
                return false;
            }
            if team_id == TEAM_ID_INVALID {
                relations.map.clear();
                return true;
            }
            relations.map.remove(&team_id).is_some()
        } else {
            false
        }
    }

    /// Clear all team-to-team relationship overrides.
    /// Matches C++ Team::removeOverrideTeamRelationship(NULL) behavior.
    pub fn clear_override_team_relationships(&mut self) {
        if let Some(ref mut relations) = self.team_relations {
            relations.map.clear();
        }
    }

    /// Set override player relationship
    pub fn set_override_player_relationship(
        &mut self,
        player_index: Int,
        relationship: Relationship,
    ) {
        if player_index == PLAYER_INDEX_INVALID {
            return;
        }
        if self.player_relations.is_none() {
            self.player_relations = Some(HashMap::new());
        }
        if let Some(ref mut relations) = self.player_relations {
            relations.insert(player_index, relationship);
            if let Some(ref flag) = self.factory_has_relationship_overrides {
                flag.store(true, std::sync::atomic::Ordering::Release);
            }
        }
    }

    pub(crate) fn has_any_relationship_override(&self) -> bool {
        self.team_relations
            .as_ref()
            .is_some_and(|relations| !relations.map.is_empty())
            || self
                .player_relations
                .as_ref()
                .is_some_and(|relations| !relations.is_empty())
    }

    pub(crate) fn bind_factory_override_flag(
        &mut self,
        flag: Arc<std::sync::atomic::AtomicBool>,
    ) {
        if self.has_any_relationship_override() {
            flag.store(true, std::sync::atomic::Ordering::Release);
        }
        self.factory_has_relationship_overrides = Some(flag);
    }

    /// Remove override player relationship
    pub fn remove_override_player_relationship(&mut self, player_index: Int) -> Bool {
        if let Some(ref mut relations) = self.player_relations {
            if relations.is_empty() {
                return false;
            }
            if player_index == PLAYER_INDEX_INVALID {
                relations.clear();
                return true;
            }
            relations.remove(&player_index).is_some()
        } else {
            false
        }
    }

    /// Clear all team-to-player relationship overrides.
    /// Matches C++ Team::removeOverridePlayerRelationship(NULL) behavior.
    pub fn clear_override_player_relationships(&mut self) {
        if let Some(ref mut relations) = self.player_relations {
            relations.clear();
        }
    }

    /// Explicit `m_teamRelations` / `m_playerRelations` only (C++ Team.cpp:1449-1471).
    /// Does not fall back to the controlling player's relationship.
    pub fn override_relationship_with_team(&self, that_team: &Team) -> Option<Relationship> {
        if let Some(ref relations) = self.team_relations {
            if let Some(&relationship) = relations.map.get(&that_team.get_id()) {
                return Some(relationship);
            }
        }
        if let Some(ref player_relations) = self.player_relations {
            if let Some(that_player_id) = that_team.get_controlling_player_id() {
                if let Some(&relationship) = player_relations.get(&(that_player_id as Int)) {
                    return Some(relationship);
                }
            }
        }
        None
    }

    /// Explicit `m_playerRelations` entry only (TEAM_SET_OVERRIDE_RELATION_TO_PLAYER).
    pub fn override_relationship_with_player(&self, player_index: Int) -> Option<Relationship> {
        self.player_relations
            .as_ref()
            .and_then(|relations| relations.get(&player_index).copied())
    }

    /// Snapshot `m_teamRelations` for Team::xfer / CHUNK_TeamFactory.
    pub fn team_relation_override_pairs(&self) -> Vec<(TeamID, Relationship)> {
        let mut pairs: Vec<(TeamID, Relationship)> = self
            .team_relations
            .as_ref()
            .map(|relations| relations.map.iter().map(|(&id, &rel)| (id, rel)).collect())
            .unwrap_or_default();
        pairs.sort_unstable_by_key(|&(id, _)| id);
        pairs
    }

    /// Snapshot `m_playerRelations` for Team::xfer / CHUNK_TeamFactory.
    pub fn player_relation_override_pairs(&self) -> Vec<(Int, Relationship)> {
        let mut pairs: Vec<(Int, Relationship)> = self
            .player_relations
            .as_ref()
            .map(|relations| relations.iter().map(|(&idx, &rel)| (idx, rel)).collect())
            .unwrap_or_default();
        pairs.sort_unstable_by_key(|&(idx, _)| idx);
        pairs
    }
}

#[cfg(test)]
mod host_query_team_tests {
    use super::*;
    use crate::system::engine_stores::{new_world_services, with_world_services};

    #[test]
    fn team_host_census_reads_the_updating_worlds_snapshot_only() {
        let a = new_world_services();
        let b = new_world_services();
        let mut snap = crate::scripting::HostScriptQuerySnapshot::default();
        snap.team_instance_ids
            .insert("HostQueryTeamTwoWorld".to_string(), vec![11, 12]);
        crate::scripting::HostScriptQuery::of(&a).set_host_script_query_snapshot(snap);
        let engine = crate::scripting::engine::ScriptEngine::new_with_services(&a).unwrap();
        with_world_services(&b, || {
            assert_eq!(
                host_hook_member_count(&engine.host_query(), "HostQueryTeamTwoWorld"),
                2
            );
            assert_eq!(
                host_hook_member_count(
                    &crate::scripting::HostScriptQuery::of(&b),
                    "HostQueryTeamTwoWorld"
                ),
                0
            );
        });
    }

    #[test]
    fn relation_override_pairs_are_sorted_deterministically() {
        let mut team = Team::new(AsciiString::from("test"), 1);
        team.set_override_team_relationship(42, Relationship::Enemies);
        team.set_override_team_relationship(7, Relationship::Allies);
        team.set_override_team_relationship(19, Relationship::Neutral);
        team.set_override_player_relationship(9, Relationship::Enemies);
        team.set_override_player_relationship(2, Relationship::Allies);
        team.set_override_player_relationship(5, Relationship::Neutral);
        assert_eq!(
            team.team_relation_override_pairs(),
            vec![
                (7, Relationship::Allies),
                (19, Relationship::Neutral),
                (42, Relationship::Enemies),
            ]
        );
        assert_eq!(
            team.player_relation_override_pairs(),
            vec![
                (2, Relationship::Allies),
                (5, Relationship::Neutral),
                (9, Relationship::Enemies),
            ]
        );
    }
}
