//! Plain types of the world session: radar notices and game modes.

use crate::common::Int;

pub use generals_game_domain::primitives::GAME_INTERNET;
pub use generals_game_domain::primitives::GAME_LAN;
pub use generals_game_domain::primitives::GAME_NONE;
pub use generals_game_domain::primitives::GAME_REPLAY;
pub use generals_game_domain::primitives::GAME_SHELL;
pub use generals_game_domain::primitives::GAME_SINGLE_PLAYER;
pub use generals_game_domain::primitives::GAME_SKIRMISH;

#[derive(Debug, Clone)]
pub struct RadarUpdate {
    pub(crate) player_id: Int,
    pub position: (f32, f32),
    pub event_type: RadarEventType,
}

#[derive(Debug, Clone, Copy)]
pub enum RadarEventType {
    UnitCreated,
    UnitDestroyed,
    BaseAttacked,
    EnemyDetected,
    BeaconPlaced,
    BeaconRemoved,
}
