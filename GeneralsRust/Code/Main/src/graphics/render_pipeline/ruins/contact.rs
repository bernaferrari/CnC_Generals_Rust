//! What touches what. Everything that lies, stands or drives is a box here, and
//! two questions cover every meeting: how high is it at a point, and which way
//! is out of it. Feet and tracks ask the first, whatever flies asks the second.
use glam::{Mat4, Quat, Vec2, Vec3, Vec3Swizzles};

/// A house or a hull, as something to run into. It stands on its foot.
#[derive(Clone, Copy, Debug)]
pub(super) struct Block {
    pub id: crate::game_logic::ObjectId,
    /// Middle of the underside.
    pub at: Vec3,
    pub turn: Quat,
    /// Half length and half width, and the whole height.
    pub half: Vec2,
    pub tall: f32,
    pub velocity: Vec3,
}

impl Block {
    pub(super) fn hull(id: crate::game_logic::ObjectId, pose: &Mat4, size: f32, velocity: Vec3) -> Self {
        let turn = pose.to_scale_rotation_translation().1;
        Self { id, at: pose.w_axis.truncate(), turn, half: Vec2::new(0.85, 0.54) * size, tall: 0.62 * size, velocity }
    }

    pub(super) fn near(&self, p: Vec3, reach: f32) -> bool {
        self.at.xz().distance_squared(p.xz()) < (self.half.length() + reach).powi(2)
    }

    /// Shortest way out for a box: the direction, and how far. One that comes
    /// down on top is sent off over the nearest edge instead.
    fn out(&self, p: Vec3, turn: Quat, half: Vec3) -> Option<(Vec3, f32)> {
        if !self.near(p, half.length()) { return None; }
        let back = self.turn.conjugate();
        let q = back * (p - self.at);
        // How far it reaches along each side of this block.
        let axes = Vec3::AXES.map(|a| (back * (turn * a)).abs());
        let wide = 0.92 * (axes[0] * half.x + axes[1] * half.y + axes[2] * half.z);
        if q.y < -wide.y || q.y > self.tall + wide.y { return None; }
        let gap = self.half + wide.xz() - q.xz().abs();
        if gap.min_element() <= 0. { return None; }
        let (axis, deep) = if gap.x < gap.y { (Vec3::X * 1f32.copysign(q.x), gap.x) } else { (Vec3::Z * 1f32.copysign(q.z), gap.y) };
        let side = self.turn * axis;
        let above = self.tall + wide.y - q.y;
        // On the roof the surface holds it up, and the slope takes it down.
        if above < deep && above < 0.6 * self.tall + wide.y { return Some(((self.turn * Vec3::Y + side * 0.35).normalize(), above)); }
        Some((side, deep))
    }

    /// Meet it with speed `v`: where the box goes and how fast it leaves.
    pub(super) fn stop(&self, p: &mut Vec3, v: &mut Vec3, turn: Quat, half: Vec3) -> bool {
        let Some((out, deep)) = self.out(*p, turn, half) else { return false };
        *p += out * deep.min(2.5);
        let into = (*v - self.velocity).dot(out);
        if into < 0. { *v -= out * (into * 1.3); }
        true
    }
}

/// Top of a turned box over a point, if the point is above or below it at all.
pub(super) fn over(at: Vec3, turn: Quat, half: Vec3, x: f32, z: f32) -> Option<f32> {
    let back = turn.conjugate();
    let from = back * (Vec3::new(x, at.y, z) - at);
    let up = back * Vec3::Y;
    let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
    for i in 0..3 {
        if up[i].abs() < 1e-4 {
            if from[i].abs() > half[i] { return None; }
            continue;
        }
        let (a, b) = ((-half[i] - from[i]) / up[i], (half[i] - from[i]) / up[i]);
        low = low.max(a.min(b));
        high = high.min(a.max(b));
    }
    (low <= high).then_some(at.y + high)
}

/// How far the box rises from its middle to its highest corner.
pub(super) fn rise(turn: Quat, half: Vec3) -> f32 {
    Vec3::AXES.iter().zip(half.to_array()).map(|(a, h)| (turn * *a).y.abs() * h).sum()
}

const BED: usize = 72;
/// The steepest that a slab lies.
const LEANS: f32 = 0.55;

/// What falling pieces come to rest on: the ground, and on it the real tops of
/// everything that already lies there.
pub(super) struct Bed {
    from: Vec2,
    step: f32,
    ground: Vec<f32>,
    top: Vec<f32>,
}

impl Bed {
    pub(super) fn new(root: Vec3, reach: f32, ground: &dyn Fn(f32, f32) -> Option<f32>) -> Self {
        let step = 2. * reach / BED as f32;
        let from = root.xz() - Vec2::splat(reach - 0.5 * step);
        let ground: Vec<f32> = (0..BED * BED).map(|i| {
            let p = from + Vec2::new((i % BED) as f32, (i / BED) as f32) * step;
            ground(p.x, p.y).unwrap_or(root.y)
        }).collect();
        Self { from, step, top: ground.clone(), ground }
    }

