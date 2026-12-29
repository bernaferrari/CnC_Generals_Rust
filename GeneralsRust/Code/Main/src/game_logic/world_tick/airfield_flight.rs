//! Airfield helipad flight controller (`JetAIUpdate` HeliTakeoffOrLandingState,
//! JetAIUpdate.cpp:960-1090) and the parking hangar-door animation.
//!
//! The controller is split into explicit layers; this file only sequences
//! the per-aircraft step in the original observation order:
//!
//! 1. [`intent`] — landing orders and the repaired-helicopter auto-takeoff.
//! 2. [`planning`] — pad / approach waypoints and the two-leg arrival plan.
//! 3. [`motion`] — locomotor goals and flight properties for each leg.
//! 4. [`contact`] — touchdown on the pad: dock, runway release, rearm.
//! 5. [`animation`] — hangar door hold-open model state per parking stall.

use super::*;

#[path = "airfield_flight/animation.rs"]
mod animation;
#[path = "airfield_flight/contact.rs"]
mod contact;
#[path = "airfield_flight/intent.rs"]
mod intent;
#[path = "airfield_flight/motion.rs"]
mod motion;
#[path = "airfield_flight/planning.rs"]
mod planning;

use planning::HelipadStep;

impl GameLogic {
    pub(super) fn tick_heli_takeoff_or_landing_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let ids: Vec<ObjectId> = self.logistics.airfields.helipad_motion.aircraft().collect();
        for id in ids {
            self.step_heli_takeoff_or_landing(id, effects)?;
        }
        Ok(())
    }

    pub(super) fn step_heli_takeoff_or_landing(
        &mut self,
        jet_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let Some(state) = self.logistics.airfields.helipad_motion.motion(jet_id) else {
            return Ok(());
        };
        let Some((alive, pos)) = self
            .objects
            .get(&jet_id)
            .map(|jet| (jet.is_alive(), jet.get_position()))
        else {
            self.logistics.airfields.helipad_motion.remove(jet_id);
            return Ok(());
        };
        if !alive {
            self.logistics.airfields.helipad_motion.remove(jet_id);
            return Ok(());
        }
        // Motion: C++ JetAIUpdate.cpp:1073 issues the current leg's explicit
        // goal before polling arrival.
        self.issue_helipad_leg_goal(jet_id, state.goal());
        // Planning: arrival at the leg's point advances or finishes the motion.
        match planning::plan_helipad_step(state, pos) {
            HelipadStep::EnRoute => {}
            // C++ increments the leg index after issuing its goal. The
            // next update issues the following point, without snapping.
            HelipadStep::NextLeg(next) => self.logistics.airfields.helipad_motion.set_motion(jet_id, next),
            HelipadStep::Finished(done) => {
                self.logistics.airfields.helipad_motion.remove(jet_id);
                if done.landing {
                    // Contact: touchdown on the pad.
                    self.finish_helipad_landing(jet_id, done.airfield_id);
                } else {
                    // Motion: hand the airborne helicopter back to its AI.
                    self.finish_helipad_takeoff(jet_id, effects)?;
                }
            }
        }
        Ok(())
    }
}
