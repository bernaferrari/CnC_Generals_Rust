//! Sparse horizontal transport on the logic clock. Y is up. The map supplies
//! the river level and substrate, cells hold only departures from that state.
//! Every edge reads the previous step, so newly arrived mass cannot travel
//! again in the same step. A closed edge reflects a pulse but passes no fluid.
use super::relief::{bowl_depth, crater_profile, yielding};
use super::transport::{Bed, Transport};
use crate::material::Material;
use glam::{Vec2, Vec3};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

mod contact;
mod fouling;
mod reaction;
mod wildfire;
pub use contact::{
    ASH_STANDS, Coating, Contact, IGNITION_HEAT, MAX_SINGE, SINGE_HEAT, ash_after, crumble, flash_foliage,
    heat_foliage, thermal_dose,
};
pub use fouling::{Claim, Decks, Film, Spread};
pub use reaction::Flash;

/// Angular speed at the point where crown loading breaks the root hinge.
pub const ROOT_FAILURE_SPEED: f32 = 0.28;

pub fn hinge_speed(load: f32) -> Option<f32> {
    (load >= 1.).then(|| (ROOT_FAILURE_SPEED * load.sqrt()).min(0.95))
}

/// A singe stains intact leaves. Combustion beyond this point consumes them.
pub fn foliage_loss(charred: f32) -> f32 {
    ((charred - MAX_SINGE) / (1. - MAX_SINGE)).clamp(0., 1.)
}

