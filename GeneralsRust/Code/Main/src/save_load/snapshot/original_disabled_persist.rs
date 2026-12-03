//! Original disabled-mask state absent from the positional host status.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecordSnapshot};
use super::ObjectSnapshot;
use crate::game_logic::object::ScriptDisable;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
const VERSION_WITH_SCRIPT_STATUS: u32 = 2;
const VERSION_WITH_HELD_DEADLINES: u32 = 3;
const VERSION_WITH_UNDERPOWERED_DEADLINE: u32 = 4;
pub(crate) const VERSION: u32 = 5;
#[derive(Default)]
pub(super) struct DisabledContinuation<'a> {
    pub records: Option<&'a [OriginalDisabledObjectSnapshot]>,
    pub held_deadlines: &'a [OriginalDisabledHeldDeadlineSnapshot],
    pub inactive_underpowered: &'a [u32],
    pub script_disables: &'a [OriginalDisabledScriptDisableSnapshot],
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    use game_engine::common::game_common::{FOREVER, NEVER};

    let mut records = Vec::with_capacity(world.host_objects().registered_len());
    let mut held_deadlines = Vec::new();
    let mut inactive_underpowered = Vec::new();
    let mut script_disables = Vec::new();
    for (id, object) in world.host_objects().registered() {
        records.push(OriginalDisabledObjectSnapshot {
            object_id: id.0,
            awestruck: object.status.disabled_awestruck,
            brainwashed: object.status.disabled_brainwashed,
            awestruck_until: object.status.disabled_awestruck_until_frame,
            brainwashed_until: object.status.disabled_brainwashed_until_frame,
            script_status_disabled: Some(object.status.script_status_disabled),
        });
        let deadline = object.held_disable_deadline();
        let implied = if object.status.disabled_held { FOREVER } else { NEVER };
        if deadline != implied {
            held_deadlines.push(OriginalDisabledHeldDeadlineSnapshot {
                object_id: id.0,
                deadline,
            });
        }
        if !object.status.disabled_underpowered && object.underpowered_disable_deadline() == FOREVER {
            inactive_underpowered.push(id.0);
        }
        let inactive_disabled_deadline = !object.status.disabled_script_disabled
            && object.script_disable_deadline(ScriptDisable::Disabled) == FOREVER;
        let inactive_unpowered_deadline = !object.status.disabled_script_underpowered
            && object.script_disable_deadline(ScriptDisable::Underpowered) == FOREVER;
        let script_underpowered = object.is_script_underpowered();
        if script_underpowered != object.status.disabled_script_underpowered
            || inactive_disabled_deadline
            || inactive_unpowered_deadline
        {
            script_disables.push(OriginalDisabledScriptDisableSnapshot {
                object_id: id.0,
                script_underpowered,
                inactive_disabled_deadline,
                inactive_unpowered_deadline,
            });
        }
    }
    records.sort_by_key(|entry| entry.object_id);
    held_deadlines.sort_by_key(|entry| entry.object_id);
    script_disables.sort_by_key(|entry| entry.object_id);
    inactive_underpowered.sort_unstable();
    // Most HELD deadlines follow directly from the saved mask bit.
    let version = if !script_disables.is_empty() {
        VERSION
    } else if !inactive_underpowered.is_empty() {
        VERSION_WITH_UNDERPOWERED_DEADLINE
    } else if held_deadlines.is_empty() {
        VERSION_WITH_SCRIPT_STATUS
    } else {
        VERSION_WITH_HELD_DEADLINES
    };
    let snapshot = OriginalDisabledSnapshot {
        records,
        held_deadlines,
        inactive_underpowered,
        script_disables,
    };
    validate_typed_payload(version, &snapshot)?;
    Ok(super::LifecycleRecordSnapshot::original_disabled(version, snapshot))
}

