//! Persist the money/salvage crate pickup registry. Object lifecycle Xfer
//! carries authored DeletionUpdate state independently (DeletionUpdate.cpp:101–114).
//!
//! Schema 87 stores the registry as typed state. Positional HashMap iteration
//! order was never semantic; the migration boundary canonicalizes crate rows by
//! ObjectId while all finite f32 values retain exact IEEE bits.

use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::host_money_crate::HostMoneyCrateRegistry;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const MCRT_MAGIC: &[u8; 4] = b"MCRT";
const MCRT_VERSION: u32 = 2;

/// Schema-87 typed money/salvage crate registry state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MoneyCrateRegistrySnapshot {
    pub crates: Vec<MoneyCrateEntrySnapshot>,
    pub pickups: u32,
    pub cash_total: u32,
    pub unit_pickups: u32,
    pub building_pickups: u32,
    pub supply_lines_boost_cash_total: u32,
    pub money_pickup_animation_history: Vec<MoneyPickUpAnimSnapshot>,
    pub money_pickup_animation_history_total: u32,
    pub money_floating_texts: Vec<MoneyFloatingTextSnapshot>,
    pub money_floating_texts_total: u32,
    pub above_terrain_unit_rejects: u32,
    pub forbidden_kindof_rejects: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyCrateEntrySnapshot {
    pub object_id: ObjectId,
    pub money_provided: u32,
    pub building_pickup: bool,
    pub supply_lines_boost: u32,
    pub building_pickup_residual_paid: bool,
    pub is_salvage: bool,
    pub is_veterancy: bool,
    pub veterancy_effect_range_bits: u32,
    pub veterancy_levels: u8,
    pub is_unit_crate: bool,
    pub unit_crate_type: String,
    pub unit_crate_count: u32,
    pub is_heal_crate: bool,
    pub is_shroud_crate: bool,
    pub human_only: bool,
    pub forbid_owner_player: bool,
    pub required_kind_of: u128,
    pub forbidden_kind_of: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyPickUpAnimSnapshot {
    pub template: String,
    pub position_bits: [u32; 3],
    pub display_time_seconds_bits: u32,
    pub z_rise_per_second_bits: u32,
    pub fades: bool,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoneyFloatingTextSnapshot {
    pub text: String,
    pub text_key: String,
    pub position_bits: [u32; 3],
    pub color_rgba: (u8, u8, u8, u8),
    pub amount: u32,
    pub spawn_frame: u32,
    pub crate_id: ObjectId,
    pub picker_id: ObjectId,
}

// Exact bincode wire mirrors of the runtime registry. Vec<pair> and HashMap
// have the same bincode shape (u64 length followed by key/value pairs), but the
// Vec mirror preserves duplicate keys for validation instead of overwriting them.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct MoneyCrateLegacyPayload {
    registry: MoneyCrateLegacyRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MoneyCrateLegacyRegistry {
    crates: Vec<(ObjectId, MoneyCrateLegacyEntry)>,
    pickups: u32,
    cash_total: u32,
    unit_pickups: u32,
    building_pickups: u32,
    supply_lines_boost_cash_total: u32,
    money_pickup_anims: Vec<MoneyPickUpLegacyAnim>,
    money_pickup_anims_total: u32,
    money_floating_texts: Vec<MoneyFloatingLegacyText>,
    money_floating_texts_total: u32,
    above_terrain_unit_rejects: u32,
    forbidden_kindof_rejects: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MoneyCrateLegacyEntry {
    object_id: ObjectId,
    money_provided: u32,
    building_pickup: bool,
    supply_lines_boost: u32,
    building_pickup_residual_paid: bool,
    is_salvage: bool,
    is_veterancy: bool,
    veterancy_effect_range: f32,
    veterancy_levels: u8,
    is_unit_crate: bool,
    unit_crate_type: String,
    unit_crate_count: u32,
    is_heal_crate: bool,
    is_shroud_crate: bool,
    human_only: bool,
    forbid_owner_player: bool,
    required_kind_of: u128,
    forbidden_kind_of: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MoneyPickUpLegacyAnim {
    template: String,
    position: Vec3,
    display_time_seconds: f32,
    z_rise_per_second: f32,
    fades: bool,
    spawn_frame: u32,
    crate_id: ObjectId,
    picker_id: ObjectId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MoneyFloatingLegacyText {
    text: String,
    text_key: String,
    position: Vec3,
    color_rgba: (u8, u8, u8, u8),
    amount: u32,
    spawn_frame: u32,
    crate_id: ObjectId,
    picker_id: ObjectId,
}

fn vec3_bits(v: Vec3) -> [u32; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

fn vec3_from_bits(bits: [u32; 3]) -> Vec3 {
    Vec3::new(
        f32::from_bits(bits[0]),
        f32::from_bits(bits[1]),
        f32::from_bits(bits[2]),
    )
}

pub fn append_to_lifecycle_tail(bytes: &mut Vec<u8>, game_logic: &GameLogic) {
    let Some(payload) = capture(game_logic) else {
        return;
    };
    if payload.crates.is_empty() && payload.pickups == 0 {
        return;
    }
    let Ok(encoded) = encode_typed_payload(&payload) else {
        return;
    };
    bytes.extend_from_slice(MCRT_MAGIC);
    append_u32(bytes, MCRT_VERSION);
    append_u32(bytes, encoded.len() as u32);
    bytes.extend_from_slice(&encoded);
}

fn capture(game_logic: &GameLogic) -> Option<MoneyCrateRegistrySnapshot> {
    // Runtime map ownership stays private. Its existing serde representation is
    // decoded once here into the canonical typed rows, exactly as at the legacy
    // migration boundary.
    #[derive(Serialize)]
    struct RuntimePayload<'a> {
        registry: &'a HostMoneyCrateRegistry,
    }
    let encoded = bincode_legacy::serialize(&RuntimePayload {
        registry: &game_logic.host_money_crates,
    })
    .ok()?;
    let mut payload = decode_legacy_payload(&encoded).ok()?;
    payload.crates.sort_by_key(|entry| entry.object_id);
    Some(payload)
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
            "unknown MCRT suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::MoneyCrates(payload)) => payload.clone(),
        Some(_) => return Err(corrupted("invalid typed money-crate representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    validate_typed_payload(&typed)?;
    // Serde constructs the registry owner's private map. Encoding validated
    // typed state first keeps one conversion path and the exact legacy shape.
    let encoded = encode_typed_payload(&typed)?;
    let (payload, used): (RuntimeMoneyCratePayload, usize) =
        bincode::serde::decode_from_slice(&encoded, bincode::config::legacy())
            .map_err(corrupted)?;
    if used != encoded.len() {
        return Err(corrupted("typed re-encode length mismatch"));
    }
    game_logic.host_money_crates = payload.registry;
    Ok(())
}

#[derive(Debug, Serialize, Deserialize)]
struct RuntimeMoneyCratePayload {
    registry: HostMoneyCrateRegistry,
}

pub(super) fn encode_typed_payload(
    payload: &MoneyCrateRegistrySnapshot,
) -> SaveLoadResult<Vec<u8>> {
    validate_typed_payload(payload)?;
    let mut crates = payload.crates.clone();
    crates.sort_by_key(|entry| entry.object_id);
    let legacy = MoneyCrateLegacyPayload {
        registry: MoneyCrateLegacyRegistry {
            crates: crates
                .into_iter()
                .map(|entry| (entry.object_id, legacy_entry(&entry)))
                .collect(),
            pickups: payload.pickups,
            cash_total: payload.cash_total,
            unit_pickups: payload.unit_pickups,
            building_pickups: payload.building_pickups,
            supply_lines_boost_cash_total: payload.supply_lines_boost_cash_total,
            money_pickup_anims: payload
                .money_pickup_animation_history
                .iter()
                .map(legacy_anim)
                .collect(),
            money_pickup_anims_total: payload.money_pickup_animation_history_total,
            money_floating_texts: payload
                .money_floating_texts
                .iter()
                .map(legacy_text)
                .collect(),
            money_floating_texts_total: payload.money_floating_texts_total,
            above_terrain_unit_rejects: payload.above_terrain_unit_rejects,
            forbidden_kindof_rejects: payload.forbidden_kindof_rejects,
        },
    };
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<MoneyCrateRegistrySnapshot> {
    let (decoded, used): (MoneyCrateLegacyPayload, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if used != payload.len() {
        return Err(corrupted("trailing payload bytes"));
    }
    let registry = decoded.registry;
    let typed = MoneyCrateRegistrySnapshot {
        crates: registry
            .crates
            .into_iter()
            .map(|(key, entry)| typed_entry(key, entry))
            .collect::<SaveLoadResult<Vec<_>>>()?,
        pickups: registry.pickups,
        cash_total: registry.cash_total,
        unit_pickups: registry.unit_pickups,
        building_pickups: registry.building_pickups,
        supply_lines_boost_cash_total: registry.supply_lines_boost_cash_total,
        money_pickup_animation_history: registry
            .money_pickup_anims
            .into_iter()
            .map(typed_anim)
            .collect(),
        money_pickup_animation_history_total: registry.money_pickup_anims_total,
        money_floating_texts: registry
            .money_floating_texts
            .into_iter()
            .map(typed_text)
            .collect(),
        money_floating_texts_total: registry.money_floating_texts_total,
        above_terrain_unit_rejects: registry.above_terrain_unit_rejects,
        forbidden_kindof_rejects: registry.forbidden_kindof_rejects,
    };
    validate_typed_payload(&typed)?;
    Ok(typed)
}

fn typed_entry(
    key: ObjectId,
    entry: MoneyCrateLegacyEntry,
) -> SaveLoadResult<MoneyCrateEntrySnapshot> {
    if key != entry.object_id {
        return Err(corrupted("money-crate map key/entry identity mismatch"));
    }
    Ok(MoneyCrateEntrySnapshot {
        object_id: key,
        money_provided: entry.money_provided,
        building_pickup: entry.building_pickup,
        supply_lines_boost: entry.supply_lines_boost,
        building_pickup_residual_paid: entry.building_pickup_residual_paid,
        is_salvage: entry.is_salvage,
        is_veterancy: entry.is_veterancy,
        veterancy_effect_range_bits: entry.veterancy_effect_range.to_bits(),
        veterancy_levels: entry.veterancy_levels,
        is_unit_crate: entry.is_unit_crate,
        unit_crate_type: entry.unit_crate_type,
        unit_crate_count: entry.unit_crate_count,
        is_heal_crate: entry.is_heal_crate,
        is_shroud_crate: entry.is_shroud_crate,
        human_only: entry.human_only,
        forbid_owner_player: entry.forbid_owner_player,
        required_kind_of: entry.required_kind_of,
        forbidden_kind_of: entry.forbidden_kind_of,
    })
}

fn legacy_entry(entry: &MoneyCrateEntrySnapshot) -> MoneyCrateLegacyEntry {
    MoneyCrateLegacyEntry {
        object_id: entry.object_id,
        money_provided: entry.money_provided,
        building_pickup: entry.building_pickup,
        supply_lines_boost: entry.supply_lines_boost,
        building_pickup_residual_paid: entry.building_pickup_residual_paid,
        is_salvage: entry.is_salvage,
        is_veterancy: entry.is_veterancy,
        veterancy_effect_range: f32::from_bits(entry.veterancy_effect_range_bits),
        veterancy_levels: entry.veterancy_levels,
        is_unit_crate: entry.is_unit_crate,
        unit_crate_type: entry.unit_crate_type.clone(),
        unit_crate_count: entry.unit_crate_count,
        is_heal_crate: entry.is_heal_crate,
        is_shroud_crate: entry.is_shroud_crate,
        human_only: entry.human_only,
        forbid_owner_player: entry.forbid_owner_player,
        required_kind_of: entry.required_kind_of,
        forbidden_kind_of: entry.forbidden_kind_of,
    }
}

fn typed_anim(anim: MoneyPickUpLegacyAnim) -> MoneyPickUpAnimSnapshot {
    MoneyPickUpAnimSnapshot {
        template: anim.template,
        position_bits: vec3_bits(anim.position),
        display_time_seconds_bits: anim.display_time_seconds.to_bits(),
        z_rise_per_second_bits: anim.z_rise_per_second.to_bits(),
        fades: anim.fades,
        spawn_frame: anim.spawn_frame,
        crate_id: anim.crate_id,
        picker_id: anim.picker_id,
    }
}

fn legacy_anim(anim: &MoneyPickUpAnimSnapshot) -> MoneyPickUpLegacyAnim {
    MoneyPickUpLegacyAnim {
        template: anim.template.clone(),
        position: vec3_from_bits(anim.position_bits),
        display_time_seconds: f32::from_bits(anim.display_time_seconds_bits),
        z_rise_per_second: f32::from_bits(anim.z_rise_per_second_bits),
        fades: anim.fades,
        spawn_frame: anim.spawn_frame,
        crate_id: anim.crate_id,
        picker_id: anim.picker_id,
    }
}

fn typed_text(text: MoneyFloatingLegacyText) -> MoneyFloatingTextSnapshot {
    MoneyFloatingTextSnapshot {
        text: text.text,
        text_key: text.text_key,
        position_bits: vec3_bits(text.position),
        color_rgba: text.color_rgba,
        amount: text.amount,
        spawn_frame: text.spawn_frame,
        crate_id: text.crate_id,
        picker_id: text.picker_id,
    }
}

fn legacy_text(text: &MoneyFloatingTextSnapshot) -> MoneyFloatingLegacyText {
    MoneyFloatingLegacyText {
        text: text.text.clone(),
        text_key: text.text_key.clone(),
        position: vec3_from_bits(text.position_bits),
        color_rgba: text.color_rgba,
        amount: text.amount,
        spawn_frame: text.spawn_frame,
        crate_id: text.crate_id,
        picker_id: text.picker_id,
    }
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
    if payload.money_pickup_animation_history.len() > 32
        || payload.money_floating_texts.len() > 32
    {
        return Err(corrupted("money-crate diagnostic history exceeds owner bound"));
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

fn append_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn typed_mcrt_round_trips_exact_legacy_bytes_and_rejects_trailing() {
        let payload = sample_payload();
        let bytes = encode_typed_payload(&payload).unwrap();
        assert_eq!(decode_legacy_payload(&bytes).unwrap(), payload);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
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
        source.host_money_crates.register_supply_drop_crate(money_id);
        source.host_money_crates.register_salvage_crate(salvage_id, 50);
        source.host_money_crates.pickups = 2;

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .unwrap()
                .get(MCRT_MAGIC)
                .is_some(),
            "MCRT suffix must be appended to lifecycle tail"
        );

        let mut restored = GameLogic::new();
        restored.host_money_crates.register_supply_drop_crate(ObjectId(99));
        builder.restore_from_snapshot(&snapshot, &mut restored).expect("restore");

        let reg = restored.host_money_crates();
        assert_eq!(reg.crate_count(), 2);
        assert_eq!(reg.pickups, 2);
        let mut ids = reg.ids();
        ids.sort_by_key(|id| id.0);
        assert_eq!(ids, vec![money_id, salvage_id]);
        assert!(reg.get(money_id).expect("money crate").building_pickup);
        assert_eq!(reg.get(salvage_id).expect("salvage crate").money_provided, 50);
    }

    #[test]
    fn absent_suffix_clears_stale_crates() {
        let mut logic = GameLogic::new();
        logic.host_money_crates.register_supply_drop_crate(ObjectId(7));
        apply(&LifecycleRecords::parse(&[]).unwrap(), &mut logic).expect("apply");
        assert_eq!(logic.host_money_crates.crate_count(), 0);
    }

    #[test]
    fn malformed_typed_mcrt_rejects_before_receiver_mutation() {
        let mut payload = sample_payload();
        payload.crates.push(payload.crates[0].clone());
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.money_crates = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::money_crates(2, payload),
        );
        assert!(LifecycleRecords::from_typed(&snapshot.lifecycle_records).is_err());
    }

    #[test]
    fn mcrt_payload_on_wrong_record_is_rejected() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.combat_projectile = Some(Default::default());
        snapshot.lifecycle_records.combat_projectile.as_mut().unwrap().payload =
            LifecycleRecordPayload::MoneyCrates(sample_payload());
        let error = match LifecycleRecords::from_typed(&snapshot.lifecycle_records) {
            Err(error) => error,
            Ok(_) => panic!("wrong-tag MCRT payload must be rejected"),
        };
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }

}
