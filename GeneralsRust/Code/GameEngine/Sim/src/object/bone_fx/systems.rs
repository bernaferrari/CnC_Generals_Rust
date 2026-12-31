//! BoneFXUpdate.cpp:412–435, 464–472, 560–609. Save the ordered IDs,
//! never the authority to destroy a system in a particular client.
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Weak};

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BoneFxSystems {
    ids: Vec<u32>,
    #[serde(skip)]
    generation: Weak<()>,
}

impl Clone for BoneFxSystems {
    fn clone(&self) -> Self {
        // A query or snapshot observes IDs without sharing retirement rights.
        Self {
            ids: self.ids.clone(),
            generation: Weak::new(),
        }
    }
}

impl BoneFxSystems {
    pub fn ids(&self) -> &[u32] {
        &self.ids
    }

    /// Called only after creation succeeds. A reset or a detached copy
    /// cannot promote its old IDs into the new generation.
    pub fn record(&mut self, generation: &Arc<()>, id: u32) {
        let current = Arc::downgrade(generation);
        if !self.generation.ptr_eq(&current) {
            self.ids.clear();
            self.generation = current;
        }
        self.ids.push(id);
    }

    /// The receiving client checks archive membership and attachment.
    pub fn restore(&mut self, generation: &Arc<()>, mut accepts: impl FnMut(u32) -> bool) {
        self.ids.retain(|&id| accepts(id));
        self.generation = Arc::downgrade(generation);
    }

    /// Only the client holds the strong generation key. An ID, even with a
    /// matching object ID, is insufficient after reset or in a peer world.
    pub fn into_ids_for(self, generation: &Arc<()>) -> Vec<u32> {
        if self.generation.ptr_eq(&Arc::downgrade(generation)) {
            self.ids
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_order_survives_but_authority_only_moves() {
        let owner = Arc::new(());
        let mut systems = BoneFxSystems::default();
        for id in [9, 2, 7] {
            systems.record(&owner, id);
        }
        let wire = serde_json::to_string(&systems).unwrap();
        assert_eq!(wire, "[9,2,7]");
        let loaded: BoneFxSystems = serde_json::from_str(&wire).unwrap();
        for detached in [systems.clone(), loaded] {
            assert_eq!(detached.ids(), [9, 2, 7]);
            assert!(detached.into_ids_for(&owner).is_empty());
        }
        let moved = std::mem::take(&mut systems);
        assert!(systems.ids().is_empty());
        assert_eq!(moved.into_ids_for(&owner), [9, 2, 7]);
    }

    #[test]
    fn reuse_does_not_keep_a_manager_alive_or_adopt_detached_ids() {
        let mut systems = BoneFxSystems::default();
        let first = Arc::new(());
        systems.record(&first, 1);
        let old = Arc::downgrade(&first);
        drop(first);
        assert!(old.upgrade().is_none());
        let next = Arc::new(());
        systems.record(&next, 2);
        let mut query = systems.clone();
        query.record(&next, 3);
        assert_eq!(query.into_ids_for(&next), [3]);
        assert_eq!(systems.into_ids_for(&next), [2]);
    }
}
