use super::*;
use serde::{Deserialize, Serialize};

/// Resource types in the game
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResourceType {
    Supplies,
    Power,
}

/// Resource source (supply stashes, etc.)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceSource {
    pub resource_type: ResourceType,
    pub amount_remaining: u32,
    pub max_amount: u32,
    pub gatherers: Vec<ObjectId>,
    pub max_gatherers: usize,
}

impl ResourceSource {
    pub fn new(resource_type: ResourceType, amount: u32) -> Self {
        Self {
            resource_type,
            amount_remaining: amount,
            max_amount: amount,
            gatherers: Vec::new(),
            max_gatherers: 3, // Max 3 gatherers per source
        }
    }

    pub fn gather(&mut self, amount: u32) -> u32 {
        let gathered = amount.min(self.amount_remaining);
        self.amount_remaining -= gathered;
        gathered
    }

    pub fn is_depleted(&self) -> bool {
        self.amount_remaining == 0
    }

}

/// Resource management system
pub struct ResourceManager {
    pub supply_sources: HashMap<ObjectId, ResourceSource>,
}

impl ResourceManager {
    pub fn new() -> Self {
        Self {
            supply_sources: HashMap::new(),
        }
    }

}

impl Default for ResourceManager {
    fn default() -> Self {
        Self::new()
    }
}
