//! Persist HackInternet unpack/hack/pack + pending command.
//!
//! C++ `HackInternetAIUpdate::xfer` v1 (`HackInternetAIUpdate.cpp:187-201`)
//! writes the AIUpdateInterface state machine (UNPACKING / HACK_INTERNET /
//! PACKING + remaining frames) then `m_hasPendingCommand` +
//! `m_pendingCommand`. A Hacker mid-unpack or mid-hack cash cycle continues
//! after load; a pending move stored during pack is not dropped. Live
//! `HostHackerIncomeRegistry` was live-only — `GameLogic::reset` cleared it
//! and snapshot never rebound, so a field-hacking Hacker stopped (or
//! restarted unpack) and the cash interval reset (field 60f / IC 54f).

use crate::game_logic::host_hacker_income::HostHackerIncomeRegistry;
use crate::game_logic::GameLogic;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

/// Typed hacker-income timers, pending commands, and floating text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct HackerIncomeRecordSnapshot {
    pub registry: HostHackerIncomeRegistry,
}

impl HackerIncomeRecordSnapshot {
    fn is_empty(&self) -> bool {
        self.registry.deposits() == 0
            && self.registry.cash_total() == 0
            && self.registry.tracked_pack_ids().is_empty()
            && self.registry.next_deposit_keys().is_empty()
            && self.registry.field_starts == 0
            && self.registry.internet_center_auto_starts == 0
    }
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<HackerIncomeRecordSnapshot>> {
    let typed = HackerIncomeRecordSnapshot {
        registry: game_logic.economy.income.hacker_income.clone(),
    };
    if typed.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(&typed)?;
    Ok(Some(typed))
}

pub(super) fn apply(
    saved: Option<&HackerIncomeRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Validate the complete record before replacing the receiving registry.
    let Some(row) = saved else {
        game_logic.economy.income.hacker_income.clear();
        return Ok(());
    };
    validate_typed_payload(row)?;
    game_logic.economy.income.hacker_income = row.registry.clone();
    Ok(())
}

pub(crate) fn validate_typed_payload(row: &HackerIncomeRecordSnapshot) -> SaveLoadResult<()> {
    row.registry.validate_save_state().map_err(corrupted)
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("hacker-income lifecycle record: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;
    use crate::game_logic::host_hacker_income::{
        HACKER_CASH_INTERVAL_FRAMES, HackerInternetPhase, PendingHackerCommand,
    };
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_hacker_unpack_hack_and_pending_pack() {
        let mut source = GameLogic::new();
        let unpacking = ObjectId(4);
        let packing = ObjectId(5);
        source
            .economy.income.hacker_income
            .start_hacking(unpacking, 100, 40, HACKER_CASH_INTERVAL_FRAMES);
        source
            .economy.income.hacker_income
            .start_hacking(packing, 0, 0, HACKER_CASH_INTERVAL_FRAMES);
        assert!(source.economy.income.hacker_income.finish_unpack_if_due(packing, 0));
        assert!(source.economy.income.hacker_income.request_pack(
            packing,
            200,
            30,
            PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)),
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
        ));

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.hacker_income.is_some(),
            "hacker income continuation must be captured"
        );

        let mut restored = GameLogic::new();
        restored
            .economy.income.hacker_income
            .start_hacking(ObjectId(99), 1, 10, 60);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(
            restored.economy.income.hacker_income.pack_phase(unpacking),
            Some(HackerInternetPhase::Unpacking)
        );
        assert_eq!(restored.economy.income.hacker_income.peek_pack_until(unpacking), Some(140));
        assert_eq!(
            restored.economy.income.hacker_income.peek_next_deposit(unpacking),
            Some(201)
        );
        assert!(
            !restored.economy.income.hacker_income.finish_unpack_if_due(unpacking, 139),
            "mid-unpack must continue"
        );
        assert!(restored.economy.income.hacker_income.finish_unpack_if_due(unpacking, 140));

