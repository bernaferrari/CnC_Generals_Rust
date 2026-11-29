//! GameLogic.cpp:4699-4786 transfers Objects in global-list order. Loading
//! recreates them in that order; registerObject prepends each new Object.
//! Keep this order independent of the ID lookup table and native map encoding.
use super::lifecycle_records::{LifecycleRecordPayload, LifecycleRecords};
use super::ObjectSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap, HashSet};

const TAG: &[u8; 4] = b"OLST";
const VERSION: u32 = 1;

pub(super) struct Decoded {
    pub saved_order: Option<Vec<ObjectId>>,
}

pub(super) fn append(bytes: &mut Vec<u8>, world: &GameLogic) -> SaveLoadResult<()> {
    let ids: Vec<_> = world.objects.ordered_ids().to_vec();
    let payload = encode_typed_payload(&ids)?;
    let length = u32::try_from(payload.len()).map_err(corrupted)?;
    bytes.extend_from_slice(TAG);
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(())
}

/// Re-encode typed IDs in the exact legacy sequence of little-endian u32
/// words. Unlike a bincode `Vec`, the legacy body has no element-count word;
/// the outer record length is the sole boundary.
pub(super) fn encode_typed_payload(order: &[ObjectId]) -> SaveLoadResult<Vec<u8>> {
    let byte_len = order
        .len()
        .checked_mul(4)
        .ok_or_else(|| corrupted("list too large"))?;
    let mut payload = Vec::with_capacity(byte_len);
    for id in order {
        payload.extend_from_slice(&id.0.to_le_bytes());
    }
    Ok(payload)
}

/// Decode the legacy sequence of little-endian u32 object IDs. A partial
/// trailing word is corruption because it cannot be one complete typed row.
pub(super) fn decode_legacy_payload(payload: &[u8]) -> SaveLoadResult<Vec<ObjectId>> {
    if payload.len() % 4 != 0 {
        return Err(corrupted("invalid list length"));
    }
    Ok(payload
        .chunks_exact(4)
        .map(|word| ObjectId(u32::from_le_bytes(word.try_into().unwrap())))
        .collect())
}

/// Validate object-independent typed shape before any receiving world is
/// mutated. Coverage against the object roster remains world-scoped validation.
pub(super) fn validate_typed_payload(order: &[ObjectId]) -> SaveLoadResult<()> {
    let mut seen = HashSet::with_capacity(order.len());
    for id in order {
        if id.0 == 0 || !seen.insert(*id) {
            return Err(corrupted("invalid or duplicate object"));
        }
    }
    Ok(())
}

/// The tagged-record index owns framing, versioning and duplicate rejection;
/// never search inside an opaque module payload for a tag: its bytes may
/// legitimately contain these letters.
pub(super) fn decode(records: &LifecycleRecords) -> SaveLoadResult<Decoded> {
    let Some(record) = records.get(TAG) else {
        return Ok(Decoded { saved_order: None });
    };
    if record.version() != VERSION {
        return Err(corrupted("invalid version"));
    }
    let saved_order = match record.typed_payload() {
        Some(LifecycleRecordPayload::ObjectOrder(order)) => order.clone(),
        Some(_) => return Err(corrupted("invalid typed Object-order representation")),
        None => decode_legacy_payload(record.payload())?,
    };
    Ok(Decoded {
        saved_order: Some(saved_order),
    })
}

pub(super) fn validate(
    order: Option<&[ObjectId]>,
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
    let Some(order) = order else {
        // Historical native saves did not record list order. Their former
        // sorted-ID restoration remains the explicitly limited fallback.
        return Ok(());
    };
    if order.len() != objects.len() {
        return Err(corrupted("list does not cover all object records"));
    }
    let mut seen = HashSet::with_capacity(order.len());
    for id in order {
        if id.0 == 0 || !objects.contains_key(id) || !seen.insert(*id) {
            return Err(corrupted("invalid, absent or duplicate object"));
        }
    }
    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("Object list order: {error}"))
}

#[cfg(test)]
#[path = "object_order_persist_tests.rs"]
mod tests;
