//! Persist AutoDeposit schedule + capture bonus (C++ AutoDepositUpdate).
//!
//! C++ `AutoDepositUpdate::xfer` v2 (`AutoDepositUpdate.cpp:235-256`) writes
//! `m_depositOnFrame`, `m_awardInitialCaptureBonus`, and `m_initialized`.
//! Load must not re-award InitialCaptureBonus. Live host keeps those clocks on
//! `HostOilDerrickRegistry` / `HostBlackMarketRegistry`, which
//! `GameLogic::reset` clears and snapshot never rebound — a captured derrick
//! re-armed the 12s clock and could pay $1000 again; Black Markets restarted
//! the 2s cash clock.
//!
//! Append a tagged suffix after the historical v9 contain/producer payload so
//! older decoders ignore the extra bytes. No WorldSnapshot version bump.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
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
    Ok(Some(super::LifecycleRecordSnapshot::auto_deposits(ADPS_VERSION, typed)))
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
    let payload: AutoDepositPersistPayload = match record.typed_payload() {
        Some(LifecycleRecordPayload::AutoDeposits(row)) => {
            if record.version() != ADPS_VERSION {
                return Err(corrupted("invalid typed auto-deposit version"));
            }
            let encoded = encode_typed_payload(row)?;
            let (payload, used): (AutoDepositPersistPayload, usize) =
                bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
                    .map_err(corrupted)?;
            if used != encoded.len() {
                return Err(corrupted("trailing payload or duplicate frame"));
            }
            payload
        }
        Some(_) => return Err(corrupted("invalid typed auto-deposit representation")),
        None => record.decode(ADPS_VERSION)?,
    };
    game_logic.oil_derricks = payload.oil_derricks;
    game_logic.black_markets = payload.black_markets;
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

#[derive(Serialize, Deserialize)]
struct LegacyAutoDepositPayload {
    oil_derricks: LegacyOilDerrickRegistry,
    black_markets: LegacyBlackMarketRegistry,
}
#[derive(Serialize, Deserialize, Default)]
struct LegacyOilDerrickRegistry {
    deposits: u32,
    cash_total: u32,
    supply_lines_boost_cash_total: u32,
    capture_bonuses: u32,
    capture_bonus_cash_total: u32,
    floating_texts: Vec<LegacyAutoDepositFloatingText>,
    floating_texts_total: u32,
    floating_texts_suppressed: u32,
    geometry_scatter_applications: u32,
    next_deposit_frame: std::collections::BTreeMap<ObjectId, u32>,
    capture_bonus_awarded: std::collections::BTreeSet<ObjectId>,
    last_non_neutral_owner: std::collections::BTreeMap<ObjectId, u32>,
}
#[derive(Serialize, Deserialize, Default)]
struct LegacyBlackMarketRegistry {
    deposits: u32,
    cash_total: u32,
    floating_texts: Vec<LegacyAutoDepositFloatingText>,
    floating_texts_total: u32,
    floating_texts_suppressed: u32,
    geometry_scatter_applications: u32,
    next_deposit_frame: std::collections::BTreeMap<ObjectId, u32>,
}
type LegacyAutoDepositFloatingText = crate::game_logic::host_oil_derrick::HostAutoDepositFloatingText;

pub(crate) fn encode_typed_payload(row: &AutoDepositRecordSnapshot) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(row)?;
    let legacy = typed_to_legacy(row);
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

