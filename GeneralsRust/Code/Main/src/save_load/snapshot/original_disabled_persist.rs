//! Original disabled-mask state absent from the positional host status.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::ObjectSnapshot;
use crate::game_logic::object::ScriptDisable;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
const TAG: &[u8; 4] = b"ODIS";
const VERSION_WITH_SCRIPT_STATUS: u32 = 2;
const VERSION_WITH_HELD_DEADLINES: u32 = 3;
const VERSION_WITH_UNDERPOWERED_DEADLINE: u32 = 4;
pub(crate) const VERSION: u32 = 5;
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Record {
    object_id: u32,
    awestruck: bool,
    brainwashed: bool,
    awestruck_until: u32,
    brainwashed_until: u32,
    script_status_disabled: Option<bool>,
}
#[derive(Serialize, Deserialize)]
struct RecordV1 {
    object_id: u32,
    awestruck: bool,
    brainwashed: bool,
    awestruck_until: u32,
    brainwashed_until: u32,
}
#[derive(Serialize, Deserialize)]
pub(super) struct HeldDeadline {
    object_id: u32,
    deadline: u32,
}

#[derive(Serialize, Deserialize)]
struct RecordPayload {
    records: Vec<Record>,
    held_deadlines: Vec<HeldDeadline>,
}

#[derive(Serialize, Deserialize)]
struct RecordPayloadWithUnderpoweredDeadline {
    disabled: RecordPayload,
    inactive_underpowered: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct ScriptDisableRecord {
    object_id: u32,
    script_underpowered: bool,
    inactive_disabled_deadline: bool,
    inactive_unpowered_deadline: bool,
}

#[derive(Serialize, Deserialize)]
struct RecordPayloadWithScriptDisables {
    records: Vec<Record>,
    held_deadlines: Vec<HeldDeadline>,
    inactive_underpowered: Vec<u32>,
    script_disables: Vec<ScriptDisableRecord>,
}

pub(super) struct Decoded {
    pub records: Option<Vec<Record>>,
    pub held_deadlines: Vec<HeldDeadline>,
    pub inactive_underpowered: Vec<u32>,
    pub script_disables: Vec<ScriptDisableRecord>,
}
pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    use game_engine::common::game_common::{FOREVER, NEVER};

