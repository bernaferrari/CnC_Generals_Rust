//! Torches and dust around a building that goes up. They follow the height
//! the work has reached and stop the moment nobody is building.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;
use glam::Vec2;
use std::f32::consts::TAU;

/// One building under construction with a builder at work, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worksite {
    pub at: Vec3,
    pub yaw: f32,
    pub radius: f32,
    pub height: f32,
    /// 0 to 1.
    pub done: f32,
    pub seed: u32,
    /// Latest tick on which it grew.
    pub busy: u32,
    /// Seconds since the scaffolding came down.
    pub finished: Option<f32>,
}

pub const FINISH_SECONDS: f32 = 1.8;

fn chance(seed: u32, turn: u32, lane: u32) -> f32 {
    let mut h = seed ^ turn.wrapping_mul(0x9e37_79b9) ^ lane.wrapping_mul(0x85eb_ca6b);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

impl Worksite {
    /// A place on the walls, `side` running once around them.
    fn wall(&self, side: f32) -> Vec3 {
        let k = side.fract() * 4.;
        let (edge, along) = (k.floor(), 2. * k.fract() - 1.);
        let half = self.radius * 0.52;
        let p = match edge as u32 { 0 => Vec2::new(along, 1.), 1 => Vec2::new(1., along), 2 => Vec2::new(along, -1.), _ => Vec2::new(-1., along) };
        self.at + Vec2::from_angle(self.yaw).rotate(p * half).extend(0.)
    }
}

pub(super) fn dust(gas: &mut GasFrame, sites: &[Worksite], time: f32, wind: Vec2, tint: impl Fn(Vec3) -> Vec3) {
    let wind = wind.clamp_length_max(12.).extend(0.);
    for site in sites {
        // Dry fines fly, and they are paler than the soil they leave.
        let tint = tint(site.at).lerp(Vec3::new(0.66, 0.58, 0.46), 0.7);
        if let Some(age) = site.finished {
            // The last planks land, and the dust rolls out all around.
            let out = 1. - (-2.6 * age).exp();
            for i in 0..30u32 {
                let from = site.wall((i as f32 + chance(site.seed, i, 21)) / 30.);
                let away = (from - site.at).truncate().normalize_or_zero().extend(0.);
                let r = chance(site.seed, i, 22);
                let wide = 7. + 15. * out + 4. * r;
                let thick = 7. * smooth(0., 0.12, age) * (1. - age / FINISH_SECONDS).max(0.).powf(1.6);
                if thick < 0.04 { continue; }
                gas.bodies.push(GasBody {
                    density: thick / (2. * wide), tint: tint.to_array(), torn: 0.4 + 0.3 * out, carry: 0.4,
                    ..GasBody::ball(from + away * (4. + (22. + 16. * r) * out) + wind * (0.5 * age) + Vec3::Z * (2. + 5. * out * r), wide, wide * 0.5)
                });
            }
            continue;
        }
        // Digging raises more dust than fitting out.
        let load = 8. - 5.5 * site.done;
        for i in 0..9u32 {
            let clock = time / 2.6 + i as f32 / 9. + chance(site.seed, i, 1);
            let (turn, u) = (clock.floor() as u32, clock.fract());
            let t = u * 2.6;
            let at = site.wall(chance(site.seed ^ i, turn, 2));
            let wide = 6. + 10. * u + 2.5 * chance(site.seed ^ i, turn, 3);
            let thick = load * smooth(0., 0.2, u) * (1. - u).powf(1.2);
            if thick < 0.04 { continue; }
            gas.bodies.push(GasBody {
                density: thick / (2. * wide),
                tint: tint.to_array(),
                torn: 0.35 + 0.35 * u,
                carry: 0.4,
                ..GasBody::ball(at + wind * (0.6 * t) + Vec3::Z * (1.5 + 3.4 * u), wide, wide * 0.6)
            });
        }
    }
}

/// Glare of each torch and the grains that fall from it.
pub(super) fn torches(sites: &[Worksite], time: f32, view: Mat4) -> (Vec<ParticleVertex>, Vec<ParticleVertex>) {
    let (right, up) = (view.row(0).truncate(), view.row(1).truncate());
    let (mut glows, mut sparks) = (Vec::new(), Vec::new());
    for site in sites {
        if let Some(age) = site.finished {
            // A sparkle runs up the fresh paint.
            for i in 0..26u32 {
                let up = chance(site.seed, i, 31);
                let life = (age - 0.55 * up - 0.1 * chance(site.seed, i, 32)) / 0.42;
                if !(0. ..1.).contains(&life) { continue; }
                let mut at = site.wall(chance(site.seed, i, 33));
                at.z += site.height * up;
                let shine = (std::f32::consts::PI * life).sin();
                for (size, alpha) in [(7., 1.), (24., 0.45)] {
                    glows.push(ParticleVertex {
                        position: at.into(), size: [size * shine; 2], color: [2.6, 2.2, 1.5, 1.],
                        uv_rect: [0.5, 0.5, 0.3, 1.], alpha: alpha * shine, billboard: 1., ..Default::default()
                    });
                }
            }
            continue;
        }
        for torch in 0..5u32 {
            // A few seconds on one seam, then the next.
            let clock = time / 1.7 + torch as f32 / 5. + chance(site.seed, torch, 5);
            let (turn, u) = (clock.floor() as u32, clock.fract());
            let seed = site.seed ^ torch.wrapping_mul(0x51);
            if u > 0.78 || chance(seed, turn, 6) < 0.25 { continue; }
            let mut at = site.wall(chance(seed, turn, 7) + 0.03 * u);
            at.z += (site.height * site.done + 5. * chance(seed, turn, 8) - 1.).max(1.5);
            let flicker = 0.55 + 0.45 * chance(seed, (time * 36.) as u32, 9);
            for (size, color, alpha) in [(5.5, [2.4, 2.7, 3.2, 1.], 1.), (30., [0.35, 0.6, 1.1, 1.], 0.6)] {
                glows.push(ParticleVertex {
                    position: at.into(), size: [size * (0.7 + 0.5 * flicker); 2], color,
                    uv_rect: [0.5, 0.5, 0.3, 1.], alpha: alpha * flicker, billboard: 1., ..Default::default()
                });
            }
            for i in 0..14u32 {
                let clock = time / 0.55 + i as f32 / 14.;
                let (drop, age) = (clock.floor() as u32, clock.fract());
                let r = |lane| chance(seed ^ i, drop, lane);
                let t = age * 0.55;
                let v = Vec2::from_angle(TAU * r(11)).extend(0.) * (7. + 20. * r(12)) + Vec3::Z * (8. + 22. * r(13));
                let place = at + v * t - Vec3::Z * (32. * t * t);
                if place.z < site.at.z { continue; }
                let now = v - Vec3::Z * (64. * t);
                let screen = Vec2::new(right.dot(now), -up.dot(now));
                let trail = screen.normalize_or_zero() * (screen.length() / 70.).min(0.8);
                sparks.push(ParticleVertex {
                    position: place.into(), size: [2.6; 2],
                    color: Vec3::new(1., 0.95, 0.8).lerp(Vec3::new(1., 0.45, 0.12), age).extend(1.).to_array(),
                    uv_rect: [trail.x, trail.y, time * 9. + i as f32, 1.4 * (1. - age).powf(0.7)],
                    alpha: 1. - age * age, billboard: 1., ..Default::default()
                });
            }
        }
    }
    (glows, sparks)
}
