//! Structure class - Buildings and static installations
//!
//! Structures are stationary objects that provide various functions like
//! production, research, resource generation, defense, etc.

use crate::common::ObjectID;
use crate::common::*;
use crate::economy::{ ResourceType};
use crate::object::Object;
use crate::special_power::{SpecialPowerTemplate, SpecialPowerType};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};

/// Construction states for buildings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConstructionState {
    Planning,          // Being placed but not started
    UnderConstruction, // Currently being built
    Complete,          // Fully constructed and operational
    Repairing,         // Being repaired
    Upgrading,         // Being upgraded
    Demolished,        // Being demolished/sold
    Destroyed,         // Destroyed in combat
}

/// Production states for factory buildings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProductionState {
    Idle,      // Not producing anything
    Producing, // Currently producing an item
    Paused,    // Production paused
    Blocked,   // Cannot continue production (no power, resources, etc.)
    Completed, // Item finished, waiting for delivery
}

/// Structure-specific data and behavior
pub(crate) struct Structure {
    /// The exact base object admitted by the creating world.
    base_object: Arc<RwLock<Object>>,
    object_id: ObjectID,

    /// Construction and health
    construction_state: ConstructionState,
    build_cost: HashMap<ResourceType, u32>,
    build_time: Real,
    construction_progress: Real,

    /// Power and resources
    power_required: i32,
    is_powered: bool,

    /// Production capabilities
    production_state: ProductionState,
    production_queue: VecDeque<ProductionItem>,
    production_rate_multiplier: Real,
    can_rally_point: bool,
    rally_point: Option<Coord3D>,

    /// Special powers
    special_powers: HashMap<SpecialPowerType, SpecialPowerData>,

    /// Selling and demolition
    can_be_sold: bool,
    sell_refund_percentage: Real,

    /// Worker/Builder management
    builders: Vec<ObjectID>,
    max_builders: usize,
    build_efficiency_per_builder: Real,

    /// Capturable structures
    can_be_captured: bool,
    capture_resistance: Real,
    capture_progress: Real,
    capturing_player: Option<PlayerId>,
    last_capture_frame: UnsignedInt,
}

/// Production item in the queue
#[derive(Debug, Clone)]
pub(crate) struct ProductionItem {
    pub(crate) template_name: String,
    pub(crate) build_cost: HashMap<ResourceType, u32>,
    pub(crate) build_time: Real,
    pub(crate) progress: Real,
    pub(crate) is_paused: bool,
    pub(crate) priority: i32,
}

/// Special power data for structures
#[derive(Debug, Clone)]
pub(crate) struct SpecialPowerData {
    pub(crate) template: Arc<SpecialPowerTemplate>,
    pub(crate) cooldown_remaining: Real,
    pub(crate) is_available: bool,
    pub(crate) charge_progress: Real,
}

impl std::fmt::Debug for Structure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Structure")
            .field("object_id", &self.object_id)
            .finish_non_exhaustive()
    }
}

impl Structure {
}

// This would need to be implemented for the actual Object type
// impl StructureExt for Object {
//     fn as_structure(&self) -> Option<&Structure> {
//         // Implementation would check if this object is actually a structure
//         None
//     }
//
//     fn as_structure_mut(&mut self) -> Option<&mut Structure> {
//         // Implementation would check if this object is actually a structure
//         None
//     }
// }

// Additional types required by other modules

