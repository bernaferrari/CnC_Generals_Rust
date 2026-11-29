//! Persist warehouse crippling heal clocks (C++ SupplyWarehouseCripplingBehavior).
//!
//! C++ `SupplyWarehouseCripplingBehavior::xfer` v1
//! (`SupplyWarehouseCripplingBehavior.cpp:174-193`) writes
//! `m_healingSupressedUntilFrame` + `m_nextHealingFrame`. Leftover
//! `supply_warehouse_crippling_behavior.rs` already matches that table. Live
//! host stores the same clocks on each `GameLogic` instance
//! (plus `last_health`, the live `onDamage` stand-in). Those were session-only
//! — a mid-suppression save re-armed the full SelfHealSupression window after
//! load because the first observation below max looked like a fresh hit.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload so
//! older decoders ignore the extra bytes. No WorldSnapshot version bump.
//! Restore always clears this world's map first so a load cannot leak its
//! previous heal cadence into the restored state.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_supply_gather::WarehouseCripplingState;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const WHCR_MAGIC: &[u8; 4] = b"WHCR";
const WHCR_VERSION: u32 = 1;

/// Schema-72 typed warehouse-crippling heal-clock row. `last_health` retains
/// exact IEEE bits; positional bincode framing is not typed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WarehouseCripplingRecordSnapshot {
    pub object_id: ObjectId,
    pub last_health_bits: u32,
    pub healing_suppressed_until_frame: u32,
    pub next_healing_frame: u32,
}

