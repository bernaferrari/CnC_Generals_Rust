//! Grow one mesh per habit in a unit space: Z up, one unit tall, one unit of
//! reach. Leaf clusters turn to the camera, so a crown is full from any side
//! and from above. Boughs, fronds and strands are bent ribbons.
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Habit {
    Broad,
    Airy,
    Fir,
    Column,
    Weeping,
    Palm,
    Bush,
    Bamboo,
    Reed,
    Bare,
}

impl Habit {
    pub const ALL: [Self; 10] = [
        Self::Broad, Self::Airy, Self::Fir, Self::Column, Self::Weeping,
        Self::Palm, Self::Bush, Self::Bamboo, Self::Reed, Self::Bare,
    ];
    /// Each habit has siblings, so a stand never repeats one silhouette.
    pub const SIBLINGS: usize = 3;

    /// Crown radius over height. Growth is laid out for this proportion.
    pub fn aspect(self) -> f32 {
        match self {
            Self::Broad => 0.50,
            Self::Airy => 0.36,
            Self::Fir => 0.33,
            Self::Column => 0.20,
            Self::Weeping => 0.58,
            Self::Palm => 0.46,
            Self::Bush => 0.85,
            Self::Bamboo => 0.40,
            Self::Reed => 0.45,
            Self::Bare => 0.40,
        }
    }
}

