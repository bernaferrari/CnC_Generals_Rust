//! Persist live GPS Scrambler GrantStealth grow-radius pulse.
//!
//! C++ `GrantStealthBehavior::xfer` (`GrantStealthBehavior.cpp:201-218`)
//! writes v1 UpdateModule base plus `m_radiusParticleSystemID` and
//! `m_currentScanRadius`. Leftover `GrantStealthBehavior::xfer` already
//! writes the particle-system id and `current_scan_radius`. Live GPS is
//! `GameLogic.gps_scramblers` (`HostGpsScrambler`: grow_index, growing,
//! marker_id). Those records were live-only — a mid-GPS save kept already-
//! granted stealth but dropped the remaining grow pulse so units between
//! the current radius and 100wu never received stealth.
//!
//! The world snapshot captures the ordered registry directly from its Sim owner.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_gps_scrambler::HostGpsScramblerRegistry;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::gps_scrambler::{GpsScramblerRecordSnapshot, GpsScramblerSnapshot};
use std::collections::HashSet;

const GPSG_MAGIC: &[u8; 4] = b"GPSG";
const GPSG_VERSION: u32 = 1;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.gps_scramblers.snapshot();
    if payload.activations.is_empty() && payload.activation_count == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::gps_scramblers(
        GPSG_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(GPSG_MAGIC) else {
        game_logic.gps_scramblers.clear();
        return Ok(());
    };
    if record.version() != GPSG_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown GPSG record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::GpsScramblers(snapshot)) = record.typed_payload() else {
        return Err(corrupted("invalid typed GPS-scrambler representation"));
    };
    validate_typed_payload(snapshot)?;
    game_logic.gps_scramblers = HostGpsScramblerRegistry::from_snapshot(snapshot);
    Ok(())
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &GpsScramblerRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.activations.len());
    for activation in &payload.activations {
        if !seen.insert(activation.id)
            || activation.caster_id.is_some_and(|id| id.0 == 0)
            || activation.marker_id.is_some_and(|id| id.0 == 0)
        {
            return Err(corrupted("invalid or duplicate GPS-scrambler activation"));
        }
        if !activation.location().is_finite()
            || !activation.radius().is_finite()
            || activation.radius() < 0.0
        {
            return Err(corrupted("invalid GPS-scrambler activation state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("GPS-scrambler continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use crate::game_logic::host_gps_scrambler::{GPS_SCRAMBLER_START_RADIUS, HostGpsScrambler};
    use glam::Vec3;

    fn sample_activation(id: u32) -> GpsScramblerSnapshot {
        GpsScramblerSnapshot {
            id,
            player_id: 1,
            location_bits: [80.0f32.to_bits(), 0.0f32.to_bits(), 20.0f32.to_bits()],
            radius_bits: (GPS_SCRAMBLER_START_RADIUS + 30.0).to_bits(),
            activate_frame: 40,
            caster_id: Some(ObjectId(5)),
            grants: 3,
            grow_index: 3,
            growing: true,
            marker_id: Some(ObjectId(9)),
        }
    }

    fn sample_payload() -> GpsScramblerRecordSnapshot {
        GpsScramblerRecordSnapshot {
            next_id: 1,
            activations: vec![sample_activation(0)],
            activation_count: 1,
            grant_count: 3,
            grow_pulses: 1,
            markers_spawned: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        let id = source.gps_scramblers.alloc_id();
        source.gps_scramblers.record_activation(HostGpsScrambler {
            id,
            player_id: 1,
            location: Vec3::new(80.0, 0.0, 20.0),
            radius: GPS_SCRAMBLER_START_RADIUS + 30.0,
            activate_frame: 40,
            caster_id: Some(ObjectId(5)),
            grants: 3,
            grow_index: 3,
            growing: true,
            marker_id: Some(ObjectId(9)),
        });
        source.gps_scramblers.record_marker_spawn();
        source.gps_scramblers.record_grow_pulse();
        source
    }

    #[test]
    fn snapshot_round_trips_gps_grow_pulse() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(GPSG_MAGIC)
                .is_some(),
            "the snapshot must capture the active GPS pulse"
        );

        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let reg = restored.gps_scramblers();
        assert_eq!(reg.activation_count(), 1);
        assert_eq!(reg.grant_count(), 3);
        let pulse = &reg.activations()[0];
        assert_eq!(pulse.grow_index, 3);
        assert!(pulse.growing);
        assert_eq!(pulse.marker_id, Some(ObjectId(9)));
        assert_eq!(pulse.caster_id, Some(ObjectId(5)));
        assert_eq!(
            pulse.radius.to_bits(),
            (GPS_SCRAMBLER_START_RADIUS + 30.0).to_bits()
        );
    }

    #[test]
    fn absent_record_clears_stale_gps_pulses() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert!(logic.gps_scramblers.activations().is_empty());
        assert_eq!(logic.gps_scramblers.activation_count(), 0);
    }

    #[test]
    fn typed_gps_scrambler_snapshot_preserves_allocator_and_float_bits() {
        let mut snapshot = sample_payload();
        snapshot.activations[0].location_bits[1] = (-0.0f32).to_bits();
        let mut registry = HostGpsScramblerRegistry::from_snapshot(&snapshot);
        assert_eq!(registry.snapshot(), snapshot);
        assert_eq!(registry.alloc_id(), snapshot.next_id);
    }

    #[test]
    fn malformed_typed_gps_scrambler_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::GpsScramblers(payload) = &mut snapshot
            .lifecycle_records
            .gps_scrambler
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-77 GPSG payload must be typed state");
        };
        payload.activations[0].radius_bits = f32::NAN.to_bits();

        let mut receiving = seed_source();
        receiving.gps_scramblers.clear();
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid GPS-scrambler activation state"),
            "{error}"
        );
        assert!(receiving.gps_scramblers.activations().is_empty());
    }

    #[test]
    fn duplicate_typed_gps_scrambler_activation_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.activations.push(sample_activation(0));
        payload.activations[1].caster_id = Some(ObjectId(8));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn gps_scrambler_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::GpsScramblers(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic GPSG payload on CPRJ must be rejected"),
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
