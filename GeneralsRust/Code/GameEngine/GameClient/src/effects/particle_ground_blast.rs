//! What an ordinary explosion throws up. The ground decides its look: sand
//! fans out and hangs, turf breaks into dark clods, snow bursts into powder
//! and steam, concrete sends out a quick grey ring and water leaps and falls
//! back. Each shape is a function of the blast's age and place, so repeated
//! or skipped frames agree and nothing needs to be simulated or saved.
use super::super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;
use crate::terrain::scorch_mesh::ImpactSurface;

/// Ticks the longest lingering dust stays in the air.
pub const BLAST_TICKS: u32 = 130;
/// Blasts drawn at once. The newest ones win.
const MAX_BLASTS: usize = 20;
const GRAVITY: f32 = 62.;
/// Thrown streaks fall a little slower than stones, or none would be seen.
const STREAK_GRAVITY: f32 = 46.;

/// One completed contact with a surface, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundBlast {
    pub center: Vec3,
    pub radius: f32,
    /// 0 for a grenade, about 2 for the heaviest bombs.
    pub energy: f32,
    pub tick: u32,
}

impl GroundBlast {
    /// Remember a blast, or strengthen one that is already going off here.
    pub fn remember(self, blasts: &mut Vec<Self>) {
        if !self.center.is_finite() || self.radius < 6.5 || self.energy < 0.1 { return; }
        if let Some(same) = blasts.iter_mut().find(|b| {
            self.tick.abs_diff(b.tick) <= 8 && b.center.distance_squared(self.center) < 100.
        }) {
            same.radius = same.radius.max(self.radius);
            same.energy = same.energy.max(self.energy);
            return;
        }
        blasts.push(self);
    }

    pub fn forget_old(blasts: &mut Vec<Self>, now: u32) {
        // The drawn tick can trail the one that recorded a blast.
        blasts.retain(|b| b.tick <= now + 30 && now.saturating_sub(b.tick) < BLAST_TICKS);
        let extra = blasts.len().saturating_sub(MAX_BLASTS);
        blasts.drain(..extra);
    }

    fn size(&self) -> f32 {
        (self.radius * self.energy.sqrt().clamp(0.6, 1.25)).clamp(7., 58.)
    }
}

/// How one kind of ground answers a blast.
pub(in super::super) struct Ground {
    pub tint: Vec3,
    /// Colour of the middle, where the ground meets the fire.
    core: Vec3,
    /// Height and spread of the thrown jets, in blast sizes.
    launch: f32,
    fan: f32,
    /// Share that falls back like clods or drops instead of hanging as dust.
    heavy: f32,
    /// Optical depth of the jets and of the ring along the ground.
    load: f32,
    pub ring: f32,
    /// Seconds until the air is clear again.
    linger: f32,
    torn: f32,
}

impl Ground {
    pub(in super::super) fn of(surface: PickupSurface) -> Self {
        let g = |tint: [f32; 3], core: [f32; 3], launch, fan, heavy, load, ring, linger, torn| Self {
            tint: tint.into(), core: core.into(), launch, fan, heavy, load, ring, linger, torn,
        };
        match surface {
            PickupSurface::Water =>
                g([0.84, 0.95, 1.00], [0.92, 0.98, 1.00], 1.75, 0.42, 0.95, 4.2, 1.10, 1.9, 0.30),
            PickupSurface::Ground(kind) => match kind {
                ImpactSurface::Sand =>
                    g([0.86, 0.69, 0.47], [0.52, 0.40, 0.28], 0.95, 1.00, 0.15, 3.2, 1.35, 4.0, 0.42),
                ImpactSurface::Snow =>
                    g([0.93, 0.96, 1.00], [0.66, 0.66, 0.68], 1.25, 0.85, 0.30, 2.9, 1.15, 3.2, 0.55),
                ImpactSurface::Soil =>
                    g([0.44, 0.35, 0.26], [0.24, 0.18, 0.13], 1.25, 0.70, 0.60, 4.4, 0.70, 2.6, 0.30),
                ImpactSurface::Turf =>
                    g([0.32, 0.27, 0.19], [0.17, 0.14, 0.10], 1.45, 0.58, 0.85, 5.0, 0.32, 2.0, 0.22),
                ImpactSurface::Stone =>
                    g([0.56, 0.54, 0.51], [0.27, 0.26, 0.25], 0.95, 1.10, 0.75, 3.0, 0.80, 1.8, 0.40),
                ImpactSurface::Concrete =>
                    g([0.68, 0.66, 0.62], [0.32, 0.31, 0.30], 0.75, 1.25, 0.65, 2.8, 1.10, 2.2, 0.45),
            },
        }
    }
}

