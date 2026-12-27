//! How anything gives way when it is pushed. One gravity, one push, two
//! kinds of body: a *column* is held at its foot (trees, poles, masts) and a
//! *loose* body is held by nothing (soldiers, hulls, turrets, wreckage).
//! Size and material decide the response, so a shrub whips and an oak creaks
//! without either having its own code. Pure functions on the 30 Hz clock.
use generals_game_domain::math::PortableMath as _;
use glam::{Quat, Vec2, Vec3};

const HZ: f32 = crate::time::LOGIC_HZ as f32;
const TICK: f32 = 1. / HZ;

/// Downward acceleration in units per second squared when no map overrides it.
pub const GRAVITY: f32 = 64.;
/// The same default in the signed, per-tick units used by authored physics.
pub const DEFAULT_GRAVITY_PER_TICK_SQUARED: f32 = -GRAVITY / (HZ * HZ);

/// Speed a blast gives a body, in units per second. `damage` is what the
/// blast did there after distance and cover. A soldier hit by one shell flies
/// a man's height or two, a tank barely hops, a bomb throws either.
pub fn blast_speed(damage: f32, mass: f32) -> f32 {
    let light = (5. / mass.max(1.)).p_powf(0.15);
    (8. * damage.max(0.).p_powf(0.31) * light).min(loose::FASTEST)
}

pub mod column {
    use super::*;

    /// Height of a mature tree. Everything else scales from it.
    const MATURE: f32 = 20.;
    /// Fraction of critical damping. Living wood swings three or four times.
    const DAMPING: f32 = 0.17;
    /// Tip travel as a fraction of height just before the root gives way.
    const REACH: f32 = 0.34;
    /// Below this lean the torn fibres still carry part of the weight.
    const FIBRES: f32 = 0.38;
    /// The slowest a severed column can lean over, in radians per second.
    const CREAK: f32 = 0.16;

    /// Swing frequency in radians per second. Tall columns swing slowly.
    fn frequency(height: f32) -> f32 {
        5.4 * (MATURE / height.max(1.)).sqrt().clamp(0.6, 2.2)
    }

    /// Load the crown of a standing column. `strain` is the push with length
    /// one at the point of failure. A steady push holds it over, a short one
    /// leaves it swinging: both only ever raise the speed to what the push
    /// itself could give, so a repeated load cannot pump the column.
    pub fn load(bend: Vec2, rate: &mut Vec2, strain: Vec2, height: f32) {
        let strain = strain.clamp_length_max(1.);
        let Some(along) = strain.try_normalize() else { return };
        let peak = strain.length() * REACH;
        let left = (1. - bend.dot(along) / peak).clamp(0., 1.);
        let wanted = peak * frequency(height) * TICK * left;
        *rate += along * (wanted - rate.dot(along)).max(0.);
    }

    /// Swing one tick. Returns false once the column stands still again.
    pub fn swing(bend: &mut Vec2, rate: &mut Vec2, height: f32) -> bool {
        let w = frequency(height) * TICK;
        // Damping is implicit so even a stiff shrub stays stable.
        *rate = (*rate - *bend * (w * w)) / (1. + 2. * DAMPING * w);
        *bend = (*bend + *rate).clamp_length_max(1.25 * REACH);
        if bend.length_squared() < 4e-6 && rate.length_squared() < 4e-7 {
            *bend = Vec2::ZERO;
            *rate = Vec2::ZERO;
            return false;
        }
        true
    }

    /// Angular speed (radians per tick) of a column whose foot just failed.
    /// `force` is the hinge impulse, about 0.3 at failure and 1 for a warhead.
    pub fn sever(force: f32) -> f32 {
        (0.30 + 1.25 * force.clamp(0., 1.2)) * TICK
    }

    /// Fall one tick under the default gravity.
    pub fn fall(angle: f32, rate: f32, height: f32) -> f32 {
        fall_with_gravity(angle, rate, height, GRAVITY)
    }

