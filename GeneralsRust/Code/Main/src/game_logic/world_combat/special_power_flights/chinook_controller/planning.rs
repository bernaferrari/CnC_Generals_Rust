//! Planning layer: which flight phase and waypoint the Chinook pursues.
//!
//! The phase machine itself is `generals_sim::chinook::ChinookAi`. This layer
//! feeds it the owner's observed pose and contain wants, runs the
//! pre-update (pending-command reconstitution and idle auto-land) and the
//! arrival advance, and reports the entries and evacuation effects that the
//! contact, animation and motion layers must apply.

use super::*;
use generals_sim::chinook::{
    ChinookAi, ChinookAiState, ChinookEvacuation, ChinookFlightEntry, ChinookFlightStatus,
};

/// Result of the observation + pre-update step for one Chinook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PreparedChinookFlight {
    /// Flight status was `Landing` when observed (before the pre-update).
    pub(super) was_landing: bool,
    /// Flight status was `TakingOff` when observed (before the pre-update).
    pub(super) was_taking_off: bool,
    /// AI state before any transition this frame.
    pub(super) previous_state: ChinookAiState,
    /// Entry fired by the pre-update (auto-land / reconstituted evac).
    pub(super) entry: ChinookFlightEntry,
}

/// Observed inputs for one Chinook (owner pose in AI `[x, z, y]` order).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ChinookObservation {
    pub(super) pos: [f32; 3],
    pub(super) parent_idle: bool,
    pub(super) wanting_enter_or_exit: bool,
    pub(super) contained: u32,
}

/// Feed an observation to the phase machine and run its pre-update.
pub(super) fn prepare(
    ai: &mut ChinookAi,
    observed: ChinookObservation,
    replayed_command: bool,
) -> PreparedChinookFlight {
    ai.pos = observed.pos;
    ai.parent_idle = observed.parent_idle;
    ai.wanting_enter_or_exit = observed.wanting_enter_or_exit;
    ai.contained_count = observed.contained;
    let was_landing = matches!(ai.flight_status, ChinookFlightStatus::Landing);
    let was_taking_off = matches!(ai.flight_status, ChinookFlightStatus::TakingOff);
    let previous_state = ai.state;
    let entry = ai.prepare_observed_update(replayed_command);
    PreparedChinookFlight {
        was_landing,
        was_taking_off,
        previous_state,
        entry,
    }
}

/// ChinookAIUpdate.cpp:271 checks a fixed 3D point. For a departing
/// helicopter the climb completes at the same height over the current
/// footprint, even after a lateral translation.
pub(super) fn pin_takeoff_column(ai: &mut ChinookAi) {
    if ai.flight_status == ChinookFlightStatus::TakingOff {
        ai.dest[0] = ai.pos[0];
        ai.dest[1] = ai.pos[1];
    }
}

/// Run the arrival advance unless the contact layer holds the hover.
pub(super) fn advance(
    ai: &mut ChinookAi,
    holding_for_pad: bool,
) -> (ChinookFlightEntry, Option<ChinookEvacuation>) {
    pin_takeoff_column(ai);
    if holding_for_pad {
        (ChinookFlightEntry::None, None)
    } else {
        ai.advance_observed_state()
    }
}

impl GameLogic {
    /// Chinook owners in controller order. Landing entries reserve their
    /// destination for subsequent pilots; Enhanced matches movement priority
    /// even after archive reconstruction.
    pub(super) fn chinook_controller_order(&self) -> Vec<ObjectId> {
        let mut ids: Vec<_> = self
            .objects
            .registered()
            .filter(|(_, o)| o.aircraft.chinook_ai.is_some())
            .map(|(id, _)| *id)
            .collect();
        if self.rules.motion_rules.enhanced() {
            ids.sort_unstable_by_key(|id| std::cmp::Reverse(id.0));
        }
        ids
    }

    /// C++ `hasObjectsWantingToEnterOrExit`: a unit entering, docking or
    /// exiting this owner, or an evacuation the owner itself requested.
    pub(super) fn chinook_wants_enter_or_exit(&self, id: ObjectId) -> bool {
        self.objects.registered_values().any(|o| {
            o.targeting.target == Some(id)
                && matches!(
                    o.ai_state(),
                    AIState::Entering | AIState::Docking | AIState::Exiting
                )
        }) || self
            .objects
            .get(&id)
            .is_some_and(|c| c.transport_movement().pending_evacuate)
    }

