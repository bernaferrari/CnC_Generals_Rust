//! Enhanced aircraft attitude. No C++ counterpart: Classic keeps the retail
//! `Drawable::calcPhysicsXformHoverOrWings` spring.
//!
//! The attitude follows what the logic actually did: a rotor craft tilts its
//! disc toward the acceleration it needs (nose down to speed up, a flare to
//! stop, a bank into the centripetal pull of a turn), and a jet rolls into a
//! turn by yaw rate times airspeed and points its nose along the climb.
//! Every axis settles through an exact critically damped spring, so the pose
//! depends on elapsed time only, never on how often it is sampled.
//!
//! Vectors are C++ Z-up (`xy` ground, `z` vertical); speeds are per second.
//! Signs follow `PhysicsVisualXform`: positive pitch lowers the nose and
//! positive roll lowers the left side.

use glam::{Vec2, Vec3};

/// Effective lift acceleration (world units per second squared) that turns a
/// commanded acceleration into a tilt angle via `atan(a / LIFT)`.
pub const LIFT_ACCEL: f32 = 600.0;

/// Which body the attitude belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightBody {
    /// Helicopters: tilt with the thrust vector.
    Rotor,
    /// Fixed wing: coordinated bank and flight-path pitch.
    Jet,
}

impl FlightBody {
    const fn omega(self) -> f32 {
        match self {
            Self::Rotor => 5.5,
            Self::Jet => 4.5,
        }
    }

    const fn max_roll(self) -> f32 {
        match self {
            Self::Rotor => 0.55,
            Self::Jet => 1.05,
        }
    }

    const fn max_pitch(self) -> f32 {
        match self {
            Self::Rotor => 0.38,
            Self::Jet => 0.55,
        }
    }
}

/// One axis of a critically damped spring.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SpringAxis {
    pub value: f32,
    pub rate: f32,
}

impl SpringAxis {
    /// Exact solution of `x'' = -w^2 (x - target) - 2 w x'` over `dt`, so
    /// two half steps land exactly where one full step does.
    pub fn advance(&mut self, target: f32, omega: f32, dt: f32) {
        if !(dt > 0.0) || !target.is_finite() {
            return;
        }
        let offset = self.value - target;
        let decay = (-omega * dt).exp();
        let j = self.rate + omega * offset;
        self.value = target + (offset + j * dt) * decay;
        self.rate = (self.rate - omega * j * dt) * decay;
    }
}

/// Logic observation for one step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlightObservation {
    /// Velocity, units per second (Z-up).
    pub velocity: Vec3,
    /// Heading in radians (Z-up yaw).
    pub heading: f32,
    /// Downwash pressure from another rotor overhead, `0..=1`.
    pub wash: f32,
    /// Horizontal direction that wash pushes this craft (any length).
    pub wash_push: Vec2,
    /// On the ground: wheels and skids hold the body level in roll.
    pub grounded: bool,
}

/// Retained attitude per aircraft.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FlightAttitude {
    pub pitch: SpringAxis,
    pub roll: SpringAxis,
    previous: Option<(Vec3, f32)>,
    time: f32,
}

/// Shortest signed difference between two headings.
#[must_use]
pub fn heading_delta(from: f32, to: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut d = (to - from) % tau;
    if d > std::f32::consts::PI {
        d -= tau;
    } else if d < -std::f32::consts::PI {
        d += tau;
    }
    d
}

