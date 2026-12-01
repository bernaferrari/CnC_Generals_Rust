//! Exact original Garrison Team identity continuation.
//!
//! Schema 65 stores the GOTS frame in typed `lifecycle_footers` state. Legacy
//! positional capsules remain readable here as migration aids, and decoded rows
//! are restored before they are attached to any BuildingData.

use super::ObjectGarrisonOriginalTeamSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::HashSet;

const MAGIC: &[u8; 4] = b"GOTS";
const VERSION: u32 = 1;

pub(super) fn capture_footer(
    world: &GameLogic,
) -> SaveLoadResult<super::GarrisonTeamIdentityFooterSnapshot> {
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
                        factory.find_team_by_id(team_instance_id).and_then(|team| {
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
    Ok(super::GarrisonTeamIdentityFooterSnapshot { frame_version: VERSION, payload: rows })
}

#[cfg(test)]
pub(super) fn append_to_lifecycle_tail(
    bytes: &mut Vec<u8>,
    world: &GameLogic,
) -> SaveLoadResult<()> {
    bytes.extend_from_slice(&encode_capsule(&capture_footer(world)?.payload)?);
    Ok(())
}

/// Ensure a current-format snapshot carries the empty capsule when there are
/// no original Garrison Team rows. The capsule belongs immediately before the
/// remaining footer chain, after all lifecycle prefix records.
pub(super) fn ensure_empty_capsule(bytes: &mut Vec<u8>) -> SaveLoadResult<()> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    if footers.get(MAGIC).is_some() {
        return Ok(());
    }
    let boundary = footers.start_at_or_after(MAGIC);
    let capsule = encode_capsule(&[])?;
    bytes.splice(boundary..boundary, capsule);
    Ok(())
}

fn encode_payload(rows: &[ObjectGarrisonOriginalTeamSnapshot]) -> SaveLoadResult<Vec<u8>> {
    bincode_legacy::serialize(rows)
        .map_err(|error| SaveLoadError::Serialization(error.to_string()))
}

fn encode_capsule(rows: &[ObjectGarrisonOriginalTeamSnapshot]) -> SaveLoadResult<Vec<u8>> {
    let payload = encode_payload(rows)?;
    let length = u32::try_from(payload.len())
        .map_err(|_| SaveLoadError::Serialization("GOTS payload exceeds u32 framing".into()))?;
    let mut capsule = payload;
    capsule.extend_from_slice(&VERSION.to_le_bytes());
    capsule.extend_from_slice(&length.to_le_bytes());
    capsule.extend_from_slice(MAGIC);
    Ok(capsule)
}

/// Encode the typed schema-115 representation. Rows are semantic wire state;
/// only legacy migration re-encodes them into the former bincode capsule body.
pub(super) fn typed_capsule(
    rows: &[ObjectGarrisonOriginalTeamSnapshot],
) -> SaveLoadResult<super::lifecycle_footers::GarrisonTeamIdentityFooterSnapshot> {
    validate_rows(rows)?;
    Ok(super::lifecycle_footers::GarrisonTeamIdentityFooterSnapshot {
        frame_version: VERSION,
        payload: rows.to_vec(),
    })
}

pub(super) fn empty_typed_capsule() -> super::GarrisonTeamIdentityFooterSnapshot {
    super::GarrisonTeamIdentityFooterSnapshot { frame_version: VERSION, payload: Vec::new() }
}

/// Decode the GOTS capsule while validating its footer against the known
/// completion/particle/APRO suffix chain. A raw magic match inside a name or
/// serialized payload cannot select an arbitrary interior record.
pub(super) fn rows_from_lifecycle_tail(
    bytes: &[u8],
) -> SaveLoadResult<Vec<ObjectGarrisonOriginalTeamSnapshot>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(bytes)?;
    let Some(footer) = footers.get(MAGIC) else {
        return Ok(Vec::new());
    };
    decode_rows(footer.payload)
}

fn validate_rows(rows: &[ObjectGarrisonOriginalTeamSnapshot]) -> SaveLoadResult<()> {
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

fn decode_rows(payload: &[u8]) -> SaveLoadResult<Vec<ObjectGarrisonOriginalTeamSnapshot>> {
    let (rows, consumed): (Vec<ObjectGarrisonOriginalTeamSnapshot>, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy())
            .map_err(|_| invalid())?;
    if consumed != payload.len() {
        return Err(invalid());
    }
    validate_rows(&rows)?;
    Ok(rows)
}

/// Lift one legacy bincode row capsule into schema-115 semantic rows. Exact
/// consumption rejects trailing bytes before the detached frame is drained.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<ObjectGarrisonOriginalTeamSnapshot>> {
    decode_rows(payload)
}

