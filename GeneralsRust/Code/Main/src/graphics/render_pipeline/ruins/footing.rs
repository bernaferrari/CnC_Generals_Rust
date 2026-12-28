//! What a heap does under people. They stand on whatever is low enough to step
//! onto. What is too tall to climb is cracked through, and crumbles to dust
//! just ahead of them, so nobody ever walks through solid concrete.
use super::{contact, Climb, Ruin, Ruins, STEP};
use glam::Vec3;

/// The tallest piece somebody steps onto. Taller ones give way.
pub(super) const WADES: f32 = 3.2;
/// How far ahead of a walker they start to.
const AHEAD: f32 = 16.;
/// Ticks that the dust of one spot hangs about.
const HANGS: f64 = 100.;

/// Dust from a slab that has just given way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Crumbled { pub at: Vec3, pub radius: f32, pub tick: f64, pub seed: u32 }

impl Ruin {
    /// Somebody on foot is on the way across. Pieces only ever go down for it.
    pub(super) fn tread(&mut self, c: &Climb, push: Vec3, ticks: f32, dust: &mut Vec<Crumbled>) {
        let root = self.world.w_axis;
        let way = push.with_y(0.).normalize_or_zero();
        if self.upright || way == Vec3::ZERO || (c.at - root.truncate()).with_y(0.).length() > self.reach + AHEAD { return; }
        let side = way.cross(Vec3::Y);
        let steps: [(Vec3, f32); 18] = std::array::from_fn(|i| {
            let far = (i / 3) as f32 / 5. * AHEAD;
            let p = c.at + way * far + side * ((i % 3) as f32 - 1.) * 1.8;
            // By the time he is there, what is left is a step.
            (p, root.y + self.fill(p.x, p.z) + WADES * 0.8 + 0.5 * far)
        });
        let ease = 1. - (-ticks.clamp(0., 6.) * 0.30).exp();
        let mut gave = false;
        for (i, b) in self.bodies.iter_mut().enumerate().skip(1) {
            let lying = b.lies || b.stands() && !b.floor;
            if b.hidden || b.crumb || !lying || (b.at - c.at).with_y(0.).length() > AHEAD + b.half.length() { continue; }
            let excess = steps.iter().filter_map(|(p, room)| Some(contact::over(b.at, b.turn, b.half, p.x, p.z)? - room)).fold(0_f32, f32::max);
            if excess <= 0.02 { continue; }
            b.at.y -= (excess * ease).max(0.04).min(excess);
            b.previous.0 = b.at;
            gave = true;
            let now = self.shown;
            if excess > 1.2 && !dust.iter().any(|d| now - d.tick < 25. && d.at.distance(b.at) < 9.) {
                dust.push(Crumbled { at: b.at.with_y(root.y), radius: b.half.max_element().clamp(3.5, 8.), tick: now, seed: self.id.0 as u32 ^ (i as u32) << 8 });
            }
        }
        if gave { (self.surface, self.pressed, self.shaken, self.rounds) = (None, true, true, 0); }
    }

    /// Height of the gravel between the slabs.
    pub(super) fn fill(&self, x: f32, z: f32) -> f32 {
        let p = self.world.inverse().transform_point3(Vec3::new(x, self.world.w_axis.y, z));
        self.filling.at(p.x, p.z) * self.scale
    }
}

impl Ruins {
    /// Dust still hanging over slabs that gave way: where, how wide, how old in seconds.
    pub(super) fn crumbling(&self, tick: f64) -> impl Iterator<Item = (Crumbled, f32)> + '_ {
        self.dust.iter().filter(move |d| (0. ..HANGS).contains(&(tick - d.tick))).map(move |d| (*d, (tick - d.tick) as f32 * 2. * STEP))
    }

    pub(super) fn settle_dust(&mut self, tick: f64) {
        self.dust.retain(|d| (0. ..HANGS).contains(&(tick - d.tick)));
        // A crowd never fills the air.
        let more = self.dust.len().saturating_sub(40);
        self.dust.drain(..more);
    }
}
