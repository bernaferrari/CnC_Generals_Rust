//! What comes out of a hose: burning fuel, poison or water. The jet is a body
//! of its own in the shared air, so it glows, throws light, is hidden by what
//! stands in front of it and shows its true colour on any ground.
use super::super::gas_volume::{GasBody, GasFrame, smooth};
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liquid {
    Fuel,
    /// Fuel with the hotter, blue-hearted mix.
    BlackNapalm,
    Toxin,
    Anthrax,
    Gamma,
    Water,
}

/// One jet, Z up, from the nozzle to where it lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spout {
    pub from: Vec3,
    pub to: Vec3,
    pub liquid: Liquid,
    /// 0 shut, 1 open.
    pub power: f32,
    pub seed: u32,
}

impl Liquid {
    pub fn burns(self) -> bool { matches!(self, Self::Fuel | Self::BlackNapalm) }

    fn tint(self) -> Vec3 {
        match self {
            Self::Fuel => Vec3::new(0.16, 0.12, 0.10),
            Self::BlackNapalm => Vec3::new(0.10, 0.09, 0.12),
            Self::Toxin => Vec3::new(0.34, 0.52, 0.06),
            Self::Anthrax => Vec3::new(0.10, 0.50, 0.42),
            Self::Gamma => Vec3::new(0.46, 0.20, 0.52),
            Self::Water => Vec3::new(0.70, 0.76, 0.80),
        }
    }
}

const PARTS: usize = 7;

pub(super) fn spray(gas: &mut GasFrame, spouts: &[Spout], time: f32) {
    for s in spouts.iter().filter(|s| s.power > 0.03 && s.from.is_finite() && s.to.is_finite()) {
        let way = s.to - s.from;
        let far = way.length();
        if far < 2. { continue; }
        let ahead = way / far;
        let side = ahead.cross(Vec3::Z).normalize_or(Vec3::Y);
        let fire = s.liquid.burns();
        let tint = s.liquid.tint();
        // The far end falls short while the valve opens or shuts.
        let reach = 0.35 + 0.65 * s.power;
        let clock = time * if fire { 125. } else { 170. } / far;
        let phase = (s.seed % 97) as f32;
        // Where the jet is at `u` of its way: it whips, and liquid sags.
        let at = |u: f32| {
            let whip = (u * 9. - time * 21. + phase).sin() * 0.7 + (u * 17. - time * 34. + phase).sin() * 0.4;
            s.from + way * (u * reach) + (side * whip + Vec3::Z * (0.8 * whip)) * (u * if fire { 1.5 } else { 0.5 })
                + Vec3::Z * (4. * u * (1. - u) * if fire { 0.8 } else { 0.035 * far })
        };
        let body = |a: Vec3, b: Vec3, radius: f32, depth: f32, heat: f32, tint: Vec3, torn: f32| GasBody {
            density: depth * s.power / (2. * radius),
            heat,
            tint: tint.to_array(),
            torn,
            ..GasBody::tube(a, b, radius)
        };
        // Lumps of it run outward, so the jet is seen to flow.
        for i in 0..PARTS {
            let u = ((i as f32 + clock.fract()) / PARTS as f32).min(1.);
            let v = (u + 1.25 / PARTS as f32).min(1.02);
            if v - u < 0.02 { continue; }
            let lump = 0.85 + 0.3 * ((i as f32 - clock.floor()) * 2.4 + phase).sin();
            if fire {
                let radius = (0.7 + 4.0 * u.powf(0.8)) * lump;
                gas.bodies.push(body(at(u), at(v), radius, 5.2 - 2.0 * u, 0.90 - 0.27 * u, tint, 0.18 + 0.32 * u));
            } else {
                let radius = (0.55 + 1.7 * u) * lump;
                gas.bodies.push(body(at(u), at(v), radius, 3.4 - 1.6 * u, 0., tint * (1.25 - 0.3 * u), 0.10 + 0.5 * u));
            }
        }
        // It breaks up on what it hits: tongues climb and curl, or spray hangs.
        let end = at(1.);
        let spread = smooth(0.4, 0.9, s.power);
        for i in 0..5u32 {
            let r = |lane: u32| ((s.seed ^ (i * 7919 + lane * 104_729)).wrapping_mul(0x9E37_79B9) >> 16) as f32 / 65535.;
            let t = (time * (1.5 + 0.7 * r(1)) + r(2)).fract();
            let turn = (r(3) + time.floor() * 0.37) * std::f32::consts::TAU;
            let out = Vec3::new(turn.cos(), turn.sin(), 0.) * (1.5 + 6. * t) + ahead.with_z(0.) * (5. * t);
            let fade = smooth(0., 0.12, t) * (1. - t * t) * spread;
            if fade < 0.03 { continue; }
            let mut ball = if fire {
                let mut b = GasBody::ball(end + out + Vec3::Z * (1. + 11. * t), 2.4 + 2.6 * t, 2.8 + 3.6 * t);
                (b.heat, b.torn, b.tint) = (0.86 - 0.60 * t, 0.25 + 0.4 * t, tint.to_array());
                b.density = 4.2 * fade / (b.radius + b.height);
                b
            } else {
                let mut b = GasBody::ball(end + out * 0.8 + Vec3::Z * (0.8 + 2.4 * t), 1.6 + 3.2 * t, 1.2 + 1.6 * t);
                (b.torn, b.tint) = (0.55 + 0.35 * t, (tint * 1.1).to_array());
                b.density = 1.5 * fade / (b.radius + b.height);
                b
            };
            ball.roll = turn;
            gas.bodies.push(ball);
        }
        if fire {
            // Fuel burns dirty. A thin dark thread leaves the fire above.
            let t = (time * 0.8 + phase * 0.13).fract();
            let mut soot = GasBody::ball(end + Vec3::Z * (9. + 16. * t) + ahead * (4. * t), 3.5 + 5. * t, 3. + 4. * t);
            (soot.torn, soot.tint) = (0.55, [0.11, 0.10, 0.10]);
            soot.density = 1.7 * smooth(0., 0.2, t) * (1. - t) * spread / (soot.radius + soot.height);
            gas.bodies.push(soot);
        }
    }
}

