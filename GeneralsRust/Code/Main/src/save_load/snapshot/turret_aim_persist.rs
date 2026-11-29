//! Persist live TurretAI aim / hold / idle-scan residual.
//!
//! C++ `TurretAI::xfer` v2 (`TurretAI.cpp:319-353`) writes the turret state
//! machine, `m_angle`, `m_pitch`, `m_enableSweepUntil`, `m_target`,
//! `m_continuousFireExpirationFrame`, sweep/didFire/enabled flags, and
//! `m_sleepUntil`. Leftover `turret.rs` Snapshotable xfer already matches
//! that table. Live stores the same residual on host `Object`
//! (`turret_angle_deg` / `turret_pitch_deg` / `turret_substate` /
//! `turret_target_id` / hold / idle-scan). Object snapshots never wrote
//! those fields — a mid-aim save snapped the barrel back to the template
//! natural angle and dropped the hold/target.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore writes clocks/flags only; it never re-runs aim or notifyFired.
//! Additional owned sweep/target/audio continuation is transferred by the
//! TurretRuntime entity lifecycle component; it never waits for another shot.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::object::TurretSubState;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const TRAI_MAGIC: &[u8; 4] = b"TRAI";
const TRAI_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TurretAimPersistPayload {
    objects: Vec<TurretAimPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TurretAimPersist {
    object_id: u32,
    turret_angle_deg: f32,
    turret_pitch_deg: f32,
    turret_idle_scan_next_frame: u32,
    turret_idle_scanning: bool,
    turret_idle_scan_desired_angle_deg: f32,
    turret_idle_scan_index: u32,
    turret_holding: bool,
    turret_hold_until_frame: u32,
    turret_idle_recentering: bool,
    turret_mood_target: bool,
    turret_target_id: Option<u32>,
    turret_force_attacking: bool,
    turret_enabled: bool,
    turret_substate: u8,
    turret_rotating: bool,
}

/// Schema-75 typed TurretAI row. Positional bincode framing and byte order
/// are not typed state; angles retain exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurretAimRecordSnapshot {
    pub object_id: ObjectId,
    pub turret_angle_deg_bits: u32,
    pub turret_pitch_deg_bits: u32,
    pub turret_idle_scan_next_frame: u32,
    pub turret_idle_scanning: bool,
    pub turret_idle_scan_desired_angle_deg_bits: u32,
    pub turret_idle_scan_index: u32,
    pub turret_holding: bool,
    pub turret_hold_until_frame: u32,
    pub turret_idle_recentering: bool,
    pub turret_mood_target: bool,
    pub turret_target_id: Option<ObjectId>,
    pub turret_force_attacking: bool,
    pub turret_enabled: bool,
    pub turret_substate: TurretSubState,
    pub turret_rotating: bool,
}

impl TurretAimRecordSnapshot {
    fn turret_angle_deg(self) -> f32 {
        f32::from_bits(self.turret_angle_deg_bits)
    }

    fn turret_pitch_deg(self) -> f32 {
        f32::from_bits(self.turret_pitch_deg_bits)
    }

