//! Persist leftover `Weapon::xfer` leech-range latch onto the live host.
//!
//! C++ `Weapon::xfer` v3 writes `m_leechWeaponRangeActive` after pitch-limited.
//! Leftover `xfer_weapon_crc_like_cpp` already matches that slot. Live stores
//! the latch as per-slot `Object.leech_range_active_*` flags. Restore constructs
//! via `new_with_logic_frame`, so the flags stayed false and a mid-chase
//! Terrorist / Burton knife dropped
//! out of `is_within_attack_range`.
//!
//! Restore writes the latch only; it never re-runs pre-fire / fire.

use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};


/// Schema-71 typed weapon leech-range latch row, extended at schema 119 with
/// the tertiary latch. Positional bincode framing is not typed state; each row
/// is the owning Object and its three slot latches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponLeechRecordSnapshot {
    pub object_id: ObjectId,
    pub leech_range_active_primary: bool,
    pub leech_range_active_secondary: bool,
    #[serde(default)]
    pub leech_range_active_tertiary: bool,
}

pub(super) fn capture_record(game_logic: &GameLogic) -> Option<Vec<WeaponLeechRecordSnapshot>> {
    let records = capture(game_logic);
    if records.is_empty() {
        return None;
    }
    Some(records)
}

pub(super) fn apply(
    saved: Option<&[WeaponLeechRecordSnapshot]>,
    game_logic: &mut GameLogic,
) -> SaveLoadResult<()> {
    reset_weapon_leech(game_logic);
    let Some(rows) = saved else {
        return Ok(());
    };
    validate_typed_payload(rows)?;
    apply_payload(game_logic, rows);
    Ok(())
}

fn capture(game_logic: &GameLogic) -> Vec<WeaponLeechRecordSnapshot> {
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
        if !object.leech_range_active_primary
            && !object.leech_range_active_secondary
            && !object.leech_range_active_tertiary
        {
            continue;
        }
        objects.push(WeaponLeechRecordSnapshot {
            object_id: id,
            leech_range_active_primary: object.leech_range_active_primary,
            leech_range_active_secondary: object.leech_range_active_secondary,
            leech_range_active_tertiary: object.leech_range_active_tertiary,
        });
    }
    objects
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Missing-object tolerance remains the owner's restore behavior.
pub(super) fn validate_typed_payload(records: &[WeaponLeechRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate Object"));
        }
    }
    Ok(())
}

fn reset_weapon_leech(game_logic: &mut GameLogic) {
    let ids: Vec<ObjectId> = game_logic
        .host_objects()
        .registered_keys()
        .copied()
        .collect();
    for id in ids {
        if let Some(object) = game_logic.host_objects_mut().get_mut(&id) {
            object.leech_range_active_primary = false;
            object.leech_range_active_secondary = false;
            object.leech_range_active_tertiary = false;
        }
    }
}

fn apply_payload(game_logic: &mut GameLogic, payload: &[WeaponLeechRecordSnapshot]) {
    for entry in payload {
        let Some(object) = game_logic.host_object_mut(entry.object_id) else {
            continue;
        };
        object.leech_range_active_primary = entry.leech_range_active_primary;
        object.leech_range_active_secondary = entry.leech_range_active_secondary;
        object.leech_range_active_tertiary = entry.leech_range_active_tertiary;
    }
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("weapon-leech continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate};
    use glam::Vec3;

    #[test]
    fn snapshot_round_trips_weapon_leech_latch() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = source
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::new(8.0, 0.0, 6.0))
            .expect("terrorist");
        {
            let object = source.host_object_mut(id).expect("terrorist obj");
            object.leech_range_active_primary = true;
            object.leech_range_active_secondary = true;
            object.leech_range_active_tertiary = true;
        }

        let builder = super::super::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).expect("snapshot");
        assert!(
            snapshot.lifecycle_records.weapon_leech.is_some(),
            "WLCH typed record must be captured"
        );

        let mut restored = GameLogic::new();
        restored.add_player(Player::new(0, Team::GLA, "GLA", true));
        restored.templates = source.templates.clone();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore");

        let loaded = restored.host_object(id).expect("restored terrorist");
        assert!(
            loaded.leech_range_active_primary,
            "primary leech latch must survive load"
        );
        assert!(
            loaded.leech_range_active_secondary,
            "secondary leech latch must survive load"
        );
        assert!(
            loaded.leech_range_active_tertiary,
            "tertiary leech latch must survive load"
        );
    }

    #[test]
    fn absent_suffix_clears_stale_weapon_leech() {
        let mut logic = GameLogic::new();
        logic.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        logic.add_player(Player::new(0, Team::GLA, "GLA", true));
        let id = logic
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::ZERO)
            .expect("terrorist");
        {
            let object = logic.host_object_mut(id).expect("terrorist");
            object.leech_range_active_primary = true;
            object.leech_range_active_secondary = true;
            object.leech_range_active_tertiary = true;
        }
        apply(None, &mut logic).expect("apply");
        let object = logic.host_object(id).expect("terrorist");
        assert!(!object.leech_range_active_primary);
        assert!(!object.leech_range_active_secondary);
        assert!(!object.leech_range_active_tertiary);
    }

    #[test]
    fn malformed_typed_weapon_leeches_reject_before_receiver_mutation() {
        let mut source = GameLogic::new();
        source.templates.insert(
            "GLAInfantryTerrorist".to_string(),
            ThingTemplate::new("GLAInfantryTerrorist"),
        );
        source.add_player(Player::new(0, Team::GLA, "GLA", true));
        let terrorist = source
            .create_object("GLAInfantryTerrorist", Team::GLA, Vec3::ZERO)
            .expect("terrorist");
        source
            .host_object_mut(terrorist)
            .expect("terrorist obj")
            .leech_range_active_primary = true;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let rows = snapshot
            .lifecycle_records
            .weapon_leech
            .as_mut()
            .expect("typed WLCH record");
        rows.push(rows[0]);

        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("duplicate Object"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