/// Pictures in the leaf atlas.
pub const CLUMP: f32 = 0.;
pub const NEEDLES: f32 = 1.;
pub const FROND: f32 = 2.;
pub const STRAND: f32 = 3.;
pub const FERN: f32 = 4.;
pub const TWIGS: f32 = 5.;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Leaf {
    pub at: [f32; 3],
    /// How freely it moves: 0 at the root of a bough, 1 at its tip.
    pub flex: f32,
    pub normal: [f32; 3],
    /// Order in which fire and blast take it. Negative is wood.
    pub hold: f32,
    /// Offset across the view, for clusters that face the camera.
    pub corner: [f32; 2],
    pub uv: [f32; 2],
    pub layer: f32,
    /// Light reaching this depth of the crown.
    pub open: f32,
    pub phase: f32,
    pub hue: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Growth {
    pub leaves: Vec<Leaf>,
    pub indices: Vec<u16>,
}

struct Grower {
    out: Growth,
    aspect: f32,
    seed: u32,
}

impl Grower {
    fn roll(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let x = ((self.seed >> ((self.seed >> 28) + 4)) ^ self.seed).wrapping_mul(277_803_737);
        ((x >> 22) ^ x) as f32 / u32::MAX as f32
    }

    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.roll()
    }

    fn push(&mut self, leaf: Leaf) -> u16 {
        self.out.leaves.push(leaf);
        (self.out.leaves.len() - 1) as u16
    }

    /// A tapering limb through the given points: (centre, radius).
    fn limb(&mut self, spine: &[(Vec3, f32)], sides: usize) {
        let mut previous = 0;
        for (k, &(at, radius)) in spine.iter().enumerate() {
            let ahead = spine[(k + 1).min(spine.len() - 1)].0;
            let behind = spine[k.saturating_sub(1)].0;
            let along = (ahead - behind).normalize_or(Vec3::Z);
            let x = along.any_orthonormal_vector();
            let y = along.cross(x);
            let start = self.out.leaves.len() as u16;
            for s in 0..=sides {
                let a = s as f32 / sides as f32 * TAU;
                let normal = x * a.cos() + y * a.sin();
                self.push(Leaf {
                    at: (at + normal * radius).to_array(),
                    flex: 0.,
                    normal: normal.to_array(),
                    hold: -1.,
                    corner: [0.; 2],
                    uv: [s as f32 / sides as f32, at.z],
                    layer: 0.,
                    open: 1.,
                    phase: 0.,
                    hue: 0.5,
                });
            }
            if k > 0 {
                for s in 0..sides as u16 {
                    let (a, b) = (previous + s, start + s);
                    self.out.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
                }
            }
            previous = start;
        }
    }

    /// What stays in the ground when the trunk snaps: a splintered ring
    /// round pale heartwood. The shader keeps it hidden while the tree stands.
    fn stump(&mut self, radius: f32) {
        let start = self.out.leaves.len() as u16;
        for i in 0..10 {
            let (s, c) = (i as f32 / 10. * TAU).sin_cos();
            let out = Vec3::new(c, s, 0.);
            let tall = if i % 2 == 0 { self.between(0.055, 0.12) } else { 0.034 };
            for (at, hold, hue) in [(out * radius * 1.25, -2., 0.5), (out * radius * 0.82 + Vec3::Z * tall, -2., 0.8)] {
                self.push(Leaf {
                    at: at.to_array(),
                    flex: 0.,
                    normal: out.to_array(),
                    hold,
                    corner: [0.; 2],
                    uv: [i as f32 / 10., at.z],
                    layer: 0.,
                    open: 1.,
                    phase: 0.,
                    hue,
                });
            }
        }
        let heart = self.push(Leaf {
            at: [0., 0., 0.026],
            flex: 0.,
            normal: [0., 0., 1.],
            hold: -2.,
            corner: [0.; 2],
            uv: [0.5, 0.],
            layer: 0.,
            open: 1.,
            phase: 0.,
            hue: 1.,
        });
        for i in 0..10u16 {
            let (a, b) = (start + 2 * i, start + 2 * ((i + 1) % 10));
            self.out.indices.extend([a, b, a + 1, b, b + 1, a + 1, a + 1, b + 1, heart]);
        }
    }

    /// A cluster of leaves that always faces the camera.
    fn cluster(&mut self, at: Vec3, normal: Vec3, size: f32, layer: f32, open: f32, flex: f32) {
        let turn = Vec2::from_angle(self.roll() * TAU);
        let (hold, phase, hue) = (self.roll(), self.roll(), self.roll());
        let start = self.out.leaves.len() as u16;
        for c in [Vec2::new(-1., -1.), Vec2::new(1., -1.), Vec2::new(1., 1.), Vec2::new(-1., 1.)] {
            self.push(Leaf {
                at: at.to_array(),
                flex,
                normal: normal.to_array(),
                hold,
                corner: (turn.rotate(c) * size).to_array(),
                uv: ((c + 1.) * 0.5).to_array(),
                layer,
                open,
                phase,
                hue,
            });
        }
        self.out.indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }

    /// A bent leaf along `spine`, folded along its rib. `fold` lifts the edges.
    fn ribbon(&mut self, spine: &[Vec3], width: f32, side: Vec3, fold: f32, layer: f32, open: (f32, f32)) {
        let (hold, phase, hue) = (self.roll(), self.roll(), self.roll());
        let last = (spine.len() - 1) as f32;
        let metric = Vec3::new(1., 1., 1. / self.aspect);
        let start = self.out.leaves.len() as u16;
        for (k, &at) in spine.iter().enumerate() {
            let t = k as f32 / last;
            let ahead = (spine[(k + 1).min(spine.len() - 1)] - spine[k.saturating_sub(1)]) * metric;
            let mut up = side.cross(ahead).normalize_or(Vec3::Z);
            if up.z < 0. {
                up = -up;
            }
            for e in [-1., 0., 1.] {
                let lift: f32 = if e == 0. { 0. } else { fold };
                self.push(Leaf {
                    at: (at + side * (e * width) + up * (lift * width) / metric).to_array(),
                    flex: t,
                    normal: (up - side * (e * fold * 1.2)).normalize().to_array(),
                    hold,
                    corner: [0.; 2],
                    uv: [e * 0.5 + 0.5, t],
                    layer,
                    open: open.0 + (open.1 - open.0) * t,
                    phase,
                    hue,
                });
            }
            if k > 0 {
                let (a, b) = (start + 3 * (k as u16 - 1), start + 3 * k as u16);
                for s in 0..2 {
                    self.out.indices.extend([a + s, a + s + 1, b + s, a + s + 1, b + s + 1, b + s]);
                }
            }
        }
    }

    /// Clusters over the surface of joined balls, none buried inside another.
    fn canopy(&mut self, balls: &[(Vec3, f32)], count: usize, size: f32, layer: f32) {
        let area: f32 = balls.iter().map(|b| b.1 * b.1).sum();
        let metric = Vec3::new(1., 1., 1. / self.aspect);
        let low = balls.iter().map(|b| b.0.z - b.1 * self.aspect).fold(f32::MAX, f32::min);
        let high = balls.iter().map(|b| b.0.z + b.1 * self.aspect).fold(f32::MIN, f32::max);
        let heart = Vec3::new(0., 0., low + (high - low) * 0.42);
        for &(centre, radius) in balls {
            let share = (count as f32 * radius * radius / area).ceil() as usize;
            for i in 0..share {
                let z = 1. - 2. * (i as f32 + 0.5) / share as f32;
                let ring = (1. - z * z).sqrt();
                let (s, c) = (i as f32 * 2.399_963 + centre.x * 9.).sin_cos();
                let out = Vec3::new(c * ring, s * ring, z);
                let reach = radius * self.between(0.80, 1.02);
                let at = centre + out * reach * Vec3::new(1., 1., 0.92 * self.aspect);
                let buried = balls.iter().any(|b| b.0 != centre && ((at - b.0) * metric).length() < b.1 * 0.78);
                if buried {
                    continue;
                }
                let height = (at.z - low) / (high - low);
                let normal = (out * 0.55 + ((at - heart) * metric).normalize_or(Vec3::Z) * 0.75).normalize();
                let open = (0.30 + 0.72 * height + 0.10 * out.z).clamp(0.22, 1.);
                let size = size * self.between(0.78, 1.22);
                self.cluster(at, normal, size, layer, open, 0.55 + 0.45 * height);
            }
            // The dark heart of the crown. It closes gaps without a surface.
            self.cluster(centre, Vec3::Z, radius * 0.92, layer, 0.16, 0.4);
        }
    }
}

