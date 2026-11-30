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

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_neutron_missile_slow_death::HostNeutronMissileSlowDeathData;
use crate::game_logic::special_power_strikes::HostNeutronSlowDeathMeta;
use crate::game_logic::{GameLogic, ObjectId, Team};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const NMSD_MAGIC: &[u8; 4] = b"NMSD";
const NMSD_VERSION: u32 = 1;

/// Schema-82 typed NeutronMissileSlowDeath continuation. Positional bincode
/// framing is not typed state; positions, scorch size, and damage totals retain
/// exact IEEE bits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeutronSlowDeathRecordSnapshot {
    pub next_id: u32,
    pub spawned_total: u32,
    pub fields: Vec<NeutronSlowDeathFieldSnapshot>,
    pub metas: Vec<NeutronSlowDeathMetaSnapshot>,
}

/// One typed blast/scorch progression row. `total_damage_applied_bits` is the
/// exact IEEE bit pattern of the owner's f32 honesty counter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeutronSlowDeathFieldSnapshot {
    pub activation_frame: u32,
    pub activated: bool,
    pub completed_blasts: [bool; 9],
    pub completed_scorch: [bool; 9],
    pub scorch_placed: bool,
    pub fx_played: bool,
    pub radiation_ocl_spawned: bool,
    pub done: bool,
    pub total_damage_applied_bits: u32,
    pub damage_hits: u32,
    pub scorch_waves: u32,
    pub topple_requests: u32,
}

/// Epicenter metadata parallel to one progression row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeutronSlowDeathMetaSnapshot {
    pub id: u32,
    pub source_object: ObjectId,
    pub source_team: Team,
    pub position_bits: [u32; 3],
    pub parent_strike_id: u32,
    pub scorch_size_bits: u32,
    pub fx_list: String,
}

impl NeutronSlowDeathFieldSnapshot {
    fn total_damage_applied(&self) -> f32 {
        f32::from_bits(self.total_damage_applied_bits)
    }
}