    /// Fall as a rod pivoting on its foot. The torque uses the same downward
    /// acceleration (distance/second²) as loose bodies in this world.
    pub fn fall_with_gravity(angle: f32, rate: f32, height: f32, gravity: f32) -> f32 {
        let height = height.max(4.);
        let speed = rate * HZ;
        let held = 0.72 * (1. - angle / FIBRES).max(0.);
        let torque = 1.5 * gravity / height * angle.max(0.06).p_sin() * (1. - held);
        let drag = 0.55 * speed * speed.abs();
        let next = speed + (torque - drag) * TICK;
        // Only the way down is guaranteed. A rebound is free to stall.
        if speed >= 0. { next.max(CREAK) * TICK } else { next * TICK }
    }

    /// The crown cushions the landing. `None` once it has settled.
    pub fn land(rate: f32) -> Option<f32> {
        let rebound = 0.2 * rate;
        (rebound > 0.16 * TICK).then_some(-rebound)
    }

    /// The top trails behind the foot while a falling column speeds up and
    /// whips on past it when the trunk stops. `change` is in radians/tick.
    pub fn whip(rate: &mut Vec2, along: Vec2, change: f32) {
        *rate -= along * (0.55 * change);
    }
}

/// A body held by nothing. It carries a box, so it lands on a track, a side
/// or its roof, slides on ice, rolls down a slope and lies along the ground
/// it stops on. Y is up. Speeds are per second.
pub mod loose {
    use super::*;
    use serde::{Deserialize, Serialize};

    /// Quiet ticks before a body falls asleep. Asleep it costs nothing.
    const REST: u8 = 8;
    /// Impacts slower than this do not bounce, so a stack of tiny hops
    /// cannot keep a wreck awake.
    const DEAD_FALL: f32 = 9.;
    /// Fastest speed a push can give, below the reach of one wall sweep.
    pub const FASTEST: f32 = 150.;

