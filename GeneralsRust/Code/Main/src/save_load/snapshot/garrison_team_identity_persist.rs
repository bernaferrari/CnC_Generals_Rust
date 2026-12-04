//! Exact original Garrison Team identity continuation.

use super::ObjectGarrisonOriginalTeamSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::HashSet;

pub(super) fn capture(
    world: &GameLogic,
) -> SaveLoadResult<Vec<ObjectGarrisonOriginalTeamSnapshot>> {
    let mut rows = Vec::new();
    for object in world.host_objects().registered_values() {
        let Some(building) = object.building_data.as_ref() else {
            continue;
        };
        match (
            building.original_team_instance_id,
            building.original_team_instance_name.as_deref(),
        ) {
            (None, None) => {}
            (Some(team_instance_id), Some(team_instance_name))
                if team_instance_id != 0
                    && object.id != ObjectId(0)
                    && !team_instance_name.is_empty()
                    && !team_instance_name.contains('\0') =>
            {
                let receiving_name = world
                    .team_factory
                    .with_read_without_flushing(|factory| {
                        factory.instances().find_by_id(team_instance_id).and_then(|team| {
                            team.read().ok().map(|team| team.get_name().to_owned())
                        })
                    })
                    .map_err(|error| {
                        SaveLoadError::Serialization(format!(
                            "Cannot read receiving TeamFactory while saving Object {}: {error}",
                            object.id.0
                        ))
                    })?;
                if receiving_name.as_deref() != Some(team_instance_name) {
                    return Err(SaveLoadError::Serialization(format!(
                        "Object {} has a missing or inconsistent original Garrison Team identity",
                        object.id.0
                    )));
                }
                rows.push(ObjectGarrisonOriginalTeamSnapshot {
                    object_id: object.id,
                    team_instance_id,
                    team_instance_name: team_instance_name.to_owned(),
                });
            }
            _ => {
                return Err(SaveLoadError::Serialization(format!(
                    "Object {} has an incomplete or invalid original Garrison Team identity",
                    object.id.0
                )));
            }
        }
    }
    rows.sort_unstable_by_key(|row| row.object_id);
    validate_rows(&rows)?;
    Ok(rows)
}

pub(super) fn validate_rows(rows: &[ObjectGarrisonOriginalTeamSnapshot]) -> SaveLoadResult<()> {
    let mut objects = HashSet::new();
    for row in rows {
        if row.object_id == ObjectId(0)
            || row.team_instance_id == 0
            || row.team_instance_name.is_empty()
            || row.team_instance_name.contains('\0')
            || !objects.insert(row.object_id)
        {
            return Err(invalid());
        }
    }
    if rows
        .windows(2)
        .any(|pair| pair[0].object_id >= pair[1].object_id)
    {
        return Err(invalid());
    }
    Ok(())
}

/// Read the exact Garrison identities from the typed world snapshot.
pub(super) fn rows_from_snapshot(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<&[ObjectGarrisonOriginalTeamSnapshot]> {
    let rows = snapshot.lifecycle_footers.garrison_team_identity.as_deref().ok_or_else(|| {
        SaveLoadError::Corrupted("saved world is missing the original Garrison Team identity".into())
    })?;
    validate_rows(rows)?;
    Ok(rows)
}

pub(super) fn validate_snapshot_rows(
    rows: &[ObjectGarrisonOriginalTeamSnapshot],
    snapshot: &super::WorldSnapshot,
    teams: &super::player_team_persist::TeamFactoryChunkPersist,
) -> SaveLoadResult<()> {
    let mut objects = HashSet::new();
    for row in rows {
        let matching_team = teams.teams.iter().any(|team| {
            team.team_id == row.team_instance_id && team.team_name == row.team_instance_name
        });
        let is_building = snapshot.objects.get(&row.object_id).is_some_and(|object| {
            matches!(object.object_type, super::ObjectTypeSnapshot::Building(_))
        });
        if !is_building || !objects.insert(row.object_id) || !matching_team {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Restore exact identities into the matching object births after the full
/// world and receiving TeamFactory have been reconstructed.
pub(super) fn apply_rows(
    rows: &[ObjectGarrisonOriginalTeamSnapshot],
    world: &mut GameLogic,
) -> SaveLoadResult<()> {
    for row in rows {
        let resolved_name = world
            .team_factory
            .with_read_without_flushing(|factory| {
                factory
                    .instances()
                    .find_by_id(row.team_instance_id)
                    .and_then(|team| team.read().ok().map(|team| team.get_name().to_owned()))
            })
            .map_err(|_| invalid())?
            .ok_or_else(invalid)?;
        if resolved_name != row.team_instance_name {
            return Err(invalid());
        }
        let Some(object) = world.host_object_mut(row.object_id) else {
            return Err(invalid());
        };
        let building = object.building_data.as_mut().ok_or_else(invalid)?;
        building.original_team_instance_id = Some(row.team_instance_id);
        building.original_team_instance_name = Some(row.team_instance_name.clone());
    }
    Ok(())
}

fn invalid() -> SaveLoadError {
    SaveLoadError::Corrupted("invalid exact original Garrison Team identity".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(object_id: u32) -> ObjectGarrisonOriginalTeamSnapshot {
        ObjectGarrisonOriginalTeamSnapshot {
            object_id: ObjectId(object_id),
            team_instance_id: object_id + 10,
            team_instance_name: format!("Team{object_id}"),
        }
    }

    #[test]
    fn validation_rejects_invalid_duplicate_and_unsorted_rows() {
        let mut rows = [row(1), row(2)];
        validate_rows(&rows).unwrap();
        rows[0].team_instance_id = 0;
        assert!(validate_rows(&rows).is_err());
        assert!(validate_rows(&[row(1), row(1)]).is_err());
        assert!(validate_rows(&[row(2), row(1)]).is_err());
    }

    #[test]
    fn malformed_typed_gots_fails_restore_before_receiver_mutation() {
        let source = GameLogic::new();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot
            .lifecycle_footers
            .garrison_team_identity
            .as_mut()
            .unwrap()
            .push(ObjectGarrisonOriginalTeamSnapshot {
                object_id: ObjectId(0),
                team_instance_id: 1,
                team_instance_name: "InvalidZeroObject".into(),
            });
        let mut receiving = GameLogic::new();
        receiving.set_current_frame(77);
        assert!(builder.restore_from_snapshot(&snapshot, &mut receiving).is_err());
        assert_eq!(receiving.get_current_frame(), 77);
    }

}
