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

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_hacker_income::{
    HackerInternetPhase, HostHackerFloatingText, HostHackerIncomeRegistry, PendingHackerCommand,
};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const HKIN_MAGIC: &[u8; 4] = b"HKIN";
const HKIN_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HackerIncomePersistPayload {
    registry: HostHackerIncomeRegistry,
}

impl HackerIncomePersistPayload {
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
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return Ok(None);
    }
    let typed = HackerIncomeRecordSnapshot {
        registry: payload.registry.into_save_record(),
    };
    validate_typed_payload(&typed)?;
    Ok(Some(super::LifecycleRecordSnapshot::hacker_income(
        HKIN_VERSION,
        typed,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Validate the complete record before replacing the receiving registry.
    let Some(record) = records.get(HKIN_MAGIC) else {
        game_logic.hacker_income.clear();
        return Ok(());
    };
    if record.version() != HKIN_VERSION {
        return Err(corrupted("invalid typed hacker-income version"));
    }
    let Some(LifecycleRecordPayload::HackerIncome(row)) = record.typed_payload() else {
        return Err(corrupted("invalid typed hacker-income representation"));
    };
    validate_typed_payload(row)?;
    game_logic.hacker_income = HostHackerIncomeRegistry::from_save_record(&row.registry);
    Ok(())
}

/// Typed hacker-income timers, pending commands, and floating text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HackerIncomeRecordSnapshot {
    pub registry: HackerIncomeRegistrySnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HackerIncomeRegistrySnapshot {
    pub deposits: u32,
    pub cash_total: u32,
    pub internet_center_deposits: u32,
    pub field_starts: u32,
    pub internet_center_auto_starts: u32,
    pub floating_texts: Vec<HackerFloatingTextSnapshot>,
    pub floating_texts_total: u32,
    pub floating_texts_suppressed: u32,
    pub ic_scatter_applications: u32,
    pub active_hackers: Vec<ObjectId>,
    pub next_deposit_frame: Vec<(ObjectId, u32)>,
    pub pack_phase: Vec<(ObjectId, HackerInternetPhase)>,
    pub pack_until_frame: Vec<(ObjectId, u32)>,
    pub pending_command: Vec<(ObjectId, PendingHackerCommandSnapshot)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HackerFloatingTextSnapshot {
    pub text: String,
    pub text_key: String,
    pub position_bits: [u32; 3],
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub hacker_id: ObjectId,
    pub in_internet_center: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PendingHackerCommandSnapshot {
    MoveTo([u32; 3]),
    Attack(ObjectId),
    Stop,
    AiIdle,
}

pub(crate) fn validate_typed_payload(row: &HackerIncomeRecordSnapshot) -> SaveLoadResult<()> {
    let registry = &row.registry;
    for text in &registry.floating_texts {
        if text.hacker_id.0 == 0
            || text
                .position_bits
                .iter()
                .any(|bits| !f32::from_bits(*bits).is_finite())
        {
            return Err(corrupted("invalid hacker floating-text row"));
        }
    }
    validate_unique_ids("active hacker", registry.active_hackers.iter().copied())?;
    validate_unique_keys(
        "next-deposit",
        registry.next_deposit_frame.iter().map(|(id, _)| *id),
    )?;
    validate_unique_keys("pack-phase", registry.pack_phase.iter().map(|(id, _)| *id))?;
    validate_unique_keys(
        "pack-until",
        registry.pack_until_frame.iter().map(|(id, _)| *id),
    )?;
    validate_unique_keys(
        "pending-command",
        registry.pending_command.iter().map(|(id, _)| *id),
    )?;
    for (_, command) in &registry.pending_command {
        match command {
            PendingHackerCommandSnapshot::MoveTo(bits) => {
                if bits.iter().any(|bits| !f32::from_bits(*bits).is_finite()) {
                    return Err(corrupted("non-finite pending hacker move"));
                }
            }
            PendingHackerCommandSnapshot::Attack(id) if id.0 == 0 => {
                return Err(corrupted("invalid pending hacker attack target"));
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_unique_ids(label: &str, ids: impl Iterator<Item = ObjectId>) -> SaveLoadResult<()> {
    validate_unique_keys(label, ids)
}

fn validate_unique_keys(label: &str, ids: impl Iterator<Item = ObjectId>) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::new();
    for id in ids {
        if id.0 == 0 || !seen.insert(id) {
            return Err(corrupted(format!("invalid or duplicate {label} row")));
        }
    }
    Ok(())
}

impl From<HostHackerFloatingText> for HackerFloatingTextSnapshot {
    fn from(row: HostHackerFloatingText) -> Self {
        text_to_typed(row)
    }
}

fn text_to_typed(row: HostHackerFloatingText) -> HackerFloatingTextSnapshot {
    HackerFloatingTextSnapshot {
        text: row.text,
        text_key: row.text_key,
        position_bits: [
            row.position.x.to_bits(),
            row.position.y.to_bits(),
            row.position.z.to_bits(),
        ],
        color_rgba: row.color_rgba,
        amount: row.amount,
        spawn_frame: row.spawn_frame,
        hacker_id: row.hacker_id,
        in_internet_center: row.in_internet_center,
    }
}

impl From<&HackerFloatingTextSnapshot> for HostHackerFloatingText {
    fn from(row: &HackerFloatingTextSnapshot) -> Self {
        Self {
            text: row.text.clone(),
            text_key: row.text_key.clone(),
            position: glam::Vec3::new(
                f32::from_bits(row.position_bits[0]),
                f32::from_bits(row.position_bits[1]),
                f32::from_bits(row.position_bits[2]),
            ),
            color_rgba: row.color_rgba,
            amount: row.amount,
            spawn_frame: row.spawn_frame,
            hacker_id: row.hacker_id,
            in_internet_center: row.in_internet_center,
        }
    }
}

impl From<PendingHackerCommand> for PendingHackerCommandSnapshot {
    fn from(command: PendingHackerCommand) -> Self {
        command_to_typed(command)
    }
}

fn command_to_typed(command: PendingHackerCommand) -> PendingHackerCommandSnapshot {
    match command {
        PendingHackerCommand::MoveTo(position) => PendingHackerCommandSnapshot::MoveTo([
            position.x.to_bits(),
            position.y.to_bits(),
            position.z.to_bits(),
        ]),
        PendingHackerCommand::Attack(id) => PendingHackerCommandSnapshot::Attack(id),
        PendingHackerCommand::Stop => PendingHackerCommandSnapshot::Stop,
        PendingHackerCommand::AiIdle => PendingHackerCommandSnapshot::AiIdle,
    }
}

impl From<PendingHackerCommandSnapshot> for PendingHackerCommand {
    fn from(command: PendingHackerCommandSnapshot) -> Self {
        match command {
            PendingHackerCommandSnapshot::MoveTo(bits) => {
                PendingHackerCommand::MoveTo(glam::Vec3::new(
                    f32::from_bits(bits[0]),
                    f32::from_bits(bits[1]),
                    f32::from_bits(bits[2]),
                ))
            }
            PendingHackerCommandSnapshot::Attack(id) => PendingHackerCommand::Attack(id),
            PendingHackerCommandSnapshot::Stop => PendingHackerCommand::Stop,
            PendingHackerCommandSnapshot::AiIdle => PendingHackerCommand::AiIdle,
        }
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("hacker-income lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> HackerIncomePersistPayload {
    HackerIncomePersistPayload {
        registry: game_logic.hacker_income.clone(),
    }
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
            .hacker_income
            .start_hacking(unpacking, 100, 40, HACKER_CASH_INTERVAL_FRAMES);
        source
            .hacker_income
            .start_hacking(packing, 0, 0, HACKER_CASH_INTERVAL_FRAMES);
        assert!(source.hacker_income.finish_unpack_if_due(packing, 0));
        assert!(source.hacker_income.request_pack(
            packing,
            200,
            30,
            PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)),
        ));

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(HKIN_MAGIC)
                .is_some(),
            "HKIN suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored
            .hacker_income
            .start_hacking(ObjectId(99), 1, 10, 60);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(
            restored.hacker_income.pack_phase(unpacking),
            Some(HackerInternetPhase::Unpacking)
        );
        assert_eq!(restored.hacker_income.peek_pack_until(unpacking), Some(140));
        assert_eq!(
            restored.hacker_income.peek_next_deposit(unpacking),
            Some(201)
        );
        assert!(
            !restored.hacker_income.finish_unpack_if_due(unpacking, 139),
            "mid-unpack must continue"
        );
        assert!(restored.hacker_income.finish_unpack_if_due(unpacking, 140));

        assert_eq!(
            restored.hacker_income.pack_phase(packing),
            Some(HackerInternetPhase::Packing)
        );
        assert_eq!(
            restored.hacker_income.peek_pending_command(packing),
            Some(PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)))
        );
        assert!(
            restored
                .hacker_income
                .take_finished_pack(packing, 229)
                .is_none()
        );
        assert_eq!(
            restored.hacker_income.take_finished_pack(packing, 230),
            Some(PendingHackerCommand::MoveTo(Vec3::new(8.0, 0.0, 4.0)))
        );
        assert!(!restored.hacker_income.is_hacking(ObjectId(99)));
    }

    #[test]
    fn absent_record_clears_stale_hacker_income() {
        let mut logic = GameLogic::new();
        logic.hacker_income.start_hacking(ObjectId(3), 0, 10, 60);
        apply(&LifecycleRecords::default(), &mut logic).expect("apply");
        assert!(!logic.hacker_income.is_hacking(ObjectId(3)));
        assert!(logic.hacker_income.pack_phase(ObjectId(3)).is_none());
    }
}

#[cfg(test)]
mod derived_ai_idle_native_tests {
    use super::*;
    #[test]
    fn native_v2_round_trips_ai_idle_pack_and_rejects_v1_without_mutation() {
        use crate::game_logic::ObjectId;
        use crate::game_logic::host_hacker_income::PendingHackerCommand;
        let id = ObjectId(42);
        let mut source = GameLogic::new();
        source.hacker_income.start_hacking(id, 0, 0, 100);
        assert!(source.hacker_income.finish_unpack_if_due(id, 0));
        assert!(
            source
                .hacker_income
                .request_pack(id, 10, 30, PendingHackerCommand::AiIdle)
        );
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.hacker_income = capture_record(&source).unwrap();
        let mut restored = GameLogic::new();
        restored.hacker_income.start_hacking(id, 0, 0, 100);
        assert!(restored.hacker_income.finish_unpack_if_due(id, 0));
        assert!(
            restored
                .hacker_income
                .request_pack(id, 1, 30, PendingHackerCommand::Stop)
        );
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        apply(&records, &mut restored).unwrap();
        assert_eq!(
            restored.hacker_income.peek_pending_command(id),
            Some(PendingHackerCommand::AiIdle)
        );
        assert_eq!(restored.hacker_income.peek_pack_until(id), Some(40));
        snapshot
            .lifecycle_records
            .hacker_income
            .as_mut()
            .unwrap()
            .version = 1;
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        assert!(apply(&records, &mut restored).is_err());
        assert_eq!(
            restored.hacker_income.peek_pending_command(id),
            Some(PendingHackerCommand::AiIdle)
        );
        assert_eq!(restored.hacker_income.peek_pack_until(id), Some(40));
    }
}

#[cfg(test)]
mod typed_wire_tests {
    use super::*;

    fn sample() -> HackerIncomeRecordSnapshot {
        HackerIncomeRecordSnapshot {
            registry: HackerIncomeRegistrySnapshot {
                deposits: 2,
                cash_total: 10,
                field_starts: 1,
                floating_texts: vec![HackerFloatingTextSnapshot {
                    text: "+$5".into(),
                    text_key: "GUI:AddCash".into(),
                    position_bits: [
                        (-0.0f32).to_bits(),
                        20.0f32.to_bits(),
                        f32::MIN_POSITIVE.to_bits(),
                    ],
                    color_rgba: (0, 255, 0, 255),
                    amount: 5,
                    spawn_frame: 30,
                    hacker_id: ObjectId(7),
                    in_internet_center: false,
                }],
                floating_texts_total: 1,
                active_hackers: vec![ObjectId(7)],
                next_deposit_frame: vec![(ObjectId(7), 90)],
                pack_phase: vec![(ObjectId(7), HackerInternetPhase::Hacking)],
                pack_until_frame: vec![(ObjectId(7), 33)],
                pending_command: vec![(
                    ObjectId(7),
                    PendingHackerCommandSnapshot::MoveTo([
                        1.0f32.to_bits(),
                        2.0f32.to_bits(),
                        3.0f32.to_bits(),
                    ]),
                )],
                ..Default::default()
            },
        }
    }

    #[test]
    fn typed_registry_preserves_timers_commands_and_float_bits() {
        let typed = sample();
        assert_eq!(
            HostHackerIncomeRegistry::from_save_record(&typed.registry).into_save_record(),
            typed.registry
        );
    }

    #[test]
    fn malformed_rows_reject_duplicate_keys_zero_ids_and_nonfinite_floats() {
        let mut duplicate = sample();
        duplicate.registry.active_hackers.push(ObjectId(7));
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut zero = sample();
        zero.registry.next_deposit_frame[0].0 = ObjectId(0);
        assert!(validate_typed_payload(&zero).is_err());
        let mut nonfinite = sample();
        nonfinite.registry.floating_texts[0].position_bits[0] = f32::NAN.to_bits();
        assert!(validate_typed_payload(&nonfinite).is_err());
        let mut command = sample();
        command.registry.pending_command[0].1 =
            PendingHackerCommandSnapshot::MoveTo([f32::INFINITY.to_bits(), 0, 0]);
        assert!(validate_typed_payload(&command).is_err());
    }
}
