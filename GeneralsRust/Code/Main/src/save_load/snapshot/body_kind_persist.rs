//! Saved module identity is immutable reconstruction input, not another Body.
//! The frame follows CPRJ at the structural lifecycle boundary. Old positional
//! Object/Thing records and world versions remain unchanged.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::ObjectSnapshot;
use crate::game_logic::thing::BodyKind;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const TAG: &[u8; 4] = b"BDKD";
const VERSION: u32 = 1;

/// Schema-69 typed Body module class. The legacy byte payload used numeric
/// wire values; typed storage makes invalid class values unrepresentable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyKindSnapshot {
    Active,
    Inactive,
    Immortal,
    Highlander,
}

/// One saved Object/Body module association. `None` is the legacy unbound
/// value (legacy wire value zero), distinct from every module class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BodyKindRecordSnapshot {
    pub object_id: ObjectId,
    pub kind: Option<BodyKindSnapshot>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    object_id: u32,
    /// Explicit wire values: 0=legacy/unbound, 1=Active family, 2=Inactive.
    kind: u8,
}

pub(super) struct Decoded {
    pub records: Option<Vec<BodyKindRecordSnapshot>>,
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let records = capture_typed_records(world);
    let payload = encode_typed_payload(&records)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

fn capture_typed_records(world: &GameLogic) -> Vec<BodyKindRecordSnapshot> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| BodyKindRecordSnapshot {
            object_id: *id,
            kind: object
                .thing()
                .template
                .body_kind
                .map(snapshot_kind),
        })
        .collect();
    records.sort_by_key(|entry| entry.object_id);
    records
}

fn snapshot_kind(kind: BodyKind) -> BodyKindSnapshot {
    match kind {
        BodyKind::Active => BodyKindSnapshot::Active,
        BodyKind::Inactive => BodyKindSnapshot::Inactive,
        BodyKind::Immortal => BodyKindSnapshot::Immortal,
        BodyKind::Highlander => BodyKindSnapshot::Highlander,
    }
}

fn runtime_kind(kind: BodyKindSnapshot) -> BodyKind {
    match kind {
        BodyKindSnapshot::Active => BodyKind::Active,
        BodyKindSnapshot::Inactive => BodyKind::Inactive,
        BodyKindSnapshot::Immortal => BodyKind::Immortal,
        BodyKindSnapshot::Highlander => BodyKind::Highlander,
    }
}

fn legacy_kind(kind: Option<BodyKindSnapshot>) -> u8 {
    match kind {
        None => 0,
        Some(BodyKindSnapshot::Active) => 1,
        Some(BodyKindSnapshot::Inactive) => 2,
        Some(BodyKindSnapshot::Immortal) => 3,
        Some(BodyKindSnapshot::Highlander) => 4,
    }
}

fn decode_legacy_kind(kind: u8) -> SaveLoadResult<Option<BodyKindSnapshot>> {
    match kind {
        0 => Ok(None),
        1 => Ok(Some(BodyKindSnapshot::Active)),
        2 => Ok(Some(BodyKindSnapshot::Inactive)),
        3 => Ok(Some(BodyKindSnapshot::Immortal)),
        4 => Ok(Some(BodyKindSnapshot::Highlander)),
        _ => Err(corrupted("invalid body-kind value")),
    }
}

/// Re-encode typed rows in the exact legacy `Vec<Record>` bincode body used
/// by the positional migration boundary and the direct-Xfer mirror.
pub(super) fn encode_typed_payload(
    records: &[BodyKindRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let legacy: Vec<_> = records
        .iter()
        .map(|record| Record {
            object_id: record.object_id.0,
            kind: legacy_kind(record.kind),
        })
        .collect();
    bincode_legacy::serialize(&legacy).map_err(corrupted)
}

/// Decode the exact legacy payload: a bincode fixed-int `Vec` of
/// `(u32 object_id, u8 kind)` rows. Trailing bytes and unknown numeric kinds
/// are corruption before the typed representation is produced.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<BodyKindRecordSnapshot>> {
    let (records, consumed): (Vec<Record>, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy()).map_err(corrupted)?;
    if consumed != payload.len() {
        return Err(corrupted("trailing or duplicate body-kind record"));
    }
    records
        .into_iter()
        .map(|record| {
            Ok(BodyKindRecordSnapshot {
                object_id: ObjectId(record.object_id),
                kind: decode_legacy_kind(record.kind)?,
            })
        })
        .collect()
}

