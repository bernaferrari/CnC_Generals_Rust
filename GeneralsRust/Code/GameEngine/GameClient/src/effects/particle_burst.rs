//! Every explosion, gun blast and hit in the game, as one kind of event.
//!
//! The authored effects describe a tank shell, a car bomb and a burning jet
//! with dozens of unrelated sprites. All of them are fuel or propellant that
//! burns, expands, cools, rises and thins out. So the manager notes each one
//! once, as a place, a direction and a size, and a single set of rules draws
//! it into the shared air. Everything is a function of age: nothing is
//! simulated, no random stream is touched and skipped frames agree.
use super::super::gas_blow::Blow;
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;
use super::field::Taint;
use generals_particles::{EmissionVelocity, EmissionVolume, ParticleSystemInfo};
use glam::Vec2;
use std::f32::consts::TAU;

#[path = "particle_great_blast.rs"]
mod great_blast;
#[path = "particle_napalm.rs"]
mod napalm;

const TICKS_PER_SECOND: f32 = 30.;
/// Ticks until the last soot of the largest burst is gone.
const LONGEST: u32 = 340;
/// Bursts kept at once. The newest win.
const MOST: usize = 48;
/// More than this many at once are drawn with fewer bodies each.
const CROWD: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BurstKind {
    /// Fuel and explosive burning in the open.
    Blast,
    /// Poison thrown out by a small charge.
    Toxic(Taint),
    /// Propellant leaving a barrel or a launch tube.
    Muzzle,
    /// A round striking armour or flesh.
    Hit,
    /// Fuel air bombs and blockbusters.
    Great,
    /// A small atomic shell.
    Atomic,
    /// Vapour burning off where it hangs: a low sheet of flame, no bang.
    Flash,
    /// Jellied fuel that sticks where it lands and goes on burning.
    Napalm,
}

/// One event, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub kind: BurstKind,
    pub at: Vec3,
    /// Where the barrel points. Unused by round bursts.
    pub along: Vec3,
    pub size: f32,
    pub tick: u32,
    /// 0 for high explosive: a crack, grey smoke and a lot of thrown ground.
    /// 1 for burning fuel: slow, bright, rolling and black.
    pub fuel: f32,
}

/// Everything with a tank, a boiler or a store of petrol burns. Shells,
/// bombs and missiles are mostly pressure.
fn fuel(name: &str) -> f32 {
    let name = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["missile", "missle", "carpet", "artillery", "barrage", "howitzer", "firebase", "shell", "mine", "cluster"]) { return 0.25; }
    if has(&["trap", "bombtruck", "suicide", "explosionlarge", "scud"]) { return 0.55; }
    if has(&["structure", "building"]) { return 0.7; }
    1.
}

impl BurstKind {
    /// What an authored emitter depicts. Mods and factions rename theirs but
    /// keep these words.
    pub(crate) fn of(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if has(&["muzzle", "backblast"]) || (name.contains("gattling") && name.contains("lenz")) {
            return Some(Self::Muzzle);
        }
        if name.contains("nukecannonmushroomexplosion") { return Some(Self::Atomic); }
        if (name.contains("napalmexplosion") || name == "blacknapalm") && !has(&["smoke", "sparks"]) { return Some(Self::Napalm); }
        // A mine is a small charge under a thin lid of earth.
        if name == "mineflash" { return Some(Self::Blast); }
        // Invisible carriers that fling burning scraps for a second.
        if name.contains("trailarms") { return None; }
        // These are fields, solids and long events with their own rules.
        if has(&[
            "nuke", "neutron", "emp", "laser", "particle", "moab", "daisy", "aurora", "debris", "spray",
            "field", "puddle", "firestorm", "napalm", "ignition", "structurecollapse", "topple", "seismic",
            "splash", "sonic", "bonus", "mushroom", "exhaust", "avalanche", "jetlenz",
        ]) {
            return None;
        }
        if name.contains("struck") {
            return Some(Self::Hit);
        }
        if !has(&["explosion", "lenzflare", "shockwave", "pillararm", "carpetbombwave"]) {
            return None;
        }
        Some(if has(&["toxi", "anthrax", "bio", "chem"]) {
            Self::Toxic(Taint::of(&name).unwrap_or(Taint::Toxin))
        } else {
            Self::Blast
        })
    }

    fn life(self, size: f32) -> f32 {
        // Large clouds take longer to mix with clean air.
        let slow = (size / 15.).sqrt().clamp(0.5, 1.8);
        match self {
            // A small charge leaves a wisp, not a ball that hangs about.
            Self::Blast => 3.4 * slow * (0.45 + 0.55 * smooth(8., 20., size)),
            Self::Toxic(_) => 5.4 * slow,
            Self::Muzzle if size < SMALL_ARMS => 0.14,
            Self::Muzzle => 1.5 * slow,
            Self::Hit => 1.1 * slow,
            Self::Flash => 2.8,
            Self::Great | Self::Atomic => 7.8,
            Self::Napalm => 11. * (size / 40.).sqrt().clamp(0.35, 1.),
        }
    }
}

/// What set an effect off, Z up. Smoke, fire and dust follow the energy of the
/// weapon, not the size its sprites happened to be drawn at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Charge {
    pub kind: ChargeKind,
    pub at: Vec3,
    pub tick: u32,
    pub damage: f32,
    /// Radius the damage reaches.
    pub reach: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChargeKind {
    /// Propellant leaving a gun barrel.
    Gun,
    /// A rocket motor lighting. Most of its gas is spent along the way.
    Rocket,
    Blast,
    /// Gas or fumes that caught fire in the open.
    Vapour,
}

impl Charge {
    /// Clouds grow with the cube root of what feeds them: eight times the
    /// damage is twice the size. Big weapons impress, small ones stay clear.
    fn size(&self) -> f32 {
        let root = self.damage.max(1.).cbrt();
        match self.kind {
            ChargeKind::Gun => (3.8 * root).clamp(5., 34.),
            ChargeKind::Rocket => (1.9 * root).clamp(5., 18.),
            ChargeKind::Blast => (2.6 * root + 0.33 * self.reach).clamp(4., 56.),
            // It reaches as far as the gas did, and meets the next sheet.
            ChargeKind::Vapour => (5. * root + 0.6 * self.reach).clamp(16., 44.),
        }
    }

