//! Enhanced-only chassis presentation on top of the C++ Drawable physics
//! transform: load transfer. Multi-point contact is shared with Classic in
//! `physics_visual_host::body_with_support`.
//!
//! Classic never builds these facts, so it gets no load sway. Everything here is render-side: nothing is saved and the
//! simulation never reads it.

use glam::Vec2;

/// Frozen per-object Enhanced facts for one presentation frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnhancedChassisFacts {
    /// How readily the hull pitches and rolls under load (radians per g).
    pub compliance: f32,
    /// Magnitude of the world's per-frame² gravity, for load ratios.
    pub gravity: f32,
}

/// Logic ticks per second; the spring advances once per completed tick so
/// the pose is identical at every display rate.
const TICK_SECONDS: f32 = generals_sim::time::LOGIC_FRAME_TIMESTEP;
/// Suspension sway frequency and damping ratio.
const OMEGA: f32 = 2.0 * std::f32::consts::PI * 2.2;
const ZETA: f32 = 0.55;
const MAX_PITCH: f32 = 0.1;
const MAX_ROLL: f32 = 0.08;
/// Gaps longer than this restart from rest instead of replaying.
const MAX_CATCH_UP_TICKS: u32 = 8;

/// Hull pitch/roll from load transfer, sprung at the logic rate.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WeightTransfer {
    pub epoch: u64,
    pub generation: u64,
    pub tick: u32,
    pub pitch: f32,
    pub roll: f32,
    pub pitch_rate: f32,
    pub roll_rate: f32,
}

impl WeightTransfer {
    /// Load targets from the logic acceleration of one tick. Positive pitch
    /// is nose-down (C++ decel convention), positive roll drops the left.
    /// `accel` is the C++ Z-up per-frame² ground acceleration, `dir` the unit
    /// heading in the same plane.
    #[must_use]
    pub fn targets(facts: &EnhancedChassisFacts, accel: Vec2, dir: Vec2, grounded: bool) -> (f32, f32) {
        if !grounded || !(facts.gravity > 0.0) || !accel.is_finite() {
            return (0.0, 0.0);
        }
        let forward = accel.dot(dir) / facts.gravity;
        // Turning left accelerates the hull left; it leans out, to the right.
        let left = accel.dot(dir.perp()) / facts.gravity;
        let pitch = (-forward.atan() * facts.compliance).clamp(-MAX_PITCH, MAX_PITCH);
        let roll = (-left.atan() * facts.compliance * 0.8).clamp(-MAX_ROLL, MAX_ROLL);
        (pitch, roll)
    }

    /// Advance to `tick`. Repeated draws of one tick reuse the same pose.
    pub fn advance(&mut self, epoch: u64, generation: u64, tick: u32, target: (f32, f32)) -> (f32, f32) {
        let same_owner = self.epoch == epoch && self.generation == generation;
        let steps = match tick.checked_sub(self.tick) {
            Some(0) if same_owner => 0,
            Some(gap) if same_owner && gap <= MAX_CATCH_UP_TICKS => gap,
            _ => {
                *self = Self { epoch, generation, tick, ..Self::default() };
                1
            }
        };
        for _ in 0..steps {
            spring(&mut self.pitch, &mut self.pitch_rate, target.0);
            spring(&mut self.roll, &mut self.roll_rate, target.1);
        }
        self.tick = tick;
        (self.pitch, self.roll)
    }
}

fn spring(value: &mut f32, rate: &mut f32, target: f32) {
    *rate += (OMEGA * OMEGA * (target - *value) - 2.0 * ZETA * OMEGA * *rate) * TICK_SECONDS;
    *value += *rate * TICK_SECONDS;
}

/// Wheeled hulls sit on soft springs; tracked hulls on stiff torsion bars.
#[must_use]
pub fn load_compliance(appearance: game_client::physics_visual::PhysicsVisualAppearance) -> f32 {
    use game_client::physics_visual::PhysicsVisualAppearance::{Motorcycle, Treads, WheelsFour};
    match appearance {
        WheelsFour => 0.12,
        Motorcycle => 0.09,
        Treads => 0.06,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> EnhancedChassisFacts {
        EnhancedChassisFacts { compliance: 0.12, gravity: 64.0 / 900.0 }
    }

    #[test]
    fn load_transfer_pitches_back_dips_forward_and_rolls_out() {
        let f = facts();
        let g = f.gravity;
        let (accel_pitch, _) = WeightTransfer::targets(&f, Vec2::X * 0.5 * g, Vec2::X, true);
        let (brake_pitch, _) = WeightTransfer::targets(&f, -Vec2::X * 0.5 * g, Vec2::X, true);
        assert!(accel_pitch < 0.0 && brake_pitch > 0.0);
        // Turning left: centripetal acceleration points left; hull leans right.
        let (_, roll) = WeightTransfer::targets(&f, Vec2::Y * 0.5 * g, Vec2::X, true);
        assert!(roll < 0.0);
        assert_eq!(WeightTransfer::targets(&f, Vec2::X, Vec2::X, false), (0.0, 0.0));
    }

    #[test]
    fn load_spring_is_identical_at_every_display_rate() {
        let target = (0.05, -0.03);
        let mut once = WeightTransfer::default();
        let mut thrice = WeightTransfer::default();
        for tick in 1..40 {
            let a = once.advance(1, 1, tick, target);
            let mut b = (0.0, 0.0);
            for _ in 0..3 {
                b = thrice.advance(1, 1, tick, target);
            }
            assert_eq!(a, b);
        }
        assert!((once.pitch - 0.05).abs() < 0.005, "settles on the load");
        // A skipped draw replays the missed ticks.
        let mut skipped = WeightTransfer::default();
        skipped.advance(1, 1, 1, target);
        let late = skipped.advance(1, 1, 3, target);
        let mut every = WeightTransfer::default();
        for tick in 1..=3 {
            every.advance(1, 1, tick, target);
        }
        assert_eq!(late, (every.pitch, every.roll));
    }
}
