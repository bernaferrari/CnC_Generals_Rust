//! What a building that still stands shows of the hits it took: bullet holes
//! and cracks on the side it was shot at, soot where it burned.
use crate::game_logic::gunnery::Knock;
use crate::game_logic::hit_cause::Cause;
use glam::{Vec3, Vec3Swizzles};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Marks {
    /// Towards +X, -X, +Z and -Z, 0 to 1.
    sides: [f32; 4],
    soot: f32,
    left: f32,
}

impl Default for Marks {
    fn default() -> Self { Self { sides: [0.; 4], soot: 0., left: 1. } }
}

impl Marks {
    pub(super) fn take(&mut self, centre: Vec3, knock: &Knock) {
        let lost = (self.left - knock.left).max(0.);
        self.left = knock.left;
        let (holes, soot) = match knock.cause {
            Cause::Fire => (0.1, 1.5),
            Cause::Blast => (0.8, 0.7),
            Cause::Shell => (1.2, 0.35),
            Cause::Bullet | Cause::Weight => (2., 0.),
        };
        let way = (knock.at - centre).xz().normalize_or_zero();
        for (side, along) in self.sides.iter_mut().zip([way.x, -way.x, way.y, -way.y]) {
            *side = (*side + holes * lost * (0.12 + along.max(0.))).min(1.);
        }
        self.soot = (self.soot + soot * lost).min(1.);
    }

    /// A building that nobody saw being hit: worn all round, as far as its health says.
    pub(super) fn weathered(left: f32) -> Self {
        let lost = (1. - left).clamp(0., 1.);
        Self { sides: [0.6 * lost; 4], soot: 0.4 * lost, left }
    }

    /// Repairs paint over them.
    pub(super) fn mend(&mut self, left: f32) {
        if left <= self.left { return; }
        let keep = ((1. - left) / (1. - self.left).max(1e-3)).clamp(0., 1.);
        for v in self.sides.iter_mut().chain([&mut self.soot]) { *v *= keep; }
        self.left = left;
    }

    pub(super) fn none(&self) -> bool { self.soot < 0.004 && self.sides.iter().all(|s| *s < 0.004) }

    /// For the surface shader. The paint wears off all over as the health goes,
    /// so a wall looks the same in one piece and just after it came apart.
    pub(super) fn packed(&self) -> (f32, u32) {
        let worn = 0.55 * (1. - self.left / 0.8).max(0.);
        let byte = |v: f32| (v.clamp(0., 1.) * 255.) as u8;
        (f32::from_bits(u32::from_le_bytes(self.sides.map(byte))), 7 | u32::from(byte(self.soot)) << 8 | u32::from(byte(worn)) << 16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ObjectId;

    #[test]
    fn holes_are_on_the_side_that_was_shot_at_and_repairs_close_them() {
        let mut m = Marks::default();
        let hit = |left, cause| Knock { id: ObjectId(1), at: Vec3::X * 20., tick: 1, left, cause, lost: 10. };
        m.take(Vec3::ZERO, &hit(0.8, Cause::Bullet));
        assert!(m.sides[0] > 0.3 && m.sides[1] < 0.1 && m.soot == 0.);
        m.take(Vec3::ZERO, &hit(0.5, Cause::Fire));
        assert!(m.soot > 0.3);
        m.mend(0.75);
        assert!(m.soot > 0.1 && !m.none());
        m.mend(1.);
        assert!(m.none());
    }

    #[test]
    fn a_wall_wears_little_by_little_and_heals_the_same_way() {
        let worn = |m: &Marks| (m.packed().1 >> 16 & 255) as f32 / 255.;
        let mut m = Marks::default();
        let mut before = 0.;
        let (down, up) = ((0..100).rev(), 1..101);
        for left in down.chain(up).map(|i| i as f32 / 100.) {
            if left < m.left { m.take(Vec3::ZERO, &Knock { id: ObjectId(1), at: Vec3::X, tick: 1, left, cause: Cause::Bullet, lost: 1. }); } else { m.mend(left); }
            assert!((worn(&m) - before).abs() < 0.02, "at {left}");
            before = worn(&m);
        }
        assert!(m.none() && worn(&m) == 0.);
        // Rifle fire down to nine tenths leaves the paint alone.
        assert_eq!(worn(&Marks::weathered(0.9)), 0.);
    }
}
