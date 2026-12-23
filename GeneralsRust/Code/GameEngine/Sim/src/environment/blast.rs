//! A local overlap field for simultaneous impacts. Air uses all three
//! coordinates. A surface projects its pulses onto its own horizontal sheet.
use super::{EnvironmentField, Receiver, SurfaceEffect, landscape::SPAN};
use crate::material::Material;
use glam::{IVec3, Vec2, Vec3};
use std::collections::HashMap;

const MASK_CENTER: i32 = (1.6 * super::landscape::MAX_CRATER_RADIUS / SPAN) as i32;
const MASK_SIDE: usize = (2 * MASK_CENTER + 1) as usize;
const _: () = assert!(MASK_SIDE <= u32::BITS as usize);

/// A completed contact in world coordinates. Decals and particles may be
/// coalesced or culled without changing the amount of work done on the floor.
#[derive(Clone, Debug)]
pub struct SurfaceImpact {
    pub tick: u32,
    pub position: Vec3,
    pub receiver: Receiver,
    radius: f32,
    pub energy: f32,
    // The excavation traversal samples at most ten cells to either side.
    // Remember rejected cells once, before destruction can remove their cover.
    cells: Option<Box<ContactCells>>,
}

#[derive(Clone, Debug, Default)]
struct ContactCells {
    blocked: [u32; MASK_SIDE],
    water: [u32; MASK_SIDE],
}

