//! Host tick `impl GameLogic` — `attack`.
#![allow(unused_imports, non_snake_case)]
use super::super::*;

mod aim_and_fire;
mod paths;
mod pursuit;
mod engage;
pub(super) use engage::HULL_TURN_PER_TICK;
mod turret_state;
mod turret_target;

/// C++ TurretAIAimTurretState REL_THRESH (~2°).
const TURRET_REL_THRESH_RAD: f32 = 0.035;
/// C++ TurretAI::updateTurretAI ENABLE_SWEEP_FRAME_COUNT.
const ENABLE_SWEEP_FRAME_COUNT: u32 = 3;
use crate::game_logic::object::turret_runtime::{HostTurretTargetKind, seed_host_turret_extra};

fn host_template_is_bridge(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("bridge") && !n.contains("tower") && !n.contains("scaffold")
}

fn nearer_bridge_attack_point(from: glam::Vec3, victim_pos: glam::Vec3, span: f32) -> glam::Vec3 {
    let half = span.max(20.0);
    let a = glam::Vec3::new(victim_pos.x - half, victim_pos.y, victim_pos.z);
    let b = glam::Vec3::new(victim_pos.x + half, victim_pos.y, victim_pos.z);
    if from.distance_squared(a) <= from.distance_squared(b) {
        a
    } else {
        b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PursuitPathCheck {
    Exit,
    Wait,
    Unchanged,
    Repath,
}

// AIStates.cpp:2815-2854. Only a due check consumes the ten-frame interval.
fn pursuit_path_check(unit: &Object, frame: u32, target: glam::Vec3) -> PursuitPathCheck {
    if unit.motion.blocking.is_blocked_and_stuck {
        return PursuitPathCheck::Exit;
    }
    if unit.motion.navigation.waiting_for_path {
        return PursuitPathCheck::Wait;
    }
    if !unit.movement.path.is_empty() {
        if frame.wrapping_sub(unit.approach_timestamp())
            < crate::game_logic::MIN_RECOMPUTE_TIME_RESIDUAL
        {
            return PursuitPathCheck::Wait;
        }
        if unit.prev_victim_pos().is_some_and(|pos| {
            crate::game_logic::is_same_position_residual(unit.get_position(), pos, target)
        }) {
            return PursuitPathCheck::Unchanged;
        }
    }
    PursuitPathCheck::Repath
}

#[cfg(test)]
#[path = "turret_owner_tests.rs"]
mod turret_owner_tests;

/// C++ AIStates.cpp:1096-1100 outOfWeaponRangeObject: an object that is
/// KINDOF_SPAWNS_ARE_THE_WEAPONS is treated as on the ground (view-block check).
fn spawns_are_the_weapons_forces_on_ground(obj: &Object) -> bool {
    obj.is_kind_of(crate::game_logic::KindOf::SpawnsAreTheWeapons)
}

#[cfg(test)]
mod spawns_are_the_weapons_on_ground_tests {
    use super::spawns_are_the_weapons_forces_on_ground;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    #[test]
    fn out_of_range_on_ground_uses_spawns_are_the_weapons_kindof_not_name() {
        let mut kind_t = ThingTemplate::new("GLAHiveSite");
        kind_t.add_kind_of(KindOf::SpawnsAreTheWeapons);
        let kind_obj = Object::new(kind_t, ObjectId(1), Team::GLA);
        assert!(
            spawns_are_the_weapons_forces_on_ground(&kind_obj),
            "KINDOF_SPAWNS_ARE_THE_WEAPONS forces onGround (AIStates.cpp:1096)"
        );
        let name_t = ThingTemplate::new("GLAStingerSiteLookalike");
        let name_obj = Object::new(name_t, ObjectId(2), Team::GLA);
        assert!(
            !spawns_are_the_weapons_forces_on_ground(&name_obj),
            "a Stinger-named object without the kindof must not be forced onGround"
        );
    }
}
