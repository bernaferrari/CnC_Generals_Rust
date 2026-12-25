//! A strategic detonation as gas: a fireball that rises, rolls over itself
//! into a cap, pulls up a stem and pushes a skirt of dust along the ground.
//! Every shape is a function of the strike's age, so a skipped or repeated
//! frame shows the same cloud. Nearby strikes lean together and share gas.
use super::super::super::gas_volume::{GasBody, GasFrame, join_cells, smooth};
use super::*;

/// Smoke of the blast itself, before it takes on the ground it lifts.
const ASH: Vec3 = Vec3::new(0.70, 0.67, 0.64);
/// Water condensing in the cap as it climbs and cools.
const VAPOR: Vec3 = Vec3::new(0.95, 0.95, 0.96);

/// One cloud, one colour. The foot is mostly lifted ground, the cap the same
/// dust thinned with ash and paled by vapour, and `up` runs between the two.
fn column_tint(ground: Vec3, up: f32, t: f32) -> Vec3 {
    let mixed = ground.lerp(ASH, 0.20 + 0.28 * up);
    let paled = mixed.lerp(VAPOR, (0.10 + 0.08 * up) * smooth(1.5, 8., t));
    // Fresh from the fire it is still dark with soot.
    paled * (0.72 + 0.28 * smooth(0.8, 5., t))
}

struct Strike {
    center: Vec3,
    /// Seconds since detonation.
    age: f32,
    column: ThermalColumn,
}

/// Fast at first, then coasting: the fireball stops accelerating as it cools.
fn grow(t: f32, seconds: f32) -> f32 {
    1. - (-t / seconds).exp()
}

fn rise(t: f32) -> f32 {
    18. + 92. * grow(t, 2.6) + 1.6 * t
}

#[allow(clippy::too_many_arguments)]
pub(super) fn add(
    gas: &mut GasFrame,
    bursts: &[NuclearBurst],
    lingering: &[(Vec3, u32)],
    tick: u32,
    air: Option<&Atmosphere>,
    lag: f32,
    wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    // The damage field ends after a few seconds. Its cloud does not.
    let mut ages: Vec<(Vec3, f32)> = bursts.iter().map(|b| (b.center, b.elapsed_ticks as f32)).collect();
    for &(center, end) in lingering {
        if !ages.iter().any(|(at, _)| *at == center) {
            ages.push((center, tick.saturating_sub(end.saturating_sub(CLOUD_TICKS)) as f32));
        }
    }
    let mut strikes: Vec<Strike> = Vec::with_capacity(ages.len());
    for (center, ticks) in ages {
        let ticks = (ticks - lag).max(0.);
        if ticks >= CLOUD_TICKS as f32 || !center.is_finite() { continue; }
        // Warheads on one spot in one tick feed a single, heavier column.
        if let Some(same) = strikes.iter_mut().find(|s| {
            s.column.ticks == ticks && s.center.distance_squared(center) < 36.
        }) {
            same.column.mass += 1.;
            continue;
        }
        let age = ticks / NEUTRON_LOGIC_FPS;
        strikes.push(Strike {
            center,
            age,
            column: ThermalColumn {
                source: center.xzy(),
                height: rise(age),
                radius: 30. + 50. * grow(age, 2.2),
                mass: 1.,
                ticks,
            },
        });
    }
    let mut heads = Vec::with_capacity(strikes.len());
    for (i, strike) in strikes.iter().enumerate() {
        let (lean, mass) = strike.column.entrain(
            strikes[..i].iter().chain(&strikes[i + 1..]).map(|s| s.column),
            |a, b| transmission(a.xzy(), b.xzy()),
        );
        heads.extend(cloud(gas, strike, lean.xzy(), mass, wind, pickup, transmission));
        skirt(gas, strike, &strikes, pickup, transmission);
    }
    // Steam and soot that the simulation is carrying through the air.
    let mut parcels = Vec::new();
    let count = air.iter().flat_map(|a| a.parcels()).filter(|p| p.visible_cloud()).count();
    // A boiling lake fills with parcels, so each carries less of the cloud.
    let share = 1. / (1. + count as f32 / 30.);
    for p in air.iter().flat_map(|a| a.parcels()).filter(|p| p.visible_cloud()) {
        let center = (p.center - p.velocity * (lag / NEUTRON_LOGIC_FPS)).xzy();
        let soot = p.smoke / (p.smoke + p.vapor);
        let height = p.ceiling.map_or(p.radius, |roof| p.radius.min((roof - center.z).max(1.)));
        // The rising head shoves the air aside, so it keeps its own surface.
        let room = heads.iter().fold(1_f32, |room, (foot, head, reach)| {
            let u = ((center.z - foot.z) / (head.z - foot.z).max(1.)).clamp(0., 1.);
            let axis = foot.lerp(*head, u);
            let reach = reach * (0.35 + 0.65 * u * u);
            room.min(smooth(reach * 0.85, reach + p.radius * 1.15, center.distance(axis)))
        });
        if room <= 0.02 { continue; }
        parcels.push(GasBody {
            density: 2.6 * share * room * p.opacity() / p.radius.max(1.),
            heat: (p.heat * soot * 0.25).min(0.35),
            tint: Vec3::new(0.95, 1.0, 1.05).lerp(Vec3::splat(0.14), soot).to_array(),
            torn: 0.75,
            // Slow air. Its detail stays put, so clouds it meets do not smear.
            carry: 0.,
            ..GasBody::ball(center, p.radius * 1.15, height * 1.15)
        });
    }
    gas.bodies.extend(join_cells(&parcels, 20., |_| true));
}

