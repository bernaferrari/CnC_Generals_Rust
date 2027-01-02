//! Production interfaces shared with the GameLogic module factory.
//!
//! The inline production_update_complete module adapts the Sim module data.
//! Main owns the live production queues, cancellation, and refund behavior.
//! Keep the Sim re-exports so module TypeId and INI bindings agree.

pub mod construction;



pub mod queue {
    

    
}

pub mod prerequisite_checker {
}

pub mod rally_point {
    
}

pub mod production_update {
}

pub mod production_update_complete {
    
    
    
    
    
    
    pub(crate) use generals_sim::object::production_update_complete::ProductionUpdateModuleData;
}

pub mod dock_update {
    
    
    
    
    
pub(crate) use generals_sim::object::dock_module_data::RepairDockUpdateData;
pub(crate) use generals_sim::object::dock_module_data::SupplyCenterDockUpdateData;

}

pub mod railed_transport_dock {
    
    
    
    
    pub(crate) use generals_sim::object::dock_module_data::RailedTransportDockUpdateData;
}

pub mod supply_warehouse_dock {
    
    
    
    
    pub(crate) use generals_sim::object::dock_module_data::SupplyWarehouseDockUpdateData;
}

// Re-export main types
pub(crate) use dock_update::RepairDockUpdateData;
pub(crate) use dock_update::SupplyCenterDockUpdateData;
pub(crate) use production_update_complete::ProductionUpdateModuleData;
pub(crate) use railed_transport_dock::RailedTransportDockUpdateData;
pub(crate) use supply_warehouse_dock::SupplyWarehouseDockUpdateData;

