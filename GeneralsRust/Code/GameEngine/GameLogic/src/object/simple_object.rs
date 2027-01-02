//! SimpleObject class - Basic static objects
//!
//! SimpleObjects are basic game entities with minimal behavior, such as
//! props, decorations, resource nodes, crates, barriers, and other static elements.

use crate::common::ObjectID;
use crate::common::*;
use crate::economy::ResourceType;
use crate::object::Object;
use crate::team::Team;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Resource types that can be contained in simple objects
#[derive(Debug, Clone)]
pub(crate) struct ResourceContent {
    pub(crate) resource_type: ResourceType,
    pub(crate) amount: u32,
    pub(crate) max_amount: u32,
    pub(crate) regeneration_rate: Real, // For renewable resources
    pub(crate) is_infinite: bool,       // Infinite supply
}

/// Simple object-specific data and behavior
pub(crate) struct SimpleObject {
    /// The exact base object admitted by the creating world.
    base_object: Arc<RwLock<Object>>,
    object_id: ObjectID,

    /// Object classification
    is_destructible: bool,

    /// Resource content (for resource nodes and crates)
    resource_contents: HashMap<ResourceType, ResourceContent>,

    /// Destruction properties
    destruction_effects: Vec<String>,
    destruction_sound: Option<String>,
    leaves_debris: bool,
    debris_template: Option<String>,

    /// Tech building properties (neutral buildings that can be captured)
    tech_building_bonus: Option<TechBuildingBonus>,
    can_be_captured: bool,
    capture_time: Real,
    capture_progress: Real,
    capturing_team: Option<Arc<RwLock<Team>>>,

    /// Bridge properties
    bridge_data: Option<BridgeData>,

    /// Visual and animation
    destruction_animation: String,

    /// Spawn properties (for objects that spawn other objects)
    spawns_objects: bool,
    spawn_template: Option<String>,
    spawn_interval: Real,
    spawn_timer: Real,
    max_spawned_objects: u32,
    current_spawned_count: u32,

    /// Environmental effects
    light_emission: Option<LightData>,

    /// Status tracking
    is_depleted: bool, // For resources
    last_interaction_time: Real,

    /// Special behaviors
    regenerates: bool,
    regeneration_delay: Real, // Time before regeneration starts
}

/// Bonus provided by tech buildings
#[derive(Debug, Clone)]
pub(crate) struct TechBuildingBonus {
    pub(crate) bonus_type: TechBonusType,
    pub(crate) bonus_value: Real,
    pub(crate) affects_global: bool, // Affects all units vs. nearby units only
    pub(crate) bonus_radius: Real,   // Range for local bonuses
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TechBonusType {
    HealthBonus,
    ArmorBonus,
    DamageBonus,
    SpeedBonus,
    VisionBonus,
    ResourceBonus,
    ProductionSpeedBonus,
    ResearchSpeedBonus,
    UnitCapacityBonus,
    SpecialAbility,
}

/// Bridge-specific data
#[derive(Debug, Clone)]
pub(crate) struct BridgeData {
    pub(crate) can_be_destroyed: bool,
    pub(crate) repair_cost: HashMap<ResourceType, u32>,
    pub(crate) repair_time: Real,
    pub(crate) is_functional: bool,
    pub(crate) blocks_water_units: bool,
    pub(crate) supports_weight: Real, // Maximum unit weight
}

/// Light emission data for objects that emit light
#[derive(Debug, Clone)]
pub(crate) struct LightData {
    pub(crate) intensity: Real,
    pub(crate) base_intensity: Real,
    pub(crate) radius: Real,
    pub(crate) color: Color,
    pub(crate) flicker_rate: Real,
    pub(crate) flicker_phase: Real,
    pub(crate) is_always_on: bool,
}

impl std::fmt::Debug for SimpleObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SimpleObject")
            .field("object_id", &self.object_id)
            .finish_non_exhaustive()
    }
}

impl SimpleObject {

    // Private helper methods
}

// This would need to be implemented for the actual Object type
// impl SimpleObjectExt for Object {
//     fn as_simple_object(&self) -> Option<&SimpleObject> {
//         // Implementation would check if this object is actually a simple object
//         None
//     }
//
//     fn as_simple_object_mut(&mut self) -> Option<&mut SimpleObject> {
//         // Implementation would check if this object is actually a simple object
//         None
//     }
// }
