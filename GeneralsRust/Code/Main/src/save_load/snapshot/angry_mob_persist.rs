//! Persist residual Angry Mob combat cadence. SpawnBehavior children and
//! replacement deadlines are persisted by the canonical lifecycle roster.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::GameLogic;
use crate::game_logic::host_angry_mob::HostAngryMobRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::angry_mob::AngryMobRecordSnapshot;
use std::collections::HashSet;

const AMOB_MAGIC: &[u8; 4] = b"AMOB";
const AMOB_VERSION: u32 = 2;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.angry_mobs.snapshot();
    if payload.active.is_empty() && payload.members_spawned == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::angry_mobs(
        AMOB_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(AMOB_MAGIC) else {
        game_logic.angry_mobs.clear();
        return Ok(());
    };
    if record.version() != AMOB_VERSION {
        return Err(corrupted(format!(
            "unknown AMOB record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::AngryMobs(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed angry-mob representation"));
    };
    validate_typed_payload(payload)?;
    game_logic.angry_mobs = HostAngryMobRegistry::from_snapshot(payload);
    Ok(())
}

/// Validate typed shape before any receiving world is mutated.
pub(super) fn validate_typed_payload(payload: &AngryMobRecordSnapshot) -> SaveLoadResult<()> {
    if !payload.total_damage_applied().is_finite() || payload.total_damage_applied() < 0.0 {
        return Err(corrupted("invalid angry-mob damage total"));
    }
    let mut seen = HashSet::with_capacity(payload.active.len());
    for mob in &payload.active {
        if mob.object_id.0 == 0 || !seen.insert(mob.object_id) {
            return Err(corrupted("invalid or duplicate angry-mob row"));
        }
        if !mob.position().is_finite()
            || !mob.total_damage_applied().is_finite()
            || mob.total_damage_applied() < 0.0
        {
            return Err(corrupted("invalid angry-mob row state"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("angry-mob continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use generals_sim::angry_mob::AngryMobSnapshot;
    use glam::Vec3;

    fn sample_mob(object_id: ObjectId) -> AngryMobSnapshot {
        AngryMobSnapshot {
            object_id,
            team: Team::GLA,
            next_tick_frame: 42,
            position_bits: [40.0f32.to_bits(), 0.0f32.to_bits(), 12.0f32.to_bits()],
            total_damage_applied_bits: 17.0f32.to_bits(),
            damage_applications: 2,
        }
    }

    fn sample_payload() -> AngryMobRecordSnapshot {
        AngryMobRecordSnapshot {
            active: vec![sample_mob(ObjectId(7))],
            members_spawned: 5,
            fire_ticks: 3,
            damage_applications: 2,
            total_damage_applied_bits: 17.0f32.to_bits(),
            objects_destroyed: 1,
        }
    }

    fn seed_source() -> GameLogic {
        let mut source = GameLogic::new();
        let nexus = ObjectId(7);
        source
            .angry_mobs
            .sync_mobs(&[(nexus, Team::GLA, Vec3::new(40.0, 0.0, 12.0), 1)], 30);
        {
            let mob = &mut source.angry_mobs.active_mobs_mut()[0];
            mob.next_tick_frame = 42;
            mob.total_damage_applied = 17.0;
            mob.damage_applications = 2;
        }
        source.angry_mobs.members_spawned = 5;
        source.angry_mobs.fire_ticks = 3;
        source.angry_mobs.damage_applications = 2;
        source.angry_mobs.total_damage_applied = 17.0;
        source.angry_mobs.objects_destroyed = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_angry_mob_combat_cadence() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(AMOB_MAGIC)
                .is_some(),
            "AMOB suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored
            .angry_mobs
            .sync_mobs(&[(ObjectId(99), Team::USA, Vec3::ZERO, 1)], 1);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let reg = restored.angry_mobs();
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.members_spawned, 5);
        let mob = &reg.active_mobs()[0];
        assert_eq!(mob.object_id, ObjectId(7));
        assert_eq!(mob.team, Team::GLA);
        assert_eq!(mob.next_tick_frame, 42);
        assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
        assert_eq!(mob.damage_applications, 2);
        assert_eq!(mob.position.x.to_bits(), 40.0f32.to_bits());
        assert_eq!(mob.position.z.to_bits(), 12.0f32.to_bits());
        // Runtime generations are rebound on the first receiving-world sync.
        restored.angry_mobs.sync_mobs(
            &[(ObjectId(7), Team::GLA, Vec3::new(40.0, 0.0, 12.0), 2)],
            31,
        );
        let mob = &restored.angry_mobs().active_mobs()[0];
        assert_eq!(mob.next_tick_frame, 42);
        assert_eq!(mob.total_damage_applied.to_bits(), 17.0f32.to_bits());
    }

    #[test]
    fn absent_suffix_clears_stale_angry_mobs() {
        let mut logic = seed_source();
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.angry_mobs.active_count(), 0);
    }

    #[test]
    fn previous_angry_mob_record_version_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.angry_mob = Some(
            super::super::LifecycleRecordSnapshot::angry_mobs(1, sample_payload()),
        );
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        assert!(apply(&records, &mut GameLogic::new()).is_err());
    }

    #[test]
    fn malformed_typed_angry_mob_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::AngryMobs(payload) = &mut snapshot
            .lifecycle_records
            .angry_mob
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-78 AMOB payload must be typed state");
        };
        payload.active[0].position_bits[0] = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .angry_mobs
            .sync_mobs(&[(ObjectId(99), Team::USA, Vec3::ZERO, 1)], 1);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid angry-mob row state"),
            "{error}"
        );
        assert_eq!(receiving.angry_mobs.active_count(), 1);
        assert_eq!(
            receiving.angry_mobs.active_mobs()[0].object_id,
            ObjectId(99)
        );
    }

    #[test]
    fn duplicate_typed_angry_mob_object_ids_are_rejected() {
        let mut payload = sample_payload();
        payload.active.push(sample_mob(ObjectId(7)));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn angry_mob_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::AngryMobs(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic AMOB payload on CPRJ must be rejected"),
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
