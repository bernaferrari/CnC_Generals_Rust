//! Persist the money/salvage crate pickup registry. Object lifecycle Xfer
//! carries authored DeletionUpdate state independently (DeletionUpdate.cpp:101–114).
//!
//! Schema 87 stores the registry as typed state. Positional HashMap iteration
//! order was never semantic; the migration boundary canonicalizes crate rows by
//! ObjectId while all finite f32 values retain exact IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::GameLogic;
use crate::game_logic::host_money_crate::HostMoneyCrateRegistry;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::money_crate::MoneyCrateRegistrySnapshot;
use glam::Vec3;
use std::collections::HashSet;

const MCRT_MAGIC: &[u8; 4] = b"MCRT";
const MCRT_VERSION: u32 = 2;

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = game_logic.host_money_crates.snapshot();
    if payload.crates.is_empty() && payload.pickups == 0 {
        return Ok(None);
    }
    validate_typed_payload(&payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::money_crates(
        MCRT_VERSION,
        payload,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(record) = records.get(MCRT_MAGIC) else {
        game_logic.host_money_crates.clear();
        return Ok(());
    };
    if record.version() != MCRT_VERSION {
        return Err(corrupted(format!(
            "unknown MCRT record version {}",
            record.version()
        )));
    }
    let Some(LifecycleRecordPayload::MoneyCrates(payload)) = record.typed_payload() else {
        return Err(corrupted("invalid typed money-crate representation"));
    };
    validate_typed_payload(payload)?;
    game_logic.host_money_crates = HostMoneyCrateRegistry::from_snapshot(payload);
    Ok(())
}

fn vec3_from_bits(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

pub(super) fn validate_typed_payload(payload: &MoneyCrateRegistrySnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.crates.len());
    for entry in &payload.crates {
        let range = f32::from_bits(entry.veterancy_effect_range_bits);
        if entry.object_id.0 == 0
            || !seen.insert(entry.object_id)
            || !range.is_finite()
            || range < 0.0
        {
            return Err(corrupted("invalid or duplicate money-crate row"));
        }
    }
    if payload.money_pickup_animation_history.len() > 32 || payload.money_floating_texts.len() > 32
    {
        return Err(corrupted(
            "money-crate diagnostic history exceeds owner bound",
        ));
    }
    for anim in &payload.money_pickup_animation_history {
        if !vec3_from_bits(anim.position_bits).is_finite()
            || !f32::from_bits(anim.display_time_seconds_bits).is_finite()
            || !f32::from_bits(anim.z_rise_per_second_bits).is_finite()
            || anim.crate_id.0 == 0
            || anim.picker_id.0 == 0
        {
            return Err(corrupted("invalid money pickup animation history"));
        }
    }
    for text in &payload.money_floating_texts {
        if !vec3_from_bits(text.position_bits).is_finite()
            || text.crate_id.0 == 0
            || text.picker_id.0 == 0
        {
            return Err(corrupted("invalid money floating-text history"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("money-crate continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use generals_sim::money_crate::{
        MoneyCrateEntrySnapshot, MoneyFloatingTextSnapshot, MoneyPickUpAnimSnapshot,
    };

    fn sample_payload() -> MoneyCrateRegistrySnapshot {
        MoneyCrateRegistrySnapshot {
            crates: vec![MoneyCrateEntrySnapshot {
                object_id: ObjectId(42),
                money_provided: 250,
                building_pickup: true,
                supply_lines_boost: 25,
                building_pickup_residual_paid: false,
                is_salvage: false,
                is_veterancy: true,
                veterancy_effect_range_bits: 12.5f32.to_bits(),
                veterancy_levels: 1,
                is_unit_crate: false,
                unit_crate_type: String::new(),
                unit_crate_count: 0,
                is_heal_crate: false,
                is_shroud_crate: false,
                human_only: true,
                forbid_owner_player: false,
                required_kind_of: 3,
                forbidden_kind_of: 4,
            }],
            pickups: 2,
            cash_total: 500,
            unit_pickups: 1,
            building_pickups: 1,
            supply_lines_boost_cash_total: 25,
            money_pickup_animation_history: vec![MoneyPickUpAnimSnapshot {
                template: "MoneyPickUp".into(),
                position_bits: [1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()],
                display_time_seconds_bits: 4.0f32.to_bits(),
                z_rise_per_second_bits: 15.0f32.to_bits(),
                fades: true,
                spawn_frame: 9,
                crate_id: ObjectId(42),
                picker_id: ObjectId(7),
            }],
            money_pickup_animation_history_total: 1,
            money_floating_texts: vec![MoneyFloatingTextSnapshot {
                text: "+$250".into(),
                text_key: "GUI:AddCash".into(),
                position_bits: [4.0f32.to_bits(), 5.0f32.to_bits(), 6.0f32.to_bits()],
                color_rgba: (0, 255, 0, 255),
                amount: 250,
                spawn_frame: 9,
                crate_id: ObjectId(42),
                picker_id: ObjectId(7),
            }],
            money_floating_texts_total: 1,
            above_terrain_unit_rejects: 1,
            forbidden_kindof_rejects: 1,
        }
    }

    #[test]
    fn receiving_registry_preserves_typed_pickup_history() {
        let payload = sample_payload();
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.money_crates = Some(
            super::super::LifecycleRecordSnapshot::money_crates(MCRT_VERSION, payload.clone()),
        );
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        let mut game = GameLogic::new();
        apply(&records, &mut game).unwrap();
        assert_eq!(game.host_money_crates.snapshot(), payload);
    }

    #[test]
    fn duplicate_zero_or_nonfinite_rows_are_rejected() {
        let mut payload = sample_payload();
        payload.crates.push(payload.crates[0].clone());
        assert!(validate_typed_payload(&payload).is_err());
        payload.crates[1].object_id = ObjectId(0);
        assert!(validate_typed_payload(&payload).is_err());
        let mut bad = sample_payload();
        bad.crates[0].veterancy_effect_range_bits = f32::NAN.to_bits();
        assert!(validate_typed_payload(&bad).is_err());
    }

    #[test]
    fn snapshot_round_trips_money_crate_pickup() {
        let mut source = GameLogic::new();
        let money_id = ObjectId(42);
        let salvage_id = ObjectId(43);
        source
            .host_money_crates
            .register_supply_drop_crate(money_id);
        source
            .host_money_crates
            .register_salvage_crate(salvage_id, 50);
        source.host_money_crates.pickups = 2;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(MCRT_MAGIC)
                .is_some(),
            "Money crate state must be captured as a typed lifecycle record"
        );

        let mut restored = GameLogic::new();
        restored
            .host_money_crates
            .register_supply_drop_crate(ObjectId(99));
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let reg = restored.host_money_crates();
        assert_eq!(reg.crate_count(), 2);
        assert_eq!(reg.pickups, 2);
        let mut ids = reg.ids();
        ids.sort_by_key(|id| id.0);
        assert_eq!(ids, vec![money_id, salvage_id]);
        assert!(reg.get(money_id).expect("money crate").building_pickup);
        assert_eq!(
            reg.get(salvage_id).expect("salvage crate").money_provided,
            50
        );
    }

    #[test]
    fn absent_suffix_clears_stale_crates() {
        let mut logic = GameLogic::new();
        logic
            .host_money_crates
            .register_supply_drop_crate(ObjectId(7));
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert_eq!(logic.host_money_crates.crate_count(), 0);
    }

    #[test]
    fn malformed_typed_mcrt_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.crates.push(payload.crates[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.money_crates =
            Some(crate::save_load::snapshot::LifecycleRecordSnapshot::money_crates(2, payload));
        assert!(LifecycleRecords::from_typed(&snapshot.lifecycle_records).is_err());
    }

    #[test]
    fn mcrt_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot
            .lifecycle_records
            .combat_projectile
            .as_mut()
            .unwrap()
            .payload = LifecycleRecordPayload::MoneyCrates(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag MCRT payload must be rejected"),
        };
        assert!(
            error
                .to_string()
                .contains("semantic payload on the wrong record"),
            "{error}"
        );
    }
}
