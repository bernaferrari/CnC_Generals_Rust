//! Persist live ProjectileStream trail rings.
//!
//! C++ `ProjectileStreamUpdate::xfer` v2
//! (`ProjectileStreamUpdate.cpp:209-238`) writes UpdateModule base,
//! `m_projectileIDs[MAX_PROJECTILE_STREAM]`, `m_nextFreeIndex`,
//! `m_firstValidIndex`, `m_owningObject`, and v2 `m_targetObject` +
//! `m_targetPosition`. Leftover `ProjectileStreamUpdate::xfer` already
//! matches that table. Live stores the same residual on
//! `GameLogic.projectile_streams` (`ProjectileStreamState`: ring of
//! points, target id/pos). Construct / reset clear the registry — a
//! mid-flame save dropped the ribbon.
//!
//! Restore replaces the live registry and never calls `add_projectile`, so
//! a load cannot insert a retarget hole or re-create the trail.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::combat::projectile_stream::{
    ProjectileStreamKey, ProjectileStreamRegistry, ProjectileStreamState,
};
use serde::{Deserialize, Serialize};

const PJST_MAGIC: &[u8; 4] = b"PJST";
pub(crate) const PJST_VERSION: u32 = 2;

pub(crate) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let registry = &game_logic.projectile_streams;
    if registry.is_empty() {
        return Ok(None);
    }
    let payload = registry_to_rows(registry);
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::projectile_streams(
        PJST_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep the previous trail.
    game_logic.projectile_streams.clear();
    let Some(record) = records.get(PJST_MAGIC) else {
        return Ok(());
    };
    if record.version() != PJST_VERSION {
        return Err(corrupted("invalid typed projectile-stream version"));
    }
    let Some(LifecycleRecordPayload::ProjectileStreams(rows)) = record.typed_payload() else {
        return Err(corrupted("invalid typed projectile-stream representation"));
    };
    validate_typed_payload(rows)?;
    game_logic.projectile_streams.restore(rows_to_streams(rows));
    Ok(())
}

/// Schema-92 typed projectile-stream row. Positional HashMap/bincode framing
/// is not wire state; every point and target position keeps exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectileStreamRecordSnapshot {
    pub shooter: ObjectId,
    pub slot: u8,
    pub stream_name: String,
    pub points_bits: Vec<[u32; 3]>,
    pub target_id: Option<ObjectId>,
    pub target_pos_bits: Option<[u32; 3]>,
    pub last_frame: u32,
}

fn rows_to_streams(
    rows: &[ProjectileStreamRecordSnapshot],
) -> std::collections::HashMap<ProjectileStreamKey, ProjectileStreamState> {
    rows.iter()
        .map(|row| {
            (
                ProjectileStreamKey::new(row.shooter, row.slot),
                ProjectileStreamState {
                    stream_name: row.stream_name.clone(),
                    points: row.points_bits.iter().map(|p| bits_to_vec3(*p)).collect(),
                    target_id: row.target_id,
                    target_pos: row.target_pos_bits.map(bits_to_vec3),
                    last_frame: row.last_frame,
                },
            )
        })
        .collect()
}

fn registry_to_rows(registry: &ProjectileStreamRegistry) -> Vec<ProjectileStreamRecordSnapshot> {
    registry
        .snapshot()
        .into_iter()
        .map(|(key, state)| ProjectileStreamRecordSnapshot {
            shooter: key.shooter,
            slot: key.slot,
            stream_name: state.stream_name.clone(),
            points_bits: state.points.iter().map(|p| vec3_to_bits(*p)).collect(),
            target_id: state.target_id,
            target_pos_bits: state.target_pos.map(vec3_to_bits),
            last_frame: state.last_frame,
        })
        .collect()
}

pub(crate) fn validate_typed_payload(
    rows: &[ProjectileStreamRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut keys = std::collections::HashSet::new();
    for row in rows {
        if row.shooter.0 == 0
            || row.stream_name.is_empty()
            || row.points_bits.len()
                > generals_sim::combat::projectile_stream::MAX_PROJECTILE_STREAM
            || row.target_id.is_some_and(|id| id.0 == 0)
            || !keys.insert((row.shooter, row.slot))
        {
            return Err(corrupted("invalid or duplicate projectile-stream row"));
        }
        for point in &row.points_bits {
            if point.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                return Err(corrupted("non-finite projectile-stream point"));
            }
        }
        if row
            .target_pos_bits
            .is_some_and(|point| point.iter().any(|bits| !f32::from_bits(*bits).is_finite()))
        {
            return Err(corrupted("non-finite projectile-stream target"));
        }
    }
    Ok(())
}

