//! Persist weapon and armor set selection and RiderChange continuation.
//! WSFL v4 carries the active armor upgrade independently of its trigger or latch.
//! Drawable::xfer restores the entire model mask after simulation state is loaded.
//! Schema 105 stores those rows as typed lifecycle state.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const WSFL_MAGIC: &[u8; 4] = b"WSFL";
const WSFL_VERSION: u32 = 4;

/// Schema-105 typed WSFL rows. Positional bincode framing is not wire state;
/// row order and all bitmask values remain explicit semantic state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WeaponSetRecordSnapshot {
    pub objects: Vec<WeaponSetObjectSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponSetObjectSnapshot {
    pub object_id: ObjectId,
    pub weapon_condition_flags: u32,
    pub drawable_model_conditions: u128,
    pub armor_crate_upgrade: u8,
    pub armor_set_player_upgrade: bool,
    pub weapon_bonus_veteran: bool,
    pub weapon_bonus_elite: bool,
    pub weapon_bonus_hero: bool,
    pub weapon_bonus_player_upgrade: bool,
    pub rider_change_weapon_set: Option<String>,
    pub rider_change_active_slot: Option<u8>,
    pub rider_change_model_condition_mask: u128,
    pub rider_change_object_status_mask: u64,
    pub rider_change_locomotor_set: Option<String>,
    pub rider_change_locomotor_name: Option<String>,
    pub combat_cycle_rider: u8,
}

pub(super) fn capture_record(
    game_logic: &GameLogic,
) -> SaveLoadResult<Option<super::LifecycleRecordSnapshot>> {
    let payload = capture(game_logic);
    if payload.objects.is_empty() {
        return Ok(None);
    }
    validate_typed_payload(WSFL_VERSION, &payload)?;
    Ok(Some(super::LifecycleRecordSnapshot::weapon_sets(
        WSFL_VERSION,
        payload,
    )))
}

pub(super) fn prepare(
    records: &LifecycleRecords<'_>,
) -> SaveLoadResult<Option<WeaponSetRecordSnapshot>> {
    let Some(record) = records.get(WSFL_MAGIC) else {
        return Ok(None);
    };
    if record.version() != WSFL_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown WSFL suffix version {}",
            record.version()
        )));
    }
    let typed = match record.typed_payload() {
        Some(LifecycleRecordPayload::WeaponSets(payload)) => payload.clone(),
        _ => {
            return Err(SaveLoadError::Corrupted(
                "invalid typed weapon-set representation".into(),
            ));
        }
    };
    validate_typed_payload(record.version(), &typed)?;
    Ok(Some(typed))
}

pub(super) fn apply(
    payload: Option<WeaponSetRecordSnapshot>,
    game_logic: &mut GameLogic,
) -> Vec<(ObjectId, u128)> {
    let Some(payload) = payload else {
        clear_absent(game_logic);
        return Vec::new();
    };
    apply_payload(game_logic, payload)
}

fn clear_absent(game_logic: &mut GameLogic) {
    for object in game_logic.host_objects_mut().registered_values_mut() {
        object.restore_weapon_condition_flags(0);
        object.armor_crate_upgrade = 0;
        object.set_armor_set_player_upgrade(false);
        object.weapon_bonus_veteran = false;
        object.weapon_bonus_elite = false;
        object.weapon_bonus_hero = false;
        object.weapon_bonus_player_upgrade = false;
        object.rider_change_weapon_set = None;
        object.rider_change_active_slot = None;
        object.rider_change_model_condition_mask = 0;
        object.rider_change_object_status_mask = 0;
        object.rider_change_locomotor_set = None;
        object.rider_change_locomotor_name = None;
        object.combat_cycle_rider = 0;
        object.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_ONE");
        object.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_TWO");
    }
}

