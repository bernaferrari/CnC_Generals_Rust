//! Planning layer: helipad waypoints and the two-leg arrival plan.
//!
//! C++ `HeliTakeoffOrLandingState` flies parking → approach for takeoff and
//! approach → parking for landing, advancing at an inclusive 3-unit 3D
//! threshold (JetAIUpdate.cpp:1030-1084).

use super::*;

/// Outcome of one arrival poll for an active helipad motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum HelipadStep {
    /// The current leg's goal is not reached yet.
    EnRoute,
    /// First leg reached: continue with the second leg next update.
    NextLeg(HelipadMotion),
    /// Second leg reached: the motion is complete.
    Finished(HelipadMotion),
}

/// Poll arrival at the current leg's goal from the observed position.
pub(super) fn plan_helipad_step(state: HelipadMotion, pos: glam::Vec3) -> HelipadStep {
    let arrived = (state.goal() - pos).length_squared() <= HELIPAD_ARRIVAL_DISTANCE_SQUARED;
    if !arrived {
        return HelipadStep::EnRoute;
    }
    let mut next = state;
    if next.advance_leg() {
        HelipadStep::NextLeg(next)
    } else {
        HelipadStep::Finished(next)
    }
}

impl GameLogic {
    /// C++ `landingApproach.z += approachHeight + landingDeckHeightOffset`.
    pub(in super::super) fn helipad_approach_from_parking(
        parking: glam::Vec3,
        approach_height: f32,
        landing_deck_height_offset: f32,
    ) -> glam::Vec3 {
        let mut approach = parking;
        approach.y += approach_height + landing_deck_height_offset;
        approach
    }

    /// Landing legs for `airfield_id`: the HELIPARK01 pose (or the pad at
    /// deck height) and the approach point above it.
    pub(super) fn plan_helipad_landing_legs(
        &self,
        airfield_id: ObjectId,
        metadata: &crate::game_logic::ParkingPlaceMetadata,
    ) -> (glam::Vec3, glam::Vec3) {
        let parking = self.heli_park01_pose(airfield_id).unwrap_or_else(|| {
            self.objects
                .get(&airfield_id)
                .map(|airfield| {
                    let mut pad = airfield.get_position();
                    pad.y += metadata.landing_deck_height_offset;
                    pad
                })
                .unwrap_or(glam::Vec3::ZERO)
        });
        let approach = Self::helipad_approach_from_parking(
            parking,
            metadata.approach_height,
            metadata.landing_deck_height_offset,
        );
        (parking, approach)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn approach_rises_by_approach_height_plus_deck_offset() {
        let approach =
            GameLogic::helipad_approach_from_parking(Vec3::new(1.0, 2.0, 3.0), 40.0, 5.0);
        assert_eq!(approach, Vec3::new(1.0, 47.0, 3.0));
    }

    #[test]
    fn takeoff_advances_at_the_inclusive_threshold_then_finishes() {
        let pad = Vec3::new(0.0, 0.0, 0.0);
        let approach = Vec3::new(0.0, 50.0, 0.0);
        let takeoff = HelipadMotion::new(ObjectId(9), pad, approach, false);
        assert_eq!(
            plan_helipad_step(takeoff, Vec3::new(0.0, 3.01, 0.0)),
            HelipadStep::EnRoute
        );
        let HelipadStep::NextLeg(second) = plan_helipad_step(takeoff, Vec3::new(0.0, 3.0, 0.0))
        else {
            panic!("first leg reached at exactly three units");
        };
        assert_eq!(second.goal(), approach);
        assert_eq!(plan_helipad_step(second, pad), HelipadStep::EnRoute);
        let HelipadStep::Finished(done) = plan_helipad_step(second, approach) else {
            panic!("second leg completes the motion");
        };
        assert!(!done.landing);
        assert_eq!(done.airfield_id, ObjectId(9));
    }

    #[test]
    fn landing_flies_approach_before_the_pad() {
        let pad = Vec3::new(10.0, 0.0, 10.0);
        let approach = Vec3::new(10.0, 50.0, 10.0);
        let landing = HelipadMotion::new(ObjectId(4), pad, approach, true);
        assert_eq!(landing.goal(), approach);
        assert_eq!(plan_helipad_step(landing, pad), HelipadStep::EnRoute);
        let HelipadStep::NextLeg(second) = plan_helipad_step(landing, approach) else {
            panic!("approach reached");
        };
        assert!(matches!(plan_helipad_step(second, pad), HelipadStep::Finished(m) if m.landing));
    }
}
