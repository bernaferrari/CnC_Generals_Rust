//! Poisoned and irradiated ground. The authored effects stack glowing discs on
//! the dirt. Here the emitters only say where the field is and how strong, and
//! one low bank of vapour is drawn there: it clings to the ground, pools in
//! hollows, churns slowly and carries motes that climb out of it.
use super::super::gas_volume::{GasBody, GasFrame, VAPOUR, smooth};
use super::*;
use glam::Vec2;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taint {
    Toxin,
    Anthrax,
    Gamma,
    Radiation,
    /// Fuel a great bomb sprays out before it lights it.
    Fuel,
}

/// Older than any blast that comes near it.
const STANDING: f32 = 1e4;

/// One bank, Z up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Field {
    pub taint: Taint,
    pub at: Vec3,
    pub radius: f32,
    /// Grows without limit as sources stack. The look saturates.
    pub load: f32,
    /// Keeps the folds of one bank in place while it moves or grows.
    pub seed: u32,
}

impl Taint {
    pub(super) fn of(name: &str) -> Option<Self> {
        Self::from_lowercase(&name.to_ascii_lowercase())
    }

    fn from_lowercase(name: &str) -> Option<Self> {
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if has(&["radiation", "nuke"]) { return Some(Self::Radiation); }
        if name.contains("gamma") { return Some(Self::Gamma); }
        if has(&["anthrax", "upgraded"]) { return Some(Self::Anthrax); }
        has(&["poison", "toxi", "bio", "chem", "scudmissle"]).then_some(Self::Toxin)
    }

    /// Thick and thinned-out colour of the vapour.
    pub(super) fn colors(self) -> (Vec3, Vec3) {
        let c = |a: [f32; 3], b: [f32; 3]| (a.into(), b.into());
        match self {
            Self::Toxin => c([0.45, 0.51, 0.13], [0.78, 0.80, 0.36]),
            Self::Anthrax => c([0.21, 0.25, 0.47], [0.47, 0.52, 0.74]),
            Self::Gamma => c([0.36, 0.20, 0.47], [0.62, 0.45, 0.74]),
            Self::Radiation => c([0.40, 0.42, 0.40], [0.62, 0.68, 0.64]),
            Self::Fuel => c([0.74, 0.70, 0.62], [0.90, 0.88, 0.84]),
        }
    }

    fn mote(self) -> Vec3 {
        match self {
            Self::Toxin => Vec3::new(0.75, 1., 0.18),
            Self::Anthrax => Vec3::new(0.42, 0.55, 1.),
            Self::Gamma => Vec3::new(0.85, 0.35, 1.),
            Self::Radiation => Vec3::new(0.42, 1., 1.05),
            Self::Fuel => Vec3::ZERO,
        }
    }
}

impl Field {
    /// What one emitter still adds, if it marks tainted ground.
    pub(super) fn of(system: &ParticleSystem) -> Option<Self> {
        let name = system.template().name().to_ascii_lowercase();
        if ["moab", "daisy", "aurorabomb"].iter().any(|w| name.contains(w)) && name.contains("gas") { return Self::fuel(system); }
        if !(name.contains("field") || name.contains("contamination") || name.contains("puddlecontinuous")) { return None; }
        let taint = Taint::from_lowercase(&name)?;
        let info = system.info();
        let spread = match info.emission_volume {
            generals_particles::EmissionVolume::Cylinder { radius, .. }
            | generals_particles::EmissionVolume::Sphere { radius } => radius,
            _ => 0.,
        };
        let radius = (spread + info.start_size.max * 0.5).clamp(6., 150.);
        let load = system.particles().iter().map(|p| {
            let u = 1. - p.lifetime_left as f32 / p.lifetime.max(1) as f32;
            smooth(0., 0.3, u) * (1. - smooth(0.6, 1., u)) * p.size * p.size
        }).sum::<f32>() * 3. / (radius * radius);
        let at = system.position();
        at.is_finite().then_some(Self { taint, at, radius, load, seed: seed(at) })
    }

    /// Fuel flies out from the bomb, so the droplets say how far it has come.
    fn fuel(system: &ParticleSystem) -> Option<Self> {
        let at = system.position();
        let (mut far, mut load) = (0f32, 0.);
        for p in system.particles() {
            far = far.max((p.position - at).truncate().length() + 0.5 * p.size);
            load += 0.02;
        }
        let radius = far.clamp(8., 110.);
        at.is_finite().then_some(Self { taint: Taint::Fuel, at, radius, load, seed: seed(at) })
    }