    pub(super) fn clear(&mut self) { self.top.copy_from_slice(&self.ground); }

    pub(super) fn add(&mut self, at: Vec3, turn: Quat, half: Vec3) {
        let wide: Vec3 = Vec3::AXES.iter().zip(half.to_array()).map(|(a, h)| (turn * *a).abs() * h).sum();
        let low = ((at.xz() - wide.xz() - self.from) / self.step).ceil().max(Vec2::ZERO);
        let high = ((at.xz() + wide.xz() - self.from) / self.step).floor().min(Vec2::splat(BED as f32 - 1.));
        if low.x > high.x || low.y > high.y { return; }
        for k in low.y as usize..=high.y as usize {
            for i in low.x as usize..=high.x as usize {
                let p = self.from + Vec2::new(i as f32, k as f32) * self.step;
                if let Some(h) = over(at, turn, half, p.x, p.y) {
                    let cell = &mut self.top[k * BED + i];
                    *cell = cell.max(h);
                }
            }
        }
    }

    pub(super) fn top(&self, p: Vec2) -> Option<f32> { self.read(&self.top, p) }

    /// The bare ground there.
    pub(super) fn floor(&self, p: Vec2) -> Option<f32> { self.read(&self.ground, p) }

    fn read(&self, map: &[f32], p: Vec2) -> Option<f32> {
        let c = (p - self.from) / self.step;
        if c.min_element() < 0. || c.max_element() >= BED as f32 - 1. { return None; }
        let (i, k) = (c.x as usize, c.y as usize);
        let f = c.fract();
        let at = |i: usize, k: usize| map[k * BED + i];
        Some((at(i, k) * (1. - f.x) + at(i + 1, k) * f.x) * (1. - f.y) + (at(i, k + 1) * (1. - f.x) + at(i + 1, k + 1) * f.x) * f.y)
    }

    /// Where a slab that spans `u` and `w` on the ground comes to rest: the
    /// height of its underside at the middle, and the way it faces. It sinks
    /// between what it lies on until it is held on every side of its middle.
    pub(super) fn rest(&self, at: Vec3, u: Vec2, w: Vec2, ground: &dyn Fn(f32, f32) -> Option<f32>) -> (f32, Vec3) {
        let high = |p: Vec2| self.top(p).or_else(|| ground(p.x, p.y)).unwrap_or(at.y);
        let (wide, deep) = (u.length(), w.length());
        if wide.max(deep) < 1.6 { return (high(at.xz()), Vec3::Y); }
        const S: [f32; 5] = [-0.92, -0.46, 0., 0.46, 0.92];
        let square: f32 = 5. * S.iter().map(|s| s * s).sum::<f32>();
        let (mut mean, mut du, mut dw) = (0., 0., 0.);
        let tops: [[f32; 5]; 5] = std::array::from_fn(|i| std::array::from_fn(|k| {
            let h = high(at.xz() + u * S[i] + w * S[k]);
            mean += h / 25.;
            du += S[i] * h / square;
            dw += S[k] * h / square;
            h
        }));
        // Rise per unit along each side, no steeper than rubble holds.
        let (su, sw) = ((du / wide.max(0.3)).clamp(-LEANS, LEANS), (dw / deep.max(0.3)).clamp(-LEANS, LEANS));
        let mut left = [(0_f32, 0_f32, 0_f32); 25];
        for i in 0..5 { for k in 0..5 { left[i * 5 + k] = (tops[i][k] - mean - su * wide * S[i] - sw * deep * S[k], S[i], S[k]); } }
        left.sort_by(|a, b| b.0.total_cmp(&a.0));
        // The highest third is taken into the rubble at once. Then lower it
        // until something carries it on both sides, each way.
        let level = (8..25).map(|i| left[i].0).find(|level| {
            let held = |f: fn(&(f32, f32, f32)) -> f32| {
                let (mut a, mut b) = (false, false);
                for c in left.iter().filter(|c| c.0 >= level - 0.3) { a |= f(c) < -0.1; b |= f(c) > 0.1; }
                a && b
            };
            held(|c| c.1) && held(|c| c.2)
        }).unwrap_or(left[24].0);
        let flat = |v: Vec2| Vec3::new(v.x, 0., v.y).normalize_or_zero();
        (mean + level, (Vec3::Y - flat(u) * su - flat(w) * sw).normalize())
    }
}

const CELLS: usize = 64;
/// How steep a man can climb. The slope starts before the edge he steps onto.
const STEEP: f32 = 1.3;

/// The real top of everything lying in one heap.
pub(super) struct Surface {
    from: Vec2,
    step: f32,
    top: Vec<f32>,
    /// The same for people: no piece counts for more than a step, with slopes
    /// instead of edges.
    walk: Vec<f32>,
}

