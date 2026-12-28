//! Things that stand on a spot for a while: a pulse that kills electronics, a
//! patch of burning ground, and the whirl a big enough fire turns into. Each
//! is a function of its age alone, so nothing is stored and nothing pops.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::gunfire::streak;
use super::*;
use glam::Vec2;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    /// Lightning that runs outward along the ground and leaves it crackling.
    Pulse,
    /// Fuel burning where it landed.
    Fire,
    /// Fire that feeds itself: air rushes in, turns and climbs.
    Whirl,
}

/// One of them, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone {
    pub kind: ZoneKind,
    pub at: Vec3,
    pub radius: f32,
    /// Seconds since it began, and until its last smoke has gone.
    pub age: f32,
    pub left: f32,
    pub seed: u32,
}

/// Seconds until the last smoke of a zone that is over has gone.
pub const ZONE_FADE: f32 = 3.4;
/// How long a pulse takes to cover most of its reach.
const RUSH: f32 = 0.34;

impl Zone {
    fn chance(&self, a: u32, b: u32) -> f32 {
        let mut h = self.seed ^ a.wrapping_mul(0x9e37_79b9) ^ b.wrapping_mul(0x85eb_ca6b);
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    }

    /// Seconds since it went out.
    fn over(&self) -> f32 { (ZONE_FADE - self.left).max(0.) }

    /// What burns on the ground dies down within `span` of that.
    fn live(&self, span: f32) -> f32 { 1. - smooth(0., span, self.over()) }

    fn front(&self) -> f32 { self.radius * (1. - (-self.age / RUSH).exp()) }
}

fn put(gas: &mut GasFrame, at: Vec3, wide: f32, high: f32, tau: f32, tint: f32, torn: f32, heat: f32) {
    if tau > 0.03 {
        gas.bodies.push(GasBody {
            density: tau / (wide + high), tint: [tint, tint * 0.96, tint * 0.92], torn, carry: 0.45,
            heat: heat.clamp(0., 1.), ..GasBody::ball(at, wide, high)
        });
    }
}

pub(super) fn burn(gas: &mut GasFrame, zones: &[Zone], time: f32, wind: Vec2, floor: &impl Fn(Vec3) -> f32) {
    let wind = wind.clamp_length_max(12.).extend(0.);
    for zone in zones {
        match zone.kind {
            ZoneKind::Pulse => {
                // Air the front has just torn through glows for a moment.
                let show = (1. - smooth(0.25, 1.1, zone.age)) * smooth(0., 0.05, zone.age);
                if show <= 0. { continue; }
                let r = zone.front();
                gas.bodies.push(GasBody {
                    density: 0.75 * show / 14., tint: [0.42, 0.66, 1.25], torn: 0.8, carry: 0.2, ring: r,
                    ..GasBody::ball(zone.at.with_z(floor(zone.at) + 4.), 7., 6.)
                });
            }
            ZoneKind::Fire => {
                let live = smooth(0., 0.3, zone.age) * zone.live(1.);
                // The bed of embers lights the ground and the smoke above it.
                put(gas, zone.at.with_z(floor(zone.at) + 2.5), zone.radius * 0.55, 4., 1.3 * live, 0.12, 0.6, 0.62);
                // One shared column of soot leans away on the wind.
                for i in 0..5u32 {
                    let clock = time / 2.8 + i as f32 / 5. + zone.chance(9, 3);
                    let u = clock.fract();
                    // No smoke starts before the fire does, nor after it.
                    if u * 2.8 > zone.age + 0.2 || u * 2.8 < zone.over() { continue; }
                    let wide = zone.radius * (0.26 + 0.42 * u);
                    let at = zone.at.with_z(floor(zone.at)) + wind * (1.6 * u) + Vec3::Z * (8. + 34. * u);
                    let first = gas.bodies.len();
                    put(gas, at, wide, wide, 1.9 * smooth(0., 0.2, u) * (1. - u).powf(1.4), 0.09 + 0.16 * u, 0.45, 0.);
                    gas.aged(first, u * 2.8);
                }
            }
            ZoneKind::Whirl => whirl(gas, zone, time, wind, floor),
        }
    }
}