pub fn grow(habit: Habit, sibling: usize) -> Growth {
    let mut g = Grower {
        out: Growth::default(),
        aspect: habit.aspect(),
        seed: 0x9e37 + 977 * sibling as u32 + 7919 * habit as u32,
    };
    for _ in 0..4 {
        g.roll();
    }
    if !matches!(habit, Habit::Bush | Habit::Bamboo | Habit::Reed) {
        g.stump(if habit == Habit::Palm { 0.05 } else { 0.062 });
    }
    match habit {
        Habit::Broad | Habit::Airy => broad(&mut g, habit == Habit::Airy),
        Habit::Fir => fir(&mut g),
        Habit::Column => column(&mut g),
        Habit::Weeping => weeping(&mut g),
        Habit::Palm => palm(&mut g),
        Habit::Bush => bush(&mut g),
        Habit::Bamboo => bamboo(&mut g),
        Habit::Reed => reed(&mut g),
        Habit::Bare => bare(&mut g),
    }
    g.out
}

fn trunk(g: &mut Grower, top: f32, radius: f32, lean: f32) -> Vec3 {
    let a = g.roll() * TAU;
    let side = Vec3::new(a.cos(), a.sin(), 0.) * lean;
    let bend = |t: f32| side * (t * t) + Vec3::Z * (top * t);
    g.limb(
        &[
            (bend(0.), radius * 1.75),
            (bend(0.07), radius * 1.12),
            (bend(0.45), radius * 0.92),
            (bend(1.), radius * 0.55),
        ],
        7,
    );
    bend(1.)
}

