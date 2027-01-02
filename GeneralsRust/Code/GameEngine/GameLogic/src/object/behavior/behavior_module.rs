//! BehaviorModule - Rust conversion of C++ BehaviorModule
//!
//! Base class for all behavior modules in the object system.
//! Author: Steven Johnson (C++ version)
//! Rust conversion: 2025



// Specialized behavior interfaces
pub(crate) trait ParkingPlaceBehaviorInterface: Send + Sync {
}


// Supporting types shared with the Common module seam.

/// BehaviorModuleData - Configuration data for behavior modules
pub(crate) type BehaviorModuleData = game_engine::common::thing::module::BaseModuleData;

