//! Persist live `StealthDetectorUpdate::m_enabled` and its wake clock.
//!
//! C++ `StealthDetectorUpdate::xfer` writes version + UpdateModule base +
//! `m_enabled`. The Strategy Center detector is armed by SearchAndDestroy
//! (`setSDEnabled(true)` + DetectionRange 500 when the plan goes ACTIVE).
//! Leftover `stealth_detector_update.rs` Snapshotable::xfer already writes
//! the update-module base + `enabled`.
//!
//! Live stores that as `Object.is_detector` / `detection_range` /
//! `detection_rate_frames` / `next_detection_scan_frame`. Those fields are
//! set only on the Unpacking→Active edge; `battle_plan_persist` restores an
//! already-Active registry so the edge never re-fires and detection dies
//! until the player re-picks the plan. Append a tagged suffix after the
//! historical v9 contain/producer payload so older decoders ignore the extra
//! bytes. No WorldSnapshot version bump. Restore writes enabled + range/rate
//! + the scan clock only; it never re-runs `apply_battle_plan_set_battle_plan`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const SDEN_MAGIC: &[u8; 4] = b"SDEN";
const SDEN_VERSION: u32 = 1;

/// Schema-74 typed StealthDetector row. Positional bincode framing is not
/// typed state; detection range retains exact IEEE bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StealthDetectorRecordSnapshot {
    pub object_id: ObjectId,
    pub enabled: bool,
    pub detection_range_bits: u32,
    pub detection_rate_frames: u32,
    pub next_detection_scan_frame: u32,
}

