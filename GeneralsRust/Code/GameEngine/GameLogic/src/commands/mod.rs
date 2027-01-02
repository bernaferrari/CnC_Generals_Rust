//! Command System Module.

pub mod command;
#[path = "command_processor_impl/mod.rs"]
pub mod command_processor;
pub mod command_queue;
pub mod rts_command;
pub mod selection;

pub use selection::MAX_SELECTION_SIZE;


/// Convenience functions for common command operations.
pub mod commands {
    
    
}
