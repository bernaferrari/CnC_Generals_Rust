//! Resolve saved Object containment before retiring the receiving roster.

use super::ObjectSnapshot;
use crate::game_logic::ObjectId;
use crate::save_load::{SaveLoadError, SaveLoadResult};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(super) fn resolve_parents(
    objects: &BTreeMap<ObjectId, ObjectSnapshot>,
) -> SaveLoadResult<HashMap<ObjectId, ObjectId>> {
    let mut parents = HashMap::new();
    // OpenContain::loadPostProcess restores its ordered list and sets the
    // reverse references for its ordinary passengers.
    for (container, object) in objects {
        for child in &object.contained_objects {
            if !objects.contains_key(child) {
                return Err(SaveLoadError::Corrupted(format!(
                    "contained item {child} has no saved Object"
                )));
            }
            if parents.insert(*child, *container).is_some() {
                return Err(SaveLoadError::Corrupted(format!(
                    "contained item {child} appears more than once in saved rosters"
                )));
            }
        }
    }
    // Object::loadPostProcess also resolves its independent contained-by
    // pointer. A Helix portable structure has this pointer without a seat.
    for (id, object) in objects {
        if let Some(container) = object.container_object
            && objects.contains_key(&container)
        {
            parents.entry(*id).or_insert(container);
        }
    }

    let mut done = HashSet::new();
    let mut active = HashSet::new();
    for root in parents.keys().copied() {
        let mut current = root;
        while !done.contains(&current) {
            if !active.insert(current) {
                return Err(SaveLoadError::Corrupted(
                    "saved contained-item roster contains a cycle".into(),
                ));
            }
            let Some(parent) = parents.get(&current) else {
                break;
            };
            current = *parent;
        }
        done.extend(active.drain());
    }
    Ok(parents)
}