    /// Pulses of one weapon land on the same spot and are one bank.
    pub(super) fn join(self, fields: &mut Vec<Self>) {
        match fields.iter_mut().find(|f| {
            f.taint == self.taint && f.at.distance_squared(self.at) < (0.45 * f.radius.max(self.radius)).powi(2)
        }) {
            Some(same) => {
                // The bank covers both spots, like the stain below it.
                let apart = same.at.distance(self.at);
                let radius = (0.5 * (apart + same.radius + self.radius)).max(same.radius).max(self.radius);
                let way = (self.at - same.at).normalize_or_zero();
                same.at += way * (radius - same.radius).min(apart);
                same.radius = radius;
                same.load += self.load;
            }
            None => fields.push(self),
        }
    }

    fn strength(&self) -> f32 {
        1. - (-1.6 * self.load).exp()
    }

    /// Each puff keeps its random samples for one lifetime, then starts in
    /// a new place. Sampling by cycle keeps repeated draws deterministic.
    fn cycle(&self, i: usize, elapsed: f32, phase: u32) -> (f32, impl Fn(u32) -> f32) {
        let clock = elapsed + self.chance(i, phase);
        let turn = clock.floor() as usize % 512;
        (clock.fract(), move |lane| self.chance(i + 97 * turn, lane))
    }

    fn chance(&self, i: usize, lane: u32) -> f32 {
        let mut h = self.seed ^ (i as u32).wrapping_mul(0x9e37_79b9) ^ lane.wrapping_mul(0x85eb_ca6b);
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32
    }
}

fn seed(at: Vec3) -> u32 { at.x.to_bits() ^ at.y.to_bits().rotate_left(13) }

/// Banks as they hang in the air. The emitters say where poison comes from.
/// When one stops, what it gave off does not go with it: it thins, spreads and
/// leaves on the wind.
#[derive(Clone, Debug, Default)]
pub struct GasBanks {
    list: Vec<Field>,
    /// What the poisoned ground itself gives off, patch by patch, and the
    /// strength each of them is on its way to.
    ground: std::collections::BTreeMap<(bool, i32, i32), (Field, f32)>,
    looked: f32,
    time: f32,
}

/// Ground this wide feeds a bank or two.
const PATCH: f32 = 46.;

impl GasBanks {
    pub fn is_empty(&self) -> bool { self.list.is_empty() && self.ground.is_empty() }

    /// Gas hangs where the ground harms, follows the poison wherever it runs
    /// and goes when it does. `foul` gives places, Z up, their poison and their fallout.
    pub fn rise_from<I: Iterator<Item = (Vec3, f32, f32)>>(&mut self, time: f32, foul: impl FnOnce() -> I) {
        if (0. ..0.2).contains(&(time - self.looked)) { return; }
        self.looked = time;
        let mut patches = std::collections::BTreeMap::<(bool, i32, i32), (Vec3, f32, f32)>::new();
        for (hot, at, dose) in foul().flat_map(|(at, poison, fallout)| [(false, at, poison), (true, at, fallout)]) {
            if dose < 0.05 { continue; }
            let p = (at.truncate() / PATCH).floor();
            let dose = dose.min(1.5);
            let patch = patches.entry((hot, p.x as i32, p.y as i32)).or_default();
            *patch = (patch.0 + at * dose, patch.1 + dose, patch.2 + 1.);
        }
        for (_, goal) in self.ground.values_mut() { *goal = 0.; }
        for (key, (sum, dose, cells)) in patches {
            let at = sum / dose;
            // Few cells are a puddle, a full patch joins its neighbours.
            let radius = PATCH * 0.66 * (cells / 8.).sqrt().clamp(0.4, 1.);
            let goal = 1.6 * smooth(0.04, 0.55, dose / cells);
            // Only a new patch needs to find the emitter that gives it its colour.
            let (field, wanted) = self.ground.entry(key).or_insert_with(|| {
                let taint = if key.0 {
                    Taint::Radiation
                } else {
                    self.list.iter()
                        .find(|f| f.at.distance(at) < f.radius + 20.)
                        .map_or(Taint::Toxin, |f| f.taint)
                };
                let seed = (key.1 as u32).wrapping_mul(0x9e37_79b9) ^ (key.2 as u32).rotate_left(16);
                (Field { taint, at, radius, load: 0., seed }, goal)
            });
            (field.at, field.radius, *wanted) = (field.at.lerp(at, 0.2), field.radius + (radius - field.radius) * 0.2, goal);
        }
    }

