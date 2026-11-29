//! Object.cpp:4248 transfers the current layer separately from destination.
use super::ObjectSnapshot;
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap, HashSet};

const TAG: &[u8; 4] = b"OLYR";
const VERSION: u32 = 1;
const GROUND: u8 = 1;
const LAST_LAYER: u8 = 15;
const ROW_SIZE: usize = 5;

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

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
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
    let payload = encode_typed_payload(&records)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// Re-encode typed rows in the exact legacy body: five bytes per row
/// (`u32 object_id` then `u8 layer`) with no count word. The outer record
/// length is the sole boundary.
pub(super) fn encode_typed_payload(
    records: &[ObjectLayerRecordSnapshot],
) -> SaveLoadResult<Vec<u8>> {
    let byte_len = records
        .len()
        .checked_mul(ROW_SIZE)
        .ok_or_else(|| corrupted("too many records"))?;
    let mut payload = Vec::with_capacity(byte_len);
    for record in records {
        payload.extend_from_slice(&record.object_id.0.to_le_bytes());
        payload.push(record.layer);
    }
    Ok(payload)
}

/// Decode the exact legacy fixed-row body. A partial trailing row is
/// corruption because it cannot be one complete typed row.
pub(super) fn decode_legacy_payload(
    payload: &[u8],
) -> SaveLoadResult<Vec<ObjectLayerRecordSnapshot>> {
    if payload.len() % ROW_SIZE != 0 {
        return Err(corrupted("invalid record length"));
    }
    Ok(payload
        .chunks_exact(ROW_SIZE)
        .map(|row| ObjectLayerRecordSnapshot {
            object_id: ObjectId(u32::from_le_bytes(row[..4].try_into().unwrap())),
            layer: row[4],
        })
        .collect())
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
        Some(_) => return Err(corrupted("invalid typed Object-layer representation")),
        None => decode_legacy_payload(record.payload())?,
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
    use crate::save_load::snapshot::LifecycleRecordSnapshot;

    #[test]
    fn typed_object_layer_payload_round_trips_exact_legacy_bits() {
        let rows = vec![
            ObjectLayerRecordSnapshot {
                object_id: ObjectId(0x1020_3040),
                layer: 15,
            },
            ObjectLayerRecordSnapshot {
                object_id: ObjectId(7),
                layer: 2,
            },
        ];
        let mut expected = 0x1020_3040u32.to_le_bytes().to_vec();
        expected.push(15);
        expected.extend_from_slice(&7u32.to_le_bytes());
        expected.push(2);

        assert_eq!(encode_typed_payload(&rows).unwrap(), expected);
        assert_eq!(decode_legacy_payload(&expected).unwrap(), rows);
        assert!(decode_legacy_payload(&expected[..expected.len() - 1]).is_err());

        let snapshot = LifecycleRecordSnapshot::object_layers(VERSION, rows);
        let mut legacy_body = VERSION.to_le_bytes().to_vec();
        legacy_body.extend_from_slice(&(expected.len() as u32).to_le_bytes());
        legacy_body.extend_from_slice(&expected);
        assert_eq!(snapshot.legacy_body().unwrap(), legacy_body);
    }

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
        assert!(error.to_string().contains("duplicate object layer"), "{error}");
        assert_eq!(receiving.frame, 913);
        assert!(receiving.objects.registered_is_empty());
    }
}
