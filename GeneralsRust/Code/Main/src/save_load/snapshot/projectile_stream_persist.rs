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
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore replaces the live registry and never calls `add_projectile`, so
//! a load cannot insert a retarget hole or re-create the trail.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use generals_sim::combat::projectile_stream::ProjectileStreamRegistry;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const PJST_MAGIC: &[u8; 4] = b"PJST";
pub(crate) const PJST_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ProjectileStreamPersistPayload {
    registry: ProjectileStreamRegistry,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.registry.is_empty() {
        return Ok(None);
    }
    let payload = registry_to_rows(&payload.registry)?;
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::projectile_streams(PJST_VERSION, payload)))
}

#[cfg(test)]
pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.registry.is_empty() {
        return;
    }
    let Ok(encoded) = bincode_legacy::serialize(&payload) else {
        return;
    };
    bytes.extend_from_slice(PJST_MAGIC);
    append_u32(bytes, PJST_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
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
    if let Some(typed_payload) = record.typed_payload() {
        let LifecycleRecordPayload::ProjectileStreams(rows) = typed_payload else {
            return Err(corrupted("invalid typed projectile-stream representation"));
        };
        if record.version() != PJST_VERSION {
            return Err(corrupted("invalid typed projectile-stream version"));
        }
        let encoded = encode_typed_payload(rows)?;
        let (payload, used): (ProjectileStreamPersistPayload, usize) =
            bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
                .map_err(corrupted)?;
        if used != encoded.len() {
            return Err(corrupted("trailing payload or duplicate frame"));
        }
        game_logic.projectile_streams = payload.registry;
        return Ok(());
    }
    match record.version() {
        2 => {
            let payload: ProjectileStreamPersistPayload = record.decode_payload()?;
            game_logic.projectile_streams = payload.registry;
        }
        1 => {
            #[derive(Deserialize)]
            struct V1Payload {
                registry: generals_sim::combat::projectile_stream::ProjectileStreamRegistryV1Compat,
            }
            let payload: V1Payload = record.decode_payload()?;
            game_logic
                .projectile_streams
                .restore_from_v1_shooter_map(payload.registry.into_shooter_map());
        }
        other => {
            return Err(SaveLoadError::Corrupted(format!(
                "unknown PJST suffix version {other}"
            )));
        }
    }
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

pub(crate) fn encode_typed_payload(
    rows: &[ProjectileStreamRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(rows)?;
    let mut streams = std::collections::HashMap::new();
    for row in rows {
        streams.insert(
            generals_sim::combat::projectile_stream::ProjectileStreamKey::new(row.shooter, row.slot),
            generals_sim::combat::projectile_stream::ProjectileStreamState {
                stream_name: row.stream_name.clone(),
                points: row.points_bits.iter().map(|p| bits_to_vec3(*p)).collect(),
                target_id: row.target_id,
                target_pos: row.target_pos_bits.map(bits_to_vec3),
                last_frame: row.last_frame,
            },
        );
    }
    let mut registry = ProjectileStreamRegistry::new();
    registry.restore(streams);
    bincode_legacy::serialize(&ProjectileStreamPersistPayload { registry }).map_err(corrupted)
}

pub(crate) fn decode_legacy_payload(
    version: u32,
    bytes: &[u8],
) -> SaveLoadResult<Vec<ProjectileStreamRecordSnapshot>> {
    match version {
        1 => {
            #[derive(Deserialize)]
            struct V1Payload {
                registry: generals_sim::combat::projectile_stream::ProjectileStreamRegistryV1Compat,
            }
            let (payload, used): (V1Payload, usize) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            let mut registry = ProjectileStreamRegistry::new();
            registry.restore_from_v1_shooter_map(payload.registry.into_shooter_map());
            registry_to_rows(&registry)
        }
        PJST_VERSION => {
            let (payload, used): (ProjectileStreamPersistPayload, usize) =
                bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
            if used != bytes.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            registry_to_rows(&payload.registry)
        }
        other => Err(corrupted(format!("unknown PJST suffix version {other}"))),
    }
}

fn registry_to_rows(
    registry: &ProjectileStreamRegistry,
) -> SaveLoadResult<Vec<ProjectileStreamRecordSnapshot>> {
    let rows = registry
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
        .collect::<Vec<_>>();
    validate_typed_payload(&rows)?;
    Ok(rows)
}

pub(crate) fn validate_typed_payload(rows: &[ProjectileStreamRecordSnapshot]) -> SaveLoadResult<()> {
    let mut keys = std::collections::HashSet::new();
    for row in rows {
        if row.shooter.0 == 0
            || row.stream_name.is_empty()
            || row.points_bits.len() > generals_sim::combat::projectile_stream::MAX_PROJECTILE_STREAM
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
    glam::Vec3::new(f32::from_bits(bits[0]), f32::from_bits(bits[1]), f32::from_bits(bits[2]))
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("projectile-stream lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> ProjectileStreamPersistPayload {
    ProjectileStreamPersistPayload {
        registry: game_logic.projectile_streams.clone(),
    }
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
pub(crate) fn apply_from_lifecycle_tail(bytes: &[u8], world: &mut GameLogic) -> SaveLoadResult<()> {
    apply(&LifecycleRecords::parse(bytes)?, world)
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::combat::projectile_stream::STREAM_HOLE;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_flame_trail() {
        // Drive PJST append/apply directly so this residual does not depend on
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

        let mut tail = Vec::new();
        append_to_lifecycle_tail(&mut tail, &source);
        assert!(
            LifecycleRecords::parse(&tail)
                .unwrap()
                .get(PJST_MAGIC)
                .is_some(),
            "PJST suffix must be appended to lifecycle tail"
        );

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
        apply(&LifecycleRecords::parse(&tail).unwrap(), &mut restored).expect("restore");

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
    fn absent_suffix_clears_stale_trails() {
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
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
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
    fn typed_payload_reencodes_exact_legacy_shape_and_ieee_bits() {
        let rows = rows();
        let encoded = encode_typed_payload(&rows).unwrap();
        assert_eq!(decode_legacy_payload(PJST_VERSION, &encoded).unwrap(), rows);
        assert_eq!(encode_typed_payload(&rows).unwrap(), encoded);
    }

    #[test]
    fn trailing_and_duplicate_rows_reject_before_receiver_mutation() {
        let rows = rows();
        let mut encoded = encode_typed_payload(&rows).unwrap();
        encoded.push(0);
        assert!(decode_legacy_payload(PJST_VERSION, &encoded).is_err());
        let mut duplicate = rows.clone();
        duplicate.push(rows[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut malformed = rows;
        malformed[0].points_bits[0][1] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&malformed).is_err());
    }

    #[test]
    fn legacy_v1_lifts_to_slot_zero_once() {
        let mut source = GameLogic::new();
        source.projectile_streams.add_projectile(
            ObjectId(3),
            0,
            "Stream",
            glam::Vec3::new(1.0, 2.0, 3.0),
            None,
            None,
            9,
        );
        let mut map = std::collections::HashMap::new();
        for (key, state) in source.projectile_streams.snapshot() {
            map.insert(key.shooter, state.clone());
        }
        #[derive(Serialize)]
        struct V1Mirror {
            registry: std::collections::BTreeMap<
                ObjectId,
                generals_sim::combat::projectile_stream::ProjectileStreamState,
            >,
        }
        let bytes = bincode_legacy::serialize(&V1Mirror {
            registry: map.into_iter().collect(),
        })
        .unwrap();
        let rows = decode_legacy_payload(1, &bytes).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].slot, 0);
        assert_eq!(rows[0].shooter, ObjectId(3));
    }
}