impl FlightAttitude {
    /// Target pitch and roll for the motion seen between two observations.
    #[must_use]
    pub fn targets(body: FlightBody, previous: Option<(Vec3, f32)>, now: FlightObservation, dt: f32) -> (f32, f32) {
        let dir = Vec2::from_angle(now.heading);
        let left = dir.perp();
        let ground = now.velocity.truncate();
        let speed = ground.length();
        let (pitch, roll) = match body {
            FlightBody::Rotor => {
                let accel = previous
                    .filter(|_| dt > 0.0)
                    .map(|(v, _)| (now.velocity - v).truncate() / dt)
                    .unwrap_or(Vec2::ZERO);
                // A cruising rotor leans its disc into its own drag.
                let cruise = 0.10 * (ground.dot(dir) / 120.0).clamp(-1.0, 1.0);
                (
                    (accel.dot(dir) / LIFT_ACCEL).atan() + cruise,
                    (accel.dot(left) / LIFT_ACCEL).atan(),
                )
            }
            FlightBody::Jet => {
                let yaw_rate = previous
                    .filter(|_| dt > 0.0)
                    .map(|(_, h)| heading_delta(h, now.heading) / dt)
                    .unwrap_or(0.0);
                let climb = now.velocity.z.atan2(speed.max(1.0));
                // A crosswind can displace a jet before the pilot turns the
                // nose. Compare actual lateral acceleration with the part
                // already explained by the turn, so a bank isn't counted twice.
                let turn = yaw_rate * speed;
                let shear = previous.filter(|_| dt > 0.).map_or(0., |(v, _)| {
                    let lateral = (ground - v.truncate()).dot(left) / dt;
                    (lateral - turn).clamp(-LIFT_ACCEL, LIFT_ACCEL)
                });
                (-0.8 * climb, ((turn + 0.42 * shear) / LIFT_ACCEL).atan())
            }
        };
        let (max_pitch, max_roll) = (body.max_pitch(), body.max_roll());
        if now.grounded {
            // A jet still rotates on its takeoff roll; nothing banks on skids.
            let pitch = if body == FlightBody::Jet { pitch.min(0.0) } else { 0.0 };
            return (pitch.max(-max_pitch), 0.0);
        }
        (pitch.clamp(-max_pitch, max_pitch), roll.clamp(-max_roll, max_roll))
    }