fn capture(game_logic: &GameLogic) -> WeaponSetRecordSnapshot {
    let mut object_ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    object_ids.sort();
    let mut objects = Vec::new();
    for id in object_ids {
        let Some(object) = game_logic.host_object(id) else {
            continue;
        };
        objects.push(WeaponSetObjectSnapshot {
            object_id: id,
            weapon_condition_flags: object.weapon_condition_flags(),
            drawable_model_conditions: object.model_condition_bits,
            armor_crate_upgrade: object.armor_crate_upgrade,
            armor_set_player_upgrade: object.armor_set_player_upgrade,
            weapon_bonus_veteran: object.weapon_bonus_veteran,
            weapon_bonus_elite: object.weapon_bonus_elite,
            weapon_bonus_hero: object.weapon_bonus_hero,
            weapon_bonus_player_upgrade: object.weapon_bonus_player_upgrade,
            rider_change_weapon_set: object.rider_change_weapon_set.clone(),
            rider_change_active_slot: object.rider_change_active_slot,
            rider_change_model_condition_mask: object.rider_change_model_condition_mask,
            rider_change_object_status_mask: object.rider_change_object_status_mask,
            rider_change_locomotor_set: object.rider_change_locomotor_set.clone(),
            rider_change_locomotor_name: object.rider_change_locomotor_name.clone(),
            combat_cycle_rider: object.combat_cycle_rider,
        });
    }
    WeaponSetRecordSnapshot { objects }
}

pub(crate) fn validate_typed_payload(
    version: u32,
    payload: &WeaponSetRecordSnapshot,
) -> SaveLoadResult<()> {
    if version != WSFL_VERSION {
        return Err(SaveLoadError::Corrupted(format!(
            "unknown WSFL suffix version {version}"
        )));
    }
    validate_rows(payload)
}

fn validate_rows(payload: &WeaponSetRecordSnapshot) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(payload.objects.len());
    for entry in &payload.objects {
        if entry.object_id.0 == 0 || !seen.insert(entry.object_id) {
            return Err(SaveLoadError::Corrupted(
                "invalid or duplicate WSFL object".into(),
            ));
        }
        if entry.armor_crate_upgrade > 2 {
            return Err(SaveLoadError::Corrupted(
                "invalid WSFL armor crate upgrade".into(),
            ));
        }
    }
    Ok(())
}

fn apply_payload(
    game_logic: &mut GameLogic,
    payload: WeaponSetRecordSnapshot,
) -> Vec<(ObjectId, u128)> {
    let mut drawable_conditions = Vec::with_capacity(payload.objects.len());
    for entry in payload.objects {
        let id = entry.object_id;
        let Some(object) = game_logic.host_object_mut(id) else {
            continue;
        };
        object.restore_weapon_condition_flags(entry.weapon_condition_flags);
        drawable_conditions.push((id, entry.drawable_model_conditions));
        object.armor_crate_upgrade = entry.armor_crate_upgrade;
        object.set_armor_set_player_upgrade(entry.armor_set_player_upgrade);
        object.weapon_bonus_veteran = entry.weapon_bonus_veteran;
        object.weapon_bonus_elite = entry.weapon_bonus_elite;
        object.weapon_bonus_hero = entry.weapon_bonus_hero;
        object.weapon_bonus_player_upgrade = entry.weapon_bonus_player_upgrade;
        object.rider_change_weapon_set = entry.rider_change_weapon_set;
        object.rider_change_active_slot = entry.rider_change_active_slot;
        object.rider_change_model_condition_mask = entry.rider_change_model_condition_mask;
        object.rider_change_object_status_mask = entry.rider_change_object_status_mask;
        object.rider_change_locomotor_set = entry.rider_change_locomotor_set;
        object.rider_change_locomotor_name = entry.rider_change_locomotor_name;
        object.combat_cycle_rider = entry.combat_cycle_rider;

        object.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_ONE");
        object.applied_upgrades.remove("ARMORSET_CRATEUPGRADE_TWO");
        match entry.armor_crate_upgrade {
            0 => {}
            1 => {
                object
                    .applied_upgrades
                    .insert("ARMORSET_CRATEUPGRADE_ONE".to_string());
            }
            _ => {
                object
                    .applied_upgrades
                    .insert("ARMORSET_CRATEUPGRADE_TWO".to_string());
            }
        }

        object.validate_armor_and_damage_fx();
    }
    drawable_conditions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate, VeterancyLevel};
    use glam::Vec3;

    #[test]
    fn absent_suffix_is_ignored() {
        assert!(apply(None, &mut GameLogic::new()).is_empty());
    }

    #[test]
    fn snapshot_round_trips_crate_and_veterancy_weapon_set_flags() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLATechnical".to_string(),
            ThingTemplate::new("GLATechnical"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let tech_id = source
            .create_object("GLATechnical", Team::GLA, Vec3::new(12.0, 0.0, 8.0))
            .expect("technical");
        {
            let tech = source.host_object_mut(tech_id).expect("technical");
            tech.apply_salvage_weapon_upgrade(0);
            tech.set_weapon_condition_at_frame(5, true, 0);
            tech.apply_salvage_armor_upgrade();
            tech.experience.level = VeterancyLevel::Elite;
            tech.set_weapon_condition_at_frame(1, true, 0);
            tech.weapon_bonus_elite = true;
            tech.set_weapon_condition_at_frame(3, true, 0);
            tech.weapon_bonus_player_upgrade = true;
            tech.set_weapon_condition_at_frame(7, true, 0);
            tech.set_weapon_condition_at_frame(6, true, 0);
            tech.set_weapon_condition_at_frame(8, true, 0);
            tech.set_rider_weapon_condition_at_frame(Some("WEAPON_RIDER2"), 0);
            let rider1 = crate::game_logic::host_enum_table_residual::model_condition_bit_name_index("RIDER1").unwrap();
            tech.rider_change_model_condition_mask = 1u128 << rider1;
            tech.model_condition_bits |= 1u128 << rider1;
            tech.rider_change_active_slot = Some(2);
            tech.combat_cycle_rider = 2;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            LifecycleRecords::from_typed(&snapshot.lifecycle_records)
                .expect("typed lifecycle records")
                .get(WSFL_MAGIC)
                .is_some(),
            "the snapshot must capture the weapon-set state"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");
        let loaded = restored.host_object(tech_id).expect("restored technical");
        assert_eq!(loaded.weapon_crate_upgrade(), 2);
        assert!(loaded.test_weapon_condition(4));
        assert!(loaded.test_weapon_condition(5));
        assert_eq!(
            loaded.armor_crate_upgrade, 1,
            "ARMORSET_CRATEUPGRADE_ONE must survive load"
        );
        assert!(loaded.test_weapon_condition(1), "WEAPONSET_ELITE must survive load");
        assert!(
            loaded.weapon_bonus_elite,
            "WEAPONBONUSCONDITION_ELITE must survive load"
        );
        assert!(!loaded.test_weapon_condition(0));
        assert!(!loaded.test_weapon_condition(2));
        assert!(loaded.test_weapon_condition(3));
        assert!(loaded.weapon_bonus_player_upgrade);
        assert!(loaded.test_weapon_condition(7));
        assert!(loaded.test_weapon_condition(6));
        assert!(loaded.test_weapon_condition(8));
        assert!(loaded.test_weapon_condition(10));
        assert_ne!(loaded.model_condition_bits & loaded.rider_change_model_condition_mask, 0);
        assert_eq!(loaded.rider_change_weapon_set.as_deref(), Some("WEAPON_RIDER2"));
        assert_eq!(loaded.rider_change_active_slot, Some(2));
        assert_eq!(loaded.combat_cycle_rider, 2);
        assert_eq!(loaded.experience.level, VeterancyLevel::Elite);
    }
}

