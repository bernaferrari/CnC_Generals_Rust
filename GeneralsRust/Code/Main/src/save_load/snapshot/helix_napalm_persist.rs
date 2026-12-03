//! Persist live Helix / HistoricBonus Firestorm DoT geometry.
//!
//! C++ `FirestormDynamicGeometryInfoUpdate::xfer` writes countdown/started,
//! radii/direction, particle ids, `m_effectsFired`, `m_scorchPlaced`, and
//! `m_lastDamageFrame`. Restore replaces the live registry and never re-drops.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::GameLogic;
use crate::game_logic::host_helix_napalm::HostHelixNapalmRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::helix_napalm::{HelixFirestormSnapshot, HelixNapalmRecordSnapshot};
use std::collections::HashSet;

const FSGM_MAGIC: &[u8; 4] = b"FSGM";
const FSGM_VERSION: u32 = 1;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.helix_napalm.snapshot();
    if payload.active.is_empty() && payload.drops == 0 && payload.zones_spawned == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::helix_napalm(
        FSGM_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(FSGM_MAGIC) else {
        game_logic.helix_napalm.clear();
        return Ok(());
    };
    if record.version() != FSGM_VERSION {
        return Err(corrupted(format!(
            "unknown FSGM record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::HelixNapalm(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed helix-napalm representation"));
    };
    validate_typed_payload(payload)?;
    game_logic.helix_napalm = HostHelixNapalmRegistry::from_snapshot(payload);
    Ok(())
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &HelixNapalmRecordSnapshot) -> SaveLoadResult<()> {
    if !f32::from_bits(payload.blast_damage_dealt_bits).is_finite()
        || f32::from_bits(payload.blast_damage_dealt_bits) < 0.0
        || !f32::from_bits(payload.total_fire_damage_applied_bits).is_finite()
        || f32::from_bits(payload.total_fire_damage_applied_bits) < 0.0
    {
        return Err(corrupted("invalid helix-napalm damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for zone in &payload.active {
        if zone.source_object.0 == 0 || !seen.insert(zone.id) {
            return Err(corrupted("invalid or duplicate helix-napalm row"));
        }
        let position = zone.position_bits.map(f32::from_bits);
        let radius = f32::from_bits(zone.radius_bits);
        let damage_per_tick = f32::from_bits(zone.damage_per_tick_bits);
        let total_damage = f32::from_bits(zone.total_damage_applied_bits);
        if position.iter().any(|component| !component.is_finite())
            || !radius.is_finite()
            || radius < 0.0
            || !damage_per_tick.is_finite()
            || damage_per_tick < 0.0
            || !total_damage.is_finite()
            || total_damage < 0.0
            || zone.expires_frame < zone.activate_frame
        {
            return Err(corrupted("invalid helix-napalm row state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("helix-napalm continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use generals_sim::helix_napalm::FIRESTORM_SYSTEMS;
    use glam::Vec3;

    fn sample_payload() -> HelixNapalmRecordSnapshot {
        HelixNapalmRecordSnapshot {
            next_id: 1,
            active: vec![HelixFirestormSnapshot {
                id: 0,
                source_object: ObjectId(7),
                source_team: Team::China,
                position_bits: [120.0_f32, 0.0, 40.0].map(f32::to_bits),
                radius_bits: 45.0f32.to_bits(),
                damage_per_tick_bits: 100.0f32.to_bits(),
                activate_frame: 30,
                expires_frame: 210,
                next_tick_frame: 60,
                black_napalm: false,
                total_damage_applied_bits: 25.0f32.to_bits(),
                damage_applications: 1,
                objects_destroyed: 0,
                switched_directions: true,
                scorch_placed: false,
                leftover_particle_system_ids: [0; FIRESTORM_SYSTEMS],
                leftover_effects_fired: true,
            }],
            drops: 1,
            projectile_spawns: 1,
            blast_hits: 2,
            blast_damage_dealt_bits: 150.0f32.to_bits(),
            zones_spawned: 1,
            expirations: 0,
            total_fire_damage_applied_bits: 25.0f32.to_bits(),
            fire_damage_applications: 1,
            objects_destroyed: 0,
            black_napalm_drops: 0,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        source.helix_napalm.record_drop_and_spawn_firestorm(
            ObjectId(7),
            Team::China,
            Vec3::new(120.0, 0.0, 40.0),
            30,
            false,
            2,
            150.0,
        );
        let zone = &mut source.helix_napalm.active_zones_mut()[0];
        zone.radius = 45.0;
        zone.next_tick_frame = 60;
        zone.switched_directions = true;
        zone.total_damage_applied = 25.0;
        zone.damage_applications = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_firestorm_dot_geometry() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(FSGM_MAGIC)
                .is_some()
        );
        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        assert_eq!(
            restored.helix_napalm.snapshot(),
            source.helix_napalm.snapshot()
        );
        let zone = &restored.helix_napalm.active_zones()[0];
        assert_eq!(zone.radius.to_bits(), 45.0f32.to_bits());
        assert_eq!(zone.next_tick_frame, 60);
        assert!(zone.switched_directions);
        assert_eq!(zone.total_damage_applied.to_bits(), 25.0f32.to_bits());
    }

    #[test]
    fn absent_suffix_clears_stale_firestorm() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.helix_napalm.active_count(), 0);
    }

    #[test]
    fn malformed_typed_helix_napalm_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::HelixNapalm(payload) = &mut snapshot
            .lifecycle_records
            .helix_napalm
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-80 FSGM payload must be typed state");
        };
        payload.active[0].position_bits[0] = f32::NAN.to_bits();
        let mut receiving = seed_source();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid helix-napalm row state"),
            "{error}"
        );
        assert_eq!(receiving.helix_napalm.active_count(), 1);
    }

    #[test]
    fn duplicate_typed_helix_napalm_ids_are_rejected() {
        let mut payload = sample_payload();
        let duplicate = payload.active[0].clone();
        payload.active.push(duplicate);
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn helix_napalm_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::HelixNapalm(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic FSGM payload on CPRJ must be rejected"),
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
