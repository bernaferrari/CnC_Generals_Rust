//! Persist live TransportContain exit-busy frames.
//!
//! C++ `TransportContain::xfer` v1 (`TransportContain.cpp:654-674`) writes
//! OpenContain base, `m_payloadCreated`, `m_extraSlotsInUse`, and
//! `m_frameExitNotBusy`. Leftover `transport_contain.rs` / `rider_change_contain.rs`
//! already match that table. Live stores the exit-busy clock on
//! `Object.frame_exit_not_busy` (`exitObjectViaDoor` sets
//! `getFrame() + ExitDelay`; `isExitBusy` is true while
//! `getFrame() < frame_exit_not_busy`). Object snapshots never wrote the
//! field — a mid-unload save re-armed the next rider immediately.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload
//! so older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore writes the clock only; it never re-runs `exitObjectViaDoor`.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const TXEB_MAGIC: &[u8; 4] = b"TXEB";
const TXEB_VERSION: u32 = 1;

/// Schema-71 typed transport exit-busy row. Positional bincode framing is
/// not typed state; each row is the owning Object and its absolute exit-busy
/// frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransportExitRecordSnapshot {
    pub object_id: ObjectId,
    pub frame_exit_not_busy: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct TransportExitPersistPayload {
    objects: Vec<TransportExitPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TransportExitPersist {
    object_id: u32,
    frame_exit_not_busy: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let records = capture(game_logic);
    if records.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&records) else {
        return;
    };
    bytes.extend_from_slice(TXEB_MAGIC);
    append_u32(bytes, TXEB_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: reconstructed transports start idle; a reused GameLogic
    // must not keep the previous session's exit delay.
    reset_exit_busy(game_logic);
    let Some(record) = records.get(TXEB_MAGIC) else {
        return Ok(());
    };
    if record.version() != TXEB_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown TXEB suffix version {}",
            record.version()
        )));
    }
    let rows = match record.typed_payload() {
        Some(LifecycleRecordPayload::TransportExits(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed transport-exit representation"));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    apply_payload(game_logic, rows);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<TransportExitRecordSnapshot> {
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
        if object.frame_exit_not_busy == 0 {
            continue;
        }
        objects.push(TransportExitRecordSnapshot {
            object_id: id,
            frame_exit_not_busy: object.frame_exit_not_busy,
        });
    }
    objects
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    records: &[TransportExitRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = TransportExitPersistPayload {
        objects: records
            .iter()
            .map(|record| TransportExitPersist {
                object_id: record.object_id.0,
                frame_exit_not_busy: record.frame_exit_not_busy,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy bincode payload. Trailing bytes are corruption
/// because they cannot be part of the one counted row vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<TransportExitRecordSnapshot>> {
    let (decoded, used): (TransportExitPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .objects
        .into_iter()
        .map(|record| TransportExitRecordSnapshot {
            object_id: ObjectId(record.object_id),
            frame_exit_not_busy: record.frame_exit_not_busy,
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing-object tolerance remains the owner's restore behavior.
pub(super) fn validate_typed_payload(
    records: &[TransportExitRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate Object"));
        }
    }
    Ok(())
}

fn reset_exit_busy(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
            object.frame_exit_not_busy = 0;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: Vec<TransportExitRecordSnapshot>) {
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.frame_exit_not_busy = entry.frame_exit_not_busy;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("transport-exit continuation: {error}"))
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
    fn snapshot_round_trips_transport_exit_delay() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaVehicleHumvee".to_string(),
            ThingTemplate::new("AmericaVehicleHumvee"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let transport = source
            .create_object(
                "AmericaVehicleHumvee",
                Team::USA,
                Vec3::new(20.0, 0.0, 16.0),
            )
            .expect("transport");
        {
            let object = source.host_object_mut(transport).expect("transport obj");
            object.frame_exit_not_busy = 88;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(TXEB_MAGIC)
                .is_some(),
            "TXEB suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::USA, "USA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(transport).expect("restored transport");
        assert_eq!(loaded.frame_exit_not_busy, 88);
        assert!(
            loaded.is_transport_exit_busy(87),
            "load must keep the remaining ExitDelay window"
        );
        assert!(!loaded.is_transport_exit_busy(88));
    }

    #[test]
    fn absent_suffix_clears_stale_exit_busy() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "AmericaVehicleHumvee".to_string(),
            ThingTemplate::new("AmericaVehicleHumvee"),
        );
        logic.add_player(Player::new(0, Team::USA, "USA", true));
        let transport = logic
            .create_object("AmericaVehicleHumvee", Team::USA, Vec3::ZERO)
            .expect("transport");
        {
            let object = logic.host_object_mut(transport).expect("transport obj");
            object.frame_exit_not_busy = 44;
        }
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        let object = logic.host_object(transport).expect("transport");
        assert_eq!(object.frame_exit_not_busy, 0);
    }

    #[test]
    fn typed_transport_exit_payload_round_trips_exact_legacy_bits() {
        let rows = vec![
            TransportExitRecordSnapshot {
                object_id: ObjectId(0x1020_3040),
                frame_exit_not_busy: 88,
            },
            TransportExitRecordSnapshot {
                object_id: ObjectId(7),
                frame_exit_not_busy: 44,
            },
        ];
        let mut expected = 2u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&0x1020_3040u32.to_le_bytes());
        expected.extend_from_slice(&88u32.to_le_bytes());
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.extend_from_slice(&44u32.to_le_bytes());

        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());

        let snapshot =
            crate::save_load::snapshot::LifecycleRecordSnapshot::transport_exits(TXEB_VERSION, rows);
        let mut legacy_body = TXEB_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_transport_exit_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[TransportExitRecordSnapshot {
            object_id: ObjectId(1),
            frame_exit_not_busy: 9,
        }])
        .unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_transport_exits_reject_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "AmericaVehicleHumvee".to_string(),
            ThingTemplate::new("AmericaVehicleHumvee"),
        );
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let transport = source
            .create_object("AmericaVehicleHumvee", Team::USA, Vec3::ZERO)
            .expect("transport");
        source
            .host_object_mut(transport)
            .expect("transport obj")
            .frame_exit_not_busy = 88;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .transport_exit
            .as_mut()
            .expect("typed TXEB record");
        let LifecycleRecordPayload::TransportExits(rows) = &mut record.payload else {
            panic!("schema-71 TXEB payload must be typed rows");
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
