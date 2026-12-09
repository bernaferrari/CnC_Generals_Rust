//! Shared cave containment state (C++ `CaveSystem` + `CaveContain`).
//!
//! Caves share a `TunnelTracker`-style pool keyed by `CaveIndex`, not by
//! player. First occupant defects every connected cave; last occupant leaving
//! restores `m_originalTeam`. Destroying the last entrance cave-in-kills the
//! pool (`CaveContain::onDie` + `TunnelTracker::onTunnelDestroyed`). Ranger
//! capture does not kick (`isKickOutOnCapture = false`).

use generals_game_domain::{ObjectId, Team};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// Emit map keys in a stable order. The contained and cave ID lists preserve
// their gameplay insertion order.
fn serialize_ordered_map<S, K, V>(map: &HashMap<K, V>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
    K: Ord + Serialize,
    V: Serialize,
{
    use serde::ser::SerializeMap;
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    let mut output = serializer.serialize_map(Some(entries.len()))?;
    for (key, value) in entries {
        output.serialize_entry(key, value)?;
    }
    output.end()
}

/// Capacity of a world whose GameData was never admitted (synthetic fixtures).
/// Production worlds always install the session's authored MaxTunnelCapacity.
const UNADMITTED_GAMEDATA_CAPACITY: i32 = 10;

/// C++ `TunnelTracker::onTunnelDestroyed` result for one CaveIndex.
#[derive(Debug, Clone, Default)]
pub struct CaveDestroyedOutcome {
    pub cave_in: bool,
    pub cave_in_units: Vec<ObjectId>,
    pub remapped_to: Option<ObjectId>,
}

/// First-occupant / last-empty capture transitions (CaveContain.cpp:254-336).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaveCaptureEvent {
    None,
    FirstOccupant(Team),
    LastEmpty,
}

/// Per-object CaveContain wire payload. Field order is positional bincode
/// compatibility across the Main snapshot boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaveContainSnapshot {
    pub needs_build_complete: bool,
    pub cave_index: i32,
}

/// Shared contain state for one CaveIndex.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaveNetwork {
    pub contained: Vec<ObjectId>,
    #[serde(serialize_with = "serialize_ordered_map")]
    pub entry_cave: HashMap<u32, ObjectId>,
    pub cave_ids: Vec<ObjectId>,
    pub controlling_team: Option<Team>,
}

/// Live cave state shared by entrances with the same CaveIndex.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CaveSystem {
    /// Session definition; never serialized with mutable tracker state.
    #[serde(skip)]
    capacity: Option<i32>,
    pub enters: u32,
    pub exits: u32,
    pub cross_exits: u32,
    pub caves_destroyed: u32,
    pub cave_ins: u32,
    pub cave_in_kills: u32,
    pub captures: u32,
    pub index_switches: u32,
    #[serde(serialize_with = "serialize_ordered_map")]
    networks: HashMap<i32, CaveNetwork>,
    #[serde(serialize_with = "serialize_ordered_map")]
    cave_index_of: HashMap<u32, i32>,
}

