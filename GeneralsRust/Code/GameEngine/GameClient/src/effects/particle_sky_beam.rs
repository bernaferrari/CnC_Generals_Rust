//! The particle cannon. A shaft of light from orbit, wound with filaments,
//! that boils whatever it touches and leaves a molten line where it walked.
//! The uplink on the ground answers with a shaft of its own.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::gunfire::streak;
use super::*;
use glam::Vec2;
use std::f32::consts::TAU;

/// Seconds until the last glow of the path is gone.
pub const SCAR_SECONDS: f32 = 5.;
const HIGH: f32 = 900.;

/// One beam and where it has been, Z up.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyBeam {
    /// Ground it touched, oldest first, with the second it did.
    pub path: Vec<(Vec3, f32)>,
    /// 0 when it is off, 1 at full power.
    pub power: f32,
    /// Tip of the uplink that feeds it.
    pub uplink: Option<Vec3>,
    pub seed: u32,
}

/// A tip of the uplink that is under load, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Node {
    at: Vec3,
    load: f32,
    /// Where the arcs meet and the shaft leaves.
    hub: bool,
}

impl Node {
    pub(super) fn owns(name: &str) -> bool { name.starts_with("particleuplinkcannon_") || name.starts_with("particlecannonuplink_") }

    pub(super) fn of(system: &ParticleSystem) -> Option<Self> {
        let name = system.template().name().to_ascii_lowercase();
        if !Self::owns(&name) { return None; }
        let hub = name.contains("laserbase") || name.contains("launchflare");
        let load = if hub || name.contains("intense") { 1. } else if name.contains("medium") { 0.65 } else { 0.35 };
        (hub || name.contains("outernode")).then(|| Self { at: system.position(), load, hub })
    }
}

