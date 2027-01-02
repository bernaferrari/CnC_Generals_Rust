//! Borrowed query algorithms shared by explicit host snapshots and migration adapters.
use super::{
    HostScriptQueryObject, HostScriptQuerySnapshot,
};

impl HostScriptQuerySnapshot {
    pub(crate) fn named_unit_id(&self, name: &str) -> Option<u32> {
        if name.is_empty() {
            return None;
        }
        self.named.get(name).copied()
    }

    pub(crate) fn has_any(&self) -> bool {
        !self.named.is_empty()
            || !self.objects.is_empty()
            || !self.team_ids.is_empty()
            || !self.tech_buildings.is_empty()
    }

    pub(crate) fn object_by_id(&self, id: u32) -> Option<&HostScriptQueryObject> {
        self.objects.iter().find(|object| object.id == id)
    }

    pub(crate) fn team_unit_ids(&self, team: u32) -> &[u32] {
        self.team_ids
            .get(&team)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}
