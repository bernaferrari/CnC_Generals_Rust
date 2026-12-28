//! Sudden releases of what a cell has stored: vapour that meets a flame and
//! steep ground that loses its hold. Both start from the same few quantities
//! every weapon already deposits, so any flame and any blast can cause them.
use super::*;

/// Leaner than this, vapour smoulders away without a bang.
const LEAN: f32 = 0.09;
/// What one flash leaves hanging: too lean to go off a second time.
const UNBURNT: f32 = 0.5 * LEAN;
/// A flame, not ground merely warmed by the shell that spread the vapour.
const FLAME: f32 = 0.78;
/// Drop across one cell below which moving ground comes to rest.
const REST_DROP: f32 = 2.5;
/// A pile this deep in one cell buries a road.
const MOST_MOVING: f32 = 7.;

/// Vapour that burned in one step, for damage, pressure and light.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flash {
    pub at: glam::Vec3,
    pub energy: f32,
}
impl Flash {
    pub(super) fn valid(&self) -> bool {
        self.at.is_finite() && (0. ..=16.).contains(&self.energy)
    }
}

/// Drop across one cell that shaken ground cannot hold, and how much of it
/// comes away. Only paving is anchored well enough to stay.
fn hold(material: Material, wet: f32) -> Option<(f32, f32)> {
    let (drop, loose) = match material {
        Material::Snow => (5., 1.),
        Material::Mud => (5.5, 0.9),
        Material::Sand => (7., 0.8),
        Material::Soil => (9., 0.7),
        Material::Turf => (11., 0.5),
        // A cliff sheds loose rock. It is never wet enough to flow.
        Material::Stone => (12., 0.4),
        _ => return None,
    };
    // Rain is why hillsides fail. Frozen ground carries its own water.
    let soak = if matches!(material, Material::Snow | Material::Stone) { 0. } else { wet.clamp(0., 1.) };
    Some((drop * (1. - 0.35 * soak), loose))
}

impl Cell {
    /// What would burn here: the bank itself and what a flame drives back out
    /// of the ground under it. Poison thinned by water stays where it is.
    fn fumes(&self) -> f32 {
        self.gas + 0.8 * self.concentration().min(self.dissolved)
    }

    pub(super) fn vapour(&self) -> bool {
        self.fumes() > LEAN
    }

    pub(super) fn flashes(&self) -> bool {
        // Damp ground does not matter: the vapour hangs above it. A spark
        // between wet metal is as good as a flame.
        self.vapour() && (self.heat > FLAME || self.embers > 0.05 || self.charge > 0.9)
    }

    /// Spend the vapour. What water holds stays there.
    pub(super) fn flash(&mut self) -> Option<f32> {
        if !self.flashes() {
            return None;
        }
        let stays = UNBURNT / self.fumes();
        let energy = self.fumes() - UNBURNT;
        let driven = self.dissolved * (1. - stays) * (1. - self.saturation());
        self.gas *= stays;
        self.dissolved -= driven;
        self.heat = (self.heat + 0.7 * energy.min(1.5)).min(6.);
        self.smoke = (self.smoke + 0.25 * energy).min(8.);
        self.pressure = (self.pressure + 0.5 * energy).min(4.);
        Some(energy)
    }

    /// Mass leaving for the lowest neighbour and the push it carries.
    pub(super) fn slides(&self, material: Material, wet: f32, drop: f32) -> (f32, f32) {
        let mut mass = self.slide;
        if let Some((limit, loose)) = hold(material, wet)
            && drop >= limit
            && self.relief > -3.5
        {
            // Only a blast starts one. Once moving it takes the slope along.
            let shaken = (self.pressure - 0.3).max(0.).min(1.5);
            mass += loose * (2.6 * shaken + 0.5 * self.slide.min(2.5));
        }
        if mass < 0.05 || drop < REST_DROP {
            return (0., 0.);
        }
        let mass = 0.6 * mass.min(MOST_MOVING);
        (mass, mass.min(3.) * (6. + 0.5 * drop.min(24.)))
    }

    pub(super) fn settle_slide(&mut self, material: Material, change: f32, shove: Vec2) {
        let before = self.slide;
        let after = before + change;
        // More left than had arrived: the rest came out of the slope.
        if after < 0. {
            self.relief = (self.relief + 0.5 * after).max(-5.);
        }
        self.slide = after.clamp(0., MOST_MOVING);
        self.impulse = (self.impulse + shove).clamp_length_max(42.);
        if self.slide > 0. {
            self.smoke = (self.smoke + 0.22 * self.slide * material.props().dust_yield.max(0.35)).min(8.);
            // Drag lays part of it down every step, all of it where it stops.
            let laid = if change >= 0. { 0.22 * self.slide } else { 0.06 * self.slide };
            self.slide -= laid;
            if self.slide < 0.05 {
                self.slide = 0.;
            }
            self.rubble = (self.rubble + laid).min(12.);
        }
    }
}

