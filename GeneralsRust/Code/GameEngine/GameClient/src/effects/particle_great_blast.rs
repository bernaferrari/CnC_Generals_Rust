//! Bombs that change a battlefield: fuel air, blockbusters and small atomic
//! shells. A shock front of squeezed vapour, a fireball that lifts off and
//! rolls into a ring, a stem of lifted ground and burning scraps that arc out
//! and drag smoke behind them. A function of age, like every other burst.
use super::*;

/// `atomic` burns white, climbs higher and leaves a paler, narrower cloud.
#[allow(clippy::too_many_arguments)]
pub(super) fn add(
    burst: &Burst, atomic: bool, t: f32, life: f32, wind: Vec3,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
    put: &mut Puffs<'_>,
) {
    let size = burst.size;
    let (floor, surface) = pickup(burst.at);
    let ground = super::super::nuclear::Ground::of(surface);
    let foot = burst.at.with_z(floor);
    let age = t / life;
    let fade = (1. - smooth(0.45, 1., age)) * (1. - 0.25 * age);
    let torn = 0.14 + 0.78 * smooth(0.12, 0.85, age);
    let (climb, girth) = if atomic { (1.12, 0.80) } else { (0.72, 1.) };
    let head = foot + wind * (0.7 * t * age.sqrt())
        + Vec3::Z * size * (0.40 + climb * settle(t, 2.1) + 0.03 * t);
    let soot = if atomic { Vec3::new(0.50, 0.47, 0.44) } else { Vec3::splat(0.115) };
    let smoke = soot.lerp(ground.tint.lerp(Vec3::splat(0.42), 0.5), smooth(0.8, 5., t) * 0.55);
    // Fuel keeps burning for a second or two after the detonation.
    let hot = |cool: f32| 1.15 * (-t / (0.95 * cool)).exp() + 0.22 * (-t / (2.6 * cool)).exp() - 0.02;

    // The cap turns inside out as it climbs: lobes ride up through the
    // middle, over the top and down the outside.
    let open = 0.45 + 0.55 * settle(t, 0.13);
    let ring = size * girth * (0.10 + 0.40 * settle(t, 1.5));
    let tube = size * girth * (0.30 * open + 0.16 * settle(t, 2.2));
    let first = put.0.bodies.len();
    put.ball(head, tube, tube * 0.86, 9. * fade, smoke, torn, hot(1.));
    if let Some(body) = put.0.bodies.get_mut(first) {
        body.ring = ring;
        body.roll = 0.8 * settle(t, 2.2) + 0.04 * t;
    }
    let crown = size * girth * (0.36 * open + 0.16 * settle(t, 1.6));
    put.ball(head + Vec3::Z * (0.16 * size * settle(t, 1.2)), crown, crown * 0.86, 7.5 * fade, smoke, torn, hot(1.15));
    for i in 0..9 {
        let turn = (i as f32 + 0.6 * burst.chance(i, 1)) / 9. * TAU;
        let spin = TAU * burst.chance(i, 2) + 1.9 * settle(t, 1.9);
        let out = ring + tube * (0.62 - 0.5 * burst.chance(i, 3)) * spin.cos();
        let grown = tube * (0.50 + 0.30 * burst.chance(i, 4));
        let at = head + (Vec2::from_angle(turn) * out).extend(tube * 0.72 * spin.sin());
        put.ball(at, grown, grown * 0.92, 4.8 * fade * (1. - 0.4 * age), smoke, torn + 0.08, hot(0.62 + 0.6 * burst.chance(i, 5)));
    }

    // The stem: ground sucked up behind the fire, thick at the root.
    let drawn = smooth(0.12, 0.9, t);
    let tall = head.z - foot.z;
    for i in 0..4 {
        let u = (i as f32 + 0.3) / 4.;
        let wide = size * (0.085 + 0.045 * settle(t, 3.)) * (1. + 0.9 * (1. - u).powi(3) + 0.35 * u * u);
        let tint = ground.tint.lerp(smoke, 0.25 + 0.75 * u) * (0.72 + 0.28 * age);
        put.ball(
            foot.lerp(head, u * 0.94), wide, (tall * 0.19).max(wide), 6.5 * drawn * fade, tint, torn,
            hot(0.45) * (0.15 + 0.85 * u),
        );
    }

    // A base surge: heavy dust that pours outward, stops at walls and hangs.
    let reach = size * (0.30 + 1.25 * settle(t, 1.15));
    let surge = smooth(0.05, 0.3, t) * (1. - smooth(0.35, 0.95, age)) * ground.ring.clamp(0.45, 1.35);
    let roll = size * (0.11 + 0.13 * settle(t, 1.6));
    // A low skin of dust under them, so there is ground haze and no hoop.
    put.ball(foot + Vec3::Z * roll * 0.25, reach * 1.02, roll * 0.55, 1.5 * surge, ground.tint * 0.95, 0.72, 0.);
    const BILLOWS: usize = 17;
    let spacing = TAU * reach / BILLOWS as f32;
    for i in 0..BILLOWS {
        let turn = (i as f32 + 1.6 * burst.chance(i, 6)) / BILLOWS as f32 * TAU;
        // Some of it runs far ahead and most of it lags.
        let ahead = burst.chance(i, 7);
        let mut at = foot + (Vec2::from_angle(turn) * reach * (0.50 + 0.66 * ahead)).extend(0.);
        let clear = transmission(foot, at);
        at = foot.lerp(at, 0.4 + 0.6 * clear);
        let level = pickup(at).0;
        if (level - floor).abs() > size * 0.7 { continue; }
        let wide = (spacing * (0.46 + 0.62 * burst.chance(i, 8))).max(size * 0.10);
        let high = roll * (0.55 + 0.3 * burst.chance(i, 9) + 0.5 * (1. - clear));
        put.ball(
            at.with_z(level + high * 0.45), wide, high, 2.6 * surge * (1.15 - 0.7 * ahead), ground.tint * (0.86 + 0.2 * burst.chance(i, 10)),
            0.34 + 0.5 * age, 0.5 * hot(0.2) * (1. - burst.chance(i, 8)),
        );
    }

    // Vapour squeezed out of the air by the shock: a thin white dome that
    // outruns everything and is gone in a third of a second.
    let front = (t / 0.38).min(1.);
    if front < 1. {
        for (up, thick) in [(0.06_f32, 0.085), (0.34, 0.05)] {
            let shell = size * (0.35 + 2.1 * front.powf(0.7));
            let wide = shell * (1. - up * up).sqrt();
            put.ring(
                foot + Vec3::Z * shell * up, wide, size * thick * (0.6 + front), size * thick * 1.6,
                1.1 * (1. - front) * smooth(0., 0.12, front), Vec3::splat(0.95),
            );
        }
    }

    // Burning scraps. Each keeps its own arc and leaves a line of smoke.
    // A few, close together, off to one side.
    let thrown = TAU * burst.chance(0, 24);
    for i in 0..3 {
        let turn = thrown + 2.2 * (burst.chance(i, 21) - 0.5);
        let speed = size.sqrt() * (6. + 7. * burst.chance(i, 22));
        let launch = Vec2::from_angle(turn).extend(0.) * (0.72 * speed) + Vec3::Z * speed * (0.75 + 0.7 * burst.chance(i, 23));
        let place = |when: f32| foot + Vec3::Z * (0.2 * size) + launch * when - Vec3::Z * (31. * when * when);
        let flight = (launch.z + (launch.z * launch.z + 124. * 0.2 * size).sqrt()) / 62.;
        let gone = 1. - smooth(flight + 0.1, flight + 0.9, t);
        if gone <= 0. { continue; }
        let tail = (t - 0.75).max(0.);
        let lead = t.min(flight);
        for part in 0..3 {
            let (a, b) = (part as f32 / 3., (part + 1) as f32 / 3.);
            let (from, to) = (tail + (lead - tail) * a, tail + (lead - tail) * b);
            if to - from < 0.02 { continue; }
            let old = t - 0.5 * (from + to);
            let wide = size * 0.018 + 2.2 * old;
            let thick = 2.6 * gone * (1. - old / 1.3).max(0.);
            if thick < 0.05 { continue; }
            put.0.bodies.push(GasBody {
                density: thick / (2. * wide),
                tint: Vec3::splat(0.17 + 0.12 * old).to_array(),
                torn: 0.15 + 0.4 * old,
                heat: (1.1 * (-old / 0.22).exp()).min(1.),
                ..GasBody::tube(place(from), place(to), wide)
            });
        }
    }
}
