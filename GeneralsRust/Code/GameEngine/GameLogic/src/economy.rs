//! Economy and Resource Management System
//!
//! This module provides a comprehensive economy system for Command & Conquer Generals Zero Hour,
//! including resource gathering, power management, supply lines, and economic analysis.
//!
//! Integrates with the supply_system module for complete supply collection gameplay.

use crate::common::{Coord3D, ObjectID, PlayerId};
use crate::supply_system::PlayerSupplyManager;
use crate::{GameLogicError, GameLogicResult};

type ObjectId = ObjectID;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Resource types in the game
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceType {
    /// Cash/Money - primary resource
    Money,
    /// Power/Electricity
    Power,
    /// Command points for unit limits
    Command,
    /// Experience points
    Experience,
    /// General's promotion points
    GeneralPoints,
}

/// Represents a continuous resource production source.
#[derive(Debug, Clone, Copy)]
pub struct ResourceProduction {
    resource: ResourceType,
    rate_per_second: f32,
    accumulated: f32,
}

/// Resource income source
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncomeSource {
    /// Unknown or unspecified source
    Unknown,
    /// Supply Center passive income
    SupplyCenter,
    /// Supply Docks passive income
    SupplyDocks,
    /// Captured supply piles
    SupplyPile,
    /// Oil derricks
    OilDerrick,
    /// Black market income
    BlackMarket,
    /// Salvage operations
    Salvage,
    /// Hacker income
    Hacker,
    /// Arms dealer sales
    ArmsDealerSales,
    /// Refunds (canceled production, sellbacks, etc.)
    Refund,
}

/// Power generation source
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerSource {
    /// Cold Fusion Reactor
    ColdFusionReactor,
    /// Nuclear Reactor
    NuclearReactor,
    /// Toxin Generator
    ToxinGenerator,
    /// Solar Panel
    SolarPanel,
    /// Wind Generator
    WindGenerator,
}

/// Resource storage for a player
#[derive(Debug, Clone)]
pub struct ResourceStorage {
    /// Current resource amounts
    pub resources: HashMap<ResourceType, i32>,
    /// Maximum storage capacity
    pub storage_capacity: HashMap<ResourceType, i32>,
    /// Income rates per second
    pub income_rates: HashMap<ResourceType, f32>,
    /// Upkeep costs per second
    pub upkeep_costs: HashMap<ResourceType, f32>,
}

/// Economic building information
#[derive(Debug, Clone)]
pub struct EconomicBuilding {
    /// Object ID of the building
    pub object_id: ObjectId,
    /// Building position
    pub position: Coord3D,
    /// Type of income this building provides
    pub income_source: Option<IncomeSource>,
    /// Type of power this building provides
    pub power_source: Option<PowerSource>,
    /// Base income rate
    pub base_income_rate: f32,
    /// Base power generation
    pub base_power_generation: f32,
    /// Current efficiency (0.0 to 1.0)
    pub efficiency: f32,
    /// Whether building is currently functional
    pub is_functional: bool,
    /// Whether building needs power to function
    pub needs_power: bool,
    /// Power consumption when active
    pub power_consumption: f32,
    /// Upgrade level
    pub upgrade_level: u32,
    /// Health percentage affecting efficiency
    pub health_percentage: f32,
}

/// Supply line connection between economic buildings
#[derive(Debug, Clone)]
pub struct SupplyLine {
    /// Source building
    pub source_id: ObjectId,
    /// Destination building
    pub destination_id: ObjectId,
    /// Distance between buildings
    pub distance: f32,
    /// Efficiency of the supply line
    pub efficiency: f32,
    /// Whether the supply line is currently disrupted
    pub is_disrupted: bool,
    /// Security level (affected by enemy presence)
    pub security_level: f32,
}

/// Economic analysis data
#[derive(Debug, Clone)]
pub struct EconomicMetrics {
    /// Total income per minute
    pub income_per_minute: HashMap<ResourceType, f32>,
    /// Total expenses per minute
    pub expenses_per_minute: HashMap<ResourceType, f32>,
    /// Net income per minute
    pub net_income_per_minute: HashMap<ResourceType, f32>,
    /// Resource efficiency rating (0.0 to 1.0)
    pub resource_efficiency: f32,
    /// Economic growth rate
    pub growth_rate: f32,
    /// Time to reach resource target
    pub time_to_target: HashMap<ResourceType, f32>,
    /// Economic vulnerability score
    pub vulnerability_score: f32,
}

