//! The machines beside a building that goes up. A tall one gets a tower
//! crane, a middling one a crawler that drives in and leaves again, a small
//! one none. They only stand on open, level ground and swing over the
//! neighbours, never through them. Progress of the building is the only
//! clock, so everything stops when the builder does.
//! Y up, X along the jib, one unit is one world unit.
use super::{W3DMesh, W3DVertex};
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Quat, Vec2, Vec3};

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@crane";
const MAST: usize = 0;
const JIB: usize = 1;
const TROLLEY: usize = 2;
const CABLE: usize = 3;
const HOOK: usize = 4;
const PANELS: usize = 5;
const TRACKS: usize = 6;
const HOUSE: usize = 7;
const BOOM: usize = 8;
const BEAMS: usize = 9;
const BUCKET: usize = 10;
const PLANT: usize = 11;
/// Parts of one livery. The next livery repeats them in another paint.
const PARTS: usize = 12;
const LIVERIES: [[u8; 4]; 3] = [[232, 166, 36, 255], [196, 58, 38, 255], [214, 216, 212, 255]];

const BOOM_LENGTH: f32 = 50.;

const TALL: f32 = 96.;
const YELLOW: usize = 0;
const DARK: usize = 1;
const CONCRETE: usize = 2;
const GLASS: usize = 3;
const PANEL: usize = 4;
const RED: usize = 5;
const COLORS: [[u8; 4]; 8] = [
    [232, 166, 36, 255], [58, 62, 68, 255], [158, 154, 146, 255],
    [70, 102, 122, 255], [176, 178, 176, 255], [206, 52, 34, 255],
    [0, 0, 0, 255], [0, 0, 0, 255],
];

pub(super) fn quad(mesh: &mut W3DMesh, corners: [Vec3; 4], paint: usize) {
    let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(corners.map(|p| W3DVertex {
        position: p.to_array(), normal: normal.to_array(),
        uv: [(paint as f32 + 0.5) / 8., 0.5], color: [1.; 4],
    }));
    mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
}

fn prism(mesh: &mut W3DMesh, a: Vec3, b: Vec3, u: Vec3, v: Vec3, paint: usize, caps: bool) {
    let ring = [-u - v, u - v, u + v, v - u];
    // Outward faces whichever way the axes were given.
    let flip = u.cross(v).dot(b - a) < 0.;
    let mut face = |c: [Vec3; 4]| quad(mesh, if flip { [c[3], c[2], c[1], c[0]] } else { c }, paint);
    for i in 0..4 {
        let (p, q) = (ring[i], ring[(i + 1) % 4]);
        face([a + p, a + q, b + q, b + p]);
    }
    if caps {
        face([b + ring[0], b + ring[1], b + ring[2], b + ring[3]]);
        face([a + ring[3], a + ring[2], a + ring[1], a + ring[0]]);
    }
}

pub(super) fn bar(mesh: &mut W3DMesh, a: Vec3, b: Vec3, half: f32, paint: usize) {
    let (u, v) = (b - a).normalize().any_orthonormal_pair();
    prism(mesh, a, b, u * half, v * half, paint, false);
}

pub(super) fn block(mesh: &mut W3DMesh, low: Vec3, high: Vec3, paint: usize) {
    let (mid, half) = ((low + high) * 0.5, (high - low) * 0.5);
    prism(mesh, mid.with_y(low.y), mid.with_y(high.y), Vec3::Z * half.z, Vec3::X * half.x, paint, true);
}

