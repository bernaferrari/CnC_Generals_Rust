//! Persist leftover `Weapon::xfer` leech-range latch onto the live host.
//!
//! C++ `Weapon::xfer` v3 writes `m_leechWeaponRangeActive` after pitch-limited.
//! Leftover `xfer_weapon_crc_like_cpp` already matches that slot. Live stores
//! the latch as per-slot `Object.leech_range_active_*` flags. Restore constructs
//! via `new_with_logic_frame`, so the flags stayed false and a mid-chase
//! Terrorist / Burton knife dropped
//! out of `is_within_attack_range`.
//!
//! Restore writes the latch only; it never re-runs pre-fire / fire.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const WLCH_MAGIC: &[u8; 4] = b"WLCH";
const WLCH_VERSION: u32 = 2;
const WLCH_VERSION_ONE: u32 = 1;

/// Schema-71 typed weapon leech-range latch row, extended at schema 119 with
/// the tertiary latch. Positional bincode framing is not typed state; each row
/// is the owning Object and its three slot latches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponLeechRecordSnapshot {
    pub object_id: ObjectId,
    pub leech_range_active_primary: bool,
    pub leech_range_active_secondary: bool,
    #[serde(default)]
    pub leech_range_active_tertiary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct WeaponLeechPersistPayload {
    objects: Vec<WeaponLeechPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WeaponLeechPersist {
    object_id: u32,
    leech_range_active_primary: bool,
    leech_range_active_secondary: bool,
    leech_range_active_tertiary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WeaponLeechPersistPayloadV1 {
    objects: Vec<WeaponLeechPersistV1>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WeaponLeechPersistV1 {
    object_id: u32,
    leech_range_active_primary: bool,
    leech_range_active_secondary: bool,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let records = capture(game_logic);
    if records.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&records) else {
        return;
    };
    bytes.extend_from_slice(WLCH_MAGIC);
    append_u32(bytes, WLCH_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    reset_weapon_leech(game_logic);
    let Some(record) = records.get(WLCH_MAGIC) else {
        return Ok(());
    };
    if !matches!(record.version(), WLCH_VERSION_ONE | WLCH_VERSION) {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown WLCH suffix version {}",
            record.version()
        )));
    }
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::WeaponLeeches(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed weapon-leech representation"));
        }
        None => decode_legacy_payload_version(record.payload(), record.version())?,
    };
    apply_payload(game_logic, rows);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<WeaponLeechRecordSnapshot> {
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
        if !object.leech_range_active_primary
            && !object.leech_range_active_secondary
            && !object.leech_range_active_tertiary
        {
            continue;
        }
        objects.push(WeaponLeechRecordSnapshot {
            object_id: id,
            leech_range_active_primary: object.leech_range_active_primary,
            leech_range_active_secondary: object.leech_range_active_secondary,
            leech_range_active_tertiary: object.leech_range_active_tertiary,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    records: &[WeaponLeechRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    encode_typed_payload_version(WLCH_VERSION, records)
}

pub(super) fn encode_typed_payload_version(
    version: u32,
    records: &[WeaponLeechRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    if version == WLCH_VERSION_ONE {
        if records.iter().any(|record| record.leech_range_active_tertiary) {
            return Err(corrupted("tertiary latch cannot encode as WLCH v1"));
        }
        let legacy = WeaponLeechPersistPayloadV1 {
            objects: records
                .iter()
                .map(|record| WeaponLeechPersistV1 {
                    object_id: record.object_id.0,
                    leech_range_active_primary: record.leech_range_active_primary,
                    leech_range_active_secondary: record.leech_range_active_secondary,
                })
                .collect(),
        };
        return bincode_legacy::serialize(&legacy).map_err(corrupted);
    }
    if version != WLCH_VERSION {
        return Err(corrupted(format!("unknown WLCH suffix version {version}")));
    }
    let legacy = WeaponLeechPersistPayload {
        objects: records
            .iter()
            .map(|record| WeaponLeechPersist {
                object_id: record.object_id.0,
                leech_range_active_primary: record.leech_range_active_primary,
                leech_range_active_secondary: record.leech_range_active_secondary,
                leech_range_active_tertiary: record.leech_range_active_tertiary,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy bincode payload. Trailing bytes are corruption
/// because they cannot be part of the one counted row vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<WeaponLeechRecordSnapshot>> {
    decode_legacy_payload_version(payload, WLCH_VERSION)
}

pub(super) fn decode_legacy_payload_version(
    payload: &[u8],
    version: u32,
) -> SaveLoadResult<Vec<WeaponLeechRecordSnapshot>> {
    if version == WLCH_VERSION_ONE {
        let (decoded, used): (WeaponLeechPersistPayloadV1, usize) =
            bincode::serde::decode_from_slice(payload, bincode::config::legacy())
                .map_err(corrupted)?;
        if used != payload.len() {
            return Err(corrupted("trailing payload or duplicate frame"));
        }
        return Ok(decoded
            .objects
            .into_iter()
            .map(|record| WeaponLeechRecordSnapshot {
                object_id: ObjectId(record.object_id),
                leech_range_active_primary: record.leech_range_active_primary,
                leech_range_active_secondary: record.leech_range_active_secondary,
                leech_range_active_tertiary: false,
            })
            .collect());
    }
    let (decoded, used): (WeaponLeechPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .objects
        .into_iter()
        .map(|record| WeaponLeechRecordSnapshot {
            object_id: ObjectId(record.object_id),
            leech_range_active_primary: record.leech_range_active_primary,
            leech_range_active_secondary: record.leech_range_active_secondary,
            leech_range_active_tertiary: record.leech_range_active_tertiary,
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing-object tolerance remains the owner's restore behavior.
pub(super) fn validate_typed_payload(
    records: &[WeaponLeechRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate Object"));
        }
    }
    Ok(())
}

fn reset_weapon_leech(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
            object.leech_range_active_primary = false;
            object.leech_range_active_secondary = false;
            object.leech_range_active_tertiary = false;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: Vec<WeaponLeechRecordSnapshot>) {
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.leech_range_active_primary = entry.leech_range_active_primary;
        object.leech_range_active_secondary = entry.leech_range_active_secondary;
        object.leech_range_active_tertiary = entry.leech_range_active_tertiary;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("weapon-leech continuation: {error}"))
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
    fn snapshot_round_trips_weapon_leech_latch() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::new(8.0, 0.0, 6.0))
            .expect("terrorist");
        {
            let object = source.host_object_mut(id).expect("terrorist obj");
            object.leech_range_active_primary = true;
            object.leech_range_active_secondary = true;
            object.leech_range_active_tertiary = true;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(WLCH_MAGIC)
                .is_some(),
            "WLCH typed record must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored terrorist");
        assert!(
            loaded.leech_range_active_primary,
            "primary leech latch must survive load"
        );
        assert!(
            loaded.leech_range_active_secondary,
            "secondary leech latch must survive load"
        );
        assert!(
            loaded.leech_range_active_tertiary,
            "tertiary leech latch must survive load"
        );
    }

    #[test]
    fn absent_suffix_clears_stale_weapon_leech() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        logic.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = logic
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::ZERO)
            .expect("terrorist");
        {
            let object = logic.host_object_mut(id).expect("terrorist");
            object.leech_range_active_primary = true;
            object.leech_range_active_secondary = true;
            object.leech_range_active_tertiary = true;
        }
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        let object = logic.host_object(id).expect("terrorist");
        assert!(!object.leech_range_active_primary);
        assert!(!object.leech_range_active_secondary);
        assert!(!object.leech_range_active_tertiary);
    }

    #[test]
    fn typed_weapon_leech_payload_round_trips_exact_legacy_bits() {
        let rows = vec![
            WeaponLeechRecordSnapshot {
                object_id: ObjectId(0x1020_3040),
                leech_range_active_primary: true,
                leech_range_active_secondary: false,
                leech_range_active_tertiary: true,
            },
            WeaponLeechRecordSnapshot {
                object_id: ObjectId(7),
                leech_range_active_primary: false,
                leech_range_active_secondary: true,
                leech_range_active_tertiary: false,
            },
        ];
        let mut expected = 2u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&0x1020_3040u32.to_le_bytes());
        expected.extend_from_slice(&[1, 0, 1]);
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.extend_from_slice(&[0, 1, 0]);

        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());

        let version_one_rows = vec![WeaponLeechRecordSnapshot {
            object_id: ObjectId(9),
            leech_range_active_primary: true,
            leech_range_active_secondary: false,
            leech_range_active_tertiary: false,
        }];
        let mut version_one = 1u64.to_le_bytes().to_vec();
        version_one.extend_from_slice(&9u32.to_le_bytes());
        version_one.extend_from_slice(&[1, 0]);
        assert_eq!(
            encode_typed_payload_version(WLCH_VERSION_ONE, &version_one_rows).unwrap(),
            version_one
        );
        assert_eq!(
            decode_legacy_payload_version(&version_one, WLCH_VERSION_ONE).unwrap(),
            version_one_rows
        );

        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::weapon_leeches(WLCH_VERSION, rows);
        let mut legacy_body = WLCH_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_weapon_leech_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[WeaponLeechRecordSnapshot {
            object_id: ObjectId(1),
            leech_range_active_primary: true,
            leech_range_active_secondary: false,
            leech_range_active_tertiary: false,
        }])
        .unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_weapon_leeches_reject_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let terrorist = source
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::ZERO)
            .expect("terrorist");
        source
            .host_object_mut(terrorist)
            .expect("terrorist obj")
            .leech_range_active_primary = true;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .weapon_leech
            .as_mut()
            .expect("typed WLCH record");
        let LifecycleRecordPayload::WeaponLeeches(rows) = &mut record.payload else {
            panic!("schema-71 WLCH payload must be typed rows");
        };
        rows.push(rows[0]);

        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("duplicate Object"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
