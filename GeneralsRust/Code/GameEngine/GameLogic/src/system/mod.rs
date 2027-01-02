//! Compatibility shims for legacy `system::` namespaces from the C++ codebase.
//! These modules provide the minimal surface expected by partially ported
//! subsystems while we continue to rebuild the real implementations in Rust.

pub mod beacon_manager;
pub mod cave_system;
pub mod crate_system;
pub mod damage;
pub mod engine_stores;
pub mod world_logic_managers;
#[path = "game_logic_impl/mod.rs"]
pub mod game_logic;
pub mod object_data_provider;
pub mod radar_notifier;
pub mod rank_info;
pub mod shroud_manager;

// Game initialization system modules
pub mod game_initialization;
pub mod map_loader;
pub mod player_init;
pub mod victory_conditions;

// Re-export commonly used initialization types
pub use map_loader::Coord3D;

pub use game_engine::common::rts::player_template::PlayerTemplate;
pub use player_init::Player;
pub use player_init::PlayerList;



pub use game_initialization::load_map_ini_ui_overrides_from_contents;
