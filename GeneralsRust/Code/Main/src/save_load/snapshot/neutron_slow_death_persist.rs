//! Persist leftover NeutronMissileSlowDeath blast sequence.
//!
//! C++ `NeutronMissileSlowDeathBehavior::xfer` v1 writes SlowDeath base,
//! `m_activationFrame`, `MAX_NEUTRON_BLASTS` size byte, `m_completedBlasts[]`,
//! `m_completedScorchBlasts[]`, and `m_scorchPlaced`. Leftover
//! `neutron_missile_slow_death_update.rs` already matches that table. Live
//! runs the sequence as `HostNeutronMissileSlowDeathData` in
//! `special_power_strikes` — those fields were live-only, so a mid-detonation
//! save re-fired every blast/scorch wave.
//!
//! Restore writes completed-blast clocks only; it never calls `begin`.

use crate::game_logic::host_neutron_missile_slow_death::HostNeutronMissileSlowDeathData;
use crate::game_logic::special_power_strikes::HostNeutronSlowDeathMeta;
use crate::game_logic::special_power_strikes::HostSpecialPowerStrikeRegistryMainExt;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NeutronSlowDeathRecordSnapshot {
    pub next_id: u32,
    pub spawned_total: u32,
    pub fields: Vec<HostNeutronMissileSlowDeathData>,
    pub metas: Vec<HostNeutronSlowDeathMeta>,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<NeutronSlowDeathRecordSnapshot>> {
    let reg = game_logic.special_power_strikes();
    let payload = NeutronSlowDeathRecordSnapshot {
        next_id: reg.neutron_slow_death_next_id(),
        spawned_total: reg.neutron_slow_death_spawned_total(),
        fields: reg.neutron_slow_death_fields().to_vec(),
        metas: reg.neutron_slow_death_meta().to_vec(),
    };
    if payload.fields.is_empty() && payload.spawned_total == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(payload))
}

pub(super) fn apply(
    saved: Option<&NeutronSlowDeathRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(typed) = saved else {
        game_logic
            .special_power_strikes_mut()
            .restore_neutron_slow_death_persist(0, 0, Vec::new(), Vec::new());
        return Ok(());
    };
    validate_typed_payload(typed)?;
    game_logic
        .special_power_strikes_mut()
        .restore_neutron_slow_death_persist(
            typed.next_id,
            typed.spawned_total,
            typed.fields.clone(),
            typed.metas.clone(),
        );
    Ok(())
}

