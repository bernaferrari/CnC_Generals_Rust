//! Local air transport from a single aircraft. All coordinates are Y-up.
//! Derived from the current pose so a restored world needs no extra clock.
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// World-space obstruction projected from the live collision hull.
/// The horizontal axis is unit length. Round footprints use the X radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirObstacle {
    pub center: Vec3,
    pub half: Vec3,
    pub axis: Vec2,
    pub round: bool,
}

pub const MAX_REACH: f32 = 128.;

pub fn rotor_radius(radius: f32) -> f32 {
    (radius * 3.).clamp(28., 58.)
}

pub fn rotor_clearance(gap: f32, radius: f32) -> f32 {
    (gap / 8.).clamp(0., 1.) * (1. - 0.20 * gap / radius).max(0.)
}

/// Normalized disc offset. The center pushes down and the skirt carries
/// material sideways. The velocity and its derivative vanish at the rim.
pub fn rotor(offset: Vec2, gap: f32, radius: f32) -> (Vec2, f32) {
    let envelope = (1. - offset.length_squared()).max(0.);
    let strength = envelope * envelope * rotor_clearance(gap, radius);
    (offset * (2.4 * strength), strength)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WingWake {
    pub origin: Vec3,
    direction: Vec2,
    length: f32,
    width: f32,
    lift: f32,
}

impl WingWake {
    pub fn new(origin: Vec3, velocity: Vec3, radius: f32) -> Option<Self> {
        let speed = velocity.xz().length();
        if !speed.is_finite() || speed <= 2. || !origin.is_finite() || !radius.is_finite() {
            return None;
        }
        Some(Self {
            origin,
            direction: velocity.xz() / speed,
            length: (speed * 0.55).min(100.),
            width: (radius * 2.).clamp(14., 36.),
            lift: ((speed - 2.) / 75.).min(1.),
        })
    }

    /// Direction, reach and intensity shared with surface receivers.
    pub fn profile(self) -> (Vec2, f32, f32, f32) {
        (self.direction, self.length, self.width, self.lift)
    }

    /// A conservative square for indexing the trailing footprint.
    pub fn bounds(self) -> (Vec2, f32) {
        let half = self.length * 0.5;
        (self.origin.xz() - self.direction * half, half.p_hypot(self.width))
    }

    /// Smooth trailing footprint. A pass briefly draws smoke along with it,
    /// then spreads it sideways. There is no persistent rotor pressure.
    pub fn sample(self, point: Vec3) -> Vec2 {
        let delta = point - self.origin;
        let age = -delta.xz().dot(self.direction) / self.length;
        if !(0. ..1.).contains(&age) {
            return Vec2::ZERO;
        }
        let side = self.direction.perp();
        let across = delta.xz().dot(side) / (self.width * (0.6 + 0.4 * age));
        let vertical = delta.y / (self.width * 1.5);
        let envelope = (1. - across * across - vertical * vertical).max(0.);
        let pulse = 4. * age * (1. - age);
        (self.direction * 0.48 + side * across) * (self.lift * pulse * envelope * envelope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_is_local_trailing_symmetric_and_speed_dependent() {
        let p = Vec3::new(40., 20., 0.);
        assert!(WingWake::new(p, Vec3::Y, 12.).is_none());
        let wake = WingWake::new(p, Vec3::X * 120., 12.).unwrap();
        for point in [
            p,
            p + Vec3::X,
            p - Vec3::X * 70.,
            p - Vec3::new(30., 50., 0.),
        ] {
            assert_eq!(wake.sample(point), Vec2::ZERO);
        }
        let a = wake.sample(Vec3::new(10., 15., 6.));
        let b = wake.sample(Vec3::new(10., 15., -6.));
        assert!(a.x > 0. && a.y > 0.);
        assert_eq!(a, Vec2::new(b.x, -b.y));
    }
}
