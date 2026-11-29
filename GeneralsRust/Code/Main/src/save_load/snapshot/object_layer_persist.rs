//! Object.cpp:4248 transfers the current layer separately from destination.
use super::lifecycle_records::LifecycleRecords;
use super::ObjectSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap};

const TAG: &[u8; 4] = b"OLYR";
const VERSION: u32 = 1;
const GROUND: u8 = 1;
const LAST_LAYER: u8 = 15;
const ROW_SIZE: usize = 5;

pub(super) struct Record {
    id: ObjectId,
    layer: u8,
}

pub(super) struct Decoded {
    pub records: Option<Vec<Record>>,
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let mut records = Vec::new();
    for (id, object) in world.objects.registered() {
        if object.pathfind_layer > LAST_LAYER {
            return Err(corrupted("invalid current layer"));
        }
        if object.pathfind_layer != GROUND {
            records.push((*id, object.pathfind_layer));
        }
    }
    records.sort_unstable_by_key(|(id, _)| *id);
    let length = records
        .len()
        .checked_mul(ROW_SIZE)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| corrupted("too many records"))?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    for (id, layer) in records {
        bytes.extend_from_slice(&id.0.to_le_bytes());
        bytes.push(layer);
    }
    Ok(())
}

pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { records: None });
    };
    let payload = record.payload();
    if record.version() != VERSION || payload.len() % ROW_SIZE != 0 {
        return Err(corrupted("invalid version or record length"));
    }
    let records = payload
        .chunks_exact(ROW_SIZE)
        .map(|row| Record {
            id: ObjectId(u32::from_le_bytes(row[..4].try_into().unwrap())),
            layer: row[4],
        })
        .collect();
    Ok(Decoded {
        records: Some(records),
    })
}

pub(super) fn validate(
    records: Option<&[Record]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<HashMap<ObjectId, u8>> {
    let mut layers = HashMap::new();
    let Some(records) = records else {
        return Ok(layers);
    };
    for record in records {
        if record.id.0 == 0
            || !objects.contains_key(&record.id)
            || record.layer > LAST_LAYER
            || layers.insert(record.id, record.layer).is_some()
        {
            return Err(corrupted("invalid, duplicate or missing object layer"));
        }
    }
    Ok(layers)
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("Object current layer: {error}"))
}