#[cfg(test)]
mod typed_contract_tests {
    use super::*;

    fn row() -> WeaponSetObjectSnapshot {
        WeaponSetObjectSnapshot {
            object_id: ObjectId(7),
            weapon_condition_flags: 0x9e9,
            drawable_model_conditions: 0x1234,
            armor_crate_upgrade: 1,
            armor_set_player_upgrade: true,
            weapon_bonus_veteran: true,
            weapon_bonus_elite: false,
            weapon_bonus_hero: false,
            weapon_bonus_player_upgrade: true,
            rider_change_weapon_set: Some("WEAPON_RIDER2".into()),
            rider_change_active_slot: Some(2),
            rider_change_model_condition_mask: 0x77,
            rider_change_object_status_mask: 0x55,
            rider_change_locomotor_set: Some("SET".into()),
            rider_change_locomotor_name: Some("Loco".into()),
            combat_cycle_rider: 2,
        }
    }

    #[test]
    fn typed_weapon_sets_reject_invalid_rows_and_versions() {
        let typed = WeaponSetRecordSnapshot {
            objects: vec![row()],
        };
        validate_typed_payload(WSFL_VERSION, &typed).unwrap();
        let duplicate = WeaponSetRecordSnapshot {
            objects: vec![row(), row()],
        };
        assert!(validate_typed_payload(WSFL_VERSION, &duplicate).is_err());
        let mut invalid = row();
        invalid.armor_crate_upgrade = 3;
        let invalid = WeaponSetRecordSnapshot {
            objects: vec![invalid],
        };
        assert!(validate_typed_payload(WSFL_VERSION, &invalid).is_err());
        assert!(validate_typed_payload(3, &typed).is_err());
    }
}