    fn feeds(&self, burst: &Burst) -> bool {
        let muzzle = burst.kind == BurstKind::Muzzle;
        // Machine guns stay a flash without a cloud.
        muzzle == matches!(self.kind, ChargeKind::Gun | ChargeKind::Rocket) && !(muzzle && burst.size < SMALL_ARMS)
            && matches!(burst.kind, BurstKind::Muzzle | BurstKind::Blast | BurstKind::Toxic(_) | BurstKind::Napalm)
            && self.tick.abs_diff(burst.tick) <= 3
            && self.at.distance_squared(burst.at) < 26. * 26.
    }
}

/// Authored parts of the great bombs. The cloud stands in for all of them.
fn great_part(name: &str) -> bool {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    has(&["moab", "daisy", "aurorabomb", "auroradust", "nukecannon"])
        && !has(&["gas", "muzzle", "contamination", "transition", "exhaust"])
}

/// Authored parts of a fuel bomb, all drawn as one.
fn napalm_part(name: &str) -> bool {
    ["napalmexplosion", "blacknapalm", "napalmfire", "firestormmainembersupgraded"].iter().any(|w| name.contains(w))
}

pub(super) fn weigh(bursts: &mut Vec<Burst>, charges: &[Charge]) {
    let atomic: Vec<_> = bursts.iter().filter(|b| matches!(b.kind, BurstKind::Atomic | BurstKind::Napalm)).copied().collect();
    let mut great: Vec<Burst> = Vec::new();
    for charge in charges.iter().filter(|c| c.kind == ChargeKind::Blast && c.damage >= 800. && c.reach >= 60.) {
        // Stages of one bomb are one cloud, and a warhead has its own.
        if atomic.iter().chain(&great).any(|b| {
            charge.tick.abs_diff(b.tick) <= 8 && charge.at.distance_squared(b.at) < charge.reach * charge.reach
        }) { continue; }
        great.push(Burst {
            kind: BurstKind::Great, at: charge.at, along: Vec3::Z, tick: charge.tick, fuel: 0.8,
            size: (2.6 * charge.damage.cbrt() + 0.33 * charge.reach).clamp(48., 92.),
        });
    }
    if !great.is_empty() || !atomic.is_empty() {
        bursts.retain(|b| b.kind != BurstKind::Blast || !great.iter().chain(&atomic).any(|g| {
            g.tick.abs_diff(b.tick) <= 3 && g.at.distance_squared(b.at) < g.size * g.size
        }));
        bursts.extend(great);
    }
    for burst in bursts {
        let near = charges.iter().filter(|c| c.feeds(burst))
            .min_by(|a, b| a.at.distance_squared(burst.at).total_cmp(&b.at.distance_squared(burst.at)));
        if let Some(charge) = near {
            if charge.kind == ChargeKind::Vapour && burst.kind == BurstKind::Blast { burst.kind = BurstKind::Flash; }
            // Napalm spreads far for the little pressure it makes.
            burst.size = if burst.kind == BurstKind::Napalm { (1.6 * charge.size()).max(burst.size) } else { charge.size() };
        }
    }
}

/// A damaged machine or a fire in rubble, and what it gave off lately, Z up.
/// Once it stops, no new smoke starts. What is in the air climbs away, so the
/// column clears from the bottom up.
#[derive(Clone, Debug, PartialEq)]
pub struct SmokingHull {
    /// Hull radius.
    pub size: f32,
    /// 0 for an engine deck, 1 for a fire deep in rubble: slow, tall and wide.
    pub column: f32,
    pub seed: u32,
    /// Where it was (the top of the engine deck), how badly it burned and the
    /// tick, oldest first. 0 is out, 1 is about to die.
    past: Vec<(Vec3, f32, f32)>,
}

impl SmokingHull {
    pub fn new(size: f32, column: f32, seed: u32) -> Self { Self { size, column, seed, past: Vec::new() } }

    /// Seconds a puff stays in the air. The same for all of them, or a fire
    /// that weakens would drag the smoke above it along.
    fn life(&self) -> f32 { 2.5 * (1. + 1.9 * self.column) }

    /// It burns this badly at this tick.
    pub fn feed(&mut self, at: Vec3, loss: f32, tick: u32) {
        let now = tick as f32;
        // A few points a second are enough to follow it.
        while self.past.last().is_some_and(|p| p.2 >= now) { self.past.pop(); }
        let near = match self.past[..] {
            [.., before, last] => before.1 > 0. && last.1 > 0. && loss > 0. && last.2 - before.2 < 6.,
            _ => false,
        };
        if near { self.past.pop(); }
        self.past.push((at, loss, now));
        let old = now - self.life() * TICKS_PER_SECOND;
        let done = self.past.iter().skip(1).take_while(|p| p.2 < old).count();
        self.past.drain(..done);
    }

    /// It went out, or can no longer be seen.
    pub fn rest(&mut self, tick: u32) {
        if let Some(&(at, loss, last)) = self.past.last() && loss > 0. {
            self.past.push((at, 0., last.max(tick as f32)));
        }
    }

    /// The last of its smoke is gone.
    pub fn spent(&self, tick: u32) -> bool {
        self.past.last().is_none_or(|p| p.2 > tick as f32 + 1. || p.1 <= 0. && tick as f32 - p.2 > self.life() * TICKS_PER_SECOND)
    }

    /// Where a puff began and how thick, if it burned at that time.
    fn born(&self, tick: f32) -> Option<(Vec3, f32)> {
        let i = self.past.partition_point(|p| p.2 < tick);
        let Some(&after) = self.past.get(i) else { return self.past.last().filter(|p| p.1 > 0.).map(|p| (p.0, p.1)) };
        let before = *self.past.get(i.checked_sub(1)?)?;
        let k = (tick - before.2) / (after.2 - before.2).max(1e-3);
        (before.1 > 0. && after.1 > 0.).then(|| (before.0.lerp(after.0, k), before.1 + (after.1 - before.1) * k))
    }
}

