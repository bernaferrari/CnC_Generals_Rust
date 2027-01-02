//! Observable ownership for ControlBar structure-inventory residuals.
//!
//! C++ ControlBarStructureInventory keeps garrison UI state on the bar; the
//! Rust latch lives on ControlBarContext so two clients never share atomics.

use game_client_rust::gui::control_bar::{
    ResidualStructureInventoryAction, STRUCTURE_INVENTORY_EXIT_COMMAND_NAME,
    StructureInventoryLatch, 
    
    
    
};