/// Economic event for logging and analysis
#[derive(Debug, Clone)]
pub enum EconomicEvent {
    /// Income received
    IncomeReceived {
        resource_type: ResourceType,
        amount: i32,
        source: IncomeSource,
    },
    /// Resource spent
    ResourceSpent {
        resource_type: ResourceType,
        amount: i32,
        purpose: String,
    },
    /// Building constructed
    BuildingConstructed {
        building_id: ObjectId,
        building_type: String,
        cost: HashMap<ResourceType, i32>,
    },
    /// Building destroyed
    BuildingDestroyed {
        building_id: ObjectId,
        lost_income: f32,
        lost_power: f32,
    },
    /// Supply line disrupted
    SupplyLineDisrupted {
        source_id: ObjectId,
        destination_id: ObjectId,
        impact: f32,
    },
    /// Power shortage
    PowerShortage {
        shortage_amount: f32,
        affected_buildings: Vec<ObjectId>,
    },
}

/// Main economy manager
pub struct EconomyManager {
    /// Player resource storage
    player_resources: HashMap<u32, ResourceStorage>,
    /// Economic buildings by player
    player_buildings: HashMap<u32, Vec<EconomicBuilding>>,
    /// Supply lines by player
    player_supply_lines: HashMap<u32, Vec<SupplyLine>>,
    /// Economic metrics by player
    player_metrics: HashMap<u32, EconomicMetrics>,
    /// Economic event history
    event_history: VecDeque<(Instant, EconomicEvent)>,
    /// Global economic modifiers
    global_modifiers: HashMap<String, f32>,
    /// Market prices for trading
    market_prices: HashMap<ResourceType, f32>,
    /// Player supply managers (new supply system integration)
    player_supply_managers: HashMap<u32, Arc<RwLock<PlayerSupplyManager>>>,
}

impl std::fmt::Debug for EconomyManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EconomyManager")
            .field("player_resources", &self.player_resources.len())
            .field("player_buildings", &self.player_buildings.len())
            .field("player_supply_lines", &self.player_supply_lines.len())
            .field("player_metrics", &self.player_metrics.len())
            .field("global_modifiers", &self.global_modifiers.len())
            .field("market_prices", &self.market_prices.len())
            .field("player_supply_managers", &self.player_supply_managers.len())
            .finish()
    }
}

impl EconomyManager {
    /// Create a new economy manager
    pub fn new() -> Self {
        Self {
            player_resources: HashMap::new(),
            player_buildings: HashMap::new(),
            player_supply_lines: HashMap::new(),
            player_metrics: HashMap::new(),
            event_history: VecDeque::new(),
            global_modifiers: HashMap::new(),
            market_prices: HashMap::new(),
            player_supply_managers: HashMap::new(),
        }
    }

    /// Initialize a player's economy
    pub fn initialize_player_economy(
        &mut self,
        player_id: u32,
        starting_resources: HashMap<ResourceType, i32>,
    ) -> GameLogicResult<()> {
        let mut resources = HashMap::new();
        let mut storage_capacity = HashMap::new();
        let mut income_rates = HashMap::new();
        let mut upkeep_costs = HashMap::new();

        // Set up starting resources
        for (&resource_type, &amount) in &starting_resources {
            resources.insert(resource_type, amount);

            // Set default storage capacities
            let default_capacity = match resource_type {
                ResourceType::Money => i32::MAX,
                ResourceType::Power => 10000,
                ResourceType::Command => 100,
                ResourceType::Experience => 999999,
                ResourceType::GeneralPoints => 10000,
            };
            storage_capacity.insert(resource_type, default_capacity);

            income_rates.insert(resource_type, 0.0);
            upkeep_costs.insert(resource_type, 0.0);
        }

        let resource_storage = ResourceStorage {
            resources,
            storage_capacity,
            income_rates,
            upkeep_costs,
        };

        self.player_resources.insert(player_id, resource_storage);
        self.player_buildings.insert(player_id, Vec::new());
        self.player_supply_lines.insert(player_id, Vec::new());
        self.player_metrics
            .insert(player_id, EconomicMetrics::default());

        log::info!("Initialized economy for player {}", player_id);
        Ok(())
    }

