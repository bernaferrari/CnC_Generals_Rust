//! Persist live CleanupHazard area orders.
//!
//! C++ `CleanupHazardUpdate::xfer` v1 (`CleanupHazardUpdate.cpp:309-341`)
//! writes UpdateModule base plus `m_bestTargetID`, `m_inRange`,
//! `m_nextScanFrames`, `m_nextShotAvailableInFrames`, `m_pos`, `m_moveRange`.
//! Live stores the order on `GameLogic.cleanup_areas` as `HostCleanupAreaOrder`.
//! Schema 72 stores the CLHA lifecycle record as typed semantic rows while
//! retaining exact legacy bincode re-encoding for migration/direct-Xfer edges.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_cleanup_area::HostCleanupAreaOrder;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};

const CLHA_MAGIC: &[u8; 4] = b"CLHA";
const CLHA_VERSION: u32 = 1;

/// Schema-72 typed CleanupHazard order. Vec3/move-range values retain exact
/// IEEE bits; positional bincode framing is not typed state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupHazardRecordSnapshot {
    pub caster_id: ObjectId,
    pub player_id: u32,
    pub location_bits: [u32; 3],
    pub move_range_bits: u32,
    pub next_shot_frame: u32,
}

impl CleanupHazardRecordSnapshot {
    fn location(self) -> Vec3 {
        Vec3::new(
            f32::from_bits(self.location_bits[0]),
            f32::from_bits(self.location_bits[1]),
            f32::from_bits(self.location_bits[2]),
        )
    }

    fn move_range(self) -> f32 {
        f32::from_bits(self.move_range_bits)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CleanupHazardPersistPayload {
    orders: Vec<HostCleanupAreaOrder>,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let orders = capture(game_logic);
    if orders.is_empty() {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&orders) else {
        return;
    };
    bytes.extend_from_slice(CLHA_MAGIC);
    append_u32(bytes, CLHA_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep the previous dest.
    game_logic.cleanup_areas.restore_orders(Vec::new());
    let Some(record) = records.get(CLHA_MAGIC) else {
        return Ok(());
    };
    if record.version() != CLHA_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown CLHA suffix version {}",
            record.version()
        )));
    }
    let orders = match record.typed_payload() {
        Some(LifecycleRecordPayload::CleanupHazards(rows)) => rows.clone(),
        Some(_) => {
            return Err(corrupted("invalid typed cleanup-hazard representation"));
        }
        None => decode_legacy_payload(record.payload())?,
    };
    game_logic.cleanup_areas.restore_orders(
        orders
            .into_iter()
            .map(|order| HostCleanupAreaOrder {
                caster_id: order.caster_id,
                player_id: order.player_id,
                location: order.location(),
                move_range: order.move_range(),
                next_shot_frame: order.next_shot_frame,
            })
            .collect(),
    );
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<CleanupHazardRecordSnapshot> {
    game_logic
        .cleanup_areas
        .orders()
        .iter()
        .map(|order| CleanupHazardRecordSnapshot {
            caster_id: order.caster_id,
            player_id: order.player_id,
            location_bits: [
                order.location.x.to_bits(),
                order.location.y.to_bits(),
                order.location.z.to_bits(),
            ],
            move_range_bits: order.move_range.to_bits(),
            next_shot_frame: order.next_shot_frame,
        })
        .collect()
}

/// Re-encode typed orders in the exact legacy bincode body used by the
/// positional migration boundary and direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    orders: &[CleanupHazardRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy = CleanupHazardPersistPayload {
        orders: orders
            .iter()
            .map(|order| HostCleanupAreaOrder {
                caster_id: order.caster_id,
                player_id: order.player_id,
                location: order.location(),
                move_range: order.move_range(),
                next_shot_frame: order.next_shot_frame,
            })
            .collect(),
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode exact legacy bytes; trailing bytes cannot belong to the one counted
/// order vector.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<CleanupHazardRecordSnapshot>> {
    let (decoded, used): (CleanupHazardPersistPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    Ok(decoded
        .orders
        .into_iter()
        .map(|order| CleanupHazardRecordSnapshot {
            caster_id: order.caster_id,
            player_id: order.player_id,
            location_bits: [
                order.location.x.to_bits(),
                order.location.y.to_bits(),
                order.location.z.to_bits(),
            ],
            move_range_bits: order.move_range.to_bits(),
            next_shot_frame: order.next_shot_frame,
        })
        .collect())
}

