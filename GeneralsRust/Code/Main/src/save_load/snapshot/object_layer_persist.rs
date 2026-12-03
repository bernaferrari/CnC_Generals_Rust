//! Object.cpp:4248 transfers the current layer separately from destination.
use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecordSnapshot, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap, HashSet};

const TAG: &[u8; 4] = b"OLYR";
const VERSION: u32 = 1;
const GROUND: u8 = 1;
const LAST_LAYER: u8 = 15;

/// Schema-70 typed current pathing layer row. Ground objects are omitted by
/// the owner capture; non-ground rows preserve the C++ byte-valued layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ObjectLayerRecordSnapshot {
    pub object_id: ObjectId,
    pub layer: u8,
}

pub(super) struct Decoded {
    pub records: Option<Vec<ObjectLayerRecordSnapshot>>,
}

pub(super) fn capture_record(world: &GameLogic) -> SaveLoadResult<LifecycleRecordSnapshot> {
    let mut records = Vec::new();
    for (id, object) in world.objects.registered() {
        if object.pathfind_layer > LAST_LAYER {
            return Err(corrupted("invalid current layer"));
        }
        if object.pathfind_layer != GROUND {
            records.push(ObjectLayerRecordSnapshot {
                object_id: *id,
                layer: object.pathfind_layer,
            });
        }
    }
    records.sort_unstable_by_key(|record| record.object_id);
    Ok(LifecycleRecordSnapshot::object_layers(VERSION, records))
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Object-roster coverage remains world-scoped validation below.
pub(super) fn validate_typed_payload(records: &[ObjectLayerRecordSnapshot]) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(records.len());
    for record in records {
        if record.object_id.0 == 0 || record.layer > LAST_LAYER || !seen.insert(record.object_id) {
            return Err(corrupted("invalid or duplicate object layer"));
        }
    }
    Ok(())
}

pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { records: None });
    };
    if record.version() != VERSION {
        return Err(corrupted("invalid version"));
    }
    let records = match record.typed_payload() {
        Some(LifecycleRecordPayload::ObjectLayers(records)) => records.clone(),
        _ => return Err(corrupted("invalid typed Object-layer representation")),
    };
    Ok(Decoded {
        records: Some(records),
    })
}

pub(super) fn validate(
    records: Option<&[ObjectLayerRecordSnapshot]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<HashMap<ObjectId, u8>> {
    let mut layers = HashMap::new();
    let Some(records) = records else {
        return Ok(layers);
    };
    for record in records {
        if record.object_id.0 == 0
            || !objects.contains_key(&record.object_id)
            || record.layer > LAST_LAYER
            || layers.insert(record.object_id, record.layer).is_some()
        {
            return Err(corrupted("invalid, duplicate or missing object layer"));
        }
    }
    Ok(layers)
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("Object current layer: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_typed_object_layers_reject_before_receiver_mutation() {
        use crate::game_logic::{Team, ThingTemplate};
        let mut source = GameLogic::new();
        source
            .templates
            .insert("LayerOwner".into(), ThingTemplate::new("LayerOwner"));
        let id = source
            .create_object("LayerOwner", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        source.host_object_mut(id).unwrap().pathfind_layer = 3;
        let builder = super::super::SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let record = snapshot
            .lifecycle_records
            .object_layers
            .as_mut()
            .expect("typed OLYR record");
        let LifecycleRecordPayload::ObjectLayers(rows) = &mut record.payload else {
            panic!("schema-70 OLYR payload must be typed rows");
        };
        rows.push(rows[0]);

        let mut receiving = GameLogic::new();
        receiving.frame = 913;
        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();
        assert!(
            error.to_string().contains("duplicate object layer"),
            "{error}"
        );
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
