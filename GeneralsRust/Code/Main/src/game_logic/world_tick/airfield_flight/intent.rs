//! Intent layer: what a helipad aircraft was ordered to do.
//!
//! - A return-to-base landing on a helipad (C++ HeliTakeoffOrLandingState
//!   entered for landing).
//! - The parked auto-takeoff once repaired (C++ JetAIUpdate::update when
//!   health == max).

use super::*;

/// C++ parked helipad auto-takeoff readiness: still parked, no victim, at
/// full health and docked or idle.
pub(super) fn helipad_takeoff_ready(
    parked: bool,
    has_target: bool,
    health: f32,
    max_health: f32,
    ai_state: AIState,
) -> bool {
    parked
        && !has_target
        && health + 1e-3 >= max_health
        && (ai_state == AIState::Docked || ai_state == AIState::Idle)
}

impl GameLogic {
    /// C++ HeliTakeoffOrLandingState landing: approach then pad, success at 3 units.
    pub(in super::super) fn continue_helipad_landing(
        &mut self,
        jet_id: ObjectId,
        airfield_id: ObjectId,
        metadata: &crate::game_logic::ParkingPlaceMetadata,
    ) -> bool {
        if self
            .objects
            .get(&jet_id)
            .is_some_and(|jet| jet.contained_by == Some(airfield_id))
        {
            return true;
        }
        if let Some(state) = self.heli_takeoff_or_landing.motion(jet_id) {
            if state.landing && state.airfield_id == airfield_id {
                return true;
            }
        }
        let (parking, approach) = self.plan_helipad_landing_legs(airfield_id, metadata);
        let Some(pos) = self.objects.get(&jet_id).map(|jet| jet.get_position()) else {
            return false;
        };
        if (pos - parking).length_squared() <= HELIPAD_ARRIVAL_DISTANCE_SQUARED {
            self.finish_helipad_landing(jet_id, airfield_id);
            return true;
        }
        if let Some(jet) = self.objects.get_mut(&jet_id) {
            jet.target = None;
            jet.set_status_attacking(false);
        }
        self.begin_heli_takeoff_or_landing(jet_id, airfield_id, parking, approach, true);
        true
    }

    /// C++ JetAIUpdate::update parked helipad auto-takeoff when health == max.
    pub(in super::super) fn tick_helipad_repaired_auto_takeoff(&mut self) {
        self.tick_helipad_repaired_auto_takeoff_with_effects(&mut Default::default())
    }

    pub(in super::super) fn tick_helipad_repaired_auto_takeoff_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let ids: Vec<ObjectId> = self
            .objects
            .registered()
            .filter(|(_, o)| {
                o.is_alive()
                    && Self::object_is_produced_at_helipad(o)
                    && o.contained_by.is_some()
                    && o.target.is_none()
                    && o.health.current + 1e-3 >= o.health.maximum
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if self.heli_takeoff_or_landing.motion(id).is_some() {
                continue;
            }
            let ready = self.objects.get(&id).is_some_and(|o| {
                helipad_takeoff_ready(
                    o.contained_by.is_some(),
                    o.target.is_some(),
                    o.health.current,
                    o.health.maximum,
                    o.ai_state(),
                )
            });
            if ready {
                let _ = self.try_runway_takeoff_from_airfield_with_effects(id, effects);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repaired_parked_helicopter_takes_off_only_when_docked_or_idle() {
        assert!(helipad_takeoff_ready(
            true,
            false,
            100.0,
            100.0,
            AIState::Docked
        ));
        assert!(helipad_takeoff_ready(
            true,
            false,
            99.9995,
            100.0,
            AIState::Idle
        ));
        assert!(!helipad_takeoff_ready(
            true,
            false,
            99.0,
            100.0,
            AIState::Docked
        ));
        assert!(!helipad_takeoff_ready(
            false,
            false,
            100.0,
            100.0,
            AIState::Docked
        ));
        assert!(!helipad_takeoff_ready(
            true,
            true,
            100.0,
            100.0,
            AIState::Docked
        ));
        assert!(!helipad_takeoff_ready(
            true,
            false,
            100.0,
            100.0,
            AIState::Moving
        ));
    }
}
