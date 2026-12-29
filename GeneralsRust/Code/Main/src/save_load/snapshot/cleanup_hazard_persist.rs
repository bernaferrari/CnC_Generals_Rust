//! Persist live CleanupHazard area orders.
//!
//! C++ `CleanupHazardUpdate::xfer` v1 (`CleanupHazardUpdate.cpp:309-341`)
//! writes UpdateModule base plus `m_bestTargetID`, `m_inRange`,
//! `m_nextScanFrames`, `m_nextShotAvailableInFrames`, `m_pos`, `m_moveRange`.
//! Live stores the order on `GameLogic.cleanup_areas` as `HostCleanupAreaOrder`.
//! The snapshot records these orders as typed rows.

use crate::game_logic::host_cleanup_area::HostCleanupAreaOrder;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};

pub type CleanupHazardRecordSnapshot = HostCleanupAreaOrder;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<Vec<CleanupHazardRecordSnapshot>>> {
    let orders = game_logic.special_ops.tactical_powers.cleanup_areas.orders().to_vec();
    if orders.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&orders)?;
    Ok(Some(orders))
}

pub(super) fn apply(rows: Option<&[CleanupHazardRecordSnapshot]>, game_logic: &mut GameLogic) {
    game_logic
        .special_ops.tactical_powers.cleanup_areas
        .restore_orders(rows.unwrap_or_default().to_vec());
}

pub(super) fn validate_typed_payload(orders: &[CleanupHazardRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(orders.len());
    for order in orders {
        if order.caster_id.0 == 0 || !seen.insert(order.caster_id) {
            return Err(corrupted("invalid or duplicate caster Object"));
        }
        if !order.location.is_finite() {
            return Err(corrupted("nonfinite cleanup location"));
        }
        if !order.move_range.is_finite() || order.move_range < 0.0 {
            return Err(corrupted("invalid cleanup move range"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("cleanup-hazard continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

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
        source.special_ops.tactical_powers.cleanup_areas.set_cleanup_area_parameters(order());
        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.cleanup_hazard.is_some()
        );
        let mut restored = GameLogic::new();
        restored
            .special_ops.tactical_powers.cleanup_areas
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
        let orders = restored.special_ops.tactical_powers.cleanup_areas.orders();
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
        logic.special_ops.tactical_powers.cleanup_areas.set_cleanup_area_parameters(order());
        apply(None, &mut logic);
        assert!(logic.special_ops.tactical_powers.cleanup_areas.orders().is_empty());
    }

    #[test]
    fn typed_cleanup_hazard_payload_round_trips_exactly() {
        let rows = vec![HostCleanupAreaOrder {
            caster_id: ObjectId(7),
            player_id: 1,
            location: Vec3::new(120.0, -0.0, 40.0),
            move_range: 300.0,
            next_shot_frame: 88,
        }];
        let encoded = generals_save::codec::encode(&rows).unwrap();
        let restored: Vec<CleanupHazardRecordSnapshot> =
            generals_save::codec::decode_exact(&encoded).unwrap();
        assert_eq!(restored, rows);
        assert_eq!(restored[0].location.y.to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn malformed_typed_cleanup_hazard_rejects_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.special_ops.tactical_powers.cleanup_areas.set_cleanup_area_parameters(order());
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let rows = snapshot.lifecycle_records.cleanup_hazard.as_mut().unwrap();
        rows.push(rows[0].clone());
        let mut receiving = GameLogic::new();
        receiving.timing.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate caster Object"),
            "{error}"
        );
        assert_eq!(receiving.timing.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }

}