    fn turret_idle_scan_desired_angle_deg(self) -> f32 {
        f32::from_bits(self.turret_idle_scan_desired_angle_deg_bits)
    }
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let objects = capture(game_logic);
    if objects.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&objects) else {
        return;
    };
    bytes.extend_from_slice(TRAI_MAGIC);
    append_u32(bytes, TRAI_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(TRAI_MAGIC) else {
        reset_turret_aim(game_logic);
        return Ok(());
    };
    if record.version() != TRAI_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown TRAI suffix version {}",
            record.version()
        )));
    }
    let objects = match record.typed_payload() {
        Some(LifecycleRecordPayload::TurretAims(rows)) => rows.clone(),
        Some(_) => return Err(corrupted("invalid typed turret-aim representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&objects)?;
    reset_turret_aim(game_logic);
    apply_payload(game_logic, objects);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<TurretAimRecordSnapshot> {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        if !object_has_turret_residual(object) {
            continue;
        }
        objects.push(TurretAimRecordSnapshot {
            object_id: id,
            turret_angle_deg_bits: object.turret_ai.turret_angle_deg.to_bits(),
            turret_pitch_deg_bits: object.turret_ai.turret_pitch_deg.to_bits(),
            turret_idle_scan_next_frame: object.turret_ai.turret_idle_scan_next_frame,
            turret_idle_scanning: object.turret_ai.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg_bits: object
                .turret_ai
                .turret_idle_scan_desired_angle_deg
                .to_bits(),
            turret_idle_scan_index: object.turret_ai.turret_idle_scan_index,
            turret_holding: object.turret_ai.turret_holding,
            turret_hold_until_frame: object.turret_ai.turret_hold_until_frame,
            turret_idle_recentering: object.turret_ai.turret_idle_recentering,
            turret_mood_target: object.turret_ai.turret_mood_target,
            turret_target_id: object.turret_ai.turret_target_id,
            turret_force_attacking: object.turret_ai.turret_force_attacking,
            turret_enabled: object.turret_ai.turret_enabled,
            turret_substate: object.turret_ai.turret_substate,
            turret_rotating: object.turret_ai.turret_rotating,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    objects: &[TurretAimRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = TurretAimPersistPayload {
        objects: objects
            .iter()
            .map(|entry| TurretAimPersist {
                object_id: entry.object_id.0,
                turret_angle_deg: entry.turret_angle_deg(),
                turret_pitch_deg: entry.turret_pitch_deg(),
                turret_idle_scan_next_frame: entry.turret_idle_scan_next_frame,
                turret_idle_scanning: entry.turret_idle_scanning,
                turret_idle_scan_desired_angle_deg: entry.turret_idle_scan_desired_angle_deg(),
                turret_idle_scan_index: entry.turret_idle_scan_index,
                turret_holding: entry.turret_holding,
                turret_hold_until_frame: entry.turret_hold_until_frame,
                turret_idle_recentering: entry.turret_idle_recentering,
                turret_mood_target: entry.turret_mood_target,
                turret_target_id: entry.turret_target_id.map(|id| id.0),
                turret_force_attacking: entry.turret_force_attacking,
                turret_enabled: entry.turret_enabled,
                turret_substate: entry.turret_substate.ordinal(),
                turret_rotating: entry.turret_rotating,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// object vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<TurretAimRecordSnapshot>> {
    let (decoded, used): (TurretAimPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .objects
        .into_iter()
        .map(|entry| TurretAimRecordSnapshot {
            object_id: ObjectId(entry.object_id),
            turret_angle_deg_bits: entry.turret_angle_deg.to_bits(),
            turret_pitch_deg_bits: entry.turret_pitch_deg.to_bits(),
            turret_idle_scan_next_frame: entry.turret_idle_scan_next_frame,
            turret_idle_scanning: entry.turret_idle_scanning,
            turret_idle_scan_desired_angle_deg_bits: entry
                .turret_idle_scan_desired_angle_deg
                .to_bits(),
            turret_idle_scan_index: entry.turret_idle_scan_index,
            turret_holding: entry.turret_holding,
            turret_hold_until_frame: entry.turret_hold_until_frame,
            turret_idle_recentering: entry.turret_idle_recentering,
            turret_mood_target: entry.turret_mood_target,
            turret_target_id: entry.turret_target_id.map(ObjectId),
            turret_force_attacking: entry.turret_force_attacking,
            turret_enabled: entry.turret_enabled,
            turret_substate: TurretSubState::from_ordinal(entry.turret_substate),
            turret_rotating: entry.turret_rotating,
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing objects remain the owner's historical skip behavior.
pub(super) fn validate_typed_payload(
    objects: &[TurretAimRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(objects.len());
    for entry in objects {
        if entry.object_id.0 == 0 || !seen.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate turret-aim Object"));
        }
        if entry.turret_target_id.is_some_and(|id| id.0 == 0) {
            return Err(corrupted("invalid turret-aim target Object"));
        }
        if !entry.turret_angle_deg().is_finite()
            || !entry.turret_pitch_deg().is_finite()
            || !entry.turret_idle_scan_desired_angle_deg().is_finite()
        {
            return Err(corrupted("invalid turret-aim angle"));
        }
    }
    Ok(())
}

fn object_has_turret_residual(object: &crate::game_logic::Object) -> bool {
    object.turret_ai.turret_target_id.is_some()
        || object.turret_ai.turret_substate != TurretSubState::Idle
        || object.turret_ai.turret_rotating
        || object.turret_ai.turret_holding
        || object.turret_ai.turret_idle_scanning
        || object.turret_ai.turret_mood_target
        || object.turret_ai.turret_force_attacking
        || object.turret_ai.turret_idle_recentering
        || object.turret_ai.turret_hold_until_frame != 0
        || object.turret_ai.turret_idle_scan_next_frame != 0
        || (object.turret_ai.turret_angle_deg - object.turret_ai.turret_natural_angle_deg).abs() > 1e-3
        || (object.turret_ai.turret_pitch_deg - object.turret_ai.turret_natural_pitch_deg).abs() > 1e-3
}

fn reset_turret_aim(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        let Some(object) = game_logic.host_objects_mut().get_mut(&id) else {
            continue;
        };
        // Keep constructed natural angle/pitch/enabled so old saves without a
        // TRAI suffix do not snap every turret to 0°.
        object.turret_ai.turret_idle_scan_next_frame = 0;
        object.turret_ai.turret_idle_scanning = false;
        object.turret_ai.turret_idle_scan_desired_angle_deg = 0.0;
        object.turret_ai.turret_idle_scan_index = 0;
        object.turret_ai.turret_holding = false;
        object.turret_ai.turret_hold_until_frame = 0;
        object.turret_ai.turret_idle_recentering = false;
        object.turret_ai.turret_mood_target = false;
        object.turret_ai.turret_target_id = None;
        object.turret_ai.turret_force_attacking = false;
        object.turret_ai.turret_substate = TurretSubState::Idle;
        object.turret_ai.turret_rotating = false;
    }
}

fn apply_payload(game_logic: &mut GameLogic, objects: Vec<TurretAimRecordSnapshot>) {
    for entry in objects {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.turret_ai.turret_angle_deg = entry.turret_angle_deg();
        object.turret_ai.turret_pitch_deg = entry.turret_pitch_deg();
        object.turret_ai.turret_idle_scan_next_frame = entry.turret_idle_scan_next_frame;
        object.turret_ai.turret_idle_scanning = entry.turret_idle_scanning;
        object.turret_ai.turret_idle_scan_desired_angle_deg =
            entry.turret_idle_scan_desired_angle_deg();
        object.turret_ai.turret_idle_scan_index = entry.turret_idle_scan_index;
        object.turret_ai.turret_holding = entry.turret_holding;
        object.turret_ai.turret_hold_until_frame = entry.turret_hold_until_frame;
        object.turret_ai.turret_idle_recentering = entry.turret_idle_recentering;
        object.turret_ai.turret_mood_target = entry.turret_mood_target;
        object.turret_ai.turret_target_id = entry.turret_target_id;
        object.turret_ai.turret_force_attacking = entry.turret_force_attacking;
        object.turret_ai.turret_enabled = entry.turret_enabled;
        object.turret_ai.turret_substate = entry.turret_substate;
        object.turret_ai.turret_rotating = entry.turret_rotating;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("turret-aim continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::object::TurretSubState;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_turret_aim() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaTankCrusader".to_string(),
            ThingTemplate::new("AmericaTankCrusader"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let id = source
            .create_object("AmericaTankCrusader", Team::USA, Vec3::new(12.0, 0.0, 8.0))
            .expect("tank");
        {
            let object = source.host_object_mut(id).expect("tank obj");
            object.turret_ai.turret_enabled = true;
            object.turret_ai.turret_angle_deg = 45.0;
            object.turret_ai.turret_pitch_deg = 8.0;
            object.turret_ai.turret_substate = TurretSubState::Aim;
            object.turret_ai.turret_target_id = Some(ObjectId(9));
            object.turret_ai.turret_holding = true;
            object.turret_ai.turret_hold_until_frame = 240;
            object.turret_ai.turret_rotating = true;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(TRAI_MAGIC)
                .is_some(),
            "TRAI suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored tank");
        assert!((loaded.turret_ai.turret_angle_deg - 45.0).abs() < 1e-4);
        assert!((loaded.turret_ai.turret_pitch_deg - 8.0).abs() < 1e-4);
        assert_eq!(loaded.turret_ai.turret_substate, TurretSubState::Aim);
        assert_eq!(loaded.turret_ai.turret_target_id, Some(ObjectId(9)));
        assert!(loaded.turret_ai.turret_holding);
        assert_eq!(loaded.turret_ai.turret_hold_until_frame, 240);
        assert!(loaded.turret_ai.turret_rotating);
        assert!(loaded.turret_ai.turret_enabled);
    }

    #[test]
    fn absent_suffix_clears_stale_turret_aim() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "AmericaTankCrusader".to_string(),
            ThingTemplate::new("AmericaTankCrusader"),
        );
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let id = logic
            .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
            .expect("tank");
        {
            let object = logic.host_object_mut(id).expect("tank");
            object.turret_ai.turret_substate = TurretSubState::Aim;
            object.turret_ai.turret_target_id = Some(ObjectId(9));
            object.turret_ai.turret_holding = true;
            object.turret_ai.turret_hold_until_frame = 99;
        }
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        let object = logic.host_object(id).expect("tank");
        assert_eq!(object.turret_ai.turret_substate, TurretSubState::Idle);
        assert!(object.turret_ai.turret_target_id.is_none());
        assert!(!object.turret_ai.turret_holding);
        assert_eq!(object.turret_ai.turret_hold_until_frame, 0);
    }

    fn sample_row(object_id: ObjectId) -> TurretAimRecordSnapshot {
        TurretAimRecordSnapshot {
            object_id,
            turret_angle_deg_bits: 45.0f32.to_bits(),
            turret_pitch_deg_bits: 8.0f32.to_bits(),
            turret_idle_scan_next_frame: 31,
            turret_idle_scanning: true,
            turret_idle_scan_desired_angle_deg_bits: 90.0f32.to_bits(),
            turret_idle_scan_index: 2,
            turret_holding: true,
            turret_hold_until_frame: 240,
            turret_idle_recentering: false,
            turret_mood_target: true,
            turret_target_id: Some(ObjectId(9)),
            turret_force_attacking: false,
            turret_enabled: true,
            turret_substate: TurretSubState::Aim,
            turret_rotating: true,
        }
    }

    #[test]
    fn typed_turret_aim_payload_round_trips_exact_legacy_bits() {
        let rows = vec![sample_row(ObjectId(7))];
        let legacy = TurretAimPersistPayload {
            objects: vec![TurretAimPersist {
                object_id: 7,
                turret_angle_deg: 45.0,
                turret_pitch_deg: 8.0,
                turret_idle_scan_next_frame: 31,
                turret_idle_scanning: true,
                turret_idle_scan_desired_angle_deg: 90.0,
                turret_idle_scan_index: 2,
                turret_holding: true,
                turret_hold_until_frame: 240,
                turret_idle_recentering: false,
                turret_mood_target: true,
                turret_target_id: Some(9),
                turret_force_attacking: false,
                turret_enabled: true,
                turret_substate: 2,
                turret_rotating: true,
            }],
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::turret_aims(
            TRAI_VERSION,
            rows,
        );
        let mut legacy_body = TRAI_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_turret_aim_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[sample_row(ObjectId(1))]).unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_turret_aim_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaTankCrusader".to_string(),
            ThingTemplate::new("AmericaTankCrusader"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let id = source
            .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
            .unwrap();
        source.host_object_mut(id).unwrap().turret_ai.turret_angle_deg = 45.0;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::TurretAims(rows) = &mut snapshot
            .lifecycle_records
            .turret_aim
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-75 TRAI payload must be typed rows");
        };
        rows[0].turret_angle_deg_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving.templates = source.templates.clone();
        receiving.add_player(Player::new(0, Team::USA, "USA", true));
        let receiving_id = receiving
            .create_object("AmericaTankCrusader", Team::USA, Vec3::ZERO)
            .unwrap();
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .turret_ai
            .turret_angle_deg = 12.0;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid turret-aim angle"),
            "{error}"
        );
        assert_eq!(
            receiving
                .host_object(receiving_id)
                .unwrap()
                .turret_ai
                .turret_angle_deg,
            12.0
        );
    }

    #[test]
    fn duplicate_typed_turret_aim_rows_are_rejected() {
        let rows = vec![sample_row(ObjectId(7)), sample_row(ObjectId(7))];
        let error = validate_typed_payload(&rows).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn turret_aim_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::TurretAims(vec![sample_row(ObjectId(7))]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic TRAI payload on CPRJ must be rejected"),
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
