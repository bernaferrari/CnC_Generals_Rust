//! Fire that walks through standing grass. A burning cell hands its flame to
//! the next with a share that depends on wind and slope: less than all of it
//! on calm level ground, so a shell burst burns out by itself, nearly all of
//! it downwind or uphill, so a fire there runs. Bare earth, roads, packed
//! ruts, wet ground and old ash carry nothing, whoever put them there.
use super::*;

/// Weaker than this, a flame gutters out.
const GUTTERS: f32 = 0.2;
/// Grass burnt per step at full strength: about five seconds a cell.
const EATS: f32 = 0.024;
/// Heat at which dry grass beside a flame catches.
const CATCHES: f32 = 0.4;
/// Heat that lights grass with no flame next to it.
const LIGHTS: f32 = 0.62;

/// Standing grass left to burn, 0..1.
fn stand(material: Material, c: &Cell, moisture: f32) -> f32 {
    if !matches!(material, Material::Turf | Material::Foliage) {
        return 0.;
    }
    let wet = c.saturation().max(moisture);
    (1. - c.spent)
        * (1. - c.compaction)
        * (1. - 0.4 * c.rubble - 0.5 * c.relief.abs()).max(0.)
        * (1. - 2.2 * wet - 2. * c.ice).max(0.)
}

impl Cell {
    pub fn ablaze(&self) -> bool {
        self.blaze > GUTTERS
    }

    /// Blades still standing where turf grows, whatever they would burn like.
    pub fn grass(&self) -> f32 {
        ((1. - self.spent) * (1. - self.compaction) * (1. - 0.4 * self.rubble - 0.5 * self.relief.abs())
            * (1. - self.water - 2. * self.ice)).clamp(0., 1.)
    }

    /// Flame handed to a neighbour, and the heat that comes with it.
    pub(super) fn spreads(&self, n: &Cell, b: Site, along: f32, climb: f32) -> (f32, f32) {
        if !self.ablaze() || n.ablaze() {
            return (0., 0.);
        }
        let draw = 0.045 * along.clamp(-8., 14.) + 0.05 * climb.clamp(-6., 8.);
        let share = (0.70 + 0.5 * draw).clamp(0.2, 0.94);
        let fuel = stand(b.material, n, b.moisture).min(1.);
        let flame = self.blaze * share * fuel.sqrt();
        if flame <= GUTTERS {
            return (0., 0.);
        }
        (flame, self.blaze * (0.038 + 0.05 * draw).clamp(0.008, 0.085))
    }

    /// Burn one step of grass. `reach` is the best flame offered by a
    /// neighbour, zero where there is none.
    pub(super) fn smoulder(&mut self, a: Site, reach: f32, rain: f32) {
        let fuel = stand(a.material, self, a.moisture);
        if self.ablaze() {
            let eaten = (EATS * (0.45 + 0.55 * self.blaze)).min(1. - self.spent);
            self.spent += eaten;
            self.heat = self.heat.max(0.42 + 0.72 * self.blaze);
            self.smoke = (self.smoke + 0.05 * self.blaze).min(8.);
            self.embers = (self.embers + 0.35 * eaten * self.blaze).min(6.);
            // The last of the stalks go quickly. A shock wave blows it out.
            let starved = if self.spent > 0.86 { 0.7 } else { 1. };
            let doused = (1. - 1.6 * self.saturation().max(a.moisture) - 0.2 * rain).max(0.);
            let blown = if self.pressure > 1.4 { 0. } else { 1. };
            self.blaze *= starved * doused * blown;
        } else if fuel > 0.3 && self.pressure <= 1.4 {
            if reach > GUTTERS {
                if self.heat > CATCHES {
                    self.blaze = reach.min(1.);
                }
            } else if self.heat > LIGHTS {
                self.blaze = (0.75 * fuel.sqrt() * self.heat.min(1.2)).min(1.);
            }
        }
        if !self.ablaze() {
            self.blaze = 0.;
        }
    }
}

