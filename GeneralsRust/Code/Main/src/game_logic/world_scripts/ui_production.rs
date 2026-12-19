//! Host scripts `impl GameLogic` — `ui_production`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! update_ui_state / build legality / production / stealth science
#![allow(unused_imports, non_snake_case)]
use super::super::*;

use crate::{read_or_recover, write_or_recover};

#[path = "ordinary_build_site.rs"]
mod ordinary_build_site;

mod build_prerequisites;
mod command_queue;
mod construction_site;
mod placement_geometry;
mod placement_legality;
mod production_commands;
mod ui_state;

use placement_geometry::PlacementShape;

#[cfg(test)]
#[path = "production_player_policy_owner_tests.rs"]
mod production_player_policy_owner_tests;

#[cfg(test)]
#[path = "production_facility_cache_tests.rs"]
mod production_facility_cache_tests;
