//! Behavior suite extracted from `pilots_and_movement`.
use super::*;
use crate::game_logic::game_logic::StickyBombInitPosition;
use crate::fixture_content::admit_retail_remote_c4;

fn target_position(world: &GameLogic, id: ObjectId) -> Vec3 {
    world.host_object(id).unwrap().get_position()
}

mod explosives;
mod crews_and_upgrades;
mod aircraft_and_spawning;
mod production_and_income;
mod money_crates;
