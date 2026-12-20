//! Host combat `impl GameLogic` — `infantry_weapons`.
//! Child of `world_combat` (itself a child of `game_logic.rs`).
//!
//! Submodules under `infantry_weapons/` own cohesive parts of this domain:
//! - `object_behavior_updates`: Prone, float, checkpoint, radius-decal, steering, enemy-near, base-regenerate, and tensile-formation updates.
//! - `ocl_special_power_and_fuel_air`: OCL special-power planning/execution, Fuel Air slow-death blasts, and smart-bomb homing.
//! - `ocl_weapons_and_scud_storm`: OCL debris/fire-weapon/attack execution, FireWeaponPower, and ScudStorm salvo scheduling.
//! - `scud_nuke_and_quad`: SCUD area/poison zones (test-only), Nuke Cannon radiation zones, and Quad Cannon barrel tiers.
//! - `spectre_and_decals`: Delivery radius decals and Spectre Gunship deployment/flight updates.
#![allow(unused_imports, non_snake_case)]

mod object_behavior_updates;
mod ocl_special_power_and_fuel_air;
mod ocl_weapons_and_scud_storm;
mod scud_nuke_and_quad;
mod spectre_and_decals;

use super::super::*;

#[cfg(test)]
#[path = "base_regenerate_owner_tests.rs"]
mod base_regenerate_owner_tests;

#[cfg(test)]
#[path = "float_instance_owner_tests.rs"]
mod float_instance_owner_tests;