pub(super) fn validate_typed_payload(orders: &[CleanupHazardRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(orders.len());
    for order in orders {
        if order.caster_id.0 == 0 || !seen.insert(order.caster_id) {
            return Err(corrupted("invalid or duplicate caster Object"));
        }
        if order.location().is_nan() || !order.location().is_finite() {
            return Err(corrupted("nonfinite cleanup location"));
        }
        let range = order.move_range();
        if !range.is_finite() || range < 0.0 {
            return Err(corrupted("invalid cleanup move range"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("cleanup-hazard continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> HostCleanupAreaOrder {
        HostCleanupAreaOrder {
            caster_id: ObjectId(7),
            player_id: 1,
            location: Vec3::new(120.0, 0.0, 40.0),
            move_range: 300.0,
            next_shot_frame: 88,
        }
    }

    #[test]
    fn snapshot_round_trips_cleanup_area_dest() {
        let mut source = GameLogic::new();
        source.cleanup_areas.set_cleanup_area_parameters(order());
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(CLHA_MAGIC)
                .is_some()
        );
        let mut restored = GameLogic::new();
        restored
            .cleanup_areas
            .set_cleanup_area_parameters(HostCleanupAreaOrder {
                caster_id: ObjectId(99),
                player_id: 0,
                location: Vec3::ZERO,
                move_range: 1.0,
                next_shot_frame: 1,
            });
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        let orders = restored.cleanup_areas.orders();
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].caster_id, ObjectId(7));
        assert_eq!(orders[0].player_id, 1);
        assert_eq!(
            [
                orders[0].location.x.to_bits(),
                orders[0].location.y.to_bits(),
                orders[0].location.z.to_bits()
            ],
            [120.0f32.to_bits(), 0.0f32.to_bits(), 40.0f32.to_bits()]
        );
        assert_eq!(orders[0].move_range.to_bits(), 300.0f32.to_bits());
        assert_eq!(orders[0].next_shot_frame, 88);
    }

    #[test]
    fn absent_suffix_clears_stale_cleanup_orders() {
        let mut logic = GameLogic::new();
        logic.cleanup_areas.set_cleanup_area_parameters(order());
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert!(logic.cleanup_areas.orders().is_empty());
    }

    #[test]
    fn typed_cleanup_hazard_payload_round_trips_exact_legacy_bits() {
        let rows = vec![CleanupHazardRecordSnapshot {
            caster_id: ObjectId(7),
            player_id: 1,
            location_bits: [
                120.0f32.to_bits(),
                0x8000_0000, // -0.0 survives exactly
                40.0f32.to_bits(),
            ],
            move_range_bits: 300.0f32.to_bits(),
            next_shot_frame: 88,
        }];
        let mut expected = 1u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.extend_from_slice(&1u32.to_le_bytes());
        expected.extend_from_slice(&120.0f32.to_bits().to_le_bytes());
        expected.extend_from_slice(&0x8000_0000u32.to_le_bytes());
        expected.extend_from_slice(&40.0f32.to_bits().to_le_bytes());
        expected.extend_from_slice(&300.0f32.to_bits().to_le_bytes());
        expected.extend_from_slice(&88u32.to_le_bytes());
        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());
        let snapshot = crate::save_load::snapshot::LifecycleRecordSnapshot::cleanup_hazards(
            CLHA_VERSION,
            rows,
        );
        let mut legacy_body = CLHA_VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

    #[test]
    fn legacy_cleanup_hazard_payload_rejects_trailing_bytes() {
        let valid = encode_typed_payload(&[CleanupHazardRecordSnapshot {
            caster_id: ObjectId(1),
            player_id: 0,
            location_bits: [0, 0, 0],
            move_range_bits: 50.0f32.to_bits(),
            next_shot_frame: 4,
        }])
        .unwrap();
        let mut trailing = valid;
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn malformed_typed_cleanup_hazard_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.cleanup_areas.set_cleanup_area_parameters(order());
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot.lifecycle_records.cleanup_hazard.as_mut().unwrap();
        let LifecycleRecordPayload::CleanupHazards(rows) = &mut record.payload else {
            panic!("schema-72 CLHA payload must be typed rows");
        };
        rows.push(rows[0]);
        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate caster Object"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

    #[test]
    fn cleanup_hazard_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::CleanupHazards(vec![CleanupHazardRecordSnapshot {
            caster_id: ObjectId(7),
            player_id: 1,
            location_bits: [0, 0, 0],
            move_range_bits: 50.0f32.to_bits(),
            next_shot_frame: 4,
        }]);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Ok(_) => panic!("semantic CLHA payload on CPRJ must be rejected"),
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