pub const SPAN: f32 = 16.;
pub const MAX_CRATER_RADIUS: f32 = 104.;
const LIMIT: usize = 2560;
/// Dose above which fallout harms whatever stands in it. The ground shows
/// its burning edge at exactly this dose.
pub const FALLOUT_HARMS: f32 = 0.1;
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
    pub ice: f32,
    pub fuel: f32,
    pub sediment: f32,
    pub compaction: f32,
    pub embers: f32,
    pub stale_air: f32,
    pub gust: Vec2,
    pub front: Vec2,
    pub surge: f32,
    /// Loose ground on its way downhill.
    pub slide: f32,
    /// Strength of the flame standing in this cell's grass.
    pub blaze: f32,
    /// Who answers for the taint in this cell.
    #[serde(default)]
    pub claim: Claim,
}
impl Cell {
    pub fn saturation(self) -> f32 {
        (self.water + self.damp).min(1.)
    }
    pub fn traction(self) -> (f32, f32) {
        let loose = (self.relief.abs() * 0.09).min(0.58);
        let wet = self.saturation();
        (
            (1. - loose
                - 0.23 * wet
                - 0.62 * self.ice.min(1.)
                - self.sediment.min(0.15)
                - self.fuel.min(0.25))
            .max(0.24),
            1. + loose + self.water.min(2.) * 0.34 + (self.rubble * 0.15).min(0.9),
        )
    }
    /// Craters and what fills them slow people down. A heap of rubble slows
    /// what rolls, so a fallen building closes a street to vehicles until one
    /// of them grinds a lane through it. A man climbs over.
    pub fn crossing_cost(self, foot: bool) -> u16 {
        let harm = (self.heat - 0.38).max(0.) * 2.
            + self.gas
            + self.concentration()
            + self.fallout
            + self.pressure
            + self.charge * if foot { 0.12 } else { 0.55 };
        let heap = if foot { 0. } else { (self.rubble - 0.6).max(0.) * 0.4 };
        let drag =
            self.water * 0.38 + self.ice * 0.25 + self.relief.abs() * 0.06 + heap;
        let exposure = harm * if foot { 1.5 } else { 1. };
        ((exposure + drag - 0.1).max(0.) * 45.).min(300.) as u16
    }
    pub fn cover(self) -> f32 {
        -self.relief.min(0.)
    }
    pub fn concentration(self) -> f32 {
        self.dissolved / (0.5 + self.water)
    }
    fn values(self) -> [f32; 35] {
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
            self.ice,
            self.fuel,
            self.sediment,
            self.compaction,
            self.embers,
            self.stale_air,
            self.gust.x,
            self.gust.y,
            self.front.x,
            self.front.y,
            self.surge,
            self.slide,
            self.blaze,
        ]
    }
    pub fn carries_material(self) -> bool {
        self.active() || self.rubble > 0.01
    }
    fn needs_step(&self, rain: f32) -> bool {
        self.active() || (rain > 0. && self.relief < 0.)
    }
    fn active(&self) -> bool {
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
            + self.embers
            + self.stale_air
            + self.fuel
            + self.ice
            + self.sediment
            + self.surge
            + self.slide
            + self.blaze
            > 0.001
            || self.current.length_squared()
                + self.impulse.length_squared()
                + self.gust.length_squared()
                > 0.01
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub bed: Bed,
    pub material: Material,
    pub moisture: f32,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Landscape {
    pub ground: Ground,
    pub transport: Transport,
    pub carried: BTreeMap<u32, Coating>,
    /// Dust and poison on bridges.
    #[serde(default)]
    pub decks: Decks,
    /// Fallout and poison still on their way out from where they came down.
    #[serde(default)]
    pub spreads: Vec<Spread>,
}
impl Landscape {
    pub fn is_empty(&self) -> bool {
        self.ground.is_empty() && self.transport.patches().is_empty() && self.carried.is_empty()
            && self.decks.is_empty() && self.spreads.is_empty()
    }
    pub fn valid(&self) -> bool {
        self.transport.valid()
            && self.decks.valid()
            && self.spreads.len() <= Spread::LIMIT
            && self.spreads.iter().all(Spread::valid)
            && self.carried.values().all(Coating::valid)
            && self.ground.cells.len() <= LIMIT
            && self.ground.flashes.len() <= LIMIT
            && self.ground.flashes.iter().all(Flash::valid)
            && self.ground.cells.iter().all(|(&(x, z), c)| {
                x.unsigned_abs() <= 1_000_000
                    && z.unsigned_abs() <= 1_000_000
                    && c.values().iter().all(|n| n.is_finite() && n.abs() <= 1e6)
                    && c.values()[1..8].iter().all(|n| *n >= 0. && *n <= 128.)
                    && (-5. ..=2.).contains(&c.relief)
                    && (0. ..=12.).contains(&c.rubble)
                    && (0. ..=1.).contains(&c.melted)
                    && [c.stale_air, c.conductor, c.spent, c.compaction]
                        .iter()
                        .all(|v| (0. ..=1.).contains(v))
                    && [
                        c.ice, c.sediment, c.embers, c.fuel, c.surge, c.smoke, c.pressure,
                        c.fallout, c.slide, c.blaze,
                    ]
                    .iter()
                    .all(|v| (0. ..=128.).contains(v))
            })
    }
    pub fn fingerprint(&self, mut put: impl FnMut(u32)) {
        self.transport.fingerprint(&mut put);
        put(self.carried.len() as u32);
        for (&id, c) in &self.carried {
            put(id);
            for v in c.values() {
                put(v.to_bits())
            }
            c.claim.bits().into_iter().for_each(&mut put);
        }
        self.decks.fingerprint(&mut put);
        self.spreads.iter().for_each(|s| s.fingerprint(&mut put));
        put(self.ground.flashes.len() as u32);
        for f in &self.ground.flashes {
            for v in [f.at.x, f.at.y, f.at.z, f.energy] {
                put(v.to_bits());
            }
        }
        put(self.ground.cells.len() as u32);
        for (&(x, z), c) in &self.ground.cells {
            put(x as u32);
            put(z as u32);
            for n in c.values() {
                put(n.to_bits());
            }
            c.claim.bits().into_iter().for_each(&mut put);
        }
    }
}

// Derived, single-consumer terrain changes. A restored world, observer
// switch or overflow asks for a complete observation. Never serialized.
#[derive(Debug, Default)]
struct GroundChanges {
    observer: std::sync::Weak<()>,
    cells: Vec<Key>,
}

impl Clone for GroundChanges {
    fn clone(&self) -> Self { Self::default() }
}

impl PartialEq for GroundChanges {
    fn eq(&self, _: &Self) -> bool { true }
}

impl GroundChanges {
    fn mark(&mut self, k: Key) {
        if self.cells.len() <= LIMIT && self.cells.last() != Some(&k) {
            self.cells.push(k);
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ground {
    #[serde(skip)]
    changes: GroundChanges,
    cells: BTreeMap<Key, Cell>,
    /// Vapour that went off in the last step, until bodies have felt it.
    #[serde(default)]
    flashes: Vec<Flash>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Delta {
    resident: bool,
    dirty: bool,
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
    front: Vec2,
    embers: f32,
    fuel: f32,
    ventilation: f32,
    sediment: f32,
    surge: f32,
    slide: f32,
    shove: Vec2,
    /// Falling flame from a neighbour whose vapour just went off.
    lick: f32,
    /// Best flame offered by burning grass next door.
    reach: f32,
    /// Author of the largest load of taint to arrive, and that load.
    claim: (Claim, f32),
}

/// Fire bound to a body. Axis points from the fuel's root to its center
/// in Y-up coordinates. A point source carries a zero axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttachedFire {
    pub at: glam::Vec3,
    pub axis: glam::Vec3,
    pub radius: f32,
    pub intensity: f32,
}

/// Reused per-world work planes. An 8x8 tile stores indices into the packed
/// active cells and their one-cell halo. The hash table is lookup-only during
/// traversal. Neither thread timing nor hash order can decide who gets mass.
#[derive(Default, Debug)]
pub struct SurfaceWork {
    /// Presentation of the last heat exchange. The tree owns the fuel and heat.
    pub burning_crowns: Vec<(usize, AttachedFire)>,
    tiles: FxHashMap<Key, [u16; 64]>,
    sites: Vec<Option<Site>>,
    previous: Vec<Cell>,
    changes: Vec<Delta>,
    edges: Vec<u8>,
    dirty: Vec<(Key, usize)>,
}
impl SurfaceWork {
    fn reset(&mut self) {
        self.tiles.clear();
        self.sites.clear();
        self.previous.clear();
        self.changes.clear();
        self.edges.clear();
        self.dirty.clear();
    }
    fn index(
        &mut self,
        k: Key,
        cells: &BTreeMap<Key, Cell>,
        probe: &mut impl FnMut(Vec2) -> Option<Site>,
    ) -> usize {
        let tile = self
            .tiles
            .entry((k.0 >> 3, k.1 >> 3))
            .or_insert_with(|| [0; 64]);
        let slot = &mut tile[((k.1 & 7) * 8 + (k.0 & 7)) as usize];
        if *slot != 0 {
            return *slot as usize - 1;
        }
        let id = self.sites.len();
        // At most five samples per resident cell.
        const _: () = assert!(5 * LIMIT < u16::MAX as usize);
        *slot = (id + 1) as u16;
        self.sites.push(probe(center(k)));
        let resident = cells.get(&k);
        self.previous.push(resident.copied().unwrap_or_default());
        self.edges.push(0);
        self.changes.push(Delta {
            resident: resident.is_some(),
            ..Default::default()
        });
        id
    }
    fn mark(&mut self, k: Key, id: usize) {
        if self.changes[id].dirty {
            return;
        }
        self.changes[id].dirty = true;
        self.dirty.push((k, id));
    }
    fn clear(&mut self, a: usize, b: usize, side: usize, probe: impl FnOnce() -> bool) -> bool {
        let mask = 1 << side;
        if self.edges[a] & mask == 0 {
            let open = probe();
            self.edges[a] |= mask | if open { mask << 4 } else { 0 };
            let reverse = 1 << ((side + 2) % 4);
            self.edges[b] |= reverse | if open { reverse << 4 } else { 0 };
        }
        self.edges[a] & (mask << 4) != 0
    }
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
    Fuel,
    Embers,
}

impl Ground {
    /// Return false when this observer needs to rebuild. Duplicate writes
    /// are delivered once, in spatial order, with the final cell value.
    pub fn changes_since_observation(
        &mut self,
        observer: &std::sync::Arc<()>,
        mut visit: impl FnMut(Vec2, Cell),
    ) -> bool {
        let changes = &mut self.changes;
        let incremental = changes.observer.as_ptr() == std::sync::Arc::as_ptr(observer)
            && changes.cells.len() <= (self.cells.len() / 3).max(8);
        if incremental {
            changes.cells.sort_unstable();
            changes.cells.dedup();
            for k in changes.cells.drain(..) {
                visit(center(k), self.cells.get(&k).copied().unwrap_or_default());
            }
        } else {
            changes.observer = std::sync::Arc::downgrade(observer);
            changes.cells.clear();
        }
        incremental
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }
    /// Dry tracks, rubble and ash live in the sparse field but require no
    /// terrain queries, wake collection or transport until disturbed.
    pub fn needs_step(&self, rain: f32) -> bool {
        self.cells.values().any(|cell| cell.needs_step(rain))
    }
    pub fn sample(&self, p: Vec2) -> Cell {
        self.cells.get(&key(p)).copied().unwrap_or_default()
    }
    pub fn iter(&self) -> impl Iterator<Item = (Vec2, Cell)> + '_ {
        self.cells.iter().map(|(&k, &v)| (center(k), v))
    }
    /// Stagger takeoff by cell. Deduct from the local ember reserve only
    /// when transport accepts the load. Never spawn from a cold landing.
    pub fn loft_embers(&mut self, transport: &mut Transport, frame: u32, wind: Vec2) {
        if !frame.is_multiple_of(6) {
            return;
        }
        let mut launches = 0;
        for (&k, c) in &mut self.cells {
            if c.heat < 0.5
                || c.embers < 0.045
                || c.saturation() > 0.25
                || (k.0 as u32 ^ (k.1 as u32).rotate_left(1) ^ (frame / 6)) & 7 != 0
            {
                continue;
            }
            let p = center(k);
            let at = glam::Vec3::new(p.x, c.height + 0.5, p.y);
            let amount = c.embers.min(0.16);
            if transport.loft(at, wind + c.wind + c.gust, amount) {
                c.embers -= amount;
                launches += 1;
                if launches == 8 {
                    break;
                }
            }
        }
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
            self.changes.mark(old);
            self.cells.remove(&old);
        }
        self.changes.mark(k);
        Some(self.cells.entry(k).or_default())
    }
    pub fn level(&self, p: Vec2, bed: Bed) -> Bed {
        self.sample(p).level(bed)
    }
}
impl Cell {
    fn level(self, bed: Bed) -> Bed {
        let c = self;
        let base = if bed.water {
            bed.height
        } else {
            bed.height + c.relief + c.rubble
        };
        Bed {
            height: base + c.water + c.ice,
            water: bed.water || c.water > 0.32,
        }
    }
}
impl Ground {
    /// A liquid impact mixes directly into exposed water. Only the dry
    /// fraction starts airborne and can drift before settling. Flood films
    /// and static rivers share the same dissolved mass and current.
    pub fn deposit_at_surface(&mut self, p: Vec2, bed: Bed, what: Deposit, amount: f32) {
        if !matches!(what, Deposit::Gas) {
            return self.deposit(p, what, amount);
        }
        if !amount.is_finite() || amount <= 0. {
            return;
        }
        let Some(c) = self.touch(p) else { return };
        let wet = if bed.water { 1. } else { c.saturation() };
        let dissolved = amount * wet;
        c.dissolved = (c.dissolved + dissolved).min(64.);
        c.gas = (c.gas + (amount - dissolved)).min(4.);
        c.height = c.level(bed).height;
        if bed.water {
            c.material = Material::Water;
        }
    }

    pub fn deposit(&mut self, p: Vec2, what: Deposit, amount: f32) {
        if !amount.is_finite() || amount <= 0. {
            return;
        }
        if matches!(what, Deposit::Wash) && !self.cells.contains_key(&key(p)) {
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
            Deposit::Fuel => (&mut c.fuel, 4.),
            Deposit::Embers => (&mut c.embers, 4.),
            Deposit::Smoke => (&mut c.smoke, 3.),
            Deposit::Wash => {
                c.gas = 0.;
                c.dissolved = 0.;
                c.fallout = 0.;
                c.claim = Claim::default();
                return;
            }
        };
        *v = (*v + amount).min(limit);
    }
    /// Resting rubble sleeps. Set its absolute top on contact, even if the
    /// cell never needs another water or heat step.
    pub fn land_debris(&mut self, p: Vec2, bed: Bed, material: Material, amount: f32) {
        if bed.water || !bed.height.is_finite() || !amount.is_finite() || amount <= 0. {
            return;
        }
        let Some(c) = self.touch(p) else { return };
        // Leaf litter replenishes the burnable surface without building a wall.
        if material == Material::Foliage {
            c.spent = (c.spent - amount * 0.2).max(0.);
            return;
        }
        let rise = amount.min(12. - c.rubble);
        c.rubble += rise;
        c.height = c.level(bed).height;
        if material == Material::Metal {
            c.conductor = 1.;
        }
        let dust = rise * material.props().dust_yield * (1. - c.saturation());
        c.smoke = (c.smoke + dust * 0.14).min(3.);
    }

    /// Cooled droplets wash airborne material onto the receiving patch.
    /// Wetting and latent cooling spend the same volume, so the next fire
    /// cannot re-evaporate more water than the cloud had left.
    pub fn settle(&mut self, p: Vec2, height: f32, amount: f32) {
        if !amount.is_finite() || !height.is_finite() || amount <= 0. {
            return;
        }
        let Some(c) = self.touch(p) else { return };
        let water = amount.min((64. - c.water).max(0.));
        c.water += water;
        c.height = height + c.water + c.relief + c.rubble;
        let wash = (water * 2.).min(1.);
        let toxin = c.gas * wash;
        c.gas -= toxin;
        c.dissolved += toxin;
        c.smoke *= 1. - wash;
        c.embers *= 1. - wash;
    }
    pub fn wet(&mut self, p: Vec2, a: f32) {
        self.deposit(p, Deposit::Water, a)
    }
    /// Transfer only when an air parcel was admitted above this surface.
    pub fn loft_smoke(&mut self, p: Vec2) -> f32 {
        let Some(c) = self.cells.get_mut(&key(p)) else {
            return 0.;
        };
        let lift = (c.heat * 0.24 + c.gust.length() * 0.025).min(0.5);
        let amount = c.smoke * lift;
        c.smoke -= amount;
        amount
    }

    pub fn burn(&mut self, p: Vec2, a: f32) {
        self.deposit(p, Deposit::Heat, a);
        self.deposit(p, Deposit::Smoke, 0.45 * a);
    }
    /// Project a short water entry into the same travelling pressure and
    /// suspended sediment as a blast. The normal sets the direction of spray.
    pub fn splash(&mut self, p: Vec2, velocity: Vec2, energy: f32) {
        if !energy.is_finite() || !velocity.is_finite() || energy < 0.025 {
            return;
        }
        self.wave(p, velocity);
        if let Some(c) = self.cells.get_mut(&key(p)) {
            let kick = energy.min(1.);
            c.surge = (c.surge + kick * 0.5).min(2.);
            c.pressure = (c.pressure + kick).min(4.);
            c.front = (c.front + velocity.normalize_or_zero() * kick).clamp_length_max(c.pressure);
        }
    }

    pub fn wave(&mut self, p: Vec2, velocity: Vec2) {
        if velocity.is_finite()
            && let Some(c) = self.touch(p)
        {
            c.current = (c.current + velocity).clamp_length_max(36.);
            c.sediment = (c.sediment + velocity.length().min(5.) * 0.018).min(4.);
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
        let r = radius.clamp(6., MAX_CRATER_RADIUS);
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
                c.front =
                    (c.front + offset.normalize_or_zero() * power).clamp_length_max(c.pressure);
                if material == Material::Water && power > 0. {
                    c.surge = (c.surge + power * 0.65).min(3.);
                }
                c.impulse =
                    (c.impulse + offset.normalize_or_zero() * power * 14.).clamp_length_max(45.);
                c.rubble = (c.rubble - 2. * power).max(0.);
                if power > 0. {
                    // A blast lifts dry fines, while saturated soil ejects
                    // silt into the runoff. Both respond to local compaction.
                    let disturbed = power * material.props().dust_yield * (1. - c.compaction);
                    let wet = if material == Material::Water {
                        1.
                    } else {
                        c.saturation()
                    };
                    c.smoke = (c.smoke + 0.48 * disturbed * (1. - wet)).min(8.);
                    c.sediment = (c.sediment + 0.12 * disturbed * wet).min(4.);
                    if c.ice > 0. {
                        let fracture = c.ice.min(0.65 * power);
                        c.ice -= fracture;
                        c.water += fracture;
                    }
                    c.heat = (c.heat + power * 0.34).min(3.);
                    // A big fireball lights the grass around its crater. An
                    // ordinary shell only scorches it.
                    if material == Material::Turf {
                        c.heat = (c.heat + 0.65 * (energy - 0.8).clamp(0., 1.) * (1. - t)).min(3.);
                    }
                }
            }
        }
    }
    /// Consume a real flood film before drawing on static river water.
    pub fn evaporate(&mut self, p: Vec2, energy: f32) -> f32 {
        let Some(c) = self.cells.get_mut(&key(p)) else {
            return 0.;
        };
        self.changes.mark(key(p));
        let amount = c.water.min(energy.max(0.) * 0.65);
        c.height -= amount;
        c.water -= amount;
        amount
    }
    #[cfg(test)]
    fn advance(
        &mut self,
        rain: f32,
        wind: Vec2,
        probe: impl FnMut(Vec2) -> Option<Site>,
        open: impl FnMut(Vec2, f32, Vec2, f32) -> bool,
        vapor: impl FnMut(Vec2, f32, f32, f32),
    ) {
        self.step(
            &mut SurfaceWork::default(),
            rain,
            wind,
            false,
            probe,
            open,
            vapor,
        )
    }
    /// One 100 ms step. `probe` also bounds the simulation to the actual map.
    pub fn step(
        &mut self,
        work: &mut SurfaceWork,
        rain: f32,
        wind: Vec2,
        freezing: bool,
        mut probe: impl FnMut(Vec2) -> Option<Site>,
        mut open: impl FnMut(Vec2, f32, Vec2, f32) -> bool,
        mut vapor: impl FnMut(Vec2, f32, f32, f32),
    ) {
        if self.cells.is_empty() {
            return;
        }
        work.reset();
        let mut available = LIMIT.saturating_sub(self.cells.len());
        let rain = rain.clamp(0., 1.);
        for (&k, &c) in &self.cells {
            if !c.needs_step(rain) {
                continue;
            }
            let i = work.index(k, &self.cells, &mut probe);
            let Some(a) = work.sites[i] else {
                work.mark(k, i);
                continue;
            };
            let p = center(k);
            let h = c.level(a.bed).height;
            let wet = if a.bed.water {
                1.
            } else {
                c.saturation().max(a.moisture)
            };
            let conduct = c.conductor.max(a.material.conductance(wet));
            let mut out = Delta::default();
            // An isolated damp stain only needs local absorption and drying.
            if c.water
                + c.heat
                + c.pressure
                + c.gas
                + c.smoke
                + c.dissolved
                + c.fallout
                + c.charge
                + c.embers
                + c.fuel
                + c.surge
                + c.slide
                < 0.002
            {
                work.mark(k, i);
                continue;
            }
            let mut shelter = Vec2::ZERO;
            let mut inflow = Vec2::ZERO;
            let heading = c.front.normalize_or_zero();
            // A pressure front keeps its normal. At a wall the blocked share
            // turns back along the same edge. Opposing fronts cancel momentum.
            let bias = heading.abs().element_sum();
            let mut seaward = 0.;
            let mut downhill = (0., 0, Vec2::ZERO, (0, 0));
            let flash = c.flashes();
            for (side, (dx, dz)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].into_iter().enumerate() {
                let next = (k.0 + dx, k.1 + dz);
                let q = center(next);
                let dir = (q - p) / SPAN;
                let j = work.index(next, &self.cells, &mut probe);
                let Some(b) = work.sites[j] else { continue };
                let n = work.previous[j];
                let nh = n.level(b.bed).height;
                let clear = work.clear(i, j, side, || open(p, h, q, nh));
                let pass = if clear {
                    (1. - n.rubble / 9.).clamp(0., 1.)
                } else {
                    0.
                };
                if pass == 0. {
                    shelter += dir.abs() * 0.5;
                }
                if pass > 0.2 && h - nh > downhill.0 {
                    downhill = (h - nh, j, dir, next);
                }
                // One step of the front per cell, and only where there is
                // more vapour for it to eat.
                if flash && pass > 0. && n.vapour() {
                    work.mark(next, j);
                    work.changes[j].lick += 0.12 * pass;
                }
                let along = heading.dot(dir).max(0.);
                let pulse = c.pressure * (0.16 + 0.84 * along) / (0.64 + 0.84 * bias);
                out.front -= dir * pulse * (1. - pass);
                out.ventilation += pass * 0.25;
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
                let breeze = wind + c.wind + c.gust;
                let up = (breeze.dot(dir) * 0.002 + (nh - h) * 0.005).clamp(-0.014, 0.032);
                let (reach, kindle) = c.spreads(&n, b, breeze.dot(dir), nh - h);
                if reach > 0. && pass > 0.2 && (work.changes[j].dirty || work.changes[j].resident || available > 0) {
                    if !work.changes[j].dirty && !work.changes[j].resident {
                        available -= 1;
                    }
                    work.mark(next, j);
                    let d = &mut work.changes[j];
                    d.reach = d.reach.max(reach);
                    d.heat += kindle * pass;
                }
                let heat = (c.heat - n.heat).max(0.) * (0.028 + 0.062 * contact + up) * pass;
                let flow = (((h - nh) * 0.20 + c.current.dot(dir) * 0.018).max(0.) * pass)
                    .min(c.water * 0.245);
                let drift = (breeze + c.impulse).dot(dir).max(0.);
                let wash = if a.bed.water && !b.bed.water && nh < h + c.surge * 2. {
                    c.surge * 0.22 * pass
                } else {
                    0.
                };
                seaward += wash;
                let ember = c.embers * (0.014 + drift * 0.008).min(0.22) * pass;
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
                let carried = (carried + wash * 0.1).min(0.245);
                let chemical = c.dissolved * carried;
                let fuel = c.fuel * carried;
                let sediment = c.sediment * carried;
                let fallout = c.fallout * (0.08 * aerosol + 0.65 * carried);
                inflow += dir * ((n.heat - c.heat) * 4. * pass);
                if charge
                    + heat
                    + flow
                    + gas
                    + smoke
                    + chemical
                    + fallout
                    + incoming
                    + fuel
                    + sediment
                    + wash
                    + ember
                    < 0.0006
                {
                    continue;
                }
                if !work.changes[j].dirty && !work.changes[j].resident {
                    if available == 0 {
                        continue;
                    }
                    available -= 1;
                }
                work.mark(next, j);
                let d = &mut work.changes[j];
                d.front += dir * incoming;
                d.embers += ember;
                out.embers -= ember;
                d.fuel += fuel;
                out.fuel -= fuel;
                d.sediment += sediment;
                out.sediment -= sediment;
                d.water += wash;
                d.flow += dir * wash * 8.;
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
                let load = gas + chemical + fallout;
                if load > d.claim.1 {
                    d.claim = (c.claim, load);
                }
                d.pressure += incoming;
                d.impulse += dir * incoming * 14.;
            }
            let (moved, shove) = c.slides(a.material, wet, downhill.0);
            if moved > 0. {
                let (_, j, dir, next) = downhill;
                let room = work.changes[j].dirty || work.changes[j].resident || available > 0;
                if room {
                    if !work.changes[j].dirty && !work.changes[j].resident {
                        available -= 1;
                    }
                    work.mark(next, j);
                    let d = &mut work.changes[j];
                    d.slide += moved;
                    d.shove += dir * shove;
                    out.slide -= moved;
                }
            }
            work.mark(k, i);
            let d = &mut work.changes[i];
            d.slide += out.slide;
            d.front += out.front;
            d.surge -= seaward;
            d.ventilation = out.ventilation;
            d.embers += out.embers;
            d.sediment += out.sediment;
            d.fuel += out.fuel;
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
        self.flashes.clear();
        for &(k, i) in &work.dirty {
            self.changes.mark(k);
            let d = work.changes[i];
            let Some(a) = work.sites[i] else {
                self.cells.remove(&k);
                continue;
            };
            let p = center(k);
            let c = self.cells.entry(k).or_default();
            c.material = a.material;
            c.water = (c.water + d.water).clamp(0., 128.);
            let absorb = c.water.min(
                a.material.props().porosity
                    * (1. - 0.85 * c.compaction)
                    * 0.027
                    * (1. - c.damp).max(0.),
            );
            c.damp = (c.damp + absorb).min(1.) * 0.994;
            c.water -= absorb;
            // Once soil is packed rain collects above it. Saturated ruts
            // yield a little of their grip back to mud.
            if rain > 0. && c.compaction > 0. {
                c.compaction *= 1. - rain * c.saturation() * 0.0015;
            }
            let pooled = rain * (-c.relief).max(0.) * (0.008 + 0.012 * c.compaction);
            c.water += (pooled.min((-c.relief - c.water).max(0.)) - 0.001).max(-c.water);
            c.pressure = (d.pressure * 0.79).min(4.);
            c.front = (d.front * 0.79).clamp_length_max(c.pressure);
            c.surge = (c.surge + d.surge).max(0.) * 0.62;
            c.gust *= 0.48;
            c.sediment = ((c.sediment + d.sediment) * 0.98).clamp(0., 4.);
            c.fuel = ((c.fuel + d.fuel) * 0.997).clamp(0., 6.);
            c.embers = ((c.embers + d.embers) * 0.965).clamp(0., 6.);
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
            // Ice is stored mass. Only shallow, almost still films freeze.
            if freezing
                && c.heat < 0.04
                && c.current.length_squared() < 0.64
                && c.water + c.ice < 2.
            {
                let freeze = c.water.min(0.026);
                c.water -= freeze;
                c.ice += freeze;
            } else if c.ice > 0. {
                let thaw = c
                    .ice
                    .min(c.heat * 0.075 + if freezing { 0. } else { 0.042 });
                c.ice -= thaw;
                c.water += thaw;
                c.heat = (c.heat - thaw).max(0.);
            }
            c.embers *= (1. - wet * 0.38 - rain * 0.14).max(0.);
            let ventilation = (d.ventilation * 0.8 + (wind + c.gust).length() * 0.035).min(1.);
            c.stale_air *= 1. - (0.012 + ventilation * 0.28);
            let oxygen = 1. - c.stale_air;
            // A hot speck can kindle dry, unspent fine fuel before the whole
            // cell gets hot. Charge the ignition to the local fuel reserve.
            if c.heat < 0.4
                && c.embers > 0.028
                && wet < 0.2
                && rain < 0.15
                && a.material.props().flammability * (1. - c.spent) > 0.18
                && oxygen > 0.7
            {
                c.heat += 0.54 * oxygen;
                c.embers -= 0.028;
            }
            let rekindle = (c.embers * 0.20).min(0.09) * oxygen;
            c.heat += rekindle;
            c.embers -= rekindle;
            if c.heat > 0.4 + wet * 0.45 || (c.fuel > 0. && c.heat > 0.32) {
                let plant = a.material.props().flammability * (1. - c.spent).max(0.);
                let burn = (plant * 0.035 * (1. - wet) * oxygen).min(1. - c.spent);
                let oil = c.fuel.min(0.032 * oxygen);
                c.fuel -= oil;
                c.heat += burn * 2. + oil * 4.;
                c.smoke += (burn + oil) * (1. + c.stale_air);
                c.embers += burn * 0.55 + oil * 0.25;
                c.stale_air = (c.stale_air + (burn + oil) * 2.).min(1.);
                c.spent += burn;
            }
            c.smoulder(a, d.reach, rain);
            if let Some(energy) = c.flash() {
                let height = c.level(a.bed).height;
                self.flashes.push(Flash { at: glam::Vec3::new(p.x, height, p.y), energy });
            } else {
                // Lit now, burns next step, so each cell can light the next.
                c.embers += d.lick;
            }
            c.settle_slide(a.material, d.slide, d.shove);
            let steam = c.water.min(c.heat * 0.04);
            c.water -= steam;
            c.heat -= steam;
            c.height = c.level(a.bed).height;
            if c.heat > 0.25 || steam > 0.001 {
                // Green stalks boil off their sap as they burn.
                vapor(p, c.height, c.heat, steam + 0.07 * c.blaze);
            }
            c.heat *= 1. - (0.036 + wet * 0.07 + rain * 0.055) / a.material.thermal_capacity();
            let gas = (c.gas + d.gas).max(0.);
            let settle = gas * (0.006 + wet * 0.18 + rain * 0.11);
            c.dissolved = ((c.dissolved + d.chemical + settle) * 0.994).clamp(0., 64.);
            c.gas = ((gas - settle) * 0.98).min(16.);
            c.fallout = ((c.fallout + d.fallout) * 0.994).clamp(0., 16.);
            c.claim = if c.foul() > 0.001 { c.claim.or(d.claim.0) } else { Claim::default() };
            let smolder = rekindle * c.spent * (1. - wet);
            c.smoke = ((c.smoke + d.smoke + smolder) * 0.94).clamp(0., 8.);
        }
        self.cells.retain(|&k, c| {
            if c.active() {
                return true;
            }
            if c.relief.abs() < 0.01
                && c.rubble < 0.01
                && c.spent < 0.01
                && c.melted < 0.01
                && c.compaction < 0.01
            {
                self.changes.mark(k);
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
    fn wet_impact_mixes_once_and_current_carries_it_only_through_open_water() {
        let river = Bed { height: 0., water: true };
        let dry = Bed { height: 0., water: false };
        let mut film = Ground::default();
        film.deposit(A, Deposit::Water, 0.25);
        film.deposit_at_surface(A, dry, Deposit::Gas, 2.);
        assert_eq!(film.sample(A).dissolved, 0.5);
        assert_eq!(film.sample(A).gas, 1.5);
        for wall in [false, true] {
            let mut ground = Ground::default();
            ground.deposit_at_surface(A, river, Deposit::Gas, 1.);
            ground.wave(A, Vec2::X * 20.);
            step(&mut ground, Material::Water, wall);
            let downstream = ground.sample(B).dissolved;
            let upstream = ground.sample(A - Vec2::X * SPAN).dissolved;
            if wall {
                assert_eq!(downstream, 0.);
            } else {
                assert!(downstream > 5. * upstream && upstream > 0.);
            }
            let total: f32 = ground.iter().map(|(_, c)| c.dissolved + c.gas).sum();
            assert!((total - 0.994).abs() < 0.0001, "one decay step: {total}");
        }
    }

    #[test]
    fn wind_carries_a_finite_ember_across_a_road_but_not_through_a_wall() {
        let ignite = |wall: bool, rain: f32, material: Material, wet: bool| {
            let mut ground = Ground::default();
            let mut t = Transport::default();
            let wind = Vec2::X * 12.;
            ground.burn(A, 1.);
            ground.deposit(A, Deposit::Embers, 0.12);
            ground.loft_embers(&mut t, 0, wind);
            assert_eq!(t.patches().len(), 1);
            assert_eq!(ground.sample(A).embers, 0.);
            let target = A + Vec2::X * SPAN * 2.;
            if wet {
                ground.wet(target, 2.);
            }
            for _ in 0..32 {
                t.advance(
                    0.1,
                    &mut ground,
                    rain,
                    wind,
                    |_| Bed {
                        height: 0.,
                        water: material == Material::Water,
                    },
                    |_, end| !wall || end.x < SPAN,
                    |_| 0.,
                );
            }
            assert!(t.patches().is_empty());
            assert_eq!(ground.sample(B).embers, 0., "crossed the road in flight");
            ground.advance(
                rain,
                wind,
                |p| {
                    site(
                        if p.x < 32. {
                            Material::Concrete
                        } else {
                            material
                        },
                        0.,
                    )
                },
                |_, _, _, _| true,
                |_, _, _, _| {},
            );
            ground.sample(target).spent
        };
        assert!(ignite(false, 0., Material::Turf, false) > 0.);
        assert_eq!(ignite(true, 0., Material::Turf, false), 0.);
        assert_eq!(ignite(false, 1., Material::Turf, false), 0.);
        assert_eq!(ignite(false, 0., Material::Turf, true), 0.);
        assert_eq!(ignite(false, 0., Material::Concrete, false), 0.);
        assert_eq!(ignite(false, 0., Material::Water, false), 0.);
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
    fn a_wet_blast_throws_silt_and_breaks_ice_while_dry_dust_screens() {
        let mut dry = Ground::default();
        let mut wet = Ground::default();
        wet.wet(A, 1.);
        wet.touch(A).unwrap().ice = 0.32;
        for ground in [&mut dry, &mut wet] {
            ground.excavate(A, 24., 1., |_| Some(Material::Sand));
        }
        assert!(dry.sample(A).smoke > wet.sample(A).smoke);
        assert!(wet.sample(A).sediment > 0.);
        assert_eq!(wet.sample(A).ice, 0.);
        assert!((wet.sample(A).water - 1.32).abs() < 1e-5);
        dry.deposit(A, Deposit::Gas, 1.);
        let before = dry.sample(A);
        dry.settle(A, 3., 0.25);
        let after = dry.sample(A);
        assert!(after.smoke < before.smoke && after.gas < before.gas);
        assert_eq!(after.gas + after.dissolved, 1.);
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