fn cloud(
    gas: &mut GasFrame,
    strike: &Strike,
    lean: Vec3,
    mass: f32,
    wind: Vec2,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) -> Option<(Vec3, Vec3, f32)> {
    let t = strike.age;
    let life = CLOUD_TICKS as f32 / NEUTRON_LOGIC_FPS;
    // Gas thins and tears apart instead of fading like a picture.
    let thin = 1. - smooth(life * 0.50, life, t);
    let torn = 0.10 + 0.85 * smooth(life * 0.22, life * 0.92, t);
    if thin <= 0.01 { return None; }
    let size = mass.min(4.).cbrt();
    let share = (strike.column.mass / mass).sqrt();
    let drift = wind.clamp_length_max(12.).extend(0.) * (0.55 * t);
    let foot = strike.center;
    let head = foot + lean + drift + Vec3::Z * (rise(t) * (0.6 + 0.4 * size));
    // Beyond one it is not fire yet but light, white, and it fills the sky.
    let heat = (1.12 * (-t / 1.25).exp() + 0.34 * (-t / 4.8).exp()).min(1.) + 1.5 * (-t / 0.17).exp();
    let (ground, material) = pickup(foot);
    let soil = super::ground_blast::Ground::of(material);
    let tint = |up: f32| column_tint(soil.tint, up, t).to_array();
    let open = grow(t, 0.16);
    let ring = 35. * grow(t, 2.2) * size;
    let tube = (21. * open + 9. * grow(t, 3.)) * size;
    let depth = |body: GasBody, tau: f32| GasBody {
        density: tau * thin * share / (body.radius + body.height),
        torn: body.torn.max(torn),
        ..body
    };
    // The cap: a vortex ring that keeps turning inside out.
    if ring > 3. {
        gas.bodies.push(depth(GasBody {
            ring,
            // A small turn reads as rolling. More would smear the billows.
            roll: 0.9 * grow(t, 3.) + 0.03 * t,
            heat: heat * 0.92,
            tint: tint(0.85),
            ..GasBody::ball(head, tube, tube * 0.84)
        }, 15. * smooth(3., 6., ring)));
    }
    // Hot gas doming up through the middle of the ring.
    let dome = (25. * open + 14. * grow(t, 2.4)) * size;
    // At the instant of detonation only the flash has volume. A zero
    // radius here used to produce infinite optical density.
    if dome > 0. {
        gas.bodies.push(depth(GasBody {
            heat,
            tint: tint(1.),
            ..GasBody::ball(head + Vec3::Z * (13. * grow(t, 1.5)), dome, dome * 0.94)
        }, 13. * smooth(0., 3., dome)));
    }
    // The stem stays rooted where it was born and bends toward the cap.
    let up = smooth(0.15, 1.3, t);
    let length = head.z - foot.z;
    for i in 0..5 {
        let u = (i as f32 + 0.35) / 4.8;
        let at = foot.lerp(head, u);
        let flare = 1. + 0.75 * (1. - u).powi(3) + 0.42 * u.powi(3);
        let girth = (8.5 + 5. * grow(t, 4.)) * flare * size;
        gas.bodies.push(depth(GasBody {
            heat: heat * (0.55 + 0.42 * u) * (1. - smooth(0.9, 3.4, t) * (1. - u)),
            tint: tint(0.15 + 0.7 * u),
            carry: 0.,
            ..GasBody::ball(at, girth, (length * 0.17).max(girth * 0.7))
        }, 10. * up));
    }
    // Dust rolling out from the foot in uneven billows. They hug the ground
    // and pile up against whatever stands in their way.
    let base = 20. + 46. * grow(t, 2.8);
    let settle = 1. - 0.6 * smooth(3., 11., t);
    let phase = foot.x * 0.13 + foot.y * 0.07;
    const BILLOWS: usize = 13;
    for i in 0..BILLOWS {
        let k = i as f32;
        // Three free numbers per billow, fixed for the life of the strike.
        let [a, b, c] = [12.9898, 78.233, 37.719].map(|f: f32| ((k + 1.) * f + phase).sin() * 0.5 + 0.5);
        let angle = (k + 0.8 * (a - 0.5)) * std::f32::consts::TAU / BILLOWS as f32;
        let mut at = foot + (Vec2::from_angle(angle) * base * (0.80 + 0.34 * b)).extend(0.);
        let open = transmission(foot, at);
        at = foot.lerp(at, 0.45 + 0.55 * open);
        at.z = pickup(at).0.max(ground - 30.);
        let wide = (13. + 14. * grow(t, 3.)) * (0.86 + 0.46 * c) * size;
        let high = wide * (0.50 + 0.22 * a + 0.35 * (1. - open));
        gas.bodies.push(depth(GasBody {
            heat: heat * heat * 0.45 * (1. - b),
            tint: tint(0.05 + 0.25 * a),
            torn: 0.38 + 0.25 * b,
            // Billows overlap, so their detail must share one frame.
            carry: 0.,
            ..GasBody::ball(at + Vec3::Z * high * 0.45, wide, high)
        }, (3.4 + 2.2 * soil.ring) * (0.6 + 0.6 * c) * up * settle));
    }
    // A low sheet of dust joins them.
    gas.bodies.push(depth(GasBody {
        tint: tint(0.1),
        torn: 0.8,
        carry: 0.,
        ..GasBody::ball(foot.with_z(ground + 3.), base * 1.35, 11.)
    }, 2.6 * soil.ring.min(1.) * up * settle));
    // First light: a sphere brighter than its smoke, gone within a second.
    let flash = 1. - smooth(0.25, 1.15, t);
    if flash > 0. {
        let r = 14. + 30. * grow(t, 0.13);
        gas.bodies.push(depth(GasBody {
            heat: 1.,
            tint: [1.; 3],
            ..GasBody::ball(foot + Vec3::Z * (12. + 24. * t), r, r * 0.8)
        }, 16. * flash));
    }
    // Foot, head and reach of the column, for the air it pushes aside.
    Some((foot, head, (ring + tube).max(dome)))
}

