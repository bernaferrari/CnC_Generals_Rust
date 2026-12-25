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
