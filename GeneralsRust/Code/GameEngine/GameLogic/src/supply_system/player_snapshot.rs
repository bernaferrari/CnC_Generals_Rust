// ============================================================================
// PLAYER SUPPLY MANAGEMENT
// ============================================================================

/// Player's supply management wrapper retained for `crate::economy::EconomyManager`.
#[derive(Debug)]
pub struct PlayerSupplyManager {
    money: Money,
    resource_manager: ResourceGatheringManager,
}

impl PlayerSupplyManager {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self {
            money: Money::new(player_index, starting_money),
            resource_manager: ResourceGatheringManager::new(),
        }
    }

    pub fn get_money(&self) -> &Money {
        &self.money
    }

    pub fn get_resource_manager(&self) -> &ResourceGatheringManager {
        &self.resource_manager
    }
}