fn chance(seed: u32, turn: u32, lane: u32) -> f32 {
    let mut h = seed ^ turn.wrapping_mul(0x9e37_79b9) ^ lane.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

pub(super) fn boil(gas: &mut GasFrame, beams: &[SkyBeam], time: f32, wind: Vec2, tint: impl Fn(Vec3) -> Vec3) {
    let wind = wind.clamp_length_max(12.).extend(0.);
    for beam in beams {
        let Some(&(foot, _)) = beam.path.last() else { continue };
        let soil = tint(foot);
        if beam.power > 0.03 {
            let p = beam.power;
            // Rock turned to vapour, white hot, then a skirt of blown dust.
            let core = 17. * p.sqrt() * (0.92 + 0.10 * (time * 31.).sin());
            gas.bodies.push(GasBody {
                density: 7. * p / (2. * core), tint: [0.3; 3], torn: 0.25, heat: 1.,
                ..GasBody::ball(foot + Vec3::Z * 0.35 * core, core, core * 0.9)
            });
            for i in 0..16u32 {
                let clock = time / 1.5 + i as f32 / 16. + 0.4 * chance(beam.seed, i, 1);
                let (turn, u) = (clock.floor() as u32, clock.fract());
                let way = Vec2::from_angle(TAU * chance(beam.seed ^ i, turn, 2));
                let out = 9. + 62. * p * (1. - (-2.6 * u).exp()) * (0.7 + 0.5 * chance(beam.seed ^ i, turn, 3));
                let wide = 6. + 15. * u;
                let up = wide * 0.45 + 16. * u * u;
                gas.bodies.push(GasBody {
                    density: 6. * p * smooth(0., 0.1, u) * (1. - u).powf(1.3) / (2. * wide),
                    tint: soil.lerp(Vec3::splat(0.75), 0.35).to_array(),
                    torn: 0.3 + 0.5 * u, heat: (0.85 - 4. * u).max(0.), carry: 0.4,
                    ..GasBody::ball(foot + (way * out).extend(up) + wind * u, wide, wide * 0.7)
                });
            }
        }
        // Where it has been the ground stays molten for a while and smokes.
        let mut last = foot;
        for (i, &(at, when)) in beam.path.iter().enumerate().rev() {
            let age = time - when;
            if !(0.15..SCAR_SECONDS).contains(&age) || at.distance_squared(last) < 11. * 11. && last != foot { continue; }
            last = at;
            let cool = age / SCAR_SECONDS;
            let r = |lane| chance(beam.seed, i as u32, lane);
            gas.bodies.push(GasBody {
                density: 3.6 * (1. - smooth(0.25, 0.8, cool)) / 14., tint: [0.12; 3], torn: 0.35, heat: (0.95 - 1.2 * cool).max(0.),
                ..GasBody::ball(at + Vec3::Z * 2., 9., 4.5)
            });
            for puff in 0..2 {
                let u = (time / 2.4 + r(5) + 0.5 * puff as f32).fract();
                if u * 2.4 > age { continue; }
                let wide = 5. + 12. * u;
                gas.bodies.push(GasBody {
                    density: 3.4 * smooth(0., 0.15, u) * (1. - u) * (1. - cool) / (2. * wide),
                    tint: Vec3::splat(0.16 + 0.25 * u).to_array(), torn: 0.4 + 0.3 * u, carry: 0.4,
                    age: 1.8 * u,
                    ..GasBody::ball(at + Vec3::Z * (4. + 34. * u) + wind * (1.8 * u), wide, wide)
                });
            }
        }
    }
}

/// Everything that shines: streaks, glares and sparks.
pub(super) fn shine(beams: &[SkyBeam], nodes: &[Node], time: f32, view: Mat4) -> [Vec<ParticleVertex>; 3] {
    let (right, up) = (view.row(0).truncate(), view.row(1).truncate());
    let [mut streaks, mut glows, mut sparks] = [const { Vec::new() }; 3];
    let glare = |at: Vec3, size: f32, color: [f32; 3], alpha: f32| ParticleVertex {
        position: at.into(), size: [size; 2], color: [color[0], color[1], color[2], 1.],
        uv_rect: [0.5, 0.5, 0.3, 1.], alpha, billboard: 1., ..Default::default()
    };
    let hub = |near: Vec3| nodes.iter().filter(|n| n.hub && n.at.distance(near) < 160.)
        .min_by(|a, b| a.at.distance_squared(near).total_cmp(&b.at.distance_squared(near))).map(|n| n.at);
    // Power runs up the horns of the uplink and jumps to its middle.
    for (i, node) in nodes.iter().enumerate() {
        let r = |lane| chance(i as u32 * 131 + 7, (time * 24.) as u32, lane);
        let beat = 0.75 + 0.35 * r(1);
        glows.push(glare(node.at, 34. * node.load * beat, [0.20, 0.48, 1.15], 0.8));
        glows.push(glare(node.at, 11. * node.load * beat, [1.5, 1.9, 2.6], 1.));
        if node.hub || r(2) < 0.35 { continue; }
        let Some(to) = hub(node.at) else { continue };
        let point = |k: u32| {
            let u = k as f32 / 7.;
            let loose = 5.5 * (std::f32::consts::PI * u).sin();
            node.at.lerp(to, u) + (Vec3::new(r(10 + k), r(20 + k), r(30 + k)) - 0.5) * 2. * loose
        };
        for k in 0..7 {
            streaks.push(streak(point(k), point(k + 1), 2.6 * node.load, Vec3::new(1.3, 1.9, 2.7), Vec3::new(0.7, 1.3, 2.4), 0.9));
        }
    }
    for beam in beams.iter().filter(|b| b.power > 0.03) {
        let foot = beam.path.last().map(|(at, _)| *at);
        for (at, down, size) in [(foot, true, 1.), (beam.uplink.map(|tip| hub(tip).unwrap_or(tip)), false, 0.42)] {
            let Some(at) = at else { continue };
            let p = beam.power * size;
            let hum = 0.90 + 0.10 * (time * 43.).sin() * (time * 17.).cos();
            let top = at + Vec3::Z * HIGH;
            for (wide, color, alpha) in [
                (104., Vec3::new(0.08, 0.22, 0.60), 0.55), (46., Vec3::new(0.30, 0.75, 1.70), 0.8), (19., Vec3::new(2.6, 2.9, 3.3), 1.),
            ] {
                streaks.push(streak(top, at, wide * p * hum, color, color, alpha));
            }
            // Filaments wind around the shaft and run toward the target.
            let run = if down { 1. } else { -1. };
            for strand in 0..3 {
                let place = |i: f32| {
                    let h = i / 22.;
                    let turn = TAU * (strand as f32 / 3. + 2.6 * h) + run * time * 9.;
                    let wide = p * (21. + 7. * (time * 5. + 11. * h + strand as f32).sin()) * smooth(0., 0.06, h + 0.02);
                    at + (Vec2::from_angle(turn) * wide).extend(300. * h * size.max(0.6))
                };
                for i in 0..22 {
                    let fade = (1. - i as f32 / 22.) * 0.85;
                    streaks.push(streak(place(i as f32 + 1.), place(i as f32), 4.4 * p, Vec3::new(0.9, 1.6, 2.6), Vec3::new(0.35, 0.8, 1.9), fade));
                }
            }
            glows.push(glare(at + Vec3::Z * 3., 210. * p * hum, [0.18, 0.40, 1.0], 0.8));
            glows.push(glare(at + Vec3::Z * 5., 74. * p * hum, [1.7, 2.1, 2.8], 1.));
            if !down { continue; }
            for i in 0..54u32 {
                let clock = time / 0.9 + i as f32 / 54.;
                let (drop, u) = (clock.floor() as u32, clock.fract());
                let r = |lane| chance(beam.seed ^ (i << 8), drop, lane);
                let t = u * 0.9;
                let v = Vec2::from_angle(TAU * r(11)).extend(0.) * (18. + 60. * r(12)) + Vec3::Z * (30. + 62. * r(13));
                let place = at + v * t - Vec3::Z * (62. * t * t);
                if place.z < at.z { continue; }
                let now = v - Vec3::Z * (124. * t);
                let screen = Vec2::new(right.dot(now), -up.dot(now));
                let trail = screen.normalize_or_zero() * (screen.length() / 70.).min(0.9);
                sparks.push(ParticleVertex {
                    position: place.into(), size: [3.; 2],
                    color: Vec3::new(0.9, 1.1, 1.4).lerp(Vec3::new(1., 0.40, 0.10), (u * 1.6).min(1.)).extend(1.).to_array(),
                    uv_rect: [trail.x, trail.y, time * 9. + i as f32, 1.7 * p * (1. - u).powf(0.7)],
                    alpha: 1. - u * u, billboard: 1., ..Default::default()
                });
            }
        }
    }
    [streaks, glows, sparks]
}