fn broad(g: &mut Grower, airy: bool) {
    let fork = trunk(g, if airy { 0.62 } else { 0.42 }, if airy { 0.028 } else { 0.046 }, 0.07);
    let mut balls = vec![(Vec3::new(0., 0., if airy { 0.84 } else { 0.76 }), if airy { 0.40 } else { 0.46 })];
    let count = if airy { 5 } else { 6 };
    let turn = g.roll() * TAU;
    for i in 0..count {
        let a = turn + (i as f32 + g.between(-0.22, 0.22)) * TAU / count as f32;
        let r = if airy { g.between(0.26, 0.40) } else { g.between(0.34, 0.46) };
        let out = (if airy { 0.66 } else { 0.86 }) - r * 0.55;
        let z = if airy { 0.42 + 0.085 * i as f32 } else { g.between(0.46, 0.66) };
        let at = Vec3::new(a.cos() * out, a.sin() * out, z);
        balls.push((at, r));
        g.limb(&[(fork * 0.88, 0.022), (fork.lerp(at, 0.55) + Vec3::Z * 0.03, 0.013), (at, 0.004)], 4);
    }
    if airy {
        g.canopy(&balls, 104, 0.175, CLUMP);
    } else {
        g.canopy(&balls, 150, 0.185, CLUMP);
    }
}

fn bush(g: &mut Grower) {
    let mut balls = vec![(Vec3::new(0., 0., 0.50), 0.58)];
    for i in 0..4 {
        let a = i as f32 * TAU / 4. + g.between(-0.5, 0.5);
        let r = g.between(0.28, 0.40);
        balls.push((Vec3::new(a.cos() * 0.56, a.sin() * 0.56, r * 0.80), r));
    }
    g.canopy(&balls, 60, 0.24, CLUMP);
}

fn column(g: &mut Grower) {
    trunk(g, 0.3, 0.030, 0.);
    for i in 0..86 {
        let t = i as f32 / 85.;
        let z = 0.06 + 0.90 * t;
        let reach = 0.86 * (1. - t).powf(0.62) * (0.35 + 0.65 * (t * 9.).min(1.));
        let (s, c) = (i as f32 * 2.399_963).sin_cos();
        let out = Vec3::new(c, s, 0.);
        let at = out * reach * g.between(0.72, 0.95) + Vec3::Z * z;
        let normal = (out + Vec3::Z * 0.42).normalize();
        g.cluster(at, normal, 0.24 + 0.24 * (1. - t), CLUMP, 0.42 + 0.58 * t, 0.3 + 0.7 * t);
    }
}

fn fir(g: &mut Grower) {
    g.limb(&[(Vec3::ZERO, 0.040), (Vec3::Z * 0.08, 0.026), (Vec3::Z * 0.97, 0.004)], 6);
    let tiers = 12;
    for tier in 0..tiers {
        let t = tier as f32 / (tiers - 1) as f32;
        let z = 0.17 + 0.77 * t.powf(0.92);
        let reach = 0.99 * (1. - t).powf(0.86) + 0.07;
        let boughs = 9 - (t * 5.) as usize;
        let turn = tier as f32 * 1.13 + g.between(-0.2, 0.2);
        for b in 0..boughs {
            let a = turn + (b as f32 + g.between(-0.16, 0.16)) * TAU / boughs as f32;
            let out = Vec3::new(a.cos(), a.sin(), 0.);
            let long = reach * g.between(0.82, 1.08);
            let droop = 0.10 + 0.06 * (1. - t);
            let spine: Vec<_> = (0..4)
                .map(|k| {
                    let u = k as f32 / 3.;
                    // Out and down under its own weight, then lifted at the tip.
                    let fall = droop * (1.55 * u - 0.72 * u * u);
                    out * (long * u) + Vec3::Z * (z + 0.055 * (1. - t) - fall)
                })
                .collect();
            let side = Vec3::new(-a.sin(), a.cos(), 0.);
            g.ribbon(&spine, long * (0.36 + 0.14 * t), side, -0.24, NEEDLES, (0.24 + 0.2 * t, 0.86 + 0.14 * t));
        }
    }
    for i in 0..3 {
        let a = i as f32 * TAU / 3.;
        let side = Vec3::new(a.cos(), a.sin(), 0.);
        g.ribbon(&[Vec3::Z * 0.88, Vec3::Z * 0.95, Vec3::Z * 1.03], 0.075, side, 0., NEEDLES, (0.9, 1.));
    }
}

