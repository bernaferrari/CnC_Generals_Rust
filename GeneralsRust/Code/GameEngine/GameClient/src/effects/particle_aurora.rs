//! What radiation looks like: an aurora standing on the ground it poisoned.
//!
//! Curtains of light follow lines of equal dose. They rise where the dose is
//! worst, fold in the air and walk slowly outward, sinking as it weakens, and
//! go out where the ground is safe. Two craters that meet share one set of
//! curtains because they share one dose. All of it is a function of the dose
//! and the clock; nothing is simulated or kept.
use super::*;
use generals_sim::environment::landscape::Cell;
use generals_sim::material::Material;
use glam::Vec2;

/// Spacing of the ground cells and of the finer net the curtains are cut from.
const CELL: f32 = 16.;
const NET: f32 = 16. / 3.;
/// Dose where a curtain is born and where it dies.
const WORST: f32 = 3.4;
const SAFE: f32 = 0.22;
const CURTAINS: usize = 4;
/// Seconds a curtain needs to walk from the crater to safe ground.
const WALK: f32 = 26.;

#[derive(Clone, Copy, Default)]
struct Node {
    dose: f32,
    height: f32,
    known: f32,
}

struct Dose {
    low: Vec2,
    wide: usize,
    tall: usize,
    nodes: Vec<Node>,
}

impl Dose {
    fn of(cells: &[(Vec2, Cell)], visible: &impl Fn(Vec3) -> bool) -> Option<Self> {
        let hot = || cells.iter().filter(|(p, c)| {
            c.fallout > 0.1 && c.material != Material::Water && c.water < 0.12 && visible(Vec3::new(p.x, c.height, p.y))
        });
        let (mut low, mut high) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for (p, _) in hot() { low = low.min(*p); high = high.max(*p); }
        if !low.is_finite() { return None; }
        low -= CELL;
        let size = ((high + CELL - low) / CELL).round() + 1.;
        let (wide, tall) = (size.x as usize, size.y as usize);
        // A corrupt position must not ask for a map of the world.
        if wide * tall > 1 << 18 { return None; }
        let mut nodes = vec![Node::default(); wide * tall];
        for (p, c) in hot() {
            let g = ((*p - low) / CELL).round();
            nodes[g.y as usize * wide + g.x as usize] = Node {
                dose: c.fallout * (1. - 0.7 * c.saturation()), height: c.height, known: 1.,
            };
        }
        // Curtains fold past the last poisoned cell. Carry the floor out to
        // the rim, or their feet would drop to the bottom of the map.
        while nodes.iter().any(|n| n.known == 0.) {
            let before = nodes.clone();
            for (i, node) in nodes.iter_mut().enumerate().filter(|(_, n)| n.known == 0.) {
                let (x, y) = (i % wide, i / wide);
                let beside = [(x > 0, i.wrapping_sub(1)), (x + 1 < wide, i + 1), (y > 0, i.wrapping_sub(wide)), (y + 1 < tall, i + wide)];
                let (sum, count) = beside.iter().filter(|(inside, k)| *inside && before[*k].known > 0.)
                    .fold((0., 0.), |(sum, count), (_, k)| (sum + before[*k].height, count + 1.));
                if count > 0. { *node = Node { height: sum / count, known: 1., ..*node }; }
            }
        }
        // Dose is kept in squares. Soften it once along each axis or every
        // fold turns at a right angle.
        for step in [1, wide] {
            let sharp: Vec<f32> = nodes.iter().map(|n| n.dose).collect();
            for (i, node) in nodes.iter_mut().enumerate() {
                let (along, length) = if step == 1 { (i % wide, wide) } else { (i / wide, tall) };
                let left = if along > 0 { sharp[i - step] } else { 0. };
                let right = if along + 1 < length { sharp[i + step] } else { 0. };
                node.dose = 0.5 * sharp[i] + 0.25 * (left + right);
            }
        }
        Some(Self { low, wide, tall, nodes })
    }

    /// Dose and floor height at a ground point.
    fn at(&self, p: Vec2) -> (f32, f32) {
        let g = ((p - self.low) / CELL).clamp(Vec2::ZERO, Vec2::new(self.wide as f32 - 1.001, self.tall as f32 - 1.001));
        let (x, y) = (g.x as usize, g.y as usize);
        let f = g.fract();
        let (mut dose, mut height, mut known) = (0., 0., 0.);
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let node = self.nodes[(y + j) * self.wide + x + i];
            let pick = |a: f32, one: usize| if one == 1 { a } else { 1. - a };
            let share = pick(f.x, i) * pick(f.y, j);
            dose += node.dose * share;
            let w = node.known * (share + 1e-4);
            height += node.height * w;
            known += w;
        }
        (dose, if known > 0. { height / known } else { 0. })
    }
}