/// Smoke thickens and darkens with damage, so a hull shows its own health. Each
/// puff keeps its birthplace and the strength it was born with: a moving hull
/// trails a plume, a parked one stands under a column.
pub(super) fn hulls(gas: &mut GasFrame, hulls: &[SmokingHull], tick: u32, lag: f32, wind: Vec2) {
    let wind = wind.clamp_length_max(12.).extend(0.);
    let now = tick as f32 - lag;
    let mut put = Puffs(gas);
    for hull in hulls {
        let life = hull.life();
        let puffs = 6 + (4. * hull.column) as u32;
        let clock = now / TICKS_PER_SECOND / life + (hull.seed % 97) as f32 / 97.;
        for i in 0..puffs {
            let turn = clock + i as f32 / puffs as f32;
            let u = turn.fract();
            let t = u * life;
            let Some((at, loss)) = hull.born(now - t * TICKS_PER_SECOND) else { continue };
            let mut h = hull.seed ^ (turn.floor() as u32).wrapping_mul(0x9e37_79b9) ^ i.wrapping_mul(0x85eb_ca6b);
            h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
            let r = |s: u32| ((h >> s) & 0xFF) as f32 / 255.;
            let radius = hull.size * (0.14 + 0.10 * loss) * (0.8 + 0.5 * r(4)) * (1. + 2.4 * u) * (1. + 0.7 * hull.column);
            let drift = Vec3::new(r(12) - 0.5, r(20) - 0.5, 0.) * hull.size * (0.2 + 0.5 * u);
            let rise = Vec3::Z * ((6.5 + 4. * loss) * settle(t, 1.6) * 1.6 + hull.column * 7.5 * t);
            let thick = (0.35 + 2.6 * loss + (2.4 + 4. * loss) * hull.column) * smooth(0., 0.12, u) * (1. - u).powf(1.4 - 0.3 * hull.column);
            // Burning oil is black. Steam and dust are pale.
            let tint = Vec3::splat(0.55 - 0.45 * loss.sqrt() + (0.12 + 0.16 * hull.column) * u);
            let glow = if loss > 0.6 { (loss - 0.6) * 2. * (-t / 0.14).exp() } else { 0. };
            let first = put.0.bodies.len();
            put.ball(at + wind * (0.8 * t) + drift + rise, radius, radius, thick, tint, 0.3 + (0.5 - 0.2 * hull.column) * u, glow);
            put.0.aged(first, t);
        }
    }
}

/// True for sprites that only exist to show a burst, including the smoke its
/// flying sparks used to drag along.
pub(super) fn replaces(system: &ParticleSystem) -> bool {
    let name = system.template().name();
    // Smoke of a warhead outlives the spark that dragged it.
    let low = name.to_ascii_lowercase();
    if (low.contains("smoke") || low.contains("trail")) && ["scudmissle", "bombtruck", "anthraxbomb", "toxicexplosion"].iter().any(|w| low.contains(w)) { return true; }
    if napalm_part(&low) || sky_beam::Node::owns(&low) || zone::replaces(&low) || spout::replaces(&low) { return true; }
    // Dust of a falling building is worked out from its fall.
    if low.starts_with("structurecollapse") && low.ends_with("shockwave") { return true; }
    // These start at the middle of the floor plan and swell through the walls
    // as one pale ball. The torn wall already sheds its own dust.
    if low == "structuredamagedsmoke" || low.starts_with("structuretransition") { return true; }
    if low == "largestructureexplosionshockwave" { return true; }
    // The engines of a gunship draw their own flame.
    if matches!(low.as_str(), "spectreafterburnertrail" | "spectreengineflare") { return true; }
    if system.is_system_forever() { return false; }
    // Hulls burn as long as their fuel lasts, wherever they come to rest.
    if name.eq_ignore_ascii_case("TankFire") || name.eq_ignore_ascii_case("BuggyFire") { return true; }
    // A falling tree sheds real leaves (terrain::grove) instead.
    name.eq_ignore_ascii_case("TreeBounceDust") || BurstKind::of(name).is_some() || great_part(&name.to_ascii_lowercase()) || system.is_burst_part() && {
        let name = name.to_ascii_lowercase();
        ["bombtruck", "scudmissle"].iter().any(|w| name.contains(w))
    }
}

/// Below this a muzzle flash is a rifle or machine gun: a flash and no cloud.
const SMALL_ARMS: f32 = 5.;

/// Radius an authored emitter covers while it is still burning.
fn authored_size(name: &str, info: &ParticleSystemInfo) -> f32 {
    let ticks = info.lifetime.max.clamp(1., 12.);
    let (rate, keep) = (info.size_rate.max, info.size_rate_damping.max);
    let grown = if keep < 0.999 { rate * (1. - keep.powf(ticks)) / (1. - keep) } else { rate * ticks };
    let reach = info.start_size.max + grown.max(0.);
    let name = name.to_ascii_lowercase();
    if name.starts_with("structuretransition") {
        // Damage going from bad to worse is a flash behind the windows. It must
        // not outdo the bomb that caused it.
        (0.22 * reach).min(17.)
    } else if name.contains("wave") || name.contains("ring") {
        0.
    } else if name.contains("lenz") || name.contains("flare") {
        // A glare is drawn far larger than what glares.
        0.19 * reach
    } else if name.contains("backblast") {
        // Authored as sprites that swell for a second. The gas itself is a
        // short jet that must not hide the crew.
        (0.5 * reach).min(7.)
    } else {
        let spread = match info.emission_volume {
            EmissionVolume::Cylinder { radius, .. } | EmissionVolume::Sphere { radius } => radius,
            _ => 0.,
        };
        0.5 * (reach + spread)
    }
}

