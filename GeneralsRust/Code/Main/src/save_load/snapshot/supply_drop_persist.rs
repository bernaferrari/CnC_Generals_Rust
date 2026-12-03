//! Persist OCLUpdate supply-drop timer (C++ OCLUpdate).
//!
//! C++ `OCLUpdate::xfer` v1 (`OCLUpdate.cpp:261-285`) writes
//! `m_nextCreationFrame`, `m_timerStartedFrame`, `m_isFactionNeutral`, and
//! `m_currentPlayerColor`. Live host stores the per-zone next-drop frame on
//! `HostSupplyDropZoneRegistry`. Schema 84 stores that registry as typed state.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::GameLogic;
use crate::game_logic::host_supply_drop_zone::HostSupplyDropZoneRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
pub use generals_sim::supply_drop_zone::{
    SupplyDropZoneNextDropSnapshot, SupplyDropZoneRegistrySnapshot,
};
use std::collections::HashSet;

const OCLT_MAGIC: &[u8; 4] = b"OCLT";
const OCLT_VERSION: u32 = 1;
const MAX_NEXT_DROPS: usize = (16 * 1024 * 1024 - 24) / 8;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.supply_drop_zones.snapshot();
    if payload.drops == 0
        && payload.flights_started == 0
        && payload.cash_total == 0
        && payload.supply_lines_boost_cash_total == 0
        && payload.next_drops.is_empty()
    {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::supply_drop_zones(
        OCLT_VERSION,
        payload,
    )))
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
    let Some(LifecycleRecordPayload::SupplyDropZones(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed supply-drop representation"));
    };
    validate_typed_payload(payload)?;
    game_logic.supply_drop_zones = HostSupplyDropZoneRegistry::from_snapshot(payload);
    Ok(())
}

pub(super) fn validate_typed_payload(
    payload: &SupplyDropZoneRegistrySnapshot,
) -> SaveLoadResult<()> {
    if payload.next_drops.len() > MAX_NEXT_DROPS {
        return Err(corrupted("OCLT row count exceeds save record bound"));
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
            "Supply-drop timers must be captured as typed records"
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
        assert!(
            restored
                .supply_drop_zones
                .peek_next_drop(ObjectId(99))
                .is_none()
        );
    }

    #[test]
    fn absent_suffix_clears_stale_supply_drop_timer() {
        let mut logic = GameLogic::new();
        logic.supply_drop_zones.set_next_drop(ObjectId(3), 100);
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert!(
            logic
                .supply_drop_zones
                .peek_next_drop(ObjectId(3))
                .is_none()
        );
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