    /// Add credits (money) to a player's storage, mirroring the C++ economy manager.
    pub fn add_credits(
        &mut self,
        player_id: PlayerId,
        amount: i32,
        source: IncomeSource,
        spend_purpose: Option<String>,
    ) -> GameLogicResult<()> {
        if amount == 0 {
            return Ok(());
        }

        let player_key = player_id.as_u32();
        if !self.player_resources.contains_key(&player_key) {
            let current_money = crate::player::with_player(player_key as i32, |player_guard| {
                player_guard.get_money().get_money()
            })
            .ok_or_else(|| GameLogicError::InvalidObject(player_key))?;
            let mut starting_resources = HashMap::new();
            starting_resources.insert(
                ResourceType::Money,
                (current_money as i64).min(i32::MAX as i64) as i32,
            );
            self.initialize_player_economy(player_key, starting_resources)?;
        }

        let (actual_delta, current_money, event_to_log) = {
            let storage = self
                .player_resources
                .get_mut(&player_key)
                .ok_or_else(|| GameLogicError::InvalidObject(player_key))?;

            let mut actual_delta = 0;
            let mut event_to_log = None;
            if amount > 0 {
                let cap = storage
                    .storage_capacity
                    .get(&ResourceType::Money)
                    .copied()
                    .unwrap_or(i32::MAX);
                let entry = storage.resources.entry(ResourceType::Money).or_insert(0);
                let original = *entry;
                let updated = entry.saturating_add(amount).min(cap);
                *entry = updated;
                let actual_added = updated.saturating_sub(original);
                actual_delta = actual_added;
                if actual_added > 0 {
                    event_to_log = Some(EconomicEvent::IncomeReceived {
                        resource_type: ResourceType::Money,
                        amount: actual_added,
                        source,
                    });
                }
            } else {
                let entry = storage.resources.entry(ResourceType::Money).or_insert(0);
                let spend = amount.abs();
                let actual_spent = (*entry).min(spend);
                *entry = (*entry).saturating_sub(actual_spent);
                actual_delta = -(actual_spent as i32);
                if actual_spent > 0 {
                    event_to_log = Some(EconomicEvent::ResourceSpent {
                        resource_type: ResourceType::Money,
                        amount: actual_spent,
                        purpose: spend_purpose.unwrap_or_else(|| "Unspecified spend".to_string()),
                    });
                }
            }
            let current_money = *storage.resources.get(&ResourceType::Money).unwrap_or(&0);
            (actual_delta, current_money, event_to_log)
        };

        if let Some(event) = event_to_log {
            self.log_economic_event(event);
        }

        if actual_delta != 0 {
            let _ = crate::player::with_player_mut(player_key as i32, |player_guard| {
                // C++ Money.cpp:19-67 — withdraw/deposit never touch the
                // ScoreKeeper. Money spent is recorded only at structure
                // completion (Player.cpp:1650) and upgrade completion
                // (ProductionUpdate.cpp:879); money earned only at explicit
                // income sites. Refunds and purchases through this central
                // path must not move either total.
                if actual_delta > 0 {
                    let actual_added = actual_delta as u32;
                    let _ = player_guard.get_money_mut().deposit(actual_added);
                } else {
                    let spend = (-actual_delta) as u32;
                    if spend > 0 {
                        let _ = player_guard.get_money_mut().withdraw(spend);
                    }
                }
                player_guard.get_money_mut().set_money(current_money);
            });
        }

        Ok(())
    }

    /// Get player resources
    pub fn get_player_resources(
        &self,
        player_id: u32,
    ) -> GameLogicResult<HashMap<ResourceType, i32>> {
        let resources = self
            .player_resources
            .get(&player_id)
            .ok_or_else(|| GameLogicError::InvalidObject(player_id))?;

        Ok(resources.resources.clone())
    }

    fn log_economic_event(&mut self, event: EconomicEvent) {
        self.event_history.push_back((Instant::now(), event));

        // Keep history size manageable
        if self.event_history.len() > 1000 {
            self.event_history.pop_front();
        }
    }
}

impl Default for EconomicMetrics {
    fn default() -> Self {
        Self {
            income_per_minute: HashMap::new(),
            expenses_per_minute: HashMap::new(),
            net_income_per_minute: HashMap::new(),
            resource_efficiency: 1.0,
            growth_rate: 0.0,
            time_to_target: HashMap::new(),
            vulnerability_score: 0.0,
        }
    }
}

impl Default for EconomyManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_history_is_instance_owned_and_keeps_fifo_capacity() {
        let mut first = EconomyManager::new();
        let mut second = EconomyManager::new();
        for id in 0..1006 {
            first.log_economic_event(EconomicEvent::BuildingDestroyed {
                building_id: id, lost_income: 0.0, lost_power: 0.0,
            });
        }
        second.log_economic_event(EconomicEvent::BuildingDestroyed {
            building_id: 5000, lost_income: 0.0, lost_power: 0.0,
        });
        assert_eq!(first.event_history.len(), 1000);
        assert_eq!(second.event_history.len(), 1);
        assert!(matches!(first.event_history.front().unwrap().1,
            EconomicEvent::BuildingDestroyed { building_id: 6, .. }));
        assert!(matches!(first.event_history.back().unwrap().1,
            EconomicEvent::BuildingDestroyed { building_id: 1005, .. }));
        assert!(matches!(second.event_history.front().unwrap().1,
            EconomicEvent::BuildingDestroyed { building_id: 5000, .. }));
    }

    #[test]
    fn test_economy_initialization() {
        let mut economy = EconomyManager::new();
        let mut starting_resources = HashMap::new();
        starting_resources.insert(ResourceType::Money, 10000);
        starting_resources.insert(ResourceType::Power, 1000);

        let result = economy.initialize_player_economy(1, starting_resources);
        assert!(result.is_ok());

        let resources = economy.get_player_resources(1).unwrap();
        assert_eq!(resources[&ResourceType::Money], 10000);
        assert_eq!(resources[&ResourceType::Power], 1000);
    }
}
