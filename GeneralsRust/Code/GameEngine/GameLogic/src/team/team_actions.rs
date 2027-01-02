// Transfer, kill, membership, and vision sharing
//
// Split from `team.rs` for module-size parity.
// Observable behavior is unchanged.

impl Team {

    fn is_default_team_for_controller(&self) -> bool {
        let Some(controller_id) = self.controlling_player_id else {
            return false;
        };
        let __player_list_arc = player_list();
        let Ok(players) = __player_list_arc.read() else {
            return false;
        };
        let Some(player_arc) = players.get_player(controller_id as Int).cloned() else {
            return false;
        };
        let Ok(player) = player_arc.read() else {
            return false;
        };
        let Some(default_team) = player.get_default_team() else {
            return false;
        };
        let Ok(default_team_guard) = default_team.read() else {
            return false;
        };
        default_team_guard.get_id() == self.id
    }

    // Member management
    pub fn add_member(&mut self, object_id: ObjectID) {
        if !self.members.contains(&object_id) {
            // CPP Object.cpp:853 prepends a newly admitted team member.
            // An existing member stays in place, as isInList prevents relinking.
            self.members.insert(0, object_id);
            // C++ DLINK insert does not touch m_curUnits; Team::updateState recounts.
        }
    }

    pub fn remove_member(&mut self, object_id: ObjectID) {
        self.members.retain(|&id| id != object_id);
        // C++ DLINK unlink does not touch m_curUnits; Team::updateState recounts.
    }

    pub fn get_members(&self) -> &[ObjectID] {
        &self.members
    }

    pub fn get_member_count(&self) -> usize {
        self.members.len()
    }

    pub fn has_member(&self, object_id: ObjectID) -> bool {
        self.members.contains(&object_id)
    }
}