pub(in crate::graphics::render_pipeline) fn build(part: usize) -> (W3DMesh, Vec<u8>) {
    let mut mesh = W3DMesh::new(format!("CRANE{part}"));
    let mut colors = COLORS;
    colors[YELLOW] = LIVERIES[part / PARTS % LIVERIES.len()];
    let part = part % PARTS;
    mesh.vertices_in_render_space = true;
    let m = &mut mesh;
    let v = Vec3::new;
    match part {
        MAST => {
            let corner = [v(1.3, 0., 1.3), v(1.3, 0., -1.3), v(-1.3, 0., -1.3), v(-1.3, 0., 1.3)];
            for c in corner { bar(m, c, c + Vec3::Y * TALL, 0.20, YELLOW); }
            for step in 0..(TALL / 4.) as usize {
                let y = Vec3::Y * (4. * step as f32);
                for i in 0..4 {
                    let (a, b) = (corner[i], corner[(i + 1) % 4]);
                    bar(m, a + y, b + y, 0.11, YELLOW);
                    let (from, to) = if (step + i) % 2 == 0 { (a, b) } else { (b, a) };
                    bar(m, from + y, to + y + Vec3::Y * 4., 0.10, YELLOW);
                }
            }
        }
        JIB => {
            block(m, v(-1.7, -0.7, -1.7), v(1.7, 0.2, 1.7), DARK);
            block(m, v(1.8, -2.6, -1.1), v(4.2, 0.2, 1.1), GLASS);
            block(m, v(1.7, 0.2, -1.2), v(4.3, 0.5, 1.2), YELLOW);
            let apex = v(0., 9.5, 0.);
            for z in [-1., 1.] {
                bar(m, v(1.2, 0.2, z), apex, 0.18, YELLOW);
                bar(m, v(-1.2, 0.2, z), apex, 0.18, YELLOW);
                bar(m, v(-15., 0.4, z), v(44., 0.4, z), 0.17, YELLOW);
            }
            bar(m, v(1., 2.2, 0.), v(43., 2.2, 0.), 0.17, YELLOW);
            for i in 0..14 {
                let x = 1. + 3. * i as f32;
                for z in [-1., 1.] {
                    bar(m, v(x, 0.4, z), v(x + 1.5, 2.2, 0.), 0.09, YELLOW);
                    bar(m, v(x + 1.5, 2.2, 0.), v(x + 3., 0.4, z), 0.09, YELLOW);
                }
                bar(m, v(x, 0.4, -1.), v(x, 0.4, 1.), 0.09, YELLOW);
            }
            bar(m, apex, v(29., 2.2, 0.), 0.10, DARK);
            bar(m, apex, v(-13., 0.5, 0.), 0.10, DARK);
            block(m, v(-15.5, -2.8, -1.3), v(-11.5, 0.4, 1.3), CONCRETE);
            block(m, v(43.6, 0.2, -0.5), v(44.6, 1.2, 0.5), RED);
        }
        TROLLEY => block(m, v(-1., -0.4, -1.1), v(1., 0.2, 1.1), DARK),
        // One unit long. Stretched to where the hook hangs.
        CABLE => for z in [-0.35, 0.35] { bar(m, v(0., -1., z), v(0., 0., z), 0.075, DARK); },
        TRACKS => {
            for z in [-4.6, 4.6] {
                block(m, v(-6.4, 0.5, z - 1.3), v(6.4, 2.3, z + 1.3), DARK);
                block(m, v(-5.4, 0., z - 1.2), v(5.4, 2.8, z + 1.2), DARK);
                block(m, v(-4.6, 0.9, z - 1.45), v(4.6, 1.9, z + 1.45), CONCRETE);
            }
            block(m, v(-2.6, 1.3, -3.6), v(2.6, 2.7, 3.6), DARK);
        }
        HOUSE => {
            block(m, v(-2., 2.7, -2.), v(2., 3.3, 2.), DARK);
            block(m, v(-7., 3.3, -3.), v(3., 4.1, 3.), DARK);
            block(m, v(-6.2, 4.1, -2.9), v(-0.6, 7.6, 1.1), YELLOW);
            block(m, v(-7.9, 3.5, -3.3), v(-6.2, 7.2, 3.3), CONCRETE);
            block(m, v(-0.4, 4.1, 1.2), v(3.2, 7.5, 3.1), GLASS);
            block(m, v(-0.6, 7.5, 1.1), v(3.4, 7.9, 3.2), YELLOW);
            for z in [-1.4, 1.4] {
                bar(m, v(-5.5, 7.4, z), v(-4., 13., 0.), 0.2, DARK);
                bar(m, v(-1., 4.1, z), v(-4., 13., 0.), 0.2, DARK);
            }
        }
        BOOM => {
            // Slim at the foot and the tip, full in between.
            let half = |x: f32| 0.35 + 1.05 * (x / 8.).min((BOOM_LENGTH - x) / 10.).clamp(0., 1.);
            let ring = |x: f32| { let h = half(x); [v(x, h, h), v(x, h, -h), v(x, -h, -h), v(x, -h, h)] };
            let steps = 16;
            for i in 0..steps {
                let at = |k: usize| BOOM_LENGTH * k as f32 / steps as f32;
                let (a, b) = (ring(at(i)), ring(at(i + 1)));
                for k in 0..4 {
                    bar(m, a[k], b[k], 0.17, YELLOW);
                    let next = (k + 1) % 4;
                    bar(m, a[k], a[next], 0.08, YELLOW);
                    if (i + k) % 2 == 0 { bar(m, a[k], b[next], 0.09, YELLOW); } else { bar(m, a[next], b[k], 0.09, YELLOW); }
                }
            }
            block(m, v(BOOM_LENGTH - 0.6, -0.9, -0.5), v(BOOM_LENGTH + 0.7, 0.6, 0.5), RED);
        }
        BEAMS => {
            block(m, v(-0.55, -1.3, -0.55), v(0.55, 0., 0.55), RED);
            for x in [-4., 4.] { bar(m, v(0., -1.2, 0.), v(x, -4.4, 0.), 0.07, DARK); }
            for (y, z) in [(-5., -0.8), (-5., 0.), (-5., 0.8), (-4.5, -0.4), (-4.5, 0.4)] {
                block(m, v(-7.5, y, z - 0.3), v(7.5, y + 0.42, z + 0.3), RED);
            }
        }
        BUCKET => {
            block(m, v(-0.55, -1.3, -0.55), v(0.55, 0., 0.55), RED);
            for x in [-1.4, 1.4] { bar(m, v(0., -1.2, 0.), v(x, -3.4, 0.), 0.08, DARK); }
            block(m, v(-1.7, -5.2, -1.7), v(1.7, -3.4, 1.7), CONCRETE);
            block(m, v(-1., -6.4, -1.), v(1., -5.2, 1.), DARK);
        }
        PLANT => {
            block(m, v(-0.55, -1.3, -0.55), v(0.55, 0., 0.55), RED);
            for (x, z) in [(-2., -1.4), (2., -1.4), (2., 1.4), (-2., 1.4)] {
                bar(m, v(0., -1.2, 0.), v(x, -3.4, z), 0.07, DARK);
            }
            block(m, v(-2.4, -5.8, -1.8), v(2.4, -3.4, 1.8), PANEL);
            block(m, v(-2., -3.4, -1.3), v(-0.3, -3.1, 1.3), DARK);
            block(m, v(0.3, -3.4, -1.3), v(2., -3.1, 1.3), DARK);
        }
        _ => {
            block(m, v(-0.55, -1.3, -0.55), v(0.55, 0., 0.55), RED);
            if part == PANELS {
                for (x, z) in [(-3.4, -2.4), (3.4, -2.4), (3.4, 2.4), (-3.4, 2.4)] {
                    bar(m, v(0., -1.2, 0.), v(x, -4.6, z), 0.07, DARK);
                }
                block(m, v(-3.8, -5.2, -2.8), v(3.8, -4.6, 2.8), PANEL);
            }
        }
    }
    (mesh, colors.concat())
}

