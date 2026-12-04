//! GameLogic.cpp:4699-4786 transfers Objects in global-list order. Loading
//! recreates them in that order; registerObject prepends each new Object.
//! Keep this order independent of the ID lookup table and native map encoding.
use super::ObjectSnapshot;
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn capture_record(world: &GameLogic) -> Vec<ObjectId> {
    world.objects.ordered_ids().to_vec()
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