impl Surface {
    pub(super) fn new(root: Vec3, reach: f32, boxes: impl Iterator<Item = (Vec3, Quat, Vec3)>, fill: impl Fn(Vec2) -> f32) -> Self {
        let step = 2. * reach / CELLS as f32;
        let from = root.xz() - Vec2::splat(reach) + Vec2::splat(0.5 * step);
        let gravel: Vec<f32> = (0..CELLS * CELLS).map(|c| fill(from + Vec2::new((c % CELLS) as f32, (c / CELLS) as f32) * step).max(0.)).collect();
        let mut top = gravel.clone();
        for (at, turn, half) in boxes {
            let [ax, ay, az] = Vec3::AXES.map(|a| (turn * a).abs());
            let wide = ax * half.x + ay * half.y + az * half.z;
            let low = ((at.xz() - wide.xz() - from) / step).ceil().max(Vec2::ZERO);
            let high = ((at.xz() + wide.xz() - from) / step).floor().min(Vec2::splat(CELLS as f32 - 1.));
            if low.x > high.x || low.y > high.y { continue; }
            for k in low.y as usize..=high.y as usize {
                for i in low.x as usize..=high.x as usize {
                    let p = from + Vec2::new(i as f32, k as f32) * step;
                    if let Some(h) = over(at, turn, half, p.x, p.y) {
                        let cell = &mut top[k * CELLS + i];
                        *cell = cell.max(h - root.y);
                    }
                }
            }
        }
        let mut walk: Vec<f32> = top.iter().zip(&gravel).map(|(t, g)| t.min(g + super::WADES)).collect();
        let (near, far) = (STEEP * step, STEEP * step * std::f32::consts::SQRT_2);
        let mut ease = |i: usize, k: usize, sign: isize| {
            let mut h = walk[k * CELLS + i];
            for (di, dk, fall) in [(-1, 0, near), (0, -1, near), (-1, -1, far), (1, -1, far)] {
                let (a, b) = (i as isize + di * sign, k as isize + dk * sign);
                if (0..CELLS as isize).contains(&a) && (0..CELLS as isize).contains(&b) { h = h.max(walk[b as usize * CELLS + a as usize] - fall); }
            }
            walk[k * CELLS + i] = h;
        };
        for k in 0..CELLS { for i in 0..CELLS { ease(i, k, 1); } }
        for k in (0..CELLS).rev() { for i in (0..CELLS).rev() { ease(i, k, -1); } }
        Self { from, step, top, walk }
    }

    fn sample(&self, cells: &[f32], x: f32, z: f32) -> f32 {
        let p = (Vec2::new(x, z) - self.from) / self.step;
        let at = |i: f32, k: f32| {
            let inside = |c: f32| (0. ..CELLS as f32).contains(&c);
            if inside(i) && inside(k) { cells[k as usize * CELLS + i as usize] } else { 0. }
        };
        let (i, k) = (p.x.floor(), p.y.floor());
        let (a, b) = (p.x - i, p.y - k);
        (at(i, k) * (1. - a) + at(i + 1., k) * a) * (1. - b) + (at(i, k + 1.) * (1. - a) + at(i + 1., k + 1.) * a) * b
    }

    pub(super) fn top(&self, x: f32, z: f32) -> f32 { self.sample(&self.top, x, z) }
    pub(super) fn walk(&self, x: f32, z: f32) -> f32 { self.sample(&self.walk, x, z) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_is_as_high_as_it_lies_and_its_slope_never_cuts_it() {
        let turn = Quat::from_rotation_y(0.6) * Quat::from_rotation_z(0.4);
        let (at, half) = (Vec3::new(3., 2., -4.), Vec3::new(6., 1., 3.));
        assert!((over(at, Quat::IDENTITY, half, 3., -4.).unwrap() - 3.).abs() < 1e-4);
        assert!(over(at, turn, half, 30., 0.).is_none());
        let s = Surface::new(Vec3::ZERO, 40., [(at, turn, half)].into_iter(), |_| 0.);
        assert!((s.top(3., -4.) - over(at, turn, half, 3., -4.).unwrap()).abs() < 0.4);
        for i in 0..s.top.len() { assert!(s.walk[i] >= s.top[i].min(super::super::WADES)); }
        for w in s.walk.windows(2).take(CELLS - 1) { assert!((w[0] - w[1]).abs() <= STEEP * s.step + 1e-4); }
    }

    #[test]
    fn nothing_flies_through_a_wall_or_stays_on_the_roof() {
        let house = Block { id: crate::game_logic::ObjectId(1), at: Vec3::ZERO, turn: Quat::from_rotation_y(0.7), half: Vec2::new(20., 12.), tall: 25., velocity: Vec3::ZERO };
        for (from, speed) in [(Vec3::new(-60., 8., 3.), Vec3::X * 90.), (Vec3::new(1., 60., 2.), Vec3::ZERO)] {
            let (mut p, mut v) = (from, speed);
            for _ in 0..600 {
                v.y -= 64. / 60.;
                p += v / 60.;
                house.stop(&mut p, &mut v, Quat::from_rotation_y(0.3), Vec3::splat(2.));
                if p.y < 2. { (p.y, v) = (2., v.with_y(0.) * 0.95); }
                let q = house.turn.conjugate() * p;
                assert!(q.x.abs() > 19. || q.z.abs() > 11. || q.y > 23., "inside at {q}");
            }
            assert!(p.y < 3., "still up at {p}");
        }
    }
}