/// Validate the object-independent shape of typed rows. Object coverage and
/// receiving-template compatibility still require the world-scoped validation
/// in `validate` below.
pub(super) fn validate_typed_payload(records: &[BodyKindRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = std::collections::HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate body-kind owner"));
        }
    }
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
    let records = match record.typed_payload() {
        Some(LifecycleRecordPayload::BodyKinds(records)) => records.clone(),
        Some(_) => return Err(corrupted("invalid typed body-kind representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    Ok(Decoded {
        records: Some(records),
    })
}

pub(super) fn validate(
    records: Option<&[BodyKindRecordSnapshot]>,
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
        let id = record.object_id;
        let object = objects
            .get(&id)
            .ok_or_else(|| corrupted("unknown body-kind owner"))?;
        if !seen.insert(id) {
            return Err(corrupted("duplicate body-kind owner"));
        }
        if let Some(kind) = record.kind.map(runtime_kind) {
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
    fn typed_body_kind_payload_round_trips_exact_legacy_bits() {
        let rows = vec![
            BodyKindRecordSnapshot {
                object_id: ObjectId(0x1020_3040),
                kind: None,
            },
            BodyKindRecordSnapshot {
                object_id: ObjectId(7),
                kind: Some(BodyKindSnapshot::Highlander),
            },
        ];
        let mut expected = 2u64.to_le_bytes().to_vec();
        expected.extend_from_slice(&0x1020_3040u32.to_le_bytes());
        expected.push(0);
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.push(4);
        let encoded = encode_typed_payload(&rows).unwrap();
        assert_eq!(encoded, expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
    }

    #[test]
    fn legacy_body_kind_payload_rejects_trailing_bytes_and_unknown_kind() {
        let valid = encode_typed_payload(&[BodyKindRecordSnapshot {
            object_id: ObjectId(1),
            kind: Some(BodyKindSnapshot::Active),
        }])
        .unwrap();
        let mut trailing = valid.clone();
        trailing.push(0);
        assert!(decode_legacy_payload(&trailing).is_err());
        let mut invalid = valid;
        *invalid.last_mut().unwrap() = 5;
        assert!(decode_legacy_payload(&invalid).is_err());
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
        let valid = [BodyKindRecordSnapshot {
            object_id: id,
            kind: None,
        }];
        assert!(
            validate(Some(&valid), &snapshot.objects, &world)
                .unwrap()
                .is_empty()
        );
        for malformed in [
            Vec::new(),
            vec![BodyKindRecordSnapshot {
                object_id: ObjectId(id.0 + 10),
                kind: None,
            }],
            vec![
                BodyKindRecordSnapshot {
                    object_id: id,
                    kind: None,
                },
                BodyKindRecordSnapshot {
                    object_id: id,
                    kind: None,
                },
            ],
        ] {
            assert!(validate(Some(&malformed), &snapshot.objects, &world).is_err());
        }
        assert!(
            validate_typed_payload(&[BodyKindRecordSnapshot {
                object_id: ObjectId(0),
                kind: None,
            }])
            .is_err()
        );
        // An absent frame is an explicitly supported old save, distinct from
        // an incomplete framed roster. It does not manufacture a module kind.
        assert!(
            validate(None, &snapshot.objects, &world)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn malformed_typed_body_kind_rejects_before_receiver_mutation() {
        use crate::game_logic::{Team, ThingTemplate};
        let mut source = GameLogic::new();
        source
            .templates
            .insert("BodyRoster".into(), ThingTemplate::new("BodyRoster"));
        source
            .create_object("BodyRoster", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .body_kinds
            .as_mut()
            .expect("typed BDKD record");
        let LifecycleRecordPayload::BodyKinds(rows) = &mut record.payload else {
            panic!("schema-69 BDKD payload must be typed rows");
        };
        rows.push(rows[0]);

        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("body-kind"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
