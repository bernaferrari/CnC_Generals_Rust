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
}
