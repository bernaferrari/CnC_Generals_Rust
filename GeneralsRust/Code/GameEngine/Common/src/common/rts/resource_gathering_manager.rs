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
