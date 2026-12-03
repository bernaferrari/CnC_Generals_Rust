//! Persist AutoDeposit schedule + capture bonus (C++ AutoDepositUpdate).
//!
//! C++ `AutoDepositUpdate::xfer` v2 (`AutoDepositUpdate.cpp:235-256`) writes
//! `m_depositOnFrame`, `m_awardInitialCaptureBonus`, and `m_initialized`.
//! Load must not re-award InitialCaptureBonus. Live host keeps those clocks on
//! `HostOilDerrickRegistry` / `HostBlackMarketRegistry`, which
//! `GameLogic::reset` clears and snapshot never rebound — a captured derrick
//! re-armed the 12s clock and could pay $1000 again; Black Markets restarted
//! the 2s cash clock.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText;
use crate::game_logic::{GameLogic, HostBlackMarketRegistry, HostOilDerrickRegistry, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

const ADPS_MAGIC: &[u8; 4] = b"ADPS";
const ADPS_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AutoDepositPersistPayload {
    oil_derricks: HostOilDerrickRegistry,
    black_markets: HostBlackMarketRegistry,
}

impl AutoDepositPersistPayload {
    fn is_empty(&self) -> bool {
        self.oil_derricks.next_deposit_keys().is_empty()
            && self.oil_derricks.deposits() == 0
            && self.oil_derricks.capture_bonuses() == 0
            && self.black_markets.next_deposit_keys().is_empty()
            && self.black_markets.deposits() == 0
    }
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.is_empty() {
        return Ok(None);
    }
    let typed = AutoDepositRecordSnapshot {
        oil_derricks: payload.oil_derricks.into_save_record(),
        black_markets: payload.black_markets.into_save_record(),
    };
    validate_typed_payload(&typed)?;
    Ok(Some(super::LifecycleRecordSnapshot::auto_deposits(
        ADPS_VERSION,
        typed,
    )))
}

pub(super) fn apply(
    records: &LifecycleRecords<'_>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    // Fail-closed: a reused GameLogic must not keep pre-load deposit clocks.
    game_logic.oil_derricks.clear();
    game_logic.black_markets.clear();
    let Some(record) = records.get(ADPS_MAGIC) else {
        return Ok(());
    };
    if record.version() != ADPS_VERSION {
        return Err(corrupted("invalid typed auto-deposit version"));
    }
    let Some(LifecycleRecordPayload::AutoDeposits(row)) = record.typed_payload() else {
        return Err(corrupted("invalid typed auto-deposit representation"));
    };
    validate_typed_payload(row)?;
    game_logic.oil_derricks = HostOilDerrickRegistry::from_save_record(&row.oil_derricks);
    game_logic.black_markets = HostBlackMarketRegistry::from_save_record(&row.black_markets);
    Ok(())
}

/// Schema-93 typed AutoDeposit continuation. HashMap/HashSet iteration,
/// positional bincode framing, and f32 representation are not wire state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoDepositRecordSnapshot {
    pub oil_derricks: OilDerrickRegistrySnapshot,
    pub black_markets: BlackMarketRegistrySnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OilDerrickRegistrySnapshot {
    pub deposits: u32,
    pub cash_total: u32,
    pub supply_lines_boost_cash_total: u32,
    pub capture_bonuses: u32,
    pub capture_bonus_cash_total: u32,
    pub floating_texts: Vec<AutoDepositFloatingTextSnapshot>,
    pub floating_texts_total: u32,
    pub floating_texts_suppressed: u32,
    pub geometry_scatter_applications: u32,
    pub next_deposit_frame: Vec<(ObjectId, u32)>,
    pub capture_bonus_awarded: Vec<ObjectId>,
    pub last_non_neutral_owner: Vec<(ObjectId, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BlackMarketRegistrySnapshot {
    pub deposits: u32,
    pub cash_total: u32,
    pub floating_texts: Vec<AutoDepositFloatingTextSnapshot>,
    pub floating_texts_total: u32,
    pub floating_texts_suppressed: u32,
    pub geometry_scatter_applications: u32,
    pub next_deposit_frame: Vec<(ObjectId, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoDepositFloatingTextSnapshot {
    pub text: String,
    pub text_key: String,
    pub position_bits: [u32; 3],
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub source_id: ObjectId,
    pub is_capture_bonus: bool,
}

pub(crate) fn validate_typed_payload(row: &AutoDepositRecordSnapshot) -> SaveLoadResult<()> {
    for text in row
        .oil_derricks
        .floating_texts
        .iter()
        .chain(row.black_markets.floating_texts.iter())
    {
        if text.source_id.0 == 0
            || text
                .position_bits
                .iter()
                .any(|bits| !f32::from_bits(*bits).is_finite())
        {
            return Err(corrupted("invalid floating-text row"));
        }
    }
    for (label, rows) in [
        ("oil next-deposit", &row.oil_derricks.next_deposit_frame),
        ("oil owner", &row.oil_derricks.last_non_neutral_owner),
        ("market next-deposit", &row.black_markets.next_deposit_frame),
    ] {
        let mut seen = std::collections::HashSet::new();
        for (id, _) in rows {
            if id.0 == 0 || !seen.insert(*id) {
                return Err(corrupted(format!("invalid or duplicate {label} row")));
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for id in &row.oil_derricks.capture_bonus_awarded {
        if id.0 == 0 || !seen.insert(*id) {
            return Err(corrupted("invalid or duplicate capture-bonus row"));
        }
    }
    Ok(())
}

impl From<HostAutoDepositFloatingText> for AutoDepositFloatingTextSnapshot {
    fn from(row: HostAutoDepositFloatingText) -> Self {
        text_to_typed(row)
    }
}

fn text_to_typed(row: HostAutoDepositFloatingText) -> AutoDepositFloatingTextSnapshot {
    AutoDepositFloatingTextSnapshot {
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
        source_id: row.source_id,
        is_capture_bonus: row.is_capture_bonus,
    }
}

impl From<&AutoDepositFloatingTextSnapshot> for HostAutoDepositFloatingText {
    fn from(row: &AutoDepositFloatingTextSnapshot) -> Self {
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
            source_id: row.source_id,
            is_capture_bonus: row.is_capture_bonus,
        }
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("auto-deposit lifecycle record: {error}"))
}

fn capture(game_logic: &GameLogic) -> AutoDepositPersistPayload {
    AutoDepositPersistPayload {
        oil_derricks: game_logic.oil_derricks.clone(),
        black_markets: game_logic.black_markets.clone(),
    }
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
        source.oil_derricks.set_next_deposit(derrick, 3570);
        assert_eq!(source.oil_derricks.try_capture_bonus(derrick, 1000), 1000);
        source.oil_derricks.note_non_neutral_gain(derrick, 1);
        source.black_markets.set_next_deposit(market, 48);

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(ADPS_MAGIC)
                .is_some(),
            "ADPS suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.oil_derricks.set_next_deposit(ObjectId(99), 1);
        restored.black_markets.set_next_deposit(ObjectId(98), 1);
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        assert_eq!(restored.oil_derricks.peek_next_deposit(derrick), Some(3570));
        assert!(
            restored.oil_derricks.has_capture_bonus_awarded(derrick),
            "m_awardInitialCaptureBonus must stay spent"
        );
        assert_eq!(
            restored.oil_derricks.try_capture_bonus(derrick, 1000),
            0,
            "load must not re-award InitialCaptureBonus"
        );
        assert_eq!(restored.black_markets.peek_next_deposit(market), Some(48));
        assert_eq!(restored.oil_derricks.peek_next_deposit(ObjectId(99)), None);
        assert_eq!(restored.black_markets.peek_next_deposit(ObjectId(98)), None);
    }

    #[test]
    fn absent_suffix_clears_stale_autodeposit_schedules() {
        let mut logic = GameLogic::new();
        logic.oil_derricks.set_next_deposit(ObjectId(3), 12);
        logic.black_markets.set_next_deposit(ObjectId(4), 6);
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert!(logic.oil_derricks.peek_next_deposit(ObjectId(3)).is_none());
        assert!(logic.black_markets.peek_next_deposit(ObjectId(4)).is_none());
    }
}

#[cfg(test)]
mod typed_record_tests {
    use super::*;

    fn typed() -> AutoDepositRecordSnapshot {
        AutoDepositRecordSnapshot {
            oil_derricks: OilDerrickRegistrySnapshot {
                deposits: 2,
                cash_total: 400,
                next_deposit_frame: vec![(ObjectId(11), 3600)],
                capture_bonus_awarded: vec![ObjectId(11)],
                last_non_neutral_owner: vec![(ObjectId(11), 1)],
                floating_texts: vec![AutoDepositFloatingTextSnapshot {
                    text: "+$200".into(),
                    text_key: "GUI:AddCash".into(),
                    position_bits: [1.5f32.to_bits(), (-2.25f32).to_bits(), 4.0f32.to_bits()],
                    color_rgba: (1, 2, 3, 230),
                    amount: 200,
                    spawn_frame: 77,
                    source_id: ObjectId(11),
                    is_capture_bonus: false,
                }],
                ..Default::default()
            },
            black_markets: BlackMarketRegistrySnapshot {
                deposits: 1,
                cash_total: 20,
                next_deposit_frame: vec![(ObjectId(22), 60)],
                ..Default::default()
            },
        }
    }

    #[test]
    fn typed_registries_preserve_timers_and_float_bits() {
        let typed = typed();
        assert_eq!(
            HostOilDerrickRegistry::from_save_record(&typed.oil_derricks).into_save_record(),
            typed.oil_derricks
        );
        assert_eq!(
            HostBlackMarketRegistry::from_save_record(&typed.black_markets).into_save_record(),
            typed.black_markets
        );
    }

    #[test]
    fn duplicate_and_nonfinite_rows_are_rejected() {
        let typed = typed();
        let mut duplicate = typed.clone();
        duplicate
            .oil_derricks
            .next_deposit_frame
            .push((ObjectId(11), 99));
        assert!(validate_typed_payload(&duplicate).is_err());
        let mut malformed = typed;
        malformed.oil_derricks.floating_texts[0].position_bits[1] = f32::INFINITY.to_bits();
        assert!(validate_typed_payload(&malformed).is_err());
    }
}
