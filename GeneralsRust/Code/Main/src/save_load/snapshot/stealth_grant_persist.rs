//! Persist Object CAN_STEALTH and StealthUpdate grant state.
//!
//! C++ Object::xfer saves the status bit independently of STEALTHED and
//! StealthUpdate::xfer saves m_enabled and, in version 2, m_framesGranted.
//! The scheduler's awake state is also retained. Restore after construction
//! and upgrades, without replaying grants.
//! Pulse phase and rate are restored together, as in StealthUpdate::xfer.

use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

const STLG_MAGIC: &[u8; 4] = b"STLG";
const STLG_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(super) struct StealthGrantPersistPayload {
    objects: Vec<StealthGrantPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StealthGrantPersist {
    object_id: u32,
    can_stealth: bool,
    enabled: bool,
    awake: bool,
    frames_granted: u32,
    pulse_phase_rate: f32,
    pulse_phase: f32,
}

/// Schema-75 typed stealth-grant row. Positional bincode framing is not
/// typed state; pulse phase values retain exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StealthGrantRecordSnapshot {
    pub object_id: ObjectId,
    pub can_stealth: bool,
    pub enabled: bool,
    pub awake: bool,
    pub frames_granted: u32,
    pub pulse_phase_rate_bits: u32,
    pub pulse_phase_bits: u32,
}

impl StealthGrantRecordSnapshot {
    fn pulse_phase_rate(self) -> f32 {
        f32::from_bits(self.pulse_phase_rate_bits)
    }

    fn pulse_phase(self) -> f32 {
        f32::from_bits(self.pulse_phase_bits)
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
    bytes.extend_from_slice(STLG_MAGIC);
    append_u32(bytes, STLG_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<Option<Vec<StealthGrantRecordSnapshot>>> {
    let Some(record) = records.get(STLG_MAGIC) else {
        return Ok(None);
    };
    if record.version() != STLG_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown STLG suffix version {}",
            record.version()
        )));
    }
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::StealthGrants(rows)) => rows.clone(),
        Some(_) => {
            return Err(SaveLoadError::Corrupted(
                "invalid typed stealth-grant representation".into(),
            ));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&rows)?;
    let mut seen = HashSet::with_capacity(objects.len());
    if rows.len() != objects.len()
        || rows.iter().any(|entry| {
            !objects.contains_key(&entry.object_id) || !seen.insert(entry.object_id)
        })
    {
        return Err(SaveLoadError::Corrupted(
            "STLG roster does not match world objects".into(),
        ));
    }
    Ok(Some(rows))
}

