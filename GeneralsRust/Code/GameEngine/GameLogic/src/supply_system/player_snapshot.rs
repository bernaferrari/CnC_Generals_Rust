// ============================================================================
// PLAYER SUPPLY MANAGEMENT
// ============================================================================

/// Player's supply management system
#[derive(Debug)]
pub struct PlayerSupplyManager {
    /// Player's money account
    money: Money,
    /// Resource gathering manager
    resource_manager: ResourceGatheringManager,
    /// Supply box value (can be modified by upgrades)
    supply_box_value: u32,
    /// Player's faction
    faction: Faction,
    /// Supply piles accessible to this player
    supply_piles: Vec<SupplyPile>,
    /// USA: Supply drop zones
    supply_drop_zones: Vec<SupplyDropZone>,
    /// China: Hacker income sources
    hacker_incomes: Vec<HackerIncome>,
    /// GLA: Black market income
    black_market: Option<BlackMarketIncome>,
}

impl PlayerSupplyManager {
    pub fn new(player_index: PlayerIndex, starting_money: u32) -> Self {
        Self::new_with_faction(player_index, starting_money, Faction::USA)
    }

    pub fn new_with_faction(
        player_index: PlayerIndex,
        starting_money: u32,
        faction: Faction,
    ) -> Self {
        Self {
            money: Money::new(player_index, starting_money),
            resource_manager: ResourceGatheringManager::new(),
            supply_box_value: BASE_VALUE_PER_SUPPLY_BOX as u32,
            faction,
            supply_piles: Vec::new(),
            supply_drop_zones: Vec::new(),
            hacker_incomes: Vec::new(),
            black_market: None,
        }
    }

    pub fn get_money(&self) -> &Money {
        &self.money
    }

    pub fn get_money_mut(&mut self) -> &mut Money {
        &mut self.money
    }

    pub fn get_resource_manager(&self) -> &ResourceGatheringManager {
        &self.resource_manager
    }

    pub fn get_resource_manager_mut(&mut self) -> &mut ResourceGatheringManager {
        &mut self.resource_manager
    }

    pub fn get_supply_box_value(&self) -> u32 {
        self.supply_box_value
    }

    pub fn set_supply_box_value(&mut self, value: u32) {
        self.supply_box_value = value;
    }

    pub fn get_faction(&self) -> Faction {
        self.faction
    }

    // Supply pile management
    pub fn add_supply_pile(&mut self, pile: SupplyPile) {
        self.supply_piles.push(pile);
    }

    pub fn remove_supply_pile(&mut self, pile_id: ObjectID) {
        self.supply_piles.retain(|p| p.pile_id != pile_id);
    }

    pub fn get_supply_piles(&self) -> &[SupplyPile] {
        &self.supply_piles
    }

    pub fn get_supply_piles_mut(&mut self) -> &mut Vec<SupplyPile> {
        &mut self.supply_piles
    }

    // USA: Supply drop zone management
    pub fn add_supply_drop_zone(&mut self, zone: SupplyDropZone) {
        if self.faction == Faction::USA {
            self.supply_drop_zones.push(zone);
        }
    }

    pub fn request_supply_drop(&mut self, zone_id: ObjectID, current_frame: u32) -> u32 {
        if self.faction != Faction::USA {
            return 0;
        }

        for zone in &mut self.supply_drop_zones {
            if zone.zone_id == zone_id {
                return zone.request_drop(current_frame);
            }
        }
        0
    }

    // China: Hacker income management
    pub fn add_hacker(&mut self, hacker: HackerIncome) {
        if self.faction == Faction::China {
            self.hacker_incomes.push(hacker);
        }
    }

    pub fn remove_hacker(&mut self, hacker_id: ObjectID) {
        self.hacker_incomes.retain(|h| h.hacker_id != hacker_id);
    }

    pub fn update_hacker_income(&mut self, current_frame: u32) -> u32 {
        if self.faction != Faction::China {
            return 0;
        }

        let mut total_income = 0;
        for hacker in &mut self.hacker_incomes {
            total_income += hacker.update(current_frame);
        }
        total_income
    }

    // GLA: Black market management
    pub fn set_black_market(&mut self, market: BlackMarketIncome) {
        if self.faction == Faction::GLA {
            self.black_market = Some(market);
        }
    }

    pub fn update_black_market_income(&mut self, current_frame: u32) -> u32 {
        if self.faction != Faction::GLA {
            return 0;
        }

        if let Some(market) = &mut self.black_market {
            market.update(current_frame)
        } else {
            0
        }
    }

    pub fn upgrade_black_market(&mut self) {
        if let Some(market) = &mut self.black_market {
            market.upgrade();
        }
    }
}

// C++ parity: SupplyTruckAIUpdate saves its state machine, preferred dock,
// carried box count, and force-wanting latch. The force-busy latch is transient
// in the original class and is intentionally not serialized.

fn supply_truck_state_to_id(state: SupplyTruckState) -> u32 {
    match state {
        SupplyTruckState::Idle => ST_IDLE,
        SupplyTruckState::Busy => ST_BUSY,
        SupplyTruckState::Wanting => ST_WANTING,
        SupplyTruckState::Regrouping => ST_REGROUPING,
        SupplyTruckState::Docking => ST_DOCKING,
    }
}

fn supply_truck_state_from_id(state_id: u32) -> SupplyTruckState {
    match state_id {
        ST_BUSY => SupplyTruckState::Busy,
        ST_WANTING => SupplyTruckState::Wanting,
        ST_REGROUPING => SupplyTruckState::Regrouping,
        ST_DOCKING => SupplyTruckState::Docking,
        _ => SupplyTruckState::Idle,
    }
}

// C++ parity: WorkerAIUpdateModuleData and WorkerAIUpdate save/load


impl WorkerAIUpdate {
}