impl CaveSystem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        let capacity = self.capacity;
        *self = Self::default();
        self.capacity = capacity;
    }

    pub fn set_capacity(&mut self, capacity: i32) {
        self.capacity = Some(capacity);
    }

    pub fn capacity(&self) -> i32 {
        self.capacity.unwrap_or(UNADMITTED_GAMEDATA_CAPACITY)
    }

    /// Replace this tracker with saved state while preserving the receiving
    /// world's effective session capacity. Capacity is session definition,
    /// never serialized mutable tracker state.
    pub fn restore_from(&mut self, other: Self) {
        let capacity = self.capacity();
        *self = other;
        self.set_capacity(capacity);
    }

    pub fn index_of(&self, cave: ObjectId) -> Option<i32> {
        self.cave_index_of.get(&cave.0).copied()
    }

    pub fn network(&self, index: i32) -> Option<&CaveNetwork> {
        self.networks.get(&index)
    }
    pub fn networks(&self) -> impl Iterator<Item = (i32, &CaveNetwork)> {
        self.networks
            .iter()
            .map(|(&index, network)| (index, network))
    }

    fn network_mut(&mut self, index: i32) -> &mut CaveNetwork {
        self.networks.entry(index).or_default()
    }

    pub fn contain_count(&self, index: i32) -> usize {
        self.networks
            .get(&index)
            .map(|n| n.contained.len())
            .unwrap_or(0)
    }

    pub fn has_capacity(&self, index: i32) -> bool {
        i64::try_from(self.contain_count(index)).unwrap_or(i64::MAX) < i64::from(self.capacity())
    }

    pub fn contained_for_index(&self, index: i32) -> Vec<ObjectId> {
        self.networks
            .get(&index)
            .map(|n| n.contained.clone())
            .unwrap_or_default()
    }

    pub fn cave_ids_for_index(&self, index: i32) -> Vec<ObjectId> {
        self.networks
            .get(&index)
            .map(|n| n.cave_ids.clone())
            .unwrap_or_default()
    }

    pub fn is_in_network(&self, index: i32, unit_id: ObjectId) -> bool {
        self.networks
            .get(&index)
            .map(|n| n.contained.contains(&unit_id))
            .unwrap_or(false)
    }

    pub fn index_holding_unit(&self, unit_id: ObjectId) -> Option<i32> {
        for (idx, net) in &self.networks {
            if net.contained.contains(&unit_id) {
                return Some(*idx);
            }
        }
        None
    }

    /// C++ `CaveContain::onBuildComplete` → `registerNewCave` + `onTunnelCreated`.
    pub fn register_cave(&mut self, cave: ObjectId, index: i32) {
        self.cave_index_of.insert(cave.0, index);
        let net = self.network_mut(index);
        if !net.cave_ids.contains(&cave) {
            net.cave_ids.push(cave);
        }
    }

    /// C++ `CaveSystem::canSwitchIndexToIndex` + `CaveContain::tryToSetCaveIndex`.
    pub fn try_set_cave_index(&mut self, cave: ObjectId, new_index: i32) -> bool {
        let Some(old) = self.cave_index_of.get(&cave.0).copied() else {
            return false;
        };
        if !self.can_switch_index_to_index(old, new_index) {
            return false;
        }
        if let Some(net) = self.networks.get_mut(&old) {
            net.cave_ids.retain(|id| *id != cave);
        }
        self.cave_index_of.insert(cave.0, new_index);
        let net = self.network_mut(new_index);
        if !net.cave_ids.contains(&cave) {
            net.cave_ids.push(cave);
        }
        self.index_switches = self.index_switches.saturating_add(1);
        true
    }

    pub fn can_switch_index_to_index(&self, old_index: i32, new_index: i32) -> bool {
        self.contain_count(old_index) == 0 && self.contain_count(new_index) == 0
    }

    pub fn record_enter(
        &mut self,
        index: i32,
        unit_id: ObjectId,
        entry_cave: ObjectId,
        rider_team: Team,
    ) -> (bool, CaveCaptureEvent) {
        if self.is_in_network(index, unit_id) {
            return (true, CaveCaptureEvent::None);
        }
        if !self.has_capacity(index) {
            return (false, CaveCaptureEvent::None);
        }
        let was_empty = self.contain_count(index) == 0;
        self.enters = self.enters.saturating_add(1);
        let event = if was_empty {
            self.captures = self.captures.saturating_add(1);
            CaveCaptureEvent::FirstOccupant(rider_team)
        } else {
            CaveCaptureEvent::None
        };
        let net = self.network_mut(index);
        net.contained.push(unit_id);
        net.entry_cave.insert(unit_id.0, entry_cave);
        if was_empty {
            net.controlling_team = Some(rider_team);
        }
        (true, event)
    }

    pub fn record_exit(
        &mut self,
        index: i32,
        unit_id: ObjectId,
        exit_cave: ObjectId,
    ) -> (Option<ObjectId>, CaveCaptureEvent) {
        let net = match self.networks.get_mut(&index) {
            Some(n) => n,
            None => return (None, CaveCaptureEvent::None),
        };
        let Some(pos) = net.contained.iter().position(|&id| id == unit_id) else {
            return (None, CaveCaptureEvent::None);
        };
        net.contained.remove(pos);
        let entry = net.entry_cave.remove(&unit_id.0);
        self.exits = self.exits.saturating_add(1);
        if let Some(entry_id) = entry {
            if entry_id != exit_cave {
                self.cross_exits = self.cross_exits.saturating_add(1);
            }
        }
        let event = if net.contained.is_empty() {
            net.controlling_team = None;
            CaveCaptureEvent::LastEmpty
        } else {
            CaveCaptureEvent::None
        };
        (entry, event)
    }

    /// C++ `CaveContain::onDie` → `unregisterCave` + `onTunnelDestroyed`.
    pub fn on_cave_destroyed(&mut self, dead_cave: ObjectId) -> CaveDestroyedOutcome {
        self.caves_destroyed = self.caves_destroyed.saturating_add(1);
        let Some(index) = self.cave_index_of.remove(&dead_cave.0) else {
            return CaveDestroyedOutcome::default();
        };
        if let Some(net) = self.networks.get_mut(&index) {
            net.cave_ids.retain(|id| *id != dead_cave);
        }
        let remaining = self
            .networks
            .get(&index)
            .and_then(|net| net.cave_ids.first())
            .copied();
        if remaining.is_none() {
            let units = self.contained_for_index(index);
            self.cave_ins = self.cave_ins.saturating_add(1);
            self.cave_in_kills = self.cave_in_kills.saturating_add(units.len() as u32);
            CaveDestroyedOutcome {
                cave_in: true,
                cave_in_units: units,
                remapped_to: None,
            }
        } else {
            let remapped_to = remaining.expect("remaining cave checked above");
            if let Some(net) = self.networks.get_mut(&index) {
                for entry in net.entry_cave.values_mut() {
                    if *entry == dead_cave {
                        *entry = remapped_to;
                    }
                }
            }
            CaveDestroyedOutcome {
                cave_in: false,
                cave_in_units: Vec::new(),
                remapped_to: Some(remapped_to),
            }
        }
    }

    /// TunnelTracker clears the shared list only after all cave-in destroy
    /// callbacks have run, without issuing containment exit callbacks.
    pub fn finish_cave_in(&mut self, index: i32) {
        if let Some(net) = self.networks.get_mut(&index) {
            net.contained.clear();
            net.entry_cave.clear();
            net.controlling_team = None;
        }
    }

    /// Saved passengers in sorted CaveIndex order, preserving each network's
    /// insertion order. XferLoad postprocessing consumes this owned ordering
    /// before mutating object/world membership.
    pub fn postload_passengers_in_index_order(&self) -> Vec<ObjectId> {
        let mut networks: Vec<_> = self.networks.iter().collect();
        networks.sort_by_key(|(index, _)| *index);
        networks
            .into_iter()
            .flat_map(|(_, network)| network.contained.iter().copied())
            .collect()
    }

    /// Validate every saved postload passenger before Main mutates object,
    /// partition, AI-group, pathfinder, or drawable membership.
    pub fn validate_postload_objects(
        &self,
        mut contains_object: impl FnMut(ObjectId) -> bool,
    ) -> Result<(), String> {
        for id in self.postload_passengers_in_index_order() {
            if !contains_object(id) {
                return Err(format!("cave tracker postload object {} missing", id.0));
            }
        }
        Ok(())
    }

    /// Validate registered CaveContain indices in the caller's object order.
    /// An unregistered object is legal; a registered mismatch is corrupt.
    pub fn validate_registered_indices(
        &self,
        entries: impl IntoIterator<Item = (ObjectId, i32)>,
    ) -> Result<(), String> {
        for (object_id, cave_index) in entries {
            if self
                .index_of(object_id)
                .is_some_and(|registered| registered != cave_index)
            {
                return Err("CaveContain index disagrees with its registered tracker".into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_cave_maps_are_ordered_without_reordering_tracker_lists() {
        fn populated(reverse: bool) -> CaveSystem {
            let mut system = CaveSystem::new();
            let indices: Vec<i32> = if reverse {
                (0..32).rev().collect()
            } else {
                (0..32).collect()
            };
            for index in indices {
                let first = ObjectId(100 + index as u32 * 2);
                let second = ObjectId(first.0 + 1);
                system.register_cave(second, index * 2);
                system.register_cave(first, index * 2);
                assert!(
                    system
                        .record_enter(index * 2, ObjectId(1000 + index as u32), second, Team::USA)
                        .0
                );
                assert!(
                    system
                        .record_enter(index * 2, ObjectId(2000 + index as u32), first, Team::USA)
                        .0
                );
            }
            system
        }

        let first = populated(false);
        let second = populated(true);
        let bytes = generals_save::codec::encode(&first).unwrap();
        assert_eq!(bytes, generals_save::codec::encode(&second).unwrap());
        let mut restored: CaveSystem = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(
            restored.cave_ids_for_index(0),
            vec![ObjectId(101), ObjectId(100)]
        );
        assert_eq!(
            restored.contained_for_index(0),
            vec![ObjectId(1000), ObjectId(2000)]
        );
        assert!(restored.network(1).is_none());
        let outcome = restored.on_cave_destroyed(ObjectId(101));
        assert_eq!(outcome.remapped_to, Some(ObjectId(100)));
        assert_eq!(
            restored.record_exit(0, ObjectId(1000), ObjectId(100)).0,
            Some(ObjectId(100))
        );
    }

    #[test]
    fn first_occupant_captures_and_last_empty_uncaptures() {
        // C++ CaveContain.cpp:254-336 recalcApparentControllingPlayer.
        let mut sys = CaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 3);
        sys.register_cave(b, 3);
        let (ok, ev) = sys.record_enter(3, u, a, Team::USA);
        assert!(ok);
        assert_eq!(ev, CaveCaptureEvent::FirstOccupant(Team::USA));
        assert_eq!(sys.network(3).unwrap().controlling_team, Some(Team::USA));
        let (_, ev) = sys.record_exit(3, u, b);
        assert_eq!(ev, CaveCaptureEvent::LastEmpty);
        assert!(sys.network(3).unwrap().controlling_team.is_none());
    }

    #[test]
    fn same_index_shares_inventory_and_set_cave_index_switches_empty() {
        // C++ CaveContain.cpp:43-47,236-249; ScriptActions.cpp:5063 SET_CAVE_INDEX.
        let mut sys = CaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 0);
        sys.register_cave(b, 0);
        assert!(sys.record_enter(0, u, a, Team::GLA).0);
        assert!(sys.is_in_network(0, u));
        assert!(!sys.try_set_cave_index(b, 1));
        assert!(!sys.try_set_cave_index(a, 0));
        let _ = sys.record_exit(0, u, b);
        assert!(sys.try_set_cave_index(a, 0));
        assert_eq!(sys.cave_ids_for_index(0), vec![b, a]);
        assert!(sys.try_set_cave_index(b, 1));
        assert_eq!(sys.index_of(b), Some(1));
        assert_eq!(sys.index_switches, 2);
    }

    #[test]
    fn last_cave_destroy_caves_in() {
        // C++ CaveContain.cpp:197-211 + TunnelTracker.cpp:187-220.
        let mut sys = CaveSystem::new();
        let a = ObjectId(1);
        let b = ObjectId(2);
        let u = ObjectId(10);
        sys.register_cave(a, 0);
        sys.register_cave(b, 0);
        assert!(sys.record_enter(0, u, a, Team::USA).0);
        let keep = sys.on_cave_destroyed(a);
        assert!(!keep.cave_in);
        assert_eq!(keep.remapped_to, Some(b));
        let last = sys.on_cave_destroyed(b);
        assert!(last.cave_in);
        assert_eq!(last.cave_in_units, vec![u]);
        assert_eq!(sys.contained_for_index(0), vec![u]);
        assert_eq!(sys.exits, 0);
        sys.finish_cave_in(0);
        assert!(sys.contained_for_index(0).is_empty());
        assert_eq!(sys.exits, 0);
        assert_eq!(sys.cave_ins, 1);
        assert_eq!(sys.cave_in_kills, 1);
    }

    #[test]
    fn restore_from_preserves_receiving_capacity() {
        let mut receiving = CaveSystem::new();
        receiving.set_capacity(2);
        let mut incoming = CaveSystem::new();
        incoming.set_capacity(9);
        incoming.register_cave(ObjectId(20), 5);
        assert!(
            incoming
                .record_enter(5, ObjectId(30), ObjectId(20), Team::USA)
                .0
        );

        receiving.restore_from(incoming);

        assert_eq!(receiving.capacity(), 2);
        assert_eq!(receiving.cave_ids_for_index(5), vec![ObjectId(20)]);
        assert_eq!(receiving.contained_for_index(5), vec![ObjectId(30)]);
    }

    #[test]
    fn postload_passengers_are_sorted_by_index_without_sorting_network_lists() {
        let mut system = CaveSystem::new();
        system.register_cave(ObjectId(20), 7);
        system.register_cave(ObjectId(10), -2);
        assert!(
            system
                .record_enter(7, ObjectId(130), ObjectId(20), Team::USA)
                .0
        );
        assert!(
            system
                .record_enter(7, ObjectId(120), ObjectId(20), Team::USA)
                .0
        );
        assert!(
            system
                .record_enter(-2, ObjectId(140), ObjectId(10), Team::USA)
                .0
        );

        assert_eq!(
            system.postload_passengers_in_index_order(),
            vec![ObjectId(140), ObjectId(130), ObjectId(120)]
        );
    }

    #[test]
    fn validate_postload_objects_preserves_missing_object_error() {
        let mut system = CaveSystem::new();
        system.register_cave(ObjectId(20), 5);
        assert!(
            system
                .record_enter(5, ObjectId(30), ObjectId(20), Team::USA)
                .0
        );

        assert!(
            system
                .validate_postload_objects(|id| id == ObjectId(30))
                .is_ok()
        );
        assert_eq!(
            system.validate_postload_objects(|_| false).unwrap_err(),
            "cave tracker postload object 30 missing"
        );
    }

    #[test]
    fn validate_registered_indices_rejects_only_registered_mismatches() {
        let mut system = CaveSystem::new();
        system.register_cave(ObjectId(20), 5);

        assert!(
            system
                .validate_registered_indices([(ObjectId(20), 5), (ObjectId(21), 8)])
                .is_ok()
        );
        assert_eq!(
            system
                .validate_registered_indices([(ObjectId(20), 8)])
                .unwrap_err(),
            "CaveContain index disagrees with its registered tracker"
        );
    }
}
