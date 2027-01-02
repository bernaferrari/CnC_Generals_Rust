impl Team {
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
