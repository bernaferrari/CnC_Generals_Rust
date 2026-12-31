//! INI parsing for GameData definitions
//!
//! This module handles parsing GameData entries from INI files.
//! GameData contains global game configuration and settings.
//!
//! Author: Colin Day, November 2001
//! Rust port: 2025

use crate::common::global_data as runtime_global_data;
use crate::common::ini::ini::{INI, INIError, INIResult};
use crate::common::user_preferences::UserPreferences;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;

/// Time of day enumeration
pub use crate::common::system::game_type::TimeOfDay;

pub use generals_game_domain::body::BodyDamageType;

/// 3D coordinate representation
pub use crate::common::system::geometry::Coord3D;

/// 2D coordinate representation
pub use crate::common::system::geometry::Coord2D;

#[path = "ini_game_data/global_data.rs"]
mod global_data;
pub use global_data::{
    AIDebugOptions, DIFFICULTY_COUNT, Difficulty, GlobalData, LEVEL_COUNT, MAX_GLOBAL_LIGHTS,
    MAX_WATER_GRID_SETTINGS, PLAYERTYPE_COUNT, PlayerType, RGBColor, TIME_OF_DAY_COUNT,
    TIME_OF_DAY_FIRST, TerrainLighting, WeaponBonusEntry, Weather, ensure_global_data,
    get_global_data, init_global_data, parse_game_data_definition,
};

#[path = "ini_game_data/block_parser.rs"]
mod block_parser;
use block_parser::{
    parse_bool, parse_color_int, parse_game_data_block, parse_int, parse_real, parse_rgb_color,
    parse_u32,
};

#[path = "ini_game_data/runtime_sync.rs"]
mod runtime_sync;
use runtime_sync::{
    alternate_mouse_preference_value, apply_alternate_mouse_preference,
    apply_option_preferences_overlay, apply_to_runtime_global_data, display_gamma_from_slider,
    load_option_preferences, scroll_factor_from_preferences, sync_runtime_global_data_from_ini,
};

#[path = "ini_game_data/rule_projections.rs"]
mod rule_projections;
pub use rule_projections::{
    HistoricDamageLimitRules, ObjectHealthRules, ProductionEnergyRules, PromotionContentRules,
    SellPercentageRules,
};

#[path = "ini_game_data/body_auto_particle_rules.rs"]
mod body_auto_particle_rules;
pub use body_auto_particle_rules::BodyAutoParticleRules;

#[path = "ini_game_data/body_damage_rules.rs"]
mod body_damage_rules;
pub use body_damage_rules::BodyDamageRules;
#[path = "ini_game_data/tunnel_capacity_rules.rs"]
mod tunnel_capacity_rules;
pub use tunnel_capacity_rules::TunnelCapacityRules;
#[path = "ini_game_data/combat_bonus_rules.rs"]
mod combat_bonus_rules;
pub use combat_bonus_rules::CombatBonusRules;
#[path = "ini_game_data/lighting_rules.rs"]
mod lighting_rules;
pub use lighting_rules::{LightingContentRules, TerrainTrackRules, TerrainWaterRules};

#[path = "ini_game_data/camera_rules.rs"]
mod camera_rules;
#[path = "ini_game_data/physics_rules.rs"]
mod physics_rules;
#[path = "ini_game_data/power_bar_rules.rs"]
mod power_bar_rules;
pub use camera_rules::CameraContentRules;
pub use physics_rules::PhysicsContentRules;
pub use power_bar_rules::PowerBarRules;

mod camera_clip_rules;
pub use camera_clip_rules::CameraClipRules;

mod camera_shake_rules;
pub use camera_shake_rules::CameraShakeRules;

#[path = "ini_game_data/camera_input_rules.rs"]
mod camera_input_rules;
mod camera_movement_rules;
pub use camera_input_rules::CameraInputRules;
pub use camera_movement_rules::CameraMovementRules;

#[cfg(any(debug_assertions, feature = "internal"))]
mod debug_fields;

#[cfg(test)]
#[path = "ini_game_data/tests.rs"]
mod tests;