fn capture(game_logic: &GameLogic) -> Vec<StealthGrantRecordSnapshot> {
    let mut objects = Vec::with_capacity(game_logic.host_objects().registered_len());
    for (id, object) in game_logic.host_objects().registered() {
        // False values must override constructor and upgrade side effects.
        objects.push(StealthGrantRecordSnapshot {
            object_id: *id,
            can_stealth: object.innate_stealth,
            enabled: object.stealth_update_enabled,
            awake: object.stealth_update_awake,
            frames_granted: object.stealth_frames_granted,
            pulse_phase_rate_bits: object.camo_opacity_pulse_phase_rate.to_bits(),
            pulse_phase_bits: object.camo_opacity_pulse_phase.to_bits(),
        });
    }
    objects.sort_unstable_by_key(|entry| entry.object_id);
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    objects: &[StealthGrantRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = StealthGrantPersistPayload {
        objects: objects
            .iter()
            .map(|entry| StealthGrantPersist {
                object_id: entry.object_id.0,
                can_stealth: entry.can_stealth,
                enabled: entry.enabled,
                awake: entry.awake,
                frames_granted: entry.frames_granted,
                pulse_phase_rate: entry.pulse_phase_rate(),
                pulse_phase: entry.pulse_phase(),
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// object vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<StealthGrantRecordSnapshot>> {
    let (decoded, used): (StealthGrantPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .objects
        .into_iter()
        .map(|entry| StealthGrantRecordSnapshot {
            object_id: ObjectId(entry.object_id),
            can_stealth: entry.can_stealth,
            enabled: entry.enabled,
            awake: entry.awake,
            frames_granted: entry.frames_granted,
            pulse_phase_rate_bits: entry.pulse_phase_rate.to_bits(),
            pulse_phase_bits: entry.pulse_phase.to_bits(),
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Roster completeness is checked separately by prepare().
pub(super) fn validate_typed_payload(
    objects: &[StealthGrantRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(objects.len());
    for entry in objects {
        if entry.object_id.0 == 0 || !seen.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate stealth-grant Object"));
        }
        if !entry.pulse_phase_rate().is_finite() || !entry.pulse_phase().is_finite() {
            return Err(corrupted("invalid stealth-grant pulse phase"));
        }
    }
    Ok(())
}

pub(super) fn apply(payload: Option<Vec<StealthGrantRecordSnapshot>>, game_logic: &mut GameLogic) {
    let Some(payload) = payload else {
        for object in game_logic.host_objects_mut().registered_values_mut() {
            object.stealth_frames_granted = 0;
        }
        return;
    };
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.innate_stealth = entry.can_stealth;
        object.stealth_update_enabled = entry.enabled;
        object.stealth_update_awake = entry.awake;
        object.stealth_frames_granted = entry.frames_granted;
        object.camo_opacity_pulse_phase_rate = entry.pulse_phase_rate();
        object.camo_opacity_pulse_phase = entry.pulse_phase();
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("stealth-grant continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_temporary_stealth_grant() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryWorker".to_string(),
            ThingTemplate::new("GLAInfantryWorker"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::new(6.0, 0.0, 4.0))
            .expect("worker");
        {
            let object = source.host_object_mut(id).expect("worker obj");
            object.stealth_frames_granted = 600;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            prepare(
                &LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap(),
                &snapshot.objects
            )
            .unwrap()
            .is_some(),
            "STLG suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored worker");
        assert_eq!(loaded.stealth_frames_granted, 600);
    }

    #[test]
    fn snapshot_preserves_capability_independently_of_visible_stealth_and_template() {
        use crate::game_logic::object::StealthUpdateData;

        let mut source = GameLogic::new();
        let mut innate = ThingTemplate::new("Innate");
        innate.stealth_update = Some(StealthUpdateData {
            innate_stealth: true,
            ..Default::default()
        });
        source.templates.insert("Innate".into(), innate);
        let mut special = ThingTemplate::new("Granted");
        special.stealth_update = Some(StealthUpdateData {
            innate_stealth: false,
            granted_by_special_power: true,
            ..Default::default()
        });
        source.templates.insert("Granted".into(), special);
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let revoked = source
            .create_object("Innate", Team::GLA, Vec3::ZERO)
            .unwrap();
        let granted = source
            .create_object("Granted", Team::GLA, Vec3::ZERO)
            .unwrap();
        let sleeping = source
            .create_object("Granted", Team::GLA, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(revoked)
            .unwrap()
            .revoke_grant_stealth();
        let object = source.host_object_mut(granted).unwrap();
        object.apply_grant_stealth(0);
        object.set_status_stealthed(false);
        object.stealth_frames_granted = 2;
        object.camo_opacity_pulse_phase = 1.25;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.templates = source.templates.clone();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();

        let object = restored.host_object(revoked).unwrap();
        assert!(
            !object.innate_stealth,
            "revocation overrides innate constructor"
        );
        assert!(!object.stealth_update_enabled);
        let object = restored.host_object(granted).unwrap();
        assert!(object.innate_stealth, "grant survives while revealed");
        assert!(object.stealth_update_enabled);
        assert!(object.stealth_update_awake);
        assert!(!object.status.stealthed);
        assert_eq!(object.stealth_frames_granted, 2);
        assert_eq!(object.camo_opacity_pulse_phase, 1.25);
        let object = restored.host_object(sleeping).unwrap();
        assert!(object.stealth_update_enabled);
        assert!(!object.stealth_update_awake);
        assert!(!object.innate_stealth);

        restored.frame += 1;
        restored.update_stealth_and_detection().unwrap();
        let object = restored.host_object(granted).unwrap();
        assert_eq!(object.stealth_frames_granted, 1);
        assert!(object.innate_stealth);
        assert!((object.camo_opacity_pulse_phase - 1.45).abs() < 1e-5);
        restored.frame += 1;
        restored.update_stealth_and_detection().unwrap();
        let object = restored.host_object(granted).unwrap();
        assert_eq!(object.stealth_frames_granted, 0);
        assert!(!object.innate_stealth);
    }

    #[test]
    fn duplicate_grant_owner_rejects_before_restore_changes_live_objects() {
        let mut world = GameLogic::new();
        world
            .templates
            .insert("Worker".into(), ThingTemplate::new("Worker"));
        world.add_player(Player::new(0, Team::GLA, "GLA", true));
        let first = world
            .create_object("Worker", Team::GLA, Vec3::ZERO)
            .unwrap();
        let second = world.create_object("Worker", Team::GLA, Vec3::X).unwrap();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&world).unwrap();
        let LifecycleRecordPayload::StealthGrants(rows) = &mut snapshot
            .lifecycle_records
            .stealth_grant
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-75 STLG payload must be typed rows");
        };
        rows[1].object_id = rows[0].object_id;

        world.host_object_mut(first).unwrap().stealth_frames_granted = 900;
        world
            .host_object_mut(second)
            .unwrap()
            .stealth_frames_granted = 600;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut world)
            .unwrap_err();
        assert!(
            matches!(error, SaveLoadError::Corrupted(message) if message.contains("duplicate stealth-grant Object"))
        );
        assert_eq!(
            world.host_object(first).unwrap().stealth_frames_granted,
            900
        );
        assert_eq!(
            world.host_object(second).unwrap().stealth_frames_granted,
            600
        );
    }

    #[test]
    fn absent_suffix_clears_stale_stealth_grant() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "GLAInfantryWorker".to_string(),
            ThingTemplate::new("GLAInfantryWorker"),
        );
        logic.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = logic
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::ZERO)
            .expect("worker");
        {
            let object = logic.host_object_mut(id).expect("worker");
            object.stealth_frames_granted = 600;
        }
        let payload = prepare(&LifecycleRecords::default(), &BTreeMap::new()).unwrap();
        apply(payload, &mut logic);
        let object = logic.host_object(id).expect("worker");
        assert_eq!(object.stealth_frames_granted, 0);
    }

    fn sample_row(object_id: ObjectId) -> StealthGrantRecordSnapshot {
        StealthGrantRecordSnapshot {
            object_id,
            can_stealth: true,
            enabled: true,
            awake: true,
            frames_granted: 42,
            pulse_phase_rate_bits: 0.2f32.to_bits(),
            pulse_phase_bits: 1.25f32.to_bits(),
        }
    }

    #[test]
    fn typed_stealth_grant_payload_round_trips_exact_legacy_bits() {
        let rows = vec![sample_row(ObjectId(7))];
        let legacy = StealthGrantPersistPayload {
            objects: vec![StealthGrantPersist {
                object_id: 7,
                can_stealth: true,
                enabled: true,
                awake: true,
                frames_granted: 42,
                pulse_phase_rate: 0.2,
                pulse_phase: 1.25,
            }],
        };
        let expected = bincode_legacy::serialize(&legacy).unwrap();
        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::stealth_grants(
            STLG_VERSION,
            rows,
        );
        let mut legacy_body = STLG_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_stealth_grant_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[sample_row(ObjectId(1))]).unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_stealth_grant_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryWorker".to_string(),
            ThingTemplate::new("GLAInfantryWorker"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .stealth_frames_granted = 42;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let LifecycleRecordPayload::StealthGrants(rows) = &mut snapshot
            .lifecycle_records
            .stealth_grant
            .as_mut()
            .unwrap()
            .payload
        else {
            panic!("schema-75 STLG payload must be typed rows");
        };
        rows[0].pulse_phase_bits = f32::NAN.to_bits();

        let mut receiving = GameLogic::new();
        receiving.templates = source.templates.clone();
        receiving.add_player(Player::new(0, Team::GLA, "GLA", true));
        let receiving_id = receiving
            .create_object("GLAInfantryWorker", Team::GLA, Vec3::ZERO)
            .unwrap();
        receiving
            .host_object_mut(receiving_id)
            .unwrap()
            .stealth_frames_granted = 900;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("invalid stealth-grant pulse phase"),
            "{error}"
        );
        assert_eq!(
            receiving
                .host_object(receiving_id)
                .unwrap()
                .stealth_frames_granted,
            900
        );
    }

    #[test]
    fn duplicate_typed_stealth_grant_rows_are_rejected() {
        let rows = vec![sample_row(ObjectId(7)), sample_row(ObjectId(7))];
        let error = validate_typed_payload(&rows).unwrap_err();
        assert!(error.to_string().contains("duplicate"), "{error}");
    }

    #[test]
    fn stealth_grant_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::StealthGrants(vec![sample_row(ObjectId(7))]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic STLG payload on CPRJ must be rejected"),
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