impl Ground {
    /// Set light to any vapour near a place. Clean ground is left alone.
    pub fn light_vapour(&mut self, at: Vec2, radius: f32) {
        for (k, c) in &mut self.cells {
            if c.vapour() && center(*k).distance_squared(at) < radius * radius {
                c.embers += 0.12;
            }
        }
    }

    /// Vapour that has gone off since the last call, in a stable order.
    pub fn take_flashes(&mut self) -> Vec<Flash> {
        std::mem::take(&mut self.flashes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Vec2 = Vec2::splat(8.);

    fn advance(g: &mut Ground, material: Material, rain: f32, height: impl Fn(Vec2) -> f32) -> Vec<Flash> {
        g.advance(
            rain,
            Vec2::ZERO,
            |p| Some(Site { bed: Bed { height: height(p), water: false }, material, moisture: 0. }),
            |p, _, q, _| p.y == q.y,
            |_, _, _, _| {},
        );
        g.take_flashes()
    }

    #[test]
    fn a_flame_runs_along_a_cloud_and_leaves_nothing_to_burn_twice() {
        let mut g = Ground::default();
        let at = |i: i32| A + Vec2::X * SPAN * i as f32;
        for i in 0..6 {
            g.deposit(at(i), Deposit::Gas, 1.);
        }
        for _ in 0..3 {
            assert!(advance(&mut g, Material::Concrete, 0., |_| 0.).is_empty(), "gas alone is inert");
        }
        g.burn(at(0), 1.2);
        let mut order = Vec::new();
        for step in 0..14 {
            for f in advance(&mut g, Material::Concrete, 0., |_| 0.) {
                order.push((step, (f.at.x / SPAN) as i32));
            }
        }
        for i in 0..6 {
            assert_eq!(order.iter().filter(|(_, c)| *c == i).count(), 1, "cell {i}: {order:?}");
        }
        let when = |i| order.iter().find(|(_, c)| *c == i).unwrap().0;
        assert!((1..6).all(|i| when(i) > when(i - 1)), "a travelling front: {order:?}");
        assert!(when(5) <= when(0) + 7);
        assert!(g.iter().all(|(_, c)| c.gas < LEAN));
    }

    #[test]
    fn fresh_fallout_lights_poison_that_was_already_there() {
        let mut g = Ground::default();
        g.light_vapour(A, 40.);
        g.deposit(A, Deposit::Gas, 0.4);
        assert!(advance(&mut g, Material::Concrete, 0., |_| 0.).is_empty());
        g.light_vapour(A, 40.);
        assert!(!advance(&mut g, Material::Concrete, 0., |_| 0.).is_empty());
    }

    #[test]
    fn a_shaken_slope_slides_down_and_piles_up_at_its_foot() {
        // Four cells of slope, then flat ground.
        let run = |material, steep: f32, blast: f32| {
            let mut g = Ground::default();
            let hill = move |p: Vec2| (4. - (p.x / SPAN).floor()).clamp(0., 4.) * steep;
            g.touch(A).unwrap().pressure = blast;
            let mut pushed = 0f32;
            for _ in 0..40 {
                advance(&mut g, material, 0., hill);
                pushed = pushed.max(g.iter().map(|(_, c)| c.impulse.x).fold(0., f32::max));
            }
            assert!(g.iter().all(|(_, c)| c.slide == 0.), "it comes to rest");
            let foot: f32 = g.iter().filter(|(p, _)| p.x > 3. * SPAN).map(|(_, c)| c.rubble).sum();
            (g.sample(A).relief, foot, pushed)
        };
        let (scar, foot, push) = run(Material::Snow, 9., 1.4);
        assert!(scar < -0.3 && foot > 0.8 && push > 6., "{scar} {foot} {push}");
        assert_eq!(run(Material::Snow, 3., 1.4).1, 0., "a gentle slope holds");
        assert_eq!(run(Material::Snow, 9., 0.2).1, 0., "a small shock does nothing");
        assert_eq!(run(Material::Concrete, 9., 1.4).1, 0., "paving holds");
        assert!(run(Material::Turf, 14., 1.4).1 < foot, "roots hold more than snow");
    }

    #[test]
    fn rain_lets_go_of_a_bank_that_holds_when_dry() {
        assert_eq!(Cell { pressure: 1., ..Default::default() }.slides(Material::Soil, 0., 7.).0, 0.);
        assert!(Cell { pressure: 1., ..Default::default() }.slides(Material::Soil, 1., 7.).0 > 0.);
    }
}