/// A tree in winter: every bough forks twice and ends in twigs.
fn bare(g: &mut Grower) {
    let fork = trunk(g, 0.40, 0.046, 0.06);
    for i in 0..8 {
        let a = i as f32 * 2.399_963 + g.between(-0.3, 0.3);
        let t = i as f32 / 7.;
        let out = Vec3::new(a.cos(), a.sin(), 0.);
        let reach = 0.74 - 0.52 * t + g.between(-0.08, 0.08);
        let end = out * reach + Vec3::Z * (0.60 + 0.34 * t);
        let foot = fork * (0.72 + 0.28 * t);
        let elbow = foot.lerp(end, 0.5) + out * 0.06 - Vec3::Z * 0.03;
        g.limb(&[(foot, 0.030), (elbow, 0.019), (end, 0.007)], 5);
        for s in [-1f32, 1.] {
            let b = a + s * g.between(0.5, 0.9);
            let tip = elbow.lerp(end, 0.4) + Vec3::new(b.cos(), b.sin(), 0.) * 0.30 + Vec3::Z * g.between(0.05, 0.15);
            g.limb(&[(elbow.lerp(end, 0.25), 0.014), (tip, 0.004)], 3);
            g.cluster(tip, (out + Vec3::Z).normalize(), 0.24, TWIGS, 0.7, 0.8);
        }
        g.cluster(end, (out + Vec3::Z * 2.).normalize(), 0.27, TWIGS, 1., 1.);
    }
}

fn weeping(g: &mut Grower) {
    let fork = trunk(g, 0.50, 0.050, 0.06);
    let mut balls = vec![(Vec3::new(0., 0., 0.80), 0.40)];
    for i in 0..5 {
        let a = i as f32 * TAU / 5. + g.between(-0.2, 0.2);
        let at = Vec3::new(a.cos() * 0.50, a.sin() * 0.50, g.between(0.66, 0.76));
        balls.push((at, 0.36));
        g.limb(&[(fork * 0.9, 0.022), (at, 0.005)], 4);
    }
    g.canopy(&balls, 104, 0.21, CLUMP);
    for i in 0..64 {
        let a = i as f32 * 2.399_963;
        let r = 0.40 + 0.56 * (i as f32 / 63.).sqrt();
        let out = Vec3::new(a.cos(), a.sin(), 0.);
        let top = 0.86 - 0.26 * r * r;
        let long = g.between(0.34, 0.60).min(top - 0.06);
        let spine: Vec<_> = (0..4)
            .map(|k| {
                let u = k as f32 / 3.;
                out * (r + 0.07 * (u * 3.).min(1.)) + Vec3::Z * (top - long * u)
            })
            .collect();
        let side = Vec3::new(-a.sin(), a.cos(), 0.);
        g.ribbon(&spine, 0.17, side, 0., STRAND, (0.95, 0.52));
    }
}