    /// Advance by `dt` seconds and return `(pitch, roll)`.
    pub fn advance(&mut self, body: FlightBody, now: FlightObservation, dt: f32) -> (f32, f32) {
        let (mut pitch, mut roll) = Self::targets(body, self.previous, now, dt);
        self.previous = Some((now.velocity, now.heading));
        self.time += dt.max(0.0);
        if body == FlightBody::Rotor && now.wash > 0.0 {
            // Turbulent downwash: an incommensurate shake plus a lean away
            // from the overhead disc. Deterministic in elapsed time.
            let t = self.time;
            let w = now.wash.min(1.0);
            let dir = Vec2::from_angle(now.heading);
            let push = now.wash_push.normalize_or_zero();
            pitch += w * (0.045 * (t * 11.3).sin() + 0.025 * (t * 17.9).sin() + 0.06 * push.dot(dir));
            roll += w * (0.05 * (t * 9.7 + 1.3).sin() + 0.02 * (t * 23.1).sin() - 0.06 * push.dot(dir.perp()));
        }
        self.pitch.advance(pitch, body.omega(), dt);
        self.roll.advance(roll, body.omega(), dt);
        (self.pitch.value, self.roll.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(velocity: Vec3, heading: f32) -> FlightObservation {
        FlightObservation { velocity, heading, wash: 0.0, wash_push: Vec2::ZERO, grounded: false }
    }

    #[test]
    fn spring_is_exact_for_any_step_size() {
        let mut one = SpringAxis::default();
        let mut many = SpringAxis::default();
        one.advance(0.4, 5.0, 0.2);
        for _ in 0..8 {
            many.advance(0.4, 5.0, 0.025);
        }
        assert!((one.value - many.value).abs() < 1e-5);
        assert!((one.rate - many.rate).abs() < 1e-4);
        // Critically damped: approaches without overshoot.
        let mut s = SpringAxis::default();
        for _ in 0..300 {
            s.advance(1.0, 5.0, 1.0 / 30.0);
            assert!(s.value <= 1.0 + 1e-6);
        }
        assert!((s.value - 1.0).abs() < 1e-3);
    }

    #[test]
    fn rotor_noses_down_to_accelerate_and_flares_to_stop() {
        let dt = 1.0 / 30.0;
        let mut a = FlightAttitude::default();
        a.advance(FlightBody::Rotor, obs(Vec3::ZERO, 0.0), dt);
        let mut v = 0.0;
        let mut pitch = 0.0;
        for _ in 0..10 {
            v += 6.0;
            pitch = a.advance(FlightBody::Rotor, obs(Vec3::new(v, 0.0, 0.0), 0.0), dt).0;
        }
        assert!(pitch > 0.05, "nose down while accelerating: {pitch}");
        let mut flare: f32 = 0.0;
        for _ in 0..20 {
            v -= 3.0;
            pitch = a.advance(FlightBody::Rotor, obs(Vec3::new(v, 0.0, 0.0), 0.0), dt).0;
            flare = flare.min(pitch);
        }
        assert!(flare < -0.05, "flare while stopping: {flare}");
        for _ in 0..120 {
            pitch = a.advance(FlightBody::Rotor, obs(Vec3::ZERO, 0.0), dt).0;
        }
        assert!(pitch.abs() < 1e-3, "settles level in a hover");
    }

    #[test]
    fn rotor_banks_into_a_left_turn_in_proportion_to_lateral_pull() {
        let dt = 1.0 / 30.0;
        let bank = |rate: f32| {
            let mut a = FlightAttitude::default();
            let mut roll = 0.0;
            for i in 0..90 {
                let h = rate * i as f32 * dt;
                roll = a.advance(FlightBody::Rotor, obs(Vec3::new(h.cos(), h.sin(), 0.0) * 100.0, h), dt).1;
            }
            roll
        };
        let gentle = bank(0.5);
        let hard = bank(1.5);
        assert!(gentle > 0.0 && hard > gentle * 2.0, "{gentle} {hard}");
        assert!(bank(-1.5) < 0.0);
    }

    #[test]
    fn a_crosswind_rolls_a_jet_before_the_nose_turns_and_the_spring_recovers() {
        let mut jet = FlightAttitude::default();
        let dt = 1. / 30.;
        jet.advance(FlightBody::Jet, obs(Vec3::X * 240., 0.), dt);
        let gust = obs(Vec3::new(240., 12., 0.), 0.);
        let first = jet.advance(FlightBody::Jet, gust, dt).1;
        assert!(first > 0.);
        let mut last = first;
        for _ in 0..120 {
            last = jet.advance(FlightBody::Jet, gust, dt).1;
        }
        assert!(last.abs() < first * 0.01);
    }

    #[test]
    fn jet_rolls_by_yaw_rate_times_speed_and_pitches_with_climb() {
        let dt = 1.0 / 30.0;
        let mut a = FlightAttitude::default();
        let mut out = (0.0, 0.0);
        for i in 0..60 {
            let h = 0.8 * i as f32 * dt;
            out = a.advance(FlightBody::Jet, obs(Vec3::new(h.cos() * 300.0, h.sin() * 300.0, 60.0), h), dt);
        }
        assert!(out.1 > 0.3, "banks left into left turn: {out:?}");
        assert!(out.0 < -0.1, "nose up while climbing: {out:?}");
        // Heading wrap does not produce a spurious roll.
        let mut b = FlightAttitude::default();
        b.advance(FlightBody::Jet, obs(Vec3::X * 300.0, std::f32::consts::PI - 0.01), dt);
        let (_, roll) = b.advance(FlightBody::Jet, obs(Vec3::X * 300.0, -std::f32::consts::PI + 0.01), dt);
        assert!(roll > 0.0 && roll < 0.2);
        // Taxiing never banks.
        let mut c = FlightAttitude::default();
        for i in 0..30 {
            let h = 1.5 * i as f32 * dt;
            let o = FlightObservation { grounded: true, ..obs(Vec3::new(h.cos(), h.sin(), 0.0) * 40.0, h) };
            assert_eq!(c.advance(FlightBody::Jet, o, dt).1, 0.0);
        }
    }

    #[test]
    fn wash_buffets_a_hovering_rotor_without_drifting_it() {
        let dt = 1.0 / 30.0;
        let mut calm = FlightAttitude::default();
        let mut washed = FlightAttitude::default();
        let mut peak: f32 = 0.0;
        for _ in 0..90 {
            let c = calm.advance(FlightBody::Rotor, obs(Vec3::ZERO, 0.0), dt);
            assert_eq!(c, (0.0, 0.0));
            let w = washed.advance(
                FlightBody::Rotor,
                FlightObservation { wash: 1.0, ..obs(Vec3::ZERO, 0.0) },
                dt,
            );
            peak = peak.max(w.0.abs()).max(w.1.abs());
        }
        assert!(peak > 0.01 && peak < 0.15, "{peak}");
    }
}
