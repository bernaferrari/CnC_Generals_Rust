//! Persist live Dragon Tank FireWall burn registry.
//!
//! C++ FireWallSegment objects persist via `DeletionUpdate::xfer` `m_dieFrame`
//! plus `FireWeaponUpdate::xfer` weapon + `m_initialDelayFrame`. Leftover
//! `deletion_update.rs` / `fire_weapon_update.rs` already match those tables.
//! Live stores activate/expires/next_tick/segments on `GameLogic.fire_walls`.
//! Restore replaces the live registry and never re-runs `activate`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::GameLogic;
use crate::game_logic::host_firewall::HostFireWallRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::firewall::{
    FireWallRecordSnapshot, FireWallSegmentSnapshot, FireWallSnapshot,
};
use std::collections::HashSet;

const FWAL_MAGIC: &[u8; 4] = b"FWAL";
const FWAL_VERSION: u32 = 1;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.fire_walls.snapshot();
    if payload.active.is_empty() && payload.activations == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::fire_walls(
        FWAL_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(FWAL_MAGIC) else {
        game_logic.fire_walls.clear();
        return Ok(());
    };
    if record.version() != FWAL_VERSION {
        return Err(corrupted(format!(
            "unknown FWAL record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::FireWalls(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed firewall representation"));
    };
    validate_typed_payload(payload)?;
    game_logic.fire_walls = HostFireWallRegistry::from_snapshot(payload);
    Ok(())
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &FireWallRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() || payload.total_damage_applied() < 0.0 {
        return Err(corrupted("invalid firewall damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for wall in &payload.active {
        if wall.source_object.0 == 0 || !seen.insert(wall.id) {
            return Err(corrupted("invalid or duplicate firewall row"));
        }
        if !f32::from_bits(wall.dir_x_bits).is_finite()
            || !f32::from_bits(wall.dir_z_bits).is_finite()
            || !wall.target_position().is_finite()
            || !wall.total_damage_applied().is_finite()
            || wall.total_damage_applied() < 0.0
            || wall.expires_frame < wall.activate_frame
        {
            return Err(corrupted("invalid firewall row state"));
        }
        for segment in &wall.segments {
            if !segment.position().is_finite()
                || !segment.radius().is_finite()
                || segment.radius() < 0.0
            {
                return Err(corrupted("invalid firewall segment state"));
            }
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("firewall continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    fn sample_payload() -> FireWallRecordSnapshot {
        FireWallRecordSnapshot {
            next_id: 1,
            active: vec![FireWallSnapshot {
                id: 0,
                source_object: ObjectId(1),
                source_team: Team::China,
                upgraded: false,
                dir_x_bits: 1.0f32.to_bits(),
                dir_z_bits: 0.0f32.to_bits(),
                target_position_bits: [80.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits()],
                activate_frame: 5,
                expires_frame: 125,
                next_tick_frame: 5,
                segments: vec![FireWallSegmentSnapshot {
                    position_bits: [20.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits()],
                    radius_bits: 10.0f32.to_bits(),
                }],
                total_damage_applied_bits: 4.0f32.to_bits(),
                damage_applications: 1,
                objects_destroyed: 0,
            }],
            activations: 1,
            upgraded_activations: 0,
            crawl_steps: 0,
            expirations: 0,
            total_damage_applied_bits: 4.0f32.to_bits(),
            damage_applications: 1,
            objects_destroyed: 0,
            segments_spawned: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        source.fire_walls.activate(
            ObjectId(1),
            Team::China,
            Vec3::ZERO,
            Vec3::new(80.0, 0.0, 0.0),
            5,
            false,
        );
        source
    }

    #[test]
    fn snapshot_round_trips_firewall() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(FWAL_MAGIC)
                .is_some()
        );
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(restored.fire_walls.snapshot(), source.fire_walls.snapshot());
        assert_eq!(restored.fire_walls.active_count(), 1);
        let wall = &restored.fire_walls.active_walls()[0];
        assert_eq!(wall.activate_frame, 5);
        assert_eq!(wall.expires_frame, 125);
        assert!(!wall.segments.is_empty());
    }

    #[test]
    fn absent_suffix_clears_stale_firewall() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.fire_walls.active_count(), 0);
    }

    #[test]
    fn malformed_typed_firewall_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::FireWalls(payload) = &mut snapshot
            .lifecycle_records
            .firewall
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-79 FWAL payload must be typed state");
        };
        payload.active[0].target_position_bits[0] = f32::NAN.to_bits();
        let mut receiving = seed_source();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid firewall row state"),
            "{error}"
        );
        assert_eq!(receiving.fire_walls.active_count(), 1);
    }

    #[test]
    fn duplicate_typed_firewall_ids_are_rejected() {
        let mut payload = sample_payload();
        let duplicate = payload.active[0].clone();
        payload.active.push(duplicate);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn firewall_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::FireWalls(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic FWAL payload on CPRJ must be rejected"),
            Err(error) => error,
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
