//! Host tick `impl GameLogic` — `teams`.
//!
//! Submodules under `teams/` own cohesive parts of this domain:
//! - `admission`: receiving team identity, creation effects, and death callbacks.
//! - `member_admission`: prepared Team membership admission and Energy influence.
//! - `panic`: `AI_PANIC` waypoint-path state and ticking.
//! - `guard_retaliation`: mood auto-acquire, guard vision/scan ranges, and guard retaliation.
//! - `roster_and_attitude`: attitude tokens, team AI defaults, census, and repulsor flags.
//! - `wander`: locomotor sets, wander path/in-place ticks, and repulsor queries.
//! - `script_actions`: script team actions and idle crate pickup.
#![allow(unused_imports, non_snake_case)]
mod admission;
mod member_admission;
mod panic;
mod guard_retaliation;
mod roster_and_attitude;
mod script_actions;
mod wander;
#[cfg(test)]
mod retaliation_owner_tests;
#[cfg(test)]
mod wander_owner_tests;
use super::super::*;

/// Canonical CPP playerName, never the separately editable display label.
pub(in crate::game_logic) fn default_team_owner_name(player: &Player) -> Option<&str> {
    player.script_identity()
}

#[cfg(test)]
#[path = "guard_movement_owner_tests.rs"]
mod guard_movement_owner_tests;

/// C++ `PATHFIND_CELL_SIZE_F`.
const HOST_WANDER_CELL: f32 = 10.0;

use generals_sim::object::ai::{
    WanderInPlace, WanderPath, WanderState, repulsor_scan_interval, sample_wander_group_offset,
    sample_wander_in_place_offset, step_repulsor_timer,
};

fn apply_wander_group_offset(pos: glam::Vec3, offset: glam::Vec2) -> glam::Vec3 {
    glam::Vec3::new(pos.x + offset.x, pos.y, pos.z + offset.y)
}

/// Leftover `the_ai.find_closest_repulsor` then live leftover-faithful host port.
fn wander_has_repulsor(logic: &GameLogic, id: ObjectId, vision: f32) -> bool {
    // Query the driving world's objects; `the_ai()` is a different owner and
    // can resolve a same-ID object from another match.
    logic.find_closest_repulsor(id, vision).is_some()
}

fn host_wander_choose_hop(
    random: &game_engine::common::random_value::SessionRandom,
    obj: &crate::game_logic::object::Object,
    origin: glam::Vec3,
) -> glam::Vec3 {
    let radius = obj
        .motion
        .locomotor
        .selected_locomotor_definition
        .as_deref()
        .map(|binding| binding.wander_about_point_radius);
    let offset = sample_wander_in_place_offset(radius, |min, max| random.next_int(min, max));
    apply_wander_group_offset(origin, offset)
}

fn host_wander_horiz_dist_sq(a: glam::Vec3, b: glam::Vec3) -> f32 {
    let dx = a.x - b.x;
    let dz = a.z - b.z;
    dx * dx + dz * dz
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "teams/terrain_owner_tests.rs"]
mod terrain_owner_tests;

#[cfg(test)]
#[path = "default_team_identity_tests.rs"]
mod default_team_identity_tests;

#[cfg(test)]
#[path = "team_identity_owner_tests.rs"]
mod identity_owner_tests;
