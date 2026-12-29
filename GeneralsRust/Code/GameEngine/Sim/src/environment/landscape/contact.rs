//! Surface exchange at one supported contact on the six-frame body clock.
//! No independent timers or damage handlers. Loads travel with the body's ID.
use generals_game_domain::math::PortableMath as _;
use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Coating {
    pub heat: f32,
    pub water: f32,
    pub fuel: f32,
    pub toxin: f32,
    pub fallout: f32,
    pub charge: f32,
    pub mud: f32,
    pub stress: f32,
    last: Vec2,
    /// Who answers for the taint it carries.
    #[serde(default)]
    pub claim: Claim,
}
impl Coating {
    pub(super) fn values(&self) -> [f32; 10] {
        [
            self.heat,
            self.water,
            self.fuel,
            self.toxin,
            self.fallout,
            self.charge,
            self.mud,
            self.stress,
            self.last.x,
            self.last.y,
        ]
    }
    pub(super) fn valid(&self) -> bool {
        self.last.is_finite() && self.values()[..8].iter().all(|v| (0. ..=16.).contains(v))
    }
    pub fn burning(self) -> bool {
        self.fuel > 0.004 && self.heat > 0.26 && self.water < 0.08
    }
    fn empty(self) -> bool {
        self.values()[..8].iter().all(|x| *x < 0.0008)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub at: Vec2,
    pub bed_height: f32,
    pub speed: f32,
    /// Effective supported load scaled by footprint.
    pub load: f32,
    pub body: Material,
    pub substrate: Material,
    pub moisture: f32,
    pub river: bool,
    pub burning: bool,
    pub fixed: bool,
}

fn balance(a: &mut f32, b: &mut f32, capacity: f32, rate: f32) {
    let exchange = ((*a).min(capacity) - *b) * rate.clamp(0., 1.);
    *a -= exchange;
    *b += exchange;
}
impl Landscape {
    /// Returns the volume converted to steam. The caller deposits it in the
    /// atmosphere at the support height, respecting overhead decks.
    pub fn contact(&mut self, id: u32, hit: Contact) -> f32 {
        let p = hit.at;
        if !p.is_finite() || !hit.speed.is_finite() || !hit.load.is_finite() {
            return 0.;
        }
        let Some(c) = self.ground.touch(p) else {
            return 0.;
        };
        // Dry tracks may sleep immediately and never visit the flow solver.
        if !c.active() {
            c.material = if hit.river {
                Material::Water
            } else {
                hit.substrate
            };
        }
        let mut skin = self.carried.remove(&id).unwrap_or(Coating {
            last: p,
            ..Default::default()
        });
        let travel = (p.distance(skin.last) / SPAN).min(1.);
        skin.last = p;
        let load = hit.load.clamp(0.1, 3.);
        let rolling = if hit.fixed {
            0.
        } else {
            (hit.speed * 0.026).min(1.)
        };
        let contact = 0.15 + 0.55 * travel;
        if !hit.fixed {
            if hit.river {
                skin.water = skin.water.max(0.22)
            }
            if !hit.river {
                balance(&mut c.water, &mut skin.water, 0.25, contact);
            }
            balance(&mut c.fuel, &mut skin.fuel, 0.11, contact);
            balance(&mut c.dissolved, &mut skin.toxin, 0.12, contact);
            balance(&mut c.fallout, &mut skin.fallout, 0.13, contact * 0.65);
            // Mud on the tracks carries its author along, both ways.
            skin.claim = if skin.toxin + skin.fallout > 0.001 { c.claim.or(skin.claim) } else { Claim::default() };
            if c.foul() > 0.001 {
                c.claim = c.claim.or(skin.claim);
            }
            let loose = hit.substrate.props().porosity * (1. - c.compaction);
            let wet = c.saturation().max(hit.moisture);
            let bite = loose * rolling * load;
            if !hit.river && bite > 0. {
                // Compact loose substrate once. A saturated rut deepens more.
                let packed = (bite * 0.055).min(1. - c.compaction);
                c.compaction += packed;
                c.relief = (c.relief - packed * (0.28 + wet * 0.86)).max(-5.);
                c.sediment += packed * wet;
            }
            balance(&mut c.sediment, &mut skin.mud, 0.18, contact);
            let fracture = c.ice.min(load * (0.016 + 0.045 * rolling));
            c.ice -= fracture;
            c.water += fracture;
        }
        let wet = (skin.water * 6.).max(c.saturation()).min(1.);
        balance(
            &mut c.charge,
            &mut skin.charge,
            1.,
            contact * hit.body.conductance(wet),
        );
        skin.charge *= 0.79;
        balance(
            &mut c.heat,
            &mut skin.heat,
            1.6,
            contact / hit.body.thermal_capacity(),
        );
        if hit.burning {
            skin.heat = skin.heat.max(0.65);
        }
        if skin.burning() {
            let spent = skin.fuel.min(0.008);
            skin.fuel -= spent;
            skin.heat = (skin.heat + spent * 9.).min(2.);
            c.smoke = (c.smoke + spent * 6.).min(6.);
            c.embers = (c.embers + spent * 2.).min(4.);
        }
        let steam = skin.water.min(skin.heat * 0.23);
        skin.water -= steam;
        skin.heat = (skin.heat - steam * 3.).max(0.) * 0.955;
        skin.water *= 0.98;
        if hit.river || c.water > 0.3 {
            // Oil floats off before it can ignite again.
            let wash = skin.fuel * 0.75;
            skin.fuel -= wash;
            c.fuel += wash;
            let silt = skin.mud * 0.7;
            skin.mud -= silt;
            c.sediment += silt;
        }
        let shock = (c.impulse.length() * 0.015 + c.pressure * 0.25).min(1.);
        skin.stress = (skin.stress * 0.92 + shock + rolling * c.rubble * 0.003).min(2.);
        c.height = c
            .level(super::Bed {
                height: hit.bed_height,
                water: hit.river,
            })
            .height;
        if !skin.empty() {
            self.carried.insert(id, skin);
        }
        steam
    }
    /// A death leaves the remainder exactly once. A despawn simply retires it.
    pub fn shed(&mut self, id: u32, at: Vec2) {
        if let Some(s) = self.carried.remove(&id)
            && let Some(c) = self.ground.touch(at)
        {
            c.water = (c.water + s.water).min(128.);
            c.heat = (c.heat + s.heat).min(6.);
            c.fuel = (c.fuel + s.fuel).min(6.);
            c.dissolved = (c.dissolved + s.toxin).min(64.);
            c.fallout = (c.fallout + s.fallout).min(16.);
            c.claim = c.claim.or(s.claim);
            c.charge = (c.charge + s.charge).min(4.);
            c.sediment = (c.sediment + s.mud).min(4.);
        }
    }
}
impl Ground {
    /// Wheels and tracks grind a heap down to gravel, `share` of it at a time.
    pub fn grind(&mut self, at: Vec2, share: f32) {
        if let Some(c) = self.cells.get_mut(&key(at)) {
            let gone = c.rubble * share.clamp(0., 1.);
            c.rubble -= gone;
            c.height -= gone;
        }
    }
    pub fn gust(&mut self, at: Vec2, velocity: Vec2) {
        if velocity.is_finite()
            && velocity.length_squared() > 0.01
            && let Some(c) = self.cells.get_mut(&key(at))
        {
            c.gust = (c.gust + velocity).clamp_length_max(32.);
        }
    }
    /// Clean air pressed down by a rotor, `strength` from 0 to 1 for a tenth
    /// of a second. It carries off smoke and most of the poison. What has
    /// soaked in stays, so ground under a helicopter is safer and never safe.
    pub fn air_out(&mut self, at: Vec2, strength: f32) {
        const SOAKED: [f32; 2] = [0.09, 0.05];
        if !(strength > 0.) { return; }
        let Some(c) = self.cells.get_mut(&key(at)) else { return };
        let stays = (-0.35 * strength.min(1.)).p_exp();
        for (v, rest) in [&mut c.gas, &mut c.dissolved].into_iter().zip(SOAKED) {
            *v = v.min(rest + (*v - rest).max(0.) * stays);
        }
        c.smoke *= stays;
        // Fallout is dust. The loose part flies, the ground stays hot.
        let hot = 1.6 * FALLOUT_HARMS;
        c.fallout = c.fallout.min(hot + (c.fallout - hot).max(0.) * (-0.12 * strength.min(1.)).p_exp());
    }
    pub fn spill(&mut self, p: Vec2, amount: f32) -> f32 {
        let Some(c) = self.touch(p) else { return 0. };
        let captured = amount.max(0.).min((4. - c.fuel).max(0.));
        c.fuel += captured;
        captured
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Vec2 = Vec2::splat(8.);
    const B: Vec2 = Vec2::new(24., 8.);
    fn hit(at: Vec2) -> Contact {
        Contact {
            at,
            bed_height: 14.,
            speed: 25.,
            load: 2.,
            body: Material::Metal,
            substrate: Material::Soil,
            moisture: 0.,
            river: false,
            burning: false,
            fixed: false,
        }
    }
    #[test]
    fn dry_tracks_sleep_until_rain_and_shallow_water_accepts_momentum() {
        let mut field = Landscape::default();
        for _ in 0..20 {
            field.contact(1, hit(A));
        }
        let rut = field.ground.sample(A);
        assert!(rut.height > 12. && rut.material == Material::Soil);
        assert!(rut.compaction > 0.2 && rut.relief < 0.);
        assert!(!field.ground.needs_step(0.));
        assert!(field.ground.needs_step(1.));
        field.ground.wet(B, 0.6);
        field.ground.splash(B, Vec2::X * 3., 0.35);
        let wake = field.ground.sample(B);
        assert!(wake.current.x > 0. && wake.front.x > 0. && wake.sediment > 0.);
        assert!(field.valid());
    }

    #[test]
    fn tire_exchange_and_destruction_preserve_the_inventory() {
        let mut field = Landscape::default();
        let g = &mut field.ground;
        g.deposit(A, Deposit::Fuel, 0.4);
        g.deposit(A, Deposit::Fallout, 0.2);
        g.touch(A).unwrap().dissolved = 0.2;
        field.contact(1, hit(A));
        assert!(field.carried[&1].fuel > 0.);
        field.contact(1, hit(B));
        let trail = field.ground.sample(B);
        assert!(trail.dissolved > 0. && trail.fuel > 0. && trail.fallout > 0.);
        field.shed(1, B);
        field.shed(1, B);
        let mass = field
            .ground
            .iter()
            .map(|(_, c)| c.fuel + c.dissolved + c.fallout)
            .sum::<f32>();
        assert!((mass - 0.8).abs() < 0.00001);
        assert!(field.carried.is_empty());
    }
    #[test]
    fn burning_residue_steams_and_floats_off_in_the_river() {
        let mut field = Landscape::default();
        field.ground.deposit(A, Deposit::Fuel, 1.);
        field.ground.deposit(A, Deposit::Heat, 2.);
        for _ in 0..5 {
            field.contact(2, hit(A));
        }
        assert!(field.carried[&2].burning());
        let steam = field.contact(
            2,
            Contact {
                river: true,
                ..hit(B)
            },
        );
        assert!(steam > 0. && field.ground.sample(B).fuel > 0.);
        assert!(!field.carried[&2].burning());
    }
    #[test]
    fn load_packs_mud_then_leaves_it_on_paving() {
        let mut field = Landscape::default();
        field.contact(
            7,
            Contact {
                moisture: 1.,
                ..hit(A)
            },
        );
        let rut = field.ground.sample(A);
        assert!(rut.height > 12. && rut.material == Material::Soil);
        assert!(rut.compaction > 0. && rut.relief < 0.);
        field.contact(
            7,
            Contact {
                substrate: Material::Concrete,
                ..hit(B)
            },
        );
        assert!(field.ground.sample(B).sediment > 0.);
    }
    fn step(g: &mut Ground, frozen: bool, open: bool) {
        g.step(
            &mut SurfaceWork::default(),
            0.,
            Vec2::ZERO,
            frozen,
            |_| {
                Some(Site {
                    bed: Bed {
                        water: false,
                        height: 0.,
                    },
                    material: Material::Concrete,
                    moisture: 0.,
                })
            },
            |_, _, _, _| open,
            |_, _, _, _| {},
        )
    }
    #[test]
    fn seasonal_ice_fractures_by_load_then_thaws() {
        let mut field = Landscape::default();
        field.ground.wet(A, 0.6);
        for _ in 0..24 {
            step(&mut field.ground, true, false);
        }
        let before = field.ground.sample(A);
        assert!(before.ice > 0.35 && before.traction().0 < 0.8);
        let mut light = field.clone();
        light.contact(
            1,
            Contact {
                load: 0.2,
                ..hit(A)
            },
        );
        field.contact(1, hit(A));
        assert!(field.ground.sample(A).ice < light.ground.sample(A).ice);
        for _ in 0..20 {
            step(&mut field.ground, false, false);
        }
        assert_eq!(field.ground.sample(A).ice, 0.);
        assert!(field.ground.sample(A).water > 0.);
    }
    #[test]
    fn pressure_reflects_and_counterpropagating_fronts_cancel_momentum() {
        let mut field = Ground::default();
        for p in [A, B + Vec2::X * SPAN] {
            field.excavate(p, 8., 1., |_| Some(Material::Concrete));
        }
        step(&mut field, false, true);
        assert!(field.sample(B).pressure > 0.2);
        assert!(field.sample(B).front.length() < 0.001 && field.sample(B).impulse.length() < 0.001);
    }
    #[test]
    fn one_probe_per_undirected_edge_and_no_reused_floor_after_a_map_change() {
        let mut work = SurfaceWork::default();
        let mut field = Ground::default();
        for y in 0..2 {
            for x in 0..2 {
                field.burn(Vec2::new(x as f32, y as f32) * SPAN, 1.);
            }
        }
        let mut edges = 0;
        for h in [4., 19.] {
            field.step(
                &mut work,
                0.,
                Vec2::ZERO,
                false,
                |_| {
                    Some(Site {
                        bed: Bed {
                            height: h,
                            water: false,
                        },
                        material: Material::Stone,
                        moisture: 0.,
                    })
                },
                |_, _, _, _| {
                    edges += 1;
                    false
                },
                |_, _, _, _| {},
            );
            assert_eq!(field.sample(A).height, h);
        }
        assert_eq!(edges, 24);
    }
    #[test]
    fn rotors_thin_poison_but_leave_what_soaked_in() {
        let mut g = Ground::default();
        g.deposit(A, Deposit::Gas, 1.);
        g.deposit(A, Deposit::Smoke, 1.);
        g.deposit(A, Deposit::Fallout, 1.);
        for _ in 0..30 { g.air_out(A, 1.); }
        let c = g.sample(A);
        assert!(c.gas > 0.05 && c.gas < 0.2 && c.smoke < 0.01, "{} {}", c.gas, c.smoke);
        assert!(c.fallout > FALLOUT_HARMS && c.fallout < 0.6, "{}", c.fallout);
        g.air_out(B, 1.);
        assert_eq!(g.sample(B), Cell::default());
    }
    #[test]
    fn downwash_drives_embers_and_ventilates_a_fire() {
        let mut closed = Ground::default();
        closed.burn(A, 2.);
        closed.deposit(A, Deposit::Embers, 1.);
        closed.deposit(A, Deposit::Fuel, 1.);
        let mut open = closed.clone();
        for _ in 0..8 {
            open.gust(A, Vec2::X * 20.);
            step(&mut open, false, true);
            step(&mut closed, false, false);
        }
        assert!(open.sample(B).embers > open.sample(A - Vec2::X * SPAN).embers);
        assert!(closed.sample(A).stale_air > open.sample(A).stale_air);
    }
}

pub const SINGE_HEAT: f32 = 0.13;
pub const IGNITION_HEAT: f32 = 0.65;
/// Highest possible scorch fraction without consuming foliage in a fire.
pub const MAX_SINGE: f32 = 0.52;

/// Fixed 0.1 s surface step. Peak heat singes leaves immediately. Stored
/// heat lets repeated smaller doses ignite the same finite reserve of wood.
pub fn heat_foliage(
    tree: &mut generals_game_domain::terrain::FoliageHeat,
    exposure: f32,
    wet: f32,
) -> f32 {
    let dry = 1. - wet.clamp(0., 1.);
    let incident = exposure.clamp(0., 2.) * dry;
    tree.heat = (tree.heat * (0.60 + 0.24 * dry) + incident * 0.44).min(2.);
    if tree.heat < 0.005 {
        tree.heat = 0.;
    }
    tree.charred = tree
        .charred
        .max(((incident - SINGE_HEAT) * 0.38).clamp(0., MAX_SINGE));
    let threshold = if tree.burning { 0.25 } else { IGNITION_HEAT };
    tree.burning = dry > 0.32 && tree.heat > threshold && tree.charred < 1.;
    if !tree.burning {
        return 0.;
    }
    let consumed = (0.016 * dry * (0.6 + 0.4 * tree.heat)).min(1. - tree.charred);
    tree.charred = (tree.charred + consumed).min(1.);
    tree.heat = (tree.heat + 8. * consumed).min(2.);
    consumed
}

/// Ash keeps the shape of the tree up to here, unless something touches it.
pub const ASH_STANDS: f32 = 0.25;
const ASH_FALLS_ALONE: f32 = ASH_STANDS / 100.;

/// Heat a tree receives from the light of a nuclear flash. One turns it to
/// ash on the spot. The light spreads with distance and outruns the shock.
pub fn thermal_dose(core: f32, distance: f32) -> f32 {
    (core * 0.62 / distance.max(1.)).powi(2)
}

/// Inside the fireball nothing waits for the wind.
pub fn ash_after(dose: f32) -> f32 {
    if dose >= 3.5 { ASH_STANDS } else { ASH_FALLS_ALONE }
}

/// `toward` points at the flash. Only what faces it is scorched.
pub fn flash_foliage(
    tree: &mut generals_game_domain::terrain::FoliageHeat, dose: f32, wet: f32, toward: glam::Vec2,
) {
    let dose = dose * (1. - 0.6 * wet.clamp(0., 1.));
    if !dose.is_finite() || dose < SINGE_HEAT || tree.ash > 0. {
        return;
    }
    let toward = toward.normalize_or_zero();
    if dose >= 1. {
        tree.charred = 1.;
        tree.heat = 0.;
        tree.burning = false;
        tree.ash = ash_after(dose);
        tree.scorch_from = toward;
        return;
    }
    let scorched = 0.9 * dose.p_powf(0.7);
    if scorched > tree.charred {
        tree.scorch_from = toward.lerp(tree.scorch_from, tree.charred / scorched);
        tree.charred = scorched;
    }
    tree.heat = tree.heat.max((2.2 * dose).min(2.));
    tree.burning = tree.heat > IGNITION_HEAT && tree.charred < 1.;
}

/// One logic tick of an ash tree coming apart.
pub fn crumble(ash: f32) -> f32 {
    if ash <= 0. { 0. }
    else if ash < ASH_STANDS { ash + ASH_FALLS_ALONE }
    else { (ash + 0.05).min(1.) }
}

#[test]
fn a_flash_leaves_ash_near_fire_further_out_and_a_scorched_side_beyond() {
    let lit = |distance: f32| {
        let mut tree = generals_game_domain::terrain::FoliageHeat::default();
        flash_foliage(&mut tree, thermal_dose(200., distance), 0., glam::Vec2::X);
        tree
    };
    let (near, mid, far, safe) = (lit(90.), lit(170.), lit(300.), lit(600.));
    assert!(near.ash > 0. && near.charred == 1. && !near.burning);
    assert!(mid.ash == 0. && mid.burning && mid.charred < 1.);
    assert!(!far.burning && far.charred > 0. && far.charred < mid.charred);
    assert_eq!(safe, Default::default());
    let ticks = |mut ash: f32| (0..).find(|_| { ash = crumble(ash); ash >= 1. }).unwrap();
    assert!(ticks(ASH_STANDS) < 18, "a gust takes it in half a second");
    assert!((90..140).contains(&ticks(near.ash)), "left alone it stands for some seconds");
}

#[test]
fn foliage_remembers_exposure_and_can_only_consume_its_fuel_once() {
    let mut dry = Default::default();
    let mut wet = Default::default();
    for _ in 0..12 {
        heat_foliage(&mut dry, 0.45, 0.);
        heat_foliage(&mut wet, 0.45, 0.96);
    }
    assert!(dry.burning);
    assert!(!wet.burning && wet.charred == 0.);
    for _ in 0..150 {
        heat_foliage(&mut dry, 0., 0.);
    }
    assert_eq!(dry.charred, 1.);
    assert_eq!(heat_foliage(&mut dry, 2., 0.), 0.);
    assert!(!dry.burning);
}