fn whirl(gas: &mut GasFrame, zone: &Zone, time: f32, wind: Vec3, floor: &impl Fn(Vec3) -> f32) {
    // It lets go of the ground first, and its top last.
    let live = |h: f32| smooth(0., 0.5, zone.age) * (1. - smooth(1.1 * h, 1.1 * h + 0.9, zone.over()));
    let r = zone.radius.max(4.);
    let foot = zone.at.with_z(floor(zone.at));
    let tall = 1.15 * r + 26.;
    // It wanders and bends, and never stands quite straight.
    let spine = |h: f32| {
        let sway = Vec2::new((time * 0.9 + 2.6 * h).sin(), (time * 0.7 + 2.1 * h + 1.).cos()) * (0.13 * r * h);
        foot + sway.extend(tall * h) + wind * (1.6 * h * h)
    };
    let girth = |h: f32| r * (0.15 + 0.50 * (-7. * h).exp() + 0.24 * h * h);
    const STEPS: u32 = 9;
    for strand in 0..4u32 {
        let place = |k: f32| {
            let h = k / STEPS as f32;
            // The throat is narrow, so it spins the fastest there.
            let turn = TAU * strand as f32 / 4. + 5.2 * h.sqrt() - time * 3.4;
            spine(h) + (Vec2::from_angle(-turn) * girth(h)).extend(0.)
        };
        for k in 0..STEPS {
            let h = (k as f32 + 0.5) / STEPS as f32;
            let wide = r * (0.065 + 0.095 * h) + 1.6;
            let mut body = GasBody::tube(place(k as f32), place(k as f32 + 1.), wide);
            body.density = 5. * live(h) * (1. - 0.75 * h) / (2. * wide);
            body.tint = [0.13 + 0.1 * h, 0.12 + 0.1 * h, 0.11 + 0.1 * h];
            body.torn = 0.25 + 0.4 * h;
            body.heat = (1.0 - 0.62 * h) * smooth(-0.02, 0.10, h);
            body.carry = 0.5;
            gas.bodies.push(body);
        }
    }
    for k in 0..5u32 {
        let h = (k as f32 + 0.5) / 5.;
        let wide = girth(h) * 0.72 + 2.;
        put(gas, spine(h), wide, tall * 0.13, 1.7 * live(h) * (1. - 0.6 * h), 0.10, 0.4, 0.5 - 0.3 * h);
    }
    for i in 0..6u32 {
        let clock = time / 3.2 + i as f32 / 6.;
        let u = clock.fract();
        if u * 3.2 < zone.over() - 1.1 { continue; }
        let wide = r * (0.30 + 0.42 * u);
        put(gas, spine(0.95) + wind * (2.2 * u) + Vec3::Z * (46. * u), wide, wide, 2.5 * smooth(0., 0.5, zone.age) * smooth(0., 0.18, u) * (1. - u).powf(1.3), 0.08 + 0.18 * u, 0.42, 0.3 * (1. - 4. * u).max(0.));
    }
}

