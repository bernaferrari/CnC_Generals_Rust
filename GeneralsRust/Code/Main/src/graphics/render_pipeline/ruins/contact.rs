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

const CELLS: usize = 64;
/// How steep a man can climb. The slope starts before the edge he steps onto.
const STEEP: f32 = 1.6;

/// The real top of everything lying in one heap.
pub(super) struct Surface {
    from: Vec2,
    step: f32,
    top: Vec<f32>,
    /// The same with slopes instead of edges, never below `top`.
    walk: Vec<f32>,
}

impl Surface {
    pub(super) fn new(root: Vec3, reach: f32, boxes: impl Iterator<Item = (Vec3, Quat, Vec3)>) -> Self {
        let step = 2. * reach / CELLS as f32;
        let from = root.xz() - Vec2::splat(reach) + Vec2::splat(0.5 * step);
        let mut top = vec![0_f32; CELLS * CELLS];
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
        let mut walk = top.clone();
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
        let s = Surface::new(Vec3::ZERO, 40., [(at, turn, half)].into_iter());
        assert!((s.top(3., -4.) - over(at, turn, half, 3., -4.).unwrap()).abs() < 0.4);
        for i in 0..s.top.len() { assert!(s.walk[i] >= s.top[i]); }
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
