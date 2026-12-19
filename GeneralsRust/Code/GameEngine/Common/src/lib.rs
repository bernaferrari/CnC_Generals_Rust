#![allow(clippy::pedantic)]
#![allow(clippy::nursery)]
#![allow(clippy::cargo)]
#![allow(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
#![allow(unused_mut)]
#![allow(unused_assignments)]
#![allow(deprecated)]
#![allow(nonstandard_style)]
#![allow(mismatched_lifetime_syntaxes)]
#![allow(unexpected_cfgs)]
#![allow(private_interfaces)]
#![allow(missing_docs)]
#![cfg_attr(test, cfg(feature = "internal"))]

#[cfg(test)]
mod test_process;
// Game Engine - Rust port from C++
// Command & Conquer Generals Zero Hour Game Engine

pub mod System;
pub mod common;
pub mod game_network;

pub mod client_frame;
pub use client_frame::ClientFrameContext;

pub mod custom_match_preferences;
pub mod errors;
pub mod skirmish_preferences;
pub mod terrain;

pub mod audio_handle_special_values;
pub mod audio_random_value;
pub mod base_type;
pub mod client_update_module;
pub mod map_data;
pub mod map_object;
pub mod map_preview;
pub mod map_reader_writer_info;
pub mod model_state;
pub mod overridable;
pub mod polygon_trigger;
pub mod special_power_mask_type;
pub mod thing_sort;
pub mod unit_timings;
pub use common::*;

// Re-export System components for convenience
pub use System::{
    // Save/Load system
    GameState,
    SaveFileType,
    SaveLoadLayoutType,
    get_game_state,
    init_game_state,
};

pub mod indexed_heap;