    /// Move on to `time` and put the banks in the place of their sources.
    pub(super) fn follow(&mut self, sources: &mut Vec<Field>, time: f32, wind: Vec2) {
        let dt = time - self.time;
        self.time = time;
        // Another match, or a jump in time: nothing to carry over.
        if !(0. ..2.).contains(&dt) { self.list.clear(); self.ground.clear(); }
        let dt = dt.clamp(0., 2.);
        let toward = |rate: f32| 1. - (-dt / rate).exp();
        self.ground.retain(|_, (field, goal)| {
            // Gas that burns is gone at once. Gas that thins takes its time.
            let fall = if *goal < 0.5 * field.load { 1.2 } else { 3.5 };
            field.load += (*goal - field.load) * toward(if *goal > field.load { 1.1 } else { fall });
            field.load > 0.02 || *goal > 0.
        });
        // Only banks already present at frame start can take a source.
        let mut fed = vec![false; self.list.len()];
        sources.retain(|s| {
            // A flame eats sprayed fuel at once.
            if s.taint == Taint::Fuel { return true; }
            // Ground emission supersedes the matching authored effect.
            if self.ground.values().any(|(g, goal)| {
                *goal > 0.2 && (g.taint == Taint::Radiation) == (s.taint == Taint::Radiation)
                    && g.at.distance(s.at) < s.radius
            }) {
                return false;
            }
            let near = self.list[..fed.len()].iter().enumerate()
                .filter(|(i, b)| !fed[*i] && b.taint == s.taint)
                .filter_map(|(i, b)| {
                    let distance = b.at.distance_squared(s.at);
                    (distance.sqrt() < 0.7 * b.radius.max(s.radius)).then_some((i, distance))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            if let Some(i) = near {
                let b = &mut self.list[i];
                fed[i] = true;
                b.at = b.at.lerp(s.at, toward(1.2));
                b.radius += (s.radius - b.radius) * toward(1.2);
                b.load += (s.load - b.load) * toward(if s.load > b.load { 0.5 } else { 2.5 });
            } else {
                self.list.push(Field { load: 0., ..*s });
            }
            false
        });
        let wind = wind.clamp_length_max(12.);
        let mut fed = fed.into_iter();
        self.list.retain_mut(|b| {
            // Newly appended banks already have a source.
            if fed.next().unwrap_or(true) { return true; }
            // More than this only made it look as thick as it could.
            b.load = b.load.min(1.6) * (-dt / 3.).exp();
            b.radius = (b.radius * (1. + 0.05 * dt)).min(170.);
            b.at += (wind * (0.45 * dt)).extend(0.);
            b.load > 0.02 && b.at.is_finite()
        });
        sources.extend(self.list.iter().copied());
        sources.extend(self.ground.values().map(|(field, _)| *field));
    }
}

pub(super) fn add(
    gas: &mut GasFrame, fields: &[Field], time: f32, wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    let smoke = gas.bodies.len();
    let wind = wind.clamp_length_max(10.);
    // Ordinary fields only interact with fallout. Avoid rescanning every
    // field for every bank, especially when there is no radiation.
    let fallout: Vec<_> = fields
        .iter()
        .filter(|f| f.taint == Taint::Radiation)
        .map(|f| (f, f.strength()))
        .collect();
    for field in fields {
        let strength = field.strength();
        if strength < 0.03 { continue; }
        let center = field.at.with_z(pickup(field.at).0);
        let (dense, thin) = field.taint.colors();
        let mut bank = Bank { field, center, strength, dense, thin };
        if field.taint == Taint::Radiation {
            bank.ash(gas, time, wind, pickup);
            continue;
        }

        // Over live fallout poison takes up its ghostly light.
        let hot = fallout
            .iter()
            .map(|&(f, strength)| {
                strength * (1. - smooth(0.6, 1.5, f.at.distance(field.at) / f.radius))
            })
            .fold(0f32, f32::max);
        bank.dense = dense.lerp(Vec3::new(0.10, 0.52, 0.42), 0.8 * hot);
        bank.thin = thin.lerp(Vec3::new(0.42, 0.98, 0.82), 0.8 * hot);
        let film = bank.film(&mut gas.bodies[..smoke]);
        gas.bodies.push(film);
        bank.puffs(gas, time, wind, pickup, transmission);
    }
}

/// One field as it appears this frame, after sampling terrain and nearby fallout.
struct Bank<'a> {
    field: &'a Field,
    center: Vec3,
    strength: f32,
    dense: Vec3,
    thin: Vec3,
}

impl Bank<'_> {
    fn body(&self, at: Vec3, wide: f32, high: f32, depth: f32, pale: f32) -> GasBody {
        GasBody {
            density: depth / (2. * high),
            tint: self.dense.lerp(self.thin, pale).to_array(),
            torn: if self.field.taint == Taint::Radiation { 0.95 } else { VAPOUR },
            age: STANDING,
            ..GasBody::ball(at, wide, high)
        }
    }

