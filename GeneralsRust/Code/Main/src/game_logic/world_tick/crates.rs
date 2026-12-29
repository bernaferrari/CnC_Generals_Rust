//! Host tick `impl GameLogic` — `crates`.
//!
//! Submodules under `crates/` own cohesive parts of this domain:
//! - `command_button_hunt`: `CommandButtonHuntUpdate` arming, scanning, ticking, helpers, and tests.
//! - `deploy_style`: `DeployStyleAIUpdate` pack/unpack timers and fire-readiness gating.
//! - `assault_transport`: `AssaultTransportAIUpdate` member tracking, eject/retrieve, and final orders.
//! - `hijacker_and_battle_bus`: BattleBus slow-death handling and `HijackerUpdate` ride/eject/veterancy.
//! - `crate_pickups`: crate creation on death, AI notification, pickup behaviors, and script name transfer.
#![allow(unused_imports, non_snake_case)]
mod assault_transport;
mod command_button_hunt;
mod crate_pickups;
mod deploy_style;
mod hijacker_and_battle_bus;
use super::super::*;

impl GameLogic {
    pub fn try_idle_repulse(&mut self, unit_id: ObjectId) -> bool {
        if !self.enable_repulsors {
            return false;
        }
        let (vision, is_idle, can_be, alive, pos) = {
            let Some(u) = self.objects.get(&unit_id) else {
                return false;
            };
            if !u.is_alive() || u.status.destroyed {
                return false;
            }
            if !u.is_kind_of(crate::game_logic::KindOf::CanBeRepulsed) {
                return false;
            }
            // C++ ai->isIdle()
            let idle = matches!(u.ai_state(), crate::game_logic::AIState::Idle)
                && u.target.is_none()
                && u.movement_yield.move_away_from.is_none();
            if !idle {
                return false;
            }
            let vision = u.vision.vision_range.max(50.0);
            (vision, idle, true, true, u.get_position())
        };
        let _ = (is_idle, can_be, alive, pos);
        let Some((rep_id, _)) = self.find_closest_repulsor(unit_id, vision) else {
            return false;
        };
        let rep_pos = match self.objects.get(&rep_id) {
            Some(r) => r.get_position(),
            None => return false,
        };
        self.apply_host_locomotor_set_at_cell(
            unit_id,
            crate::game_logic::host_upgrade_module::HostLocomotorSetKind::Panic,
            true,
        );
        if let Some(u) = self.objects.get_mut(&unit_id) {
            u.ai_move_away_from_unit(rep_id, rep_pos);
            if u.collision.ignore_collisions_until_frame > 0 && u.collision.ignore_collisions_until_frame < 100_000 {
                u.collision.ignore_collisions_until_frame = self.frame.saturating_add(60);
            }
            // C++ AIMoveAwayFromRepulsorsState::onEnter (AIStates.cpp:2265).
            u.set_adjust_destinations(false);
            let _ = u.begin_request_safe_path(
                rep_id,
                u.movement_yield.move_away_destination.unwrap_or(rep_pos),
                self.frame,
            );
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
#[path = "crates/hijacker_owner_tests.rs"]
mod hijacker_owner_tests;

#[path = "crates/parachute_owner.rs"]
mod parachute_owner;
