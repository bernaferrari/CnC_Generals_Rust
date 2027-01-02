impl Team {
    /// Check if team was just created
    pub fn is_created(&self) -> Bool {
        self.script_state.created
    }

    /// Note that a team member entered/exited trigger area
    pub(crate) fn set_entered_exited(&mut self) {
        self.script_state.entered_or_exited = true;
    }

    /// Check if member entered/exited trigger area
    pub fn did_enter_or_exit(&self) -> Bool {
        self.script_state.entered_or_exited
    }

    /// Script named by this team's template for a member's onDie callback.
    /// The driving world executes it after releasing the Team borrow.
    pub fn object_death_script(&self) -> Option<&str> {
        let name = self.script_on_unit_destroyed.as_str();
        (!name.is_empty() && name != "<none>").then_some(name)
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
        if let Some(ref relations) = self.team_relations
            && let Some(&relationship) = relations.map.get(&that_team.get_id()) {
                return Some(relationship);
            }
        if let Some(ref player_relations) = self.player_relations
            && let Some(that_player_id) = that_team.get_controlling_player_id()
                && let Some(&relationship) = player_relations.get(&(that_player_id as Int)) {
                    return Some(relationship);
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
