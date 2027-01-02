//! Player system - Complete Rust conversion of C++ Player class
//!
//! A "Player" is an entity that contains the persistent info of the Player, as well as containing
//! transient mission data. Some attributes persist between missions, whereas others are "transient" and only
//! have meaning in a mission, wherein they change a lot (current tech tree state, current buildings
//! built, units trained, money, etc).
//!
//! A "Player" consists of an entity controlling a single set of units in a mission.
//! A Player may be human or computer controlled.

// Restricted re-exports so impl submodules can `use super::*;`
// without dumping the parent crate surface through `pub use`.
pub(in crate::player) use crate::build_list_info::BuildListInfo;
pub(in crate::player) use crate::common::ThingTemplate;
pub(in crate::player) use crate::common::*;
pub(in crate::player) use crate::helpers::TheGameLogic;
pub(in crate::player) use crate::object::Object;
pub(in crate::player) use generals_sim::battle_plan::BattlePlanBonuses;
pub(in crate::player) use crate::object::special_power_template::SpecialPowerTemplate;
pub(in crate::player) use crate::object_manager::get_object_manager;
pub(in crate::player) use crate::squad::Squad;
pub(in crate::player) use crate::supply_system::ResourceGatheringManager;
pub(in crate::player) use crate::team::{
    Team, TeamPrototype, TeamRelationMap,
};
pub(in crate::player) use crate::tunnel_tracker::TunnelTracker;
pub(in crate::player) use crate::upgrade::{PlayerUpgradeManager, Upgrade};
pub(in crate::player) use game_engine::common::global_data;
pub(in crate::player) use game_engine::common::ini::ensure_player_templates_loaded;
pub(in crate::player) use game_engine::common::name_key_generator::{
    NAMEKEY_INVALID, NameKeyGenerator,
};
pub(in crate::player) use game_engine::common::rts::player_template::{
    MAX_MP_STARTING_UNITS, get_player_template_store,
};
pub(in crate::player) use game_engine::common::rts::science::get_science_store;
pub(in crate::player) use game_engine::common::rts::score_keeper::KindOf as ScoreKindOf;
pub(in crate::player) use game_engine::common::rts::{
    Money, SCIENCE_INVALID, ScienceAccess, ScienceType,
};
pub(in crate::player) use std::collections::HashMap;
pub(in crate::player) use std::sync::{Arc, RwLock};

pub(crate) use generals_game_domain::primitives::NUM_HOTKEY_SQUADS;
pub use generals_game_domain::primitives::PLAYER_INDEX_INVALID;
pub use generals_game_domain::primitives::PlayerIndex;
pub use generals_game_domain::primitives::PlayerType;

/// Game difficulty levels (matching C++ GameDifficulty: EASY=0, NORMAL=1, HARD=2)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum GameDifficulty {
    Easy = 0,
    Normal = 1,
    Hard = 2,
}

impl From<generals_sim::scripting::frame::AIDifficulty> for GameDifficulty {
    fn from(difficulty: generals_sim::scripting::frame::AIDifficulty) -> Self {
        use generals_sim::scripting::frame::AIDifficulty;
        match difficulty {
            AIDifficulty::Easy => Self::Easy,
            AIDifficulty::Medium => Self::Normal,
            AIDifficulty::Hard => Self::Hard,
        }
    }
}

impl From<GameDifficulty> for generals_sim::scripting::frame::AIDifficulty {
    fn from(difficulty: GameDifficulty) -> Self {
        match difficulty {
            GameDifficulty::Easy => Self::Easy,
            GameDifficulty::Normal => Self::Medium,
            GameDifficulty::Hard => Self::Hard,
        }
    }
}


/// Science vector type
pub(crate) type ScienceVec = Vec<ScienceType>;

/// Type aliases and constants for compatibility
pub(crate) type NameKeyType = game_engine::common::thing::module::NameKeyType;

mod money;
pub use money::*;
mod energy_handicap;
pub use energy_handicap::*;
mod academy_score;
pub(crate) use academy_score::*;
mod template;
pub use template::*;
mod core;
pub use core::*;
mod objects;
mod roster;
pub(crate) use roster::*;
mod economy;
mod power;
mod radar;
pub(crate) use power::PowerBrownoutServices;
pub(crate) use radar::RadarEdgeServices;
mod production;
mod relations;
mod interfaces;
mod list;
pub use list::*;

pub mod science_management;

// Re-export UI types for convenience (was at the bottom of player.rs).

mod object_counts;
