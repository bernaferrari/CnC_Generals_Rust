//! Host scripts `impl GameLogic` — `angry_mob_aurora`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! CIA / firewall / inferno / angry mob / aurora
//!
//! Submodules under `angry_mob_aurora/` own cohesive parts of this domain:
//! - `cia_spy_vision`: CIA Intelligence and China Satellite Hack SpyVision.
//! - `firewall_inferno`: China FireWall/Firestorm and Inferno Cannon fire zones.
//! - `angry_mob`: GLA Angry Mob, SpawnBehavior aggregate, and member follow.
//! - `aurora_bombs`: America Aurora dive bombs and FuelAir gas objects.
//! - `spawn_behavior_parity`: SpawnBehavior and MobMemberSlavedUpdate parity tests.
#![allow(unused_imports, non_snake_case)]

mod angry_mob;
mod aurora_bombs;
mod cia_spy_vision;
mod firewall_inferno;
#[cfg(test)]
mod spawn_behavior_parity;

use super::super::*;