pub(super) fn validate_typed_payload(
    payload: &NeutronSlowDeathRecordSnapshot,
) -> SaveLoadResult<()> {
    if payload.fields.len() != payload.metas.len() {
        return Err(corrupted("field/metadata row count mismatch"));
    }
    let mut seen = HashSet::with_capacity(payload.metas.len());
    for meta in &payload.metas {
        if !seen.insert(meta.id) {
            return Err(corrupted("duplicate neutron-slow-death row"));
        }
        if !meta.position.is_finite() || !meta.scorch_size.is_finite() {
            return Err(corrupted("invalid neutron-slow-death epicenter"));
        }
    }
    for field in &payload.fields {
        if !field.total_damage_applied.is_finite() {
            return Err(corrupted("invalid neutron-slow-death damage total"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("neutron-slow-death continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    fn sample_field() -> HostNeutronMissileSlowDeathData {
        HostNeutronMissileSlowDeathData {
            activation_frame: 20,
            activated: true,
            completed_blasts: [true, false, true, false, false, false, false, false, false],
            completed_scorch: [true, true, false, false, false, false, false, false, false],
            scorch_placed: true,
            fx_played: true,
            radiation_ocl_spawned: true,
            done: false,
            total_damage_applied: 125.5,
            damage_hits: 7,
            scorch_waves: 2,
            topple_requests: 3,
        }
    }

    fn sample_meta(id: u32) -> HostNeutronSlowDeathMeta {
        HostNeutronSlowDeathMeta {
            id,
            source_object: ObjectId(4),
            source_team: Team::USA,
            position: Vec3::new(10.0, 0.0, 8.0),
            parent_strike_id: 1,
            scorch_size: 12.5,
            fx_list: "FX_Nuke".into(),
        }
    }

    fn sample_typed_payload() -> NeutronSlowDeathRecordSnapshot {
        NeutronSlowDeathRecordSnapshot {
            next_id: 2,
            spawned_total: 1,
            fields: vec![sample_field()],
            metas: vec![sample_meta(1)],
        }
    }

    #[test]
    fn snapshot_round_trips_neutron_completed_blasts() {
        let mut source = GameLogic::new();
        source
            .special_power_strikes_mut()
            .spawn_neutron_slow_death_field(
                ObjectId(4),
                Team::USA,
                Vec3::new(10.0, 0.0, 8.0),
                20,
                1,
            );
        {
            let fields = source
                .special_power_strikes_mut()
                .neutron_slow_death_fields_mut_for_tick();
            let mut fields = fields;
            fields[0].completed_blasts[0] = true;
            fields[0].completed_scorch[0] = true;
            fields[0].scorch_placed = true;
            fields[0].radiation_ocl_spawned = true;
            let metas = source
                .special_power_strikes()
                .neutron_slow_death_meta()
                .to_vec();
            source
                .special_power_strikes_mut()
                .restore_neutron_slow_death_fields(fields, metas);
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.neutron_slow_death.is_some(),
            "neutron slow death continuation must be captured"
        );

        let mut restored = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        {
            let fields = restored.special_power_strikes().neutron_slow_death_fields();
            assert_eq!(fields.len(), 1);
            assert!(fields[0].completed_blasts[0]);
            assert!(fields[0].completed_scorch[0]);
            assert!(fields[0].scorch_placed);
            assert!(fields[0].radiation_ocl_spawned);
            assert_eq!(fields[0].activation_frame, 20);
            assert!(!fields[0].done);
        }
        assert_eq!(
            restored
                .special_power_strikes()
                .neutron_slow_death_next_id(),
            source.special_power_strikes().neutron_slow_death_next_id()
        );
    }

    #[test]
    fn absent_suffix_clears_stale_neutron() {
        let mut logic = GameLogic::new();
        logic
            .special_power_strikes_mut()
            .spawn_neutron_slow_death_field(ObjectId(4), Team::USA, Vec3::ZERO, 0, 1);
        apply(None, &mut logic).expect("apply");
        assert_eq!(
            logic
                .special_power_strikes()
                .neutron_slow_death_field_count(),
            0
        );
    }

    #[test]
    fn malformed_typed_neutron_slow_death_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source
            .special_power_strikes_mut()
            .spawn_neutron_slow_death_field(
                ObjectId(4),
                Team::USA,
                Vec3::new(10.0, 0.0, 8.0),
                20,
                1,
            );
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let payload = snapshot.lifecycle_records.neutron_slow_death.as_mut().unwrap();
        payload.metas[0].position.x = f32::NAN;

        let mut receiving = GameLogic::new();
        receiving
            .special_power_strikes_mut()
            .spawn_neutron_slow_death_field(ObjectId(9), Team::GLA, Vec3::ZERO, 4, 8);
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid neutron-slow-death epicenter"),
            "{error}"
        );
        assert_eq!(
            receiving
                .special_power_strikes()
                .neutron_slow_death_field_count(),
            1
        );
        assert_eq!(
            receiving.special_power_strikes().neutron_slow_death_meta()[0].source_object,
            ObjectId(9)
        );
    }

    #[test]
    fn duplicate_typed_neutron_slow_death_rows_are_rejected() {
        let mut payload = sample_typed_payload();
        payload.fields.push(sample_field());
        payload.metas.push(sample_meta(1));
        let error = validate_typed_payload(&payload).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");

        let mut mismatch = sample_typed_payload();
        mismatch.metas.clear();
        assert!(validate_typed_payload(&mismatch).is_err());
    }
}
