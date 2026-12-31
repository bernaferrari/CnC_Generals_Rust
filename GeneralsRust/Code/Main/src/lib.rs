#![allow(unused_attributes)]
// The renderer's types nest deeply; proving them `Send` needs more than the default.
#![recursion_limit = "256"]
#![warn(dead_code)]
#![allow(unused_imports)]
#![allow(unused_variables)]
#![allow(unused_mut)]
#![allow(unused_assignments)]
#![allow(deprecated)]
#![allow(nonstandard_style)]
#![allow(mismatched_lifetime_syntaxes)]
#![allow(unexpected_cfgs)]
#![allow(private_interfaces)]
#![allow(unused_parens)]
#![allow(ambiguous_glob_reexports)]
#![allow(unused_doc_comments)]
#![cfg_attr(test, deny(unnameable_test_items))]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

//! Command & Conquer Generals Main Application Module
//!
//! This library provides the main entry point and core initialization
//! for the Command & Conquer Generals Zero Hour game.
//!
//! Complete integration of wgpu graphics, rodio audio, and game systems.

#[cfg(feature = "renderer")]
extern crate ww3d_renderer_3d as ww3d_renderer_3d;

pub mod assets;
#[cfg(feature = "renderer")]
pub mod cnc_game_engine;
#[cfg(not(feature = "renderer"))]
#[path = "cnc_game_engine/headless.rs"]
pub mod cnc_game_engine;
pub mod fow_rendering;
pub mod game_logic;
pub mod game_results_queue;
#[cfg(feature = "renderer")]
pub mod graphics;
pub mod localization;
pub mod resource;
pub mod ui;
pub mod util;
#[cfg(feature = "renderer")]
pub mod win_main;
pub mod main_services;
// pub mod ui_demo; // Temporarily disabled due to import issues
pub mod ai;
pub mod ai_decisions;
pub mod command_executor;
pub mod command_system;
pub mod config;
pub mod input_system;
pub mod live_multiplayer;
#[cfg(feature = "network")]
pub mod network;
#[cfg(not(feature = "network"))]
pub mod network {
    use std::sync::RwLock;
    use std::sync::Arc;

    #[derive(Debug, Clone)]
    pub struct NetworkInterface;

    #[derive(Debug, Clone)]
    pub struct NetworkConfig;

    impl Default for NetworkConfig {
        fn default() -> Self {
            Self
        }
    }

    #[derive(Debug, Clone)]
    pub enum NetworkError {
        Disabled,
    }

    impl std::fmt::Display for NetworkError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Disabled => write!(f, "network feature is disabled"),
            }
        }
    }

    impl std::error::Error for NetworkError {}

    pub type NetworkResult<T> = Result<T, NetworkError>;

    impl NetworkInterface {
        pub fn new(_config: NetworkConfig) -> NetworkResult<Self> {
            Err(NetworkError::Disabled)
        }
    }

    pub fn init_network() -> NetworkResult<Arc<RwLock<NetworkInterface>>> {
        Err(NetworkError::Disabled)
    }

    pub fn has_active_network_interface() -> bool {
        false
    }

    pub fn active_session_frame_data_ready() -> Option<bool> {
        None
    }

    pub fn clear_active_network_interface() {}
}
pub mod pick_ray;
pub mod save_load;
pub mod unit_control;
pub mod visual_dispatch;

// Playability integration
pub mod ai_skirmish_activity;
pub mod authoritative_world;
// Test-only proof of the host combat path; its fixtures are authored content.
#[cfg(test)]
pub mod authority_bridge;
pub mod breadth_scenarios;
pub mod executable_smoke;

pub mod gameplay_layout;
pub mod golden_campaign;
pub mod golden_skirmish;
pub mod map_frame_scenario;
pub mod match_host;
pub mod parallel_harness;
pub mod match_lab;
pub mod drive_lab;
pub mod traffic_lab;
#[cfg(test)]
pub(crate) mod fixture_content;
pub mod presentation_frame;
pub mod release_candidate;
#[cfg(feature = "renderer")]
pub mod windowed_acceptance;
pub mod shell_smoke;
pub mod skirmish_config;

// New factory pattern modules
pub mod command_line;
#[cfg(gpui_menu_native)]
pub mod gpui_menu;
pub mod debug_system;
pub mod deterministic_trace;
pub mod platform;
pub mod single_instance;
pub mod subsystem_manager;
pub mod version;

// Re-export main functionality
pub use ::game_engine::common::frame_clock::FrameClock;
pub use fow_rendering::*;
pub use localization::*;
pub use resource::*;
pub use ui::*;
#[cfg(feature = "renderer")]
pub use win_main::*;
// pub use ui_demo::*; // Temporarily disabled
pub use ai::*;
pub use ai_decisions::*;
pub use config::*;
pub use input_system::*;
pub use network::*;
pub use save_load::*;
pub use unit_control::*;

// Re-export new modules
pub use command_line::*;
pub use debug_system::*;
pub use deterministic_trace::*;
pub use platform::*;
pub use single_instance::*;
pub use subsystem_manager::*;
pub use version::*;

pub(crate) use game_engine::common::system::critical_section::{
    lock_or_recover, read_or_recover, unwrap_lock_result, write_or_recover,
};

#[inline]
pub(crate) fn lock_factory(
    factory: &gamelogic::team::TeamFactoryHandle,
) -> gamelogic::team::TeamFactoryGuard<'_> {
    unwrap_lock_result(factory.lock())
}

#[inline]
pub(crate) fn read_factory_without_flushing<R>(
    factory: &gamelogic::team::TeamFactoryHandle,
    read: impl FnOnce(&gamelogic::team::TeamFactory) -> R,
) -> R {
    unwrap_lock_result(factory.with_read_without_flushing(read))
}

// Test modules (opt-in so `cargo test` can run lightweight unit tests without heavy UI harness)
#[cfg(all(test, feature = "integration-tests"))]
pub mod tests {
    pub mod command_integration_tests;
    pub mod fow_integration_tests;
    pub mod game_loop_integration_tests;
}
