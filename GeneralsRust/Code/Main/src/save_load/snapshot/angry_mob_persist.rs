//! Persist residual Angry Mob combat cadence. SpawnBehavior children and
//! replacement deadlines are persisted by the canonical lifecycle roster.

use crate::game_logic::GameLogic;
use crate::game_logic::host_angry_mob::HostAngryMobRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::angry_mob::AngryMobRecordSnapshot;
use std::collections::HashSet;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<AngryMobRecordSnapshot>> {
    let payload = game_logic.special_ops.unit_abilities.angry_mobs.snapshot();
    if payload.active.is_empty() && payload.members_spawned == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&AngryMobRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(payload) = saved else {
        game_logic.special_ops.unit_abilities.angry_mobs.clear();
        return Ok(());
    };
    validate_typed_payload(payload)?;
    game_logic.special_ops.unit_abilities.angry_mobs = HostAngryMobRegistry::from_snapshot(payload);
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
            .special_ops.unit_abilities.angry_mobs
            .sync_mobs(&[(nexus, Team::GLA, Vec3::new(40.0, 0.0, 12.0), 1)], 30);
        {
            let mob = &mut source.special_ops.unit_abilities.angry_mobs.active_mobs_mut()[0];
            mob.next_tick_frame = 42;
            mob.total_damage_applied = 17.0;
            mob.damage_applications = 2;
        }
        source.special_ops.unit_abilities.angry_mobs.members_spawned = 5;
        source.special_ops.unit_abilities.angry_mobs.fire_ticks = 3;
        source.special_ops.unit_abilities.angry_mobs.damage_applications = 2;
        source.special_ops.unit_abilities.angry_mobs.total_damage_applied = 17.0;
        source.special_ops.unit_abilities.angry_mobs.objects_destroyed = 1;
        source
    }

    #[test]
    fn snapshot_round_trips_angry_mob_combat_cadence() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.angry_mob.is_some(),
            "angry mob continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored
            .special_ops.unit_abilities.angry_mobs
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
        restored.special_ops.unit_abilities.angry_mobs.sync_mobs(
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
        apply(None, &mut logic).expect("apply");
        assert_eq!(logic.special_ops.unit_abilities.angry_mobs.active_count(), 0);
    }

    #[test]
    fn malformed_typed_angry_mob_rejects_before_receiver_mutation() {
        let source = seed_source();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let payload = snapshot.lifecycle_records.angry_mob.as_mut().unwrap();
        payload.active[0].position_bits[0] = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving
            .special_ops.unit_abilities.angry_mobs
            .sync_mobs(&[(ObjectId(99), Team::USA, Vec3::ZERO, 1)], 1);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid angry-mob row state"),
            "{error}"
        );
        assert_eq!(receiving.special_ops.unit_abilities.angry_mobs.active_count(), 1);
        assert_eq!(
            receiving.special_ops.unit_abilities.angry_mobs.active_mobs()[0].object_id,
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
}
