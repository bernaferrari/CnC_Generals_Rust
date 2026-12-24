//! The tower crane beside every building that goes up. It climbs out of the
//! ground, swings panels from the yard to the part being worked on and folds
//! away when the job is done. Progress of the building is its only clock, so
//! it stops when the builder does and needs no state of its own.
//! Y up, X along the jib, one unit is one world unit.
use super::{W3DMesh, W3DVertex};
use crate::game_logic::gunnery::noise;
use glam::{Mat4, Vec3};

pub(in crate::graphics::render_pipeline) const MODEL: &str = "@crane";
const MAST: usize = 0;
const JIB: usize = 1;
const TROLLEY: usize = 2;
const CABLE: usize = 3;
const HOOK: usize = 4;
const LOAD: usize = 5;

const TALL: f32 = 96.;
const YELLOW: usize = 0;
const DARK: usize = 1;
const CONCRETE: usize = 2;
const GLASS: usize = 3;
const PANEL: usize = 4;
const RED: usize = 5;
const COLORS: [[u8; 4]; 6] = [
    [232, 166, 36, 255], [58, 62, 68, 255], [158, 154, 146, 255],
    [70, 102, 122, 255], [176, 178, 176, 255], [206, 52, 34, 255],
];

fn quad(mesh: &mut W3DMesh, corners: [Vec3; 4], paint: usize) {
    let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
    let base = mesh.vertices.len() as u32;
    mesh.vertices.extend(corners.map(|p| W3DVertex {
        position: p.to_array(), normal: normal.to_array(),
        uv: [(paint as f32 + 0.5) / COLORS.len() as f32, 0.5], color: [1.; 4],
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

fn bar(mesh: &mut W3DMesh, a: Vec3, b: Vec3, half: f32, paint: usize) {
    let (u, v) = (b - a).normalize().any_orthonormal_pair();
    prism(mesh, a, b, u * half, v * half, paint, false);
}

fn block(mesh: &mut W3DMesh, low: Vec3, high: Vec3, paint: usize) {
    let (mid, half) = ((low + high) * 0.5, (high - low) * 0.5);
    prism(mesh, mid.with_y(low.y), mid.with_y(high.y), Vec3::Z * half.z, Vec3::X * half.x, paint, true);
}

pub(in crate::graphics::render_pipeline) fn build(part: usize) -> (W3DMesh, Vec<u8>) {
    let mut mesh = W3DMesh::new(format!("CRANE{part}"));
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
        _ => {
            block(m, v(-0.55, -1.3, -0.55), v(0.55, 0., 0.55), RED);
            if part == LOAD {
                for (x, z) in [(-3.4, -2.4), (3.4, -2.4), (3.4, 2.4), (-3.4, 2.4)] {
                    bar(m, v(0., -1.2, 0.), v(x, -4.6, z), 0.07, DARK);
                }
                block(m, v(-3.8, -5.2, -2.8), v(3.8, -4.6, 2.8), PANEL);
            }
        }
    }
    (mesh, COLORS.concat())
}

pub(in crate::graphics::render_pipeline) struct Site {
    pub at: Vec3,
    pub yaw: f32,
    /// Reach of the footprint and height of the finished building.
    pub radius: f32,
    pub height: f32,
    /// 0 to 1.
    pub done: f32,
    pub seed: u32,
}

fn ease(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Mesh index and world transform of every visible part.
pub(in crate::graphics::render_pipeline) fn pose(site: &Site) -> Vec<(usize, Mat4)> {
    let scale = (site.radius / 40.).clamp(0.7, 1.5);
    let up = ease(0., 0.10, site.done) * (1. - ease(0.95, 1., site.done));
    if up <= 0.02 { return Vec::new(); }
    let side = if noise(site.seed, 3) < 0.5 { 1. } else { -1. };
    let spin = glam::Quat::from_rotation_y(site.yaw);
    let base = site.at + spin * Vec3::new(-0.72, 0., 0.72 * side) * site.radius;
    let top = base + Vec3::Y * ((site.height + 24.) * up);

    // One lift: swing out loaded, lower, let go, rise and come back empty.
    let clock = site.done * 7.;
    let (turn, u) = (clock.floor() as u32, clock.fract());
    let goal = |k: u32| {
        let r = |lane| noise(site.seed ^ k.wrapping_mul(0x9E37), lane) - 0.5;
        site.at + spin * Vec3::new(r(11), 0., r(12)) * (1.1 * site.radius)
    };
    let yard = base + spin * Vec3::new(-0.75, 0., 0.35 * side) * (0.8 * site.radius);
    let polar = |p: Vec3| {
        let d = p - base;
        ((-d.z).atan2(d.x), d.with_y(0.).length().clamp(7. * scale, 41. * scale))
    };
    let ((a0, r0), (a1, r1)) = (polar(yard), polar(goal(turn)));
    let across = (a1 - a0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let out = ease(0.10, 0.40, u) * (1. - ease(0.68, 0.92, u));
    // The trolley runs while the jib is still settling.
    let run = ease(0.16, 0.46, u) * (1. - ease(0.66, 0.88, u));
    let angle = a0 + across * out;
    let far = r0 + (r1 - r0) * run;
    let sag = site.height + 24.;
    let work = site.at.y + site.height * site.done + 7.;
    let carry = top.y - 5. * scale;
    let low_yard = 1. - ease(0., 0.10, u) + ease(0.90, 1., u);
    let low_work = ease(0.42, 0.54, u) * (1. - ease(0.62, 0.68, u));
    let hook = (carry + (base.y + 8. - carry) * low_yard + (work - carry) * low_work).clamp(base.y + 1., carry.max(base.y + 1.));

    let whole = |at: Vec3, turn: f32| Mat4::from_scale_rotation_translation(Vec3::splat(scale), glam::Quat::from_rotation_y(turn), at);
    let hang = top + glam::Quat::from_rotation_y(angle) * Vec3::X * far;
    let mut parts = vec![
        (MAST, whole(top - Vec3::Y * TALL * scale, site.yaw)),
        (JIB, whole(top, angle)),
        (TROLLEY, whole(hang, angle)),
        (CABLE, Mat4::from_scale_rotation_translation(
            Vec3::new(scale, (hang.y - hook).max(0.1), scale), glam::Quat::from_rotation_y(angle), hang,
        )),
        (if u < 0.58 { LOAD } else { HOOK }, whole(hang.with_y(hook), angle * 0.6 + site.yaw)),
    ];
    // Nothing hangs from a mast that is still climbing out of the ground.
    if up * sag < 20. { parts.truncate(2); }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_point_outward_and_work_stops_with_the_builder() {
        for part in MAST..=LOAD {
            let (mesh, _) = build(part);
            assert!(!mesh.indices.is_empty() && mesh.vertices.len() < 65_000);
            for tri in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(mesh.vertices[tri[i] as usize].position));
                assert!((b - a).cross(c - a).dot(Vec3::from(mesh.vertices[tri[0] as usize].normal)) > 0.);
            }
        }
        let site = |done| Site { at: Vec3::ZERO, yaw: 0.3, radius: 40., height: 30., done, seed: 9 };
        assert!(pose(&site(0.)).is_empty() && pose(&site(1.)).is_empty());
        assert_eq!(pose(&site(0.4)), pose(&site(0.4)));
        assert_ne!(pose(&site(0.4)), pose(&site(0.42)));
    }
}
