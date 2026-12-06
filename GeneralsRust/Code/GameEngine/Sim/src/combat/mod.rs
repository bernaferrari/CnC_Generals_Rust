//! Weapon delivery, projectile flight, and impacts for one simulation.

pub mod bezier;
pub mod booby_trap;
pub mod combat_effect_snapshot;
pub mod countermeasure_diversion;
pub mod countermeasures;
pub mod damage_admission;
mod damage_event;
pub mod historic_damage;
pub mod missile_goal;
pub mod missile_launch;
pub mod missile_motion;
pub mod neutron_missile;
pub mod laser_beam;
pub mod point_defense;
pub mod projectile;
pub mod projectile_arena;
pub mod projectile_contact;
pub mod projectile_flight;
pub mod projectile_impact;
pub mod projectile_lifecycle;
pub mod projectile_snapshot;
pub mod projectile_stream;
mod shots;

pub use damage_event::DamageEvent;
pub use shots::{
    DelayedDamage, PendingCombatSnapshot, PendingProjectile, ProjectileLaunchContext,
    ProjectileSpeedUnit, ShotQueue, is_instant_weapon_speed,
};