    let mut records = Vec::with_capacity(world.host_objects().registered_len());
    let mut held_deadlines = Vec::new();
    let mut inactive_underpowered = Vec::new();
    let mut script_disables = Vec::new();
    for (id, object) in world.host_objects().registered() {
        records.push(Record {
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
            held_deadlines.push(HeldDeadline {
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
            script_disables.push(ScriptDisableRecord {
                object_id: id.0,
                script_underpowered,
                inactive_disabled_deadline,
                inactive_unpowered_deadline,
            });
        }
    }
    records.sort_by_key(|entry| entry.object_id);
    held_deadlines.sort_by_key(|entry| entry.object_id);
    // Most HELD deadlines follow directly from the saved mask bit.
    let (version, payload) = if !script_disables.is_empty() {
        script_disables.sort_by_key(|entry| entry.object_id);
        inactive_underpowered.sort_unstable();
        (
            VERSION,
            bincode_legacy::serialize(&RecordPayloadWithScriptDisables {
                records,
                held_deadlines,
                inactive_underpowered,
                script_disables,
            }),
        )
    } else if !inactive_underpowered.is_empty() {
        inactive_underpowered.sort_unstable();
        (
            VERSION_WITH_UNDERPOWERED_DEADLINE,
            bincode_legacy::serialize(&RecordPayloadWithUnderpoweredDeadline {
                disabled: RecordPayload { records, held_deadlines },
                inactive_underpowered,
            }),
        )
    } else if held_deadlines.is_empty() {
        (VERSION_WITH_SCRIPT_STATUS, bincode_legacy::serialize(&records))
    } else {
        (
            VERSION_WITH_HELD_DEADLINES,
            bincode_legacy::serialize(&RecordPayload {
                records,
                held_deadlines,
            }),
        )
    };
    let payload = payload.map_err(corrupted)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&version.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// Schema-94 typed ODIS continuation. The outer record version remains part of
/// the typed snapshot so historical v1-v5 wire shapes re-encode exactly.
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

pub(crate) fn encode_typed_payload(
    version: u32,
    typed: &OriginalDisabledSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, typed)?;
    let records = typed.records.iter().map(record_from_typed).collect::<Vec<_>>();
    let held = typed.held_deadlines.iter().map(held_from_typed).collect::<Vec<_>>();
    let scripts = typed.script_disables.iter().map(script_from_typed).collect::<Vec<_>>();
    match version {
        1 => bincode_legacy::serialize(
            &typed
                .records
                .iter()
                .map(|row| RecordV1 {
                    object_id: row.object_id,
                    awestruck: row.awestruck,
                    brainwashed: row.brainwashed,
                    awestruck_until: row.awestruck_until,
                    brainwashed_until: row.brainwashed_until,
                })
                .collect::<Vec<_>>(),
        )
        .map_err(corrupted),
        VERSION_WITH_SCRIPT_STATUS => bincode_legacy::serialize(&records).map_err(corrupted),
        VERSION_WITH_HELD_DEADLINES => bincode_legacy::serialize(&RecordPayload {
            records,
            held_deadlines: held,
        })
        .map_err(corrupted),
        VERSION_WITH_UNDERPOWERED_DEADLINE => {
            bincode_legacy::serialize(&RecordPayloadWithUnderpoweredDeadline {
                disabled: RecordPayload {
                    records,
                    held_deadlines: held,
                },
                inactive_underpowered: typed.inactive_underpowered.clone(),
            })
            .map_err(corrupted)
        }
        VERSION => bincode_legacy::serialize(&RecordPayloadWithScriptDisables {
            records,
            held_deadlines: held,
            inactive_underpowered: typed.inactive_underpowered.clone(),
            script_disables: scripts,
        })
        .map_err(corrupted),
        _ => Err(corrupted("unknown version")),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<OriginalDisabledSnapshot> {
    let mut frame = Vec::with_capacity(bytes.len() + 12);
    frame.extend_from_slice(TAG);
    frame.extend_from_slice(&version.to_le_bytes());
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(bytes);
    let decoded = decode(&LifecycleRecords::parse(&frame)?)?;
    let typed = OriginalDisabledSnapshot {
        records: decoded
            .records
            .unwrap_or_default()
            .iter()
            .map(record_to_typed)
            .collect(),
        held_deadlines: decoded.held_deadlines.iter().map(held_to_typed).collect(),
        inactive_underpowered: decoded.inactive_underpowered,
        script_disables: decoded.script_disables.iter().map(script_to_typed).collect(),
    };
    validate_typed_payload(version, &typed)?;
    Ok(typed)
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

pub(super) fn typed_to_decoded(typed: &OriginalDisabledSnapshot) -> Decoded {
    Decoded {
        records: Some(typed.records.iter().map(record_from_typed).collect()),
        held_deadlines: typed.held_deadlines.iter().map(held_from_typed).collect(),
        inactive_underpowered: typed.inactive_underpowered.clone(),
        script_disables: typed.script_disables.iter().map(script_from_typed).collect(),
    }
}

fn record_to_typed(row: &Record) -> OriginalDisabledObjectSnapshot {
    OriginalDisabledObjectSnapshot {
        object_id: row.object_id,
        awestruck: row.awestruck,
        brainwashed: row.brainwashed,
        awestruck_until: row.awestruck_until,
        brainwashed_until: row.brainwashed_until,
        script_status_disabled: row.script_status_disabled,
    }
}
fn record_from_typed(row: &OriginalDisabledObjectSnapshot) -> Record {
    Record {
        object_id: row.object_id,
        awestruck: row.awestruck,
        brainwashed: row.brainwashed,
        awestruck_until: row.awestruck_until,
        brainwashed_until: row.brainwashed_until,
        script_status_disabled: row.script_status_disabled,
    }
}
fn held_to_typed(row: &HeldDeadline) -> OriginalDisabledHeldDeadlineSnapshot {
    OriginalDisabledHeldDeadlineSnapshot {
        object_id: row.object_id,
        deadline: row.deadline,
    }
}
fn held_from_typed(row: &OriginalDisabledHeldDeadlineSnapshot) -> HeldDeadline {
    HeldDeadline {
        object_id: row.object_id,
        deadline: row.deadline,
    }
}
fn script_to_typed(row: &ScriptDisableRecord) -> OriginalDisabledScriptDisableSnapshot {
    OriginalDisabledScriptDisableSnapshot {
        object_id: row.object_id,
        script_underpowered: row.script_underpowered,
        inactive_disabled_deadline: row.inactive_disabled_deadline,
        inactive_unpowered_deadline: row.inactive_unpowered_deadline,
    }
}
fn script_from_typed(row: &OriginalDisabledScriptDisableSnapshot) -> ScriptDisableRecord {
    ScriptDisableRecord {
        object_id: row.object_id,
        script_underpowered: row.script_underpowered,
        inactive_disabled_deadline: row.inactive_disabled_deadline,
        inactive_unpowered_deadline: row.inactive_unpowered_deadline,
    }
}

/// The tagged-record index owns framing. Never scan arbitrary payload bytes.
pub(super) fn decode(records_index: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records_index.get(TAG) else {
        return Ok(Decoded {
            records: None,
            held_deadlines: Vec::new(),
            inactive_underpowered: Vec::new(),
            script_disables: Vec::new(),
        });
    };
    let version = record.version();
    if !matches!(
        version,
        1 | VERSION_WITH_SCRIPT_STATUS | VERSION_WITH_HELD_DEADLINES
            | VERSION_WITH_UNDERPOWERED_DEADLINE | VERSION
    ) {
        return Err(corrupted("unknown version"));
    }
    if let Some(typed_payload) = record.typed_payload() {
        let LifecycleRecordPayload::OriginalDisabled(typed) = typed_payload else {
            return Err(corrupted("invalid typed original-disabled representation"));
        };
        validate_typed_payload(version, typed)?;
        return Ok(typed_to_decoded(typed));
    }
    let payload = record.payload();
    let payload_length = payload.len();
    let (records, held_deadlines, inactive_underpowered, script_disables, consumed) = match version {
        1 => {
            let (old, consumed): (Vec<RecordV1>, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            let records = old
                .into_iter()
                .map(|entry| Record {
                    object_id: entry.object_id,
                    awestruck: entry.awestruck,
                    brainwashed: entry.brainwashed,
                    awestruck_until: entry.awestruck_until,
                    brainwashed_until: entry.brainwashed_until,
                    script_status_disabled: None,
                })
                .collect();
            (records, Vec::new(), Vec::new(), Vec::new(), consumed)
        }
        VERSION_WITH_SCRIPT_STATUS => {
            let (records, consumed) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            (records, Vec::new(), Vec::new(), Vec::new(), consumed)
        }
        VERSION_WITH_HELD_DEADLINES => {
            let (decoded, consumed): (RecordPayload, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            (decoded.records, decoded.held_deadlines, Vec::new(), Vec::new(), consumed)
        }
        VERSION_WITH_UNDERPOWERED_DEADLINE => {
            let (decoded, consumed): (RecordPayloadWithUnderpoweredDeadline, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            (
                decoded.disabled.records,
                decoded.disabled.held_deadlines,
                decoded.inactive_underpowered,
                Vec::new(),
                consumed,
            )
        }
        VERSION => {
            let (decoded, consumed): (RecordPayloadWithScriptDisables, usize) =
                bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                    .map_err(corrupted)?;
            (
                decoded.records,
                decoded.held_deadlines,
                decoded.inactive_underpowered,
                decoded.script_disables,
                consumed,
            )
        }
        _ => unreachable!("disabled continuation version checked above"),
    };
    if version >= VERSION_WITH_SCRIPT_STATUS
        && records
            .iter()
            .any(|record: &Record| record.script_status_disabled.is_none())
    {
        return Err(corrupted("missing script status"));
    }
    if consumed != payload_length {
        return Err(corrupted("trailing or duplicate records"));
    }
    Ok(Decoded {
        records: Some(records),
        held_deadlines,
        inactive_underpowered,
        script_disables,
    })
}

pub(super) fn validate(
    records: Option<&[Record]>,
    held_deadlines: &[HeldDeadline],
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
pub(super) fn apply_held_deadlines(held_deadlines: &[HeldDeadline], world: &mut GameLogic) {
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
    records: &[ScriptDisableRecord],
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

pub(super) fn apply_script_disables(records: &[ScriptDisableRecord], world: &mut GameLogic) {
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
pub(super) fn script_status_flags(records: Option<&[Record]>) -> HashMap<ObjectId, bool> {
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
pub(super) fn apply(records: Option<&[Record]>, world: &mut GameLogic) {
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
    fn typed_payload_reencodes_exact_v5_legacy_shape() {
        let typed = typed();
        let encoded = encode_typed_payload(VERSION, &typed).unwrap();
        assert_eq!(decode_legacy_payload(VERSION, &encoded).unwrap(), typed);
        assert_eq!(encode_typed_payload(VERSION, &typed).unwrap(), encoded);
    }

    #[test]
    fn trailing_duplicate_and_version_shape_errors_reject() {
        let typed = typed();
        let mut encoded = encode_typed_payload(VERSION, &typed).unwrap();
        encoded.push(0);
        assert!(decode_legacy_payload(VERSION, &encoded).is_err());
        let mut duplicate = typed.clone();
        duplicate.records.push(duplicate.records[0].clone());
        assert!(validate_typed_payload(VERSION, &duplicate).is_err());
        assert!(encode_typed_payload(VERSION_WITH_SCRIPT_STATUS, &typed).is_err());
    }


    #[test]
    fn legacy_v3_and_v4_reencode_their_exact_shapes() {
        let full = typed();
        for version in [VERSION_WITH_HELD_DEADLINES, VERSION_WITH_UNDERPOWERED_DEADLINE] {
            let shaped = OriginalDisabledSnapshot {
                records: full.records.clone(),
                held_deadlines: full.held_deadlines.clone(),
                inactive_underpowered: if version >= VERSION_WITH_UNDERPOWERED_DEADLINE {
                    full.inactive_underpowered.clone()
                } else {
                    Vec::new()
                },
                script_disables: Vec::new(),
            };
            let encoded = encode_typed_payload(version, &shaped).unwrap();
            assert_eq!(decode_legacy_payload(version, &encoded).unwrap(), shaped);
            assert_eq!(encode_typed_payload(version, &shaped).unwrap(), encoded);
        }
    }

    #[test]
    fn promoted_v2_round_trips_through_legacy_body() {
        let typed = OriginalDisabledSnapshot {
            records: vec![typed().records[0].clone()],
            held_deadlines: Vec::new(),
            inactive_underpowered: Vec::new(),
            script_disables: Vec::new(),
        };
        let encoded = encode_typed_payload(VERSION_WITH_SCRIPT_STATUS, &typed).unwrap();
        assert_eq!(
            decode_legacy_payload(VERSION_WITH_SCRIPT_STATUS, &encoded).unwrap(),
            typed
        );
    }

    #[test]
    fn legacy_v1_lifts_without_script_status_once() {
        let rows = vec![RecordV1 {
            object_id: 4,
            awestruck: true,
            brainwashed: true,
            awestruck_until: 10,
            brainwashed_until: 20,
        }];
        let bytes = bincode_legacy::serialize(&rows).unwrap();
        let typed = decode_legacy_payload(1, &bytes).unwrap();
        assert_eq!(typed.records.len(), 1);
        assert_eq!(typed.records[0].script_status_disabled, None);
        assert_eq!(encode_typed_payload(1, &typed).unwrap(), bytes);
        assert!(encode_typed_payload(VERSION, &typed).is_err());
    }
}
