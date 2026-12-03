//! NDIE v5: Die receipts and authored SlowDeath flight continuations.
//! Historical positional Object/World records remain unchanged.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::{ObjectSnapshot, WorldSnapshot};
use crate::game_logic::native_die_definition::{
    NativeDieDeclaration, NativeDieKind, NativeDieRuntime, NativeHelicopterFlight, NativeSlowDeath, NativeSlowFamily, SlowDeathFlight,
};
use crate::game_logic::{GameLogic, Object, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const TAG: &[u8; 4] = b"NDIE";
const VERSION: u32 = 5;
const MAX_BYTES: usize = 16 * 1024 * 1024;
#[derive(Serialize, Deserialize)]
struct Record {
    id: u32,
    declarations: Option<Vec<String>>,
    runtime: NativeDieRuntime,
    score_completed: bool,
}
/// Exact positional predecessor; XP-only history does not prove full scoring.
#[derive(Serialize, Deserialize)]
struct RecordV1 {
    id: u32,
    declarations: Option<Vec<String>>,
    runtime: NativeDieRuntime,
}
#[derive(Serialize, Deserialize)]
struct PayloadV2 {
    records: Vec<Record>,
    removals: Vec<crate::game_logic::kill_credit::PendingObjectRemoval>,
}
#[derive(Serialize, Deserialize)]
struct PayloadV3 {
    deaths: PayloadV2,
    slow_deaths: Vec<(u32, OldSlowDeath)>,
}
#[derive(Serialize, Deserialize)]
struct OldSlowDeath {
    source_index: u32,
    midpoint_frame: u32,
}
#[derive(Serialize, Deserialize)]
struct PayloadV4 {
    deaths: PayloadV2,
    slow_deaths: Vec<(u32, SlowDeathV4)>,
}
#[derive(Serialize, Deserialize)]
struct SlowDeathV4 {
    source_index: u32,
    midpoint_frame: u32,
    flight: SlowDeathFlight,
}
#[derive(Serialize, Deserialize)]
struct PayloadV5 {
    deaths: PayloadV2,
    slow_deaths: Vec<(u32, NativeSlowDeath)>,
}
/// Schema-101 typed NDIE continuation. Positional bincode framing is not wire
/// state; helicopter flight floats retain exact IEEE bits. Optional sections
/// preserve the original v1-v5 outer shapes losslessly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct NativeDieRecordSnapshot {
    pub records: Vec<NativeDieObjectSnapshot>,
    pub removals: Option<Vec<NativeDieRemovalSnapshot>>,
    pub slow_deaths: Option<Vec<NativeDieSlowDeathSnapshot>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeDieObjectSnapshot {
    pub object_id: u32,
    pub declarations: Option<Vec<String>>,
    pub completed: std::collections::BTreeSet<u32>,
    pub ai_dead: bool,
    pub pending_create: Option<u32>,
    pub score_completed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeDieRemovalSnapshot {
    pub object_id: ObjectId,
    pub killer: Option<crate::game_logic::Team>,
    pub after_death: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeDieSlowDeathSnapshot {
    pub object_id: u32,
    pub source_index: u32,
    pub midpoint_frame: u32,
    /// Absent in v3; present in v4/v5.
    pub flight: Option<SlowDeathFlight>,
    /// Outer None means the field did not exist before v5. Inner None is the
    /// actual v5 absence of helicopter state.
    pub helicopter: Option<Option<NativeHelicopterFlightSnapshot>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeHelicopterFlightSnapshot {
    pub forward_angle_bits: u32,
    pub forward_speed_bits: u32,
    pub self_spin_bits: u32,
    pub spin_towards_maximum: bool,
    pub last_spin_update: u32,
    pub blade_frames: u32,
    pub hit_ground: Option<u32>,
    pub retired: bool,
}

fn runtime_to_typed(record: &Record) -> NativeDieObjectSnapshot {
    NativeDieObjectSnapshot {
        object_id: record.id,
        declarations: record.declarations.clone(),
        completed: record.runtime.completed.clone(),
        ai_dead: record.runtime.ai_dead,
        pending_create: record.runtime.pending_create,
        score_completed: Some(record.score_completed),
    }
}

fn runtime_v1_to_typed(record: RecordV1) -> NativeDieObjectSnapshot {
    NativeDieObjectSnapshot {
        object_id: record.id,
        declarations: record.declarations,
        completed: record.runtime.completed,
        ai_dead: record.runtime.ai_dead,
        pending_create: record.runtime.pending_create,
        score_completed: None,
    }
}

fn runtime_from_typed(row: &NativeDieObjectSnapshot) -> NativeDieRuntime {
    NativeDieRuntime {
        completed: row.completed.clone(),
        ai_dead: row.ai_dead,
        pending_create: row.pending_create,
        slow_death: None,
    }
}

fn removal_to_typed(row: &crate::game_logic::kill_credit::PendingObjectRemoval) -> NativeDieRemovalSnapshot {
    NativeDieRemovalSnapshot {
        object_id: row.id,
        killer: row.killer,
        after_death: row.after_death,
    }
}

fn removal_from_typed(row: &NativeDieRemovalSnapshot) -> crate::game_logic::kill_credit::PendingObjectRemoval {
    crate::game_logic::kill_credit::PendingObjectRemoval {
        id: row.object_id,
        killer: row.killer,
        after_death: row.after_death,
    }
}

fn helicopter_to_typed(row: &NativeHelicopterFlight) -> NativeHelicopterFlightSnapshot {
    NativeHelicopterFlightSnapshot {
        forward_angle_bits: row.forward_angle.to_bits(),
        forward_speed_bits: row.forward_speed.to_bits(),
        self_spin_bits: row.self_spin.to_bits(),
        spin_towards_maximum: row.spin_towards_maximum,
        last_spin_update: row.last_spin_update,
        blade_frames: row.blade_frames,
        hit_ground: row.hit_ground,
        retired: row.retired,
    }
}

fn helicopter_from_typed(row: &NativeHelicopterFlightSnapshot) -> NativeHelicopterFlight {
    NativeHelicopterFlight {
        forward_angle: f32::from_bits(row.forward_angle_bits),
        forward_speed: f32::from_bits(row.forward_speed_bits),
        self_spin: f32::from_bits(row.self_spin_bits),
        spin_towards_maximum: row.spin_towards_maximum,
        last_spin_update: row.last_spin_update,
        blade_frames: row.blade_frames,
        hit_ground: row.hit_ground,
        retired: row.retired,
    }
}

fn validate_helicopter(row: &NativeHelicopterFlightSnapshot) -> SaveLoadResult<()> {
    if ![
        row.forward_angle_bits,
        row.forward_speed_bits,
        row.self_spin_bits,
    ]
    .iter()
    .all(|bits| f32::from_bits(*bits).is_finite())
    {
        return Err(corrupted("non-finite helicopter slow-death state"));
    }
    Ok(())
}

pub(crate) fn validate_typed_payload(
    version: u32,
    row: &NativeDieRecordSnapshot,
) -> SaveLoadResult<()> {
    if !(1..=VERSION).contains(&version) {
        return Err(corrupted("unknown version"));
    }
    let mut owners = std::collections::HashSet::new();
    for record in &row.records {
        if record.object_id == 0 || !owners.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate native Die owner"));
        }
        if (version == 1) == record.score_completed.is_some() {
            return Err(corrupted("invalid score-completion shape for record version"));
        }
    }
    match (&row.removals, &row.slow_deaths) {
        (None, None) if version == 1 => {}
        (Some(_), None) if version == 2 => {}
        (Some(_), Some(_)) if version >= 3 => {}
        _ => return Err(corrupted("invalid section shape for record version")),
    }
    if let Some(removals) = &row.removals {
        let mut seen = std::collections::HashSet::new();
        for removal in removals {
            if removal.object_id.0 == 0 || !seen.insert(removal.object_id) {
                return Err(corrupted("invalid or duplicate pending removal owner"));
            }
        }
    }
    if let Some(slow_deaths) = &row.slow_deaths {
        let mut seen = std::collections::HashSet::new();
        for slow in slow_deaths {
            if slow.object_id == 0 || !owners.contains(&slow.object_id) || !seen.insert(slow.object_id) {
                return Err(corrupted("invalid, unknown, or duplicate SlowDeath owner"));
            }
            match version {
                3 if slow.flight.is_none() && slow.helicopter.is_none() => {}
                4 if slow.flight.is_some() && slow.helicopter.is_none() => {}
                5 if slow.flight.is_some() && slow.helicopter.is_some() => {}
                _ => return Err(corrupted("invalid SlowDeath field shape for record version")),
            }
            if let Some(Some(helicopter)) = &slow.helicopter {
                validate_helicopter(helicopter)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn encode_typed_payload(
    version: u32,
    row: &NativeDieRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, row)?;
    let records: Vec<Record> = row
        .records
        .iter()
        .map(|record| Record {
            id: record.object_id,
            declarations: record.declarations.clone(),
            runtime: runtime_from_typed(record),
            score_completed: record.score_completed.unwrap_or(false),
        })
        .collect();
    let removals = row
        .removals
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(removal_from_typed)
        .collect::<Vec<_>>();
    match version {
        1 => bincode_legacy::serialize(
            &row.records
                .iter()
                .map(|record| RecordV1 {
                    id: record.object_id,
                    declarations: record.declarations.clone(),
                    runtime: runtime_from_typed(record),
                })
                .collect::<Vec<_>>(),
        )
        .map_err(corrupted),
        2 => bincode_legacy::serialize(&PayloadV2 { records, removals }).map_err(corrupted),
        3 => bincode_legacy::serialize(&PayloadV3 {
            deaths: PayloadV2 { records, removals },
            slow_deaths: row
                .slow_deaths
                .as_deref()
                .expect("validated")
                .iter()
                .map(|slow| {
                    (
                        slow.object_id,
                        OldSlowDeath {
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                        },
                    )
                })
                .collect(),
        })
        .map_err(corrupted),
        4 => bincode_legacy::serialize(&PayloadV4 {
            deaths: PayloadV2 { records, removals },
            slow_deaths: row
                .slow_deaths
                .as_deref()
                .expect("validated")
                .iter()
                .map(|slow| {
                    (
                        slow.object_id,
                        SlowDeathV4 {
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                            flight: slow.flight.expect("validated"),
                        },
                    )
                })
                .collect(),
        })
        .map_err(corrupted),
        VERSION => bincode_legacy::serialize(&PayloadV5 {
            deaths: PayloadV2 { records, removals },
            slow_deaths: row
                .slow_deaths
                .as_deref()
                .expect("validated")
                .iter()
                .map(|slow| {
                    (
                        slow.object_id,
                        NativeSlowDeath {
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                            flight: slow.flight.expect("validated"),
                            helicopter: slow
                                .helicopter
                                .expect("validated")
                                .as_ref()
                                .map(helicopter_from_typed),
                        },
                    )
                })
                .collect(),
        })
        .map_err(corrupted),
        _ => unreachable!("validated above"),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<NativeDieRecordSnapshot> {
    if !(1..=VERSION).contains(&version) {
        return Err(corrupted("unknown version"));
    }
    let config = bincode::config::legacy().with_limit::<MAX_BYTES>();
    let row = match version {
        1 => {
            let (records, used): (Vec<RecordV1>, usize) =
                bincode::serde::decode_from_slice(bytes, config).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing or duplicate records"));
            }
            NativeDieRecordSnapshot {
                records: records.into_iter().map(runtime_v1_to_typed).collect(),
                removals: None,
                slow_deaths: None,
            }
        }
        2 => {
            let (payload, used): (PayloadV2, usize) =
                bincode::serde::decode_from_slice(bytes, config).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing or duplicate records"));
            }
            NativeDieRecordSnapshot {
                records: payload.records.iter().map(runtime_to_typed).collect(),
                removals: Some(payload.removals.iter().map(removal_to_typed).collect()),
                slow_deaths: None,
            }
        }
        3 | 4 | VERSION => {
            let (deaths, slow_deaths, used) = if version == 3 {
                let (payload, used): (PayloadV3, usize) =
                    bincode::serde::decode_from_slice(bytes, config).map_err(corrupted)?;
                (
                    payload.deaths,
                    payload
                        .slow_deaths
                        .into_iter()
                        .map(|(object_id, slow)| NativeDieSlowDeathSnapshot {
                            object_id,
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                            flight: None,
                            helicopter: None,
                        })
                        .collect(),
                    used,
                )
            } else if version == 4 {
                let (payload, used): (PayloadV4, usize) =
                    bincode::serde::decode_from_slice(bytes, config).map_err(corrupted)?;
                (
                    payload.deaths,
                    payload
                        .slow_deaths
                        .into_iter()
                        .map(|(object_id, slow)| NativeDieSlowDeathSnapshot {
                            object_id,
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                            flight: Some(slow.flight),
                            helicopter: None,
                        })
                        .collect(),
                    used,
                )
            } else {
                let (payload, used): (PayloadV5, usize) =
                    bincode::serde::decode_from_slice(bytes, config).map_err(corrupted)?;
                (
                    payload.deaths,
                    payload
                        .slow_deaths
                        .into_iter()
                        .map(|(object_id, slow)| NativeDieSlowDeathSnapshot {
                            object_id,
                            source_index: slow.source_index,
                            midpoint_frame: slow.midpoint_frame,
                            flight: Some(slow.flight),
                            helicopter: Some(slow.helicopter.as_ref().map(helicopter_to_typed)),
                        })
                        .collect(),
                    used,
                )
            };
            if used != bytes.len() {
                return Err(corrupted("trailing or duplicate records"));
            }
            NativeDieRecordSnapshot {
                records: deaths.records.iter().map(runtime_to_typed).collect(),
                removals: Some(deaths.removals.iter().map(removal_to_typed).collect()),
                slow_deaths: Some(slow_deaths),
            }
        }
        _ => unreachable!("validated above"),
    };
    validate_typed_payload(version, &row)?;
    Ok(row)
}

pub(super) fn rows_from_typed(
    version: u32,
    row: &NativeDieRecordSnapshot,
) -> SaveLoadResult<(Vec<Record>, Vec<crate::game_logic::kill_credit::PendingObjectRemoval>)> {
    validate_typed_payload(version, row)?;
    let mut slow_by_owner = HashMap::new();
    if let Some(slow_deaths) = &row.slow_deaths {
        for slow in slow_deaths {
            slow_by_owner.insert(
                slow.object_id,
                NativeSlowDeath {
                    source_index: slow.source_index,
                    midpoint_frame: slow.midpoint_frame,
                    flight: slow.flight.unwrap_or(SlowDeathFlight::NotFlung),
                    helicopter: slow
                        .helicopter
                        .and_then(|inner| inner.as_ref().map(helicopter_from_typed)),
                },
            );
        }
    }
    let records = row
        .records
        .iter()
        .map(|record| {
            let mut runtime = runtime_from_typed(record);
            runtime.slow_death = slow_by_owner.remove(&record.object_id);
            Record {
                id: record.object_id,
                declarations: record.declarations.clone(),
                runtime,
                score_completed: record.score_completed.unwrap_or(false),
            }
        })
        .collect();
    if !slow_by_owner.is_empty() {
        return Err(corrupted("SlowDeath receipt belongs to an unknown owner"));
    }
    let removals = row
        .removals
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(removal_from_typed)
        .collect();
    Ok((records, removals))
}

#[derive(Debug)]
pub(super) struct Validated {
    runtimes: BTreeMap<ObjectId, (NativeDieRuntime, bool)>,
    removals: Vec<crate::game_logic::kill_credit::PendingObjectRemoval>,
}
pub(super) struct Decoded {
    records: Option<Vec<Record>>,
    version: Option<u32>,
    removals: Vec<crate::game_logic::kill_credit::PendingObjectRemoval>,
}
fn identity(template: &crate::game_logic::ThingTemplate) -> Option<Vec<String>> {
    template
        .native_die_declarations
        .as_ref()
        .map(|declarations| {
            declarations
                .iter()
                .map(|declaration| declaration.persistence_identity())
                .collect()
        })
}
/// World onDie admits every authored slot. The bounded Object-only adapter
/// admits local FX/Create slots; Physics acknowledges its source-aware Crush
/// callback too. Both deliberately leave the world latch unset.
fn validate_temporal(
    runtime: &NativeDieRuntime,
    declarations: &[NativeDieDeclaration],
    started: bool,
    dead: bool,
) -> SaveLoadResult<()> {
    if runtime.ai_dead && !started {
        return Err(corrupted("AI-dead receipt requires world onDie admission"));
    }
    if runtime.slow_death.is_some() && !started {
        return Err(corrupted("SlowDeath receipt requires world onDie admission"));
    }
    if runtime.completed.is_empty() || started {
        return Ok(());
    }
    if !dead {
        return Err(corrupted(
            "completed Die receipt belongs to a live unstarted Body",
        ));
    }
    if runtime.completed.iter().any(|index| {
        !declarations.iter().any(|declaration| {
            declaration.source_index == *index
                && matches!(
                    declaration.kind,
                    NativeDieKind::Fx(_) | NativeDieKind::Create { .. } | NativeDieKind::Crush
                )
        })
    }) {
        return Err(corrupted(
            "standalone death receipt contains a world-only Die slot",
        ));
    }
    Ok(())
}

fn validate_slow_death_continuation(
    receipt: Option<NativeSlowDeath>,
    base_clock: Option<(u32, u32)>,
    has_jet: bool,
    declarations: &[NativeDieDeclaration],
    object: Option<&Object>,
) -> SaveLoadResult<()> {
    if let Some(receipt) = receipt {
        let (start, destruction) =
            base_clock.ok_or_else(|| corrupted("SlowDeath receipt has no timer"))?;
        let jet_selected = matches!(receipt.family_in(declarations), Some(NativeSlowFamily::Jet(_)));
        if jet_selected != has_jet {
            return Err(corrupted("SlowDeath selected slot and Jet continuation disagree"));
        }
        if receipt.helicopter.is_some_and(|flight| {
            !flight.forward_angle.is_finite()
                || !flight.forward_speed.is_finite()
                || !flight.self_spin.is_finite()
                || (flight.retired && flight.hit_ground.is_none())
        }) {
            return Err(corrupted("invalid authored helicopter crash state"));
        }
        if receipt.midpoint_frame.wrapping_sub(start) > destruction.wrapping_sub(start) {
            return Err(corrupted("SlowDeath midpoint falls outside its admitted lifetime"));
        }
        if receipt.flight != SlowDeathFlight::NotFlung
            && !object.is_some_and(|object| object.authors_behavior_module("PhysicsBehavior"))
        {
            return Err(corrupted("SlowDeath flight requires an authored PhysicsBehavior"));
        }
    }
    Ok(())
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    if world.object_lifecycle_callback_depth != 0 {
        return Err(corrupted(
            "cannot save during active Object lifecycle callbacks or physical drain",
        ));
    }
    let mut records = Vec::with_capacity(world.host_objects().registered_len());
    let mut slow_deaths = Vec::new();
    for (id, object) in world.host_objects().registered() {
        if object.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Running {
            return Err(corrupted(
                "cannot save an in-flight scoreTheKill callback phase",
            ));
        }
        if object.native_die_runtime.pending_create.is_some() {
            return Err(corrupted(format!(
                "object {} has incomplete CreateObjectDie dispatch; finish its synchronous creation before saving",
                id.0
            )));
        }
        let declarations = object
            .thing()
            .template
            .native_die_declarations
            .as_deref()
            .unwrap_or(&[]);
        if !object
            .native_die_runtime
            .validate(declarations, object.has_ai_update_interface())
        {
            return Err(corrupted(format!("invalid runtime for object {}", id.0)));
        }
        validate_temporal(
            &object.native_die_runtime,
            declarations,
            object.status.on_die_started,
            object.status.destroyed
                || (object.status.effectively_dead && !object.is_inactive_body()),
        )?;
        if let Some(receipt) = object.native_die_runtime.slow_death {
            validate_slow_death_continuation(
                Some(receipt),
                object.slow_death.as_ref().map(|timer| (timer.begin_frame, timer.destroy_at_frame)),
                object.jet_slow_death.is_some(),
                declarations,
                Some(object),
            )?;
            slow_deaths.push((id.0, receipt));
        }
        if object.kill_score_phase == crate::game_logic::kill_credit::KillScorePhase::Complete
            && !object.kill_experience_awarded
        {
            return Err(corrupted(
                "full score completion lacks independent XP admission receipt",
            ));
        }
        records.push(Record {
            id: id.0,
            declarations: identity(&object.thing().template),
            runtime: object.native_die_runtime.clone(),
            score_completed: object.kill_score_phase
                == crate::game_logic::kill_credit::KillScorePhase::Complete,
        });
    }
    records.sort_by_key(|record| record.id);
    slow_deaths.sort_by_key(|(id, _)| *id);
    let removals = world.pending_object_removal_snapshot();
    let mut pending = std::collections::HashSet::new();
    for record in &removals {
        if !world.host_object(record.id).is_some_and(|object| {
            object.status.destroyed && object.status.on_die_started == record.after_death
        }) || !pending.insert(record.id)
            || (!record.after_death && record.killer.is_some())
        {
            return Err(corrupted(
                "invalid pending physical-removal roster or stage",
            ));
        }
    }
    let captured = PayloadV5 {
        deaths: PayloadV2 { records, removals },
        slow_deaths,
    };
    let size = bincode::serde::encode_into_std_write(
        &captured,
        &mut std::io::sink(),
        bincode::config::legacy(),
    )
    .map_err(corrupted)?;
    if size > MAX_BYTES {
        return Err(corrupted("payload exceeds size limit"));
    }
    let payload = NativeDieRecordSnapshot {
        records: captured.deaths.records.iter().map(runtime_to_typed).collect(),
        removals: Some(captured.deaths.removals.iter().map(removal_to_typed).collect()),
        slow_deaths: Some(captured.slow_deaths.into_iter().map(|(object_id, slow)| {
            NativeDieSlowDeathSnapshot {
                object_id,
                source_index: slow.source_index,
                midpoint_frame: slow.midpoint_frame,
                flight: Some(slow.flight),
                helicopter: Some(slow.helicopter.as_ref().map(helicopter_to_typed)),
            }
        }).collect()),
    };
    validate_typed_payload(VERSION, &payload)?;
    Ok(super::LifecycleRecordSnapshot::native_dies(VERSION, payload))
}
/// The tagged-record index owns framing and duplicate rejection.
pub(super) fn decode(records_index: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records_index.get(TAG) else {
        return Ok(Decoded {
            records: None,
            version: None,
            removals: Vec::new(),
        });
    };
    let version = record.version();
    if !(1..=VERSION).contains(&version) {
        return Err(corrupted("unknown version"));
    }
    if let Some(typed_payload) = record.typed_payload() {
        let LifecycleRecordPayload::NativeDies(typed) = typed_payload else {
            return Err(corrupted("invalid typed native Die representation"));
        };
        let (records, removals) = rows_from_typed(version, typed)?;
        return Ok(Decoded {
            records: Some(records),
            version: Some(version),
            removals,
        });
    }
    let payload = record.payload();
    if payload.len() > MAX_BYTES {
        return Err(corrupted("payload exceeds size limit"));
    }
    let (records, removals, consumed) = if version == 1 {
        let (old, consumed): (Vec<RecordV1>, usize) = bincode::serde::decode_from_slice(
            payload,
            bincode::config::legacy().with_limit::<MAX_BYTES>(),
        )
        .map_err(corrupted)?;
        (
            old.into_iter()
                .map(|record| Record {
                    id: record.id,
                    declarations: record.declarations,
                    runtime: record.runtime,
                    score_completed: false,
                })
                .collect(),
            Vec::new(),
            consumed,
        )
    } else if version == 2 {
        let (decoded, consumed): (PayloadV2, usize) = bincode::serde::decode_from_slice(
            payload,
            bincode::config::legacy().with_limit::<MAX_BYTES>(),
        )
        .map_err(corrupted)?;
        (decoded.records, decoded.removals, consumed)
    } else {
        let config = bincode::config::legacy().with_limit::<MAX_BYTES>();
        let (deaths, slow_deaths, consumed) = if version == 3 {
            let (old, consumed): (PayloadV3, usize) =
                bincode::serde::decode_from_slice(payload, config).map_err(corrupted)?;
            let slow_deaths = old.slow_deaths.into_iter().map(|(id, receipt)| {
                (id, NativeSlowDeath {
                    source_index: receipt.source_index,
                    midpoint_frame: receipt.midpoint_frame,
                    flight: SlowDeathFlight::NotFlung,
                    helicopter: None,
                })
            }).collect();
            (old.deaths, slow_deaths, consumed)
        } else if version == 4 {
            let (old, consumed): (PayloadV4, usize) =
                bincode::serde::decode_from_slice(payload, config).map_err(corrupted)?;
            let slow_deaths = old.slow_deaths.into_iter().map(|(id, receipt)| {
                (id, NativeSlowDeath {
                    source_index: receipt.source_index,
                    midpoint_frame: receipt.midpoint_frame,
                    flight: receipt.flight,
                    helicopter: None,
                })
            }).collect();
            (old.deaths, slow_deaths, consumed)
        } else {
            let (decoded, consumed): (PayloadV5, usize) =
                bincode::serde::decode_from_slice(payload, config).map_err(corrupted)?;
            (decoded.deaths, decoded.slow_deaths, consumed)
        };
        let mut records = deaths.records;
        let mut by_id = HashMap::new();
        for (id, receipt) in slow_deaths {
            if by_id.insert(id, receipt).is_some() {
                return Err(corrupted("duplicate SlowDeath receipt"));
            }
        }
        for record in &mut records {
            record.runtime.slow_death = by_id.remove(&record.id);
        }
        if !by_id.is_empty() {
            return Err(corrupted("SlowDeath receipt belongs to an unknown owner"));
        }
        (records, deaths.removals, consumed)
    };
    if consumed != payload.len() {
        return Err(corrupted("trailing or duplicate records"));
    }
    Ok(Decoded {
        records: Some(records),
        version: Some(version),
        removals,
    })
}
pub(super) fn validate(
    decoded: &Decoded,
    snapshot: &WorldSnapshot,
    world: &GameLogic,
    body_kinds: &HashMap<ObjectId, crate::game_logic::thing::BodyKind>,
    object_continuations: Option<&super::object_xfer_persist::ObjectXferPersistWire>,
    death_states: &HashMap<ObjectId, super::object_module_xfer_persist::SavedDeathState>,
) -> SaveLoadResult<Validated> {
    let consumed_xp =
        super::object_xfer_persist::saved_kill_experience_receipts(object_continuations);
    // A v1 receipt never recorded Player score completion. A dead/started
    // import or XP-consumed live import cannot recover the original source
    // player's identity after disappearance/transfer, so reject before mutation.
    if !matches!(decoded.version, Some(2..=VERSION)) {
        for (id, object) in &snapshot.objects {
            if object.status.destroyed
                || death_states.get(id).is_some_and(|state| state.started)
                || consumed_xp.contains(id)
            {
                return Err(corrupted(format!(
                    "NDIE v1/absent full-score receipt is ambiguous for already-dead or scored object {}; import requires an unscored live owner",
                    id.0
                )));
            }
        }
    }
    let Some(records) = &decoded.records else {
        for (id, object) in &snapshot.objects {
            // InactiveBody starts effectively-dead even before any onDie.
            // Its explicit world latch or destroyed flag is the useful evidence.
            let template = super::receiving_template::resolve(world, &object.template_name)?;
            let inactive = body_kinds.get(id).map_or_else(
                || {
                    template.as_deref().is_some_and(|template| {
                        let runtime = world.temporary_weapon_runtime_for_template(template, 0);
                        Object::new_with_initial_status_and_temporary_weapons(
                            template.clone(),
                            *id,
                            object.team,
                            0,
                            Default::default(),
                            runtime,
                            world.body_damage_policy(),
                        )
                        .is_inactive_body()
                    })
                },
                |kind| *kind == crate::game_logic::thing::BodyKind::Inactive,
            );
            if template
                .as_deref()
                .and_then(|template| template.native_die_declarations.as_ref())
                .is_some_and(|declarations| !declarations.is_empty())
                && (object.status.destroyed
                    || death_states.get(id).is_some_and(|state| {
                        state.started || (state.effectively_dead && !inactive)
                    }))
            {
                return Err(corrupted(format!(
                    "legacy dead/started object {} lacks once-only native Die receipts",
                    id.0
                )));
            }
        }
        return Ok(Validated {
            runtimes: BTreeMap::new(),
            removals: Vec::new(),
        });
    };
    if records.len() != snapshot.objects.len() {
        return Err(corrupted("incomplete owner roster"));
    }
    let mut runtimes = BTreeMap::new();
    for record in records {
        if record.score_completed && !consumed_xp.contains(&ObjectId(record.id)) {
            return Err(corrupted(
                "full score completion lacks independent XP admission receipt",
            ));
        }
        let id = ObjectId(record.id);
        let saved: &ObjectSnapshot = snapshot
            .objects
            .get(&id)
            .ok_or_else(|| corrupted("unknown owner"))?;
        if id.0 == 0 || runtimes.contains_key(&id) {
            return Err(corrupted("invalid or duplicate owner"));
        }
        let resolved = super::receiving_template::resolve(world, &saved.template_name)?;
        let template = resolved.as_deref();
        if record.declarations != template.and_then(identity) {
            return Err(corrupted(format!(
                "receiving Die declarations differ for {}",
                saved.template_name
            )));
        }
        let declarations = template
            .and_then(|template| template.native_die_declarations.as_deref())
            .unwrap_or(&[]);
        // Inert construction uses the same receiving interface admission as runtime.
        // Historical unbound tool objects need no fabricated template to admit empty receipts.
        let receiving = template.map(|template| {
            let mut template = template.clone();
            // Match restore_object_with_body_kind: validated saved kind wins
            // when the receiving immutable catalog left that class unspecified.
            if let Some(kind) = body_kinds.get(&id) {
                template.body_kind = Some(*kind);
            }
            let runtime = world.temporary_weapon_runtime_for_template(&template, 0);
            Object::new_with_initial_status_and_temporary_weapons(
                template,
                id,
                saved.team,
                0,
                Default::default(),
                runtime,
                world.body_damage_policy(),
            )
        });
        let has_ai = receiving
            .as_ref()
            .is_some_and(Object::has_ai_update_interface);
        let inactive = receiving.as_ref().is_some_and(Object::is_inactive_body);
        if record.runtime.pending_create.is_some() {
            return Err(corrupted(
                "incomplete CreateObjectDie receipt cannot be restored",
            ));
        }
        if !record.runtime.validate(declarations, has_ai) {
            return Err(corrupted("invalid completed slot or AI receipt"));
        }
        let state = death_states.get(&id);
        validate_slow_death_continuation(
            record.runtime.slow_death,
            state.and_then(|state| state.slow_death_base),
            state.is_some_and(|state| state.has_jet_slow_death),
            declarations,
            receiving.as_ref(),
        )?;
        validate_temporal(
            &record.runtime,
            declarations,
            state.is_some_and(|state| state.started),
            saved.status.destroyed
                || state.is_some_and(|state| state.effectively_dead && !inactive),
        )?;
        runtimes.insert(id, (record.runtime.clone(), record.score_completed));
    }
    let mut pending = std::collections::HashSet::new();
    for removal in &decoded.removals {
        let started = death_states
            .get(&removal.id)
            .is_some_and(|state| state.started);
        if !snapshot
            .objects
            .get(&removal.id)
            .is_some_and(|object| object.status.destroyed)
            || !pending.insert(removal.id)
            || removal.after_death != started
            || (!removal.after_death && removal.killer.is_some())
        {
            return Err(corrupted(
                "invalid pending physical-removal owner, duplicate, or stage",
            ));
        }
    }
    Ok(Validated {
        runtimes,
        removals: decoded.removals.clone(),
    })
}
pub(super) fn apply(validated: Validated, world: &mut GameLogic) {
    let Validated { runtimes, removals } = validated;
    for object in world.objects.registered_values_mut() {
        object.native_die_runtime = NativeDieRuntime::default();
        object.kill_score_phase = crate::game_logic::kill_credit::KillScorePhase::Ready;
    }
    for (id, (runtime, score_completed)) in runtimes {
        if let Some(object) = world.objects.get_mut(&id) {
            if let Some(slow_death) = runtime.slow_death {
                slow_death.flight.apply_model(object);
            }
            object.native_die_runtime = runtime;
            object.kill_score_phase = if score_completed {
                crate::game_logic::kill_credit::KillScorePhase::Complete
            } else {
                crate::game_logic::kill_credit::KillScorePhase::Ready
            };
        }
    }
    world.restore_pending_object_removals(removals);
}
fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("native Die continuation: {error}"))
}

#[cfg(test)]
#[path = "native_die_persist_tests.rs"]
mod tests;

#[cfg(test)]
mod schema101_typed_tests {
    use super::*;

    fn sample() -> NativeDieRecordSnapshot {
        NativeDieRecordSnapshot {
            records: vec![NativeDieObjectSnapshot {
                object_id: 7,
                declarations: Some(vec!["KeepObjectDie".into()]),
                completed: [0].into_iter().collect(),
                ai_dead: false,
                pending_create: None,
                score_completed: Some(true),
            }],
            removals: Some(Vec::new()),
            slow_deaths: Some(vec![NativeDieSlowDeathSnapshot {
                object_id: 7,
                source_index: 2,
                midpoint_frame: 90,
                flight: Some(SlowDeathFlight::Bouncing),
                helicopter: Some(Some(NativeHelicopterFlightSnapshot {
                    forward_angle_bits: (-0.0f32).to_bits(),
                    forward_speed_bits: 1, // subnormal
                    self_spin_bits: 0x3f800001,
                    spin_towards_maximum: true,
                    last_spin_update: 88,
                    blade_frames: 3,
                    hit_ground: None,
                    retired: false,
                })),
            }]),
        }
    }

    #[test]
    fn ndie_typed_legacy_reencoding_preserves_shape_and_exact_float_bits() {
        let row = sample();
        let legacy = encode_typed_payload(VERSION, &row).unwrap();
        let decoded = decode_legacy_payload(VERSION, &legacy).unwrap();
        assert_eq!(decoded, row);
        assert_eq!(encode_typed_payload(VERSION, &decoded).unwrap(), legacy);
        let bits = decoded.slow_deaths.as_ref().unwrap()[0]
            .helicopter
            .unwrap()
            .unwrap();
        assert_eq!(bits.forward_angle_bits, 0x8000_0000);
        assert_eq!(bits.forward_speed_bits, 1);
    }

    #[test]
    fn ndie_typed_rejects_trailing_duplicates_and_version_shape_mismatch() {
        let row = sample();
        let mut legacy = encode_typed_payload(VERSION, &row).unwrap();
        legacy.push(0);
        assert!(decode_legacy_payload(VERSION, &legacy).is_err());
        let mut duplicate = row.clone();
        duplicate.records.push(duplicate.records[0].clone());
        assert!(validate_typed_payload(VERSION, &duplicate).is_err());
        assert!(validate_typed_payload(4, &row).is_err());
        let mut nonfinite = row;
        nonfinite.slow_deaths.as_mut().unwrap()[0]
            .helicopter
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .forward_speed_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(VERSION, &nonfinite).is_err());
    }
}
