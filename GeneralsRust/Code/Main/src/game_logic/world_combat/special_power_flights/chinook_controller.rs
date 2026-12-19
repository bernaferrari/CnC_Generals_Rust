//! Host driver for `ChinookAIUpdate::update` (ChinookAIUpdate.cpp:1060-1100).
//!
//! The per-frame controller is split into explicit layers. Each layer is a
//! small step with named inputs and outputs; this file only sequences them in
//! the original observation order:
//!
//! 1. [`intent`] — replay a stored `m_pendingCommand` once the parent AI idles.
//! 2. [`planning`] — sample the owner's pose and contain wants, then run the
//!    `generals_sim::chinook::ChinookAi` state machine (phase + waypoint).
//! 3. [`contact`] — landing-site reservation, landing rechecks and the
//!    landed evacuation handshake with the contain domain.
//! 4. [`motion`] — locomotor goals, preferred height, locomotor set and
//!    precise-Z properties derived from the planned phase.
//! 5. [`animation`] — the `loseOneBox` cargo drain that drives the carried
//!    supply-box model state when a flight entry fires.
//!
//! State-entry results (`ChinookFlightEntry`) are consumed by
//! [`GameLogic::apply_chinook_flight_entry`], which fans out to the animation
//! and contact layers exactly where C++ `onEnter` would run.

use super::*;
use generals_sim::chinook::ChinookFlightEntry;

mod animation;
mod contact;
mod intent;
mod motion;
mod planning;

use motion::ChinookMotionPlan;

impl GameLogic {
    #[cfg(test)]
    /// C++ `ChinookAIUpdate::update` residual: auto-land / evac / HeadOffMap / combat-drop height.
    pub fn tick_chinook_ai(&mut self, _dt: f32) -> generals_sim::GameLogicResult<()> {
        self.tick_chinook_ai_with_effects(
            _dt,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
    }

    /// ChinookAIUpdate.cpp:207–269,460–475. Consume the actual entry result
    /// before an arrival check or a receiving passenger removal can run.
    pub(crate) fn apply_chinook_flight_entry(
        &mut self,
        id: ObjectId,
        entry: ChinookFlightEntry,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        if entry == ChinookFlightEntry::None {
            return Ok(());
        }
        if !self.dump_chinook_cargo_on_entry(id, effects) {
            return Ok(());
        }
        if entry != ChinookFlightEntry::Landing {
            return Ok(());
        }
        self.begin_chinook_landing_contact(id)
    }

    pub(crate) fn tick_chinook_ai_with_effects(
        &mut self,
        _dt: f32,
        presentation_effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Flight states observe the owned locomotor's pose. Render/update dt
        // must not grant this callback a second movement integration.
        for id in self.chinook_controller_order() {
            // Intent: ChinookAIUpdate.cpp stored commands run before the
            // parent update's auto-land and state-machine advance.
            let command = self.take_replayed_chinook_command(id);
            self.dispatch_replayed_chinook_command(id, command, presentation_effects)?;

            // Planning: observe, then reconstitute / auto-land.
            let wanting = self.chinook_wants_enter_or_exit(id);
            let Some(prepared) = self.prepare_chinook_flight(id, wanting, command.is_some()) else {
                continue;
            };
            self.apply_chinook_flight_entry(id, prepared.entry, presentation_effects)?;
            let was_landing = prepared.was_landing || prepared.entry == ChinookFlightEntry::Landing;

            // Contact: recheck the reserved landing point.
            self.recheck_chinook_landing_site(id, was_landing, prepared.entry)?;

            // Planning: advance the phase at the observed pose.
            let Some((entry, effect)) = self.advance_chinook_flight(id) else {
                continue;
            };
            self.apply_chinook_flight_entry(id, entry, presentation_effects)?;

            // Contact: landed evacuation with the contain domain.
            if let Some(effect) = effect {
                self.complete_chinook_evacuation_contact(id, effect, presentation_effects)?;
            }

            // Motion: issue locomotor goals for the resulting phase.
            let Some(plan) = self
                .objects
                .get(&id)
                .and_then(|obj| obj.chinook_ai.as_ref())
                .map(|ai| ChinookMotionPlan::from_ai(ai, prepared.previous_state))
            else {
                continue;
            };
            self.apply_chinook_motion(id, &plan, was_landing, prepared.was_taking_off);
        }

        Ok(())
    }
}