/// Validate the versioned typed representation before restore. This is the
/// same owner row validation as the positional peel, without depending on
/// byte positions that typed serde state intentionally does not have.
pub(super) fn validate_typed_capsule(
    frame_version: u32,
    payload: &[ObjectGarrisonOriginalTeamSnapshot],
) -> SaveLoadResult<()> {
    if frame_version != VERSION {
        return Err(invalid());
    }
    validate_rows(payload)
}

/// Read the schema-65 typed continuation when present. Legacy byte input is
/// still accepted as a migration aid for detached/in-memory values, but both
/// representations together are ambiguous and rejected before mutation. The
/// option preserves the current mandatory-empty-capsule distinction: `None`
/// means no continuation, while `Some(vec![])` is the required empty capsule.
pub(super) fn rows_from_snapshot(
    snapshot: &super::WorldSnapshot,
) -> SaveLoadResult<Option<Vec<ObjectGarrisonOriginalTeamSnapshot>>> {
    let footers = super::lifecycle_records::LifecycleFooters::parse(&snapshot.lifecycle_tail)?;
    let legacy = footers.get(MAGIC);
    if let Some(typed) = snapshot.lifecycle_footers.garrison_team_identity.as_ref() {
        if legacy.is_some() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed Garrison Team identity footer".to_string(),
            ));
        }
        super::lifecycle_footers::validate_garrison_team_identity(typed)?;
        return Ok(Some(typed.payload.clone()));
    }
    if let Some(footer) = legacy {
        return decode_rows(footer.payload).map(Some);
    }
    Ok(None)
}

pub(super) fn has_lifecycle_capsule(bytes: &[u8]) -> SaveLoadResult<bool> {
    Ok(super::lifecycle_records::LifecycleFooters::parse(bytes)?
        .get(MAGIC)
        .is_some())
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
                    .find_team_by_id(row.team_instance_id)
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
    SaveLoadError::Corrupted("invalid exact original Garrison Team identity capsule".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capsule(rows: &[ObjectGarrisonOriginalTeamSnapshot]) -> Vec<u8> {
        let payload = bincode_legacy::serialize(rows).unwrap();
        let mut bytes = payload.clone();
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(MAGIC);
        bytes
    }

    fn row(object_id: u32) -> ObjectGarrisonOriginalTeamSnapshot {
        ObjectGarrisonOriginalTeamSnapshot {
            object_id: ObjectId(object_id),
            team_instance_id: object_id + 10,
            team_instance_name: format!("Team{object_id}"),
        }
    }

    #[test]
    fn capsule_requires_complete_payload_and_unique_sorted_object_rows() {
        let rows = [row(1), row(2)];
        assert_eq!(rows_from_lifecycle_tail(&capsule(&rows)).unwrap(), rows);

        let mut truncated = capsule(&rows);
        truncated.drain(..1);
        assert!(rows_from_lifecycle_tail(&truncated).is_err());

        let duplicate = capsule(&[row(1), row(1)]);
        assert!(rows_from_lifecycle_tail(&duplicate).is_err());

        let unordered = capsule(&[row(2), row(1)]);
        assert!(rows_from_lifecycle_tail(&unordered).is_err());
    }
    #[test]
    fn typed_capsule_validation_rejects_bad_version_and_malformed_rows() {
        let rows = [row(1), row(2)];
        let typed = typed_capsule(&rows).unwrap();
        validate_typed_capsule(typed.frame_version, &typed.payload).unwrap();
        assert!(validate_typed_capsule(2, &typed.payload).is_err());
        let mut invalid_rows = typed.payload.clone();
        invalid_rows[0].team_instance_id = 0;
        assert!(validate_typed_capsule(1, &invalid_rows).is_err());
        assert!(typed_capsule(&[row(1), row(1)]).is_err());
    }

    #[test]
    fn detached_legacy_gots_remains_readable_as_a_migration_aid() {
        let source = GameLogic::new();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        snapshot.lifecycle_footers.garrison_team_identity = None;
        let mut legacy = Vec::new();
        append_to_lifecycle_tail(&mut legacy, &source).unwrap();
        snapshot.lifecycle_tail.splice(0..0, legacy);

        let mut receiving = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap();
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
            .payload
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