impl NeutronSlowDeathMetaSnapshot {
    fn position(&self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        )
    }

    fn scorch_size(&self) -> f32 {
        f32::from_bits(self.scorch_size_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct NeutronSlowDeathPersistPayload {
    next_id: u32,
    spawned_total: u32,
    fields: Vec<HostNeutronMissileSlowDeathData>,
    metas: Vec<HostNeutronSlowDeathMeta>,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.fields.is_empty() && payload.spawned_total == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(NMSD_MAGIC);
    append_u32(bytes, NMSD_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    game_logic
        .special_power_strikes_mut()
        .restore_neutron_slow_death_persist(0, 0, Vec::new(), Vec::new());
    let Some(record) = records.get(NMSD_MAGIC) else {
        return Ok(());
    };
    if record.version() != NMSD_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown NMSD suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::NeutronSlowDeaths(payload)) => payload.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed neutron-slow-death representation"));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    game_logic
        .special_power_strikes_mut()
        .restore_neutron_slow_death_persist(
            typed.next_id,
            typed.spawned_total,
            typed.fields.into_iter().map(field_to_legacy).collect(),
            typed.metas.into_iter().map(meta_to_legacy).collect(),
        );
    Ok(())
}

fn capture(game_logic: &GameLogic) -> NeutronSlowDeathRecordSnapshot {
    let reg = game_logic.special_power_strikes();
    NeutronSlowDeathRecordSnapshot {
        next_id: reg.neutron_slow_death_next_id(),
        spawned_total: reg.neutron_slow_death_spawned_total(),
        fields: reg
            .neutron_slow_death_fields()
            .iter()
            .map(field_from_legacy)
            .collect(),
        metas: reg
            .neutron_slow_death_meta()
            .iter()
            .map(meta_from_legacy)
            .collect(),
    }
}

fn field_from_legacy(field: &HostNeutronMissileSlowDeathData) -> NeutronSlowDeathFieldSnapshot {
    NeutronSlowDeathFieldSnapshot {
        activation_frame: field.activation_frame,
        activated: field.activated,
        completed_blasts: field.completed_blasts,
        completed_scorch: field.completed_scorch,
        scorch_placed: field.scorch_placed,
        fx_played: field.fx_played,
        radiation_ocl_spawned: field.radiation_ocl_spawned,
        done: field.done,
        total_damage_applied_bits: field.total_damage_applied.to_bits(),
        damage_hits: field.damage_hits,
        scorch_waves: field.scorch_waves,
        topple_requests: field.topple_requests,
    }
}

fn field_to_legacy(field: NeutronSlowDeathFieldSnapshot) -> HostNeutronMissileSlowDeathData {
    HostNeutronMissileSlowDeathData {
        activation_frame: field.activation_frame,
        activated: field.activated,
        completed_blasts: field.completed_blasts,
        completed_scorch: field.completed_scorch,
        scorch_placed: field.scorch_placed,
        fx_played: field.fx_played,
        radiation_ocl_spawned: field.radiation_ocl_spawned,
        done: field.done,
        total_damage_applied: field.total_damage_applied(),
        damage_hits: field.damage_hits,
        scorch_waves: field.scorch_waves,
        topple_requests: field.topple_requests,
    }
}

fn meta_from_legacy(meta: &HostNeutronSlowDeathMeta) -> NeutronSlowDeathMetaSnapshot {
    NeutronSlowDeathMetaSnapshot {
        id: meta.id,
        source_object: meta.source_object,
        source_team: meta.source_team,
        position_bits: [
            meta.position.x.to_bits(),
            meta.position.y.to_bits(),
            meta.position.z.to_bits(),
        ],
        parent_strike_id: meta.parent_strike_id,
        scorch_size_bits: meta.scorch_size.to_bits(),
        fx_list: meta.fx_list.clone(),
    }
}

fn meta_to_legacy(meta: NeutronSlowDeathMetaSnapshot) -> HostNeutronSlowDeathMeta {
    HostNeutronSlowDeathMeta {
        id: meta.id,
        source_object: meta.source_object,
        source_team: meta.source_team,
        position: meta.position(),
        parent_strike_id: meta.parent_strike_id,
        scorch_size: meta.scorch_size(),
        fx_list: meta.fx_list,
    }
}

/// Re-encode typed state in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    payload: &NeutronSlowDeathRecordSnapshot,
) -> SaveLoadResult<Vec<u8>> {
    let legacy = NeutronSlowDeathPersistPayload {
        next_id: payload.next_id,
        spawned_total: payload.spawned_total,
        fields: payload
            .fields
            .iter()
            .cloned()
            .map(field_to_legacy)
            .collect(),
        metas: payload.metas.iter().cloned().map(meta_to_legacy).collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the registry.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<NeutronSlowDeathRecordSnapshot> {
    let (decoded, used): (NeutronSlowDeathPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(NeutronSlowDeathRecordSnapshot {
        next_id: decoded.next_id,
        spawned_total: decoded.spawned_total,
        fields: decoded.fields.iter().map(field_from_legacy).collect(),
        metas: decoded.metas.iter().map(meta_from_legacy).collect(),
    })
}

/// Validate typed rows before any receiving world is mutated. Fields and metas
/// are parallel owner rows; a meta id is the continuation identity of one field.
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
        if !meta.position().is_finite() || !meta.scorch_size().is_finite() {
            return Err(corrupted("invalid neutron-slow-death epicenter"));
        }
    }
    for field in &payload.fields {
        if !field.total_damage_applied().is_finite() {
            return Err(corrupted("invalid neutron-slow-death damage total"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("neutron-slow-death continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    fn sample_field() -> NeutronSlowDeathFieldSnapshot {
        NeutronSlowDeathFieldSnapshot {
            activation_frame: 20,
            activated: true,
            completed_blasts: [true, false, true, false, false, false, false, false, false],
            completed_scorch: [true, true, false, false, false, false, false, false, false],
            scorch_placed: true,
            fx_played: true,
            radiation_ocl_spawned: true,
            done: false,
            total_damage_applied_bits: 125.5f32.to_bits(),
            damage_hits: 7,
            scorch_waves: 2,
            topple_requests: 3,
        }
    }

    fn sample_meta(id: u32) -> NeutronSlowDeathMetaSnapshot {
        NeutronSlowDeathMetaSnapshot {
            id,
            source_object: ObjectId(4),
            source_team: Team::USA,
            position_bits: [10.0f32.to_bits(), 0.0f32.to_bits(), 8.0f32.to_bits()],
            parent_strike_id: 1,
            scorch_size_bits: 12.5f32.to_bits(),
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
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(NMSD_MAGIC)
                .is_some(),
            "NMSD suffix must be appended to lifecycle tail"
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
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert_eq!(
            logic
                .special_power_strikes()
                .neutron_slow_death_field_count(),
            0
        );
    }

    #[test]
    fn typed_neutron_slow_death_payload_round_trips_exact_legacy_bits() {
        let typed = sample_typed_payload();
        let legacy = NeutronSlowDeathPersistPayload {
            next_id: 2,
            spawned_total: 1,
            fields: vec![field_to_legacy(sample_field())],
            metas: vec![meta_to_legacy(sample_meta(1))],
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&typed).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), typed);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());

        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::neutron_slow_deaths(
            NMSD_VERSION,
            typed,
        );
        let mut legacy_body = NMSD_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_neutron_slow_death_payload_rejects_trailing_bytes() {
        let mut trailing = encode_typed_payload(&sample_typed_payload()).unwrap();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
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
        let LifecycleRecordPayload::NeutronSlowDeaths(payload) = &mut snapshot
            .lifecycle_records
            .neutron_slow_death
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-82 NMSD payload must be typed state");
        };
        payload.metas[0].position_bits[0] = f32::NAN.to_bits();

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

    #[test]
    fn neutron_slow_death_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::NeutronSlowDeaths(sample_typed_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic NMSD payload on CPRJ must be rejected"),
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
