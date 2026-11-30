//! Persist OCLUpdate supply-drop timer (C++ OCLUpdate).
//!
//! C++ `OCLUpdate::xfer` v1 (`OCLUpdate.cpp:261-285`) writes
//! `m_nextCreationFrame`, `m_timerStartedFrame`, `m_isFactionNeutral`, and
//! `m_currentPlayerColor`. Live host stores the per-zone next-drop frame on
//! `HostSupplyDropZoneRegistry`. Schema 84 stores that registry as typed state.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const OCLT_MAGIC: &[u8; 4] = b"OCLT";
const OCLT_VERSION: u32 = 1;
const OCLT_MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;

/// Schema-84 typed supply-drop registry state. Positional ordering of the
/// next-drop table is not semantic; rows are canonicalized by object id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SupplyDropZoneRegistrySnapshot {
    pub drops: u32,
    pub flights_started: u32,
    pub cash_total: u32,
    pub supply_lines_boost_cash_total: u32,
    pub next_drops: Vec<SupplyDropZoneNextDropSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SupplyDropZoneNextDropSnapshot {
    pub zone_id: ObjectId,
    pub next_drop_frame: u32,
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let payload = capture(game_logic);
    if payload.drops == 0
        && payload.flights_started == 0
        && payload.cash_total == 0
        && payload.supply_lines_boost_cash_total == 0
        && payload.next_drops.is_empty()
    {
        return;
    }
    let encoded = encode_typed_payload(&payload);
    bytes.extend_from_slice(OCLT_MAGIC);
    append_u32(bytes, OCLT_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(OCLT_MAGIC) else {
        game_logic.supply_drop_zones.clear();
        return Ok(());
    };
    if record.version() != OCLT_VERSION {
        return Err(SaveLoadError::Corrupted("invalid OCLT version".into()));
    }
    let payload = match record.typed_payload() {
        Some(LifecycleRecordPayload::SupplyDropZones(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed supply-drop representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&payload)?;
    game_logic.supply_drop_zones = registry_from_typed(&payload);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> SupplyDropZoneRegistrySnapshot {
    typed_from_registry(&game_logic.supply_drop_zones)
}

fn typed_from_registry(registry: &HostSupplyDropZoneRegistry) -> SupplyDropZoneRegistrySnapshot {
    let mut next_drops = registry
        .next_drop_keys()
        .into_iter()
        .filter_map(|zone_id| {
            registry
                .peek_next_drop(zone_id)
                .map(|next_drop_frame| SupplyDropZoneNextDropSnapshot {
                    zone_id,
                    next_drop_frame,
                })
        })
        .collect::<Vec<_>>();
    next_drops.sort_by_key(|row| row.zone_id);
    SupplyDropZoneRegistrySnapshot {
        drops: registry.drops(),
        flights_started: registry.flights_started(),
        cash_total: registry.cash_total(),
        supply_lines_boost_cash_total: registry.supply_lines_boost_cash_total(),
        next_drops,
    }
}

fn registry_from_typed(payload: &SupplyDropZoneRegistrySnapshot) -> HostSupplyDropZoneRegistry {
    let mut registry = HostSupplyDropZoneRegistry::new();
    registry.drops = payload.drops;
    registry.flights_started = payload.flights_started;
    registry.cash_total = payload.cash_total;
    registry.supply_lines_boost_cash_total = payload.supply_lines_boost_cash_total;
    for row in &payload.next_drops {
        registry.set_next_drop(row.zone_id, row.next_drop_frame);
    }
    registry
}

/// Re-encode the exact legacy bincode body: four u32 counters, a u64 map
/// length, then sorted ObjectId/u32 pairs. Legacy HashMap iteration order was
/// never semantic; the typed migration boundary canonicalizes it.
pub(super) fn encode_typed_payload(payload: &SupplyDropZoneRegistrySnapshot) -> Vec<u8> {
    let mut rows = payload.next_drops.clone();
    rows.sort_by_key(|row| row.zone_id);
    let mut out = Vec::with_capacity(24 + rows.len() * 8);
    for value in [
        payload.drops,
        payload.flights_started,
        payload.cash_total,
        payload.supply_lines_boost_cash_total,
    ] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&(rows.len() as u64).to_le_bytes());
    for row in rows {
        out.extend_from_slice(&row.zone_id.0.to_le_bytes());
        out.extend_from_slice(&row.next_drop_frame.to_le_bytes());
    }
    out
}

/// Decode the exact legacy bincode body and reject duplicate keys that a
/// direct HashMap decode would silently overwrite. Trailing bytes cannot
/// belong to OCLT.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<SupplyDropZoneRegistrySnapshot> {
    if payload.len() > OCLT_MAX_PAYLOAD_BYTES || payload.len() < 24 {
        return Err(corrupted("invalid OCLT length"));
    }
    let count = u64::from_le_bytes(payload[16..24].try_into().unwrap());
    let count = usize::try_from(count).map_err(|_| corrupted("OCLT row count overflow"))?;
    if count
        .checked_mul(8)
        .and_then(|length| length.checked_add(24))
        != Some(payload.len())
    {
        return Err(corrupted("OCLT row count/length mismatch"));
    }
    let mut u32s = payload[..16]
        .chunks_exact(4)
        .map(|chunk| u32::from_le_bytes(chunk.try_into().unwrap()));
    let mut rows = Vec::with_capacity(count);
    for offset in (24..payload.len()).step_by(8) {
        rows.push(SupplyDropZoneNextDropSnapshot {
            zone_id: ObjectId(u32::from_le_bytes(
                payload[offset..offset + 4].try_into().unwrap(),
            )),
            next_drop_frame: u32::from_le_bytes(
                payload[offset + 4..offset + 8].try_into().unwrap(),
            ),
        });
    }
    let decoded = SupplyDropZoneRegistrySnapshot {
        drops: u32s.next().unwrap(),
        flights_started: u32s.next().unwrap(),
        cash_total: u32s.next().unwrap(),
        supply_lines_boost_cash_total: u32s.next().unwrap(),
        next_drops: rows,
    };
    validate_typed_payload(&decoded)?;
    Ok(decoded)
}

pub(super) fn validate_typed_payload(
    payload: &SupplyDropZoneRegistrySnapshot,
) -> SaveLoadResult<()> {
    if payload.next_drops.len() > (OCLT_MAX_PAYLOAD_BYTES - 24) / 8 {
        return Err(corrupted("OCLT row count exceeds legacy payload bound"));
    }
    let mut seen = HashSet::with_capacity(payload.next_drops.len());
    for row in &payload.next_drops {
        if row.zone_id.0 == 0 || !seen.insert(row.zone_id) {
            return Err(corrupted("invalid or duplicate OCLT zone"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("supply-drop continuation: {error}"))
}

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;

    #[test]
    fn snapshot_round_trips_supply_drop_timer() {
        let mut source = GameLogic::new();
        let zone = ObjectId(7);
        // 1:59 of a 2:00 cycle: 30 frames remaining of 3600.
        source.supply_drop_zones.set_next_drop(zone, 3630);
        source.supply_drop_zones.flights_started = 2;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(OCLT_MAGIC)
                .is_some(),
            "OCLT suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.supply_drop_zones.set_next_drop(ObjectId(99), 1);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(restored.supply_drop_zones.peek_next_drop(zone), Some(3630));
        assert_eq!(
            restored
                .supply_drop_zones
                .remaining_ocl_timer_seconds(zone, 3600),
            1,
            "ControlBar OCL timer must keep remaining seconds"
        );
        assert_eq!(restored.supply_drop_zones.flights_started(), 2);
        assert!(restored
            .supply_drop_zones
            .peek_next_drop(ObjectId(99))
            .is_none());
    }

    #[test]
    fn absent_suffix_clears_stale_supply_drop_timer() {
        let mut logic = GameLogic::new();
        logic.supply_drop_zones.set_next_drop(ObjectId(3), 100);
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert!(logic
            .supply_drop_zones
            .peek_next_drop(ObjectId(3))
            .is_none());
    }

    fn sample_supply_drop() -> SupplyDropZoneRegistrySnapshot {
        SupplyDropZoneRegistrySnapshot {
            drops: 1,
            flights_started: 2,
            cash_total: 1500,
            supply_lines_boost_cash_total: 150,
            next_drops: vec![SupplyDropZoneNextDropSnapshot {
                zone_id: ObjectId(7),
                next_drop_frame: 3630,
            }],
        }
    }

    #[test]
    fn typed_oclt_round_trips_exact_legacy_bytes_and_rejects_trailing() {
        let payload = sample_supply_drop();
        let bytes = encode_typed_payload(&payload);
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), payload);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
    }

    #[test]
    fn duplicate_or_zero_oclt_rows_are_rejected() {
        let mut payload = sample_supply_drop();
        payload.next_drops.push(payload.next_drops[0]);
        assert!(validate_typed_payload(&payload).is_err());
        payload.next_drops[1].zone_id = ObjectId(0);
        assert!(validate_typed_payload(&payload).is_err());
    }

    #[test]
    fn malformed_typed_oclt_rejects_before_receiver_mutation() {
        let mut snapshot = super::super::WorldSnapshot::default();
        let mut payload = sample_supply_drop();
        payload.next_drops.push(payload.next_drops[0]);
        snapshot.lifecycle_records.supply_drops = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::supply_drop_zones(1, payload),
        );
        let mut receiving = GameLogic::new();
        receiving.supply_drop_zones.set_next_drop(ObjectId(3), 100);
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("duplicate typed OCLT rows must be rejected"),
        };
        assert!(error.to_string().contains("duplicate"), "{error}");
        assert_eq!(
            receiving.supply_drop_zones.peek_next_drop(ObjectId(3)),
            Some(100)
        );
    }

    #[test]
    fn oclt_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::SupplyDropZones(sample_supply_drop());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag OCLT payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
