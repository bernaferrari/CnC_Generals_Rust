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
#![allow(unused_parens)]
#![allow(unreachable_patterns)]
#![allow(rust_2018_idioms)]

//! # Game Client Rust
//!
//! This is a Rust conversion of the Command & Conquer Generals Zero Hour GameClient.
//! It provides all the client-side functionality including graphics, UI, input handling,
//! audio, and game presentation layers.
//!
//! The conversion maintains API compatibility with the original C++ implementation while
//! leveraging Rust's safety guarantees and modern ecosystem.

#![allow(unused_doc_comments)]
#![cfg_attr(test, cfg(feature = "internal"))]

#[cfg(test)]
mod test_process;
#[cfg(test)]
pub mod test_support;



// Simulation time uses logic frames. Client input and rendering use this
// monotonic clock for real-time UI and presentation intervals.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::Instant as ClientInstant;
#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::Instant as ClientInstant;

// Core modules
pub mod audio;
pub mod core;
pub mod display;
pub mod drawable;
pub mod drawable_info;
pub mod drawable_manager;
pub mod effects;
pub mod meta_demo_state;
pub mod eva;
pub mod fx_list;
pub mod game_client;
pub mod game_client_dispatch;
pub mod graph_draw;
pub mod gui;
pub mod helpers;
pub mod hot_key;
pub mod in_game_ui;
pub mod input;
pub mod language_filter;
pub mod line2_d;
pub mod map_util;
pub mod parabolic_ease;
pub mod physics_visual;
pub mod presentation_translator_residual;
pub mod radius_decal;
pub mod selection_info;
pub mod snow;
pub mod statistics;
pub mod system;
pub mod terrain;
pub mod video_buffer;
pub mod video_player;
pub mod video_stream;
pub mod view;
pub mod w3d_web_browser;
pub mod water;

// Complete asset loading system
mod asset_file_system;
pub mod assets;
pub mod bink;
pub mod bink_audio;
pub mod color;
pub mod credits;
pub mod display_string;
pub mod display_string_manager;
pub mod draw_group_info;
pub mod game_text;
#[cfg(feature = "online_ui")]
pub mod gamespy_game;
#[cfg(feature = "online_ui")]
pub mod gamespy_overlay;
pub mod global_language;

// Message processing system
pub mod message_stream;
pub mod network;

#[cfg(feature = "network")]
extern crate game_network_crate;
#[cfg(feature = "network")]
pub use game_network_crate::game_info::MAX_SLOTS;
#[cfg(feature = "network")]
pub use game_network_crate::{
    ExecutedFrame, FirewallBehaviorType, FrameListener, FrameListenerId, GameInfo, GameSlot, Money,
    NetCommandType, NetworkInterface, PLAYERTEMPLATE_MIN, PLAYERTEMPLATE_OBSERVER,
    PLAYERTEMPLATE_RANDOM, SkirmishGameInfo, SlotState, game_info_to_ascii_string, get_network,
    parse_ascii_string_to_game_info,
};
#[cfg(feature = "network")]
pub mod commands {
    pub use crate::game_network_crate::commands::*;
}
#[cfg(feature = "network")]
pub mod download_manager {
    pub use crate::game_network_crate::download_manager::*;
}
#[cfg(feature = "network")]
pub mod game_info {
    pub use crate::game_network_crate::game_info::*;

    pub mod serialization {
        pub use crate::{game_info_to_ascii_string, parse_ascii_string_to_game_info};
    }
}
#[cfg(feature = "network")]
pub mod gamespy {
    pub use crate::game_network_crate::gamespy::*;
}
#[cfg(feature = "network")]
pub mod lan_api {
    pub use crate::game_network_crate::lan_api::*;
}
#[cfg(feature = "network")]
pub mod matchmaking {
    pub use crate::game_network_crate::matchmaking::*;

    pub mod slots {
        pub use crate::game_network_crate::matchmaking::slots::*;
    }
}
#[cfg(feature = "network")]
pub mod rank_point_value {
    pub use crate::game_network_crate::rank_point_value::*;
}
#[cfg(feature = "network")]
pub mod nat {
    pub use crate::game_network_crate::nat::*;
}
#[cfg(feature = "network")]
pub mod firewall_helper {
    pub use crate::game_network_crate::firewall_helper::*;
}
#[cfg(feature = "network")]
pub fn get_favorite_side(
    stats: &game_network_crate::gamespy::persistent_storage_thread::PSPlayerStats,
) -> i32 {
    game_network_crate::rank_point_value::get_favorite_side(stats)
}
#[cfg(not(feature = "network"))]
#[path = "game_network.rs"]
mod game_network_compat;
/// Client-owned network state hung off the window manager owner: the compat
/// stubs offline, the real crate's services under `network`.
#[cfg(not(feature = "network"))]
pub(crate) use game_network_compat::NetworkCompatState as NetworkState;
#[cfg(feature = "network")]
pub(crate) use game_network_crate::download_manager::NetworkServices as NetworkState;
#[cfg(not(feature = "network"))]
pub use game_network_compat::*;
extern crate self as game_network;

// Platform abstraction layer
pub mod platform;

// Render bridge — connects GameLogic draw modules to WWVegas W3D renderer
pub mod hlod_live_child_capture;
pub mod render_bridge;

// Revolutionary W3D Engine
#[cfg(feature = "w3d_support")]
pub mod w3d;

// Consumers can import individual modules directly; we intentionally avoid
// glob re-exports to keep the public API explicit and reduce name clashes.

/// Common error type for the game client
pub type GameClientResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Version information for the game client
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Initialize the game client library. The host configures logging.
pub fn init() -> GameClientResult<()> {
    log::info!("Initializing Game Client Rust v{}", VERSION);
    Ok(())
}
pub mod cd_check;
pub mod client_random_value;
pub mod font_desc;
pub mod gadget;
pub mod gadget_slider;
pub mod game_window_id;
pub mod gui_callbacks;
pub mod input_bridge;
pub mod key_defs;
pub mod selection_system;
pub mod shadow;
pub mod shell_hooks;
