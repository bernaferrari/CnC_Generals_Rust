//! Production module system for buildings
//!
//! This module provides the production and docking infrastructure for
//! buildings to produce units, manage build queues, handle unit entry/exit,
//! and coordinate with docking systems (repair, supply, etc.).

pub mod construction;
pub mod dock_update;
pub mod prerequisite_checker;
pub mod prison_dock;
pub mod production_update;
pub mod production_update_complete;
pub mod queue;
pub mod railed_transport_dock;
pub mod rally_point;
pub mod supply_warehouse_dock;
pub(crate) mod upgrade_completion;

#[cfg(test)]
mod tests;

/// Matches C++ AIFreeToExitType.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AIFreeToExitType {
    FreeToExit,
    WaitToExit,
}

// Re-export main types
pub use construction::{
    ConstructionInterruption, ConstructionManager, ConstructionProgress, ConstructionState,
    DozerConstructionTask, FoundationValidator,
};
pub use dock_update::{
    DockUpdate, DockUpdateData, RepairDockUpdate, RepairDockUpdateData, RepairDockUpdateModule,
    SupplyCenterDockUpdate, SupplyCenterDockUpdateData, SupplyCenterDockUpdateModule,
};
pub use prerequisite_checker::{CanMakeType, PlayerBuildState, Prerequisite, PrerequisiteChecker};
pub use prison_dock::{PrisonDockUpdate, PrisonDockUpdateData, PrisonDockUpdateModule};
pub use production_update::{ProductionUpdate, ProductionUpdateData};
pub use production_update_complete::{
    ProductionUpdateComplete, ProductionUpdateModuleData, QuantityModifier,
};
pub use queue::{BuildPriority, BuildQueue, BuildQueueEntry, ProductionType};
pub use railed_transport_dock::{
    RailedTransportDockUpdate, RailedTransportDockUpdateData, RailedTransportDockUpdateModule,
};
pub use rally_point::{RallyPoint, RallyPointManager, RallyPointType};
pub use supply_warehouse_dock::{
    SupplyWarehouseDockUpdate, SupplyWarehouseDockUpdateData, SupplyWarehouseDockUpdateModule,
};

/// Legacy template adapters read the receiving module context, then pass its
/// production rates explicitly to the simulation calculator.
pub(crate) fn module_build_rules() -> generals_sim::production::build_cost::GlobalBuildModifiers {
    let data = game_engine::common::global_data::read();
    generals_sim::production::build_cost::GlobalBuildModifiers {
        low_energy_penalty_modifier: data.low_energy_penalty_modifier,
        min_low_energy_production_speed: data.min_low_energy_production_speed,
        max_low_energy_production_speed: data.max_low_energy_production_speed,
        multiple_factory_bonus: data.multiple_factory,
        logic_frames_per_second: crate::common::LOGICFRAMES_PER_SECOND,
    }
}