impl SurfaceImpact {
    pub fn new(position: Vec3, receiver: Receiver, radius: f32, energy: f32) -> Self {
        Self {
            tick: 0,
            position,
            receiver,
            radius: radius.clamp(6., super::landscape::MAX_CRATER_RADIUS),
            energy,
            cells: None,
        }
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    pub fn extra_bytes(&self) -> usize {
        self.cells.as_ref().map_or(0, |_| std::mem::size_of::<ContactCells>())
    }

    fn center(&self) -> Vec2 {
        Vec2::new(self.position.x, self.position.z)
    }

    fn cell(&self, point: Vec2) -> (usize, u32) {
        let delta = (point / SPAN).floor() - (self.center() / SPAN).floor();
        // Spray and char reach beyond the excavated rim. Follow the same
        // sheltered direction out to the last cell the solver sampled.
        let rim = 1.6 * self.radius / SPAN;
        let index = if delta.length_squared() < rim * rim {
            delta
        } else {
            // Allow for rounding to the nearest sampled grid point.
            delta.clamp_length_max((rim - std::f32::consts::FRAC_1_SQRT_2).max(0.)).round()
        }.as_ivec2();
        ((index.y + MASK_CENTER) as usize, 1 << (index.x + MASK_CENTER))
    }

    pub fn shield(&mut self, point: Vec2) {
        let (row, bit) = self.cell(point);
        self.cells.get_or_insert_with(Default::default).blocked[row] |= bit;
    }

    pub fn water(&mut self, point: Vec2) {
        let (row, bit) = self.cell(point);
        self.cells.get_or_insert_with(Default::default).water[row] |= bit;
    }

    fn reaches(&self, point: Vec2) -> bool {
        let Some(cells) = &self.cells else { return true };
        let (row, bit) = self.cell(point);
        cells.blocked[row] & bit == 0
    }

    fn wet(&self, point: Vec2) -> bool {
        let Some(cells) = &self.cells else { return false };
        // Unlike shielding, water does not extend past the sampled rim.
        let delta = (point / SPAN).floor() - (self.center() / SPAN).floor();
        let rim = 1.6 * self.radius / SPAN;
        if delta.length_squared() >= rim * rim {
            return false;
        }
        let index = delta.as_ivec2();
        cells.water[(index.y + MASK_CENTER) as usize] & (1 << (index.x + MASK_CENTER)) != 0
    }

    fn pulse(&self) -> Pulse {
        Pulse::on_floor(self.center(), self.receiver)
    }
}

impl EnvironmentField {
    /// Deposit only simultaneous contacts in one batch. Every channel uses
    /// the same exposure, including the fine relief between simulation cells.
    pub fn apply_impacts(&mut self, hits: &[SurfaceImpact], overlap: &mut Overlap) {
        if hits.is_empty() {
            return;
        }
        overlap.rebuild(hits.iter().map(SurfaceImpact::pulse));
        for hit in hits {
            let at = hit.center();
            let energy = hit.energy * coverage(overlap.neighbors(hit.pulse()));
            let reaches = |p| hit.reaches(p);
            self.deposit_with_water(hit.receiver, at, hit.radius * 1.25, SurfaceEffect::Blast(energy), reaches, |p| hit.wet(p));
            self.impulse_pressure_on(hit.receiver, at, hit.radius * 1.5, energy, reaches);
            if hit.receiver == Receiver::Terrain {
                let dry = |p| reaches(p) && !hit.wet(p);
                self.crater_exposed(at, hit.radius, energy, dry);
                if !hit.wet(at) && matches!(self.sample(at).material, Material::Turf | Material::Foliage) {
                    self.deposit(hit.receiver, at, hit.radius * 2.2, SurfaceEffect::Char(1.2 * energy), dry);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Pulse {
    layer: Option<Receiver>,
    point: Vec3,
    strength: f32,
}

impl Pulse {
    pub fn airborne(point: Vec3, strength: f32) -> Self {
        Self {
            layer: None,
            point,
            strength,
        }
    }

    pub fn on_floor(point: Vec2, layer: Receiver) -> Self {
        Self {
            layer: Some(layer),
            point: point.extend(0.),
            strength: 1.,
        }
    }

    // The normalized trilinear weights have unit self-overlap between
    // nodes as well as on them. Floor pulses use only four nodes.
    fn footprint(self) -> impl Iterator<Item = ((Option<Receiver>, IVec3), f32)> {
        let p = self.point / 18.;
        let base = p.floor();
        let high = p - base;
        let low = Vec3::ONE - high;
        let norm = (low * low + high * high).element_product().sqrt();
        let count = if self.layer.is_some() { 4 } else { 8 };
        (0..count).map(move |i| {
            let d = IVec3::new(i & 1, (i >> 1) & 1, i >> 2);
            let w = Vec3::select(d.cmpeq(IVec3::ZERO), low, high);
            (
                (self.layer, base.as_ivec3() + d),
                w.element_product() / norm,
            )
        })
    }
}

#[derive(Default)]
pub struct Overlap(HashMap<(Option<Receiver>, IVec3), f32>);

impl Overlap {
    /// One pass over sources, one query per impact. A lone pulse needs no grid.
    pub fn rebuild(&mut self, mut pulses: impl Iterator<Item = Pulse>) {
        self.0.clear();
        let (Some(a), Some(b)) = (pulses.next(), pulses.next()) else {
            return;
        };
        for pulse in [a, b].into_iter().chain(pulses) {
            for (node, weight) in pulse.footprint() {
                *self.0.entry(node).or_default() += weight * pulse.strength;
            }
        }
    }

    pub fn neighbors(&self, pulse: Pulse) -> f32 {
        if self.0.is_empty() {
            return 0.;
        }
        let total = pulse
            .footprint()
            .map(|(node, w)| w * self.0.get(&node).copied().unwrap_or_default())
            .sum::<f32>();
        let extra = total - pulse.strength;
        if extra < 0.00001 {
            0.
        } else {
            extra * pulse.strength
        }
    }
}

pub fn coverage(neighbors: f32) -> f32 {
    1. / (1. + 0.63 * neighbors)
}

#[test]
fn covered_ground_receives_neither_relief_nor_heat_nor_pressure() {
    let mut field = EnvironmentField::new(Vec2::ZERO, 160., 160.);
    field.set_materials(|_| Material::Soil);
    let at = Vec2::splat(72.);
    let shadow = at + Vec2::X * SPAN;
    let open = at - Vec2::X * SPAN;
    let mut hit = SurfaceImpact::new(Vec3::new(at.x, 0., at.y), Receiver::Terrain, 48., 1.);
    hit.shield(shadow);
    field.apply_impacts(&[hit], &mut Overlap::default());
    assert!(field.sample(open).heat > 0. && field.pressure_at(open) > 0.);
    assert!(field.relief().height_at(open) < 0.);
    assert_eq!(field.sample(shadow).heat, 0.);
    assert_eq!(field.pressure_at(shadow), 0.);
    assert_eq!(field.relief().height_at(shadow), 0.);
}

#[test]
fn submerged_sand_takes_pressure_and_wets_the_bank_without_excavating_a_bowl() {
    let mut field = EnvironmentField::new(Vec2::ZERO, 160., 160.);
    field.set_materials(|_| Material::Sand);
    let at = Vec2::splat(72.);
    let mut hit = SurfaceImpact::new(Vec3::new(at.x, 20., at.y), Receiver::Terrain, 16., 1.);
    hit.water(at);
    field.apply_impacts(&[hit], &mut Overlap::default());
    let surface = field.sample(at);
    assert!(surface.disturbance > 0. && field.pressure_at(at) > 0.);
    assert_eq!(surface.heat + surface.scorch, 0.);
    assert_eq!(field.relief().height_at(at), 0.);
    assert!(field.sample(at + Vec2::X * SPAN).wetness > 0.);
}

#[test]
fn blocked_rim_never_masks_the_source_or_an_adjacent_open_cell() {
    let at = Vec2::splat(-8.);
    for radius in [11., 16., 22., 44., 104., 135.] {
        let mut hit = SurfaceImpact::new(Vec3::new(at.x, 0., at.y), Receiver::Terrain, radius, 1.);
        let rim = (1.6 * hit.radius / SPAN).floor();
        hit.shield(at + Vec2::X * SPAN * rim);
        assert!(!hit.reaches(at + Vec2::X * SPAN * rim));
        assert!(hit.reaches(at));
        assert!(hit.reaches(at + Vec2::Y * SPAN * rim));
        assert!(hit.reaches(at - Vec2::X * SPAN * 50.));
    }
}

#[test]
fn density_is_local_to_each_floor_and_clears_between_batches() {
    let mut field = Overlap::default();
    let p = Vec2::new(43.25, 72.5);
    let a = Pulse::on_floor(p, Receiver::Terrain);
    let b = Pulse::on_floor(p, Receiver::Layer(2));
    let air = Pulse::airborne(p.extend(0.), 1.);
    let far = Pulse::on_floor(p + Vec2::X * 80., Receiver::Terrain);
    field.rebuild([a, b, air, far, a].into_iter());
    assert!((field.neighbors(a) - 1.).abs() < 1e-5);
    for other in [b, air, far] {
        assert_eq!(field.neighbors(other), 0.);
    }
    field.rebuild(std::iter::repeat_n(a, 512));
    assert!(field.0.len() <= 4);
    assert!((field.neighbors(a) - 511.).abs() < 0.01);
    field.rebuild(std::iter::once(a));
    assert_eq!(field.neighbors(a), 0.);
}