    /// Observe the owner and run the pre-update. `None` when the owner or its
    /// Chinook AI is gone.
    pub(super) fn prepare_chinook_flight(
        &mut self,
        id: ObjectId,
        wanting: bool,
        replayed_command: bool,
    ) -> Option<PreparedChinookFlight> {
        let obj = self.objects.get_mut(&id)?;
        let p = obj.get_position();
        let observed = ChinookObservation {
            pos: [p.x, p.z, p.y],
            parent_idle: !obj.status.moving && obj.movement.path.is_empty(),
            wanting_enter_or_exit: wanting,
            contained: obj.contained_unit_ids().len() as u32,
        };
        let ai = obj.aircraft.chinook_ai.as_mut()?;
        Some(prepare(ai, observed, replayed_command))
    }

    /// Advance the phase at the observed pose. `None` when the owner or its
    /// Chinook AI is gone.
    pub(super) fn advance_chinook_flight(
        &mut self,
        id: ObjectId,
    ) -> Option<(ChinookFlightEntry, Option<ChinookEvacuation>)> {
        let enhanced = self.rules.motion_rules.enhanced();
        let ai = self
            .objects
            .get_mut(&id)
            .and_then(|obj| obj.aircraft.chinook_ai.as_mut())?;
        let holding = contact::holding_for_pad(enhanced, ai);
        Some(advance(ai, holding))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(pos: [f32; 3], wanting: bool) -> ChinookObservation {
        ChinookObservation {
            pos,
            parent_idle: true,
            wanting_enter_or_exit: wanting,
            contained: 2,
        }
    }

    #[test]
    fn prepare_records_pre_transition_phase_and_auto_lands() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 100.0]);
        let prepared = prepare(&mut ai, observed([1.0, 2.0, 90.0], true), false);
        assert_eq!(ai.pos, [1.0, 2.0, 90.0]);
        assert_eq!(ai.contained_count, 2);
        assert!(!prepared.was_landing);
        assert!(!prepared.was_taking_off);
        assert_eq!(prepared.previous_state, ChinookAiState::Idle);
        assert_eq!(prepared.entry, ChinookFlightEntry::Landing);
        assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
    }

    #[test]
    fn replayed_command_suppresses_auto_land_this_frame() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 100.0]);
        let prepared = prepare(&mut ai, observed([0.0, 0.0, 100.0], true), true);
        assert_eq!(prepared.entry, ChinookFlightEntry::None);
        assert_eq!(ai.flight_status, ChinookFlightStatus::Flying);
    }

    #[test]
    fn takeoff_completes_over_the_current_footprint() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 0.0]);
        ai.flight_status = ChinookFlightStatus::Landed;
        assert!(ai.defer_script_move([50.0, 0.0, 0.0]));
        assert_eq!(ai.state, ChinookAiState::TakingOff);
        let climb_z = ai.dest[2];
        // Drifted sideways while climbing to the target height.
        ai.pos = [7.0, -4.0, climb_z];
        let (entry, effect) = advance(&mut ai, false);
        assert_eq!((entry, effect), (ChinookFlightEntry::None, None));
        assert_eq!(ai.flight_status, ChinookFlightStatus::Flying);
        assert_eq!(ai.state, ChinookAiState::Idle);
    }

    #[test]
    fn holding_for_pad_freezes_the_landing_phase() {
        let mut ai = ChinookAi::new_combat([0.0, 0.0, 0.0]);
        ai.wanting_enter_or_exit = true;
        assert_eq!(ai.tick_idle_auto_land(), ChinookFlightEntry::Landing);
        ai.pos = ai.dest;
        assert_eq!(advance(&mut ai, true), (ChinookFlightEntry::None, None));
        assert_eq!(ai.flight_status, ChinookFlightStatus::Landing);
        advance(&mut ai, false);
        assert_eq!(ai.flight_status, ChinookFlightStatus::Landed);
    }
}
