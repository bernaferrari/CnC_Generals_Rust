//! Persist live Inferno Cannon FireFieldSmall burn zones.
//!
//! C++ FireFieldSmall objects persist via `DeletionUpdate::xfer` `m_dieFrame`
//! and `FireWeaponUpdate::xfer` weapon/`m_initialDelayFrame`. Leftover
//! `deletion_update.rs` / `fire_weapon_update.rs` already match those tables.
//! Live stores expires/next_tick/BlackNapalm on `GameLogic.inferno_fire_zones`.
//! Those records were live-only — a mid-burn save dropped remaining DoT.
//!
//! The world snapshot captures the ordered registry directly from its Sim owner.
//! Restore replaces the live registry and never re-runs `spawn_zone`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_inferno_cannon::HostInfernoFireZoneRegistry;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::inferno_fire::{InfernoFireRecordSnapshot, InfernoFireZoneSnapshot};
use std::collections::HashSet;

const INFR_MAGIC: &[u8; 4] = b"INFR";
const INFR_VERSION: u32 = 1;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.inferno_fire_zones.snapshot();
    if payload.zones.is_empty() && payload.zones_spawned == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::inferno_fires(
        INFR_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(INFR_MAGIC) else {
        game_logic.inferno_fire_zones.clear();
        return Ok(());
    };
    if record.version() != INFR_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown INFR record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::InfernoFires(snapshot)) = record.typed_payload() else {
        return Err(corrupted("invalid typed inferno-fire representation"));
    };
    validate_typed_payload(snapshot)?;
    game_logic.inferno_fire_zones = HostInfernoFireZoneRegistry::from_snapshot(snapshot);
    Ok(())
}

pub(super) fn validate_typed_payload(payload: &InfernoFireRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() {
        return Err(corrupted("invalid inferno-fire damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.zones.len());
    for zone in &payload.zones {
        if zone.source_object.0 == 0 || !seen.insert(zone.id) {
            return Err(corrupted("invalid or duplicate inferno-fire zone"));
        }
        if !zone.position().is_finite()
            || !zone.radius().is_finite()
            || zone.radius() < 0.0
            || !zone.damage_per_tick().is_finite()
            || zone.damage_per_tick() < 0.0
            || !zone.total_damage_applied().is_finite()
            || zone.total_damage_applied() < 0.0
        {
            return Err(corrupted("invalid inferno-fire zone state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("inferno-fire continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    fn sample_zone(id: u32) -> InfernoFireZoneSnapshot {
        InfernoFireZoneSnapshot {
            id,
            source_object: ObjectId(7),
            source_team: Team::China,
            position_bits: [40.0f32.to_bits(), 0.0f32.to_bits(), 12.0f32.to_bits()],
            radius_bits: 30.0f32.to_bits(),
            damage_per_tick_bits: 7.5f32.to_bits(),
            activate_frame: 10,
            expires_frame: 85,
            next_tick_frame: 18,
            upgraded: true,
            total_damage_applied_bits: 15.0f32.to_bits(),
            damage_applications: 2,
            objects_destroyed: 1,
        }
    }

    fn sample_payload() -> InfernoFireRecordSnapshot {
        InfernoFireRecordSnapshot {
            next_id: 1,
            zones: vec![sample_zone(0)],
            zones_spawned: 1,
            fire_field_objects_spawned: 1,
            expirations: 0,
            total_damage_applied_bits: 15.0f32.to_bits(),
            damage_applications: 2,
            objects_destroyed: 1,
        }
    }

    #[test]
    fn snapshot_round_trips_inferno_zones() {
        let mut source = GameLogic::new();
        source.inferno_fire_zones.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(40.0, 0.0, 12.0),
            10,
            true,
        );

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(INFR_MAGIC)
                .is_some(),
            "the snapshot must capture the active fire zone"
        );

        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(restored.inferno_fire_zones.active_count(), 1);
        let zone = &restored.inferno_fire_zones.active_zones()[0];
        assert!(zone.upgraded);
        assert_eq!(
            zone.expires_frame,
            10 + crate::game_logic::INFERNO_FIRE_DURATION_FRAMES
        );
    }

    #[test]
    fn absent_suffix_clears_stale_inferno_zones() {
        let mut logic = GameLogic::new();
        logic
            .inferno_fire_zones
            .spawn_zone(ObjectId(1), Team::China, Vec3::ZERO, 0, false);
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.inferno_fire_zones.active_count(), 0);
    }

    #[test]
    fn typed_inferno_fire_snapshot_preserves_allocator_and_float_bits() {
        let mut snapshot = sample_payload();
        snapshot.zones[0].position_bits[1] = (-0.0f32).to_bits();
        let mut registry = HostInfernoFireZoneRegistry::from_snapshot(&snapshot);
        assert_eq!(registry.snapshot(), snapshot);
        assert_eq!(registry.alloc_id(), snapshot.next_id);
    }

    #[test]
    fn malformed_typed_inferno_fire_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.inferno_fire_zones.spawn_zone(
            ObjectId(1),
            Team::China,
            Vec3::new(40.0, 0.0, 12.0),
            10,
            true,
        );
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::InfernoFires(payload) = &mut snapshot
            .lifecycle_records
            .inferno_fire
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-76 INFR payload must be typed state");
        };
        payload.zones[0].radius_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .inferno_fire_zones
            .spawn_zone(ObjectId(2), Team::USA, Vec3::ZERO, 4, false);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid inferno-fire zone state"),
            "{error}"
        );
        assert_eq!(receiving.inferno_fire_zones.active_count(), 1);
        assert_eq!(
            receiving.inferno_fire_zones.active_zones()[0].source_object,
            ObjectId(2)
        );
    }

    #[test]
    fn duplicate_typed_inferno_fire_zone_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.zones.push(sample_zone(0));
        payload.zones[1].source_object = ObjectId(8);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn inferno_fire_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::InfernoFires(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic INFR payload on CPRJ must be rejected"),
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