impl Burst {
    /// What one starting emitter adds, if it is part of a burst at all.
    pub(crate) fn from_system(system: &ParticleSystem, tick: u32) -> Option<Self> {
        let name = system.template().name();
        let kind = BurstKind::of(name)?;
        if system.is_system_forever() || system.is_burst_part() {
            return None;
        }
        let frame = system.world_rotation();
        let forward = match system.info().emission_velocity {
            EmissionVelocity::Ortho { ref x, .. } if x.min + x.max < 0. => -1.,
            _ => 1.,
        };
        let burst = Self {
            kind,
            at: system.position(),
            along: (frame.x_axis * forward).try_normalize().unwrap_or(Vec3::X),
            fuel: fuel(name),
            size: if kind == BurstKind::Atomic { 60. } else { authored_size(name, system.info()).min(56.) },
            tick,
        };
        (burst.at.is_finite() && burst.along.is_finite()).then_some(burst)
    }

    /// One effect starts several emitters at once. They are one event.
    pub(crate) fn remember(self, bursts: &mut Vec<Self>) {
        bursts.retain(|b| self.tick.saturating_sub(b.tick) < LONGEST && b.tick <= self.tick + 30);
        let near = 4. + 0.5 * self.size;
        if let Some(same) = bursts.iter_mut().rev().find(|b| {
            b.kind == self.kind && self.tick.abs_diff(b.tick) <= 2 && b.at.distance_squared(self.at) < near * near
        }) {
            if self.size > same.size {
                same.size = self.size;
                same.along = self.along;
                same.fuel = self.fuel;
            }
            return;
        }
        if bursts.len() >= MOST {
            // Rifle flashes go first, then whatever is oldest.
            let old = bursts.iter().position(|b| b.kind == BurstKind::Muzzle && b.size < SMALL_ARMS).unwrap_or(0);
            bursts.remove(old);
        }
        bursts.push(self);
    }

    /// How it shoves the smoke of everything else. Guns and hits are too small.
    fn blow(&self, t: f32, life: f32, pickup: &impl Fn(Vec3) -> (f32, PickupSurface)) -> Option<Blow> {
        let (room, draw) = match self.kind {
            BurstKind::Blast if self.size >= 9. => (1.15, 0.),
            BurstKind::Toxic(_) if self.size >= 9. => (0.6, 0.),
            BurstKind::Great => (1.0, 0.7),
            BurstKind::Atomic => (1.0, 0.9),
            _ => return None,
        };
        let at = self.at.with_z(pickup(self.at).0);
        // Air settles back once the cloud that took its place is gone.
        let left = 1. - smooth(0.55, 1., t / life);
        Some(Blow { at, age: t, room: room * self.size * left, speed: 240., draw: draw * left, head: at + Vec3::Z * (1.3 * self.size) })
    }

    fn age(&self, tick: u32, lag: f32) -> f32 {
        (tick as f32 - self.tick as f32 - lag) / TICKS_PER_SECOND
    }

    /// Fixed scatter in 0..1 for one part of this burst.
    fn chance(&self, part: usize, lane: u32) -> f32 {
        let mut h = self.at.x.to_bits() ^ self.at.y.to_bits().rotate_left(13)
            ^ (part as u32).wrapping_mul(0x9e37_79b9) ^ lane.wrapping_mul(0x85eb_ca6b) ^ self.tick;
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    }
}

/// How much of the distance has been covered when drag stops something.
fn settle(t: f32, time: f32) -> f32 {
    1. - (-t / time).exp()
}

struct Puffs<'a>(&'a mut GasFrame);

impl Puffs<'_> {
    #[allow(clippy::too_many_arguments)]
    fn ball(&mut self, at: Vec3, radius: f32, height: f32, tau: f32, tint: Vec3, torn: f32, heat: f32) {
        if tau > 0.03 {
            self.0.bodies.push(GasBody {
                density: tau / (radius + height),
                tint: tint.to_array(),
                torn: if torn > 1. { torn.min(2.) } else { torn.min(0.92) },
                carry: 0.45,
                heat: heat.clamp(0., 1.),
                ..GasBody::ball(at, radius, height)
            });
        }
    }

    fn ring(&mut self, at: Vec3, reach: f32, radius: f32, height: f32, tau: f32, tint: Vec3) {
        let first = self.0.bodies.len();
        self.ball(at, radius, height, tau, tint, 0.62, 0.);
        if let Some(body) = self.0.bodies.get_mut(first) { body.ring = reach; }
    }
}

pub(super) fn add(
    gas: &mut GasFrame,
    bursts: &[Burst],
    tick: u32,
    lag: f32,
    wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    let live = bursts.iter().filter(|b| b.size >= SMALL_ARMS && b.age(tick, lag) < 1.).count();
    let crowded = live > CROWD;
    let wind = wind.clamp_length_max(12.).extend(0.);
    for burst in bursts {
        let t = burst.age(tick, lag);
        let life = burst.kind.life(burst.size);
        if !(0. ..life).contains(&t) || burst.size < 0.8 { continue; }
        if let Some(blow) = burst.blow(t, life, pickup) { gas.blows.push(blow); }
        let first = gas.bodies.len();
        let mut put = Puffs(gas);
        match burst.kind {
            BurstKind::Flash => flash(burst, t, life, wind, pickup, &mut put),
            BurstKind::Muzzle => muzzle(burst, t, life, wind, pickup, &mut put),
            BurstKind::Hit => {
                let size = (0.42 * burst.size).max(2.);
                let grown = size * (0.55 + 0.9 * settle(t, 0.22));
                put.ball(
                    burst.at + wind * (0.6 * t) + Vec3::Z * (size * (0.3 + 1.5 * settle(t, 0.8))),
                    grown, grown, 2.3 * (1. - t / life).powi(2), Vec3::splat(0.36), 0.35 + 0.5 * t / life,
                    1.1 * (-t / 0.07).exp(),
                );
            }
            BurstKind::Great | BurstKind::Atomic => {
                great_blast::add(burst, burst.kind == BurstKind::Atomic, t, life, wind, pickup, transmission, &mut put)
            }
            BurstKind::Toxic(taint) => toxic(burst, taint, t, life, wind, pickup, transmission, &mut put),
            BurstKind::Napalm => napalm::add(burst, t, life, wind, crowded, pickup, transmission, &mut put),
            BurstKind::Blast => {
                fireball(burst, t, life, wind, crowded, pickup, transmission, &mut put);
                // Fuel cooks off a second time, a little to the side.
                let late = 0.22 + 0.30 * burst.chance(0, 31);
                if burst.fuel > 0.8 && burst.size > 13. && !crowded && t > late {
                    let way = Vec2::from_angle(TAU * burst.chance(0, 32)).extend(0.25);
                    let second = Burst { at: burst.at + way * (0.55 * burst.size), size: 0.58 * burst.size, tick: burst.tick + 1, ..*burst };
                    let life = second.kind.life(second.size);
                    if t - late < life { fireball(&second, t - late, life, wind, true, pickup, transmission, &mut put); }
                }
            }
        }
        gas.aged(first, t);
    }
}

