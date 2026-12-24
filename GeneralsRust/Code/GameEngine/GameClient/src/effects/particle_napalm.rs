//! Jellied fuel. It does not burst so much as pour: a low wall of fire rolls
//! outward, gouts of burning gel arc over it and splash, and what lands keeps
//! burning on the ground under leaning columns of black smoke.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn add(
    burst: &Burst, t: f32, life: f32, wind: Vec3, crowded: bool,
    pickup: &impl Fn(Vec3) -> (f32, PickupSurface),
    transmission: &impl Fn(Vec3, Vec3) -> f32,
    put: &mut Puffs<'_>,
) {
    let size = burst.size.max(6.);
    let floor = pickup(burst.at).0;
    let foot = burst.at.with_z(floor);
    let soot = Vec3::splat(0.075);
    let reach = size * (0.22 + 1.05 * settle(t, 0.55));

    // The wall: lobes that tumble outward and lift off as they burn out.
    let wall = 1. - smooth(1.6, 4.6, t);
    if wall > 0. {
        // One sheet joins the lobes, so the fire is a single thing that tears.
        let sheet = reach * 0.80;
        let deep = size * (0.16 + 0.15 * settle(t, 0.8));
        put.ball(
            foot + Vec3::Z * (deep * 0.6 + size * 0.42 * smooth(0.8, 4.2, t)) + wind * (0.5 * t), sheet, deep,
            4.8 * wall, soot + Vec3::splat(0.05 * t), 0.34 + 0.24 * t, 1.1 * (-(t / 1.15).powi(2)).exp() + 0.18 * (-t / 1.9).exp(),
        );
        let lobes = if crowded { 7 } else { 12 };
        for i in 0..lobes {
            let turn = (i as f32 + 0.6 * burst.chance(i, 1)) / lobes as f32 * TAU;
            let far = reach * if i % 3 == 2 { 0.36 } else { 0.70 + 0.34 * burst.chance(i, 2) };
            let mut at = foot + Vec2::from_angle(turn).extend(0.) * far;
            let clear = transmission(foot, at);
            at = foot.lerp(at, 0.3 + 0.7 * clear);
            let late = 0.75 + 0.7 * burst.chance(i, 3);
            let grown = size * (0.18 + 0.20 * settle(t, 0.6) + 0.085 * t) * (0.8 + 0.45 * burst.chance(i, 4));
            let up = pickup(at).0 + grown * 0.55 + size * 0.55 * smooth(0.5, 3.6, t / late) + 0.3 * size * (1. - clear);
            let heat = 1.12 * (-(t / (1.05 * late)).powi(2)).exp() + 0.16 * (-t / 1.9).exp();
            put.ball(
                at.with_z(up) + wind * (0.5 * t), grown, grown * 0.94, 6.2 * wall,
                soot + Vec3::splat(0.05 * t), 0.30 + 0.30 * t, heat,
            );
        }
    }

    // Gouts of gel: ropes of fire that stretch along their own arc.
    let gouts = if crowded { 4 } else { 9 };
    for i in 0..gouts {
        let turn = (i as f32 + burst.chance(i, 11)) / gouts as f32 * TAU;
        let speed = size.sqrt() * (5.2 + 3.6 * burst.chance(i, 12));
        let launch = Vec2::from_angle(turn).extend(0.) * (0.85 * speed) + Vec3::Z * speed * (0.75 + 0.6 * burst.chance(i, 13));
        let lift = 0.15 * size;
        let place = |when: f32| foot + Vec3::Z * lift + launch * when - Vec3::Z * (31. * when * when);
        let flight = (launch.z + (launch.z * launch.z + 124. * lift).sqrt()) / 62.;
        if t > flight + 0.55 { continue; }
        let lead = t.min(flight);
        for part in 0..3 {
            let (from, to) = (lead - 0.11 * (part + 1) as f32 - (t - lead), lead - 0.11 * part as f32);
            let from = from.max(0.);
            if to - from < 0.02 { continue; }
            let old = t - 0.5 * (from + to);
            let wide = size * (0.055 - 0.008 * part as f32) + 1.6 * old;
            put.0.bodies.push(GasBody {
                density: 4.6 * (1. - old / 1.1).max(0.) / (2. * wide),
                tint: Vec3::splat(0.12).to_array(),
                torn: 0.2 + 0.4 * old,
                heat: (1.15 - 1.5 * old).clamp(0., 1.),
                ..GasBody::tube(place(from), place(to), wide)
            });
        }
    }

    // What stuck keeps burning, outermost and thinnest first out.
    let lit = smooth(0.5, 1.5, t);
    let spots = if crowded { 7 } else { (size * 0.36).clamp(8., 20.) as usize };
    for i in 0..spots {
        let share = (i as f32 + 0.5) / spots as f32;
        let ends = life * (0.95 - 0.42 * share);
        let burn = lit * (1. - smooth(ends - 2.2, ends, t));
        if burn <= 0.02 { continue; }
        // A sunflower scatter covers the disc without rows or clumps.
        let way = Vec2::from_angle(i as f32 * 2.399_963 + TAU * burst.chance(0, 21));
        let mut at = foot + way.extend(0.) * (1.08 * size * share.sqrt());
        at = foot.lerp(at, 0.3 + 0.7 * transmission(foot, at));
        at.z = pickup(at).0;
        let base = size.sqrt() * (0.62 + 0.5 * burst.chance(i, 22)) * burn.sqrt();
        // Tongues: each one swells at the ground, stretches and lets go.
        for tongue in 0..2 {
            let clock = t * (1.5 + 0.7 * burst.chance(i, 23)) + 0.5 * tongue as f32 + burst.chance(i, 24);
            let u = clock.fract();
            let lean = Vec2::from_angle(TAU * burst.chance(i, clock as u32 % 64 + 40)).extend(0.) * base * 0.5 * u;
            let wide = base * (0.95 - 0.5 * u);
            put.ball(
                at + lean + wind * (0.35 * u) + Vec3::Z * base * (0.35 + 2.0 * u), wide, wide * 1.55,
                4.6 * burn * smooth(0., 0.18, u) * (1. - u * u), Vec3::splat(0.10), 0.22 + 0.4 * u, 1.05 - 0.45 * u,
            );
        }
        if i % 3 != 0 { continue; }
        for puff in 0..4 {
            let clock = t / 4.4 + puff as f32 * 0.25 + burst.chance(i, 25);
            let u = clock.fract();
            // Nothing can be older than the fire that made it.
            let old = u * 4.4;
            if old > t - 0.6 { continue; }
            let wide = base * (0.9 + 3.6 * u);
            put.ball(
                at + wind * (0.9 * old) + Vec3::Z * (base * 2.2 + 11. * old * (1. - 0.18 * u)), wide, wide,
                5. * burn * smooth(0., 0.14, u) * (1. - u).powf(1.2), Vec3::splat(0.07 + 0.22 * u), 0.3 + 0.35 * u, 0.3 * (1. - 9. * u).max(0.),
            );
        }
    }
}
