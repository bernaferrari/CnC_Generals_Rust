//! Persist owned construction admission and status continuation flags.
//! C++ Object::xfer preserves status independently of BuildAssistant sellList.
//! Restoring these flags never calls Player or CreateModules.
use super::lifecycle_footers::ConstructionCompletionFooterSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionCompletionRow {
    pub object_id: ObjectId,
    pub power_admitted: bool,
    pub sold: bool,
    pub reconstructing: bool,
}

pub(super) fn capture(world: &GameLogic) -> ConstructionCompletionFooterSnapshot {
    let mut rows: Vec<_> = world
        .host_objects()
        .registered_values()
        .filter(|object| {
            object.construction_power_admitted || object.status.sold || object.status.reconstructing
        })
        .map(|object| ConstructionCompletionRow {
            object_id: object.id,
            power_admitted: object.construction_power_admitted,
            sold: object.status.sold,
            reconstructing: object.status.reconstructing,
        })
        .collect();
    rows.sort_unstable_by_key(|row| row.object_id);
    ConstructionCompletionFooterSnapshot { rows }
}

pub(super) fn validate(saved: &ConstructionCompletionFooterSnapshot) -> SaveLoadResult<()> {
    if !saved
        .rows
        .is_sorted_by(|first, second| first.object_id < second.object_id)
    {
        return Err(invalid());
    }
    Ok(())
}

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid CPAD construction admission footer".into())
}

fn apply_absent(world: &mut GameLogic) -> SaveLoadResult<()> {
    // Historical saves do not prove admission. Never infer it from
    // transient factory percent or invoke completion while loading.
    for object in world.host_objects_mut().registered_values_mut() {
        object.construction_power_admitted = false;
    }
    Ok(())
}

pub fn apply_from_snapshot(
    snapshot: &super::WorldSnapshot,
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    let Some(saved) = &snapshot.lifecycle_footers.construction_completion else {
        return apply_absent(world);
    };
    validate(saved)?;
    if saved
        .rows
        .iter()
        .any(|row| world.host_object(row.object_id).is_none())
    {
        return Err(invalid());
    }
    for object in world.host_objects_mut().registered_values_mut() {
        let row = saved
            .rows
            .binary_search_by_key(&object.id, |row| row.object_id)
            .ok()
            .map(|index| &saved.rows[index]);
        object.construction_power_admitted = row.is_some_and(|state| state.power_admitted);
        object.status.sold = row.is_some_and(|state| state.sold);
        object.status.reconstructing = row.is_some_and(|state| state.reconstructing);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;
    #[test]
    fn construction_power_admission_restores_without_player_callbacks() {
        let mut source = GameLogic::new();
        source.add_player(Player::new(0, Team::USA, "USA", true));
        let mut template = ThingTemplate::new("InstantPower");
        template.add_kind_of(KindOf::Structure).set_health(500.0);
        source.templates.insert("InstantPower".into(), template);
        let id = source
            .create_object_for_player("InstantPower", 0, Vec3::ZERO)
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .construction_power_admitted = true;
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_footers.construction_completion = Some(capture(&source));
        source
            .host_object_mut(id)
            .unwrap()
            .construction_power_admitted = false;
        apply_from_snapshot(&snapshot, &mut source).unwrap();
        assert!(source.host_object(id).unwrap().construction_power_admitted);
        assert_eq!(
            source
                .script_interpreter()
                .unwrap()
                .object_count_changed_frame(),
            0
        );
        let rows = &mut snapshot.lifecycle_footers.construction_completion.as_mut().unwrap().rows;
        let original = rows[0].clone();
        rows.push(original);
        assert!(apply_from_snapshot(&snapshot, &mut source).is_err());
        assert!(source.host_object(id).unwrap().construction_power_admitted);

        let rows = &mut snapshot.lifecycle_footers.construction_completion.as_mut().unwrap().rows;
        rows.pop();
        rows[0].object_id = ObjectId(u32::MAX);
        assert!(apply_from_snapshot(&snapshot, &mut source).is_err());
        assert!(source.host_object(id).unwrap().construction_power_admitted);
    }
}

#[cfg(test)]
#[path = "construction_status_persist_tests.rs"]
mod status_tests;
