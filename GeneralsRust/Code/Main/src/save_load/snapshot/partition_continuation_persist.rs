//! Exact native partition history. PCOI is a native extension, not original wire parity.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::ObjectSnapshot;
use crate::game_logic::partition_manager::PartitionContinuation;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
const TAG: &[u8; 4] = b"PCOI";
const VERSION: u32 = 3;
// Match the save container's maximum uncompressed size; populated scalar
// grids can legitimately exceed the smaller limits used for metadata chunks.
const MAX_PAYLOAD_BYTES: usize = crate::save_load::compression::MAX_UNCOMPRESSED_SIZE;
#[derive(Serialize, Deserialize)]
struct NativeV1 {
    modules: Vec<(u32, Vec<(i32, i32)>)>,
    cells: Vec<((i32, i32), Vec<u32>)>,
    dirty: Vec<(u32, bool, bool)>,
}

#[derive(Serialize, Deserialize)]
struct NativeV2 {
    modules: Vec<(u32, Vec<(i32, i32)>)>,
    cells: Vec<((i32, i32), Vec<u32>)>,
    dirty: Vec<(u32, bool, bool)>,
    observations: Vec<(u32, Option<(i32, i32)>)>,
    scalar_stamps: Vec<(
        u32,
        crate::game_logic::partition_manager::HostPartitionAffectStamp,
        bool,
    )>,
}
pub(super) struct Decoded {
    pub state: Option<PartitionContinuation>,
}