/// Fixed scatter in 0..1 for one part of one blast.
fn scatter(blast: &GroundBlast, i: usize, lane: u32) -> f32 {
    let mut h = blast.center.x.to_bits() ^ blast.center.y.to_bits().rotate_left(13)
        ^ (i as u32).wrapping_mul(0x9e37_79b9) ^ lane.wrapping_mul(0x85eb_ca6b) ^ blast.tick;
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

pub(super) fn add(
    gas: &mut GasFrame,
    blasts: &[GroundBlast],
    strategic: &[(Vec3, u32)],
    tick: u32,
    lag: f32,
    wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    let age = |b: &GroundBlast| (tick.saturating_sub(b.tick) as f32 - lag).max(0.) / NEUTRON_LOGIC_FPS;
    let wave = |b: &GroundBlast| b.size() * (0.45 + 1.35 * (1. - (-age(b) / 0.34).exp()));
    let crowded = blasts.len() > 8;
    for blast in blasts {
        // A warhead brings its own stem and skirt.
        if strategic.iter().any(|(at, _)| at.truncate().distance_squared(blast.center.truncate()) < 1600.) {
            continue;
        }
        let t = age(blast);
        let (floor, surface) = pickup(blast.center);
        let ground = Ground::of(surface);
        if t >= ground.linger { continue; }
        let origin = blast.center.with_z(floor.max(blast.center.z.min(floor + 4.)));
        let size = blast.size();
        let burst = 1. - (-t / 0.10).exp();
        // Overlapping blasts share the same loose ground and the same air.
        let shared: f32 = blasts.iter().filter(|b| !std::ptr::eq(*b, blast)).map(|b| {
            1. - smooth(0.4, 1.6, b.center.distance(blast.center) / (b.size() + size))
        }).sum();
        let share = 1. / (1. + 0.55 * shared);
        let thin = share * (1. - t / ground.linger).powi(2) * (0.4 + 0.6 * smooth(0., 0.07, t));
        let drift = wind.clamp_length_max(12.).extend(0.) * (0.5 * t);
        let wet = surface == PickupSurface::Water;
        // Streaks: clods thrown straight out, each drawing a thin trail of its
        // own dust. The fastest matter leads and the slowest is still near the
        // hole, so a streak is one line that stretches, bends and rains down.
        let streaks = if wet { 0 } else if crowded { 4 } else { ((12. + size * 0.24) / (blasts.len() as f32).sqrt()) as usize };
        let pieces = if crowded { 1 } else { 3 };
        // Air stops dust sooner than it stops stones.
        let travel = (1. - (-1.5 * t).exp()) / 1.5;
        let fall = 0.5 * STREAK_GRAVITY * t * t;
        for i in 0..streaks {
            let turn = (i as f32 + 0.85 * scatter(blast, i, 9)) / streaks as f32 * std::f32::consts::TAU;
            let lift = 0.16 + 1.05 * scatter(blast, i, 10).powi(2);
            let heading = Vec2::from_angle(turn).extend(lift).normalize();
            let speed = size * (3.4 + 3.6 * scatter(blast, i, 11));
            let life = 0.9 + 0.8 * scatter(blast, i, 12);
            let fade = (1. - smooth(0.45 * life, life, t)) * smooth(0., 0.04, t);
            if fade <= 0. { continue; }
            let place = |share: f32| {
                origin + heading * (speed * share * travel) + drift * 0.5 - Vec3::Z * (fall * share.max(0.4))
            };
            let shade = 0.72 + 0.35 * scatter(blast, i, 13);
            for piece in 0..pieces {
                let at = |k: usize| 0.16 + 0.84 * k as f32 / pieces as f32;
                let (mut from, mut to) = (place(at(piece)), place(at(piece + 1)));
                // What has come down is on the ground, not under it.
                if from.z < origin.z && to.z < origin.z { continue; }
                let level = |low: Vec3, high: Vec3| {
                    if low.z >= origin.z { return low; }
                    low.lerp(high, (origin.z - low.z) / (high.z - low.z).max(0.01))
                };
                (from, to) = (level(from, to), level(to, from));
                // Broad and dusty at the root, a few clods at the tip.
                let taper = 1. - 0.36 * piece as f32;
                let width = size * taper * (0.050 * (0.6 + 0.8 * scatter(blast, i, 14)) + 0.055 * (1. - (-t / 0.7).exp()));
                if from.distance_squared(to) < 0.5 { continue; }
                gas.bodies.push(GasBody {
                    density: 1.1 * ground.load * share.sqrt() * fade / width.max(0.9),
                    tint: (ground.core * (0.95 - 0.12 * piece as f32) * shade).to_array(),
                    torn: 0.55 + 0.35 * (t / life).min(1.),
                    carry: 0.8,
                    ..GasBody::tube(from, to, width.max(0.9))
                });
            }
        }

        let mut put = |at: Vec3, radius: f32, height: f32, tau: f32, tint: Vec3, torn: f32, heat: f32| {
            if tau > 0.03 {
                gas.bodies.push(GasBody {
                    density: tau / (radius + height),
                    tint: tint.to_array(),
                    torn: (torn + 0.5 * t / ground.linger).min(0.9),
                    carry: 0.4,
                    heat,
                    ..GasBody::ball(at, radius, height)
                });
            }
        };
        // The same moment of fire on every ground. Deep water swallows most of it.
        let fire = if wet { 0.35 } else { 1. } * smooth(0.12, 0.45, blast.energy);
        let glow = fire * (1.25 * (-t / 0.21).exp() + 0.20 * (-t / 0.8).exp()).min(1.);

        // Jets: heavy matter flies an arc and lands, fine matter hangs. Each
        // is a streak, thrown first at its tip and last at its root.
        let jets = if crowded { 4 } else { (4. + size * 0.07) as usize };
        for i in 0..jets {
            let turn = (i as f32 + 0.7 * scatter(blast, i, 1)) / jets as f32 * std::f32::consts::TAU;
            let direction = Vec2::from_angle(turn).extend(0.);
            let steep = scatter(blast, i, 2);
            let top = size * ground.launch * (0.50 + 0.70 * steep);
            let shade = 0.84 + 0.28 * scatter(blast, i, 3);
            for part in 0..if crowded { 2 } else { 3 } {
                let back = part as f32 * if crowded { 1.6 } else { 1. };
                let t = t * (1. - 0.10 * back);
                let top = top * (1. - 0.30 * back);
                let flight = 2. * (2. * top / GRAVITY).sqrt();
                let x = (t / flight).min(1.);
                let arc = 4. * x * (1. - x);
                let hang = (1. - (-t / 0.22).exp()) * (0.62 - 0.05 * t).max(0.2);
                let height = top * (hang + (arc - hang) * ground.heavy);
                let landed = ground.heavy * smooth(0.82, 1.05, t / flight);
                let out = size * ground.fan * (1.20 - 0.7 * steep) * (1. - 0.27 * back) * (1. - (-t / 0.42).exp());
                let grown = size * (0.075 + 0.025 * back)
                    + size * (0.12 + 0.12 * (1. - ground.heavy)) * (1. - (-t / 0.55).exp());
                // A narrow water jet leans downwind at its tip. Its heavier
                // foot stays near the impact until the column falls back.
                let (offset, width, length) = if wet {
                    let carry = 0.24 + 1.65 * (height / size).min(1.6);
                    (direction * out * 1.32 + drift * carry, grown * 0.68, grown * 1.55)
                } else {
                    (direction * out + drift, grown, grown * 1.35)
                };
                put(
                    origin + offset + Vec3::Z * (height + grown * 0.4),
                    width, length, ground.load * if wet { 1. } else { 0.62 } * thin * (1. - 0.9 * landed),
                    ground.tint.lerp(ground.core, 0.24 * back) * shade, ground.torn, glow * 0.45 * back,
                );
            }
        }

        // The middle: fire first, then churned ground, or steam over snow and water.
        let heart = size * (0.16 + 0.17 * burst + 0.14 * (1. - (-t / 0.8).exp()));
        put(
            origin + drift * 0.8 + Vec3::Z * (heart * 0.6 + size * 0.26 * burst),
            heart, heart * 0.95, ground.load * 1.6 * thin, ground.core, ground.torn, glow,
        );
        // Soot, or vapour, climbing out of it.
        let climb = 1. - (-t / 1.3).exp();
        let plume = size * (0.16 + 0.26 * climb);
        put(
            origin + drift * 1.4 + Vec3::Z * size * (0.35 + 1.05 * climb),
            plume, plume * 1.35, 3.4 * share * smooth(0.1, 0.5, t) * (1. - t / ground.linger),
            ground.core.lerp(Vec3::splat(if wet { 0.95 } else { 0.16 }), 0.5), 0.35, glow * 0.6,
        );

        // Loose ground swept outward as one thin, torn sheet behind the ring.
        if !wet && !crowded && ground.ring > 0.6 {
            let reach = size * (0.5 + 1.7 * (1. - (-t / 0.45).exp()));
            put(
                origin + drift + Vec3::Z * 0.8, reach, 1.6 + 0.05 * size,
                0.9 * ground.ring * share * smooth(0.03, 0.2, t) * (1. - smooth(0.2, 0.9, t / ground.linger)),
                ground.tint * 1.06, 0.86, 0.,
            );
        }

        // The ring along the ground. Walls cut it. Two rings pile up where they meet.
        let radius = wave(blast);
        let strength = share.sqrt() * ground.ring * smooth(0.02, 0.10, t) * (1. - smooth(0.25, 0.75, t / ground.linger));
        if strength <= 0.03 { continue; }
        let count = if crowded { 8 } else { (10. + size * 0.18) as usize };
        for i in 0..count {
            let turn = (i as f32 + 0.5 * scatter(blast, i, 4)) / count as f32 * std::f32::consts::TAU;
            let mut at = origin + (Vec2::from_angle(turn) * radius * (0.92 + 0.16 * scatter(blast, i, 5))).extend(0.);
            let (level, here) = pickup(at);
            // A ring does not climb cliffs or roofs.
            if (level - origin.z).abs() > size * 0.8 + 6. { continue; }
            at.z = level;
            let open = transmission(origin, at);
            if open < 0.08 { continue; }
            let mut ridge: f32 = 0.;
            for other in blasts {
                if std::ptr::eq(other, blast) || age(other) > 1.6 { continue; }
                let gap = at.distance(other.center) - wave(other);
                ridge = ridge.max(1. - smooth(0., 0.35 * other.size(), gap.abs()));
            }
            // The wave picks up what it is crossing, not what it started on.
            let soil = Ground::of(here);
            let width = (std::f32::consts::TAU * radius / count as f32 * (0.66 + 0.24 * scatter(blast, i, 7))).max(4.);
            let height = size * (0.13 + 0.05 * scatter(blast, i, 6)) * (1. + 1.3 * ridge);
            let loose = if soil.ring > 0. { soil.ring / ground.ring.max(0.3) } else { 0. };
            // Broken, low sheets of spray on water. Keep distinct gaps
            // between the crests, including where a shore cuts the ring.
            let (width, height, spray) = if here == PickupSurface::Water {
                let crest = smooth(0.12, 0.65, scatter(blast, i, 8));
                (width * 0.69, height * (0.32 + 0.31 * crest), crest)
            } else {
                (width, height, 1.)
            };
            put(
                at + Vec3::Z * height * 0.6, width, height,
                2.0 * strength * loose.min(2.) * open * (1. + 0.6 * ridge) * spray, soil.tint, 0.5, 0.,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::super::super::gas_volume::GasLight;

    fn blast(x: f32, tick: u32) -> GroundBlast {
        GroundBlast { center: Vec3::new(x, 0., 0.), radius: 30., energy: 1., tick }
    }

    fn draw(blasts: &[GroundBlast], tick: u32, surface: PickupSurface, open: impl Fn(Vec3, Vec3) -> f32) -> Vec<GasBody> {
        let mut gas = GasFrame {
            light: GasLight { to_sun: Vec3::Z, time: 0., night: false },
            bodies: Vec::new(),
        };
        add(&mut gas, blasts, &[], tick, 0., Vec2::ZERO, &|_| (0., surface), &open);
        gas.bodies
    }

    #[test]
    fn each_ground_answers_in_its_own_way() {
        // The cloud itself, not the single clods that outrun it.
        let top = |s, tick| draw(&[blast(0., 0)], tick, s, |_, _| 1.)
            .iter().filter(|b| b.axis[3] == 0.).map(|b| b.center[2]).fold(0., f32::max);
        let sand = PickupSurface::Ground(ImpactSurface::Sand);
        let turf = PickupSurface::Ground(ImpactSurface::Turf);
        assert!(top(PickupSurface::Water, 14) > 1.3 * top(sand, 14), "water leaps higher than sand");
        // Water has fallen back while sand still hangs.
        assert!(draw(&[blast(0., 0)], 75, PickupSurface::Water, |_, _| 1.).is_empty());
        assert!(!draw(&[blast(0., 0)], 75, sand, |_, _| 1.).is_empty());
        assert!(draw(&[blast(0., 0)], 75, turf, |_, _| 1.).is_empty());
    }

    #[test]
    fn a_water_column_leans_downwind_above_a_low_broken_rim() {
        let build = |wind| {
            let mut gas = GasFrame {
                light: GasLight { to_sun: Vec3::Z, time: 0., night: false },
                bodies: Vec::new(),
            };
            add(&mut gas, &[blast(0., 0)], &[], 10, 0., wind,
                &|_| (0., PickupSurface::Water), &|_, _| 1.);
            gas.bodies
        };
        let still = build(Vec2::ZERO);
        let east = build(Vec2::X * 10.);
        let west = build(-Vec2::X * 10.);
        assert_eq!(east, build(Vec2::X * 10.));
        assert_eq!(east.len(), west.len());
        // The first jet's leading droplets travel farther than its foot.
        let travel = |i: usize| east[i].center[0] - west[i].center[0];
        assert!(travel(0) > travel(2) && travel(2) > 0.);
        let rim: Vec<_> = still.iter()
            .filter(|p| Vec3::from(p.center).truncate().length() > 30.)
            .collect();
        assert!(!rim.is_empty() && rim.len() < 15);
        assert!(rim.iter().all(|p| p.height < 3.5 && p.radius > p.height));
    }

    #[test]
    fn thrown_earth_flies_out_in_streaks_and_comes_down() {
        let sand = PickupSurface::Ground(ImpactSurface::Sand);
        let streaks = |tick| -> Vec<GasBody> {
            draw(&[blast(0., 0)], tick, sand, |_, _| 1.).into_iter().filter(|b| b.axis[3] > 0.).collect()
        };
        let reach = |tick| streaks(tick).iter().map(|b| Vec3::from(b.center).truncate().length()).fold(0., f32::max);
        assert!(streaks(6).len() >= 20 && reach(15) > 1.5 * reach(5), "{} streaks, {} then {}", streaks(6).len(), reach(5), reach(15));
        // Three such pieces, end to end, make one streak.
        assert!(streaks(6).iter().all(|b| b.axis[3] > 1.25 * b.radius), "long and thin: {:?}", streaks(6).iter().map(|b| b.axis[3] / b.radius).fold(9., f32::min));
        for tick in 0..60 {
            assert!(streaks(tick).iter().all(|b| b.center[2] - b.axis[2].abs() * b.axis[3] > -0.1));
        }
        assert!(streaks(60).is_empty());
        // A barrage shares one budget.
        let many: Vec<_> = (0..20).map(|i| blast(i as f32 * 60., 0)).collect();
        assert!(draw(&many, 8, sand, |_, _| 1.).iter().filter(|b| b.axis[3] > 0.).count() <= 80);
    }

    #[test]
    fn walls_cut_the_ring_and_old_blasts_leave_nothing() {
        let sand = PickupSurface::Ground(ImpactSurface::Sand);
        let open = draw(&[blast(0., 0)], 10, sand, |_, _| 1.);
        let walled = draw(&[blast(0., 0)], 10, sand, |_, to| f32::from(u8::from(to.x < 0.)));
        assert!(walled.len() < open.len());
        let mut kept = vec![blast(0., 0), blast(90., 100)];
        GroundBlast::forget_old(&mut kept, 140);
        assert_eq!(kept.len(), 1);
        let mut early = vec![blast(0., 141)];
        GroundBlast::forget_old(&mut early, 140);
        assert_eq!(early.len(), 1, "a drawn tick may trail the impact");
        blast(92., 103).remember(&mut kept);
        assert_eq!(kept.len(), 1, "stages of one bomb are one blast");
    }
}