    fn ash(&self, gas: &mut GasFrame, time: f32, wind: Vec2, pickup: &impl Fn(Vec3) -> (f32, PickupSurface)) {
        let Self { field, center, .. } = *self;
        // Fallout has settled. Only a breath of fine ash stirs over it.
        for i in 0..2 {
            let life = 9. + 5. * field.chance(i, 2);
            let (u, pick) = field.cycle(i, time / life, 3);
            let show = smooth(0., 0.3, u) * (1. - smooth(0.5, 1., u));
            let at = center
                + (Vec2::from_angle(TAU * pick(4)) * field.radius * 0.6 * pick(5)
                    + wind * (0.16 * u * life))
                    .extend(0.);
            let wide = field.radius * (0.6 + 0.6 * u);
            let high = 5. + 7. * u;
            gas.bodies.push(self.body(
                at.with_z(pickup(at).0 + 0.5 * high), wide, high, 0.30 * self.strength * show, pick(6),
            ));
        }
    }

    fn film(&self, smoke: &mut [GasBody]) -> GasBody {
        let Self { field, center, strength, dense, .. } = *self;
        // A film of it lies everywhere the ground is foul.
        let low = 6. + 0.06 * field.radius;
        let film = self.body(center + Vec3::Z * low * 0.5, field.radius * 1.12, low, 0.45 * strength, 0.55);
        // Soot adrift in it takes on its colour.
        for body in smoke {
            if body.heat > 0.1 || body.tint[0] > 0.3 { continue; }
            let near = 1. - smooth(0.7, 1.5, Vec3::from(body.center).distance(center) / (field.radius + 0.5 * body.radius));
            if near <= 0. { continue; }
            body.tint = Vec3::from(body.tint).lerp(dense, 0.85 * near * strength).to_array();
            body.density *= 1. - 0.5 * near * strength;
        }
        film
    }

    fn puffs(
        &self, gas: &mut GasFrame, time: f32, wind: Vec2,
        pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
        transmission: &impl Fn(Vec3, Vec3) -> f32,
    ) {
        let Self { field, center, strength, .. } = *self;
        // Each puff rises, rolls downwind and sinks before the next cycle.
        let count = (0.0024 * field.radius * field.radius).clamp(1., 15.).round() as usize;
        let each = field.radius * 1.45 / (count as f32).sqrt();
        let heading = TAU * field.chance(0, 1);
        for i in 0..count {
            let life = 7. + 6. * field.chance(i, 2);
            let (u, pick) = field.cycle(i, time / life, 3);
            let show = smooth(0., 0.28, u) * (1. - smooth(0.55, 1., u));
            if show < 0.01 { continue; }
            let out = field.radius * 0.86 * ((i as f32 + pick(4)) / count as f32).sqrt();
            let way = Vec2::from_angle(i as f32 * 2.39996 + heading + 0.9 * (pick(5) - 0.5));
            let roll = (way * 0.35 + Vec2::from_angle(TAU * pick(6)) * 0.45) * each * u
                + wind * (0.10 * u * life);
            let mut at = center + (way * out + roll).extend(0.);
            let clear = transmission(center + Vec3::Z * 4., at + Vec3::Z * 4.);
            at = center.lerp(at, 0.3 + 0.7 * clear);
            let level = pickup(at).0;
            if (level - center.z).abs() > 0.5 * field.radius + 8. { continue; }
            // Vapour is heavy. It leaves rises and collects below them.
            let pool = ((center.z - level) / 14.).clamp(-0.7, 0.7);
            let edge = 1. - 0.45 * smooth(0.45, 1., out / field.radius);
            let wide = each * (0.80 + 0.40 * pick(7)) * (0.75 + 0.55 * u);
            let swell = 0.55 + 0.85 * smooth(0., 0.4, u) * (1. - 0.6 * smooth(0.45, 1., u));
            let high = (7. + 0.60 * each) * (0.55 + 0.85 * pick(8)) * swell * edge * (1. + 0.4 * pool);
            let tau = 1.7 * strength * show * edge * (1. + pool);
            gas.bodies.push(self.body(at.with_z(level + 0.5 * high), wide, high, tau, 0.15 + 0.6 * pick(9)));
            // Warm pockets let go of a wisp that twists upward and is gone.
            if pick(20) > 0.62 || each < 12. { continue; }
            self.wisp(gas, at.with_z(level + 0.6 * high), wind, u, pick);
        }
    }