/// Schema-98 typed native partition continuation. Positional bincode framing
/// is not wire state; scalar-stamp positions/ranges retain exact IEEE bits.
/// `None` on `observations`/`scalar_stamps` means the historical v1/v2 outer
/// shape did not contain that field at all. `scalar_cells` is nested so v2's
/// absent field remains distinct from v3's present-but-empty grid Option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionContinuationRecordSnapshot {
    pub modules: Vec<(u32, Vec<(i32, i32)>)>,
    pub cells: Vec<((i32, i32), Vec<u32>)>,
    pub dirty: Vec<(u32, bool, bool)>,
    pub observations: Option<Vec<(u32, Option<(i32, i32)>)>>,
    pub scalar_stamps: Option<Vec<(u32, PartitionAffectStampSnapshot, bool)>>,
    pub scalar_cells: Option<Option<PartitionScalarGridSnapshot>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PartitionAffectStampSnapshot {
    pub x_bits: u32,
    pub z_bits: u32,
    pub range_bits: u32,
    pub value: u32,
    pub threat: u32,
    pub mask: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionScalarGridSnapshot {
    pub width: u32,
    pub height: u32,
    pub cells: Vec<(u32, [u32; 16], [u32; 16])>,
}

#[derive(Serialize, Deserialize)]
struct PartitionContinuationWireV3 {
    modules: Vec<(u32, Vec<(i32, i32)>)>,
    cells: Vec<((i32, i32), Vec<u32>)>,
    dirty: Vec<(u32, bool, bool)>,
    observations: Vec<(u32, Option<(i32, i32)>)>,
    scalar_stamps: Vec<(u32, PartitionAffectStampWire, bool)>,
    scalar_cells: Option<PartitionScalarGridWire>,
}

#[derive(Serialize, Deserialize)]
struct PartitionAffectStampWire {
    x: f32,
    z: f32,
    range: f32,
    value: u32,
    threat: u32,
    mask: u32,
}

#[derive(Serialize, Deserialize)]
struct PartitionScalarGridWire {
    width: u32,
    height: u32,
    cells: Vec<(u32, [u32; 16], [u32; 16])>,
}

pub(crate) fn validate_typed_payload(
    version: u32,
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<()> {
    if !matches!(version, 1 | 2 | VERSION) {
        return Err(corrupted("unknown version"));
    }
    match version {
        1 if row.observations.is_some() || row.scalar_stamps.is_some() || row.scalar_cells.is_some() => {
            return Err(corrupted("v1 partition record carries later fields"));
        }
        2 if row.observations.is_none() || row.scalar_stamps.is_none() || row.scalar_cells.is_some() => {
            return Err(corrupted("v2 partition record has invalid field shape"));
        }
        VERSION if row.observations.is_none() || row.scalar_stamps.is_none() || row.scalar_cells.is_none() => {
            return Err(corrupted("v3 partition record has invalid field shape"));
        }
        _ => {}
    }
    let mut modules = HashSet::new();
    for (id, cells) in &row.modules {
        if *id == 0 || !modules.insert(*id) {
            return Err(corrupted("invalid or duplicate partition Object row"));
        }
        let mut unique = HashSet::new();
        for cell in cells {
            if !unique.insert(*cell) {
                return Err(corrupted("duplicate Object partition cell"));
            }
        }
    }
    if let Some(observations) = &row.observations {
        let mut seen = HashSet::new();
        for (id, _) in observations {
            if !modules.contains(id) || !seen.insert(*id) {
                return Err(corrupted("invalid or duplicate partition observation"));
            }
        }
    }
    if let Some(stamps) = &row.scalar_stamps {
        let mut seen = HashSet::new();
        for (id, stamp, _) in stamps {
            let finite = [stamp.x_bits, stamp.z_bits, stamp.range_bits]
                .iter()
                .all(|bits| f32::from_bits(*bits).is_finite());
            if *id == 0 || !seen.insert(*id) || !finite {
                return Err(corrupted("invalid or duplicate partition scalar stamp"));
            }
        }
    }
    {
        let mut seen = HashSet::new();
        for (cell, ids) in &row.cells {
            if ids.is_empty() || !seen.insert(*cell) {
                return Err(corrupted("empty or duplicate partition cell"));
            }
        }
    }
    if let Some(Some(grid)) = &row.scalar_cells {
        if grid.width == 0 || grid.height == 0 {
            return Err(corrupted("invalid partition scalar grid"));
        }
        let count = grid
            .width
            .checked_mul(grid.height)
            .ok_or_else(|| corrupted("partition scalar grid dimensions overflow"))?;
        let mut seen = HashSet::new();
        for (index, cash, threat) in &grid.cells {
            if *index >= count
                || !seen.insert(*index)
                || cash.iter().chain(threat.iter()).all(|value| *value == 0)
            {
                return Err(corrupted("invalid or duplicate partition scalar grid cell"));
            }
        }
    }
    Ok(())
}

pub(crate) fn encode_typed_payload(
    version: u32,
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(version, row)?;
    match version {
        1 => bincode_legacy::serialize(&NativeV1 {
            modules: row.modules.clone(),
            cells: row.cells.clone(),
            dirty: row.dirty.clone(),
        })
        .map_err(corrupted),
        2 => bincode_legacy::serialize(&NativeV2 {
            modules: row.modules.clone(),
            cells: row.cells.clone(),
            dirty: row.dirty.clone(),
            observations: row.observations.clone().expect("validated v2 observations"),
            scalar_stamps: row
                .scalar_stamps
                .as_ref()
                .expect("validated v2 scalar stamps")
                .iter()
                .map(|(id, stamp, applied)| (*id, stamp_to_native(*stamp), *applied))
                .collect(),
        })
        .map_err(corrupted),
        VERSION => bincode_legacy::serialize(&wire_v3_from_typed(row)).map_err(corrupted),
        _ => unreachable!("validated above"),
    }
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<PartitionContinuationRecordSnapshot> {
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(corrupted("payload exceeds save size limit"));
    }
    let row = match version {
        1 => {
            let (legacy, used): (NativeV1, usize) = bincode::serde::decode_from_slice(
                bytes,
                bincode::config::legacy().with_limit::<MAX_PAYLOAD_BYTES>(),
            )
            .map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            PartitionContinuationRecordSnapshot {
                modules: legacy.modules,
                cells: legacy.cells,
                dirty: legacy.dirty,
                observations: None,
                scalar_stamps: None,
                scalar_cells: None,
            }
        }
        2 => {
            let (legacy, used): (NativeV2, usize) = bincode::serde::decode_from_slice(
                bytes,
                bincode::config::legacy().with_limit::<MAX_PAYLOAD_BYTES>(),
            )
            .map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            PartitionContinuationRecordSnapshot {
                modules: legacy.modules,
                cells: legacy.cells,
                dirty: legacy.dirty,
                observations: Some(legacy.observations),
                scalar_stamps: Some(
                    legacy
                        .scalar_stamps
                        .into_iter()
                        .map(|(id, stamp, applied)| (id, stamp_to_typed(stamp), applied))
                        .collect(),
                ),
                scalar_cells: None,
            }
        }
        VERSION => {
            let (legacy, used): (PartitionContinuationWireV3, usize) = bincode::serde::decode_from_slice(
                bytes,
                bincode::config::legacy().with_limit::<MAX_PAYLOAD_BYTES>(),
            )
            .map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            PartitionContinuationRecordSnapshot {
                modules: legacy.modules,
                cells: legacy.cells,
                dirty: legacy.dirty,
                observations: Some(legacy.observations),
                scalar_stamps: Some(
                    legacy
                        .scalar_stamps
                        .into_iter()
                        .map(|(id, stamp, applied)| (id, stamp_wire_to_typed(stamp), applied))
                        .collect(),
                ),
                scalar_cells: Some(legacy.scalar_cells.map(|grid| PartitionScalarGridSnapshot {
                    width: grid.width,
                    height: grid.height,
                    cells: grid.cells,
                })),
            }
        }
        _ => return Err(corrupted("unknown version")),
    };
    validate_typed_payload(version, &row)?;
    Ok(row)
}

pub(super) fn state_from_typed(
    version: u32,
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<PartitionContinuation> {
    validate_typed_payload(version, row)?;
    match version {
        1 => Ok(PartitionContinuation::from_native_v1(
            row.modules.clone(),
            row.cells.clone(),
            row.dirty.clone(),
        )),
        2 => Ok(PartitionContinuation::from_native_v2(
            row.modules.clone(),
            row.cells.clone(),
            row.dirty.clone(),
            row.observations.clone().expect("validated v2 observations"),
            row.scalar_stamps
                .as_ref()
                .expect("validated v2 scalar stamps")
                .iter()
                .map(|(id, stamp, applied)| (*id, stamp_to_native(*stamp), *applied))
                .collect(),
        )),
        VERSION => {
            let encoded = encode_typed_payload(version, row)?;
            let (state, used): (PartitionContinuation, usize) = bincode::serde::decode_from_slice(
                &encoded,
                bincode::config::legacy().with_limit::<MAX_PAYLOAD_BYTES>(),
            )
            .map_err(corrupted)?;
            if used != encoded.len() {
                return Err(corrupted("trailing typed payload re-encode"));
            }
            Ok(state)
        }
        _ => unreachable!("validated above"),
    }
}

fn wire_v3_from_typed(row: &PartitionContinuationRecordSnapshot) -> PartitionContinuationWireV3 {
    PartitionContinuationWireV3 {
        modules: row.modules.clone(),
        cells: row.cells.clone(),
        dirty: row.dirty.clone(),
        observations: row.observations.clone().expect("validated v3 observations"),
        scalar_stamps: row
            .scalar_stamps
            .as_ref()
            .expect("validated v3 scalar stamps")
            .iter()
            .map(|(id, stamp, applied)| (*id, stamp_to_wire(*stamp), *applied))
            .collect(),
        scalar_cells: row
            .scalar_cells
            .as_ref()
            .expect("validated v3 scalar cells")
            .as_ref()
            .map(|grid| PartitionScalarGridWire {
                width: grid.width,
                height: grid.height,
                cells: grid.cells.clone(),
            }),
    }
}

fn stamp_to_typed(stamp: crate::game_logic::partition_manager::HostPartitionAffectStamp) -> PartitionAffectStampSnapshot {
    PartitionAffectStampSnapshot {
        x_bits: stamp.x.to_bits(),
        z_bits: stamp.z.to_bits(),
        range_bits: stamp.range.to_bits(),
        value: stamp.value,
        threat: stamp.threat,
        mask: stamp.mask,
    }
}

fn stamp_wire_to_typed(stamp: PartitionAffectStampWire) -> PartitionAffectStampSnapshot {
    PartitionAffectStampSnapshot {
        x_bits: stamp.x.to_bits(),
        z_bits: stamp.z.to_bits(),
        range_bits: stamp.range.to_bits(),
        value: stamp.value,
        threat: stamp.threat,
        mask: stamp.mask,
    }
}

fn stamp_to_wire(stamp: PartitionAffectStampSnapshot) -> PartitionAffectStampWire {
    PartitionAffectStampWire {
        x: f32::from_bits(stamp.x_bits),
        z: f32::from_bits(stamp.z_bits),
        range: f32::from_bits(stamp.range_bits),
        value: stamp.value,
        threat: stamp.threat,
        mask: stamp.mask,
    }
}

fn stamp_to_native(stamp: PartitionAffectStampSnapshot) -> crate::game_logic::partition_manager::HostPartitionAffectStamp {
    crate::game_logic::partition_manager::HostPartitionAffectStamp {
        x: f32::from_bits(stamp.x_bits),
        z: f32::from_bits(stamp.z_bits),
        range: f32::from_bits(stamp.range_bits),
        value: stamp.value,
        threat: stamp.threat,
        mask: stamp.mask,
    }
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let state = world.capture_partition_continuation().map_err(corrupted)?;
    let payload = bincode_legacy::serialize(&state).map_err(corrupted)?;
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(corrupted("payload exceeds save size limit"));
    }
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}
pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { state: None });
    };
    let state = match record.typed_payload() {
        Some(LifecycleRecordPayload::PartitionContinuation(row)) => {
            Some(state_from_typed(record.version(), row)?)
        }
        Some(_) => return Err(corrupted("invalid typed partition representation")),
        None => {
            let row = decode_legacy_payload(record.version(), record.payload())?;
            Some(state_from_typed(record.version(), &row)?)
        }
    };
    Ok(Decoded { state })
}
pub(super) fn validate(
    state: Option<&PartitionContinuation>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
    shroud: &gamelogic::system::shroud_manager::ShroudSnapshot,
) -> SaveLoadResult<()> {
    if let Some(state) = state {
        state
            .validate_cell_bounds(shroud.grid.as_ref().map(|grid| [grid.width, grid.height]))
            .map_err(corrupted)?;
        state
            .validate(&objects.keys().map(|id| id.0).collect())
            .map_err(corrupted)?;
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("native partition continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use crate::save_load::SnapshotBuilder;
    #[test]
    fn malformed_native_partition_frame_fails_before_receiving_roster_retirement() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "malformed_native_partition_frame_fails_before_receiving_roster_retirement",
            || {
                let mut owner = GameLogic::new();
                owner.templates.insert(
                    "PartitionPreflight".into(),
                    ThingTemplate::new("PartitionPreflight"),
                );
                let id = owner
                    .create_object("PartitionPreflight", Team::USA, glam::Vec3::ZERO)
                    .unwrap();
                let token = owner.objects[&id].visual_draw_identity_token.clone();
                let builder = SnapshotBuilder::new();
                let mut snapshot = builder.create_world_snapshot(&owner).unwrap();
                snapshot
                    .lifecycle_records
                    .partition_continuation
                    .as_mut()
                    .unwrap()
                    .version = u32::MAX;
                assert!(
                    builder
                        .restore_from_snapshot(&snapshot, &mut owner)
                        .is_err()
                );
                assert!(std::sync::Arc::ptr_eq(
                    &token,
                    &owner.objects[&id].visual_draw_identity_token
                ));
                assert_eq!(
                    owner.objects[&id].health.current,
                    owner.objects[&id].health.maximum
                );
            },
        );
    }
    #[test]
    fn malformed_native_scalar_cells_and_roster_fail_before_live_replacement() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "malformed_native_scalar_cells_and_roster_fail_before_live_replacement",
            || {
                let mut owner = GameLogic::new();
                owner.initialize_receiving_partition_grid().unwrap();
                owner.admit_receiving_module_content(crate::assets::ReceivingObjectContent::from_sources([(
                "scalar-preflight.ini".into(),
                "Object ScalarPreflight\nKindOf = VEHICLE\nVisionRange = 80\nShroudClearingRange = 80\nThreatValue = 17\nBody = ActiveBody BodyTag\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n".into(),
            )]).unwrap()).unwrap();
                owner.add_player(crate::game_logic::Player::new(
                    0,
                    Team::USA,
                    "Scalar preflight",
                    true,
                ));
                let id = owner
                    .create_object("ScalarPreflight", Team::USA, glam::Vec3::ZERO)
                    .unwrap();
                owner.update_owned_partition_with_effects(&mut Default::default()).unwrap();
                let token = owner
                    .host_object(id)
                    .unwrap()
                    .visual_draw_identity_token
                    .clone();
                let builder = SnapshotBuilder::new();
                for kind in 0..4 {
                    let mut snapshot = builder.create_world_snapshot(&owner).unwrap();
                    let record = snapshot
                        .lifecycle_records
                        .partition_continuation
                        .as_ref()
                        .unwrap();
                    assert_eq!(record.version, VERSION);
                    let mut row = match &record.payload {
                        LifecycleRecordPayload::PartitionContinuation(row) => row.clone(),
                        _ => panic!("PCOI capture must be typed"),
                    };
                    match kind {
                        0 => {
                            row.scalar_cells.as_mut().unwrap().as_mut().unwrap().width = 1;
                        }
                        1 => {
                            row.scalar_cells.as_mut().unwrap().as_mut().unwrap().cells[0].0 =
                                u32::MAX;
                        }
                        2 => {
                            let cells = &mut row
                                .scalar_cells
                                .as_mut()
                                .unwrap()
                                .as_mut()
                                .unwrap()
                                .cells;
                            let first = cells[0].clone();
                            cells.push(first);
                        }
                        _ => row.scalar_stamps.as_mut().unwrap()[0].0 = u32::MAX,
                    }
                    snapshot
                        .lifecycle_records
                        .partition_continuation
                        .as_mut()
                        .unwrap()
                        .payload = LifecycleRecordPayload::PartitionContinuation(row);
                    let bytes = bincode_legacy::serialize(&snapshot).unwrap();
                    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
                    assert!(builder.restore_from_snapshot(&decoded, &mut owner).is_err());
                    assert!(std::sync::Arc::ptr_eq(
                        &token,
                        &owner.host_object(id).unwrap().visual_draw_identity_token
                    ));
                    assert_eq!(owner.host_object(id).unwrap().health.current, 40.);
                    assert_eq!(owner.world_services.shroud().lock().unwrap().host_scalar_value_at(
                    &glam::Vec3::new(0.,0.,0.),0,
                    gamelogic::object::collide::partition_manager::ValueOrThreat::ThreatValue),Some(17));
                }
            },
        );
    }
}


