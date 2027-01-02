use super::*;

impl Player {

    /// Get relationship between this player and a team
    /// Checks team override first, then player override, then neutral
    /// Matches C++ Player.cpp:542-572 Player::getRelationship(const Team*)
    pub(crate) fn get_relationship_with_team(&self, that_team: &Team) -> Relationship {
        // Check for team-specific relationship override
        if let Some(ref team_relations) = self.team_relations
            && let Some(&relationship) = team_relations.map.get(&that_team.get_id()) {
                return relationship;
            }

        // Check for player relationship override.
        // C++ Player.cpp:557-568 consults only m_playerRelations: self is normally
        // present as ALLIES (seeded at init per PlayerList.cpp:197) but an explicit
        // override making a player hostile/neutral toward its own team must win.
        if let Some(controlling_player_id) = that_team.get_controlling_player_id()
            && let Some(&relationship) = self
                .player_relations
                .map
                .get(&(controlling_player_id as PlayerIndex))
            {
                return relationship;
            }

        Relationship::Neutral
    }

    /// Set player-to-player relationship by player index.
    /// Thin helper for script actions that only carry resolved player IDs.
    pub fn set_player_relationship_by_index(
        &mut self,
        that_player_index: PlayerIndex,
        relationship: Relationship,
    ) {
        self.player_relations
            .map
            .insert(that_player_index, relationship);
    }

    /// Remove player-to-team relationship override
    /// Matches C++ Player.cpp:618 Player::removeTeamRelationship
    pub(crate) fn remove_team_relationship(&mut self, that_team: &Team) -> Bool {
        if let Some(ref mut team_relations) = self.team_relations {
            team_relations.map.remove(&that_team.get_id()).is_some()
        } else {
            false
        }
    }

    /// Persist-facing read of the live battle-plan counters and the
    /// accumulated bonus block (C++ Player::xfer save side, Player.cpp:4481-4507).
    pub fn battle_plan_persist_state(&self) -> (Int, Int, Int, Option<BattlePlanBonuses>) {
        (
            self.bombard_battle_plans,
            self.hold_the_line_battle_plans,
            self.search_and_destroy_battle_plans,
            self.battle_plan_bonuses,
        )
    }

    /// Restore the xfer'd battle-plan state (Player.cpp:4481-4507). Xfer moves
    /// the numbers only; object-level scalars are re-applied from these
    /// counters by the object restore/transfer paths.
    pub fn restore_battle_plan_persist_state(
        &mut self,
        bombard: Int,
        hold_the_line: Int,
        search_and_destroy: Int,
        bonuses: Option<BattlePlanBonuses>,
    ) {
        self.bombard_battle_plans = bombard;
        self.hold_the_line_battle_plans = hold_the_line;
        self.search_and_destroy_battle_plans = search_and_destroy;
        self.battle_plan_bonuses = bonuses;
    }
}