    fn wisp(&self, gas: &mut GasFrame, origin: Vec3, wind: Vec2, u: f32, pick: impl Fn(u32) -> f32) {
        let up = smooth(0.05, 0.75, u);
        let tall = (22. + 34. * pick(21)) * up;
        let fade = smooth(0.08, 0.3, u) * (1. - smooth(0.5, 0.92, u));
        let mut from = origin;
        let angle = TAU * pick(22);
        let width = 3.5 + 3.5 * pick(23);
        for k in 1..=3 {
            let part = k as f32 / 3.;
            let bend = Vec2::from_angle(3.4 * part + 1.6 * u + angle)
                * (7. * part * up)
                + wind * (0.35 * part * up);
            let to = origin + bend.extend(tall * part);
            let thick = width * (0.8 + 0.7 * part) * (0.7 + 0.6 * u);
            gas.bodies.push(GasBody {
                density: 1.1 * self.strength * fade * (1. - 0.6 * part) / (2. * thick),
                tint: self.thin.to_array(), torn: VAPOUR, age: STANDING, ..GasBody::tube(from, to, thick)
            });
            from = to;
        }
    }
}

/// Specks that lift out of the bank, drift and wink out.
pub(super) fn motes(fields: &[Field], time: f32, wind: Vec2, pickup: &impl Fn(Vec3) -> (f32, PickupSurface)) -> Vec<ParticleVertex> {
    let mut out = Vec::new();
    let wind = wind.clamp_length_max(10.);
    for field in fields {
        let strength = field.strength();
        if strength < 0.1 || field.taint == Taint::Fuel { continue; }
        let color = field.taint.mote();
        for i in 0..(0.0045 * field.radius * field.radius).clamp(2., 34.) as usize {
            let life = 2.4 + 2.2 * field.chance(i, 11);
            let (u, pick) = field.cycle(i, time / life, 12);
            let place = Vec2::from_angle(TAU * pick(13)) * field.radius * 0.9 * pick(14).sqrt();
            let curl = Vec2::new(
                (time * 1.1 + 9. * pick(15)).sin(),
                (time * 0.9 + 9. * pick(16)).cos(),
            ) * 1.6;
            let at = field.at + (place + curl + wind * (0.25 * u * life)).extend(0.);
            let level = pickup(at).0;
            let show = strength * smooth(0., 0.15, u) * (1. - smooth(0.55, 1., u)) * (0.75 + 0.25 * (time * 7. + 20. * pick(17)).sin());
            let size = 1.5 + 1.3 * pick(18);
            out.push(ParticleVertex {
                position: at.with_z(level + 2. + u * (9. + 12. * pick(19))).into(),
                size: [size; 2],
                color: (color * 1.5).extend(1.).to_array(),
                uv_rect: [0.5, 0.5, 0.3, 1.],
                alpha: show,
                billboard: 1.,
                ..Default::default()
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_the_poison() {
        assert_eq!(Taint::of("PoisonFieldLarge"), Some(Taint::Toxin));
        assert_eq!(Taint::of("AnthraxFieldLarge"), Some(Taint::Anthrax));
        assert_eq!(Taint::of("GC_Chem_AnthraxGammaFieldMedium"), Some(Taint::Gamma));
        assert_eq!(Taint::of("NukeCannonContamination"), Some(Taint::Radiation));
        assert_eq!(Taint::of("MineField"), None);
    }

    #[test]
    fn a_bank_outlives_its_source_and_thins_without_a_jump() {
        let source = Field { taint: Taint::Toxin, at: Vec3::ZERO, radius: 50., load: 4., seed: 7 };
        let mut banks = GasBanks::default();
        let mut last = 0.;
        for i in 0..600 {
            let mut now = if i < 180 { vec![source] } else { Vec::new() };
            banks.follow(&mut now, i as f32 / 60., Vec2::X * 4.);
            let show = now.first().map_or(0., Field::strength);
            assert!((show - last).abs() < 0.2, "{i}: {last} to {show}");
            if i == 170 { assert!(show > 0.95); }
            if i == 300 { assert!(show > 0.4 && now[0].at.x > 1.); }
            last = show;
        }
        for i in 600..1200 { banks.follow(&mut Vec::new(), i as f32 / 60., Vec2::ZERO); }
        assert!(banks.is_empty());
    }

    #[test]
    fn each_puff_holds_its_samples_until_the_next_cycle() {
        let field = Field {
            taint: Taint::Toxin,
            at: Vec3::ZERO,
            radius: 10.,
            load: 0.5,
            seed: 7,
        };
        for phase in [3, 12] {
            let start = 1.25 - field.chance(2, phase);
            let (age, pick) = field.cycle(2, start, phase);
            assert!((age - 0.25).abs() < 1e-5);
            assert_eq!(pick(4), field.cycle(2, start + 0.5, phase).1(4));
            assert_ne!(pick(4), field.cycle(2, start + 1., phase).1(4));
            assert_eq!(pick(4), field.cycle(2, start + 512., phase).1(4));
        }
    }

    #[test]
    fn each_source_feeds_only_one_bank_and_new_banks_start_empty() {
        let first = Field { taint: Taint::Toxin, at: Vec3::ZERO, radius: 50., load: 1., seed: 1 };
        let second = Field { at: Vec3::X * 2., seed: 2, ..first };
        let mut banks = GasBanks::default();
        let mut sources = vec![first, second];
        banks.follow(&mut sources, 0., Vec2::ZERO);
        assert_eq!(sources.len(), 2);
        assert!(sources.iter().all(|bank| bank.load == 0.));

        // Reversing source order must still match each bank to its nearest source.
        sources = vec![second, first, Field { at: Vec3::X, seed: 3, ..first }];
        banks.follow(&mut sources, 0.5, Vec2::ZERO);
        assert_eq!(sources.len(), 3);
        assert_eq!((sources[0].at, sources[1].at), (first.at, second.at));
        assert!(sources[0].load > 0. && sources[1].load > 0.);
        assert_eq!(sources[2].load, 0.);
    }

    #[test]
    fn overlapping_fields_only_tint_smoke_present_before_the_first_bank() {
        let field = Field { taint: Taint::Anthrax, at: Vec3::ZERO, radius: 50., load: 1., seed: 7 };
        let ash = Field { taint: Taint::Radiation, ..field };
        let render = |fields: &[Field]| {
            let mut gas = GasFrame::new(GasLight { to_sun: Vec3::Z, night: false, time: 2. });
            gas.bodies.push(GasBody { density: 1., ..GasBody::ball(Vec3::ZERO, 4., 4.) });
            add(&mut gas, fields, 2., Vec2::X, &|_| (0., PickupSurface::Water), &|_, _| 1.);
            gas.bodies
        };
        let single = render(&[ash, field]);
        let twice = render(&[ash, field, field]);
        assert!(twice[0].density < single[0].density);
        assert!(!single[1].is_vapour() && !single[2].is_vapour());
        assert!(single[3].is_vapour());
        assert!(single[4..].iter().any(|body| body.axis[3] > 0.));
        assert_eq!(twice[1..single.len()], single[1..]);
        assert_eq!(twice[single.len()..], single[3..]);
    }

    #[test]
    fn pulses_on_one_spot_are_one_bank() {
        let one = Field { taint: Taint::Toxin, at: Vec3::ZERO, radius: 50., load: 0.3, seed: 1 };
        let mut kept = Vec::new();
        one.join(&mut kept);
        Field { at: Vec3::X * 5., ..one }.join(&mut kept);
        Field { taint: Taint::Radiation, ..one }.join(&mut kept);
        assert_eq!(kept.len(), 2);
        assert!((kept[0].load - 0.6).abs() < 1e-4);
    }
}
