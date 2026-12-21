//! Host WeaponStore bootstrap for template → weapon binding.
//!
//! # Why the GameLogic WeaponStore is often empty
//!
//! 1. `gamelogic::initialize_weapon_store()` only constructs an empty store.
//! 2. Full Weapon.ini population happens when AssetManager loads BIG archives
//!    (`assets::ini_template_loader::load_weapon_templates`). Headless unit tests
//!    and many host probes never open archives, so the store stays empty and
//!    `ThingTemplate::resolve_primary_weapon` falls back to `Weapon::default()`.
//! 3. Engine startup also parses Weapon.ini into Common's separate
//!    `game_engine::common::ini::ini_weapon` store (INI block table). That is
//!    **not** the GameLogic store that `ThingTemplate::weapon_from_store` reads.
//!
//! This module is the reliable host-side fill path:
//! - Prefer loading extracted / shipped `Data/INI/Weapon.ini` when present on disk
//! - Always seed a small set of golden-unit weapons if still missing
//!
//! Fail-closed: seeding known host weapons is not full Weapon.ini parity.
//! Secondary slots (`Weapon = SECONDARY Name`) are seeded for known units only;
//! full WeaponSet upgrade matrices are deferred.
//!
//! # Secondary combat residual (host `update_combat`)
//!
//! Binding alone is not enough: fire must consider `Object.secondary_weapon`.
//! Fail-closed host rules (not full AutoChoose / PreferredAgainst):
//! - Prefer secondary vs structures when secondary damage ≥ primary (or primary cannot fire).
//! - Otherwise primary first; secondary when primary is reloading / OOR (alternate fire).
//! - Player `active_weapon_slot == 1` forces secondary preference when ready + in range.
//! - Ground force-fire still uses primary only.

// Restricted re-exports so impl submodules can `use super::*;`
// without dumping the parent crate surface through `pub use`.
pub(in crate::game_logic::weapon_bootstrap) use gamelogic::weapon::{WeaponTemplate, with_weapon_store, with_weapon_store_mut};
pub(in crate::game_logic::weapon_bootstrap) use generals_sim::weapon::WeaponAntiMask;
use glam::Vec3;

mod names;
pub use names::*;
mod pitch_range;
pub use pitch_range::*;
mod reload_aim;
pub(crate) use reload_aim::host_delay_between_shots_secs_with_rof_and_random;
pub use reload_aim::*;
mod scatter;
pub(crate) use scatter::{seed_scatter_radius_for, seed_scatter_radius_vs_infantry_for};

#[derive(Clone, Copy, Default)]
pub(crate) struct ReceivingWeaponRadii {
    pub primary_damage: f32,
    pub secondary_damage: f32,
    pub scatter: f32,
    pub scatter_infantry: f32,
    pub scatter_target_scalar: f32,
}

/// Values consumed by the presentation cursor for one concrete weapon slot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeaponCursorRadii {
    pub damage: f32,
    pub scatter: f32,
    pub continue_attack: f32,
}

impl ReceivingWeaponRadii {
    pub fn from_template(weapon: &generals_sim::weapon::WeaponDefinition) -> Self {
        Self {
            primary_damage: weapon.primary_damage_radius,
            secondary_damage: weapon.secondary_damage_radius,
            scatter: weapon.scatter_radius,
            scatter_infantry: weapon.infantry_inaccuracy_dist,
            scatter_target_scalar: weapon.scatter_target_scalar,
        }
    }
}
pub(crate) use scatter::scatter_aim_offset_logic;
#[cfg(test)]
pub(crate) use scatter::assert_scatter_miss_is_monotone_in_hit_radius;
pub use scatter::*;
mod collide;
pub(in crate::game_logic) use collide::receiving_splash_templates_equivalent;
pub use collide::*;
mod shock_damage;
pub use shock_damage::*;
pub(crate) use shock_damage::{seed_primary_damage_radius_for, seed_secondary_damage_radius_for};
mod projectile_sound;
pub use projectile_sound::*;
mod projectile_flight;
pub use projectile_flight::*;
pub use generals_sim::combat::projectile_lifecycle::ProjectileLifecycle as HostProjectileLifecycle;
pub(crate) use generals_sim::combat::projectile_lifecycle::{
    parse_dumb_projectile_lifecycle, parse_missile_lifecycle,
};
mod damage_kinds;
pub use damage_kinds::*;
mod estimate;
pub use estimate::*;
mod unit_map;
pub use unit_map::*;
mod legacy_store;
pub use legacy_store::{register_weapons_from_ini_text, with_weapons_from_ini_text};
pub(crate) use legacy_store::publish_archive_weapon_definitions;
pub(in crate::game_logic) use legacy_store::{legacy_weapon_definition, read_legacy_weapon_definition};
#[cfg(test)]
pub(crate) use legacy_store::register_weapon_template;
mod store;
pub use store::*;
mod extra_bonus;
pub use extra_bonus::*;

#[cfg(test)]
mod tests;
