//! What a blast leaves of the concrete it reaches. One rule for every weapon:
//! a tank shell cracks a wall into slabs, a heavy bomb breaks those into
//! chunks, and next to a nuclear warhead most of it is gravel or gone.
//! It holds for heaps as well, so shelling rubble grinds it down further.
use super::{Body, Ruin, STEP};
use crate::game_logic::gunnery::noise;
use crate::game_logic::hit_cause::Cause;

/// Below this a slab is gravel, and the mound stands for it.
const GRAVEL: f32 = 0.14;

/// How much of its size a slab keeps. `r` is its luck, from 0 to 1.
fn keeps(damage: f32, r: f32) -> f32 {
    if r < 0.8 * damage / (damage + 5000.) { return 0.; }
    (1. + damage / 1600.).powf(-0.35 - 0.5 * r)
}

/// How black it leaves things, from 0 to 1.
pub(super) fn sear(cause: Cause, damage: f32) -> f32 {
    let least = match cause { Cause::Bullet | Cause::Weight => 0.05, Cause::Shell => 0.25, Cause::Blast => 0.35, Cause::Fire => 0.7 };
    least + (1. - least) * damage / (damage + 1800.)
}

impl Body {
    /// Takes `damage` at the spot where it is now. Blasts add up by their
    /// energy, so many shells never amount to one warhead. `r` stays the same
    /// for a slab all its life.
    pub(super) fn grind(&mut self, damage: f32, r: f32) {
        if self.crumb || self.hidden || self.stands() || damage < 30. { return; }
        self.borne = self.borne.hypot(damage);
        self.cut = self.cut.min(keeps(self.borne, r));
    }

    /// Come apart within a moment of the blast, inside its flash and dust.
    pub(super) fn crumble(&mut self) {
        if self.size == self.cut { return; }
        let next = self.cut + (self.size - self.cut) * (-9. * STEP).exp();
        let next = if (next - self.cut).abs() < 0.01 { self.cut } else { next };
        self.half *= next / self.size;
        self.size = next;
        if self.size < GRAVEL && !self.solid_ground() { self.hidden = true; }
    }

    fn solid_ground(&self) -> bool { self.floor && self.stands() }
}

impl Ruin {
    /// A blast goes through the heap. `hit` is the damage at a distance from its middle.
    pub(super) fn ground_down(&mut self, hit: impl Fn(glam::Vec3) -> f32) {
        if self.upright { return; }
        let seed = self.id.0 as u32;
        self.seared = self.seared.max(sear(Cause::Bullet, hit(self.world.w_axis.truncate())));
        for (i, b) in self.bodies.iter_mut().enumerate().skip(1) {
            b.grind(hit(b.at), noise(seed ^ (i as u32).wrapping_mul(0x9E37_79B9), 41));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stronger_weapons_leave_smaller_and_blacker_rubble() {
        let left = |damage: f32| (0..1000).map(|i| keeps(damage, i as f32 / 1000.).powi(3)).sum::<f32>() / 1000.;
        let [tank, bomb, nuke] = [60., 1200., 3500.].map(left);
        assert!(tank > 0.8 && (0.2..0.7).contains(&bomb) && nuke < 0.3, "{tank} {bomb} {nuke}");
        let storm = left(9_f32.sqrt() * 500.);
        assert!(storm > 1.5 * left(9000.) && storm > 0.2, "nine rockets are no warhead: {storm}");
        assert!(sear(Cause::Bullet, 0.) < sear(Cause::Shell, 60.) && sear(Cause::Shell, 60.) < sear(Cause::Blast, 3500.));
    }
}
