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

    #[test]
    fn manager_tracks_infrastructure() {
        let mut manager = ResourceGatheringManager::new();
        assert!(!manager.has_supply_infrastructure());

        manager.add_supply_center(10);
        manager.add_supply_center(10); // C++ appends duplicate IDs
        manager.add_supply_warehouse(20);

        assert_eq!(manager.get_center_count(), 2);
        assert_eq!(manager.get_warehouse_count(), 1);
        assert!(manager.has_supply_infrastructure());

        manager.remove_supply_center(10);
        manager.remove_supply_warehouse(20);
        assert!(!manager.has_supply_infrastructure());
    }

    #[test]
    fn best_warehouse_respects_cost_and_range() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(100)
            .with_object(200)
            .with_distance(1, 100, 60.0)
            .with_distance(1, 200, 15.0)
            .with_scan_distance(1, 50.0);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_warehouse(100);
        manager.add_supply_warehouse(200);

        // Warehouse 100 is outside scan range; 200 should be selected.
        assert_eq!(manager.find_best_supply_warehouse(1, &world), Some(200));
    }

    #[test]
    fn best_warehouse_rejects_scan_distance_boundary() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(100)
            .with_object(200)
            .with_distance(1, 100, 50.0)
            .with_distance(1, 200, 49.0)
            .with_scan_distance(1, 50.0);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_warehouse(100);
        manager.add_supply_warehouse(200);

        assert_eq!(manager.find_best_supply_warehouse(1, &world), Some(200));
    }

    #[test]
    fn preferred_dock_overrides() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(300)
            .with_object(400)
            .with_distance(1, 300, 80.0)
            .with_distance(1, 400, 10.0)
            .with_preferred(1, 300);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_warehouse(300);
        manager.add_supply_warehouse(400);

        assert_eq!(manager.find_best_supply_warehouse(1, &world), Some(300));
    }

    #[test]
    fn invalid_entries_are_pruned() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(900)
            .with_distance(1, 900, 10.0);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_warehouse(800); // Does not exist -> removed
        manager.add_supply_warehouse(900);

        assert_eq!(manager.find_best_supply_warehouse(1, &world), Some(900));
        assert_eq!(manager.get_warehouse_count(), 1);
    }

    #[test]
    fn best_center_matches_lowest_cost() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(500)
            .with_object(600)
            .with_distance(1, 500, 25.0)
            .with_distance(1, 600, 5.0);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_center(500);
        manager.add_supply_center(600);

        assert_eq!(manager.find_best_supply_center(1, &world), Some(600));
    }

    #[test]
    fn center_preferred_override_respected() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(700)
            .with_object(710)
            .with_distance(1, 700, 3.0)
            .with_distance(1, 710, 30.0)
            .with_preferred(1, 710);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_center(700);
        manager.add_supply_center(710);

        assert_eq!(manager.find_best_supply_center(1, &world), Some(710));
    }

    #[test]
    fn blocked_transfer_and_clearance_skip_candidate() {
        let world = FakeWorld::new()
            .with_object(1)
            .with_object(800)
            .with_object(810)
            .with_distance(1, 800, 5.0)
            .with_distance(1, 810, 7.0)
            .with_blocked_transfer(1, 800)
            .with_clearance(810, 1, false);

        let mut manager = ResourceGatheringManager::new();
        manager.add_supply_center(800);
        manager.add_supply_center(810);

        assert_eq!(manager.find_best_supply_center(1, &world), None);
    }
}
