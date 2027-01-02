//! Compatibility shims for legacy `system::` namespaces from the C++ codebase.
//! These modules provide the minimal surface expected by partially ported
//! subsystems while we continue to rebuild the real implementations in Rust.

pub mod beacon_manager;
pub mod engine_stores;
pub mod world_logic_managers;
pub mod game_logic;
pub mod rank_info;
pub mod shroud_manager;

// Game initialization system modules
pub mod map_loader;
pub mod player_init;
pub mod victory_conditions;

// Re-export commonly used initialization types
pub use map_loader::Coord3D;

pub use game_engine::common::rts::player_template::PlayerTemplate;
pub use player_init::Player;
pub use player_init::PlayerList;

