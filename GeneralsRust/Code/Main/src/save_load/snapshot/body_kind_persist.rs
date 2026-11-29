//! Saved module identity is immutable reconstruction input, not another Body.
//! The frame follows CPRJ at the structural lifecycle boundary. Old positional
//! Object/Thing records and world versions remain unchanged.
use super::lifecycle_records::LifecycleRecords;
use super::ObjectSnapshot;
use crate::game_logic::thing::BodyKind;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const TAG: &[u8; 4] = b"BDKD";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    object_id: u32,
    /// Explicit wire values: 0=legacy/unbound, 1=Active family, 2=Inactive.
    kind: u8,
}

pub(super) struct Decoded {
    pub records: Option<Vec<Record>>,
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| Record {
            object_id: id.0,
            kind: match object.thing().template.body_kind {
                None => 0,
                Some(BodyKind::Active) => 1,
                Some(BodyKind::Inactive) => 2,
                Some(BodyKind::Immortal) => 3,
                Some(BodyKind::Highlander) => 4,
            },
        })
        .collect();
    records.sort_by_key(|entry| entry.object_id);
    let payload = bincode_legacy::serialize(&records).map_err(corrupted)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// The tagged-record index owns framing; never search for a tag inside user
/// strings or positional payloads — only the indexed record can be BDKD.
pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { records: None });
    };
    if record.version() != VERSION {
        return Err(corrupted("unknown body-kind version"));
    }
    let payload = record.payload();
    let (records, consumed) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if consumed != payload.len() {
        return Err(corrupted("trailing or duplicate body-kind record"));
    }
    Ok(Decoded {
        records: Some(records),
    })
}

pub(super) fn validate(
    records: Option<&[Record]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
    world: &GameLogic,
) -> SaveLoadResult<HashMap<ObjectId, BodyKind>> {
    let Some(records) = records else {
        return Ok(HashMap::new());
    };
    if records.len() != objects.len() {
        return Err(corrupted("body-kind roster does not match saved objects"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut kinds = HashMap::new();
    for record in records {
        let id = ObjectId(record.object_id);
        let object = objects
            .get(&id)
            .ok_or_else(|| corrupted("unknown body-kind owner"))?;
        if !seen.insert(id) {
            return Err(corrupted("duplicate body-kind owner"));
        }
        let kind = match record.kind {
            0 => None,
            1 => Some(BodyKind::Active),
            2 => Some(BodyKind::Inactive),
            3 => Some(BodyKind::Immortal),
            4 => Some(BodyKind::Highlander),
            _ => return Err(corrupted("invalid body-kind value")),
        };
        if let Some(kind) = kind {
            let template = super::receiving_template::resolve(world, &object.template_name)?;
            if let Some(error) = template
                .as_deref()
                .and_then(|template| template.body_definition_error.as_ref())
            {
                return Err(corrupted(format!(
                    "receiving Body definition invalid: {error}"
                )));
            }
            if template
                .as_deref()
                .and_then(|template| template.body_kind)
                .is_some_and(|loaded| loaded != kind)
            {
                return Err(corrupted(format!(
                    "Body class differs from saved module for {}",
                    object.template_name
                )));
            }
            kinds.insert(id, kind);
        }
    }
    Ok(kinds)
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("body-kind continuation: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_bytes(bytes: &[u8]) -> SaveLoadResult<Decoded> {
        let records = LifecycleRecords::parse(bytes)?;
        decode(&records)
    }

    #[test]
    fn body_kind_frame_rejects_unknown_version_duplicate_and_truncation() {
        let source = GameLogic::new();
        let mut bytes = Vec::new();
        let boundary = bytes.len();
        append(&mut bytes, &source).unwrap();
        assert_eq!(decode_bytes(&bytes).unwrap().records.unwrap().len(), 0);
        // A complete tag with any truncation is corruption; a partial tag
        // simply means the record was never written.
        for length in boundary + 4..bytes.len() {
            assert!(decode_bytes(&bytes[..length]).is_err(), "truncation {length}");
        }
        let mut unknown = bytes.clone();
        unknown[boundary + 4..boundary + 8].copy_from_slice(&2u32.to_le_bytes());
        assert!(decode_bytes(&unknown).is_err());
        let mut duplicate = bytes.clone();
        duplicate.extend_from_slice(&bytes[boundary..]);
        assert!(decode_bytes(&duplicate).is_err());
    }

    #[test]
    fn body_kind_roster_rejects_missing_duplicate_unknown_and_invalid_owners() {
        use crate::game_logic::{Team, ThingTemplate};
        let mut world = GameLogic::new();
        world
            .templates
            .insert("BodyRoster".into(), ThingTemplate::new("BodyRoster"));
        let id = world
            .create_object("BodyRoster", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let snapshot = super::super::SnapshotBuilder::new()
            .create_world_snapshot(&world)
            .unwrap();
        let valid = [Record {
            object_id: id.0,
            kind: 0,
        }];
        assert!(
            validate(Some(&valid), &snapshot.objects, &world)
                .unwrap()
                .is_empty()
        );
        for malformed in [
            Vec::new(),
            vec![Record {
                object_id: id.0,
                kind: 5,
            }],
            vec![Record {
                object_id: id.0 + 10,
                kind: 0,
            }],
            vec![
                Record {
                    object_id: id.0,
                    kind: 0,
                },
                Record {
                    object_id: id.0,
                    kind: 0,
                },
            ],
        ] {
            assert!(validate(Some(&malformed), &snapshot.objects, &world).is_err());
        }
        // An absent frame is an explicitly supported old save, distinct from
        // an incomplete framed roster. It does not manufacture a module kind.
        assert!(
            validate(None, &snapshot.objects, &world)
                .unwrap()
                .is_empty()
        );
    }
}