        assert_eq!(
            restored.economy.income.hacker_income.pack_phase(packing),
            Some(HackerInternetPhase::Packing)
        );
        assert_eq!(
            restored.economy.income.hacker_income.peek_pending_command(packing),
            Some(PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)))
        );
        assert!(
            restored
                .economy.income.hacker_income
                .take_finished_pack(packing, 229)
                .is_none()
        );
        assert_eq!(
            restored.economy.income.hacker_income.take_finished_pack(packing, 230),
            Some((
                PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)),
                crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
            ))
        );
        assert!(!restored.economy.income.hacker_income.is_hacking(ObjectId(99)));
    }

    #[test]
    fn absent_record_clears_stale_hacker_income() {
        let mut logic = GameLogic::new();
        logic.economy.income.hacker_income.start_hacking(ObjectId(3), 0, 10, 60);
        apply(None, &mut logic).expect("apply");
        assert!(!logic.economy.income.hacker_income.is_hacking(ObjectId(3)));
        assert!(logic.economy.income.hacker_income.pack_phase(ObjectId(3)).is_none());
    }
}

#[cfg(test)]
mod derived_ai_idle_native_tests {
    use super::*;
    #[test]
    fn restores_ai_idle_pack_and_its_deadline() {
        use crate::game_logic::ObjectId;
        use crate::game_logic::host_hacker_income::PendingHackerCommand;
        let id = ObjectId(42);
        let mut source = GameLogic::new();
        source.economy.income.hacker_income.start_hacking(id, 0, 0, 100);
        assert!(source.economy.income.hacker_income.finish_unpack_if_due(id, 0));
        assert!(
            source
                .economy.income.hacker_income
                .request_pack(id, 10, 30, PendingHackerCommand::AiIdle, crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_AI)
        );
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.hacker_income = capture_record(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.economy.income.hacker_income.start_hacking(id, 0, 0, 100);
        assert!(restored.economy.income.hacker_income.finish_unpack_if_due(id, 0));
        assert!(
            restored
                .economy.income.hacker_income
                .request_pack(id, 1, 30, PendingHackerCommand::Stop, crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER)
        );
        apply(snapshot.lifecycle_records.hacker_income.as_ref(), &mut restored).unwrap();
        assert_eq!(
            restored.economy.income.hacker_income.peek_pending_command(id),
            Some(PendingHackerCommand::AiIdle)
        );
        assert_eq!(restored.economy.income.hacker_income.peek_pack_until(id), Some(40));
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;
    use crate::game_logic::host_hacker_income::{HostHackerFloatingText, PendingHackerCommand};
    use crate::game_logic::ObjectId;
    use glam::Vec3;

    fn sample() -> HackerIncomeRecordSnapshot {
        let mut registry = HostHackerIncomeRegistry::new();
        registry.deposits = 2;
        registry.cash_total = 10;
        registry.start_hacking(ObjectId(7), 0, 0, 90);
        assert!(registry.finish_unpack_if_due(ObjectId(7), 0));
        assert!(registry.request_pack(
            ObjectId(7),
            3,
            30,
            PendingHackerCommand::MoveTo(Vec3::new(1.0, 2.0, 3.0)),
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
        ));
        registry.floating_texts.push(HostHackerFloatingText {
            text: "+$5".into(),
            text_key: "GUI:AddCash".into(),
            position: Vec3::new(-0.0, 20.0, f32::MIN_POSITIVE),
            color_rgba: (0, 255, 0, 255),
            amount: 5,
            spawn_frame: 30,
            hacker_id: ObjectId(7),
            in_internet_center: false,
        });
        registry.floating_texts_total = 1;
        HackerIncomeRecordSnapshot { registry }
    }

    #[test]
    fn typed_registry_preserves_timers_commands_and_float_bits() {
        let typed = sample();
        let bytes = generals_save::codec::encode(&typed).unwrap();
        let decoded: HackerIncomeRecordSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        assert_eq!(decoded, typed);
        assert_eq!(
            decoded.registry.floating_texts[0].position.x.to_bits(),
            (-0.0f32).to_bits()
        );
    }

    #[test]
    fn malformed_rows_reject_zero_ids_and_nonfinite_floats() {
        let mut zero = sample();
        zero.registry.start_hacking(ObjectId(0), 0, 0, 90);
        assert!(validate_typed_payload(&zero).is_err());
        let mut nonfinite = sample();
        nonfinite.registry.floating_texts[0].position.x = f32::NAN;
        assert!(validate_typed_payload(&nonfinite).is_err());
        let mut command = sample();
        command.registry.start_hacking(ObjectId(8), 0, 0, 90);
        assert!(command.registry.finish_unpack_if_due(ObjectId(8), 0));
        assert!(command.registry.request_pack(
            ObjectId(8),
            3,
            30,
            PendingHackerCommand::MoveTo(Vec3::new(f32::INFINITY, 0.0, 0.0)),
            crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER,
        ));
        assert!(validate_typed_payload(&command).is_err());
    }
}
