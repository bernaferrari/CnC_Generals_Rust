//! Resource Gathering Manager
//!
//! The part of a Player's brain that keeps track of all Resource type Objects and makes
//! gathering type decisions based on them.

use std::collections::VecDeque;

/// Object ID type for tracking game objects
pub type ObjectId = u32;

/// Resource gathering manager
///
/// Manages supply centers and warehouses for efficient resource collection.
/// Helps harvesters find the best places to collect and deposit resources.
pub struct ResourceGatheringManager {
    /// List of supply warehouse object IDs
    supply_warehouses: VecDeque<ObjectId>,
    /// List of supply center object IDs  
    supply_centers: VecDeque<ObjectId>,
}

impl ResourceGatheringManager {
    /// Create a new ResourceGatheringManager
    pub fn new() -> Self {
        Self {
            supply_warehouses: VecDeque::new(),
            supply_centers: VecDeque::new(),
        }
    }

    /// Add a supply center to the manager
    pub fn add_supply_center(&mut self, center_id: ObjectId) {
        self.supply_centers.push_back(center_id);
    }

    /// Add a supply warehouse to the manager
    pub fn add_supply_warehouse(&mut self, warehouse_id: ObjectId) {
        self.supply_warehouses.push_back(warehouse_id);
    }

    /// Get all supply warehouse IDs
    pub fn get_supply_warehouses(&self) -> &VecDeque<ObjectId> {
        &self.supply_warehouses
    }

    /// Get all supply center IDs
    pub fn get_supply_centers(&self) -> &VecDeque<ObjectId> {
        &self.supply_centers
    }

    /// Clear all tracked objects
    pub fn clear(&mut self) {
        self.supply_warehouses.clear();
        self.supply_centers.clear();
    }

    // Private helper methods

}

impl Default for ResourceGatheringManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    struct FakeWorld {
        existing: HashSet<ObjectId>,
        distances: HashMap<(ObjectId, ObjectId), f32>,
        transfer: HashSet<(ObjectId, ObjectId)>,
        clear: HashSet<(ObjectId, ObjectId)>,
        preferred: HashMap<ObjectId, ObjectId>,
        scan_distance: HashMap<ObjectId, f32>,
    }

    impl FakeWorld {
        fn new() -> Self {
            Self {
                existing: HashSet::new(),
                distances: HashMap::new(),
                transfer: HashSet::new(),
                clear: HashSet::new(),
                preferred: HashMap::new(),
                scan_distance: HashMap::new(),
            }
        }

        fn with_object(mut self, id: ObjectId) -> Self {
            self.existing.insert(id);
            self
        }

        fn with_distance(mut self, from: ObjectId, to: ObjectId, distance: f32) -> Self {
            self.distances.insert((from, to), distance * distance);
            self.transfer.insert((from, to));
            self.clear.insert((to, from));
            self
        }

        fn with_preferred(mut self, query: ObjectId, dock: ObjectId) -> Self {
            self.preferred.insert(query, dock);
            self
        }

        fn with_scan_distance(mut self, query: ObjectId, distance: f32) -> Self {
            self.scan_distance.insert(query, distance);
            self
        }

        fn with_blocked_transfer(mut self, from: ObjectId, to: ObjectId) -> Self {
            self.transfer.remove(&(from, to));
            self
        }

        fn with_clearance(mut self, dest: ObjectId, query: ObjectId, is_clear: bool) -> Self {
            if is_clear {
                self.clear.insert((dest, query));
            } else {
                self.clear.remove(&(dest, query));
            }
            self
        }
    }

}