/// A gun fires a jet ahead of the barrel. The gas slows at once, turns to
/// pale smoke and drifts off. Large calibres vent to both sides, and the
/// shock under the barrel lifts whatever is lying on the ground.
fn muzzle(
    burst: &Burst, t: f32, life: f32, wind: Vec3,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    put: &mut Puffs<'_>,
) {
    let size = burst.size;
    let flash = |time: f32| 1.25 * (-t / time).exp() - 0.13;
    if size < SMALL_ARMS {
        let long = size * 0.62;
        put.ball(burst.at + burst.along * long, long, long * 0.8, 5. * (1. - t / life), Vec3::splat(0.4), 0.2, 1.);
        return;
    }
    let reach = 1.7 * size;
    let fade = (1. - t / life).powi(2);
    let smoke = Vec3::new(0.62, 0.60, 0.57);
    let drift = wind * (0.8 * t) + Vec3::Z * (0.25 * size * settle(t, 0.9));
    // A chain of overlapping puffs makes the cone. It is already half way
    // out on the first frame: propellant leaves faster than any picture.
    for i in 0..7 {
        let far = i as f32 / 6.;
        let out = reach * far * settle(t + 0.03, 0.045) - 0.32 * size;
        let cone = 0.13 + 0.20 * far * (1.7 - far);
        let grown = size * (cone + (0.22 + 0.24 * far) * settle(t, 0.38));
        put.ball(
            burst.at + burst.along * out + drift, grown, grown * 0.92,
            (2.0 + 4.5 * (-t / 0.10).exp()) * (1. - 0.35 * far) * fade, smoke,
            0.18 + 0.7 * t / life, flash(0.065 - 0.02 * far),
        );
    }
    let side = burst.along.cross(Vec3::Z).normalize_or_zero();
    if size >= 9. {
        for way in [-1., 1.] {
            let out = (side * way * 0.8 - burst.along * 0.18) * (0.62 * size * settle(t, 0.05));
            let grown = size * (0.12 + 0.20 * settle(t, 0.4));
            put.ball(burst.at + out + drift, grown, grown, 1.9 * fade, smoke, 0.4 + 0.5 * t / life, flash(0.05));
        }
    }
    let under = burst.at + burst.along * (0.5 * reach);
    let (floor, surface) = pickup(under);
    let height = under.z - floor;
    let near = 1. - smooth(0.9 * size, 2.2 * size, height);
    if near > 0.05 {
        let ground = super::nuclear::Ground::of(surface);
        // One flat rolling ring, pushed out by the shock.
        let grown = size * (0.24 + 0.30 * settle(t, 0.5));
        put.ring(
            under.with_z(floor + grown * 0.25) + wind * (0.5 * t), size * (0.25 + 0.95 * settle(t, 0.20)),
            grown, grown * 0.45, 1.7 * near * ground.ring.min(1.4) * fade * smooth(0., 0.08, t), ground.tint,
        );
    }
}

