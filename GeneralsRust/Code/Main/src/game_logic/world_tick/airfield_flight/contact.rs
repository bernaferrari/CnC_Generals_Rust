//! Contact layer: a helicopter touching down on its pad.
//!
//! Docks the aircraft at the airfield, releases its runway, refreshes the
//! stall doors and starts the parked rearm (C++ HeliTakeoffOrLandingState
//! success, then ParkOrient skipped for PRODUCED_AT_HELIPAD at :1149).

use super::*;

impl GameLogic {
    pub(super) fn finish_helipad_landing(&mut self, jet_id: ObjectId, airfield_id: ObjectId) {
        self.logistics.airfields.helipad_motion.remove(jet_id);
        {
            let Some(jet) = self.objects.get_mut(&jet_id) else {
                return;
            };
            jet.set_parking_reference_with_partition_owner(
                Some(airfield_id),
                &mut self.partition_manager,
            );
            jet.set_ai_state(
                AIState::Docked,
                self.timing.frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            jet.set_status_moving(false);
            jet.set_precise_z_and_ultra_accurate(false);
            jet.set_allow_invalid_position(false);
            jet.status.airborne_target = false;
            jet.targeting.target = None;
            jet.movement.clear_path();
            jet.movement.target_position = None;
            // Produced-at-helipad aircraft skip ParkOrient's positioning
            // (C++ :1149), then enter ReloadAmmo without changing their pose.
            jet.aircraft.flights.return_to_base_requested = false;
            jet.begin_parked_airfield_rearm(self.timing.frame);
            let _ = jet.tick_parked_airfield_rearm(self.timing.frame);
        }
        self.admit_object_drawable_deselection(jet_id);
        self.release_airfield_runway_for_jet(jet_id);
        self.sync_airfield_hangar_doors(airfield_id);
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.begin_parked_airfield_rearm(self.timing.frame);
            let _ = jet.tick_parked_airfield_rearm(self.timing.frame);
        }
    }
}
