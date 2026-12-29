//! Persist AutoDeposit schedule + capture bonus (C++ AutoDepositUpdate).
//!
//! C++ `AutoDepositUpdate::xfer` v2 (`AutoDepositUpdate.cpp:235-256`) writes
//! `m_depositOnFrame`, `m_awardInitialCaptureBonus`, and `m_initialized`.
//! Load must not re-award InitialCaptureBonus. Live host keeps those clocks on
//! `HostOilDerrickRegistry` / `HostBlackMarketRegistry`, which
//! `GameLogic::reset` clears and snapshot never rebound — a captured derrick
//! re-armed the 12s clock and could pay $1000 again; Black Markets restarted
//! the 2s cash clock.

use crate::game_logic::{GameLogic, HostBlackMarketRegistry, HostOilDerrickRegistry};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AutoDepositRecordSnapshot {
    pub oil_derricks: HostOilDerrickRegistry,
    pub black_markets: HostBlackMarketRegistry,
}

impl AutoDepositRecordSnapshot {
    fn is_empty(&self) -> bool {
        !self.oil_derricks.has_scheduled_deposits()
            && self.oil_derricks.deposits() == 0
            && self.oil_derricks.capture_bonuses() == 0
            && !self.black_markets.has_scheduled_deposits()
            && self.black_markets.deposits() == 0
    }
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<AutoDepositRecordSnapshot>> {
    let typed = AutoDepositRecordSnapshot {
        oil_derricks: game_logic.economy.income.oil_derricks.clone(),
        black_markets: game_logic.economy.income.black_markets.clone(),
    };
    if typed.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&typed)?;
    Ok(Some(typed))
}

pub(super) fn apply(
    saved: Option<&AutoDepositRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep pre-load deposit clocks.
    game_logic.economy.income.oil_derricks.clear();
    game_logic.economy.income.black_markets.clear();
    let Some(row) = saved else {
        return Ok(());
    };
    validate_typed_payload(row)?;
    game_logic.economy.income.oil_derricks = row.oil_derricks.clone();
    game_logic.economy.income.black_markets = row.black_markets.clone();
    Ok(())
}

pub(crate) fn validate_typed_payload(row: &AutoDepositRecordSnapshot) -> SaveLoadResult<()> {
    row.oil_derricks
        .validate_save_state(&row.black_markets)
        .map_err(corrupted)?;
    row.black_markets.validate_save_state().map_err(corrupted)?;
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("auto-deposit lifecycle record: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;

    #[test]
    fn snapshot_round_trips_autodeposit_schedule_and_capture_bonus() {
        let mut source = GameLogic::new();
        let derrick = ObjectId(11);
        let market = ObjectId(22);
        source.economy.income.oil_derricks.set_next_deposit(derrick, 0);
        source.economy.income.oil_derricks.try_deposit(derrick, 0, 3570, 0, 0);
        assert_eq!(source.economy.income.oil_derricks.try_capture_bonus(derrick, 1000), 1000);
        source.economy.income.oil_derricks.note_non_neutral_gain(derrick, 1);
        source.economy.income.black_markets.set_next_deposit(market, 48);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.auto_deposits.is_some(),
            "auto_deposits continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored.economy.income.oil_derricks.set_next_deposit(ObjectId(99), 1);
        restored.economy.income.black_markets.set_next_deposit(ObjectId(98), 1);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(restored.economy.income.oil_derricks.peek_next_deposit(derrick), Some(3570));
        assert!(
            restored.economy.income.oil_derricks.has_capture_bonus_awarded(derrick),
            "m_awardInitialCaptureBonus must stay spent"
        );
        assert_eq!(
            restored.economy.income.oil_derricks.try_capture_bonus(derrick, 1000),
            0,
            "load must not re-award InitialCaptureBonus"
        );
        assert_eq!(restored.economy.income.black_markets.peek_next_deposit(market), Some(48));
        assert_eq!(restored.economy.income.oil_derricks.peek_next_deposit(ObjectId(99)), None);
        assert_eq!(restored.economy.income.black_markets.peek_next_deposit(ObjectId(98)), None);
    }

    #[test]
    fn absent_suffix_clears_stale_autodeposit_schedules() {
        let mut logic = GameLogic::new();
        logic.economy.income.oil_derricks.set_next_deposit(ObjectId(3), 12);
        logic.economy.income.black_markets.set_next_deposit(ObjectId(4), 6);
        apply(None, &mut logic).expect("apply");
        assert!(logic.economy.income.oil_derricks.peek_next_deposit(ObjectId(3)).is_none());
        assert!(logic.economy.income.black_markets.peek_next_deposit(ObjectId(4)).is_none());
    }
}

#[cfg(test)]
mod typed_record_tests {
    use super::*;
    use crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText;
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    fn typed() -> AutoDepositRecordSnapshot {
        let mut oil_derricks = HostOilDerrickRegistry::new();
        oil_derricks.deposits = 2;
        oil_derricks.cash_total = 400;
        oil_derricks.set_next_deposit(ObjectId(11), 0);
        oil_derricks.try_deposit(ObjectId(11), 0, 3600, 0, 0);
        assert_eq!(oil_derricks.try_capture_bonus(ObjectId(11), 1000), 1000);
        oil_derricks.note_non_neutral_gain(ObjectId(11), 1);
        oil_derricks.floating_texts.push(HostAutoDepositFloatingText {
            text: "+$200".into(),
            text_key: "GUI:AddCash".into(),
            position: Vec3::new(1.5, -2.25, 4.0),
            color_rgba: (1, 2, 3, 230),
            amount: 200,
            spawn_frame: 77,
            source_id: ObjectId(11),
            is_capture_bonus: false,
        });
        let mut black_markets = HostBlackMarketRegistry::new();
        black_markets.deposits = 1;
        black_markets.cash_total = 20;
        black_markets.set_next_deposit(ObjectId(22), 60);
        AutoDepositRecordSnapshot {
            oil_derricks,
            black_markets,
        }
    }

    #[test]
    fn typed_registries_preserve_timers_and_float_bits() {
        let typed = typed();
        let bytes = generals_save::codec::encode(&typed).unwrap();
        let decoded: AutoDepositRecordSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(decoded, typed);
    }

    #[test]
    fn zero_id_and_nonfinite_rows_are_rejected() {
        let mut zero = typed();
        zero.oil_derricks.set_next_deposit(ObjectId(0), 99);
        assert!(validate_typed_payload(&zero).is_err());
        let mut malformed = typed();
        malformed.oil_derricks.floating_texts[0].position.y = f32::INFINITY;
        assert!(validate_typed_payload(&malformed).is_err());
    }
}
