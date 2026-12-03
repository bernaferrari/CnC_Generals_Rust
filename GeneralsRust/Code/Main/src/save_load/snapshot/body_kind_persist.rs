//! Saved module identity is immutable reconstruction input, not another Body.
//! The frame follows CPRJ at the structural lifecycle boundary. Old positional
//! Object/Thing records and world versions remain unchanged.
use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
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

pub(super) struct Decoded {
    pub records: Option<Vec<BodyKindRecordSnapshot>>,
}

pub(super) fn capture_record(world: &GameLogic) -> super::LifecycleRecordSnapshot {
    super::LifecycleRecordSnapshot::body_kinds(VERSION, capture_typed_records(world))
}

fn capture_typed_records(world: &GameLogic) -> Vec<BodyKindRecordSnapshot> {
    let mut records: Vec<_> = world
        .host_objects()
        .registered()
        .map(|(id, object)| BodyKindRecordSnapshot {
            object_id: *id,
            kind: object.thing().template.body_kind.map(snapshot_kind),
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
        _ => return Err(corrupted("invalid typed body-kind representation")),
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

    #[test]
    fn body_kind_record_rejects_an_unknown_version() {
        let mut snapshot = super::super::WorldSnapshot::default();
        snapshot.lifecycle_records.body_kinds = Some(
            super::super::LifecycleRecordSnapshot::body_kinds(99, Vec::new()),
        );
        let records = LifecycleRecords::from_typed(&snapshot.lifecycle_records).unwrap();
        assert!(decode(&records).is_err());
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