/// The sprites that used to stand for a jet and its splash.
pub(super) fn replaces(low: &str) -> bool {
    low.starts_with("flamethrower")
        || matches!(low, "toxintarget" | "anthraxtarget" | "gc_chem_toxintarget" | "cleanuptarget")
        || ["toxintrail0", "anthraxtrail0", "gc_chem_toxintrail0", "cleanuptrail0"].iter().any(|w| low.starts_with(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::super::gas_volume::GasLight;

    #[test]
    fn a_jet_runs_from_the_nozzle_to_the_target_and_a_shut_one_is_not_there() {
        let jet = Spout { from: Vec3::new(0., 0., 12.), to: Vec3::new(60., 0., 4.), liquid: Liquid::Fuel, power: 1., seed: 5 };
        for time in [0., 0.31, 2.7] {
            let mut gas = GasFrame { light: GasLight { to_sun: Vec3::Z, time: 0., night: false }, bodies: Vec::new() };
            spray(&mut gas, &[jet], time);
            assert!(gas.bodies.iter().any(|b| b.center[0] < 16.) && gas.bodies.iter().any(|b| b.center[0] > 48.), "no gap at either end");
            assert!(gas.bodies.iter().any(|b| b.heat > 0.7), "it burns");
        }
        let mut gas = GasFrame { light: GasLight { to_sun: Vec3::Z, time: 0., night: false }, bodies: Vec::new() };
        spray(&mut gas, &[Spout { power: 0., ..jet }], 1.);
        assert!(gas.bodies.is_empty());
        spray(&mut gas, &[Spout { liquid: Liquid::Water, ..jet }], 1.);
        assert!(gas.bodies.iter().all(|b| b.heat == 0.), "water puts nothing alight");
    }
}
