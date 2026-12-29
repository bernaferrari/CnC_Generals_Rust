//! Motion layer: locomotor commands for the planned phase.
//!
//! The flight states never integrate motion themselves; they set locomotor
//! goals and properties and the owned locomotor moves the body.
//! [`ChinookMotionPlan`] is a pure projection of the phase machine; the
//! `apply_chinook_motion` step writes it onto the owner in the original order.

use super::*;
use generals_sim::chinook::{ChinookAi, ChinookAiState as State, ChinookFlightStatus as Flight};

/// Locomotor commands derived from one Chinook's phase after this frame's
/// transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ChinookMotionPlan {
    /// Phase waypoint in world space (`ai.dest` is `[x, z, y]`).
    pub(super) destination: Vec3,
    /// Locomotor preferred height: zero while landing or landed.
    pub(super) preferred_height: f32,
    /// Landing / taking off: PRECISE_Z + ULTRA_ACCURATE and explicit goal.
    pub(super) precise_now: bool,
    /// Landed: `chooseLocomotorSet` picks TAXIING.
    pub(super) landed: bool,
    /// HeadOffMap: allow leaving the map through the locomotor.
    pub(super) head_off_map: bool,
    /// HeadOffMap was entered this frame: always reissue the path.
    pub(super) entered_head_off_map: bool,
    /// Move-to-evac phases flag the pending evacuation on the path order.
    pub(super) evacuating: bool,
    /// Phase drives a two-point path order rather than an explicit goal.
    pub(super) follows_path: bool,
    /// HeadOffMap left the map extent: the owner is destroyed.
    pub(super) destroyed: bool,
}

impl ChinookMotionPlan {
    pub(super) fn from_ai(ai: &ChinookAi, previous_state: State) -> Self {
        let [x, z, y] = ai.dest;
        let head_off_map = ai.state == State::HeadOffMap;
        let evacuating = matches!(ai.state, State::MoveToAndEvac | State::MoveToAndEvacAndExit);
        Self {
            destination: Vec3::new(x, y, z),
            preferred_height: match ai.flight_status {
                Flight::Landed | Flight::Landing => 0.,
                _ => ai.preferred_height,
            },
            precise_now: matches!(ai.flight_status, Flight::Landing | Flight::TakingOff),
            landed: ai.flight_status == Flight::Landed,
            head_off_map,
            entered_head_off_map: head_off_map && ai.state != previous_state,
            evacuating,
            follows_path: evacuating || head_off_map || ai.state == State::MoveToAndLand,
            destroyed: ai.destroyed,
        }
    }
}

impl GameLogic {
    /// Write the motion plan onto the owner's locomotor and path state.
    pub(super) fn apply_chinook_motion(
        &mut self,
        id: ObjectId,
        plan: &ChinookMotionPlan,
        was_landing: bool,
        was_taking_off: bool,
    ) {
        let Some(obj) = self.objects.get_mut(&id) else {
            return;
        };
        let p = obj.get_position();
        let destination = plan.destination;
        obj.motion.locomotor.loco_preferred_height = plan.preferred_height;
        if plan.head_off_map {
            // C++ ChinookHeadOffMapState::onEnter: original-position
            // move order permits leaving the map through the locomotor.
            obj.set_allow_invalid_position(true);
        }
        if plan.follows_path
            && (plan.entered_head_off_map || (obj.movement.path.is_empty() && !obj.status.moving))
        {
            obj.movement.set_path_coords(vec![p, destination]);
            obj.movement.path_cursor = obj.movement.path.cursor_at_ordinal(1);
            obj.movement.target_position = Some(destination);
            obj.set_locomotor_goal_position_on_path();
            obj.motion.navigation.is_attack_path = false;
            obj.motion.navigation.is_exact_path = false;
            obj.refresh_follow_path_extra_distance();
            obj.set_ai_state(
                AIState::Moving,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.status.moving = true;
            let evacuating = plan.evacuating;
            obj.unit_ai_runtime.update_transport_movement(|movement| {
                movement.pending_evacuate = evacuating;
            });
        }
        if plan.landed {
            // C++ ChinookAIUpdate::chooseLocomotorSet — CHINOOK_LANDED → TAXIING.
            obj.apply_taxiing_locomotor_set_for_surfaces_in(
                0,
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
        } else if obj
            .motion.locomotor.cur_locomotor_set
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("SET_TAXIING"))
        {
            obj.apply_airborne_locomotor_set_in(self.rules.combat_rules.locomotor_definitions.receiving());
        }
        // C++ ChinookTakeoffOrLandingState::onEnter/onExit (ChinookAIUpdate.cpp:223-225, :294-295).
        if plan.precise_now {
            obj.set_precise_z_and_ultra_accurate(true);
        } else if was_landing || was_taking_off {
            obj.set_precise_z_and_ultra_accurate(false);
        }
        if plan.destroyed {
            obj.status.destroyed = true;
        }
        self.resolve_installed_path_layers(id);
        if plan.precise_now {
            // C++ setLocomotorGoalPositionExplicit(m_destLoc) each update.
            if let Some(obj) = self.objects.get_mut(&id) {
                obj.set_locomotor_goal_position_explicit(destination);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landing_phase_zeroes_height_and_drives_an_explicit_goal() {
        let mut ai = ChinookAi::new_combat([10.0, 20.0, 80.0]);
        ai.wanting_enter_or_exit = true;
        ai.tick_idle_auto_land();
        let plan = ChinookMotionPlan::from_ai(&ai, State::Idle);
        assert!(plan.precise_now);
        assert!(!plan.follows_path);
        assert_eq!(plan.preferred_height, 0.0);
        // AI `[x, z, y]` maps to world `(x, y, z)` with y up.
        assert_eq!(plan.destination, Vec3::new(10.0, 0.0, 20.0));
    }

    #[test]
    fn move_to_evac_follows_a_path_at_cruise_height() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 80.0]);
        ai.command_evac([40.0, 30.0, 0.0], false);
        let plan = ChinookMotionPlan::from_ai(&ai, State::Idle);
        assert!(plan.follows_path && plan.evacuating);
        assert!(!plan.precise_now && !plan.landed && !plan.head_off_map);
        assert_eq!(plan.preferred_height, ai.preferred_height);
        assert_eq!(plan.destination, Vec3::new(40.0, 0.0, 30.0));
    }

    #[test]
    fn head_off_map_reissues_its_path_only_on_entry() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 80.0]);
        ai.command_evac([30.0, 0.0, 0.0], true);
        ai.pos = [30.0, 0.0, 80.0];
        ai.begin_takeoff_and_exit();
        ai.pos = ai.dest;
        ai.update_from_observed_pose();
        assert_eq!(ai.state, State::HeadOffMap);
        let entered = ChinookMotionPlan::from_ai(&ai, State::TakeoffAndExit);
        assert!(entered.head_off_map && entered.entered_head_off_map && entered.follows_path);
        let continuing = ChinookMotionPlan::from_ai(&ai, State::HeadOffMap);
        assert!(continuing.head_off_map && !continuing.entered_head_off_map);
        assert!(!continuing.evacuating);
    }

    #[test]
    fn landed_phase_selects_taxiing() {
        let mut ai = ChinookAi::new_vanilla([0.0, 0.0, 0.0]);
        ai.flight_status = Flight::Landed;
        let plan = ChinookMotionPlan::from_ai(&ai, State::Idle);
        assert!(plan.landed && !plan.precise_now);
        assert_eq!(plan.preferred_height, 0.0);
    }
}