#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample() -> PartitionContinuationRecordSnapshot {
        PartitionContinuationRecordSnapshot {
            modules: vec![(7, vec![(1, 2), (3, 4)])],
            cells: vec![((1, 2), vec![7])],
            dirty: vec![(7, true, false)],
            observations: Some(vec![(7, Some((1, 2)))]),
            scalar_stamps: Some(vec![(7, PartitionAffectStampSnapshot {
                x_bits: (-0.0f32).to_bits(),
                z_bits: f32::MIN_POSITIVE.to_bits(),
                range_bits: 12.5f32.to_bits(),
                value: 3,
                threat: 4,
                mask: 5,
            }, true)]),
            scalar_cells: Some(Some(PartitionScalarGridSnapshot {
                width: 2,
                height: 2,
                cells: vec![(3, {
                    let mut cash = [0u32; 16];
                    cash[0] = 9;
                    cash
                }, [0u32; 16])],
            })),
        }
    }

    #[test]
    fn legacy_payload_round_trips_exact_ieee_bits_row_order_and_rejects_trailing_bytes() {
        let typed = sample();
        let legacy = encode_typed_payload(VERSION, &typed).unwrap();
        let decoded = decode_legacy_payload(VERSION, &legacy).unwrap();
        assert_eq!(decoded, typed);
        assert_eq!(encode_typed_payload(VERSION, &decoded).unwrap(), legacy);
        let mut trailing = legacy.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(VERSION, &trailing).is_err());
    }

    #[test]
    fn historical_versions_reencode_without_inventing_later_fields() {
        let v3 = sample();
        let mut v1 = v3.clone();
        v1.observations = None;
        v1.scalar_stamps = None;
        v1.scalar_cells = None;
        let v1_bytes = encode_typed_payload(1, &v1).unwrap();
        assert_eq!(decode_legacy_payload(1, &v1_bytes).unwrap(), v1);
        let mut v2 = v3.clone();
        v2.scalar_cells = None;
        let v2_bytes = encode_typed_payload(2, &v2).unwrap();
        assert_eq!(decode_legacy_payload(2, &v2_bytes).unwrap(), v2);
    }

    #[test]
    fn malformed_rows_reject_duplicates_bad_versions_nonfinite_floats_and_wrong_shapes() {
        let mut duplicate = sample();
        duplicate.modules.push((7, Vec::new()));
        assert!(validate_typed_payload(VERSION, &duplicate).is_err());
        let mut nonfinite = sample();
        nonfinite.scalar_stamps.as_mut().unwrap()[0].1.range_bits = f32::INFINITY.to_bits();
        assert!(validate_typed_payload(VERSION, &nonfinite).is_err());
        let mut wrong_shape = sample();
        wrong_shape.scalar_cells = None;
        assert!(validate_typed_payload(VERSION, &wrong_shape).is_err());
        assert!(validate_typed_payload(4, &sample()).is_err());
    }
}