impl StealthDetectorRecordSnapshot {
    fn detection_range(self) -> f32 {
        f32::from_bits(self.detection_range_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct StealthDetectorPersistPayload {
    objects: Vec<StealthDetectorPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StealthDetectorPersist {
    object_id: u32,
    enabled: bool,
    detection_range: f32,
    detection_rate_frames: u32,
    next_detection_scan_frame: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let objects = capture(game_logic);
    if objects.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&objects) else {
        return;
    };
    bytes.extend_from_slice(SDEN_MAGIC);
    append_u32(bytes, SDEN_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(SDEN_MAGIC) else {
        return Ok(());
    };
    if record.version() != SDEN_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown SDEN suffix version {}",
            record.version()
        )));
    }
    let objects = match record.typed_payload() {
        Some(LifecycleRecordPayload::StealthDetectors(rows)) => rows.clone(),
        Some(_) => return Err(corrupted("invalid typed stealth-detector representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&objects)?;
    apply_payload(game_logic, objects);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<StealthDetectorRecordSnapshot> {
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
        if !object.is_detector
            && object.detection_rate_frames == 0
            && object.next_detection_scan_frame == 0
        {
            continue;
        }
        objects.push(StealthDetectorRecordSnapshot {
            object_id: id,
            enabled: object.is_detector,
            detection_range_bits: object.detection_range.to_bits(),
            detection_rate_frames: object.detection_rate_frames,
            next_detection_scan_frame: object.next_detection_scan_frame,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    objects: &[StealthDetectorRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = StealthDetectorPersistPayload {
        objects: objects
            .iter()
            .map(|entry| StealthDetectorPersist {
                object_id: entry.object_id.0,
                enabled: entry.enabled,
                detection_range: entry.detection_range(),
                detection_rate_frames: entry.detection_rate_frames,
                next_detection_scan_frame: entry.next_detection_scan_frame,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// object vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<StealthDetectorRecordSnapshot>> {
    let (decoded, used): (StealthDetectorPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .objects
        .into_iter()
        .map(|entry| StealthDetectorRecordSnapshot {
            object_id: ObjectId(entry.object_id),
            enabled: entry.enabled,
            detection_range_bits: entry.detection_range.to_bits(),
            detection_rate_frames: entry.detection_rate_frames,
            next_detection_scan_frame: entry.next_detection_scan_frame,
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing objects remain the owner's historical skip behavior.
pub(super) fn validate_typed_payload(
    objects: &[StealthDetectorRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(objects.len());
    for entry in objects {
        if entry.object_id.0 == 0 || !seen.insert(entry.object_id) {
            return Err(corrupted("invalid or duplicate stealth-detector Object"));
        }
        let range = entry.detection_range();
        if !range.is_finite() || range < 0.0 {
            return Err(corrupted("invalid stealth-detector range"));
        }
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, objects: Vec<StealthDetectorRecordSnapshot>) {
    for entry in objects {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.set_detector_state(
            entry.enabled,
            entry.detection_range(),
            entry.detection_rate_frames,
        );
        object.next_detection_scan_frame = entry.next_detection_scan_frame;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("stealth-detector continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_strategy_center::{
        STRATEGY_CENTER_STEALTH_DETECTION_RANGE, STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
    };
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_strategy_center_detector() {
        let mut source = GameLogic::new();
        let mut center = ThingTemplate::new("AmericaStrategyCenter");
        center.add_kind_of(KindOf::Structure);
        source
            .templates
            .insert("AmericaStrategyCenter".to_string(), center);
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let id = source
            .create_object(
                "AmericaStrategyCenter",
                Team::USA,
                Vec3::new(12.0, 0.0, 8.0),
            )
            .expect("strategy center");
        {
            let object = source.host_object_mut(id).expect("center obj");
            object.set_detector_state(
                true,
                STRATEGY_CENTER_STEALTH_DETECTION_RANGE,
                STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES,
            );
            object.next_detection_scan_frame = 42;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(SDEN_MAGIC)
                .is_some(),
            "SDEN suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored center");
        assert!(
            loaded.is_detector,
            "S&D detector must stay armed after load"
        );
        assert!((loaded.detection_range - STRATEGY_CENTER_STEALTH_DETECTION_RANGE).abs() < 1e-4);
        assert_eq!(
            loaded.detection_rate_frames,
            STRATEGY_CENTER_STEALTH_DETECTION_RATE_FRAMES
        );
        assert_eq!(loaded.next_detection_scan_frame, 42);
    }

    #[test]
    fn absent_suffix_does_not_invent_detector() {
        let mut logic = GameLogic::new();
        let mut center = ThingTemplate::new("AmericaStrategyCenter");
        center.add_kind_of(KindOf::Structure);
        logic
            .templates
            .insert("AmericaStrategyCenter".to_string(), center);
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let id = logic
            .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
            .expect("center");
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        let object = logic.host_object(id).expect("center");
        assert!(!object.is_detector);
        assert_eq!(object.detection_rate_frames, 0);
        assert_eq!(object.next_detection_scan_frame, 0);

        fn sample_row(object_id: ObjectId) -> StealthDetectorRecordSnapshot {
            StealthDetectorRecordSnapshot {
                object_id,
                enabled: true,
                detection_range_bits: 500.0f32.to_bits(),
                detection_rate_frames: 15,
                next_detection_scan_frame: 42,
            }
        }

        #[test]
        fn typed_stealth_detector_payload_round_trips_exact_legacy_bits() {
            let rows = vec![sample_row(ObjectId(7))];
            let mut expected = 1u64.to_le_bytes().to_vec();
            expected.extend_from_slice(&7u32.to_le_bytes());
            expected.push(1);
            expected.extend_from_slice(&500.0f32.to_bits().to_le_bytes());
            expected.extend_from_slice(&15u32.to_le_bytes());
            expected.extend_from_slice(&42u32.to_le_bytes());
            assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
            assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
            assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
            let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::stealth_detectors(
                SDEN_VERSION,
                rows,
            );
            let mut legacy_body = SDEN_VERSION.to_le_bytes().to_vec();
            legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
            legacy_body.extend_from_slice(&expected);
            assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
        }

        #[test]
        fn legacy_stealth_detector_payload_rejects_trailing_bytes() {
            let valid = encode_typed_payload(&[sample_row(ObjectId(1))]).unwrap();
            let mut trailing = valid;
            trailing.push(0);
            assert!(decode_legacy_payload(&trailing).is_err());
        }

        #[test]
        fn malformed_typed_stealth_detector_rejects_before_receiver_mutation() {
            let mut source = GameLogic::new();
            let mut center = ThingTemplate::new("AmericaStrategyCenter");
            center.add_kind_of(KindOf::Structure);
            source
                .templates
                .insert("AmericaStrategyCenter".to_string(), center);
            source.add_player(Player::new(0, Team::USA, "USA", true));
            let id = source
                .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
                .unwrap();
            source
                .host_object_mut(id)
                .unwrap()
                .set_detector_state(true, 500.0, 15);
            source
                .host_object_mut(id)
                .unwrap()
                .next_detection_scan_frame = 42;
            let builder = super::super::SnapshotBuilder::new();
            let mut snapshot = builder.create_world_snapshot(&source).unwrap();
            let LifecycleRecordPayload::StealthDetectors(rows) = &mut snapshot
                .lifecycle_records
                .stealth_detector
                .as_mut()
                .unwrap()
                .payload
            else {
                panic!("schema-74 SDEN payload must be typed rows");
            };
            rows[0].detection_range_bits = f32::NAN.to_bits();

            let mut receiving = GameLogic::new();
            receiving.templates = source.templates.clone();
            receiving.add_player(Player::new(0, Team::USA, "USA", true));
            let receiving_id = receiving
                .create_object("AmericaStrategyCenter", Team::USA, Vec3::ZERO)
                .unwrap();
            receiving
                .host_object_mut(receiving_id)
                .unwrap()
                .set_detector_state(true, 250.0, 9);
            let error = builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .unwrap_err();
            assert!(
                error.to_string().contains("invalid stealth-detector range"),
                "{error}"
            );
            assert_eq!(
                receiving.host_object(receiving_id).unwrap().detection_range,
                250.0
            );
            assert_eq!(
                receiving
                    .host_object(receiving_id)
                    .unwrap()
                    .detection_rate_frames,
                9
            );
        }

        #[test]
        fn duplicate_typed_stealth_detector_rows_are_rejected() {
            let rows = vec![sample_row(ObjectId(7)), sample_row(ObjectId(7))];
            let error = validate_typed_payload(&rows).unwrap_err();
            assert!(error.to_string().contains("duplicate"), "{error}");
        }

        #[test]
        fn stealth_detector_payload_on_wrong_record_is_rejected() {
            let mut snapshot = super::super::WorldSnapshot::default();
            snapshot
                .lifecycle_records
                .combat_projectile
                .as_mut()
                .unwrap()
                .payload = LifecycleRecordPayload::StealthDetectors(vec![sample_row(ObjectId(7))]);
            let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
                Ok(_) => panic!("semantic SDEN payload on CPRJ must be rejected"),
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
}