impl Ground {
    /// Grass comes back through its own ash, sooner under rain, and the ground
    /// takes in what buildings left within a minute or two. Called once
    /// a second, so sleeping ground stays asleep the rest of the time.
    pub fn regrow(&mut self, rain: f32) {
        let k = 0.0026 * (1. + 2. * rain.clamp(0., 1.));
        let changes = &mut self.changes;
        self.cells.retain(|&at, c| {
            if c.rubble > 0. {
                let gone = if c.rubble < 0.3 { c.rubble } else { c.rubble * 0.03 };
                (c.rubble, c.height) = (c.rubble - gone, c.height - gone);
                changes.mark(at);
            }
            if c.spent <= 0. || c.blaze > 0. || c.heat > 0.05 || c.material != Material::Turf {
                return true;
            }
            c.spent = (c.spent - k).max(0.);
            changes.mark(at);
            c.active() || c.spent + c.rubble + c.relief.abs() + c.compaction + c.melted > 0.01
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Vec2 = Vec2::splat(8.);

    fn run(wind: Vec2, rain: f32, slope: f32, ground: &mut Ground, material: impl Fn(Vec2) -> Material) -> (f32, f32, f32) {
        for _ in 0..900 {
            ground.advance(
                rain, wind,
                |p| Some(Site { bed: Bed { height: p.x * slope, water: false }, material: material(p), moisture: 0. }),
                |_, _, _, _| true,
                |_, _, _, _| {},
            );
        }
        assert!(ground.cells.values().all(|c| !c.ablaze()), "every fire ends");
        let ash = |f: fn(f32, Vec2) -> f32| ground.iter().filter(|(_, c)| c.spent > 0.5).fold(0., |far, (p, _)| f(far, p - HOME));
        (ash(|far, p| far.max(p.x)), ash(|far, p| far.max(-p.x)), ash(|far, p| far.max(p.y.abs())))
    }
    fn lit() -> Ground {
        let mut g = Ground::default();
        g.burn(HOME, 1.2);
        g
    }

    #[test]
    fn grass_fire_runs_with_wind_and_slope_and_ends_by_itself() {
        let calm = run(Vec2::ZERO, 0., 0., &mut lit(), |_| Material::Turf);
        let windy = run(Vec2::X * 12., 0., 0., &mut lit(), |_| Material::Turf);
        let uphill = run(Vec2::ZERO, 0., 0.45, &mut lit(), |_| Material::Turf);
        println!("calm {calm:?} windy {windy:?} uphill {uphill:?}");
        assert!(calm.0 >= SPAN && calm.0 <= 5. * SPAN, "{calm:?}");
        assert!(windy.0 > 2.5 * calm.0 && windy.0 > 3. * windy.1, "{windy:?}");
        assert!(uphill.0 > calm.0 && uphill.0 > uphill.1, "{uphill:?}");
    }

    #[test]
    fn roads_ruts_rain_and_ash_stop_a_grass_fire() {
        let wind = Vec2::X * 10.;
        let free = run(wind, 0., 0., &mut lit(), |_| Material::Turf).0;
        let gap = 3. * SPAN;
        let paved = run(wind, 0., 0., &mut lit(), |p| {
            if p.x > gap && p.x < gap + 5. * SPAN { Material::Concrete } else { Material::Turf }
        }).0;
        assert!(paved <= gap && free > gap, "{paved} {free}");
        for spoil in [|c: &mut Cell| c.compaction = 1., |c: &mut Cell| c.spent = 1.] {
            let mut g = lit();
            for x in 3..8 {
                for z in -12..12 {
                    spoil(g.touch(HOME + Vec2::new(x as f32, z as f32) * SPAN).unwrap());
                }
            }
            run(wind, 0., 0., &mut g, |_| Material::Turf);
            assert!(g.sample(HOME + Vec2::X * 9. * SPAN).spent < 0.5);
        }
        let mut wet = lit();
        for x in -6..12 {
            for z in -6..6 {
                wet.wet(HOME + Vec2::new(x as f32, z as f32) * SPAN, 0.8);
            }
        }
        assert!(run(wind, 1., 0., &mut wet, |_| Material::Turf).0 <= SPAN);
    }

    #[test]
    fn burnt_grass_grows_back_and_then_costs_nothing() {
        let mut g = Ground::default();
        let c = g.touch(HOME).unwrap();
        c.spent = 1.;
        c.material = Material::Turf;
        for _ in 0..100 { g.regrow(0.); }
        let dry = g.sample(HOME).spent;
        assert!(dry > 0.5 && dry < 0.9);
        for _ in 0..200 { g.regrow(1.); }
        assert!(g.is_empty());
    }
}