/// Schema-94 typed disabled-state continuation. The record version determines
/// which optional fields the receiving world may restore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalDisabledSnapshot {
    pub records: Vec<OriginalDisabledObjectSnapshot>,
    pub held_deadlines: Vec<OriginalDisabledHeldDeadlineSnapshot>,
    pub inactive_underpowered: Vec<u32>,
    pub script_disables: Vec<OriginalDisabledScriptDisableSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalDisabledObjectSnapshot {
    pub object_id: u32,
    pub awestruck: bool,
    pub brainwashed: bool,
    pub awestruck_until: u32,
    pub brainwashed_until: u32,
    pub script_status_disabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalDisabledHeldDeadlineSnapshot {
    pub object_id: u32,
    pub deadline: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalDisabledScriptDisableSnapshot {
    pub object_id: u32,
    pub script_underpowered: bool,
    pub inactive_disabled_deadline: bool,
    pub inactive_unpowered_deadline: bool,
}

pub(crate) fn validate_typed_payload(
    version: u32,
    typed: &OriginalDisabledSnapshot,
) -> SaveLoadResult<()> {
    if !matches!(
        version,
        1 | VERSION_WITH_SCRIPT_STATUS | VERSION_WITH_HELD_DEADLINES
            | VERSION_WITH_UNDERPOWERED_DEADLINE | VERSION
    ) {
        return Err(corrupted("unknown version"));
    }
    let mut seen = HashSet::new();
    for row in &typed.records {
        if row.object_id == 0 || !seen.insert(row.object_id) {
            return Err(corrupted("invalid or duplicate owner"));
        }
        if version == 1 && row.script_status_disabled.is_some() {
            return Err(corrupted("v1 row carries script status"));
        }
        if version >= VERSION_WITH_SCRIPT_STATUS && row.script_status_disabled.is_none() {
            return Err(corrupted("missing script status"));
        }
    }
    seen.clear();
    for row in &typed.held_deadlines {
        if row.object_id == 0 || !seen.insert(row.object_id) {
            return Err(corrupted("invalid or duplicate HELD deadline owner"));
        }
    }
    let mut seen_inactive = HashSet::new();
    for id in &typed.inactive_underpowered {
        if *id == 0 || !seen_inactive.insert(*id) {
            return Err(corrupted("invalid or duplicate inactive UNDERPOWERED owner"));
        }
    }
    seen.clear();
    for row in &typed.script_disables {
        if row.object_id == 0 || !seen.insert(row.object_id) {
            return Err(corrupted("invalid or duplicate script-disable owner"));
        }
    }
    if version < VERSION_WITH_UNDERPOWERED_DEADLINE && !typed.inactive_underpowered.is_empty() {
        return Err(corrupted("inactive underpowered rows on an older record"));
    }
    if version < VERSION && !typed.script_disables.is_empty() {
        return Err(corrupted("script-disable rows on an older record"));
    }
    if version < VERSION_WITH_HELD_DEADLINES && !typed.held_deadlines.is_empty() {
        return Err(corrupted("held deadline rows on an older record"));
    }
    Ok(())
}

pub(super) fn prepare(
    record: Option<&LifecycleRecordSnapshot>,
) -> SaveLoadResult<DisabledContinuation<'_>> {
    let Some(record) = record else {
        return Ok(DisabledContinuation::default());
    };
    let LifecycleRecordPayload::OriginalDisabled(typed) = &record.payload else {
        return Err(corrupted("invalid typed original-disabled representation"));
    };
    validate_typed_payload(record.version, typed)?;
    Ok(DisabledContinuation {
        records: Some(&typed.records),
        held_deadlines: &typed.held_deadlines,
        inactive_underpowered: &typed.inactive_underpowered,
        script_disables: &typed.script_disables,
    })
}

pub(super) fn validate(
    records: Option<&[OriginalDisabledObjectSnapshot]>,
    held_deadlines: &[OriginalDisabledHeldDeadlineSnapshot],
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
    let Some(records) = records else {
        return Ok(());
    };
    if records.len() != objects.len() {
        return Err(corrupted("incomplete owner roster"));
    }
    let mut seen = HashSet::new();
    for record in records {
        let id = ObjectId(record.object_id);
        if !objects.contains_key(&id) || !seen.insert(id) {
            return Err(corrupted("unknown or duplicate owner"));
        }
    }
    seen.clear();
    for held in held_deadlines {
        let id = ObjectId(held.object_id);
        if held.deadline == game_engine::common::game_common::NEVER
            || !objects.contains_key(&id)
            || !seen.insert(id)
        {
            return Err(corrupted("invalid HELD deadline or owner"));
        }
    }
    Ok(())
}

/// Apply after OXOB has restored the active bit and its implied deadline.
pub(super) fn apply_held_deadlines(held_deadlines: &[OriginalDisabledHeldDeadlineSnapshot], world: &mut GameLogic) {
    for entry in held_deadlines {
        if let Some(object) = world.objects.get_mut(&ObjectId(entry.object_id)) {
            object.status.disabled_held_until_frame = entry.deadline;
        }
    }
}

pub(super) fn validate_inactive_underpowered_deadlines(
    ids: &[u32],
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
    let mut seen = HashSet::new();
    for &id in ids {
        if objects
            .get(&ObjectId(id))
            .is_none_or(|object| object.status.disabled_underpowered)
            || !seen.insert(id)
        {
            return Err(corrupted("invalid or duplicate inactive UNDERPOWERED deadline owner"));
        }
    }
    Ok(())
}

pub(super) fn apply_inactive_underpowered_deadlines(ids: &[u32], world: &mut GameLogic) {
    for &id in ids {
        if let Some(object) = world.objects.get_mut(&ObjectId(id)) {
            object.status.disabled_underpowered_until_frame =
                game_engine::common::game_common::FOREVER;
        }
    }
}

pub(super) fn validate_script_disables(
    records: &[OriginalDisabledScriptDisableSnapshot],
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
    let mut seen = HashSet::new();
    for record in records {
        let Some(object) = objects.get(&ObjectId(record.object_id)) else {
            return Err(corrupted("unknown script disable owner"));
        };
        if !seen.insert(record.object_id)
            || (record.inactive_disabled_deadline && object.status.disabled_script_disabled)
            || (record.inactive_unpowered_deadline && object.status.disabled_script_underpowered)
        {
            return Err(corrupted("invalid or duplicate script disable continuation"));
        }
    }
    Ok(())
}

pub(super) fn apply_script_disables(records: &[OriginalDisabledScriptDisableSnapshot], world: &mut GameLogic) {
    use game_engine::common::game_common::FOREVER;

    for record in records {
        if let Some(object) = world.objects.get_mut(&ObjectId(record.object_id)) {
            object.status.script_status_underpowered = record.script_underpowered;
            if record.inactive_disabled_deadline {
                object.status.disabled_script_disabled_until_frame = FOREVER;
            }
            if record.inactive_unpowered_deadline {
                object.status.disabled_script_underpowered_until_frame = FOREVER;
            }
        }
    }
}
/// Reconstruct the saved script bit before each Object is admitted, so its
/// restore callbacks cannot observe the old combined-mask approximation.
pub(super) fn script_status_flags(records: Option<&[OriginalDisabledObjectSnapshot]>) -> HashMap<ObjectId, bool> {
    records
        .into_iter()
        .flatten()
        .filter_map(|record| {
            record
                .script_status_disabled
                .map(|flag| (ObjectId(record.object_id), flag))
        })
        .collect()
}
pub(super) fn apply(records: Option<&[OriginalDisabledObjectSnapshot]>, world: &mut GameLogic) {
    // Pre-native saves explicitly restore both unsupported bits clear.
    for object in world.objects.registered_values_mut() {
        object.status.disabled_awestruck = false;
        object.status.disabled_brainwashed = false;
        object.status.disabled_awestruck_until_frame = 0;
        object.status.disabled_brainwashed_until_frame = 0;
        // Old saves conflated both bits, so preserve their historical meaning.
        object.status.script_status_disabled = object.status.disabled_script_disabled;
    }
    for record in records.into_iter().flatten() {
        if let Some(object) = world.objects.get_mut(&ObjectId(record.object_id)) {
            object.status.disabled_awestruck = record.awestruck;
            object.status.disabled_brainwashed = record.brainwashed;
            object.status.disabled_awestruck_until_frame = record.awestruck_until;
            object.status.disabled_brainwashed_until_frame = record.brainwashed_until;
            if let Some(script_status_disabled) = record.script_status_disabled {
                object.status.script_status_disabled = script_status_disabled;
            }
        }
    }
}
fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("original disabled continuation: {error}"))
}
#[cfg(test)]
#[path = "original_disabled_persist_tests.rs"]
mod tests;

