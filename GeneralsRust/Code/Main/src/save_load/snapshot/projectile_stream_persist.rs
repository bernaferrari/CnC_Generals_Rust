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

use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::combat::projectile_stream::{
    ProjectileStreamKey, ProjectileStreamRegistry, ProjectileStreamState,
};

pub type ProjectileStreamRecordSnapshot = (ProjectileStreamKey, ProjectileStreamState);

pub(crate) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<Vec<ProjectileStreamRecordSnapshot>>> {
    let registry = &game_logic.weapons.weapon_fire.projectile_streams;
    if registry.is_empty() {
        return Ok(None);
    }
    let payload = registry_to_rows(registry);
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&[ProjectileStreamRecordSnapshot]>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep the previous trail.
    game_logic.weapons.weapon_fire.projectile_streams.clear();
    let Some(rows) = saved else {
        return Ok(());
    };
    validate_typed_payload(rows)?;
    game_logic.weapons.weapon_fire.projectile_streams.restore(rows_to_streams(rows));
    Ok(())
}

fn rows_to_streams(
    rows: &[ProjectileStreamRecordSnapshot],
) -> std::collections::HashMap<ProjectileStreamKey, ProjectileStreamState> {
    rows.iter().cloned().collect()
}

fn registry_to_rows(registry: &ProjectileStreamRegistry) -> Vec<ProjectileStreamRecordSnapshot> {
    registry
        .snapshot()
        .into_iter()
        .map(|(key, state)| (key, state.clone()))
        .collect()
}

pub(crate) fn validate_typed_payload(
    rows: &[ProjectileStreamRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut keys = std::collections::HashSet::new();
    for (key, state) in rows {
        if key.shooter.0 == 0
            || state.stream_name.is_empty()
            || state.points.len()
                > generals_sim::combat::projectile_stream::MAX_PROJECTILE_STREAM
            || state.target_id.is_some_and(|id| id.0 == 0)
            || !keys.insert(*key)
        {
            return Err(corrupted("invalid or duplicate projectile-stream row"));
        }
        if state.points.iter().any(|point| !point.is_finite()) {
            return Err(corrupted("non-finite projectile-stream point"));
        }
        if state.target_pos.is_some_and(|point| !point.is_finite()) {
            return Err(corrupted("non-finite projectile-stream target"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("projectile-stream lifecycle record: {error}"))
}

#[cfg(test)]
pub(crate) fn apply_record(
    record: Option<Vec<ProjectileStreamRecordSnapshot>>,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    apply(record.as_deref(), world)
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
        source.weapons.weapon_fire.projectile_streams.add_projectile(
            ObjectId(7),
            0,
            "DragonTankFlameStream",
            Vec3::new(10.0, 0.0, 4.0),
            Some(ObjectId(11)),
            None,
            40,
        );
        source.weapons.weapon_fire.projectile_streams.add_projectile(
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
        restored.weapons.weapon_fire.projectile_streams.add_projectile(
            ObjectId(99),
            0,
            "ToxinStream",
            Vec3::ZERO,
            None,
            None,
            1,
        );
        apply_record(record, &mut restored).expect("restore");

        let streams = restored.weapons.weapon_fire.projectile_streams.snapshot();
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
                .weapons.weapon_fire.projectile_streams
                .snapshot()
                .iter()
                .any(|(key, _)| key.shooter == ObjectId(99)),
            "stale pre-load trail must not leak"
        );
    }

    #[test]
    fn absent_record_clears_stale_trails() {
        let mut logic = GameLogic::new();
        logic.weapons.weapon_fire.projectile_streams.add_projectile(
            ObjectId(1),
            0,
            "DragonTankFlameStream",
            Vec3::ZERO,
            None,
            None,
            4,
        );
        apply_record(None, &mut logic).expect("apply");
        assert!(logic.weapons.weapon_fire.projectile_streams.is_empty());
    }
}

#[cfg(test)]
mod typed_record_tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    fn rows() -> Vec<ProjectileStreamRecordSnapshot> {
        vec![(
            ProjectileStreamKey::new(ObjectId(7), 2),
            ProjectileStreamState {
                stream_name: "DragonTankFlameStream".into(),
                points: vec![Vec3::new(1.5, -2.25, 4.0), Vec3::new(0.0, -0.0, 8.5)],
                point_projectile_ids: Vec::new(),
                target_id: Some(ObjectId(9)),
                target_pos: None,
                last_frame: 77,
            },
        )]
    }

    #[test]
    fn typed_payload_restores_exact_float_bits() {
        let rows = rows();
        let mut registry = ProjectileStreamRegistry::new();
        registry.restore(rows_to_streams(&rows));
        let round_tripped = registry_to_rows(&registry);
        assert_eq!(round_tripped, rows);
        assert_eq!(
            round_tripped[0].1.points[1].y.to_bits(),
            (-0.0f32).to_bits()
        );
    }

    #[test]
    fn duplicate_and_invalid_rows_are_rejected() {
        let rows = rows();
        let mut duplicate = rows.clone();
        duplicate.push(rows[0].clone());
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut malformed = rows;
        malformed[0].1.points[0].y = f32::NAN;
        assert!(validate_typed_payload(&malformed).is_err());
    }
}