fn vec3_to_bits(point: glam::Vec3) -> [u32; 3] {
    [point.x.to_bits(), point.y.to_bits(), point.z.to_bits()]
}

fn bits_to_vec3(bits: [u32; 3]) -> glam::Vec3 {
    glam::Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("projectile-stream lifecycle record: {error}"))
}

#[cfg(test)]
pub(crate) fn apply_record(
    record: Option<super::LifecycleRecordSnapshot>,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let mut snapshot = super::WorldSnapshot::default();
    snapshot.lifecycle_records.projectile_streams = record;
    apply(
        &LifecycleRecords::from_typed(&snapshot.lifecycle_records)?,
        world,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use generals_sim::combat::projectile_stream::STREAM_HOLE;
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_flame_trail() {
        // Capture and restore the trail directly so this residual does not depend on
        // the full WorldSnapshot CommonServices/BaseAI capture path.
        let mut source = GameLogic::new();
        source.projectile_streams.add_projectile(
            ObjectId(7),
            0,
            "DragonTankFlameStream",
            Vec3::new(10.0, 0.0, 4.0),
            Some(ObjectId(11)),
            None,
            40,
        );
        source.projectile_streams.add_projectile(
            ObjectId(7),
            0,
            "DragonTankFlameStream",
            Vec3::new(12.0, 0.0, 5.0),
            Some(ObjectId(12)),
            None,
            41,
        );

        let record = capture_record(&source).expect("capture trail");
        assert!(record.is_some());

        let mut restored = GameLogic::new();
        restored.projectile_streams.add_projectile(
            ObjectId(99),
            0,
            "ToxinStream",
            Vec3::ZERO,
            None,
            None,
            1,
        );
        apply_record(record, &mut restored).expect("restore");

        let streams = restored.projectile_streams.snapshot();
        assert_eq!(streams.len(), 1);
        let (key, state) = streams[0];
        assert_eq!(key.shooter, ObjectId(7));
        assert_eq!(key.slot, 0);
        assert_eq!(state.stream_name, "DragonTankFlameStream");
        assert_eq!(state.target_id, Some(ObjectId(12)));
        assert_eq!(state.last_frame, 41);
        assert_eq!(state.points.len(), 3);
        assert_eq!(state.points[1], STREAM_HOLE);
        assert!((state.points[0].x - 10.0).abs() < 0.01);
        assert!((state.points[2].x - 12.0).abs() < 0.01);
        assert!(
            !restored
                .projectile_streams
                .snapshot()
                .iter()
                .any(|(key, _)| key.shooter == ObjectId(99)),
            "stale pre-load trail must not leak"
        );
    }

    #[test]
    fn absent_record_clears_stale_trails() {
        let mut logic = GameLogic::new();
        logic.projectile_streams.add_projectile(
            ObjectId(1),
            0,
            "DragonTankFlameStream",
            Vec3::ZERO,
            None,
            None,
            4,
        );
        apply_record(None, &mut logic).expect("apply");
        assert!(logic.projectile_streams.is_empty());
    }
}

#[cfg(test)]
mod typed_record_tests {
    use super::*;

    fn rows() -> Vec<ProjectileStreamRecordSnapshot> {
        vec![ProjectileStreamRecordSnapshot {
            shooter: ObjectId(7),
            slot: 2,
            stream_name: "DragonTankFlameStream".into(),
            points_bits: vec![
                [1.5f32.to_bits(), (-2.25f32).to_bits(), 4.0f32.to_bits()],
                [0.0f32.to_bits(), (-0.0f32).to_bits(), 8.5f32.to_bits()],
            ],
            target_id: Some(ObjectId(9)),
            target_pos_bits: None,
            last_frame: 77,
        }]
    }

    #[test]
    fn typed_payload_restores_exact_float_bits() {
        let rows = rows();
        let mut registry = ProjectileStreamRegistry::new();
        registry.restore(rows_to_streams(&rows));
        assert_eq!(registry_to_rows(&registry), rows);
    }

    #[test]
    fn duplicate_and_invalid_rows_are_rejected() {
        let rows = rows();
        let mut duplicate = rows.clone();
        duplicate.push(rows[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut malformed = rows;
        malformed[0].points_bits[0][1] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&malformed).is_err());
    }
}
