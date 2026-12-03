//! Exact native partition history. PCOI is a native extension, not original wire parity.
use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::partition_manager::PartitionContinuation;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
const TAG: &[u8; 4] = b"PCOI";
const VERSION: u32 = 3;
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

pub(crate) fn validate_typed_payload(
    version: u32,
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<()> {
    if !matches!(version, 1 | 2 | VERSION) {
        return Err(corrupted("unknown version"));
    }
    match version {
        1 if row.observations.is_some()
            || row.scalar_stamps.is_some()
            || row.scalar_cells.is_some() =>
        {
            return Err(corrupted("v1 partition record carries later fields"));
        }
        2 if row.observations.is_none()
            || row.scalar_stamps.is_none()
            || row.scalar_cells.is_some() =>
        {
            return Err(corrupted("v2 partition record has invalid field shape"));
        }
        VERSION
            if row.observations.is_none()
                || row.scalar_stamps.is_none()
                || row.scalar_cells.is_none() =>
        {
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

fn state_from_typed(
    version: u32,
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<PartitionContinuation> {
    validate_typed_payload(version, row)?;
    if version == 1 {
        return Ok(PartitionContinuation::from_native_v1(
            row.modules.clone(),
            row.cells.clone(),
            row.dirty.clone(),
        ));
    }

    let observations = row
        .observations
        .clone()
        .expect("validated partition observations");
    let scalar_stamps = row
        .scalar_stamps
        .as_ref()
        .expect("validated partition scalar stamps")
        .iter()
        .map(|(id, stamp, applied)| (*id, stamp_to_native(*stamp), *applied))
        .collect();
    let scalar_cells = row.scalar_cells.as_ref().map(|grid| {
        grid.as_ref().map(|grid| {
            generals_sim::shroud::HostScalarGridSnapshot::from_parts(
                [grid.width, grid.height],
                grid.cells.clone(),
            )
        })
    });

    Ok(PartitionContinuation::from_save_record_v2_or_later(
        row.modules.clone(),
        row.cells.clone(),
        row.dirty.clone(),
        observations,
        scalar_stamps,
        scalar_cells,
    ))
}

fn stamp_to_native(
    stamp: PartitionAffectStampSnapshot,
) -> crate::game_logic::partition_manager::HostPartitionAffectStamp {
    crate::game_logic::partition_manager::HostPartitionAffectStamp {
        x: f32::from_bits(stamp.x_bits),
        z: f32::from_bits(stamp.z_bits),
        range: f32::from_bits(stamp.range_bits),
        value: stamp.value,
        threat: stamp.threat,
        mask: stamp.mask,
    }
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<super::LifecycleRecordSnapshot> {
    let state = world.capture_partition_continuation().map_err(corrupted)?;
    let payload = state.into_save_record();
    validate_typed_payload(VERSION, &payload)?;
    Ok(super::LifecycleRecordSnapshot::partition_continuation(
        VERSION, payload,
    ))
}
pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { state: None });
    };
    let Some(LifecycleRecordPayload::PartitionContinuation(row)) = record.typed_payload() else {
        return Err(corrupted("invalid typed partition representation"));
    };
    Ok(Decoded {
        state: Some(state_from_typed(record.version(), row)?),
    })
}
pub(super) fn validate(
    state: Option<&PartitionContinuation>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
    shroud: &generals_sim::shroud::ShroudSnapshot,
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
                owner
                    .update_owned_partition_with_effects(&mut Default::default())
                    .unwrap();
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
                            let cells =
                                &mut row.scalar_cells.as_mut().unwrap().as_mut().unwrap().cells;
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
                    assert!(
                        builder
                            .restore_from_snapshot(&snapshot, &mut owner)
                            .is_err()
                    );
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
            scalar_stamps: Some(vec![(
                7,
                PartitionAffectStampSnapshot {
                    x_bits: (-0.0f32).to_bits(),
                    z_bits: f32::MIN_POSITIVE.to_bits(),
                    range_bits: 12.5f32.to_bits(),
                    value: 3,
                    threat: 4,
                    mask: 5,
                },
                true,
            )]),
            scalar_cells: Some(Some(PartitionScalarGridSnapshot {
                width: 2,
                height: 2,
                cells: vec![(
                    3,
                    {
                        let mut cash = [0u32; 16];
                        cash[0] = 9;
                        cash
                    },
                    [0u32; 16],
                )],
            })),
        }
    }

    #[test]
    fn typed_partition_state_restores_exact_ieee_bits_and_cell_order() {
        let typed = sample();
        assert_eq!(
            state_from_typed(VERSION, &typed)
                .unwrap()
                .into_save_record(),
            typed
        );
    }

    #[test]
    fn older_typed_versions_preserve_their_omitted_grid_semantics() {
        let mut v1 = sample();
        v1.observations = None;
        v1.scalar_stamps = None;
        v1.scalar_cells = None;
        let old = state_from_typed(1, &v1).unwrap();
        old.validate_cell_bounds(Some([8, 8])).unwrap();
        assert_eq!(old.into_save_record().observations, Some(vec![(7, None)]));

        let mut v2 = sample();
        v2.scalar_cells = None;
        let old = state_from_typed(2, &v2).unwrap();
        old.validate_cell_bounds(Some([8, 8])).unwrap();
        let recaptured = old.into_save_record();
        assert_eq!(recaptured.scalar_cells, Some(None));
        assert_eq!(recaptured.scalar_stamps, v2.scalar_stamps);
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