/// The pressure wave lifts what it crosses. Walls and hills cast a gap in it,
/// and where two waves meet the dust is thrown up into a shared ridge.
fn skirt(
    gas: &mut GasFrame,
    strike: &Strike,
    strikes: &[Strike],
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
) {
    let (radius, coverage) = pressure(strike.column.ticks);
    let strength = coverage * smooth(0.06, 0.4, strike.age);
    if strength <= 0.02 || radius < 12. { return; }
    // Each sector keeps its azimuth for the entire blast. Widen the
    // footprint continuously, fading in the intermediate rays as gaps
    // open. Changing the angular divisor made the whole ring jump from
    // one street or river bank to the next as it grew.
    const SECTORS: usize = 22;
    let split = smooth(80., 180., radius);
    let spacing = std::f32::consts::TAU * radius / (SECTORS as f32 * (1. + split));
    let width = (spacing * 0.72).clamp(9., 30.);
    for i in 0..2 * SECTORS {
        let weight = if i % 2 == 0 { 1. } else { split };
        if weight == 0. { continue; }
        let a = i as f32 * std::f32::consts::PI / SECTORS as f32;
        let gust = (5. * a).sin() + 0.6 * (13. * a).cos();
        let mut at = strike.center + (Vec2::from_angle(a) * radius * (1. + 0.02 * gust)).extend(0.);
        let (ground, material) = pickup(at);
        at.z = ground;
        let reach = transmission(strike.center, at);
        if reach < 0.05 { continue; }
        let mut lift = (1. - reach) * 0.65;
        let mut swept: f32 = 0.;
        for other in strikes {
            if std::ptr::eq(other, strike) { continue; }
            let (r, c) = pressure(other.column.ticks);
            if c <= 0. || r < 10. { continue; }
            let gap = at.distance(other.center) - r;
            if gap > 26. { continue; }
            let open = c * transmission(other.center, at);
            lift += open * (1. - smooth(0., 26., gap.abs()));
            // Dust already carried off by the other wave cannot rise twice.
            swept = swept.max(open * smooth(4., 26., -gap));
        }
        let soil = super::ground_blast::Ground::of(material);
        let (tint, amount) = (soil.tint * 0.80 + Vec3::splat(0.13), 0.45 + 0.60 * soil.ring);
        let height = 9. + 3. * gust + 24. * lift.min(1.6);
        gas.bodies.push(GasBody {
            density: 4.2 * weight * strength * amount * reach * (1. - swept) / (width + height),
            tint: tint.to_array(),
            torn: 0.45,
            carry: 0.15,
            ..GasBody::ball(at + Vec3::Z * height * 0.55, width, height)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::particle_renderer::GasLight;

    fn empty() -> GasFrame {
        GasFrame {
            light: GasLight { to_sun: Vec3::Z, night: false, time: 0. },
            bodies: Vec::new(),
        }
    }

    #[test]
    fn initial_flash_has_finite_density_and_nonzero_volume() {
        let mut gas = empty();
        let burst = NuclearBurst { center: Vec3::ZERO, id: 7, elapsed_ticks: 0, lifetime_ticks: 105 };
        add(&mut gas, &[burst], &[], 0, None, 0., Vec2::ZERO,
            &|_| (0., PickupSurface::Water), &|_, _| 1.);
        assert!(!gas.bodies.is_empty());
        assert!(gas.bodies.iter().all(|b| b.density.is_finite() && b.radius > 0. && b.height > 0.));
    }

    #[test]
    fn expanding_front_keeps_its_bearings_at_120_hz() {
        let mut last = Vec::<Vec2>::new();
        for n in 15..180 {
            let ticks = n as f32 * 0.25;
            let strike = Strike {
                center: Vec3::ZERO,
                age: ticks / NEUTRON_LOGIC_FPS,
                column: ThermalColumn { source: Vec3::ZERO, height: 20., radius: 20., mass: 1., ticks },
            };
            let mut gas = empty();
            skirt(&mut gas, &strike, &[], &|_| (0., PickupSurface::Water), &|_, _| 1.);
            let now: Vec<_> = gas.bodies.iter().map(|b| Vec3::from(b.center).truncate()).collect();
            assert!(!now.is_empty() && now.len() <= 44);
            for p in last {
                assert!(now.iter().any(|q| p.normalize().dot(q.normalize()) > 0.99999 && q.length() > p.length()));
            }
            last = now;
        }
    }
}
