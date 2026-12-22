//! Sparse horizontal transport on the logic clock. Y is up. The map supplies
//! the river level and substrate, cells hold only departures from that state.
//! Every edge reads the previous step, so newly arrived mass cannot travel
//! again in the same step. A closed edge reflects a pulse but passes no fluid.
use super::relief::{bowl_depth, crater_profile, yielding};
use super::transport::{Bed, Transport};
use crate::material::Material;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SPAN: f32 = 16.;
const LIMIT: usize = 1536;
type Key = (i32, i32);
fn key(p: Vec2) -> Key {
    let v = (p / SPAN)
        .floor()
        .clamp(Vec2::splat(-1e6), Vec2::splat(1e6));
    (v.x as i32, v.y as i32)
}
fn center((x, z): Key) -> Vec2 {
    (Vec2::new(x as f32, z as f32) + Vec2::splat(0.5)) * SPAN
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cell {
    pub material: Material,
    pub height: f32,
    pub water: f32,
    pub damp: f32,
    pub heat: f32,
    pub charge: f32,
    pub gas: f32,
    pub dissolved: f32,
    pub fallout: f32,
    pub relief: f32,
    pub rubble: f32,
    pub pressure: f32,
    pub current: Vec2,
    pub wind: Vec2,
    pub impulse: Vec2,
    pub melted: f32,
    pub conductor: f32,
    pub smoke: f32,
    pub spent: f32,
}
impl Cell {
    pub fn saturation(self) -> f32 {
        (self.water + self.damp).min(1.)
    }
    pub fn traction(self) -> (f32, f32) {
        let loose = (self.rubble * 0.08 + self.relief.abs() * 0.09).min(0.58);
        let wet = self.saturation();
        (
            (1. - loose - 0.23 * wet).max(0.32),
            1. + loose + self.water.min(2.) * 0.34,
        )
    }
    pub fn cover(self) -> f32 {
        self.rubble - self.relief.min(0.)
    }
    pub fn concentration(self) -> f32 {
        self.dissolved / (0.5 + self.water)
    }
    fn values(self) -> [f32; 22] {
        [
            self.height,
            self.water,
            self.damp,
            self.heat,
            self.charge,
            self.gas,
            self.dissolved,
            self.fallout,
            self.relief,
            self.rubble,
            self.pressure,
            self.current.x,
            self.current.y,
            self.wind.x,
            self.wind.y,
            self.impulse.x,
            self.impulse.y,
            self.melted,
            self.conductor,
            self.smoke,
            self.spent,
            self.material as u8 as f32,
        ]
    }
    fn active(self) -> bool {
        self.water
            + self.heat
            + self.damp
            + self.charge
            + self.gas
            + self.dissolved
            + self.fallout
            + self.pressure
            + self.smoke
            + self.conductor
            > 0.001
            || self.current.length_squared() + self.impulse.length_squared() > 0.01
    }
}

#[derive(Clone, Copy)]
pub struct Site {
    pub bed: Bed,
    pub material: Material,
    pub moisture: f32,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Landscape {
    pub ground: Ground,
    pub transport: Transport,
}
impl Landscape {
    pub fn is_empty(&self) -> bool {
        self.ground.is_empty() && self.transport.patches().is_empty()
    }
    pub fn valid(&self) -> bool {
        self.transport.valid()
            && self.ground.cells.len() <= LIMIT
            && self.ground.cells.iter().all(|(&(x, z), c)| {
                x.unsigned_abs() <= 1_000_000
                    && z.unsigned_abs() <= 1_000_000
                    && c.values().iter().all(|n| n.is_finite() && n.abs() <= 1e6)
                    && c.values()[1..8].iter().all(|n| *n >= 0. && *n <= 128.)
                    && (-5. ..=2.).contains(&c.relief)
                    && (0. ..=12.).contains(&c.rubble)
                    && (0. ..=1.).contains(&c.melted)
            })
    }
    pub fn fingerprint(&self, mut put: impl FnMut(u32)) {
        self.transport.fingerprint(&mut put);
        put(self.ground.cells.len() as u32);
        for (&(x, z), c) in &self.ground.cells {
            put(x as u32);
            put(z as u32);
            for n in c.values() {
                put(n.to_bits());
            }
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ground {
    cells: BTreeMap<Key, Cell>,
}

#[derive(Default, Clone, Copy)]
struct Delta {
    water: f32,
    chemical: f32,
    gas: f32,
    heat: f32,
    charge: f32,
    fallout: f32,
    pressure: f32,
    impulse: Vec2,
    flow: Vec2,
    draft: Vec2,
    smoke: f32,
}
#[derive(Clone, Copy)]
pub enum Deposit {
    Heat,
    Charge,
    Gas,
    Fallout,
    Wash,
    Water,
    Debris,
    Smoke,
}

impl Ground {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    pub fn sample(&self, p: Vec2) -> Cell {
        self.cells.get(&key(p)).copied().unwrap_or_default()
    }
    pub fn iter(&self) -> impl Iterator<Item = (Vec2, Cell)> + '_ {
        self.cells.iter().map(|(&k, &v)| (center(k), v))
    }
    fn touch(&mut self, p: Vec2) -> Option<&mut Cell> {
        if !p.is_finite() {
            return None;
        }
        let k = key(p);
        if self.cells.len() >= LIMIT && !self.cells.contains_key(&k) {
            // Reclaim quiet terrain before ever displacing a moving front.
            let old = self
                .cells
                .iter()
                .find(|(_, c)| !c.active())
                .map(|(&k, _)| k)?;
            self.cells.remove(&old);
        }
        Some(self.cells.entry(k).or_default())
    }
    pub fn level(&self, p: Vec2, bed: Bed) -> Bed {
        let c = self.sample(p);
        let base = if bed.water {
            bed.height
        } else {
            bed.height + c.relief + c.rubble
        };
        Bed {
            height: base + c.water,
            water: bed.water || c.water > 0.32,
        }
    }
    pub fn deposit(&mut self, p: Vec2, what: Deposit, amount: f32) {
        if !amount.is_finite() || amount <= 0. {
            return;
        }
        let Some(c) = self.touch(p) else { return };
        let (v, limit) = match what {
            Deposit::Heat => (&mut c.heat, 4.),
            Deposit::Charge => (&mut c.charge, 4.),
            Deposit::Gas => (&mut c.gas, 4.),
            Deposit::Fallout => (&mut c.fallout, 4.),
            Deposit::Water => (&mut c.water, 64.),
            Deposit::Debris => (&mut c.rubble, 12.),
            Deposit::Smoke => (&mut c.smoke, 3.),
            Deposit::Wash => {
                c.gas = 0.;
                c.dissolved = 0.;
                c.fallout = 0.;
                return;
            }
        };
        *v = (*v + amount).min(limit);
    }
    pub fn wet(&mut self, p: Vec2, a: f32) {
        self.deposit(p, Deposit::Water, a)
    }
    pub fn burn(&mut self, p: Vec2, a: f32) {
        self.deposit(p, Deposit::Heat, a);
        self.deposit(p, Deposit::Smoke, 0.45 * a);
    }
    pub fn wave(&mut self, p: Vec2, velocity: Vec2) {
        if velocity.is_finite()
            && let Some(c) = self.touch(p)
        {
            c.current = (c.current + velocity).clamp_length_max(36.);
        }
    }
    pub fn conductor(&mut self, p: Vec2) {
        if let Some(c) = self.touch(p) {
            c.conductor = 1.;
        }
    }
    pub fn excavate(
        &mut self,
        at: Vec2,
        radius: f32,
        energy: f32,
        mut surface: impl FnMut(Vec2) -> Option<Material>,
    ) {
        if !at.is_finite() || !radius.is_finite() || !energy.is_finite() || energy <= 0. {
            return;
        }
        let r = radius.clamp(6., 104.);
        let d = bowl_depth(r, energy);
        let n = (r * 1.6 / SPAN).ceil() as i32;
        let origin = center(key(at));
        for z in -n..=n {
            for x in -n..=n {
                let offset = Vec2::new(x as f32, z as f32) * SPAN;
                let t = offset.length() / r;
                if t >= 1.6 {
                    continue;
                }
                let p = origin + offset;
                let Some(material) = surface(p) else { continue };
                let Some(c) = self.touch(p) else { continue };
                c.material = material;
                c.relief = (c.relief + crater_profile(t) * d * yielding(material)).clamp(-5., 2.);
                let power = energy * (1. - t).max(0.);
                c.pressure = (c.pressure + power).min(4.);
                c.impulse =
                    (c.impulse + offset.normalize_or_zero() * power * 14.).clamp_length_max(45.);
                c.rubble = (c.rubble - 2. * power).max(0.);
                if power > 0. {
                    c.heat = (c.heat + power * 0.34).min(3.);
                }
            }
        }
    }
    /// Consume a real flood film before drawing on static river water.
    pub fn evaporate(&mut self, p: Vec2, energy: f32) -> f32 {
        let Some(c) = self.cells.get_mut(&key(p)) else {
            return 0.;
        };
        let amount = c.water.min(energy.max(0.) * 0.65);
        c.height -= amount;
        c.water -= amount;
        amount
    }
    /// One 100 ms step. `probe` also bounds the simulation to the actual map.
    pub fn advance(
        &mut self,
        rain: f32,
        wind: Vec2,
        mut probe: impl FnMut(Vec2) -> Option<Site>,
        mut open: impl FnMut(Vec2, f32, Vec2, f32) -> bool,
        mut vapor: impl FnMut(Vec2, f32, f32, f32),
    ) {
        if self.cells.is_empty() {
            return;
        }
        let mut delta = BTreeMap::<Key, Delta>::new();
        let mut cache = BTreeMap::new();
        let mut available = LIMIT.saturating_sub(self.cells.len());
        let mut get = |k| *cache.entry(k).or_insert_with(|| probe(center(k)));
        let rain = rain.clamp(0., 1.);
        for (&k, &c) in &self.cells {
            if !c.active() && (rain == 0. || c.relief >= 0.) {
                continue;
            }
            let Some(a) = get(k) else {
                delta.entry(k).or_default();
                continue;
            };
            let p = center(k);
            let h = self.level(p, a.bed).height;
            let wet = if a.bed.water {
                1.
            } else {
                c.saturation().max(a.moisture)
            };
            let conduct = c.conductor.max(a.material.conductance(wet));
            let mut out = Delta::default();
            // An isolated damp stain only needs local absorption and drying.
            if c.water + c.heat + c.pressure + c.gas + c.smoke + c.dissolved + c.fallout + c.charge
                < 0.002
            {
                delta.entry(k).or_default();
                continue;
            }
            let mut shelter = Vec2::ZERO;
            let mut inflow = Vec2::ZERO;
            for (dx, dz) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
                let next = (k.0 + dx, k.1 + dz);
                let q = center(next);
                let dir = (q - p) / SPAN;
                let Some(b) = get(next) else { continue };
                let n = self.cells.get(&next).copied().unwrap_or_default();
                let nh = self.level(q, b.bed).height;
                let clear = open(p, h, q, nh);
                let pass = if clear {
                    (1. - n.rubble / 9.).clamp(0., 1.)
                } else {
                    0.
                };
                if pass == 0. {
                    shelter += dir.abs() * 0.5;
                }
                let pulse = c.pressure * 0.19;
                let incoming = pulse * pass;
                out.pressure += pulse - incoming;
                out.impulse -= dir * (pulse - incoming) * 12.;
                let film = if b.bed.water {
                    1.
                } else {
                    n.saturation().max(b.moisture)
                };
                let contact = conduct.min(n.conductor.max(b.material.conductance(film)));
                let charge = (c.charge - n.charge).max(0.) * 0.21 * contact * pass;
                let heat = (c.heat - n.heat).max(0.) * (0.028 + 0.062 * contact) * pass;
                let flow = (((h - nh) * 0.20 + c.current.dot(dir) * 0.018).max(0.) * pass)
                    .min(c.water * 0.245);
                let drift = (wind + c.impulse + c.wind).dot(dir).max(0.);
                let aerosol =
                    (0.012 + 0.006 * drift + 0.006 * (h - nh).clamp(0., 5.)).min(0.21) * pass;
                let gas = c.gas * aerosol;
                let smoke = c.smoke * aerosol;
                let river = if a.bed.water && b.bed.water {
                    (0.018 + 0.008 * c.current.dot(dir).max(0.) + 0.03 * (h - nh).max(0.)).min(0.22)
                } else {
                    0.
                };
                let carried = (flow / (c.water + 0.01) + river * pass).min(0.245);
                let chemical = c.dissolved * carried;
                let fallout = c.fallout * (0.35 * aerosol + 0.65 * carried);
                inflow += dir * ((n.heat - c.heat) * 4. * pass);
                if charge + heat + flow + gas + smoke + chemical + fallout + incoming < 0.0006 {
                    continue;
                }
                if !self.cells.contains_key(&next) && !delta.contains_key(&next) {
                    if available == 0 {
                        continue;
                    }
                    available -= 1;
                }
                let d = delta.entry(next).or_default();
                d.charge += charge;
                out.charge -= charge;
                d.draft -= dir * ((c.heat - n.heat).max(0.) * pass * 2.);
                d.heat += heat;
                out.heat -= heat;
                d.water += flow;
                out.water -= flow;
                d.flow += dir * flow * 4.;
                out.flow += dir * flow * 4.;
                d.gas += gas;
                out.gas -= gas;
                d.smoke += smoke;
                out.smoke -= smoke;
                d.chemical += chemical;
                out.chemical -= chemical;
                d.fallout += fallout;
                out.fallout -= fallout;
                d.pressure += incoming;
                d.impulse += dir * incoming * 14.;
            }
            let d = delta.entry(k).or_default();
            d.water += out.water;
            d.charge += out.charge;
            d.heat += out.heat;
            d.gas += out.gas;
            d.smoke += out.smoke;
            d.chemical += out.chemical;
            d.fallout += out.fallout;
            d.pressure += out.pressure;
            d.impulse += out.impulse;
            d.flow += out.flow;
            let side = Vec2::ONE - shelter;
            let channel = Vec2::new(shelter.y, shelter.x);
            let guided = wind * (side * (Vec2::ONE + 0.4 * channel) - Vec2::ONE);
            d.draft += inflow.clamp_length_max(9.);
            // Only the local deviation is stored. The map owns the base wind.
            d.draft += guided;
        }
        for (k, d) in delta {
            let Some(a) = get(k) else {
                self.cells.remove(&k);
                continue;
            };
            let p = center(k);
            let c = self.cells.entry(k).or_default();
            c.material = a.material;
            c.water = (c.water + d.water).clamp(0., 128.);
            let absorb = c
                .water
                .min(a.material.props().porosity * 0.027 * (1. - c.damp).max(0.));
            c.damp = (c.damp + absorb).min(1.) * 0.994;
            c.water -= absorb;
            let pooled = rain * (-c.relief).max(0.) * 0.008;
            c.water += (pooled.min((-c.relief - c.water).max(0.)) - 0.001).max(-c.water);
            c.pressure = (d.pressure * 0.85).min(4.);
            c.impulse = (c.impulse * 0.47 + d.impulse).clamp_length_max(42.);
            c.current = (c.current * 0.73 + d.flow).clamp_length_max(36.);
            c.wind = (c.wind * 0.55 + (c.impulse + d.draft) * 0.45).clamp_length_max(36.);
            c.charge = ((c.charge + d.charge) * 0.87).max(0.);
            c.conductor = (c.conductor - 0.12).max(0.);
            c.heat = (c.heat + d.heat + c.charge * 0.025).clamp(0., 6.);
            let wet = if a.bed.water {
                1.
            } else {
                c.saturation().max(a.moisture)
            };
            if a.material == Material::Snow {
                let melt = (1. - c.melted).min(c.heat * 0.05);
                c.melted += melt;
                c.water += melt;
                c.heat -= melt;
            }
            if c.heat > 0.4 + wet * 0.45 {
                let fuel = a.material.props().flammability * (1. - c.spent).max(0.);
                let burn = (fuel * 0.035).min(1. - c.spent);
                c.heat += burn * 2.;
                c.smoke += burn;
                c.spent += burn;
            }
            let steam = c.water.min(c.heat * 0.04);
            c.water -= steam;
            c.heat -= steam;
            c.height = a.bed.height + c.water + if a.bed.water { 0. } else { c.relief + c.rubble };
            if c.heat > 0.25 || steam > 0.001 {
                vapor(p, c.height, c.heat, steam);
            }
            c.heat *= 1. - (0.036 + wet * 0.07 + rain * 0.055) / a.material.thermal_capacity();
            let gas = (c.gas + d.gas).max(0.);
            let settle = gas * (0.006 + wet * 0.18 + rain * 0.11);
            c.dissolved = ((c.dissolved + d.chemical + settle) * 0.994).clamp(0., 64.);
            c.gas = ((gas - settle) * 0.98).min(16.);
            c.fallout = ((c.fallout + d.fallout) * 0.994).clamp(0., 16.);
            c.smoke = ((c.smoke + d.smoke) * 0.94).clamp(0., 8.);
        }
        self.cells.retain(|_, c| {
            if c.active() {
                return true;
            }
            if c.relief.abs() < 0.01 && c.rubble < 0.01 && c.spent < 0.01 && c.melted < 0.01 {
                return false;
            }
            c.wind = Vec2::ZERO;
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Vec2 = Vec2::splat(8.);
    const B: Vec2 = Vec2::new(24., 8.);
    fn site(material: Material, height: f32) -> Option<Site> {
        Some(Site {
            bed: Bed {
                height,
                water: material == Material::Water,
            },
            material,
            moisture: 0.,
        })
    }
    fn step(g: &mut Ground, m: Material, wall: bool) {
        g.advance(
            0.,
            Vec2::ZERO,
            |_| site(m, 0.),
            |p, _, q, _| !wall || (p.x < SPAN) == (q.x < SPAN),
            |_, _, _, _| {},
        );
    }
    #[test]
    fn wall_reflects_pressure_and_blocks_runoff_and_smoke() {
        let mut g = Ground::default();
        g.excavate(A, 9., 2., |_| Some(Material::Soil));
        g.wet(A, 6.);
        g.burn(A, 1.);
        let mut open = g.clone();
        step(&mut g, Material::Soil, true);
        step(&mut open, Material::Soil, false);
        assert!(g.sample(A).pressure > open.sample(A).pressure);
        assert!(g.sample(A).impulse.x < 0.);
        assert_eq!(g.sample(B), Cell::default());
        assert!(
            open.sample(B).water > 0. && open.sample(B).smoke > 0. && open.sample(B).impulse.x > 0.
        );
        assert_eq!(open.sample(B + Vec2::X * SPAN), Cell::default());
    }
    #[test]
    fn conduction_requires_a_continuous_path_and_heats_the_contact() {
        let solve = |water: bool, metal: bool, wall: bool| {
            let mut g = Ground::default();
            g.deposit(A, Deposit::Charge, 3.);
            if water {
                g.wet(A, 1.);
                g.wet(B, 1.);
            }
            if metal {
                g.conductor(A);
                g.conductor(B);
            }
            step(&mut g, Material::Concrete, wall);
            g.sample(B)
        };
        assert_eq!(solve(false, false, false).charge, 0.);
        assert_eq!(solve(true, false, true).charge, 0.);
        let wet = solve(true, false, false);
        assert!(wet.charge > 0. && wet.heat > 0.);
        assert!(solve(false, true, false).charge > wet.charge);
    }
    #[test]
    fn wet_precipitation_moves_downhill_and_cleanup_removes_residue() {
        let mut g = Ground::default();
        g.wet(A, 8.);
        g.deposit(A, Deposit::Gas, 3.);
        g.deposit(A, Deposit::Fallout, 2.);
        for _ in 0..3 {
            g.advance(
                0.,
                Vec2::ZERO,
                |p| site(Material::Concrete, if p.x < SPAN { 10. } else { 0. }),
                |p, _, q, _| p.y == q.y,
                |_, _, _, _| {},
            );
        }
        let b = g.sample(B);
        assert!(b.water > 0. && b.current.x > 0. && b.concentration() > 0. && b.fallout > 0.);
        assert!(b.traction().0 < 1. && b.traction().1 > 1.);
        assert!(g.iter().map(|(_, c)| c.dissolved + c.gas).sum::<f32>() <= 3.001);
        g.deposit(B, Deposit::Wash, 1.);
        let clean = g.sample(B);
        assert_eq!(clean.dissolved + clean.gas + clean.fallout, 0.);
        assert_eq!(clean.water, b.water);
    }
    #[test]
    fn snow_melts_once_and_a_crater_holds_rain_until_spent() {
        let mut g = Ground::default();
        g.excavate(A, 22., 1., |_| Some(Material::Soil));
        assert!(g.sample(A).relief < 0.);
        for _ in 0..20 {
            g.advance(
                1.,
                Vec2::ZERO,
                |_| site(Material::Concrete, 0.),
                |_, _, _, _| true,
                |_, _, _, _| {},
            );
        }
        assert!(g.sample(A).water > 0.);
        let stored = g.sample(A).water;
        assert_eq!(g.evaporate(A, 100.), stored);
        assert_eq!(g.evaporate(A, 100.), 0.);
        let mut snow = Ground::default();
        let mut steam = 0.;
        for _ in 0..32 {
            snow.burn(A, 1.);
            snow.advance(
                0.,
                Vec2::ZERO,
                |_| site(Material::Snow, 0.),
                |_, _, _, _| false,
                |_, _, _, s| steam += s,
            );
        }
        assert_eq!(snow.sample(A).melted, 1.);
        assert!(steam > 0. && steam <= 1.001);
    }
    #[test]
    fn hot_plume_pulls_in_air_and_carries_smoke_downwind() {
        let mut g = Ground::default();
        g.burn(A, 2.);
        g.advance(
            0.,
            Vec2::X * 10.,
            |_| site(Material::Turf, 0.),
            |_, _, _, _| true,
            |_, _, _, _| {},
        );
        assert!(g.sample(B).wind.x < 0.);
        assert!(g.sample(B).smoke > g.sample(A - Vec2::X * SPAN).smoke);
        assert!(g.sample(A).spent > 0.);
    }
    #[test]
    fn extreme_front_is_bounded_and_invalid_state_rejected() {
        let mut land = Landscape::default();
        for i in 0..LIMIT + 8 {
            land.ground.burn(A + Vec2::X * SPAN * i as f32, 1.);
        }
        step(&mut land.ground, Material::Stone, false);
        assert_eq!(land.ground.cells.len(), LIMIT);
        assert!(land.valid());
        land.ground.cells.get_mut(&key(A)).unwrap().heat = f32::NAN;
        assert!(!land.valid());
    }
}
