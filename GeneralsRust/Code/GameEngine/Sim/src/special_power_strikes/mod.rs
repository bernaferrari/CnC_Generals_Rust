//! Queued special-power strikes and their persistent damage fields.
//!
//! Simulation-owned data types, registry, and plain-data planners for the
//! host superweapon strikes. Beam driving reads the simulation terrain and
//! waypoints. Main applies the resulting effects to its objects and presentation.
//!
//! C++ behavioral references: SpecialPowerModule / OCLSpecialPower,
//! SpectreGunshipUpdate, ParticleUplinkCannonUpdate, NeutronMissileSlowDeath,
//! DeliverPayloadNugget, and the Weapon.ini residue tables quoted per item.

mod a10_strike;
mod artillery_barrage;
mod carpet_bomb;
mod cruise_missile;
mod fields;
mod neutron_slow_death;
mod particle_uplink;
mod particle_uplink_updates;
mod radiation;
mod registry;
mod registry_fields;
mod registry_impact;
mod registry_snapshot;
mod scud_storm;
mod spectre;
mod spectre_science;
mod strike;
mod superweapon_kind;
mod toxin;
mod types;

pub use a10_strike::*;
pub use artillery_barrage::*;
pub use carpet_bomb::*;
pub use cruise_missile::*;
pub use fields::*;
pub use neutron_slow_death::*;
pub use particle_uplink::*;
pub use particle_uplink_updates::particle_waypoint_initial_override;
pub use radiation::*;
pub use registry::*;
pub use registry_snapshot::SpecialPowerStrikeRegistrySnapshot;
pub use scud_storm::*;
pub use spectre::*;
pub use spectre_science::*;
pub use strike::*;
pub use superweapon_kind::*;
pub use toxin::*;
pub use types::horizontal_distance;
pub use types::{SP_LOGIC_FPS, duration_ms_to_logic_frames, lifetime_update_fixed_frames};

#[cfg(test)]
mod tests;