/// The air folds the lines of dose. Neighbours share corners, so a curtain
/// stays whole however hard it folds.
fn fold(p: Vec2, time: f32) -> Vec2 {
    let slow = Vec2::new(
        (p.y * 0.043 + time * 0.21).sin() + 0.7 * (p.x * 0.071 - time * 0.17 + 1.3).sin(),
        (p.x * 0.039 - time * 0.19 + 2.1).sin() + 0.7 * (p.y * 0.067 + time * 0.15).sin(),
    );
    p + 11. * slow + 2.6 * Vec2::new((p.y * 0.19 + time * 0.6).sin(), (p.x * 0.17 - time * 0.5).sin())
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn curtains(field: &Dose, time: f32, wind: Vec2) -> Vec<ParticleVertex> {
    let cols = (field.wide - 1) * (CELL / NET).round() as usize + 1;
    let rows = (field.tall - 1) * (CELL / NET).round() as usize + 1;
    let net: Vec<(Vec2, f32, f32)> = (0..rows * cols).map(|i| {
        let p = field.low + NET * Vec2::new((i % cols) as f32, (i / cols) as f32);
        // The worst ground is evenly bad. Slow swells in the air give the
        // curtains something to follow there; they fade with the dose.
        let swell = (p.x * 0.052 + 0.23 * time).sin() * (p.y * 0.047 - 0.19 * time + 0.8).sin()
            + 0.5 * (0.031 * (p.x - p.y) + 0.13 * time).sin();
        (p, field.at(fold(p, time)).0 * (0.62 * swell).exp(), field.at(p).1)
    }).collect();
    let mut out = Vec::new();
    for k in 0..CURTAINS {
        let walk = (time / WALK + k as f32 / CURTAINS as f32).fract();
        let level = WORST * (SAFE / WORST).powf(walk);
        let show = smooth(0., 0.16, walk) * (1. - smooth(0.74, 1., walk));
        if show < 0.01 { continue; }
        let danger = 1. - walk;
        for y in 0..rows - 1 {
            for x in 0..cols - 1 {
                let i = y * cols + x;
                // Two triangles never disagree about how a line crosses them.
                for tri in [[i, i + 1, i + cols + 1], [i, i + cols + 1, i + cols]] {
                    let mut ends = [(Vec2::ZERO, 0.); 2];
                    let mut n = 0;
                    for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
                        let (a, b) = (net[a.min(b)], net[a.max(b)]);
                        if (a.1 > level) != (b.1 > level) && n < 2 {
                            let t = (level - a.1) / (b.1 - a.1);
                            ends[n] = (a.0.lerp(b.0, t), a.2 + (b.2 - a.2) * t);
                            n += 1;
                        }
                    }
                    if n < 2 { continue; }
                    let [(a, ha), (b, hb)] = ends;
                    let foot = |p: Vec2, h: f32| p.extend(h);
                    let (a, b) = (foot(a, ha), foot(b, hb));
                    if a.distance_squared(b) < 0.01 { continue; }
                    let tall = 20. + 40. * danger;
                    out.push(ParticleVertex {
                        position: ((a + b) * 0.5).into(),
                        size: [tall; 2],
                        color: [wind.x, wind.y, k as f32 * 17.3, 1.],
                        uv_rect: (b - a).extend(danger).to_array(),
                        alpha: show,
                        ..Default::default()
                    });
                }
            }
        }
    }
    out
}

impl ParticleRenderFrame {
    /// Raise the curtains over every contaminated cell in sight.
    pub(super) fn add_aurora(&mut self, mirror: Option<&mut Self>, cells: &[(Vec2, Cell)], visible: &impl Fn(Vec3) -> bool) {
        let Some(field) = Dose::of(cells, visible) else { return };
        let wind = cells.first().map_or(Vec2::ZERO, |(_, c)| c.wind.clamp_length_max(10.));
        let vertices = curtains(&field, self.uniforms.time, wind);
        if vertices.is_empty() { return; }
        let batch = PreparedParticleBatch {
            heat: None, impact: None, plume_base: None, burst: false, exhaust: None, taint: None, emits_heat: false,
            shader_type: ParticleShaderType::Additive, field: FieldShader::Aurora, verify_artwork: false,
            texture_name: "EXSmokePuff.tga".into(), vertices,
        };
        for frame in mirror.filter(|r| r.uniforms.source_z_up != 0).into_iter().chain([self]) {
            frame.particles_rendered += batch.vertices.len();
            frame.batches.push(batch.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crater(scale: f32) -> Vec<(Vec2, Cell)> {
        (0..400).map(|i| {
            let p = Vec2::new((i % 20) as f32, (i / 20) as f32) * CELL;
            let out = p.distance(Vec2::splat(152.)) / 110.;
            (p, Cell { fallout: scale * 4. * (1. - out).max(0.), height: 5., ..Default::default() })
        }).collect()
    }

    fn draw(cells: &[(Vec2, Cell)], time: f32) -> Vec<ParticleVertex> {
        Dose::of(cells, &|_| true).map_or(vec![], |d| curtains(&d, time, Vec2::ZERO))
    }

    #[test]
    fn curtains_stand_only_on_poisoned_ground() {
        let hot = draw(&crater(1.), 3.);
        assert!(hot.len() > 60 && hot.len() < 2500, "{}", hot.len());
        for v in &hot {
            assert!(Vec2::new(v.position[0], v.position[1]).distance(Vec2::splat(152.)) < 160.);
            assert!((v.position[2] - 5.).abs() < 1e-3);
        }
        assert!(draw(&crater(0.), 3.).is_empty());
        assert!(draw(&crater(0.3), 3.).len() < hot.len());
    }

    #[test]
    fn a_curtain_has_no_loose_ends() {
        // Every end inside the field meets another one.
        let all = draw(&crater(1.), 3.);
        let ends: Vec<_> = all.iter().flat_map(|v| {
            let (p, d) = (Vec3::from(v.position), Vec3::new(v.uv_rect[0], v.uv_rect[1], v.uv_rect[2]) * 0.5);
            [(p - d, v.color[2]), (p + d, v.color[2])]
        }).collect();
        let loose = ends.iter().enumerate().filter(|(i, a)| {
            !ends.iter().enumerate().any(|(j, b)| *i != j && a.1 == b.1 && a.0.distance(b.0) < 0.12)
        }).count();
        assert!(loose * 50 < ends.len(), "{loose} of {}", ends.len());
    }
}
