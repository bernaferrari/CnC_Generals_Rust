//! FireSpreadUpdate.cpp:36–48, 118–129. Both modes use the same partition
//! order, ignition eligibility and strict 3-D radius. Only Enhanced samples
//! the environment and biases the ranking within the current ring.
use super::{GameLogic, ObjectId, STEM, Vec3, Vec3Swizzles};
use generals_sim::world_rules::MotionRules;

impl GameLogic {
    pub(super) fn ember_target(
        &self,
        source: ObjectId,
        position: Vec3,
        range: f32,
    ) -> Option<ObjectId> {
        if range == 0.0 {
            return None;
        }
        let air = match self.rules.motion_rules {
            MotionRules::Classic => None,
            MotionRules::Enhanced => {
                // Sample the wake once at ignition time. Wind and wash can cancel.
                let wind = self.ember_wind(source, position + STEM);
                let flow = self.aircraft_airflow(position)
                    + wind / crate::game_logic::atmosphere::SURFACE_WAKE_SPEED;
                Some(flow.clamp_length_max(1.))
            }
        };
        self.partition_manager
            .closest_in_radius(position.x, position.z, range, |raw| {
                let candidate = ObjectId(raw);
                if candidate == source {
                    return None;
                }
                let object = self.objects.lookup(&candidate)?;
                if object.status.destroyed
                    || !object.condition.damage.fire_spread.as_ref()?.would_ignite()
                {
                    return None;
                }
                let destination = object.get_position();
                let offset = destination - position;
                let distance = offset.length_squared();
                if distance >= range * range {
                    return None;
                }
                let Some(air) = air else {
                    return Some(distance);
                };
                if self.fire_flooded(object)
                    || !self.ember_path_clear(source, candidate, position, destination)
                {
                    return None;
                }
                let (heat, vapor) = self.ignition_air(destination + STEM, candidate)?;
                let body = object.physical_profile(
                    self.battle.environment.ground_surface.as_ref(),
                    self.timing.frame,
                );
                let along = offset.xz().dot(air);
                let wind = 0.45 * along.max(0.) / distance.sqrt().max(0.01);
                let warmth = body.heat * body.ignition_readiness();
                let environment = 1. + 0.55 * vapor - 0.15 * heat.min(1.);
                Some(distance * (1. - wind) * (1. - 0.25 * warmth) * environment)
            })
            .map(ObjectId)
    }
}