#[cfg(test)]
mod typed_record_tests {
    use super::*;

    fn typed() -> OriginalDisabledSnapshot {
        OriginalDisabledSnapshot {
            records: vec![OriginalDisabledObjectSnapshot {
                object_id: 7,
                awestruck: true,
                brainwashed: false,
                awestruck_until: 99,
                brainwashed_until: 0,
                script_status_disabled: Some(true),
            }],
            held_deadlines: vec![OriginalDisabledHeldDeadlineSnapshot {
                object_id: 7,
                deadline: 123,
            }],
            inactive_underpowered: vec![8],
            script_disables: vec![OriginalDisabledScriptDisableSnapshot {
                object_id: 9,
                script_underpowered: true,
                inactive_disabled_deadline: true,
                inactive_unpowered_deadline: false,
            }],
        }
    }

    #[test]
    fn duplicate_owner_and_version_shape_errors_reject() {
        let typed = typed();
        let mut duplicate = typed.clone();
        duplicate.records.push(duplicate.records[0].clone());
        assert!(validate_typed_payload(VERSION, &duplicate).is_err());
        assert!(validate_typed_payload(VERSION_WITH_SCRIPT_STATUS, &typed).is_err());
    }

    #[test]
    fn version_one_preserves_the_receiving_script_status() {
        let mut typed = typed();
        typed.records[0].script_status_disabled = None;
        typed.held_deadlines.clear();
        typed.inactive_underpowered.clear();
        typed.script_disables.clear();
        let record = LifecycleRecordSnapshot::original_disabled(1, typed);
        let disabled = prepare(Some(&record)).unwrap();
        assert!(script_status_flags(disabled.records).is_empty());
    }
}