/// Poison is heavier than air. The can splits with a dull thump, a boil of
/// vapour climbs out, topples the way the missile was going and comes down.
/// Then it runs: a thick roll that turns over itself as it spreads, with
/// tongues that find low ground, bend round walls and get ahead of the rest.
#[allow(clippy::too_many_arguments)]
fn toxic(
    burst: &Burst, taint: Taint, t: f32, life: f32, wind: Vec3,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
    put: &mut Puffs<'_>,
) {
    let size = burst.size.max(5.);
    let foot = burst.at.with_z(pickup(burst.at).0);
    let age = t / life;
    let (dense, thin) = taint.colors();
    let fade = (1. - smooth(0.45, 1., age)) * (1. - 0.3 * age);
    let ahead = Vec2::from_angle(TAU * burst.chance(0, 40));
    // A short, dirty flash as the can splits.
    let flash = size * 0.22 * (0.5 + settle(t, 0.05));
    put.ball(foot + Vec3::Z * flash, flash, flash * 0.8, 4. * (1. - smooth(0.1, 0.5, t)), Vec3::splat(0.2), 0.3, 1.1 * (-t / 0.07).exp());
    // The boil. Each head has its own height and falls when it is spent.
    let gone = 1. - smooth(0.7, 1.9, t);
    if gone > 0. {
        for i in 0..6 {
            let r = |lane| burst.chance(i, lane);
            let top = size * (0.26 + 0.52 * r(4));
            let hang = 0.35 + 0.25 * r(5);
            let up = top * settle(t, 0.20) * (1. - smooth(hang, hang + 1.5, t));
            let grown = size * (0.15 + 0.12 * r(2)) * (1. + 1.1 * settle(t, 0.7));
            let out = (ahead * (0.25 + 0.5 * r(3)) + Vec2::from_angle(TAU * r(1)) * 0.35) * (size * settle(t, 0.75));
            put.ball(
                (foot + out.extend(0.)).with_z(foot.z + up + grown * 0.5), grown * (1. + 0.4 * smooth(hang, 2., t)), grown,
                3.4 * gone * smooth(0., 0.06, t), dense.lerp(thin, 0.25 + 0.45 * r(6)), 0.18 + 0.42 * t, 0.,
            );
        }
    }
    // The roll: one body of gas turning over itself, never a ring of balls.
    let reach = size * (0.16 + 0.78 * settle(t, 1.25));
    let grow = smooth(0.10, 0.8, t);
    let deep = size * (0.15 + 0.11 * settle(t, 1.6));
    let first = put.0.bodies.len();
    put.ball(foot + Vec3::Z * deep * 0.55 + (ahead * 0.12 * reach).extend(0.) + wind * (0.35 * t), deep * 1.5, deep, 2.6 * grow * fade, dense.lerp(thin, 0.25), 0.42 + 0.5 * age, 0.);
    if let Some(body) = put.0.bodies.get_mut(first) {
        body.ring = reach * 0.62;
        body.roll = -1.1 * settle(t, 1.8);
        body.carry = 0.1;
    }
    put.ball(foot + Vec3::Z * deep * 0.4 + wind * (0.35 * t), reach * 0.8, deep * 0.9, 1.9 * grow * fade, dense, 0.5 + 0.4 * age, 0.);
    for i in 0..7 {
        let r = |lane| burst.chance(i, lane);
        // More of them go the way it was thrown.
        let turn = ahead.to_angle() + TAU * (r(16) - 0.5) * (0.35 + 0.65 * r(17));
        let far = reach * (0.55 + 0.75 * r(7) * settle(t, 1.8));
        let mut at = foot + Vec2::from_angle(turn).extend(0.) * far + wind * (0.55 * t * age.sqrt());
        let clear = transmission(foot, at);
        at = foot.lerp(at, 0.35 + 0.65 * clear);
        // Low ground collects more of it.
        let level = pickup(at).0;
        let pool = ((foot.z - level) / size).clamp(-0.6, 0.8);
        let wide = size * (0.14 + 0.30 * r(8)) * (0.6 + 0.6 * settle(t, 1.7));
        let high = wide * (0.42 + 0.22 * r(9) + 0.2 * (1. - clear));
        put.ball(
            at.with_z(level + high * 0.45), wide, high, 2.4 * grow * fade * (1. + pool),
            dense.lerp(thin, (0.15 + 0.5 * r(10) + 0.3 * age).min(1.)), 0.45 + 0.45 * age, 0.,
        );
    }
}

/// Burning vapour. Flame runs through what is left of the cloud in tongues,
/// low over the ground, and leaves a little brown haze.
fn flash(burst: &Burst, t: f32, life: f32, wind: Vec3, pickup: &impl Fn(Vec3) -> (f32, PickupSurface), put: &mut Puffs<'_>) {
    let size = burst.size;
    let from = Vec2::from_angle(TAU * burst.chance(0, 50));
    for i in 0..9 {
        let r = |lane| burst.chance(i, lane);
        // It starts on one side and runs across.
        let at = Vec2::from_angle(TAU * r(51)) * (size * 1.15 * r(52).sqrt());
        let late = 0.38 * (0.5 + 0.5 * at.dot(from) / (1.15 * size)) + 0.08 * r(53);
        let t = t - late;
        if t <= 0. { continue; }
        let gone = smooth(0.35, 1., t / (life - 0.4));
        let wide = size * (0.26 + 0.26 * r(54)) * (0.4 + 0.75 * settle(t, 0.16));
        let high = wide * (0.42 + 0.5 * r(55) * r(55)) * (1. + 0.5 * t);
        let mut spot = burst.at + at.extend(0.) + wind * (0.6 * t);
        spot.z = pickup(spot).0 + high * (0.6 + 0.9 * t);
        put.ball(
            spot, wide, high, 2.3 * smooth(0., 0.07, t) * (1. - gone),
            Vec3::new(0.30, 0.27, 0.18), 0.5 + 0.35 * settle(t, 0.5), 0.92 * (-t / (0.20 + 0.16 * r(56))).exp(),
        );
    }
}

