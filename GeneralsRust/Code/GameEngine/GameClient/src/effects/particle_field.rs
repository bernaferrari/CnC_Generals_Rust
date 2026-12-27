//! Poisoned and irradiated ground. The authored effects stack glowing discs on
//! the dirt. Here the emitters only say where the field is and how strong, and
//! one low bank of vapour is drawn there: it clings to the ground, pools in
//! hollows, churns slowly and carries motes that climb out of it.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;
use glam::Vec2;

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
        let name = name.to_ascii_lowercase();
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
            Self::Toxin => c([0.31, 0.43, 0.10], [0.58, 0.70, 0.30]),
            Self::Anthrax => c([0.21, 0.25, 0.47], [0.47, 0.52, 0.74]),
            Self::Gamma => c([0.36, 0.20, 0.47], [0.62, 0.45, 0.74]),
            Self::Radiation => c([0.44, 0.54, 0.50], [0.66, 0.80, 0.76]),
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
        let taint = Taint::of(&name)?;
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

    fn strength(&self) -> f32 { 1. - (-1.6 * self.load).exp() }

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
    time: f32,
}

impl GasBanks {
    pub fn is_empty(&self) -> bool { self.list.is_empty() }

    /// Move on to `time` and put the banks in the place of their sources.
    pub(super) fn follow(&mut self, sources: &mut Vec<Field>, time: f32, wind: Vec2) {
        let dt = time - self.time;
        self.time = time;
        // Another match, or a jump in time: nothing to carry over.
        if !(0. ..2.).contains(&dt) { self.list.clear(); }
        let dt = dt.clamp(0., 2.);
        let toward = |rate: f32| 1. - (-dt / rate).exp();
        let mut fed = vec![false; self.list.len()];
        sources.retain(|s| {
            // A flame eats sprayed fuel at once.
            if s.taint == Taint::Fuel { return true; }
            let near = self.list.iter().enumerate()
                .filter(|(i, b)| !fed[*i] && b.taint == s.taint && b.at.distance(s.at) < 0.7 * b.radius.max(s.radius))
                .min_by(|a, b| a.1.at.distance_squared(s.at).total_cmp(&b.1.at.distance_squared(s.at))).map(|(i, _)| i);
            if let Some(i) = near {
                let b = &mut self.list[i];
                fed[i] = true;
                b.at = b.at.lerp(s.at, toward(1.2));
                b.radius += (s.radius - b.radius) * toward(1.2);
                b.load += (s.load - b.load) * toward(if s.load > b.load { 0.5 } else { 2.5 });
            } else {
                self.list.push(Field { load: 0., ..*s });
                fed.push(true);
            }
            false
        });
        let wind = wind.clamp_length_max(12.);
        let mut fed = fed.into_iter();
        self.list.retain_mut(|b| {
            if fed.next() == Some(true) { return true; }
            // More than this only made it look as thick as it could.
            b.load = b.load.min(1.6) * (-dt / 3.).exp();
            b.radius = (b.radius * (1. + 0.05 * dt)).min(170.);
            b.at += (wind * (0.45 * dt)).extend(0.);
            b.load > 0.02 && b.at.is_finite()
        });
        sources.extend(self.list.iter().copied());
    }
}

pub(super) fn add(
    gas: &mut GasFrame, fields: &[Field], time: f32, wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    for field in fields {
        let strength = field.strength();
        // Fallout has settled. It lies on the ground and hangs in no bank.
        if strength < 0.03 || field.taint == Taint::Radiation { continue; }
        let (dense, thin) = field.taint.colors();
        let center = field.at.with_z(pickup(field.at).0);
        let count = (5. + field.radius * 0.13).clamp(5., 17.) as usize;
        let each = field.radius * 1.55 / (count as f32).sqrt();
        for i in 0..count {
            let out = field.radius * 0.92 * ((i as f32 + 0.35) / count as f32).sqrt();
            let turn = i as f32 * 2.39996 + std::f32::consts::TAU * field.chance(0, 1);
            // Slow, unrelated drifts. The bank churns without going anywhere.
            let (a, b) = (field.chance(i, 2) * std::f32::consts::TAU, field.chance(i, 3) * std::f32::consts::TAU);
            let sway = Vec2::new((time * 0.23 + a).sin(), (time * 0.19 + b).cos()) * each * 0.30
                + wind.clamp_length_max(10.) * (0.10 * each / 10.);
            let mut at = center + (Vec2::from_angle(turn) * out + sway).extend(0.);
            let clear = transmission(center + Vec3::Z * 4., at + Vec3::Z * 4.);
            at = center.lerp(at, 0.3 + 0.7 * clear);
            let level = pickup(at).0;
            if (level - center.z).abs() > 0.5 * field.radius + 8. { continue; }
            // Vapour is heavy. It leaves rises and collects below them.
            let pool = ((center.z - level) / 14.).clamp(-0.7, 0.7);
            let wide = each * (0.85 + 0.35 * field.chance(i, 4)) * (1. + 0.06 * (time * 0.4 + b).sin());
            let high = (6. + 0.17 * field.radius.min(60.)) * (0.7 + 0.6 * field.chance(i, 5)) * (1. + 0.4 * pool);
            let edge = 1. - 0.55 * smooth(0.45, 1., out / field.radius);
            let tau = 1.7 * strength * edge * (1. + pool);
            gas.bodies.push(GasBody {
                density: tau / (2. * high),
                tint: dense.lerp(thin, 0.35 + 0.5 * field.chance(i, 6)).to_array(),
                // Thick enough to have folds, too heavy to billow.
                torn: 1.45,
                carry: 0.,
                age: STANDING,
                ..GasBody::ball(at.with_z(level + 0.55 * high), wide, high)
            });
        }
    }
}

/// Specks that lift out of the bank, drift and wink out.
pub(super) fn motes(fields: &[Field], time: f32, wind: Vec2, pickup: &impl Fn(Vec3) -> (f32, PickupSurface)) -> Vec<ParticleVertex> {
    let mut out = Vec::new();
    for field in fields {
        let strength = field.strength();
        if strength < 0.1 || field.taint == Taint::Fuel { continue; }
        let color = field.taint.mote();
        for i in 0..(4. + field.radius * 0.30).min(34.) as usize {
            let life = 2.4 + 2.2 * field.chance(i, 11);
            let clock = time / life + field.chance(i, 12);
            let (turn, u) = (clock.floor() as usize, clock.fract());
            // A new place each time round.
            let pick = |lane| field.chance(i + 97 * (turn % 512), lane);
            let place = Vec2::from_angle(std::f32::consts::TAU * pick(13)) * field.radius * 0.9 * pick(14).sqrt();
            let curl = Vec2::new((time * 1.1 + 9. * pick(15)).sin(), (time * 0.9 + 9. * pick(16)).cos()) * 1.6;
            let at = field.at + (place + curl + wind.clamp_length_max(10.) * (0.25 * u * life)).extend(0.);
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
