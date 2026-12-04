//! Exact native partition history. PCOI is a native extension, not original wire parity.
use super::ObjectSnapshot;
use crate::game_logic::partition_manager::PartitionContinuation;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
pub(super) struct Decoded {
    pub state: Option<PartitionContinuation>,
}

/// Partition registrations, dirty work, and scalar grid data for one world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartitionContinuationRecordSnapshot {
    pub modules: Vec<(u32, Vec<(i32, i32)>)>,
    pub cells: Vec<((i32, i32), Vec<u32>)>,
    pub dirty: Vec<(u32, bool, bool)>,
    pub observations: Vec<(u32, Option<(i32, i32)>)>,
    pub scalar_stamps: Vec<(u32, PartitionAffectStampSnapshot, bool)>,
    pub scalar_cells: Option<PartitionScalarGridSnapshot>,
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
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<()> {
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
    {
        let mut seen = HashSet::new();
        for (id, _) in &row.observations {
            if !modules.contains(id) || !seen.insert(*id) {
                return Err(corrupted("invalid or duplicate partition observation"));
            }
        }
    }
    {
        let mut seen = HashSet::new();
        for (id, stamp, _) in &row.scalar_stamps {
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
    if let Some(grid) = &row.scalar_cells {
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
    row: &PartitionContinuationRecordSnapshot,
) -> SaveLoadResult<PartitionContinuation> {
    validate_typed_payload(row)?;
    let scalar_stamps = row
        .scalar_stamps
        .iter()
        .map(|(id, stamp, applied)| (*id, stamp_to_native(*stamp), *applied))
        .collect();
    let scalar_cells = row.scalar_cells.as_ref().map(|grid| {
        generals_sim::shroud::HostScalarGridSnapshot::from_parts(
            [grid.width, grid.height],
            grid.cells.clone(),
        )
    });

    Ok(PartitionContinuation::from_save_record(
        row.modules.clone(),
        row.cells.clone(),
        row.dirty.clone(),
        row.observations.clone(),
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

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<PartitionContinuationRecordSnapshot> {
    let state = world.capture_partition_continuation().map_err(corrupted)?;
    let payload = state.into_save_record();
    validate_typed_payload(&payload)?;
    Ok(payload)
}
pub(super) fn decode(record: Option<&PartitionContinuationRecordSnapshot>) -> SaveLoadResult<Decoded> {
    Ok(Decoded {
        state: record.map(state_from_typed).transpose()?,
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
    fn malformed_partition_record_fails_before_receiving_roster_retirement() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "malformed_partition_record_fails_before_receiving_roster_retirement",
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
                    .modules
                    .push((0, Vec::new()));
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
                    let row = snapshot
                        .lifecycle_records
                        .partition_continuation
                        .as_mut()
                        .unwrap();
                    match kind {
                        0 => {
                            row.scalar_cells.as_mut().unwrap().width = 1;
                        }
                        1 => {
                            row.scalar_cells.as_mut().unwrap().cells[0].0 =
                                u32::MAX;
                        }
                        2 => {
                            let cells =
                                &mut row.scalar_cells.as_mut().unwrap().cells;
                            let first = cells[0].clone();
                            cells.push(first);
                        }
                        _ => row.scalar_stamps[0].0 = u32::MAX,
                    }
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
            observations: vec![(7, Some((1, 2)))],
            scalar_stamps: vec![(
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
            )],
            scalar_cells: Some(PartitionScalarGridSnapshot {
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
            }),
        }
    }

    #[test]
    fn typed_partition_state_restores_exact_ieee_bits_and_cell_order() {
        let typed = sample();
        assert_eq!(
            state_from_typed(&typed)
                .unwrap()
                .into_save_record(),
            typed
        );
    }

    #[test]
    fn malformed_rows_reject_duplicates_and_nonfinite_floats() {
        let mut duplicate = sample();
        duplicate.modules.push((7, Vec::new()));
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut nonfinite = sample();
        nonfinite.scalar_stamps[0].1.range_bits = f32::INFINITY.to_bits();
        assert!(validate_typed_payload(&nonfinite).is_err());
    }
}