/// An explosion in the open. Fuel swells, rolls over itself and climbs as
/// black soot. High explosive is a white crack inside a grey cloud that takes
/// the colour of whatever ground it dug up. Neither is ever even: a charge
/// leans the way it was thrown and one side always goes first.
#[allow(clippy::too_many_arguments)]
fn fireball(
    burst: &Burst, t: f32, life: f32, wind: Vec3, crowded: bool,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
    put: &mut Puffs<'_>,
) {
    let size = burst.size.max(4.);
    let fuel = burst.fuel.clamp(0., 1.);
    let slow = (size / 15.).sqrt().clamp(0.6, 1.8) * (0.62 + 0.48 * fuel);
    let (floor, surface) = pickup(burst.at);
    let origin = burst.at.with_z(burst.at.z.max(floor + 0.32 * size));
    let soil = super::nuclear::Ground::of(surface).tint;
    let age = t / life;
    let swell = 0.42 + 0.58 * settle(t, 0.09 * slow);
    let lean = Vec2::from_angle(TAU * burst.chance(0, 41)).extend(0.) * (0.55 * size * burst.chance(0, 42));
    let climb = size * (0.85 + 0.95 * fuel) * settle(t, 1.3 * slow);
    let rise = Vec3::Z * climb + lean * settle(t, 1.6 * slow) + wind * (0.9 * t * age.sqrt());
    // Soot greys as clean air mixes in. A shell in the air has no soil in it.
    let dug = (1. - fuel) * (1. - smooth(0.6 * size, 1.4 * size, burst.at.z - floor));
    let soot = Vec3::splat(0.26 - 0.15 * fuel).lerp(soil * 0.62, 0.55 * dug);
    let tint = soot.lerp(soot + Vec3::splat(0.20), smooth(0.2, 0.9, age));
    let slight = 1. - smooth(9., 20., size);
    let fade = (1. - smooth(0.30, 1., age)) * (1. - 0.35 * age) * (1. - 0.4 * slight);
    let hot = |cool: f32| {
        (0.72 + 0.42 * fuel) * (-t / (0.30 * slow * cool)).exp() + (0.02 + 0.10 * fuel) * (-t / (0.9 * slow)).exp()
            + (1. - fuel) * 0.55 * (-t / 0.055).exp()
    };
    let torn = 0.18 + 0.10 * (1. - fuel) + 0.22 * slight;
    let heart = size * 0.60 * swell * (1. + 0.55 * settle(t, 1.2 * slow));
    put.ball(origin + rise, heart, heart * (0.90 + 0.12 * fuel), 5.2 * fade, tint, torn + 0.6 * settle(t, 1.1 * slow), hot(1.));
    let lobes = if crowded { 4 } else { (5. + size / 12.) as usize };
    // Lobes crowd toward one side and differ in size and timing, so no two
    // explosions share an outline and none is a flower.
    let front = TAU * burst.chance(0, 43);
    for i in 0..lobes {
        let side = burst.chance(i, 1) - 0.5;
        let turn = front + TAU * (0.35 * side + 1.6 * side * side * side);
        let up = burst.chance(i, 2);
        let late = 0.10 * slow * burst.chance(i, 8);
        let swell = swell * smooth(-0.05, 0.05, t - late);
        let way = Vec2::from_angle(turn).extend(0.10 + 1.1 * up).normalize();
        let mut out = way * (size * (0.22 + 0.36 * burst.chance(i, 3)) * swell * swell);
        // A wall next to the charge holds the fire on this side of it.
        if size > 14. { out *= transmission(origin, origin + out * 1.7).clamp(0.25, 1.); }
        let grown = size * (0.20 + 0.26 * burst.chance(i, 4).powi(2)) * swell * (1. + 1.6 * settle(t, 1.2 * slow));
        put.ball(
            origin + out + rise * (0.80 + 0.32 * up), grown, grown, 4.4 * fade * (1. - 0.4 * age),
            tint, 0.26 + torn * 0.3 + 0.55 * settle(t, 0.8 * slow), hot(0.45 + 0.7 * up),
        );
    }
}

/// Grains of hot metal: a fan off struck armour, embers out of a fireball.
/// A muzzle only sheds a few unburnt grains.
pub(super) fn sparks(bursts: &[Burst], tick: u32, lag: f32, view: Mat4) -> Vec<ParticleVertex> {
    let (right, up) = (view.row(0).truncate(), view.row(1).truncate());
    let mut out = Vec::new();
    for burst in bursts {
        let t = burst.age(tick, lag);
        let (count, speed, longest) = match burst.kind {
            BurstKind::Hit => (9, 62., 0.42),
            BurstKind::Blast if burst.size >= 7. => ((5. + 0.5 * burst.size) as usize, 15. * burst.size.sqrt() + 40., 0.75),
            BurstKind::Great | BurstKind::Atomic => (70, 22. * burst.size.sqrt(), 1.5),
            BurstKind::Napalm => (40, 16. * burst.size.sqrt(), 1.3),
            BurstKind::Muzzle if burst.size >= 9. => (5, 110., 0.16),
            _ => continue,
        };
        // They show once they have left the flash.
        if !(0.04..longest).contains(&t) { continue; }
        for i in 0..count {
            let life = longest * (0.45 + 0.55 * burst.chance(i, 11));
            if t >= life { continue; }
            let turn = (i as f32 + burst.chance(i, 12)) / count as f32 * TAU;
            let away = Vec2::from_angle(turn).extend(0.25 + 1.3 * burst.chance(i, 13));
            let way = if burst.kind == BurstKind::Muzzle { burst.along + away * 0.22 } else { away }.normalize();
            let v = way * (speed * (0.45 + 0.75 * burst.chance(i, 14)));
            let at = burst.at + v * t - Vec3::Z * (32. * t * t);
            let now = v - Vec3::Z * (64. * t);
            let cool = t / life;
            let screen = Vec2::new(right.dot(now), -up.dot(now));
            let trail = screen.normalize_or_zero() * (screen.length() / 70.).min(0.9);
            out.push(ParticleVertex {
                position: at.into(),
                size: [1.7, 1.7],
                color: Vec3::new(1., 0.93, 0.78).lerp(Vec3::new(1., 0.40, 0.09), cool).extend(1.).to_array(),
                uv_rect: [trail.x, trail.y, t * 9. + 6. * burst.chance(i, 15), 1.7 * (1. - cool).powf(0.7)],
                alpha: 1. - cool * cool,
                billboard: 1.,
                ..Default::default()
            });
        }
    }
    out
}

