//! SpawnBehavior continuation and receiving-world child rebinding.

use super::ObjectSnapshot;
use crate::game_logic::{GameLogic, Object, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::object::spawn_behavior::{SpawnBehaviorContinuation, SpawnBehaviorState};
use generals_sim::object::spawn_point_production_exit::MAX_SPAWN_POINTS;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnBehaviorSnapshot {
    /// Spawn-point exit occupants by slot.
    pub door_state: Vec<Option<ObjectId>>,
    pub runtime: SpawnBehaviorContinuation,
    pub children: Vec<SpawnBehaviorChildSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpawnBehaviorChildSnapshot {
    pub child_id: ObjectId,
    /// A stale C++ m_spawnIDs entry must not bind to a later reused ID.
    pub tombstone: bool,
    /// Exact authored spawn-point slot for Stinger children; None for
    /// ordinary SpawnBehavior children.
    pub slot: Option<u8>,
}

pub(super) fn capture(
    game_logic: &GameLogic,
    object: &Object,
) -> Option<Box<SpawnBehaviorSnapshot>> {
    let child_entries = object.life.spawn_behavior.children();
    if child_entries.is_empty() && !GameLogic::supports_spawn_behavior_child_roster(object) {
        return None;
    }
    // C++ can retain an ID in m_spawnIDs after a removal path that
    // does not call onSpawnDeath. Preserve the ordered entry as an
    // explicit tombstone rather than binding an ID-reused birth.
    let children = child_entries
        .iter()
        .map(|entry| {
            let live_birth = game_logic.host_object(entry.id).is_some_and(|child| {
                object.spawn_behavior_child_birth_matches(entry.id, &entry.birth, child)
            });
            SpawnBehaviorChildSnapshot {
                child_id: entry.id,
                tombstone: !live_birth,
                slot: entry.slot,
            }
        })
        .collect();
    Some(Box::new(SpawnBehaviorSnapshot {
        runtime: object.life.spawn_behavior.capture_continuation(),
        door_state: object
            .life.spawn_behavior
            .spawn_point_exit
            .occupants()
            .iter()
            .map(|entry| {
                entry.as_ref().and_then(|(id, generation)| {
                    game_logic
                        .host_object(*id)
                        .filter(|child| {
                            *generation != 0 && child.display.visual_object_generation == *generation
                        })
                        .map(|_| *id)
                })
            })
            .collect(),
        children,
    }))
}

/// Validate the ordered child identities against detached snapshot records
/// before SnapshotBuilder replaces any live Object in the receiving world.
pub(super) fn preflight(
    snapshots: &BTreeMap<ObjectId, ObjectSnapshot>,
    receiving: &GameLogic,
) -> SaveLoadResult<()> {
    for (&parent_id, parent) in snapshots {
        let supported = receiving
            .supported_spawn_behavior_child_template(&parent.template_name)
            .map_err(|()| {
                SaveLoadError::Corrupted(format!(
                    "SpawnBehavior template name {} is ambiguous in the receiving catalog",
                    parent.template_name
                ))
            })?
            .is_some();
        let Some(roster) = &parent.spawn_behavior else {
            if supported {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster section omits supported producer {}",
                    parent_id.0
                )));
            }
            continue;
        };
        if !supported {
            return Err(SaveLoadError::Corrupted(format!(
                "unsupported SpawnBehavior roster producer {}",
                parent_id.0
            )));
        }
        let is_stinger = receiving.spawn_behavior_parent_uses_spawn_points(&parent.template_name);
        let runtime = &roster.runtime;
        if !runtime.spawn_template_name.is_empty()
            && !receiving
                .definitions.templates
                .contains_key(&runtime.spawn_template_name)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster template '{}' is missing",
                runtime.spawn_template_name
            )));
        }
        let occupants = &roster.door_state;
        if runtime.frames_to_wait > 15 || occupants.len() > MAX_SPAWN_POINTS {
            return Err(SaveLoadError::Corrupted(
                "invalid SpawnPoint door state".into(),
            ));
        }
        let mut occupied_ids = HashSet::new();
        for id in occupants.iter().flatten() {
            let id = *id;
            if id == parent_id || !occupied_ids.insert(id) || !snapshots.contains_key(&id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "invalid SpawnPoint occupant {}",
                    id.0
                )));
            }
        }
        let mut live_stinger_slots = HashSet::new();
        let mut live_children = HashSet::new();
        for child_entry in &roster.children {
            let child_id = child_entry.child_id;
            if child_entry.tombstone {
                continue;
            }
            if is_stinger {
                let Some(slot) = child_entry.slot else {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Stinger roster {} child {} has no spawn-point slot identity",
                        parent_id.0, child_id.0
                    )));
                };
                if usize::from(slot) >= MAX_SPAWN_POINTS
                    || !live_stinger_slots.insert(slot)
                    || occupants.get(slot as usize).copied().flatten() != Some(child_id)
                {
                    return Err(SaveLoadError::Corrupted(format!(
                        "Stinger roster {} has an invalid or duplicate live spawn-point slot {}",
                        parent_id.0, slot
                    )));
                }
            }
            if child_id == parent_id || !live_children.insert(child_id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "duplicate or self-referential SpawnBehavior child {}",
                    child_id.0
                )));
            }
            let child = snapshots.get(&child_id).ok_or_else(|| {
                SaveLoadError::Corrupted(format!(
                    "live SpawnBehavior roster child {} is missing",
                    child_id.0
                ))
            })?;
            let supported_child = receiving
                .is_supported_spawn_behavior_child_template_pair(
                    &parent.template_name,
                    &child.template_name,
                )
                .map_err(|()| {
                    SaveLoadError::Corrupted(format!(
                        "SpawnBehavior template name {} is ambiguous in the receiving catalog",
                        parent.template_name
                    ))
                })?;
            if !supported_child {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has invalid producer/template identity",
                    child_id.0
                )));
            }
        }
    }
    Ok(())
}