impl WarehouseCripplingRecordSnapshot {
    fn last_health(self) -> f32 {
        f32::from_bits(self.last_health_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct WarehouseCripplingPersistPayload {
    states: Vec<WarehouseCripplingPersist>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WarehouseCripplingPersist {
    object_id: u32,
    last_health: f32,
    healing_suppressed_until_frame: u32,
    next_healing_frame: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let states = capture(game_logic);
    if states.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&states) else {
        return;
    };
    bytes.extend_from_slice(WHCR_MAGIC);
    append_u32(bytes, WHCR_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Always drop this world's previous clocks first (C++ module state is per-object).
    game_logic.restore_warehouse_crippling_states(Vec::new());
    let Some(record) = records.get(WHCR_MAGIC) else {
        return Ok(());
    };
    if record.version() != WHCR_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown WHCR suffix version {}",
            record.version()
        )));
    }
    let states = match record.typed_payload() {
        Some(LifecycleRecordPayload::WarehouseCrippling(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted(
                "invalid typed warehouse-crippling representation",
            ));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    apply_payload(game_logic, states);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<WarehouseCripplingRecordSnapshot> {
    game_logic
        .snapshot_warehouse_crippling_states()
        .into_iter()
        .map(|(id, state)| WarehouseCripplingRecordSnapshot {
            object_id: id,
            last_health_bits: state.last_health.to_bits(),
            healing_suppressed_until_frame: state.healing_suppressed_until_frame,
            next_healing_frame: state.next_healing_frame,
        })
        .collect()
}

/// Re-encode typed rows in the exact legacy bincode body used by the
/// positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    states: &[WarehouseCripplingRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = WarehouseCripplingPersistPayload {
        states: states
            .iter()
            .map(|state| WarehouseCripplingPersist {
                object_id: state.object_id.0,
                last_health: state.last_health(),
                healing_suppressed_until_frame: state.healing_suppressed_until_frame,
                next_healing_frame: state.next_healing_frame,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy bincode payload. Trailing bytes are corruption
/// because they cannot be part of the one counted state vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<WarehouseCripplingRecordSnapshot>> {
    let (decoded, used): (WarehouseCripplingPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .states
        .into_iter()
        .map(|state| WarehouseCripplingRecordSnapshot {
            object_id: ObjectId(state.object_id),
            last_health_bits: state.last_health.to_bits(),
            healing_suppressed_until_frame: state.healing_suppressed_until_frame,
            next_healing_frame: state.next_healing_frame,
        })
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing-object tolerance remains the owner's restore behavior.
pub(super) fn validate_typed_payload(
    states: &[WarehouseCripplingRecordSnapshot],
) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(states.len());
    for state in states {
        if state.object_id.0 == 0 || !seen.insert(state.object_id) {
            return Err(corrupted("invalid or duplicate Object"));
        }
        if !state.last_health().is_finite() {
            return Err(corrupted("nonfinite last health"));
        }
    }
    Ok(())
}

fn apply_payload(game_logic: &mut GameLogic, states: Vec<WarehouseCripplingRecordSnapshot>) {
    let restored = states
        .into_iter()
        .map(|entry| {
            (
                entry.object_id,
                WarehouseCripplingState {
                    last_health: entry.last_health(),
                    healing_suppressed_until_frame: entry.healing_suppressed_until_frame,
                    next_healing_frame: entry.next_healing_frame,
                },
            )
        })
        .collect();
    game_logic.restore_warehouse_crippling_states(restored);
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("warehouse-crippling continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::host_supply_gather::warehouse_crippling_heal_amount;

    #[test]
    fn snapshot_round_trips_mid_suppression_heal_cadence() {
        let warehouse = ObjectId(7);
        let mut source = GameLogic::new();
        let mut other_world = GameLogic::new();
        // Damage at frame 10 → suppress until 100. Save mid-window at frame 50.
        source.restore_warehouse_crippling_states(vec![(
            warehouse,
            WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 100,
            },
        )]);
        other_world.restore_warehouse_crippling_states(vec![(
            warehouse,
            WarehouseCripplingState {
                last_health: 400.0,
                healing_suppressed_until_frame: 250,
                next_healing_frame: 275,
            },
        )]);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(WHCR_MAGIC)
                .is_some(),
            "WHCR typed record must be captured"
        );

        let mut restored = GameLogic::new();
        restored.restore_warehouse_crippling_states(vec![(
            ObjectId(99),
            WarehouseCripplingState {
                last_health: 1.0,
                healing_suppressed_until_frame: 1,
                next_healing_frame: 1,
            },
        )]);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let states = restored.snapshot_warehouse_crippling_states();
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].0, warehouse);
        let mut state = states[0].1;
        assert!((state.last_health - 200.0).abs() < 0.01);
        assert_eq!(state.healing_suppressed_until_frame, 100);
        assert_eq!(state.next_healing_frame, 100);
        assert_eq!(
            other_world.snapshot_warehouse_crippling_states()[0]
                .1
                .last_health,
            400.0,
            "restoring one same-ID world must leave the other world's clock intact"
        );

        let mid = warehouse_crippling_heal_amount(
            50,
            200.0,
            1000.0,
            state.last_health,
            &mut state.healing_suppressed_until_frame,
            &mut state.next_healing_frame,
        );
        assert_eq!(mid, 0.0);
        assert_eq!(
            state.healing_suppressed_until_frame, 100,
            "mid-suppression load must not restart SelfHealSupression"
        );
        let heal = warehouse_crippling_heal_amount(
            100,
            200.0,
            1000.0,
            state.last_health,
            &mut state.healing_suppressed_until_frame,
            &mut state.next_healing_frame,
        );
        assert!((heal - 5.0).abs() < 0.01);
    }

    #[test]
    fn absent_suffix_clears_stale_warehouse_crippling() {
        let mut logic = GameLogic::new();
        logic.restore_warehouse_crippling_states(vec![(
            ObjectId(3),
            WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 90,
                next_healing_frame: 90,
            },
        )]);
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert!(logic.snapshot_warehouse_crippling_states().is_empty());
    }

    #[test]
    fn typed_warehouse_crippling_payload_round_trips_exact_legacy_bits() {
        let rows = vec![
            WarehouseCripplingRecordSnapshot {
                object_id: ObjectId(0x1020_3040),
                last_health_bits: 0x4348_0000, // 200.0
                healing_suppressed_until_frame: 100,
                next_healing_frame: 130,
            },
            WarehouseCripplingRecordSnapshot {
                object_id: ObjectId(7),
                last_health_bits: 0x8000_0000, // -0.0 survives exactly
                healing_suppressed_until_frame: 0,
                next_healing_frame: 44,
            },
        ];
        let mut expected = 2u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&0x1020_3040u32.to_le_bytes());
        expected.extend_from_slice(&0x4348_0000u32.to_le_bytes());
        expected.extend_from_slice(&100u32.to_le_bytes());
        expected.extend_from_slice(&130u32.to_le_bytes());
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.extend_from_slice(&0x8000_0000u32.to_le_bytes());
        expected.extend_from_slice(&0u32.to_le_bytes());
        expected.extend_from_slice(&44u32.to_le_bytes());

        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());

        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::warehouse_crippling(
            WHCR_VERSION,
            rows,
        );
        let mut legacy_body = WHCR_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_warehouse_crippling_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[WarehouseCripplingRecordSnapshot {
            object_id: ObjectId(1),
            last_health_bits: 200.0f32.to_bits(),
            healing_suppressed_until_frame: 9,
            next_healing_frame: 10,
        }])
        .unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_warehouse_crippling_rejects_before_receiver_mutation() {
        let warehouse = ObjectId(7);
        let mut source = GameLogic::new();
        source.restore_warehouse_crippling_states(vec![(
            warehouse,
            WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 100,
            },
        )]);
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .warehouse_crippling
            .as_mut()
            .expect("typed WHCR record");
        let LifecycleRecordPayload::WarehouseCrippling(rows) = &mut record.payload else {
            panic!("schema-72 WHCR payload must be typed rows");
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

    #[test]
    fn warehouse_crippling_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .expect("default CPRJ record")
            .payload =
            LifecycleRecordPayload::WarehouseCrippling(vec![WarehouseCripplingRecordSnapshot {
                object_id: ObjectId(7),
                last_health_bits: 200.0f32.to_bits(),
                healing_suppressed_until_frame: 100,
                next_healing_frame: 100,
            }]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic WHCR payload on CPRJ must be rejected"),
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
