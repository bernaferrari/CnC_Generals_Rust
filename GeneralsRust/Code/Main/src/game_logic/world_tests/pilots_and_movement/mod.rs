//! Host GameLogic tests — `pilots_and_movement`.
#![allow(unused_imports, non_snake_case, unused_variables)]
use super::super::*;
use super::helpers::*;

fn ensure_ability_opponents(world: &mut GameLogic, caster: Team, target: Team) {
    ensure_test_player_for_team(world, caster);
    ensure_test_player_for_team(world, target);
    let target_id = world.unique_player_id_for_team(target).unwrap();
    world
        .get_player_mut_by_team(caster)
        .unwrap()
        .set_map_relationship(
            target_id,
            game_engine::common::game_common::Relationship::Enemies,
        );
}

// Behavior-named suites keep each test file below the 4k LOC ceiling.
mod hacker_and_special_movement;
mod pilot_and_crate_movement;