pub(super) fn restore(
    snapshots: &BTreeMap<ObjectId, ObjectSnapshot>,
    game_logic: &GameLogic,
    candidates: &mut [(ObjectId, Object)],
) -> SaveLoadResult<()> {
    let candidate_index: HashMap<_, _> = candidates
        .iter()
        .enumerate()
        .map(|(index, (id, _))| (*id, index))
        .collect();
    let owner = |id: ObjectId| {
        candidate_index
            .get(&id)
            .map(|&index| &candidates[index].1)
            .or_else(|| game_logic.host_object(id))
    };
    for (&id, snapshot) in snapshots {
        if snapshot.spawn_behavior.is_some() && !candidate_index.contains_key(&id) {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster producer {} has no restored Object",
                id.0
            )));
        }
    }
    let mut resolved = Vec::new();
    for (index, (producer_id, producer)) in candidates.iter().enumerate() {
        let producer_id = *producer_id;
        let roster = snapshots
            .get(&producer_id)
            .and_then(|snapshot| snapshot.spawn_behavior.as_deref());
        let authored = GameLogic::resolve_host_spawn_behavior_spec(producer);
        let Some(roster) = roster else {
            if authored.is_some() {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster section omits supported producer {}",
                    producer_id.0
                )));
            }
            continue;
        };
        let authored = authored.ok_or_else(|| {
            SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster owner {} has no supported spawn behavior",
                producer_id.0
            ))
        })?;
        let saved_occupants = &roster.door_state;
        let runtime = &roster.runtime;
        // C++ resolves the transferred template through ThingFactory and
        // throws SC_INVALID_DATA when the receiving session lacks that exact
        // case-sensitive name (SpawnBehavior.cpp:1075-1096).
        if !runtime.spawn_template_name.is_empty()
            && !game_logic
                .definitions.templates
                .contains_key(&runtime.spawn_template_name)
        {
            return Err(SaveLoadError::Corrupted(format!(
                "SpawnBehavior roster template '{}' is missing",
                runtime.spawn_template_name
            )));
        }
        let mut occupant_ids = HashSet::new();
        let mut occupants = Vec::with_capacity(saved_occupants.len());
        for saved in saved_occupants {
            let Some(raw_id) = saved else {
                occupants.push(None);
                continue;
            };
            let id = *raw_id;
            if id == producer_id || !occupant_ids.insert(id) {
                return Err(SaveLoadError::Corrupted(
                    "duplicate or self SpawnPoint occupant".into(),
                ));
            }
            let child = owner(id).ok_or_else(|| {
                SaveLoadError::Corrupted(format!("SpawnPoint occupant {} is missing", id.0))
            })?;
            if child.display.visual_object_generation == 0 {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnPoint occupant {} has no receiving admission generation",
                    id.0
                )));
            }
            occupants.push(Some((id, child.display.visual_object_generation)));
        }
        let mut children = Vec::with_capacity(roster.children.len());
        let mut local_live_ids = HashSet::new();
        for child_entry in &roster.children {
            let child_id = child_entry.child_id;
            if child_entry.tombstone {
                children.push((child_id, None, child_entry.slot));
                continue;
            }
            if child_id == producer_id || !local_live_ids.insert(child_id) {
                return Err(SaveLoadError::Corrupted(format!(
                    "duplicate or self-referential SpawnBehavior child {}",
                    child_id.0
                )));
            }
            let Some(child) = owner(child_id) else {
                return Err(SaveLoadError::Corrupted(format!(
                    "live SpawnBehavior roster child {} is missing",
                    child_id.0
                )));
            };
            if !GameLogic::is_supported_spawn_behavior_child(producer, child) {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has an unsupported template",
                    child_id.0
                )));
            }
            if child.display.visual_object_generation == 0 {
                return Err(SaveLoadError::Corrupted(format!(
                    "SpawnBehavior roster child {} has no receiving admission generation",
                    child_id.0
                )));
            }
            children.push((
                child_id,
                Some(child.display.visual_object_generation),
                child_entry.slot,
            ));
        }
        let state =
            SpawnBehaviorState::from_continuation(runtime.clone(), authored.initial_burst as u32);
        resolved.push((index, children, occupants, state));
    }
    for (index, children, occupants, state) in resolved {
        let candidate = &mut candidates[index].1;
        candidate.life.spawn_behavior = state.into();
        candidate.life.spawn_behavior.restore_children(children);
        candidate
            .life.spawn_behavior
            .spawn_point_exit
            .restore(occupants);
    }
    Ok(())
}