/// Ground taken by something that stands on it.
#[derive(Clone, Copy, Debug)]
pub(in crate::graphics::render_pipeline) struct Plot {
    pub at: Vec3,
    pub yaw: f32,
    pub half: Vec2,
    pub height: f32,
}

impl Plot {
    /// How far a place on the ground is from its walls.
    pub(super) fn gap(&self, p: Vec3) -> f32 {
        let local = Quat::from_rotation_y(-self.yaw) * (p - self.at);
        (Vec2::new(local.x, local.z).abs() - self.half).max(Vec2::ZERO).length()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Machine { Tower, Crawler }

/// Where the machine stands and where its loads lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::graphics::render_pipeline) struct Stand {
    machine: Machine,
    base: Vec3,
    yard: Vec3,
    /// Way in and out for a machine that drives.
    away: Vec3,
    scale: f32,
    /// What the jib has to clear above the ground.
    clear: f32,
}

/// Find room for a machine, or none. `ground` is the drawn terrain.
pub(in crate::graphics::render_pipeline) fn stand(
    site: &Plot, seed: u32, others: &[Plot], ground: impl Fn(Vec3) -> Option<f32>,
) -> Option<Stand> {
    let reach = site.half.length();
    if reach < 24. || site.height < 10. { return None; }
    let tower = site.height > 42. || reach > 85.;
    let order = [Machine::Tower, Machine::Crawler];
    let spin = Quat::from_rotation_y(site.yaw);
    let first = (noise(seed, 3) * 8.) as usize;
    let near = |p: Vec3| others.iter().map(|o| o.gap(p)).fold(f32::INFINITY, f32::min);
    for machine in if tower { &order[..] } else { &order[1..] } {
        let (scale, room) = match machine {
            Machine::Tower => ((reach / 45.).clamp(0.7, 1.4), 6.),
            Machine::Crawler => ((reach / 45.).clamp(0.75, 1.15), 12.),
        };
        for k in 0..8 {
            // Corners and sides, starting anywhere and going round either way.
            let slot = if noise(seed, 4) < 0.5 { first + k } else { first + 8 - k } % 8;
            let way = Quat::from_rotation_y(slot as f32 * std::f32::consts::FRAC_PI_4) * Vec3::X;
            let dir = Vec2::new(way.x, way.z);
            // Outside the scaffolding.
            let edge = site.half + Vec2::splat(8. + room * scale * 0.8);
            let snap = |v: f32| if v.abs() < 0.3 { 0. } else { v.signum() };
            let local = Vec3::new(snap(dir.x) * edge.x, 0., snap(dir.y) * edge.y);
            let out = spin * local.normalize_or(Vec3::X);
            let mut base = site.at + spin * local;
            let along = out.cross(Vec3::Y) * if noise(seed, 5) < 0.5 { 1. } else { -1. };
            let yard = [along, -along].map(|a| base + (a * 15. + out * 7.) * scale)
                .into_iter().find(|&p| near(p) > 7. * scale && site.gap(p) > 5. * scale);
            let Some(mut yard) = yard else { continue };
            let away = out * 34. * scale;
            let drives = *machine == Machine::Crawler;
            if near(base) < room * scale { continue; }
            if drives && [0.5, 1.].iter().any(|t| near(base + away * *t) < room * scale) { continue; }
            // Level, dry-footed ground only.
            let (Some(y0), Some(y1)) = (ground(base), ground(yard)) else { continue };
            if (y0 - site.at.y).abs() > 4. || (y1 - site.at.y).abs() > 5. { continue; }
            base.y = y0;
            yard.y = y1;
            let mut clear = site.height;
            for o in others.iter().filter(|o| o.gap(base) < 46. * scale) {
                clear = clear.max(o.at.y + o.height - site.at.y);
            }
            if clear > if drives { 44. } else { 66. * scale } { continue; }
            return Some(Stand { machine: *machine, base, yard, away, scale, clear });
        }
    }
    None
}

impl Stand {
    /// Someone has since built where it stands.
    pub(in crate::graphics::render_pipeline) fn blocked(&self, others: &[Plot]) -> bool {
        others.iter().any(|o| o.gap(self.base) < 3.)
    }
}

pub(super) fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A hook on its rope, with or without a load.
pub(super) fn sling(from: Vec3, hook: Vec3, turned: Quat, load: Option<u32>, mut put: impl FnMut(usize, Mat4)) {
    put(CABLE, Mat4::from_scale_rotation_translation(
        Vec3::new(1., from.distance(hook).max(0.1), 1.),
        Quat::from_rotation_arc(Vec3::NEG_Y, (hook - from).normalize_or(Vec3::NEG_Y)), from));
    let part = load.map_or(HOOK, |k| [BEAMS, PANELS, PLANT, PANELS][k as usize % 4]);
    put(part, Mat4::from_rotation_translation(turned, hook));
}

/// Mesh index and world transform of every visible part, and how solid the
/// machine is while it comes and goes.
pub(in crate::graphics::render_pipeline) fn pose(site: &Plot, stand: &Stand, done: f32, seed: u32) -> (Vec<(usize, Mat4)>, f32) {
    let Stand { machine, base, yard, away, scale, clear } = *stand;
    let tower = machine == Machine::Tower;
    let up = if tower { ease(0., 0.12, done) * (1. - ease(0.93, 1., done)) } else { ease(0., 0.13, done) * (1. - ease(0.9, 1., done)) };
    if done <= 0.002 || (tower && up <= 0.02) { return (Vec::new(), 0.); }
    let spin = Quat::from_rotation_y(site.yaw);
    let livery = (noise(seed, 6) * LIVERIES.len() as f32) as usize % LIVERIES.len() * PARTS;

    // A big building takes many lifts, a small one two or three. No two take
    // the same time, end at the same place or carry the same thing.
    let clock = done * (2.4 + ((site.half.length() - 24.) / 14.).clamp(0., 5.));
    let turn_at = |k: u32| if k == 0 { 0. } else { k as f32 + 0.6 * (noise(seed ^ k.wrapping_mul(0x51F1), 20) - 0.5) };
    let mut turn = clock as u32;
    if clock < turn_at(turn) { turn = turn.saturating_sub(1); } else if clock >= turn_at(turn + 1) { turn += 1; }
    let u = (clock - turn_at(turn)) / (turn_at(turn + 1) - turn_at(turn));
    let r = |lane| noise(seed ^ turn.wrapping_mul(0x9E37), lane);
    let goal = site.at + spin * Vec3::new((r(11) - 0.5) * 1.3 * site.half.x, 0., (r(12) - 0.5) * 1.3 * site.half.y);
    let cargo = [BEAMS, PANELS, BUCKET, PLANT][((r(13) * 2.) as usize + (done * 2.6) as usize).min(3)];

    let far = if tower { 41. } else { BOOM_LENGTH * 0.86 } * scale;
    let polar = |p: Vec3| {
        let d = p - base;
        ((-d.z).atan2(d.x), d.with_y(0.).length().clamp(9. * scale, far))
    };
    let ((a0, r0), (a1, r1)) = (polar(yard), polar(goal));
    let across = (a1 - a0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let out = ease(0.12, 0.42, u) * (1. - ease(0.68, 0.94, u));
    // The hook travels while the jib is still settling.
    let run = ease(0.18, 0.48, u) * (1. - ease(0.66, 0.9, u));
    let angle = a0 + across * out;
    let length = r0 + (r1 - r0) * run;
    let low_yard = 1. - ease(0., 0.12, u) + ease(0.9, 1., u);
    let low_work = ease(0.44, 0.56, u) * (1. - ease(0.62, 0.68, u));
    let work = site.at.y + site.height * done + 7.;
    let turned = Quat::from_rotation_y(angle);
    let whole = |at: Vec3, turn: f32| Mat4::from_scale_rotation_translation(Vec3::splat(scale), Quat::from_rotation_y(turn), at);
    let rope = |from: Vec3, to: Vec3| Mat4::from_scale_rotation_translation(
        Vec3::new(scale, from.distance(to).max(0.1), scale),
        Quat::from_rotation_arc(Vec3::NEG_Y, (to - from).normalize_or(Vec3::NEG_Y)), from);
    let hook = |parts: &mut Vec<(usize, Mat4)>, tip: Vec3, carry: f32| {
        let low = base.y + 8. * scale;
        let y = (carry + (low - carry) * low_yard + (work - carry) * low_work).clamp(low.min(carry), carry.max(low));
        // Loads swing a little behind the jib.
        let sway = turned * Vec3::Z * (1.4 * scale * (u * 21.).sin() * out * (1. - low_work));
        let at = tip.with_y(y) + sway;
        parts.push((CABLE, rope(tip, at)));
        parts.push((if u < 0.59 { cargo } else { HOOK }, whole(at, angle * 0.6 + site.yaw + 3. * r(14))));
    };

    let mut parts = Vec::with_capacity(6);
    let solid;
    if tower {
        solid = 1.;
        let top = base + Vec3::Y * ((clear + 24.) * up);
        parts.push((MAST, whole(top - Vec3::Y * TALL * scale, site.yaw)));
        parts.push((JIB, whole(top, angle)));
        // Nothing hangs from a mast that is still climbing out of the ground.
        if up > 0.6 {
            let tip = top + turned * Vec3::X * length;
            parts.push((TROLLEY, whole(tip, angle)));
            hook(&mut parts, tip, top.y - 5. * scale);
        }
    } else {
        solid = ease(0., 0.05, done) * (1. - ease(0.96, 1., done));
        let spot = base + away * (1. - up);
        let heading = (-away.z).atan2(away.x);
        parts.push((TRACKS, whole(spot, heading)));
        // It travels with the boom over its nose.
        let ready = ease(0.8, 1., up);
        let home = heading + std::f32::consts::PI;
        let face = home + ((angle - home + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI) * ready;
        let long = BOOM_LENGTH * scale;
        let lift = (length / long).clamp(0.1, 0.9).acos();
        let pitch = 0.5 + (lift - 0.5) * ready;
        let foot = spot + Quat::from_rotation_y(face) * Vec3::new(1.6, 4., -1.) * scale;
        let turn = Quat::from_rotation_y(face) * Quat::from_rotation_z(pitch);
        let tip = foot + turn * Vec3::X * long;
        parts.push((HOUSE, whole(spot, face)));
        parts.push((BOOM, Mat4::from_scale_rotation_translation(Vec3::splat(scale), turn, foot)));
        parts.push((CABLE, rope(tip, spot + Quat::from_rotation_y(face) * Vec3::new(-4., 13., 0.) * scale)));
        if up > 0.98 { hook(&mut parts, tip, (base.y + clear + 14.).min(tip.y - 4. * scale)); }
    }
    for part in &mut parts { part.0 += livery; }
    (parts, solid)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: Plot = Plot { at: Vec3::ZERO, yaw: 0.3, half: Vec2::new(30., 30.), height: 30. };

    #[test]
    fn faces_point_outward_and_work_stops_with_the_builder() {
        for part in MAST..PARTS {
            let (mesh, _) = build(part);
            assert!(!mesh.indices.is_empty() && mesh.vertices.len() < 65_000);
            for tri in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(mesh.vertices[tri[i] as usize].position));
                assert!((b - a).cross(c - a).dot(Vec3::from(mesh.vertices[tri[0] as usize].normal)) > 0.);
            }
        }
        let stand = stand(&SITE, 9, &[], |_| Some(0.)).unwrap();
        let at = |done| pose(&SITE, &stand, done, 9).0;
        assert!(at(0.).is_empty());
        assert_eq!(at(0.4), at(0.4));
        assert_ne!(at(0.4), at(0.42));
    }

    #[test]
    fn machines_only_stand_on_free_level_ground() {
        for seed in 0..64 {
            let other = Plot { at: Vec3::new(75., 0., 0.), ..SITE };
            let found = stand(&SITE, seed, &[other], |_| Some(0.)).unwrap();
            assert!(other.gap(found.base) > 8. && other.gap(found.yard) > 5. && SITE.gap(found.base) > 5.);
            // Walled in, on a cliff or too small: work goes on without one.
            let wall: Vec<_> = (0..8).map(|i| Plot {
                at: Quat::from_rotation_y(i as f32 * std::f32::consts::FRAC_PI_4) * Vec3::X * 62., ..SITE
            }).collect();
            assert!(stand(&SITE, seed, &wall, |_| Some(0.)).is_none());
            assert!(stand(&SITE, seed, &[], |_| Some(20.)).is_none());
            assert!(stand(&Plot { half: Vec2::splat(10.), ..SITE }, seed, &[], |_| Some(0.)).is_none());
        }
    }
}
