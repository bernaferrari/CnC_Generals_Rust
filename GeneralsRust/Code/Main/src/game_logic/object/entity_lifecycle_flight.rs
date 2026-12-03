//! Later gun-projectile flight residuals (MissileAIUpdate / DumbProjectile).
//!
//! C++ Object::xfer v9 persists these inside per-module snapshots
//! (Object.cpp:4264-4356). `ProjectileFlightResiduals.v2` is the exact
//! flattened wire layout below, independent of the live Object owner fields:
//! deleted Tomahawk mirror state remains in the table for decode alignment,
//! is captured as defaults, and is read-and-discarded on apply.

use super::Object;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct LaterProjectileFlight {
    pub helix_napalm_bomb_projectile: bool,
    pub tomahawk_missile_projectile: bool,
    pub tomahawk_missile_aim: Option<[f32; 3]>,
    pub tomahawk_missile_travelled: f32,
    pub tomahawk_missile_fuel_expires_frame: Option<u32>,
    pub aurora_bomb_projectile: bool,
    pub aurora_bomb_aim: Option<[f32; 3]>,
    pub aurora_bomb_mission_id: Option<u32>,
    pub ecm_missile_jammed: bool,
}

impl LaterProjectileFlight {
    pub(crate) fn present(object: &Object) -> bool {
        object.helix_napalm_bomb_projectile
            || object.aurora_bomb_projectile
    }

    pub(crate) fn from_object(object: &Object) -> Self {
        Self {
            helix_napalm_bomb_projectile: object.helix_napalm_bomb_projectile,
            // Tomahawk flight is owned by the authored combat projectile. These
            // fields remain only so v2 bytes keep their exact positions.
            tomahawk_missile_projectile: false,
            tomahawk_missile_aim: None,
            tomahawk_missile_travelled: 0.0,
            tomahawk_missile_fuel_expires_frame: None,
            aurora_bomb_projectile: object.aurora_bomb_projectile,
            aurora_bomb_aim: object.aurora_bomb_aim,
            aurora_bomb_mission_id: object.aurora_bomb_mission_id,
            // The deleted Object sticky bit was never C++ m_isJammed parity;
            // preserve only its positional wire slot.
            ecm_missile_jammed: false,
        }
    }

    pub(crate) fn apply(self, object: &mut Object) {
        object.helix_napalm_bomb_projectile = self.helix_napalm_bomb_projectile;
        // Read-and-discard the deleted Tomahawk mirror values; aurora/helix
        // positions in this same v2 layout remain live object residuals.
        object.aurora_bomb_projectile = self.aurora_bomb_projectile;
        object.aurora_bomb_aim = self.aurora_bomb_aim;
        object.aurora_bomb_mission_id = self.aurora_bomb_mission_id;
        // Read-and-discard the deleted Object sticky bit.
    }
}

/// Pre-v2 `ProjectileFlightResiduals` payload layout (decode only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub(crate) struct LegacyLaterProjectileFlight {
    pub comanche_rocket_pod_projectile: bool,
    pub comanche_rocket_pod_projectile_expires_frame: Option<u32>,
    pub stealth_jet_missile_projectile: bool,
    pub stealth_jet_missile_aim: Option<[f32; 3]>,
    pub stealth_jet_missile_intended: Option<u32>,
    pub stealth_jet_missile_travelled: f32,
    pub stealth_jet_missile_fuel_expires_frame: Option<u32>,
    pub stealth_jet_missile_ignition_frame: Option<u32>,
    pub helix_napalm_bomb_projectile: bool,
    pub scud_launcher_missile_projectile: bool,
    pub scud_launcher_missile_toxin: bool,
    pub scud_launcher_missile_aim: Option<[f32; 3]>,
    pub scud_launcher_missile_travelled: f32,
    pub scud_launcher_missile_fuel_expires_frame: Option<u32>,
    pub tomahawk_missile_projectile: bool,
    pub tomahawk_missile_aim: Option<[f32; 3]>,
    pub tomahawk_missile_travelled: f32,
    pub tomahawk_missile_fuel_expires_frame: Option<u32>,
    pub aurora_bomb_projectile: bool,
    pub aurora_bomb_aim: Option<[f32; 3]>,
    pub aurora_bomb_mission_id: Option<u32>,
    pub rocket_buggy_missile_projectile: bool,
    pub rocket_buggy_missile_aim: Option<[f32; 3]>,
    pub rocket_buggy_missile_intended: Option<u32>,
    pub rocket_buggy_missile_travelled: f32,
    pub rocket_buggy_missile_fuel_expires_frame: Option<u32>,
    pub neutron_cannon_shell_projectile: bool,
    pub neutron_shell_from: Option<[f32; 3]>,
    pub neutron_shell_aim: Option<[f32; 3]>,
    pub neutron_shell_launch_frame: Option<u32>,
    pub neutron_shell_flight_frames: u32,
    pub nuke_cannon_shell_projectile: bool,
    pub nuke_shell_from: Option<[f32; 3]>,
    pub nuke_shell_aim: Option<[f32; 3]>,
    pub nuke_shell_launch_frame: Option<u32>,
    pub nuke_shell_flight_frames: u32,
    pub usa_tank_shell_projectile: bool,
    pub usa_tank_shell_from: Option<[f32; 3]>,
    pub usa_tank_shell_aim: Option<[f32; 3]>,
    pub usa_tank_shell_launch_frame: Option<u32>,
    pub usa_tank_shell_flight_frames: u32,
    pub usa_tank_shell_weapon_speed: f32,
    pub usa_tank_shell_intended: Option<u32>,
    pub ecm_missile_jammed: bool,
}

impl LegacyLaterProjectileFlight {
    /// Read-and-discard: the removed host projectile fields no longer exist; only
    /// state still owned by live updaters is restored.
    pub(crate) fn apply(self, object: &mut Object) {
        object.helix_napalm_bomb_projectile = self.helix_napalm_bomb_projectile;
        // Tomahawk values in legacy layouts are read for alignment and discarded.
        object.aurora_bomb_projectile = self.aurora_bomb_projectile;
        object.aurora_bomb_aim = self.aurora_bomb_aim;
        object.aurora_bomb_mission_id = self.aurora_bomb_mission_id;
        // Read-and-discard the deleted Object sticky bit.
    }
}