impl ParticleRenderFrame {
    pub(super) fn push_glow(&mut self, vertices: Vec<ParticleVertex>) {
        if vertices.is_empty() { return; }
        self.particles_rendered += vertices.len();
        self.batches.push(PreparedParticleBatch {
            heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
            shader_type: ParticleShaderType::Additive,
            field: FieldShader::Glow { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: "EXLnzFlar2.tga".into(),
            vertices,
        });
    }

    pub(super) fn push_sparks(&mut self, vertices: Vec<ParticleVertex>) {
        if vertices.is_empty() { return; }
        self.particles_rendered += vertices.len();
        self.batches.push(PreparedParticleBatch {
            heat: None,
            impact: None,
            plume_base: None,
            burst: false, exhaust: None, taint: None,
            emits_heat: false,
            shader_type: ParticleShaderType::Additive,
            field: FieldShader::Spark { motion: 1., density: 1. },
            verify_artwork: false,
            texture_name: "EXSpark01.tga".into(),
            vertices,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::super::gas_volume::GasLight;
    use crate::terrain::scorch_mesh::ImpactSurface;

    fn burst(kind: BurstKind, size: f32, tick: u32) -> Burst {
        Burst { kind, at: Vec3::Z * 12., along: Vec3::X, size, tick, fuel: 1. }
    }

    fn draw(bursts: &[Burst], tick: u32) -> Vec<GasBody> {
        let mut gas = GasFrame::new(GasLight { to_sun: Vec3::Z, time: 0., night: false });
        add(&mut gas, bursts, tick, 0., Vec2::ZERO, &|_| (0., PickupSurface::Ground(ImpactSurface::Sand)), &|_, _| 1.);
        gas.bodies
    }

    #[test]
    fn authored_names_become_one_family() {
        assert_eq!(BurstKind::of("TankMuzzleFlashFlame"), Some(BurstKind::Muzzle));
        assert_eq!(BurstKind::of("GattlingCannonLenzflare"), Some(BurstKind::Muzzle));
        assert_eq!(BurstKind::of("MammothTankExplosionSmoke"), Some(BurstKind::Blast));
        assert_eq!(BurstKind::of("AnthraxGammaBombExplosion"), Some(BurstKind::Toxic(Taint::Gamma)));
        assert_eq!(BurstKind::of("TankStruckSparks"), Some(BurstKind::Hit));
        for own_rules in ["NukeMushroomExplosion", "TankFire", "BuggyNewExplosionDebris2", "DaisyExplosionScatter"] {
            assert_eq!(BurstKind::of(own_rules), None, "{own_rules}");
        }
    }

    #[test]
    fn emitters_of_one_effect_are_one_event() {
        let mut kept = Vec::new();
        burst(BurstKind::Blast, 10., 5).remember(&mut kept);
        burst(BurstKind::Blast, 20., 6).remember(&mut kept);
        assert_eq!((kept.len(), kept[0].size, kept[0].tick), (1, 20., 5));
        burst(BurstKind::Blast, 10., 40).remember(&mut kept);
        assert_eq!(kept.len(), 2, "a later cook-off is its own");
        for tick in 0..200 { burst(BurstKind::Blast, 10., 300 + 3 * tick).remember(&mut kept); }
        assert!(kept.len() <= MOST);
    }

    #[test]
    fn fire_cools_rises_and_clears() {
        let one = [burst(BurstKind::Blast, 20., 0)];
        let hottest = |tick| draw(&one, tick).iter().map(|b| b.heat).fold(0., f32::max);
        let top = |tick| draw(&one, tick).iter().map(|b| b.center[2]).fold(0., f32::max);
        assert!(hottest(1) > 0.9 && hottest(30) < 0.35);
        assert!(top(60) > top(4));
        assert!(draw(&one, 200).is_empty());
    }

    #[test]
    fn a_gun_fires_forward_and_a_rifle_leaves_no_cloud() {
        let gun = draw(&[burst(BurstKind::Muzzle, 14., 0)], 3);
        assert!(gun.iter().any(|b| b.center[0] > 14.) && gun.iter().all(|b| b.center[0] > -14.));
        assert!(gun.iter().any(|b| b.heat == 0. && b.center[2] < 6.), "dust under the barrel");
        assert!(draw(&[burst(BurstKind::Muzzle, 3., 0)], 6).is_empty());
    }

    #[test]
    fn clouds_follow_energy_by_its_cube_root() {
        let charge = |kind, damage| Charge { kind, at: Vec3::ZERO, tick: 10, damage, reach: 0. };
        let gun = |damage| charge(ChargeKind::Gun, damage).size();
        assert!((gun(320.) / gun(40.) - 2.).abs() < 0.01);
        assert!(charge(ChargeKind::Rocket, 40.).size() < gun(40.), "a rocket leaves a short jet");
        let mut bursts = vec![Burst { kind: BurstKind::Muzzle, at: Vec3::X, along: Vec3::X, size: 28., tick: 11, fuel: 1. }];
        weigh(&mut bursts, &[charge(ChargeKind::Blast, 900.), charge(ChargeKind::Rocket, 40.)]);
        assert_eq!(bursts[0].size, charge(ChargeKind::Rocket, 40.).size());
    }

    #[test]
    fn a_fire_that_goes_out_clears_from_the_bottom_up() {
        let mut fire = SmokingHull::new(20., 1., 7);
        for tick in 0..=400 { fire.feed(Vec3::ZERO, 1., tick); }
        let show = |fire: &SmokingHull, tick| {
            let mut gas = GasFrame::new(GasLight { to_sun: Vec3::Z, time: 0., night: false });
            hulls(&mut gas, std::slice::from_ref(fire), tick, 0., Vec2::ZERO);
            gas.bodies.iter().map(|b| (b.center[2], b.density * b.radius)).collect::<Vec<_>>()
        };
        let foot = |smoke: &[(f32, f32)]| smoke.iter().map(|b| b.0).fold(f32::MAX, f32::min);
        let burning = show(&fire, 400);
        // Nothing in the air changes at the moment it goes out.
        fire.rest(400);
        assert_eq!(show(&fire, 400), burning);
        let mut last = (foot(&burning), burning.len());
        for tick in (430..=580).step_by(30) {
            fire.rest(tick);
            assert!(!fire.spent(tick));
            let smoke = show(&fire, tick);
            assert!(foot(&smoke) > last.0 + 3. && smoke.len() <= last.1, "{tick}: {smoke:?}");
            last = (foot(&smoke), smoke.len());
        }
        assert!(show(&fire, 620).is_empty() && fire.spent(620));
    }

    #[test]
    fn a_hull_smokes_thicker_and_darker_as_it_fails() {
        let smoke = |loss| {
            let mut gas = GasFrame::new(GasLight { to_sun: Vec3::Z, time: 0., night: false });
            let mut hull = SmokingHull::new(12., 0., 7);
            for tick in 300..=500 { hull.feed(Vec3::new(tick as f32, 0., 10.), loss, tick); }
            hulls(&mut gas, &[hull], 500, 0., Vec2::ZERO);
            assert!(gas.bodies.iter().all(|b| b.density.is_finite()));
            (gas.bodies.iter().map(|b| b.density).sum::<f32>(), gas.bodies.iter().map(|b| b.tint[0]).fold(0., f32::max))
        };
        let (faint, pale) = smoke(0.1);
        let (thick, dark) = smoke(0.9);
        assert!(thick > 2. * faint && dark < pale);
    }
}
