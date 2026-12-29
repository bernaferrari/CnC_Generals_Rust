//! Motion layer: locomotor commands for helipad takeoff and landing legs.
//!
//! Locomotor/physics own pose integration; the old positioning code is
//! disabled in C++ (JetAIUpdate.cpp:1040-1065). These steps only set goals
//! and flight properties.

use super::*;

impl GameLogic {
    /// C++ `HeliTakeoffOrLandingState::onEnter`: install the two-leg motion
    /// and steer the locomotor at its first point.
    pub(in super::super) fn begin_heli_takeoff_or_landing(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        parking: glam::Vec3,
        approach: glam::Vec3,
        landing: bool,
    ) {
        let motion = HelipadMotion::new(airfield_id, parking, approach, landing);
        self.logistics.airfields.helipad_motion.set_motion(jet_id, motion);
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.status.airborne_target = true;
            // C++ HeliTakeoffOrLandingState::onEnter (JetAIUpdate.cpp:975-976).
            jet.set_precise_z_and_ultra_accurate(true);
            if jet.ai_state() != AIState::Moving {
                jet.set_ai_state(
                    AIState::Moving,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
            }
            jet.set_status_moving(true);
            jet.movement.clear_path();
            jet.set_locomotor_goal_position_explicit(motion.goal());
        }
    }

    /// C++ JetAIUpdate.cpp:1073: the current leg's explicit goal, every update.
    pub(super) fn issue_helipad_leg_goal(&mut self, jet_id: ObjectId, goal: glam::Vec3) {
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.set_locomotor_goal_position_explicit(goal);
        }
    }

    /// Takeoff complete: idle the AI and clear the takeoff flight properties.
    pub(super) fn finish_helipad_takeoff(
        &mut self,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let needs_idle = self.objects.get(&jet_id).is_some_and(|jet| {
            jet.ai_state() != AIState::Idle || jet.unit_ai_runtime.root_state() != AIState::Idle
        });
        if needs_idle {
            self.set_ai_state_decision_aware_with_effects(jet_id, AIState::Idle, effects)?;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.set_precise_z_and_ultra_accurate(false);
            jet.set_allow_invalid_position(false);
            jet.status.airborne_target = true;
            jet.set_status_moving(false);
            jet.movement.clear_path();
            jet.movement.target_position = None;
        }
        Ok(())
    }
}