fn palm(g: &mut Grower) {
    let a = g.roll() * TAU;
    let lean = Vec3::new(a.cos(), a.sin(), 0.) * g.between(0.10, 0.30);
    let crown = 0.76;
    let spine: Vec<_> = (0..=8)
        .map(|k| {
            let t = k as f32 / 8.;
            let ring = if k == 0 { 1.55 } else { 1. - 0.32 * t };
            (lean * (t * t * (1.6 - 0.6 * t)) + Vec3::Z * (crown * t), 0.036 * ring)
        })
        .collect();
    g.limb(&spine, 8);
    let head = spine[8].0;
    // The woven boot under the fronds.
    g.limb(&[(head - Vec3::Z * 0.07, 0.026), (head - Vec3::Z * 0.02, 0.052), (head + Vec3::Z * 0.03, 0.018)], 7);
    let fronds = 22;
    for i in 0..fronds {
        let t = i as f32 / (fronds - 1) as f32;
        let a = i as f32 * 2.399_963 + g.between(-0.14, 0.14);
        let out = Vec3::new(a.cos(), a.sin(), 0.);
        // Young fronds stand at the heart, old ones hang around the trunk.
        let rise = 1.25 - 1.72 * t + g.between(-0.08, 0.08);
        let long = g.between(0.86, 1.04) * (0.70 + 0.30 * (t * 4.).min(1.));
        let mut at = head + Vec3::Z * 0.02;
        let mut slope = rise;
        let mut points = vec![at];
        for _ in 0..6 {
            // Reach is in units of the crown radius, rise in units of height.
            at += out * (slope.cos() * long / 6.) + Vec3::Z * (slope.sin() * long / 6. * g.aspect);
            slope -= 0.30 + 0.10 * t;
            points.push(at);
        }
        let side = Vec3::new(-a.sin(), a.cos(), 0.);
        g.ribbon(&points, 0.155, side, -0.36, FROND, (0.44, 1. - 0.42 * t));
    }
}

fn bamboo(g: &mut Grower) {
    for i in 0..9 {
        let a = i as f32 * 2.399_963;
        let foot = Vec3::new(a.cos(), a.sin(), 0.) * (0.07 * (i as f32).sqrt());
        let out = Vec3::new(a.cos(), a.sin(), 0.);
        let tall = g.between(0.72, 1.);
        let arch = g.between(0.15, 0.5);
        let at = |t: f32| foot + out * (arch * t * t) + Vec3::Z * (tall * t * (1. - 0.12 * t));
        g.limb(&[(at(0.), 0.014), (at(0.5), 0.012), (at(1.), 0.004)], 4);
        for k in 0..8 {
            let t = 0.34 + 0.64 * k as f32 / 7.;
            let b = g.roll() * TAU;
            let dir = Vec3::new(b.cos(), b.sin(), 0.);
            let p = at(t);
            let long = g.between(0.26, 0.42);
            let spine = [p, p + dir * (long * 0.55) + Vec3::Z * 0.02, p + dir * long - Vec3::Z * 0.05];
            let side = Vec3::new(-b.sin(), b.cos(), 0.);
            g.ribbon(&spine, 0.17, side, -0.2, FERN, (0.35 + 0.4 * t, 0.6 + 0.4 * t));
        }
    }
}

fn reed(g: &mut Grower) {
    for i in 0..18 {
        let a = i as f32 * 2.399_963;
        let foot = Vec3::new(a.cos(), a.sin(), 0.) * (0.17 * (i as f32).sqrt());
        let b = g.roll() * TAU;
        let out = Vec3::new(b.cos(), b.sin(), 0.);
        let tall = g.between(0.66, 1.);
        let arch = g.between(0.10, 0.34);
        let spine = [foot, foot + out * (arch * 0.3) + Vec3::Z * (tall * 0.55), foot + out * arch + Vec3::Z * tall];
        let side = Vec3::new(-b.sin(), b.cos(), 0.);
        g.ribbon(&spine, 0.10, side, 0., STRAND, (0.35, 1.));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_habit_stands_on_the_ground_within_its_own_reach() {
        for habit in Habit::ALL {
            for sibling in 0..Habit::SIBLINGS {
                let g = grow(habit, sibling);
                assert!(g.leaves.len() < 6000 && g.indices.len() % 3 == 0);
                assert!(g.indices.iter().all(|&i| (i as usize) < g.leaves.len()));
                for leaf in &g.leaves {
                    let p = Vec3::from_array(leaf.at);
                    assert!(p.is_finite() && Vec3::from_array(leaf.normal).is_normalized());
                    assert!((-0.35..1.25).contains(&p.z) && p.truncate().length() < 1.45, "{habit:?} {p}");
                }
                assert_eq!(g, grow(habit, sibling), "growth is repeatable");
            }
        }
    }
}
