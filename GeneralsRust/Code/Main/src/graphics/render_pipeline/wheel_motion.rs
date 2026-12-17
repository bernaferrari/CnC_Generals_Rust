//! Roll rigid tire meshes by the distance their hubs actually travel.
//! Sampling the displayed pose includes steering arcs and render interpolation.
use super::{Mat4, ObjectID, Vec3};
use game_engine::common::fast_hash::FxHashMap;

#[derive(Default)]
pub(super) struct Wheels {
    hubs: FxHashMap<(ObjectID, usize), Hub>,
}

struct Hub {
    position: Vec3,
    angle: f32,
    seen: bool,
}

impl Wheels {
    pub(super) fn begin_draw(&mut self) {
        self.hubs.retain(|_, hub| std::mem::take(&mut hub.seen));
    }

    pub(super) fn roll(&mut self, key: (ObjectID, usize), pose: Mat4, radius: f32) -> Mat4 {
        let position = pose.w_axis.truncate();
        let forward = pose.x_axis.truncate().normalize_or_zero();
        let radius = radius * pose.y_axis.truncate().length();
        if !position.is_finite() || !radius.is_finite() || radius < 0.01 {
            return Mat4::IDENTITY;
        }
        let hub = self.hubs.entry(key).or_insert(Hub {
            position,
            angle: 0.,
            seen: true,
        });
        let travel = position - hub.position;
        // A discontinuous move has no known rolling path.
        if travel.length_squared() < (radius * 6.).powi(2) {
            hub.angle = (hub.angle - travel.dot(forward) / radius) % std::f32::consts::TAU;
        }
        hub.position = position;
        hub.seen = true;
        // W3D local Y is the axle, converted to render Z on import.
        Mat4::from_rotation_z(hub.angle)
    }
}

pub(super) fn tire(name: &str) -> bool {
    name.get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("TIRE"))
        && name.len() > 4
        && name[4..].bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_roll_follows_scaled_hub_motion_and_stops_on_rest() {
        let mut wheels = Wheels::default();
        let mut sample = |x, y| {
            let pose =
                Mat4::from_translation(Vec3::new(x, y, 0.)) * Mat4::from_scale(Vec3::splat(2.));
            wheels.roll((ObjectID(1), 0), pose, 2.)
        };
        assert_eq!(sample(0., 0.), Mat4::IDENTITY);
        let rolled = sample(4., 0.);
        assert_eq!(rolled, Mat4::from_rotation_z(-1.));
        assert_eq!(sample(4., 0.), rolled);
        assert_eq!(sample(4., 1.), rolled);
        assert_eq!(sample(0., 1.), Mat4::IDENTITY);
        assert_eq!(sample(500., 1.), Mat4::IDENTITY);
        assert!(tire("TIRE04"));
        assert!(!tire("TIREFX01"));
    }
}
