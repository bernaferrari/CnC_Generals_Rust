//! Smoke behind a missile: the path it really flew, as one unbroken trail.
//!
//! The simulation remembers where each motor was on every tick. The trail is
//! drawn through those points in the shared air, so it bends with the missile,
//! spreads, drifts with the wind and is lit by whatever it runs into.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;
use glam::Vec2;

/// Pieces of trail drawn at once. The strongest smoke wins.
const MOST: usize = 110;

/// One motor's path, Z up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wake {
    /// Position and time in ticks, oldest first.
    pub points: Vec<(Vec3, f32)>,
    /// 1 for a shoulder-fired rocket.
    pub size: f32,
    pub smoke: Vec3,
    /// Share of the usual density, and of the usual swirl.
    pub thick: f32,
    pub coil: f32,
    pub seed: u32,
}

impl Wake {
    /// Seconds until the smoke has thinned to nothing.
    pub fn life(size: f32) -> f32 { 1.1 + 1.5 * size }

    pub(super) fn passes(&self, at: Vec3) -> bool {
        self.points.iter().any(|(p, _)| p.distance_squared(at) < 45. * 45.)
    }

    fn place(&self, (at, tick): (Vec3, f32), now: f32, wind: Vec3) -> (Vec3, f32) {
        let t = (now - tick) / 30.;
        // Hot gas climbs a little and curls, the same way for its neighbours.
        let phase = at.dot(Vec3::new(0.050, 0.043, 0.061)) / self.size.sqrt() + (self.seed % 61) as f32;
        let curl = Vec3::new(phase.sin(), (phase * 1.31 + 2.).cos(), 0.7 * (phase * 0.83).sin());
        let loose = self.size * 1.5 * self.coil * (1. - (-t / 1.1).exp());
        (at + wind * (0.8 * t) + curl * loose + Vec3::Z * (1.6 * t), t)
    }
}

pub(super) fn is_exhaust(system: &ParticleSystem) -> bool {
    // The glare that rides on the motor belongs to it too.
    let name = system.template().name().to_ascii_lowercase();
    name.contains("missileexhaust") || (name.contains("missile") || name.contains("missle")) && name.contains("lenzflare")
}

pub(super) fn add(gas: &mut GasFrame, wakes: &[Wake], now: f32, wind: Vec2) {
    let wind = wind.clamp_length_max(12.).extend(0.);
    let mut pieces: Vec<(f32, GasBody)> = Vec::new();
    for wake in wakes {
        let (size, life) = (wake.size, Wake::life(wake.size));
        let mut last: Option<(Vec3, f32)> = None;
        let mut heading = Vec3::ZERO;
        let count = wake.points.len();
        for (i, &point) in wake.points.iter().enumerate() {
            if now - point.1 > life * 30. || !point.0.is_finite() { continue; }
            let (at, t) = wake.place(point, now, wind);
            let Some((from, before)) = last else {
                last = Some((at, t));
                continue;
            };
            let mid = 0.5 * (t + before);
            let u = (mid / life).clamp(0., 1.);
            let radius = size * (0.75 + 2.3 * (1. - (-mid / 0.55).exp()) + 1.1 * mid);
            let step = at - from;
            let long = step.length();
            let turned = step.normalize_or_zero().dot(heading) < 0.94 && heading != Vec3::ZERO;
            // Long straight runs need few pieces, bends need more.
            if i + 1 < count && long < if turned { 1.2 * radius } else { (6. * radius).clamp(9., 30.) } { continue; }
            if long < 0.4 { continue; }
            heading = step / long;
            last = Some((at, t));
            let thick = (1.0 + 2.0 * (-mid / 0.5).exp()) * (1. - u).powf(1.3) * smooth(0., 0.05, mid) * wake.thick * size.sqrt().min(1.5);
            if thick < 0.02 { continue; }
            pieces.push((thick * radius, GasBody {
                density: thick / (2. * radius),
                heat: 0.85 * (-mid / 0.05).exp(),
                tint: (wake.smoke * (1. - 0.2 * u)).to_array(),
                torn: 0.08 + 0.58 * u,
                age: mid,
                ..GasBody::tube(from, at, radius)
            }));
        }
    }
    if pieces.len() > MOST {
        pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
        pieces.truncate(MOST);
    }
    gas.bodies.extend(pieces.into_iter().map(|(_, body)| body));
}