    #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Loose {
        pub velocity: Vec3,
        /// World axis times radians per second.
        pub spin: Vec3,
        /// Half length, half height and half width.
        pub half: Vec3,
        /// Share of its fuel still burning inside.
        pub fuel: f32,
        /// Exchanges left until that fuel goes up at once. Zero is unlit.
        pub fuse: u8,
        quiet: u8,
    }

    /// A substep needs water once at its center and material only at
    /// touching corners. Clearance and slope probes use height alone.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum GroundProbe {
        Center,
        Corner { y: f32 },
        Height,
    }

    /// What lies under one corner of the box.
    #[derive(Clone, Copy, Debug, Default)]
    pub struct Ground {
        pub height: f32,
        /// Sliding friction, about 0.2 on ice and 0.8 on grass.
        pub grip: f32,
        /// Speed kept by a bounce. Mud keeps none, concrete a third.
        pub spring: f32,
        /// Water surface, if any covers this point.
        pub water: Option<f32>,
    }

    /// The hardest touch of a tick, for dust, sound and damage.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Landing {
        pub speed: f32,
        pub at: Vec3,
        pub splash: bool,
    }

    impl Loose {
        pub fn new(half: Vec3) -> Self {
            Self { velocity: Vec3::ZERO, spin: Vec3::ZERO, half: half.max(Vec3::splat(0.4)), fuel: 0., fuse: 0, quiet: 0 }
        }

        pub fn valid(&self) -> bool {
            self.velocity.length_squared().is_finite()
                && self.spin.length_squared().is_finite()
                && self.half.length_squared().is_finite()
                && self.half.min_element() > 0.
                && (0. ..=4.).contains(&self.fuel)
        }

        /// It lies where it is until something pushes it.
        pub fn rest(&mut self) { (self.velocity, self.spin, self.quiet) = (Vec3::ZERO, Vec3::ZERO, REST); }

        pub fn asleep(&self) -> bool {
            self.quiet >= REST
        }

        fn slow_enough_to_rest(&self) -> bool {
            self.velocity.length_squared() < 7. && self.spin.length_squared() < 0.09
        }

        /// A broad chassis sheds most of its upward impulse against the
        /// ground. Smaller fragments lift and tumble more readily. Both live
        /// wrecks and the same bodies after retirement use the same impulse.
        pub fn blast(&mut self, id: u32, away: Vec3, speed: f32) {
            self.blast_resultant(id, away.with_y(0.).normalize_or_zero(), speed);
        }

        /// A combined pressure wave carries its remaining lateral fraction
        /// in the direction vector. Opposing waves can cancel that part
        /// without cancelling the lift.
        pub fn blast_resultant(&mut self, id: u32, lateral: Vec3, speed: f32) {
            let out = lateral.with_y(0.).clamp_length_max(1.);
            let side = (id as f32 * 2.399).p_sin();
            let size = self.half.x.max(self.half.z);
            let light = (3. / size).clamp(0.2, 1.);
            let lift = (0.12 + 0.45 * light) * (0.85 + 0.15 * side);
            let velocity = (out * (0.56 + 0.12 * light) + Vec3::Y * lift) * speed;
            let arm = -out * (0.45 * self.half.x) - Vec3::Y * (0.6 * self.half.y)
                + Vec3::Y.cross(out) * (0.5 * side * self.half.z);
            self.push(velocity, arm);
        }

        /// Take a push at `arm` from the middle of the body. The arm turns
        /// part of it into spin, so a blast under one track flips the hull.
        pub fn push(&mut self, velocity: Vec3, arm: Vec3) {
            self.velocity = (self.velocity + velocity).clamp_length_max(FASTEST);
            let reach = self.half.length_squared().max(0.1);
            self.spin = (self.spin + arm.cross(velocity) * (1.6 / reach)).clamp_length_max(11.);
            // A sleeping body wakes for any admitted push. Once awake,
            // small support corrections do not restart the settling timer
            // unless the resulting motion actually leaves the rest band.
            if self.asleep() || !self.slow_enough_to_rest() {
                self.quiet = 0;
            }
        }

        fn turn_from(&self, turn: Quat, torque: Vec3) -> Vec3 {
            // Principal axes of a solid box, per unit of mass.
            let h = self.half * self.half;
            let inertia = Vec3::new(h.y + h.z, h.x + h.z, h.x + h.y) / 3.;
            turn * ((turn.conjugate() * torque) / inertia)
        }

        /// Advance one tick. `foot` is the model origin, on the underside.
        pub fn step(
            &mut self, foot: &mut Vec3, turn: &mut Quat, gravity: f32, ground: impl Fn(Vec2) -> Ground,
        ) -> Landing {
            self.step_sampled(foot, turn, gravity, |p, _, _| ground(p))
        }

        /// Advance on spatially varying ground without looking up water or
        /// surface chemistry for every height sample. The final argument
        /// is the center height before this substep. A floor crossed while
        /// falling can support the hull, but an overhead deck cannot.
        pub fn step_sampled(
            &mut self, foot: &mut Vec3, turn: &mut Quat, gravity: f32,
            sample: impl Fn(Vec2, GroundProbe, f32) -> Ground,
        ) -> Landing {
            let mut landing = Landing::default();
            if self.asleep() {
                return landing;
            }
            let least = self.half.min_element().max(0.5);
            // Even from rest, gravity can drive a thin plate far enough
            // into the floor for alternating corners to kick it sideways.
            // Bound both travel and gravity penetration per substep. At
            // normal gravity a half-extent of one still needs just one.
            let travel = self.velocity.length() * TICK / least;
            let drop = (gravity * TICK * TICK / (0.08 * least)).sqrt();
            let parts = travel.max(drop).ceil().clamp(1., 4.) as u32;
            let dt = TICK / parts as f32;
            let mut touched = 0;
            for _ in 0..parts {
                let mut middle = *foot + *turn * (Vec3::Y * self.half.y);
                let start_y = middle.y;
                let ground = |p, probe| sample(p, probe, start_y);
                let under = ground(Vec2::new(middle.x, middle.z), GroundProbe::Center);
                // A hull sinks through water, slowly and without tumbling.
                let depth = under.water.map_or(0., |w| ((w - middle.y) / self.half.y + 1.).clamp(0., 1.));
                if depth > 0.4 && self.velocity.y < -14. && -self.velocity.y > landing.speed {
                    landing.splash = true;
                    landing.speed = -self.velocity.y;
                    landing.at = middle.with_y(under.water.unwrap_or(middle.y));
                }
                self.velocity.y -= gravity * (1. - 0.72 * depth) * dt;
                let drag = 0.05 + 3.2 * depth;
                self.velocity /= 1. + drag * dt;
                self.spin /= 1. + (0.12 + drag) * dt;
                middle += self.velocity * dt;
                *turn = (Quat::from_scaled_axis(self.spin * dt) * *turn).normalize();

                let mut lift = 0f32;
                let mut contacts = [(Vec3::ZERO, Vec3::Y, Ground::default()); 8];
                let mut count = 0;
                let clearance = self.half.length() + 6. + self.velocity.y.abs() * dt;
                // A fast crossing can bring a deck under an airborne hull
                // even when the riverbed was far below the previous center.
                let moving = self.velocity.x != 0. || self.velocity.z != 0.;
                if middle.y - under.height < clearance
                    || (moving && middle.y - ground(Vec2::new(middle.x, middle.z), GroundProbe::Height).height < clearance)
                {
                    for i in 0..8 {
                        let sign = Vec3::new(
                            if i & 1 == 0 { 1. } else { -1. },
                            if i & 2 == 0 { 1. } else { -1. },
                            if i & 4 == 0 { 1. } else { -1. },
                        );
                        let arm = *turn * (self.half * sign);
                        let p = middle + arm;
                        let soil = ground(Vec2::new(p.x, p.z), GroundProbe::Corner { y: p.y });
                        let deep = soil.height - p.y;
                        if deep <= 0. {
                            continue;
                        }
                        let rise = |d: Vec2| {
                            ground(Vec2::new(p.x, p.z) + d, GroundProbe::Height).height - soil.height
                        };
                        let normal = Vec3::new(-rise(Vec2::X), 1., -rise(Vec2::Y));
                        // A cliff face is a wall, not a ramp to be shot up.
                        let normal = if normal.length_squared() > 26. { Vec3::Y } else { normal.normalize() };
                        contacts[count] = (arm, normal, soil);
                        count += 1;
                        lift = lift.max(deep * normal.y);
                    }
                }
                // The last substep must still have a floor to sleep on.
                touched = count;
                for pass in 0..4 {
                    for &(arm, normal, soil) in &contacts[..count] {
                        let slip = self.velocity + self.spin.cross(arm);
                        let closing = -slip.dot(normal);
                        if closing <= 0. {
                            continue;
                        }
                        if pass == 0 && closing > landing.speed {
                            landing.speed = closing;
                            landing.at = middle + arm;
                            landing.splash = false;
                        }
                        let give = |along: Vec3| {
                            1. + self.turn_from(*turn, arm.cross(along)).cross(arm).dot(along)
                        };
                        let spring = if pass == 0 && closing > DEAD_FALL { soil.spring } else { 0. };
                        let press = closing * (1. + spring) / give(normal);
                        let across = slip + normal * closing;
                        let speed = across.length();
                        let mut kick = normal * press;
                        if speed > 1e-4 {
                            let along = across / speed;
                            kick -= along * (speed / give(along)).min(press * soil.grip);
                        }
                        self.velocity += kick;
                        let turned = self.turn_from(*turn, arm.cross(kick));
                        self.spin = (self.spin + turned).clamp_length_max(14.);
                    }
                }
                // Raise it out of the ground, all but a skin that keeps the
                // corners in touch and the contact steady.
                middle.y += (lift - 0.03).max(0.) * 0.8;
                if count >= 3 {
                    // Bent metal and soft ground swallow rocking.
                    self.spin /= 1. + 5. * dt;
                    let slow = 1. + 0.7 * dt;
                    self.velocity.x /= slow;
                    self.velocity.z /= slow;
                }
                *foot = middle - *turn * (Vec3::Y * self.half.y);
            }
            let still = touched >= 3 && self.slow_enough_to_rest();
            // A long body does not balance on its nose. Give it the last nudge.
            let long = *turn * Vec3::X;
            let on_end = still && long.y.abs() > 0.8 && self.half.x > 1.3 * self.half.z;
            if on_end {
                let nudge = *turn * Vec3::Z * 1.7;
                self.spin = nudge;
                self.velocity = nudge.cross(Vec3::Y * self.half.x);
            }
            self.quiet = if still && !on_end { self.quiet + 1 } else { 0 };
            if self.asleep() {
                self.velocity = Vec3::ZERO;
                self.spin = Vec3::ZERO;
            }
            landing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::loose::{Ground, GroundProbe, Loose};
    use super::*;

    #[test]
    fn loose_ground_queries_are_limited_to_active_contacts() {
        use std::cell::Cell;
        let run = |height: f32, asleep: bool| {
            let mut body = Loose::new(Vec3::ONE);
            if asleep { body.rest(); }
            let mut foot = Vec3::Y * height;
            let mut turn = Quat::IDENTITY;
            let calls = Cell::new([0usize; 3]);
            body.step_sampled(&mut foot, &mut turn, GRAVITY, |_, probe, _| {
                let mut n = calls.get();
                match probe {
                    GroundProbe::Center => n[0] += 1,
                    GroundProbe::Corner { y } if y < 0. => n[1] += 1,
                    GroundProbe::Corner { .. } => {}
                    GroundProbe::Height => n[2] += 1,
                }
                calls.set(n);
                soil(0.)
            });
            calls.get()
        };
        assert_eq!(run(0., true), [0, 0, 0]);
        assert_eq!(run(50., false), [1, 0, 0]);
        assert_eq!(run(0., false), [1, 4, 8]);
    }

    #[test]
    fn weak_contact_impulses_do_not_keep_supported_scrap_awake() {
        let mut body = Loose::new(Vec3::new(1.4, 0.45, 0.95));
        let mut foot = Vec3::ZERO;
        let mut turn = Quat::IDENTITY;
        for _ in 0..100 {
            body.push(Vec3::X * 0.05, Vec3::ZERO);
            body.step(&mut foot, &mut turn, GRAVITY, |_| soil(0.));
            if body.asleep() {
                break;
            }
        }
        assert!(body.asleep(), "{body:?}");
        body.push(Vec3::X * 0.05, Vec3::ZERO);
        assert!(!body.asleep());
    }

    #[test]
    fn thin_scrap_settles_on_its_side_without_creeping() {
        let half = Vec3::new(1.43, 0.435, 0.932);
        for grip in [0.2, 0.5, 0.85] {
            let mut body = Loose::new(half);
            let mut turn = Quat::from_rotation_y(0.83) * Quat::from_rotation_x(-1.445);
            let mut foot = Vec3::Y * 0.88;
            body.velocity = Vec3::new(0.1, 0.06, 0.58);
            body.spin = Vec3::new(0.107, -0.036, -0.115);
            for _ in 0..90 {
                body.step(&mut foot, &mut turn, GRAVITY, |_| Ground { grip, ..soil(0.) });
                if body.asleep() { break; }
            }
            assert!(body.asleep(), "grip {grip}: {body:?}");
            assert!(foot.with_y(0.).length() < half.y, "grip {grip}: {foot:?}");
        }
    }

    #[test]
    fn a_plate_never_comes_to_rest_standing_on_its_end() {
        for half in [Vec3::new(4.6, 1.4, 3.), Vec3::new(10., 4., 6.), Vec3::new(1.4, 0.43, 0.93)] {
            let mut body = Loose::new(half);
            let mut turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
            let mut foot = Vec3::new(half.y, half.x, 0.);
            let mut ticks = 0;
            while !body.asleep() {
                body.step(&mut foot, &mut turn, GRAVITY, |_| Ground { height: 0., grip: 0.6, spring: 0.1, water: None });
                ticks += 1;
                assert!(ticks < 300, "{half} never settles");
            }
            assert!((turn * Vec3::X).y.abs() < 0.3, "{half} rests on its end");
        }
    }

    #[test]
    fn a_gust_leaves_a_tree_swinging_through_upright_before_it_rests() {
        let (mut bend, mut rate) = (Vec2::ZERO, Vec2::ZERO);
        column::load(bend, &mut rate, Vec2::X, 20.);
        let (mut most, mut least, mut ticks) = (0f32, 0f32, 0);
        while column::swing(&mut bend, &mut rate, 20.) {
            most = most.max(bend.x);
            least = least.min(bend.x);
            ticks += 1;
            assert!(ticks < 400);
        }
        assert!(most > 0.2 && least < -0.08, "{least}..{most}");
        assert_eq!(bend, Vec2::ZERO);
    }

    #[test]
    fn a_steady_push_holds_a_tree_over_without_pumping_it() {
        let (mut bend, mut rate) = (Vec2::ZERO, Vec2::ZERO);
        for _ in 0..600 {
            column::load(bend, &mut rate, Vec2::X, 12.);
            column::swing(&mut bend, &mut rate, 12.);
            assert!(bend.x < 0.36);
        }
        assert!(bend.x > 0.1, "{bend}");
    }

    #[test]
    fn a_landing_bounces_less_each_time() {
        let first = column::land(2. * TICK).unwrap();
        assert!(first < 0. && first.abs() < 0.5 * TICK);
        assert!(column::land(0.5 * TICK).is_none());
    }

    fn soil(height: f32) -> Ground {
        Ground { height, grip: 0.7, spring: 0.2, water: None }
    }

    fn settle(body: &mut Loose, foot: &mut Vec3, turn: &mut Quat, ground: impl Fn(Vec2) -> Ground) -> (u32, f32) {
        let mut hardest = 0f32;
        for tick in 0..900 {
            hardest = hardest.max(body.step(foot, turn, GRAVITY, &ground).speed);
            assert!(foot.is_finite() && turn.is_finite());
            if body.asleep() {
                return (tick, hardest);
            }
        }
        panic!("still moving: {body:?} at {foot}");
    }

    const HULL: Vec3 = Vec3::new(10., 4., 6.);

    #[test]
    fn a_thrown_hull_tumbles_lands_on_a_face_and_sleeps() {
        for (i, lift) in [18., 30., 45., 60.].into_iter().enumerate() {
            let mut body = Loose::new(HULL);
            body.push(Vec3::new(14., lift, 3.), Vec3::new(-4., -3., 5. - i as f32));
            let (mut foot, mut turn) = (Vec3::Y * 0.1, Quat::IDENTITY);
            let (ticks, hardest) = settle(&mut body, &mut foot, &mut turn, |_| soil(0.));
            assert!(ticks < 420, "{ticks}");
            assert!(hardest > 0.6 * lift);
            // One face lies flat: some box axis is vertical.
            let up = turn.conjugate() * Vec3::Y;
            assert!(up.abs().max_element() > 0.98, "{up}");
            assert!(foot.x > 1.);
        }
    }

    #[test]
    fn a_wreck_lies_along_the_slope_it_stops_on() {
        let hill = |p: Vec2| soil(0.25 * p.x);
        let mut body = Loose::new(HULL);
        body.push(Vec3::Y * 12., Vec3::ZERO);
        let (mut foot, mut turn) = (Vec3::Y * 3., Quat::IDENTITY);
        settle(&mut body, &mut foot, &mut turn, hill);
        let up = turn * Vec3::Y;
        assert!((up - Vec3::new(-0.25, 1., 0.).normalize()).length() < 0.08, "{up}");
    }

    #[test]
    fn ice_carries_a_wreck_farther_and_a_sleeper_never_drifts() {
        let run = |grip| {
            let mut body = Loose::new(HULL);
            body.push(Vec3::X * 30., Vec3::ZERO);
            let (mut foot, mut turn) = (Vec3::ZERO, Quat::IDENTITY);
            settle(&mut body, &mut foot, &mut turn, |_| Ground { grip, ..soil(0.) });
            let rest = foot;
            body.step(&mut foot, &mut turn, GRAVITY, |_| soil(0.));
            assert_eq!(rest, foot);
            foot.x
        };
        assert!(run(0.15) > 1.6 * run(0.8));
    }
}
