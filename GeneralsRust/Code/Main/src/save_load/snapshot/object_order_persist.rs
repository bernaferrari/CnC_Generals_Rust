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

pub(super) fn validate(
    order: &[ObjectId],
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<()> {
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