/// Tongues of flame over burning ground, crisp enough to read from above.
pub(super) fn flames(zones: &[Zone], time: f32, wind: Vec2, floor: &impl Fn(Vec3) -> f32) -> Vec<ParticleVertex> {
    let mut out = Vec::new();
    for zone in zones.iter().filter(|z| z.kind != ZoneKind::Pulse) {
        let live = smooth(0., 0.35, zone.age) * zone.live(1.1);
        if live <= 0.02 { continue; }
        let big = zone.kind == ZoneKind::Whirl;
        let count = if big { 40. } else { (zone.radius * 1.3).clamp(12., 30.) } as u32;
        for i in 0..count {
            let share = (i as f32 + 0.5) / count as f32;
            let turn = i as f32 * 2.399_963 + if big { time * (1.7 - share) } else { 0. };
            let way = Vec2::from_angle(turn + TAU * zone.chance(0, 1));
            let far = zone.radius * if big { 0.25 + 0.7 * share.sqrt() } else { 0.92 * share.sqrt() };
            let at = zone.at + (way * far).extend(0.);
            let phase = TAU * zone.chance(i, 2);
            let flicker = (time * (8. + 3. * zone.chance(i, 3)) + phase).sin();
            let lick = (time * 4.1 + 2. * phase).sin();
            // The middle of a pool burns tallest.
            let tall = (8. + 9. * zone.chance(i, 4)) * (1.25 - 0.55 * share) * if big { 1.2 + 0.006 * zone.radius } else { 1. };
            let height = tall * live.sqrt() * (1. + 0.24 * flicker + 0.14 * lick);
            let pull = if big { Vec2::new(-way.y, way.x) * 9. - way * 7. } else { wind.clamp_length_max(12.) };
            let lean = pull * (0.026 * height);
            out.push(ParticleVertex {
                position: [at.x + lean.x, at.y + lean.y, floor(at) + 0.36 * height],
                size: [(5. + 4. * zone.chance(i, 5)) * (0.6 + 0.4 * live), height],
                color: [2.4, 1.24 + 0.16 * flicker, 0.42, 1.],
                alpha: live.sqrt(),
                rotation: 0.16 * lick,
                uv_rect: [phase * 0.16, 0.4, time * 2.3 + phase, 1.],
                billboard: 1.,
                ..Default::default()
            });
        }
    }
    out
}