pub(crate) fn decode_legacy_payload(bytes: &[u8]) -> SaveLoadResult<AutoDepositRecordSnapshot> {
    let (legacy, used): (LegacyAutoDepositPayload, usize) =
        bincode::serde::decode_from_slice(bytes, bincode::config::legacy()).map_err(corrupted)?;
    if used != bytes.len() {
        return Err(corrupted("trailing payload or duplicate frame"));
    }
    let row = legacy_to_typed(legacy);
    validate_typed_payload(&row)?;
    Ok(row)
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

fn legacy_to_typed(legacy: LegacyAutoDepositPayload) -> AutoDepositRecordSnapshot {
    AutoDepositRecordSnapshot {
        oil_derricks: OilDerrickRegistrySnapshot {
            deposits: legacy.oil_derricks.deposits,
            cash_total: legacy.oil_derricks.cash_total,
            supply_lines_boost_cash_total: legacy.oil_derricks.supply_lines_boost_cash_total,
            capture_bonuses: legacy.oil_derricks.capture_bonuses,
            capture_bonus_cash_total: legacy.oil_derricks.capture_bonus_cash_total,
            floating_texts: legacy.oil_derricks.floating_texts.into_iter().map(text_to_typed).collect(),
            floating_texts_total: legacy.oil_derricks.floating_texts_total,
            floating_texts_suppressed: legacy.oil_derricks.floating_texts_suppressed,
            geometry_scatter_applications: legacy.oil_derricks.geometry_scatter_applications,
            next_deposit_frame: legacy.oil_derricks.next_deposit_frame.into_iter().collect(),
            capture_bonus_awarded: legacy.oil_derricks.capture_bonus_awarded.into_iter().collect(),
            last_non_neutral_owner: legacy.oil_derricks.last_non_neutral_owner.into_iter().collect(),
        },
        black_markets: BlackMarketRegistrySnapshot {
            deposits: legacy.black_markets.deposits,
            cash_total: legacy.black_markets.cash_total,
            floating_texts: legacy.black_markets.floating_texts.into_iter().map(text_to_typed).collect(),
            floating_texts_total: legacy.black_markets.floating_texts_total,
            floating_texts_suppressed: legacy.black_markets.floating_texts_suppressed,
            geometry_scatter_applications: legacy.black_markets.geometry_scatter_applications,
            next_deposit_frame: legacy.black_markets.next_deposit_frame.into_iter().collect(),
        },
    }
}

fn typed_to_legacy(row: &AutoDepositRecordSnapshot) -> LegacyAutoDepositPayload {
    LegacyAutoDepositPayload {
        oil_derricks: LegacyOilDerrickRegistry {
            deposits: row.oil_derricks.deposits,
            cash_total: row.oil_derricks.cash_total,
            supply_lines_boost_cash_total: row.oil_derricks.supply_lines_boost_cash_total,
            capture_bonuses: row.oil_derricks.capture_bonuses,
            capture_bonus_cash_total: row.oil_derricks.capture_bonus_cash_total,
            floating_texts: row.oil_derricks.floating_texts.iter().map(text_to_legacy).collect(),
            floating_texts_total: row.oil_derricks.floating_texts_total,
            floating_texts_suppressed: row.oil_derricks.floating_texts_suppressed,
            geometry_scatter_applications: row.oil_derricks.geometry_scatter_applications,
            next_deposit_frame: row.oil_derricks.next_deposit_frame.iter().copied().collect(),
            capture_bonus_awarded: row.oil_derricks.capture_bonus_awarded.iter().copied().collect(),
            last_non_neutral_owner: row.oil_derricks.last_non_neutral_owner.iter().copied().collect(),
        },
        black_markets: LegacyBlackMarketRegistry {
            deposits: row.black_markets.deposits,
            cash_total: row.black_markets.cash_total,
            floating_texts: row.black_markets.floating_texts.iter().map(text_to_legacy).collect(),
            floating_texts_total: row.black_markets.floating_texts_total,
            floating_texts_suppressed: row.black_markets.floating_texts_suppressed,
            geometry_scatter_applications: row.black_markets.geometry_scatter_applications,
            next_deposit_frame: row.black_markets.next_deposit_frame.iter().copied().collect(),
        },
    }
}

impl From<LegacyAutoDepositFloatingText> for AutoDepositFloatingTextSnapshot {
    fn from(row: LegacyAutoDepositFloatingText) -> Self {
        text_to_typed(row)
    }
}

fn text_to_typed(row: LegacyAutoDepositFloatingText) -> AutoDepositFloatingTextSnapshot {
    AutoDepositFloatingTextSnapshot {
        text: row.text,
        text_key: row.text_key,
        position_bits: [row.position.x.to_bits(), row.position.y.to_bits(), row.position.z.to_bits()],
        color_rgba: row.color_rgba,
        amount: row.amount,
        spawn_frame: row.spawn_frame,
        source_id: row.source_id,
        is_capture_bonus: row.is_capture_bonus,
    }
}

fn text_to_legacy(row: &AutoDepositFloatingTextSnapshot) -> LegacyAutoDepositFloatingText {
    LegacyAutoDepositFloatingText {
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
    fn typed_payload_reencodes_exact_legacy_shape_and_ieee_bits() {
        let typed = typed();
        let encoded = encode_typed_payload(&typed).unwrap();
        assert_eq!(decode_legacy_payload(&encoded).unwrap(), typed);
        assert_eq!(encode_typed_payload(&typed).unwrap(), encoded);
    }

    #[test]
    fn trailing_duplicate_and_nonfinite_rows_reject_before_receiver_mutation() {
        let typed = typed();
        let mut encoded = encode_typed_payload(&typed).unwrap();
        encoded.push(0);
        assert!(decode_legacy_payload(&encoded).is_err());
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