/// Everything that shines: streaks, glares and sparks.
pub(super) fn shine(zones: &[Zone], time: f32, floor: &impl Fn(Vec3) -> f32) -> [Vec<ParticleVertex>; 3] {
    let [mut streaks, mut glows, mut sparks] = [const { Vec::new() }; 3];
    let glare = |at: Vec3, size: f32, color: [f32; 3], alpha: f32| ParticleVertex {
        position: at.into(), size: [size; 2], color: [color[0], color[1], color[2], 1.],
        uv_rect: [0.5, 0.5, 0.3, 1.], alpha, billboard: 1., ..Default::default()
    };
    let (hot, cool) = (Vec3::new(1.5, 2.1, 3.0), Vec3::new(0.25, 0.65, 2.3));
    for zone in zones {
        match zone.kind {
            ZoneKind::Pulse => {
                let beat = (time * 22.) as u32;
                let r = |a: u32, b: u32| zone.chance(a ^ beat.wrapping_mul(0x9E37), b);
                let foot = zone.at.with_z(floor(zone.at));
                let reach = zone.front();
                let ground = |p: Vec2, up: f32| {
                    let at = zone.at + p.extend(0.);
                    at.with_z(floor(at) + up)
                };
                let flash = (-zone.age / 0.16).exp();
                glows.push(glare(foot + Vec3::Z * 12., zone.radius * (0.6 + 0.8 * flash), [0.5, 0.9, 2.0], flash));
                glows.push(glare(foot + Vec3::Z * 12., 0.35 * zone.radius, [2.2, 2.5, 3.], flash));
                let wave = (1. - smooth(0.45, 1.15, zone.age)) * smooth(0., 0.04, zone.age);
                if wave > 0. {
                    // The front: a ring that never stops breaking and joining.
                    let rim_count = (TAU * reach / 7.).clamp(24., 120.) as u32;
                    let rim = |i: u32| {
                        let i = i % rim_count;
                        let way = Vec2::from_angle(TAU * i as f32 / rim_count as f32);
                        ground(way * reach * (1. + 9. / reach.max(20.) * (r(i, 11) - 0.5)), 1. + 7. * r(i, 12))
                    };
                    for i in 0..rim_count {
                        // Pieces overlap, so the line has no gaps between its joints.
                        let (a, b) = (rim(i), rim(i + 1));
                        streaks.push(streak(a - 0.45 * (b - a), b, 2.8 + 3.2 * r(i, 13), hot, cool, wave));
                        if i % 3 == 0 { glows.push(glare(b, 20., [0.16, 0.42, 1.4], 0.8 * wave)); }
                    }
                    // Bolts climb from it and meet overhead.
                    for i in 0..22u32 {
                        if r(i, 14) < 0.3 { continue; }
                        let way = Vec2::from_angle(TAU * (i as f32 + 0.7 * r(i, 15)) / 22.);
                        let dome = |k: u32| {
                            let u = k as f32 / 8. * (0.45 + 0.5 * r(i, 16));
                            let loose = (Vec3::new(r(i, 20 + k), r(i, 30 + k), r(i, 40 + k)) - 0.5) * (0.12 * reach * (k > 0) as u32 as f32);
                            let (s, c) = (u * 0.5 * PI).sin_cos();
                            ground(way * reach * c, 0.62 * reach * s + 1.) + loose
                        };
                        for k in 0..8 {
                            let (a, b) = (dome(k), dome(k + 1));
                            streaks.push(streak(a - 0.4 * (b - a), b, 4.6 - 0.42 * k as f32, hot, cool, wave * (1. - 0.09 * k as f32)));
                        }
                    }
                }
                // Then what it left behind crawls over the ground and dies.
                let charge = smooth(0.12, 0.5, zone.age) * zone.live(1.4);
                for i in 0..(10. + zone.radius * 0.12).min(26.) as u32 {
                    if r(i, 50) > 0.42 * charge { continue; }
                    let mut p = Vec2::from_angle(TAU * r(i, 51)) * reach * r(i, 52).sqrt();
                    let mut way = TAU * r(i, 53);
                    glows.push(glare(ground(p, 2.), 16., [0.25, 0.6, 1.7], 0.8 * charge));
                    for k in 0..5u32 {
                        way += 1.9 * (r(i, 60 + k) - 0.5);
                        let next = p + Vec2::from_angle(way) * (4. + 7. * r(i, 70 + k));
                        streaks.push(streak(ground(p, 1. + 4. * r(i, 80 + k)), ground(next, 1. + 4. * r(i, 81 + k)), 1.7, hot, cool, charge * (1. - 0.15 * k as f32)));
                        p = next;
                    }
                }
            }
            ZoneKind::Fire | ZoneKind::Whirl => {
                let live = smooth(0., 0.3, zone.age) * zone.live(1.);
                let big = zone.kind == ZoneKind::Whirl;
                let at = zone.at.with_z(floor(zone.at));
                let hum = 0.9 + 0.1 * (time * 11.).sin() * (time * 7.3).cos();
                glows.push(glare(at + Vec3::Z * 6., zone.radius * 3.2 * hum, [0.75, 0.30, 0.07], if big { 0.16 } else { 0.35 } * live));
                for i in 0..if big { 46 } else { 12 } {
                    let life = 1.1 + 0.9 * zone.chance(i, 90);
                    let clock = time / life + zone.chance(i, 91);
                    let (turn, u) = (clock.floor() as u32 % 512, clock.fract());
                    let pick = |lane| zone.chance(i + 131 * turn, lane);
                    // Embers ride the turning air of a whirl.
                    let angle = TAU * pick(92) + if big { 5. * u } else { 0.8 * u };
                    let out = zone.radius * if big { 0.7 - 0.4 * u + 0.5 * u * u } else { 0.8 * pick(93).sqrt() };
                    let up = u * if big { 1.5 * zone.radius + 20. } else { 26. + 14. * pick(94) };
                    let spin = Vec2::from_angle(angle);
                    let trail = Vec2::new(-spin.y, -0.8) * if big { 0.6 } else { 0.25 };
                    sparks.push(ParticleVertex {
                        position: (at + (spin * out).extend(up + 2.)).into(), size: [2.4; 2],
                        color: [1., 0.48 - 0.2 * u, 0.10, 1.],
                        uv_rect: [trail.x, trail.y, time * 9. + i as f32, 1.6 * live * (1. - u)],
                        alpha: 1. - u * u, billboard: 1., ..Default::default()
                    });
                }
            }
        }
    }
    [streaks, glows, sparks]
}

/// Sprites these stand in for.
pub(super) fn replaces(low: &str) -> bool {
    ["infernocannonfire", "infernocannonflare", "infernocannonring", "firestorm", "firewallsegment"].iter().any(|w| low.contains(w))
}
