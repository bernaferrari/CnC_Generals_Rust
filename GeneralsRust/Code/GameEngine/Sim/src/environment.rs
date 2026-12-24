//! Shared, persistent environment memory for the coherent world.
//!
//! Instantaneous sources (rotor wash, wing wakes, fire light) already live
//! in `airflow` and the renderer. This field remembers what those events did
//! to the ground: heat that cools, water that dries, soil that settles and
//! scorch that fades. Every consumer (dust, smoke, vegetation, water, tracks,
//! fire light, debris) reads the same cells through the same response
//! formulas, so combinations nobody authored still agree with each other:
//! a wet beach throws less sand under a rotor, a burning hull dries the
//! sand around it and lifts its own smoke, a crater stays dark and warm.
//!
//! Ownership: one field per presentation instance. It is derived from the
//! authoritative world and never read by the simulation, so it is not saved
//! and never enters the logic CRC. All updates are plain arithmetic with no
//! clock or RNG of their own; two clients fed the same events agree exactly.
//!
//! Coordinates are Y-up world units (x, z on the ground plane).

use crate::material::Material;
pub mod blast;
pub mod relief;
pub mod atmosphere;
pub mod transport;
pub mod landscape;

use glam::{Vec2, Vec3};
use std::sync::Arc;

/// Ground resolution of the field in world units.
pub const CELL: f32 = 16.;

/// Seconds for heat to halve on a dry surface.
const HEAT_HALF_LIFE: f32 = 6.;
/// Seconds for lifted soil and flattened grass to halve.
const DISTURBANCE_HALF_LIFE: f32 = 3.;
/// Seconds for a scorch mark to halve. Burns outlive the fight.
const TAINT_HALF_LIFE: f32 = 5.;
const SCORCH_HALF_LIFE: f32 = 240.;
/// Seconds for a fully porous, unheated surface to dry from saturated.
const DRY_SECONDS: f32 = 90.;
/// Seconds for local blast/downwash overpressure to halve.
const PRESSURE_HALF_LIFE: f32 = 0.55;
/// Seconds for a local radial gust (shockwave, rotor outwash) to halve.
const WIND_IMPULSE_HALF_LIFE: f32 = 0.85;
/// Peak outward wind speed a full-strength blast wave carries, world units/sec.
const BLAST_WIND_SPEED: f32 = 30.;
/// Outward skirt speed a rotor disc feeds per unit of strength, world units/sec.
const ROTOR_OUTWASH_SPEED: f32 = 40.;
/// Local gusts never exceed the worst combined shockfront.
const WIND_IMPULSE_MAX: f32 = 4. * BLAST_WIND_SPEED;

/// Uniform rainfall needs one accumulator per material, independent of camera coverage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SurfaceMoisture([f32; Material::ALL.len()]);

impl SurfaceMoisture {
    pub fn advance_tick(&mut self, intensity: f32) {
        if intensity == 0. && self.is_dry() {
            return;
        }
        let dt = crate::time::LOGIC_FRAME_TIMESTEP;
        for m in Material::ALL {
            if m != Material::Water {
                let w = &mut self.0[m as usize];
                *w = next_wetness(*w, m, 0., intensity, dt, 1.);
            }
        }
    }

    pub fn get(&self, m: Material) -> f32 {
        self.0[m as usize]
    }

    pub fn is_dry(&self) -> bool {
        *self == Self::default()
    }

    pub fn values(&self) -> [f32; Material::ALL.len()] {
        self.0
    }

    pub fn restore(values: [f32; Material::ALL.len()]) -> Option<Self> {
        (values[Material::Water as usize] == 0.
            && values.iter().all(|v| (0.0..=1.0).contains(v))).then_some(Self(values))
    }
}

/// A map's own character, read from the ground it is made of rather than a
/// per-map script: sand and bare soil make an arid map that dries fast under
/// a stiffer breeze; grass, foliage, snow and open water make a humid one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    /// 0 = humid, 1 = arid; 0.5 is the neutral climate the constants assume.
    pub aridity: f32,
}

impl Default for Climate {
    fn default() -> Self {
        Self { aridity: 0.5 }
    }
}

impl Climate {
    pub fn from_materials(materials: &[Material]) -> Self {
        if materials.is_empty() {
            return Self::default();
        }
        let (mut dry, mut humid) = (0f32, 0f32);
        for m in materials {
            match m {
                Material::Sand => dry += 1.,
                Material::Soil | Material::Stone => dry += 0.5,
                Material::Turf | Material::Foliage | Material::Snow | Material::Water => humid += 1.,
                _ => {}
            }
        }
        let n = materials.len() as f32;
        Self { aridity: (0.5 + 0.5 * (dry - humid) / n).clamp(0., 1.) }
    }

    /// Drying-rate multiplier: 0.6 humid, 1 neutral, 1.4 arid.
    pub fn drying(&self) -> f32 {
        1. + 0.8 * (self.aridity - 0.5)
    }

    /// Ambient breeze multiplier: 0.8 humid, 1 neutral, 1.2 arid.
    pub fn breeze(&self) -> f32 {
        1. + 0.4 * (self.aridity - 0.5)
    }
}

fn next_wetness(wet: f32, m: Material, heat: f32, rain: f32, dt: f32, drying: f32) -> f32 {
    let dry = drying * dt / DRY_SECONDS * (1.15 - m.props().porosity) * (1. + 4. * heat.min(1.));
    // Fire and blast heat turn snow to slush long before it can dry it.
    let melt = if m == Material::Snow { dt / MELT_SECONDS * heat.min(1.5) } else { 0. };
    (wet - dry + melt + rain * dt / 20.).clamp(0., 1.)
}

/// Seconds for a fully hot snow cell to turn to slush.
const MELT_SECONDS: f32 = 3.;

/// One ground cell. All channels are 0..1 except `heat`, which may briefly
/// exceed 1 at the core of a blast.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvCell {
    pub heat: f32,
    pub wetness: f32,
    pub disturbance: f32,
    pub scorch: f32,
    /// Local transient overpressure (blast shockfront, rotor downwash),
    /// 0 = ambient, saturates softly at 4.
    pub pressure: f32,
    /// Local radial air velocity from shockwaves and outwash, world units/sec.
    /// Ambient wind lives on the field, not in the cells.
    pub wind_impulse_x: f32,
    pub wind_impulse_z: f32,
    // The slower return flow follows only blast impulses, never rotors.
    recoil: Vec2,
    /// Nuclear fallout and spilled toxin on the surface, 0..1 each.
    pub taint: Vec2,
    /// The part of it that still harms, 0..1 each. The stain outlives it.
    pub dose: Vec2,
}

/// What any consumer sees at a point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnvSample {
    pub heat: f32,
    pub wetness: f32,
    pub disturbance: f32,
    pub scorch: f32,
    pub material: Material,
    /// Ambient wind on the ground plane, world units per second.
    pub wind: Vec2,
    /// Local transient overpressure, bilinearly sampled like the channels.
    pub pressure: f32,
    /// Local radial gust velocity (blast shockfronts, rotor outwash),
    /// world units per second. Add to `wind` for the air a particle feels.
    pub wind_impulse: Vec2,
}

impl EnvSample {
    /// Total ground-level air velocity: ambient wind plus the local gusts
    /// shockwaves and rotors deposited into the cells.
    pub fn effective_wind(&self) -> Vec2 {
        self.wind + self.wind_impulse
    }
}

impl EnvSample {
    /// Fraction of the surface's fines an energetic event can lift now.
    /// Water binds grains, scorched crust and fresh disturbance both
    /// break the surface open.
    pub fn dust_yield(&self) -> f32 {
        let props = self.material.props();
        let wet = 1. - (1. - self.material.wet_dust_factor()) * self.wetness;
        let loosened = 1. + 0.5 * self.disturbance + 0.25 * self.scorch;
        // Cap the available loose material first. Otherwise disturbed sand
        // saturates even under spray and wetness has no effect at all.
        (props.dust_yield * loosened).clamp(0., 1.) * wet
    }

    /// Dust released relative to the same surface dry and settled, before
    /// the material's own yield and its cap: water binds, churn and scorch
    /// loosen. Particle effects scale their authored load by it.
    pub fn dust_release(&self) -> f32 {
        let wet = 1. - (1. - self.material.wet_dust_factor()) * self.wetness;
        let loosened = 1. + 0.5 * self.disturbance + 0.25 * self.scorch;
        (wet * loosened).max(0.)
    }

    /// Attenuate a ground sample once, after resolving support and shelter.
    pub fn above_ground(mut self, clearance: f32) -> Self {
        let fade = 1. / (1. + clearance.max(0.) / 40.);
        self.heat *= fade;
        self.disturbance *= fade;
        self.wind_impulse *= fade;
        self
    }

    /// Upward smoke velocity contributed by the warm ground (units/second).
    pub fn buoyancy(&self) -> f32 {
        18. * self.heat.min(1.5)
    }

    /// Ground-level air motion a light particle or leaf feels, including
    /// the inflow a hot spot draws toward itself (`toward_heat` is the unit
    /// direction from the sample to the nearest heat peak, if known).
    pub fn drift(&self, toward_heat: Vec2) -> Vec2 {
        self.effective_wind() + toward_heat * (4. * self.heat.min(1.))
    }

    /// Emitted light from smouldering ground, linear RGB, 0 when cold.
    pub fn glow(&self) -> [f32; 3] {
        let t = ((self.heat - 0.35) / 0.65).clamp(0., 1.);
        // A smooth shoulder keeps cooling smoke from popping at peak heat.
        let i = t * t * (3. - 2. * t);
        [i, 0.42 * i * t, 0.12 * i * t * t]
    }

    /// Darkening factor applied to the surface albedo (1 = unchanged).
    pub fn albedo_scale(&self) -> f32 {
        let porous = self.material.props().porosity;
        let wet = 1. - 0.45 * self.wetness * porous;
        let burnt = 1. - 0.6 * self.scorch;
        (wet * burnt).clamp(0.2, 1.)
    }

    /// How deep a wheel or foot sinks and how strongly it marks the ground.
    pub fn track_depth(&self) -> f32 {
        let props = self.material.props();
        let soft = (1. - props.hardness).max(0.);
        (soft * (0.6 + 0.6 * self.wetness * props.porosity)).clamp(0., 1.)
    }

    /// Wet grains bind under load. The correction peaks mid-fade and
    /// vanishes at both endpoints, including transparent restart edges.
    pub fn track_opacity(&self, dry: f32) -> f32 {
        dry + dry * (1. - dry) * self.wetness * self.track_depth()
    }
}

/// The outdoor raster has one GPU texture. Other supporting surfaces only
/// allocate CPU cells where something actually happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Receiver {
    Terrain,
    Layer(u8),
}

impl Receiver {
    pub fn from_layer(id: u8) -> Self {
        if id == crate::pathfinding::PathfindLayerEnum::Ground as u8 {
            Self::Terrain
        } else {
            Self::Layer(id)
        }
    }
}

/// A handful of occupied floors per world. The stamp identifies the current
/// occupant of a reusable navigation layer and lives only for this world.
#[derive(Clone, Debug)]
struct FloorMemory {
    layer: u8,
    stamp: Option<u64>,
    cells: std::collections::HashMap<usize, EnvCell>,
}

/// Cloned fields evolve independently. A mirror can retain this small token
/// without pinning the cells or relying on addresses that could be reused.
#[derive(Debug, Default)]
struct RevisionSource(Arc<()>);

impl Clone for RevisionSource {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Persistent cell grid with per-cell surface material.
#[derive(Clone, Debug, Default)]
pub struct EnvironmentField {
    source: RevisionSource,
    origin: Vec2,
    cols: usize,
    rows: usize,
    cells: Vec<EnvCell>,
    // All undisturbed cells of one material follow the same rainfall and
    // drying recurrence. Only local departures occupy the active frontier.
    ambient: [EnvCell; Material::ALL.len()],
    materials: Vec<Material>,
    upper: Vec<FloorMemory>,
    active: Vec<usize>,
    scheduled: Vec<bool>,
    wind: Vec2,
    /// Ambient precipitation, 0 = dry weather, 1 = heavy rain.
    rain: f32,
    /// Inclusive dirty rectangle [col0, row0, col1, row1] since the last take.
    dirty: Option<[usize; 4]>,
    /// Monotonic stamp bumped on every `mark`/`mark_all`; per-row stamps let
    /// the GPU mirror upload only the rows that moved since its last sync.
    cell_revision: u64,
    row_revision: Vec<u64>,
    climate: Climate,
    /// Enhanced crater bowls and ruts, finer than the cells.
    relief: relief::GroundRelief,
}

impl EnvironmentField {
    /// Cover a `width` x `depth` world rectangle starting at `origin`.
    pub fn new(origin: Vec2, width: f32, depth: f32) -> Self {
        let cols = ((width / CELL).ceil() as usize).max(1);
        let rows = ((depth / CELL).ceil() as usize).max(1);
        Self {
            origin,
            cols,
            rows,
            source: RevisionSource::default(),
            cells: vec![EnvCell::default(); cols * rows],
            ambient: Default::default(),
            materials: vec![Material::Soil; cols * rows],
            wind: Vec2::ZERO,
            rain: 0.,
            upper: Default::default(),
            active: Vec::new(),
            scheduled: vec![false; cols * rows],
            dirty: None,
            cell_revision: 0,
            row_revision: vec![0; rows],
            climate: Climate::default(),
            relief: relief::GroundRelief::new(origin, width, depth),
        }
    }

    /// Crater bowls and worn ruts, sampled by the Enhanced terrain shader.
    pub fn relief(&self) -> &relief::GroundRelief {
        &self.relief
    }

    fn material_at(materials: &[Material], origin: Vec2, cols: usize, rows: usize, point: Vec2) -> Material {
        let p = ((point - origin) / CELL).floor();
        let c = (p.x.max(0.) as usize).min(cols - 1);
        let r = (p.y.max(0.) as usize).min(rows - 1);
        materials[r * cols + c]
    }

    /// Initialize cold terrain relief from visible, saved landscape samples.
    pub fn restore_relief(&mut self, samples: impl Iterator<Item = (Vec2, f32)>) {
        self.relief.restore(samples);
    }

    pub fn crater(&mut self, center: Vec2, radius: f32, energy: f32) {
        self.crater_exposed(center, radius, energy, |_| true);
    }

    fn crater_exposed(&mut self, center: Vec2, radius: f32, energy: f32, reaches: impl Fn(Vec2) -> bool) {
        let (materials, origin, cols, rows) = (&self.materials, self.origin, self.cols, self.rows);
        if materials.is_empty() {
            return;
        }
        self.relief.crater_where(center, radius, energy, |p| {
            reaches(p).then(|| Self::material_at(materials, origin, cols, rows, p))
        });
    }

    /// Wear ruts under a rolling hull for `amount` = pace x seconds.
    pub fn wear(&mut self, center: Vec2, direction: Vec2, radius: f32, amount: f32) {
        let (materials, cells, origin, cols, rows) = (&self.materials, &self.cells, self.origin, self.cols, self.rows);
        if materials.is_empty() {
            return;
        }
        self.relief.wear(center, direction, radius, amount, |p| {
            let m = Self::material_at(materials, origin, cols, rows, p);
            let q = ((p - origin) / CELL).floor();
            let c = (q.x.max(0.) as usize).min(cols - 1);
            let r = (q.y.max(0.) as usize).min(rows - 1);
            let i = r * cols + c;
            let cell = if self.scheduled[i] { cells[i] } else { self.ambient[m as usize] };
            (m, cell.wetness)
        });
    }

    pub fn dimensions(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// World position of the first cell's corner; cells are `CELL` wide.
    pub fn origin(&self) -> Vec2 {
        self.origin
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn covers(&self, origin: Vec2, width: f32, depth: f32) -> bool {
        self.origin == origin
            && self.cols == ((width / CELL).ceil() as usize).max(1)
            && self.rows == ((depth / CELL).ceil() as usize).max(1)
    }

    pub fn set_weather(&mut self, wind: Vec2, rain: f32) {
        self.wind = if wind.is_finite() { wind } else { Vec2::ZERO };
        self.rain = rain.clamp(0., 1.);
    }

    /// Install the surface material of every cell, e.g. from terrain tile
    /// classes. Water cells start and stay saturated.
    pub fn set_materials(&mut self, mut material_at: impl FnMut(Vec2) -> Material) {
        for row in 0..self.rows {
            for col in 0..self.cols {
                let center = self.cell_center(col, row);
                let m = material_at(center);
                let i = row * self.cols + col;
                let mut old = *self.cell(i);
                self.materials[i] = m;
                if m == Material::Water {
                    old.wetness = 1.;
                    self.ambient[m as usize].wetness = 1.;
                }
                if self.scheduled[i] || old != self.ambient[m as usize] {
                    self.cells[i] = old;
                    self.schedule(i);
                }
            }
        }
        self.climate = Climate::from_materials(&self.materials);
        self.mark_all();
    }

    /// The map's character, derived when its materials are installed.
    pub fn climate(&self) -> Climate {
        self.climate
    }

    fn cell_center(&self, col: usize, row: usize) -> Vec2 {
        self.origin + Vec2::new(col as f32 + 0.5, row as f32 + 0.5) * CELL
    }

    fn mark_all(&mut self) {
        self.dirty = Some([0, 0, self.cols - 1, self.rows - 1]);
        self.stamp_rows(0, self.rows.saturating_sub(1));
    }

    fn mark(&mut self, c0: usize, r0: usize, c1: usize, r1: usize) {
        self.dirty = Some(match self.dirty {
            None => [c0, r0, c1, r1],
            Some([a, b, c, d]) => [a.min(c0), b.min(r0), c.max(c1), d.max(r1)],
        });
        self.stamp_rows(r0, r1);
    }

    fn stamp_rows(&mut self, r0: usize, r1: usize) {
        if self.row_revision.is_empty() {
            return;
        }
        self.cell_revision += 1;
        let r1 = r1.min(self.rows - 1);
        for r in r0..=r1 {
            self.row_revision[r] = self.cell_revision;
        }
    }

    /// Cell and relief revision numbers are comparable only within this
    /// source. Mirrors compare the token by identity with `Arc::ptr_eq`.
    pub fn revision_source(&self) -> &Arc<()> {
        &self.source.0
    }

    /// Monotonic cell-content stamp; the GPU mirror records it per upload.
    pub fn cell_revision(&self) -> u64 {
        self.cell_revision
    }

    /// Rows changed after revision `since`, as inclusive contiguous ranges.
    pub fn changed_cell_rows(&self, since: u64) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (row, &rev) in self.row_revision.iter().enumerate() {
            if rev > since {
                match out.last_mut() {
                    Some((_, end)) if *end + 1 == row => *end = row,
                    _ => out.push((row, row)),
                }
            }
        }
        out
    }

    /// Append rows `r0..=r1` as packed RGBA8 words (same byte layout as
    /// `texels`) into `out`, reusing its allocation across uploads.
    pub fn pack_rows_into(&self, r0: usize, r1: usize, out: &mut Vec<u32>) {
        out.clear();
        if self.cells.is_empty() {
            return;
        }
        let q = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u32;
        let r1 = r1.min(self.rows - 1);
        for row in r0..=r1 {
            for col in 0..self.cols {
                let cell = *self.cell(row * self.cols + col);
                out.push(q(cell.heat) | q(cell.wetness) << 8 | q(cell.disturbance) << 16 | q(cell.scorch) << 24);
            }
        }
    }

    /// Contamination of the same rows: stains of fallout and toxin, then
    /// the live dose of each.
    pub fn pack_taint_into(&self, r0: usize, r1: usize, out: &mut Vec<u32>) {
        out.clear();
        if self.cells.is_empty() {
            return;
        }
        let q = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u32;
        let rows = r0 * self.cols..(r1.min(self.rows - 1) + 1) * self.cols;
        out.extend(self.cells[rows].iter().map(|cell| q(cell.taint.x) | q(cell.taint.y) << 8 | q(cell.dose.x) << 16 | q(cell.dose.y) << 24));
    }

    /// Rows holding anything that happened on a deck.
    pub fn deck_rows(&self) -> Option<(usize, usize)> {
        let mut rows = self.upper.iter().flat_map(|f| f.cells.keys()).map(|i| i / self.cols);
        let first = rows.next()?;
        Some(rows.fold((first, first), |(lo, hi), r| (lo.min(r), hi.max(r))))
    }

    /// The same two word layouts for the decks above rows `r0..=r1`. Where
    /// spans cross, the worse of them shows.
    pub fn pack_decks_into(&self, r0: usize, r1: usize, words: &mut Vec<u32>, taint: &mut Vec<u32>) {
        let q = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u32;
        let first = r0 * self.cols;
        for out in [&mut *words, &mut *taint] {
            out.clear();
            out.resize((r1 + 1 - r0) * self.cols, 0);
        }
        let worse = |a: u32, b: [u32; 4]| {
            (0..4).fold(0, |all, k| all | ((a >> (8 * k)) & 255).max(b[k]) << (8 * k))
        };
        for (&i, c) in self.upper.iter().flat_map(|f| &f.cells) {
            let Some(at) = i.checked_sub(first).filter(|&at| at < words.len()) else { continue };
            words[at] = worse(words[at], [c.heat, c.wetness, c.disturbance, c.scorch].map(q));
            taint[at] = worse(taint[at], [c.taint.x, c.taint.y, c.dose.x, c.dose.y].map(q));
        }
    }

    pub fn has_floor_memory(&self) -> bool {
        !self.upper.is_empty()
    }

    /// Bind new deposits after observation. Recheck on each completed tick,
    /// even when the renderer skipped the frame in which a floor disappeared.
    pub fn reconcile_floors(&mut self, mut current: impl FnMut(u8) -> Option<u64>) {
        self.upper.retain_mut(|floor| {
            let Some(stamp) = current(floor.layer) else { return false };
            *floor.stamp.get_or_insert(stamp) == stamp
        });
    }

    /// Consume the changed rectangle for a partial GPU upload.
    pub fn take_dirty(&mut self) -> Option<[usize; 4]> {
        self.dirty.take()
    }

    /// Advance cooling, drying, settling and fading by `dt` seconds.
    pub fn advance(&mut self, dt: f32) {
        self.advance_on_ground(dt, &SurfaceMoisture::default());
    }

    /// A fresh view immediately inherits rain history. Local splashes may be wetter.
    pub fn advance_on_ground(&mut self, dt: f32, background: &SurfaceMoisture) {
        if dt <= 0. || dt.is_nan() || self.cells.is_empty() {
            return;
        }
        self.relief.advance(dt);
        let heat_k = 0.5f32.powf(dt / HEAT_HALF_LIFE);
        let settle_k = 0.5f32.powf(dt / DISTURBANCE_HALF_LIFE);
        let scorch_k = 0.5f32.powf(dt / SCORCH_HALF_LIFE);
        let taint_k = 0.5f32.powf(dt / TAINT_HALF_LIFE);
        let dose_k = 0.5f32.powf(0.25 * dt);
        let pressure_k = 0.5f32.powf(dt / PRESSURE_HALF_LIFE);
        let recoil_k = 0.5f32.powf(dt / 0.35);
        let gust_k = 0.5f32.powf(dt / WIND_IMPULSE_HALF_LIFE);
        let rain = self.rain;
        // Under rain the field keeps the world's water balance; the map's
        // climate shapes how fast local splashes and soakings dry out.
        let drying = if rain > 0. { 1. } else { self.climate.drying() };
        let evolve = |cell: &mut EnvCell, material: Material| {
            let before = *cell;
            // Difference of exponentials: an outward pulse followed by
            // inward flow. Vector addition cancels opposing impulses.
            if cell.recoil != Vec2::ZERO {
                let kick = cell.recoil * (1. - recoil_k);
                cell.wind_impulse_x -= kick.x;
                cell.wind_impulse_z -= kick.y;
                cell.recoil *= recoil_k;
                if cell.recoil.length_squared() < 1.0e-6 {
                    cell.recoil = Vec2::ZERO;
                }
            }
            if material == Material::Water {
                // Open water never dries and quenches heat at once.
                cell.wetness = 1.;
                cell.heat = 0.;
                cell.disturbance *= settle_k;
                // Retire the wake once it is below the upload precision.
                if cell.disturbance < 1.0e-3 {
                    cell.disturbance = 0.;
                }
                cell.scorch = 0.;
                cell.pressure *= pressure_k;
                cell.wind_impulse_x *= gust_k;
                cell.wind_impulse_z *= gust_k;
                for v in [&mut cell.pressure, &mut cell.wind_impulse_x, &mut cell.wind_impulse_z] {
                    if v.abs() < 1.0e-3 {
                        *v = 0.;
                    }
                }
            } else {
                // Wet ground cools faster; hot ground dries faster. Most of a
                // map is cold and settled: skip the per-cell powers there.
                if cell.heat != 0. {
                    let inertia = material.thermal_capacity();
                    cell.heat *= heat_k.powf((1. + 2. * cell.wetness + rain) / inertia);
                }
                cell.wetness = next_wetness(cell.wetness, material, cell.heat, rain, dt, drying)
                    .max(background.get(material));
                // Damp soil settles quickly; dry sand keeps drifting.
                if cell.disturbance != 0. {
                    cell.disturbance *= settle_k.powf(1. + cell.wetness);
                }
                cell.scorch *= scorch_k;
                if cell.taint != Vec2::ZERO {
                    cell.taint *= taint_k;
                    if cell.taint.max_element() < 2.0e-3 {
                        cell.taint = Vec2::ZERO;
                    }
                }
                if cell.dose != Vec2::ZERO {
                    cell.dose *= dose_k;
                    if cell.dose.max_element() < 2.0e-3 {
                        cell.dose = Vec2::ZERO;
                    }
                }
                cell.pressure *= pressure_k;
                cell.wind_impulse_x *= gust_k;
                cell.wind_impulse_z *= gust_k;
                for v in [&mut cell.heat, &mut cell.disturbance, &mut cell.scorch] {
                    if *v < 1.0e-3 {
                        *v = 0.;
                    }
                }
                for v in [&mut cell.pressure, &mut cell.wind_impulse_x, &mut cell.wind_impulse_z] {
                    if v.abs() < 1.0e-3 {
                        *v = 0.;
                    }
                }
            }
            *cell != before
        };
        self.upper.retain_mut(|floor| {
            floor.cells.retain(|_, cell| {
                evolve(cell, Material::Stone);
                *cell != EnvCell::default()
            });
            !floor.cells.is_empty()
        });

        let mut weather_changed = false;
        for material in Material::ALL {
            if material == Material::Water { continue; }
            let cell = &mut self.ambient[material as usize];
            let wet = next_wetness(cell.wetness, material, 0., rain, dt, drying)
                .max(background.get(material));
            weather_changed |= wet != cell.wetness;
            cell.wetness = wet;
        }
        if weather_changed {
            self.mark_all();
        }
        let mut n = 0;
        while n < self.active.len() {
            let i = self.active[n];
            let material = self.materials[i];
            if evolve(&mut self.cells[i], material) {
                let (x, z) = (i % self.cols, i / self.cols);
                self.mark(x, z, x, z);
            }
            let c = self.cells[i];
            if c == self.ambient[material as usize] {
                // Subsequent rain and drying are shared with the substrate.
                self.cells[i] = EnvCell::default();
                self.scheduled[i] = false;
                self.active.swap_remove(n);
            } else {
                n += 1;
            }
        }
    }

    #[inline]
    fn cell(&self, i: usize) -> &EnvCell {
        if self.scheduled[i] { &self.cells[i] } else { &self.ambient[self.materials[i] as usize] }
    }

    fn schedule(&mut self, i: usize) {
        if !self.scheduled[i] {
            self.scheduled[i] = true;
            self.active.push(i);
        }
    }

    /// The same for dust and poison lying on a bridge.
    pub fn remember_deck(&mut self, layer: u8, at: Vec2, film: &landscape::Film) {
        let harm = Vec2::new(1. - (-0.9 * film.fallout).exp(), 1. - (-2. * film.gas).exp());
        self.splat(Receiver::from_layer(layer), at, landscape::SPAN * 1.42, |cell, _, w, _| {
            cell.taint = cell.taint.max(w * harm);
            if w > 0.5 {
                let ease = Vec2::select(harm.cmpgt(cell.dose), Vec2::splat(0.08), Vec2::splat(0.3));
                cell.dose += (harm - cell.dose) * ease;
            }
        });
    }

    /// Reconstruct surface marks from the saved landscape. Repeated samples
    /// must never build up extra heat or deepen the mark.
    pub fn remember_ground(&mut self, at: Vec2, c: &landscape::Cell) {
        let char = c.spent.min(1.);
        let film = (c.water * 2. + c.damp * 0.72).min(1.);
        let bare = (c.relief.abs() * 0.35 + c.rubble * 0.16 + c.compaction * 0.6).min(1.);
        // Heavy deposits saturate: ten times the dust is not ten times the stain.
        let taint = Vec2::new(1. - (-0.9 * c.fallout).exp(), 1. - (-2. * c.concentration()).exp());
        // Vapour harms as much as the puddle it came from.
        let harm = Vec2::new(taint.x, 1. - (-2. * (c.gas + c.concentration())).exp());
        self.splat(
            Receiver::Terrain,
            at,
            landscape::SPAN * 1.42,
            |cell, material, w, _| {
                if material != Material::Water {
                    cell.taint = cell.taint.max(w * taint);
                    // Only the cell itself: a dose must not spill past the
                    // ground that carries it. Pulses ease in.
                    if w > 0.5 {
                        let ease = Vec2::select(harm.cmpgt(cell.dose), Vec2::splat(0.08), Vec2::splat(0.3));
                        cell.dose += (harm - cell.dose) * ease;
                    }
                    cell.scorch = cell.scorch.max(w * char);
                    cell.heat = cell.heat.max(w * c.blaze);
                    cell.wetness = cell.wetness.max(w * film);
                    cell.disturbance = cell.disturbance.max(w * bare);
                } else {
                    // The river and sea shaders read this channel as broken water.
                    let churn = c.current.length() * 0.12 + c.sediment * 0.6 + c.pressure * 0.35;
                    cell.disturbance = cell.disturbance.max(w * churn.clamp(0., 1.));
                }
            },
        );
    }

    /// Visit every cell whose center lies within `radius` of `center` with a
    /// smooth falloff weight (1 at the center, 0 at the rim).
    fn splat(&mut self, receiver: Receiver, center: Vec2, radius: f32, mut f: impl FnMut(&mut EnvCell, Material, f32, Vec2)) {
        if self.cells.is_empty() || !center.is_finite() || !radius.is_finite() || radius <= 0. {
            return;
        }
        // Tiny contacts can fall between all four sample centres. Deposit
        // their weight bilinearly, blending back to the radial profile as
        // the footprint becomes large enough to resolve.
        let small = ((CELL - radius) / (CELL * 0.5)).clamp(0., 1.);
        let reach = radius.max(CELL);
        let lo = ((center - reach - self.origin) / CELL).floor();
        let hi = ((center + reach - self.origin) / CELL).floor();
        if hi.x < 0. || hi.y < 0. || lo.x >= self.cols as f32 || lo.y >= self.rows as f32 {
            return;
        }
        let c0 = lo.x.max(0.) as usize;
        let r0 = lo.y.max(0.) as usize;
        let c1 = (hi.x as usize).min(self.cols - 1);
        let r1 = (hi.y as usize).min(self.rows - 1);
        let floor_index = match receiver {
            Receiver::Terrain => None,
            Receiver::Layer(id) => Some(self.upper.iter().position(|f| f.layer == id).unwrap_or_else(|| {
                self.upper.push(FloorMemory { layer: id, stamp: None, cells: Default::default() });
                self.upper.len() - 1
            })),
        };
        let mut any = false;
        for row in r0..=r1 {
            for col in c0..=c1 {
                let point = self.cell_center(col, row);
                let mut w = 0.;
                if small < 1. {
                    let d = point.distance(center) / radius;
                    if d < 1. {
                        w = (1. - d * d) * (1. - d * d);
                    }
                }
                if small > 0. {
                    let axis = (Vec2::ONE - (point - center).abs() / CELL).max(Vec2::ZERO);
                    w += small * (axis.x * axis.y - w);
                }
                if w <= 0. {
                    continue;
                }
                let i = row * self.cols + col;
                match floor_index {
                    None => {
                        let before = *self.cell(i);
                        self.cells[i] = before;
                        f(&mut self.cells[i], self.materials[i], w, point);
                        if self.cells[i] != before {
                            self.schedule(i);
                            any = true;
                        }
                    }
                    Some(index) => {
                        let floor = &mut self.upper[index];
                        f(floor.cells.entry(i).or_default(), Material::Stone, w, point);
                    }
                }
            }
        }
        if any {
            self.mark(c0, r0, c1, r1);
        }
    }

    /// Geometry belongs to the host. Every receiving cell uses the same
    /// material response whether the route is open or selectively screened.
    pub fn deposit(
        &mut self, receiver: Receiver, center: Vec2, radius: f32, effect: SurfaceEffect,
        reaches: impl FnMut(Vec2) -> bool,
    ) {
        self.deposit_with_water(receiver, center, radius, effect, reaches, |_| false);
    }

    fn deposit_with_water(
        &mut self, receiver: Receiver, center: Vec2, radius: f32, effect: SurfaceEffect,
        mut reaches: impl FnMut(Vec2) -> bool, water: impl Fn(Vec2) -> bool,
    ) {
        // Only actual water contacts contribute spray. Deposit after the hot
        // pulse so cell iteration order cannot decide whether a bank dries.
        let mut spray = Vec::new();
        self.splat(receiver, center, radius, |cell, material, w, point| {
            if !reaches(point) {
                return;
            }
            let material = if water(point) { Material::Water } else { material };
            match effect {
                SurfaceEffect::Heat(amount) => {
                    if material == Material::Water {
                        return;
                    }
                    // A wet surface spends its first heat on the water film.
                    cell.heat = (cell.heat + amount * w * (1. - 0.75 * cell.wetness)).min(2.);
                    // Snow melts on the environment clock. Repeated flame deposits
                    // must not evaporate the slush before the next tick.
                    if material != Material::Snow {
                        cell.wetness = (cell.wetness - 0.25 * amount * w).max(0.);
                    }
                }
                SurfaceEffect::Char(energy) => {
                    let energy = energy.clamp(0., 2.);
                    if material != Material::Water {
                        let char_ = 1. - 0.6 * material.props().hardness * 0.5;
                        cell.scorch = cell.scorch.max((0.8 * energy * w * w * char_).min(1.));
                    }
                }
                SurfaceEffect::Blast(energy) => {
                    let energy = energy.clamp(0., 2.);
                    if material == Material::Water {
                        let lift = energy * w;
                        cell.disturbance = (cell.disturbance + lift).min(1.);
                        if lift > 0.01 {
                            spray.push((point, lift));
                        }
                        return;
                    }
                    cell.heat = (cell.heat + 1.2 * energy * w * w).min(2.);
                    if material == Material::Snow {
                        // A blast in snow throws meltwater instead of drying the crater.
                        cell.wetness = (cell.wetness + 0.5 * energy * w).min(1.);
                    } else {
                        cell.wetness *= 1. - 0.8 * (energy * w).min(1.);
                    }
                    cell.disturbance = (cell.disturbance + energy * w).min(1.);
                    let char_ = 1. - 0.6 * material.props().hardness * 0.5;
                    cell.scorch = (cell.scorch + 0.8 * energy * w * w * char_).min(1.);
                }
                SurfaceEffect::Disturb(amount) => Self::loosen(cell, material, amount * w),
                SurfaceEffect::Press { amount, width } => {
                    // Repeated passes press only what is still standing in
                    // this strip. Never level a deeper existing track.
                    let remaining = (width - cell.disturbance).max(0.);
                    Self::loosen(cell, material, amount * remaining * w);
                }
                SurfaceEffect::Spray(amount) => {
                    Self::moisten(cell, material, amount * w);
                }
            }
        });
        // Only a strip of water beside the bank needs a second pass. Bound
        // its width independently of blast size; a lake cannot soak a town.
        for (source, lift) in spray {
            let bank = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y].into_iter().any(|dir| {
                let p = source + dir * CELL;
                !water(p) && self.cell_at(p).is_some_and(|(_, m)| m != Material::Water)
            });
            if !bank { continue; }
            self.splat(receiver, source, (radius * 2.).clamp(CELL * 1.25, CELL * 2.5),
                |cell, material, w, point| {
                    if material != Material::Water && !water(point) && reaches(point) {
                        Self::moisten(cell, material, lift * w * 2.5);
                    }
                });
        }
    }

    /// A fire, burning hull or hot exhaust warms the ground and dries it.
    pub fn heat(&mut self, center: Vec2, radius: f32, amount: f32) {
        self.heat_on(Receiver::Terrain, center, radius, amount);
    }

    pub fn heat_on(&mut self, receiver: Receiver, center: Vec2, radius: f32, amount: f32) {
        self.deposit(receiver, center, radius, SurfaceEffect::Heat(amount), |_| true);
    }

    fn moisten(cell: &mut EnvCell, material: Material, amount: f32) {
        let take = 0.5 + 0.5 * material.props().porosity;
        cell.wetness = (cell.wetness + amount * take).min(1.);
        cell.heat *= 1. - 0.5 * amount.min(1.);
    }

    fn loosen(cell: &mut EnvCell, material: Material, amount: f32) {
        let soft = 1. - 0.7 * material.props().hardness;
        cell.disturbance = (cell.disturbance + amount * soft).min(1.);
    }

    /// Spray, wading, wakes and rotor mist wet porous ground.
    pub fn wet(&mut self, center: Vec2, radius: f32, amount: f32) {
        self.deposit(Receiver::Terrain, center, radius, SurfaceEffect::Spray(amount), |_| true);
    }

    /// Wheels, feet, rotor wash and shock fronts loosen the surface.
    pub fn disturb(&mut self, center: Vec2, radius: f32, amount: f32) {
        self.disturb_on(Receiver::Terrain, center, radius, amount);
    }

    pub fn disturb_on(&mut self, receiver: Receiver, center: Vec2, radius: f32, amount: f32) {
        self.deposit(receiver, center, radius, SurfaceEffect::Disturb(amount), |_| true);
    }

    /// Spray travels beyond the pressure disc. Test each receiving cell
    /// once even when both effects reach it.
    pub fn rotor_wash(
        &mut self, center: Vec2, radius: f32, strength_dt: f32, spray: bool,
        exposed: impl Fn(Vec2) -> bool,
    ) {
        let reach = if spray { radius * 1.6 } else { radius };
        self.splat(Receiver::Terrain, center, reach, |cell, material, w, point| {
            if !exposed(point) {
                return;
            }
            let pressure = if spray {
                (1. - point.distance_squared(center) / (radius * radius)).max(0.).powi(2)
            } else {
                w
            };
            Self::loosen(cell, material, 2.5 * strength_dt * pressure);
            // Downwash presses the disc while the outwash skirt pushes air
            // outward; both fade on their own short clocks once the rotor leaves.
            cell.pressure = (cell.pressure + 2. * strength_dt * pressure).min(4.);
            let outward = (point - center).normalize_or_zero();
            let gust = outward * (w * strength_dt * ROTOR_OUTWASH_SPEED);
            let x = cell.wind_impulse_x + gust.x;
            let z = cell.wind_impulse_z + gust.y;
            let len = (x * x + z * z).sqrt();
            let scale = if len > WIND_IMPULSE_MAX { WIND_IMPULSE_MAX / len } else { 1. };
            cell.wind_impulse_x = x * scale;
            cell.wind_impulse_z = z * scale;
            if spray {
                Self::moisten(cell, material, 1.5 * strength_dt * w);
            }
        });
    }

    /// An explosion: a hot core, a disturbed ring and a lasting scorch.
    /// `energy` is 0..1 relative to a large artillery shell.
    pub fn blast(&mut self, center: Vec2, radius: f32, energy: f32) {
        self.blast_on(Receiver::Terrain, center, radius, energy);
    }

    pub fn blast_on(&mut self, receiver: Receiver, center: Vec2, radius: f32, energy: f32) {
        self.deposit(receiver, center, radius, SurfaceEffect::Blast(energy), |_| true);
        self.impulse_pressure_on(receiver, center, radius, energy, |_| true);
    }

    /// The char an old blast left, without its heat or loose soil: a field
    /// rebuilt after a load adopts scorch marks that are already cold.
    pub fn scar(&mut self, center: Vec2, radius: f32, energy: f32) {
        self.scar_on(Receiver::Terrain, center, radius, energy);
    }

    pub fn scar_on(&mut self, receiver: Receiver, center: Vec2, radius: f32, energy: f32) {
        self.deposit(receiver, center, radius, SurfaceEffect::Char(energy), |_| true);
    }

    /// A shockfront passing through the cells: outward radial gust plus a
    /// transient overpressure. Simultaneous impacts combine additively —
    /// pressure saturates softly at 4, gusts superpose as vectors and are
    /// capped at the worst combined front.
    pub fn impulse_pressure(&mut self, center: Vec2, radius: f32, strength: f32) {
        self.impulse_pressure_on(Receiver::Terrain, center, radius, strength, |_| true);
    }

    pub fn impulse_pressure_on(
        &mut self, receiver: Receiver, center: Vec2, radius: f32, strength: f32,
        mut reaches: impl FnMut(Vec2) -> bool,
    ) {
        if !(strength > 0.) || !strength.is_finite() {
            return;
        }
        self.splat(receiver, center, radius, |cell, _material, w, point| {
            if !reaches(point) {
                return;
            }
            cell.pressure = (cell.pressure + w * strength).min(4.);
            let outward = (point - center).normalize_or_zero();
            let gust = outward * (w * strength * BLAST_WIND_SPEED);
            cell.recoil = (cell.recoil + gust * 1.08).clamp_length_max(WIND_IMPULSE_MAX);
            let x = cell.wind_impulse_x + gust.x;
            let z = cell.wind_impulse_z + gust.y;
            let len = (x * x + z * z).sqrt();
            let scale = if len > WIND_IMPULSE_MAX { WIND_IMPULSE_MAX / len } else { 1. };
            cell.wind_impulse_x = x * scale;
            cell.wind_impulse_z = z * scale;
        });
    }

    /// Local overpressure at a ground-plane point, 0 = ambient.
    pub fn pressure_at(&self, point: Vec2) -> f32 {
        self.sample(point).pressure
    }

    /// Total ground-level air velocity at a point: ambient wind plus gusts.
    pub fn wind_at(&self, point: Vec2) -> Vec2 {
        self.sample(point).effective_wind()
    }

    pub fn cell_at(&self, point: Vec2) -> Option<(&EnvCell, Material)> {
        let p = ((point - self.origin) / CELL).floor();
        if p.x < 0. || p.y < 0. || p.x >= self.cols as f32 || p.y >= self.rows as f32 {
            return None;
        }
        let i = p.y as usize * self.cols + p.x as usize;
        Some((self.cell(i), self.materials[i]))
    }

    /// Bilinear sample of every channel. Material comes from the nearest cell.
    pub fn sample(&self, point: Vec2) -> EnvSample {
        self.sample_on(Receiver::Terrain, point)
    }

    fn sample_cells(&self, point: Vec2) -> ([usize; 4], Vec2) {
        let g = (point - self.origin) / CELL - 0.5;
        let base = g.floor();
        let index = |dc: f32, dr: f32| {
            let c = ((base.x + dc) as usize).min(self.cols - 1);
            let r = ((base.y + dr) as usize).min(self.rows - 1);
            r * self.cols + c
        };
        ([index(0., 0.), index(1., 0.), index(0., 1.), index(1., 1.)], g - base)
    }

    pub fn sample_on(&self, receiver: Receiver, point: Vec2) -> EnvSample {
        let Some((_, material)) = self.cell_at(point) else {
            return EnvSample {
                wind: self.wind,
                ..Default::default()
            };
        };
        let (indices, f) = self.sample_cells(point);
        let floor = match receiver {
            Receiver::Terrain => None,
            Receiver::Layer(id) => self.upper.iter().find(|floor| floor.layer == id),
        };
        let [a, b, c, d] = indices.map(|i| match receiver {
            Receiver::Terrain => *self.cell(i),
            Receiver::Layer(_) => floor.and_then(|f| f.cells.get(&i)).copied().unwrap_or_default(),
        });
        let mix = |pick: fn(&EnvCell) -> f32| {
            let top = pick(&a) + (pick(&b) - pick(&a)) * f.x;
            let bottom = pick(&c) + (pick(&d) - pick(&c)) * f.x;
            top + (bottom - top) * f.y
        };
        EnvSample {
            heat: mix(|c| c.heat),
            wetness: mix(|c| c.wetness),
            disturbance: mix(|c| c.disturbance),
            scorch: mix(|c| c.scorch),
            material: if receiver == Receiver::Terrain { material } else { Material::Stone },
            wind: self.wind,
            pressure: mix(|c| c.pressure),
            wind_impulse: Vec2::new(mix(|c| c.wind_impulse_x), mix(|c| c.wind_impulse_z)),
        }
    }

    /// Avoid a terrain traversal for every cold particle on single-level
    /// maps. Even on the fast path a hot cell must prove it owns the floor.
    pub fn thermal_in_column(
        &self,
        point: Vec3,
        support: impl FnOnce() -> Option<(Receiver, f32)>,
        clear: impl FnOnce(f32) -> bool,
    ) -> Option<EnvSample> {
        // Check only the four contributing cells, even under a city-wide
        // blast. Cold gusts can cross water, heat cannot pass through it.
        if !point.is_finite() || (self.active.is_empty() && self.upper.is_empty()) {
            return None;
        }
        let xy = Vec2::new(point.x, point.z);
        self.cell_at(xy)?;
        let (indices, _) = self.sample_cells(xy);
        let moving = |c: &EnvCell| c.heat > 0. || c.wind_impulse_x != 0. || c.wind_impulse_z != 0.;
        if !indices.iter().any(|&i| moving(&self.cells[i]))
            && !self
                .upper
                .iter()
                .any(|f| indices.iter().any(|i| f.cells.get(i).is_some_and(moving)))
        {
            return None;
        }
        let (receiver, floor) = support()?;
        if !floor.is_finite() || floor > point.y {
            return None;
        }
        let mut sample = self.sample_on(receiver, xy);
        if sample.material == Material::Water {
            sample.heat = 0.;
        }
        if sample.heat <= 0. && sample.wind_impulse == Vec2::ZERO {
            return None;
        }
        clear(floor).then(|| sample.above_ground(point.y - floor))
    }

    /// Ground heat cannot reach across decks, through roofs or out of water.
    /// Ask the owning world for an exposed floor only when this cell is hot.
    pub fn thermal_at(&self, point: Vec3, exposed_floor: impl FnOnce() -> Option<f32>) -> Option<EnvSample> {
        self.thermal_on(Receiver::Terrain, point, exposed_floor)
    }

    pub fn thermal_on(&self, receiver: Receiver, point: Vec3, exposed_floor: impl FnOnce() -> Option<f32>) -> Option<EnvSample> {
        if !point.is_finite() {
            return None;
        }
        let ground = self.sample_on(receiver, Vec2::new(point.x, point.z));
        if ground.heat <= 0. || ground.material == Material::Water {
            return None;
        }
        let floor = exposed_floor()?;
        (floor.is_finite() && floor <= point.y).then(|| ground.above_ground(point.y - floor))
    }

    /// RGBA8 texels for the given rectangle, row-major:
    /// r = heat, g = wetness, b = disturbance, a = scorch.
    pub fn texels(&self, [c0, r0, c1, r1]: [usize; 4]) -> Vec<[u8; 4]> {
        let q = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u8;
        let mut out = Vec::with_capacity((c1 + 1 - c0) * (r1 + 1 - r0));
        for row in r0..=r1.min(self.rows.saturating_sub(1)) {
            for col in c0..=c1.min(self.cols.saturating_sub(1)) {
                let cell = *self.cell(row * self.cols + col);
                out.push([q(cell.heat), q(cell.wetness), q(cell.disturbance), q(cell.scorch)]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stain_of_fallout_outlives_its_danger() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        let at = Vec2::splat(120.);
        let hot = landscape::Cell { fallout: 3., ..Default::default() };
        for _ in 0..40 { field.remember_ground(at, &hot); field.advance(0.1); }
        let marks = |f: &EnvironmentField| {
            let mut words = Vec::new();
            f.pack_taint_into(0, 15, &mut words);
            (words.iter().filter(|w| *w & 0xff > 8).count(), words.iter().filter(|w| *w >> 16 & 0xff > 21).count())
        };
        let (stained, deadly) = marks(&field);
        assert!(deadly >= 1 && stained > deadly, "{stained} {deadly}");
        let safe = landscape::Cell { fallout: 0.02, ..hot };
        for _ in 0..20 { field.remember_ground(at, &safe); field.advance(0.1); }
        let (stained, deadly) = marks(&field);
        assert!(stained > 0 && deadly == 0);
    }

    #[test]
    fn cold_gust_moves_particles_only_over_the_exposed_surface() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        field.impulse_pressure_on(Receiver::Terrain, Vec2::splat(40.), 44., 1., |_| true);
        let point = Vec3::new(56., 12., 40.);
        let floor = || Some((Receiver::Terrain, 8.));
        assert!(field.thermal_in_column(point, floor, |_| false).is_none());
        let sample = field.thermal_in_column(point, floor, |_| true).unwrap();
        assert_eq!(sample.heat, 0.);
        assert!(sample.wind_impulse.x > 0.);
        assert!(
            field
                .thermal_in_column(point, || Some((Receiver::Layer(2), 10.)), |_| unreachable!())
                .is_none()
        );
    }

    #[test]
    fn lower_fire_never_lifts_smoke_on_an_unheated_floor() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
        let p = Vec3::new(40., 16., 40.);
        let upper = Receiver::Layer(3);
        let floor = || Some((upper, 12.));
        assert!(field.thermal_in_column(p, || unreachable!(), |_| unreachable!()).is_none());
        field.heat(Vec2::splat(40.), 8., 1.);
        assert!(field.thermal_in_column(p, floor, |_| unreachable!()).is_none());
        field.heat_on(upper, Vec2::splat(40.), 8., 0.2);
        assert!(field.thermal_in_column(p, floor, |_| false).is_none());
        let sample = field.thermal_in_column(p, floor, |_| true).unwrap();
        assert!(sample.heat > 0. && sample.heat <= 0.2);
    }

    #[test]
    fn recycled_floors_retire_only_the_previous_occupant() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        let p = Vec2::splat(40.);
        field.reconcile_floors(|_| unreachable!());
        for id in [2, 3, 4] {
            field.blast_on(Receiver::Layer(id), p, 12., 1.);
        }
        field.reconcile_floors(|id| Some(id.into()));
        assert!(field.thermal_in_column(Vec3::splat(180.), || unreachable!(), |_| unreachable!()).is_none());
        let original = field.sample_on(Receiver::Layer(2), p);
        field.reconcile_floors(|id| match id {
            2 => Some(2),
            3 => None,
            _ => Some(42),
        });
        assert_eq!(field.sample_on(Receiver::Layer(2), p), original);
        for id in [3, 4] {
            let sample = field.sample_on(Receiver::Layer(id), p);
            assert_eq!((sample.heat, sample.scorch, sample.disturbance), (0., 0., 0.));
        }
        field.reconcile_floors(|_| None);
        assert!(!field.has_floor_memory());
    }

    #[test]
    fn stacked_fires_cool_independently_without_dirtying_the_water() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 160., 160.);
        field.set_materials(|_| Material::Water);
        field.take_dirty();
        let p = Vec2::splat(72.);
        let top = Receiver::Layer(3);
        let middle = Receiver::Layer(2);
        field.blast_on(top, p, 12., 1.);
        field.heat_on(middle, p, 12., 0.25);
        field.advance(1.);
        let upper = field.sample_on(top, p);
        let lower = field.sample_on(middle, p);
        assert!(upper.heat > lower.heat && lower.heat > 0.);
        assert!(upper.scorch > 0. && lower.scorch == 0.);
        assert_eq!(field.sample(p).heat, 0.);
        assert_eq!(field.take_dirty(), None);
        field.wet(p, 12., 1.);
        assert_eq!(field.sample_on(top, p), upper);
        field.advance(5000.);
        assert!(field.upper.is_empty());
    }

    #[test]
    fn converting_damp_ground_to_water_saturates_it_immediately() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 64., 64.);
        let p = Vec2::splat(24.);
        field.wet(p, 4., 0.5);
        assert_eq!(field.active.len(), 1);
        field.set_materials(|_| Material::Water);
        assert_eq!(field.sample(p).wetness, 1.);
        field.advance(0.1);
        assert!(field.active.is_empty());
    }

    #[test]
    fn rain_shares_one_history_per_substrate_until_disturbed() {
        let mut field = beach();
        let p = Vec2::splat(104.);
        field.set_weather(Vec2::ZERO, 1.);
        for _ in 0..60 { field.advance(0.1); }
        let wet = field.sample(p).wetness;
        assert!(wet > 0. && field.active.is_empty());
        assert_eq!(field.sample(Vec2::splat(24.)).wetness, 1.);
        field.disturb(p, 4., 1.);
        assert_eq!(field.active.len(), 1);
        assert_eq!(field.sample(p).wetness, wet);
        field.set_weather(Vec2::ZERO, 0.);
        field.advance(5000.);
        assert!(field.active.is_empty());
        assert_eq!(field.sample(p).wetness, 0.);
    }

    #[test]
    fn sparse_decay_matches_full_scan_after_rain_and_repeated_writes() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.set_materials(|p| if p.x < 50. { Material::Water } else { Material::Sand });
        field.take_dirty();
        for _ in 0..5 {
            field.blast(Vec2::splat(72.), 10., 0.1);
        }
        assert_eq!(field.active.len(), 1);
        field.take_dirty();
        field.advance(0.1);
        assert_eq!(field.take_dirty(), Some([4, 4, 4, 4]));
        let mut dense = field.clone();
        for tick in 0..180 {
            let rain = if (20..28).contains(&tick) { 1. } else { 0. };
            for f in [&mut field, &mut dense] {
                f.set_weather(Vec2::ZERO, rain);
                if tick == 60 { f.wet(Vec2::splat(120.), 40., 0.9); }
            }
            for i in 0..dense.cells.len() {
                dense.cells[i] = *dense.cell(i);
                dense.schedule(i);
            }
            field.advance(0.1);
            dense.advance(0.1);
            for i in 0..field.cells.len() {
                assert_eq!(field.cell(i), dense.cell(i), "tick {tick}, cell {i}");
            }
        }
    }

    fn beach() -> EnvironmentField {
        let mut f = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        f.set_materials(|p| if p.x < 64. { Material::Water } else { Material::Sand });
        f
    }

    #[test]
    fn small_contacts_keep_their_weight_between_cell_centres() {
        let mut reference = None;
        for step in 0..=16 {
            let mut field = beach();
            let p = Vec2::new(104., 24.) + Vec2::splat(step as f32);
            field.disturb(p, 3., 0.4);
            field.wet(p, 4.5, 0.2);
            let total = field.cells.iter().fold(Vec2::ZERO, |sum, c| {
                sum + Vec2::new(c.disturbance, c.wetness)
            });
            assert!(total.abs_diff_eq(*reference.get_or_insert(total), 1e-6));
            assert!(field.sample(p).disturbance > 0. && field.sample(p).wetness > 0.);
        }
    }

    #[test]
    fn sheltered_cells_receive_neither_spray_nor_pressure() {
        let mut field = beach();
        let center = Vec2::new(136., 120.);
        let side = Vec2::X * CELL;
        field.rotor_wash(center, 40., 0.5, true, |point| point.x >= center.x);
        let behind = field.sample(center - side);
        assert_eq!((behind.wetness, behind.disturbance), (0., 0.));
        let open = field.sample(center + side);
        assert!(open.wetness > 0. && open.disturbance > 0.);
        let mist = field.sample(center + side * 3.);
        assert!(mist.wetness > 0.);
        assert_eq!(mist.disturbance, 0.);
        field.rotor_wash(center, 40., 0.5, false, |_| true);
        let dry = field.sample(center - side);
        assert_eq!(dry.wetness, 0.);
        assert!(dry.disturbance > 0.);
    }

    #[test]
    fn a_blast_draws_air_back_after_the_front_and_debris_settles() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.impulse_pressure(Vec2::splat(100.), 64., 1.);
        let point = Vec2::new(124., 100.);
        assert!(field.wind_at(point).x > 0.);
        for _ in 0..15 {
            field.advance(0.1);
        }
        assert!(field.wind_at(point).x < 0.);
        field.advance(60.);
        assert_eq!(field.wind_at(point), Vec2::ZERO);
        assert!(field.active.is_empty());
    }

    #[test]
    fn overlapping_blasts_combine_pressure_and_gust_then_decay_to_zero() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.set_materials(|_| Material::Sand);
        field.take_dirty();
        // Two simultaneous shells landing one radius apart: the midpoint
        // feels both pressure waves additively.
        let a = Vec2::new(100., 128.);
        let b = Vec2::new(140., 128.);
        field.blast(a, 30., 1.);
        let solo = field.pressure_at(Vec2::new(120., 128.));
        let mut pair = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        pair.set_materials(|_| Material::Sand);
        pair.blast(a, 30., 1.);
        pair.blast(b, 30., 1.);
        let combined = pair.pressure_at(Vec2::new(120., 128.));
        assert!(combined > solo * 1.5, "overlapping blasts combine: {combined} vs {solo}");
        assert!(combined <= 4., "pressure saturates softly");
        // Gusts blow radially outward: east of the pair they point +x.
        let east = pair.sample(Vec2::new(160., 128.)).wind_impulse;
        assert!(east.x > 0. && east.y.abs() < east.x * 0.3, "radial outward gust: {east:?}");
        // Exactly between the shells the symmetric gusts cancel.
        let mid = pair.sample(Vec2::new(120., 128.)).wind_impulse;
        assert!(mid.length() < east.length() * 0.5, "symmetric cancellation: {mid:?}");
        // Everything decays back to exact zero and the active list empties.
        for _ in 0..400 {
            pair.advance(0.1);
        }
        assert_eq!(pair.pressure_at(Vec2::new(120., 128.)), 0.);
        assert_eq!(pair.sample(Vec2::new(160., 128.)).wind_impulse, Vec2::ZERO);
        assert!(pair.cells.iter().all(|c| c.pressure == 0. && c.wind_impulse_x == 0. && c.wind_impulse_z == 0.));
        // Heat and scorch fade on their own longer clocks; pressure and gusts
        // must not keep a cell active by themselves.
        let active_with_gust = pair.active.iter().any(|&i| {
            let c = pair.cells[i];
            c.pressure != 0. || c.wind_impulse_x != 0. || c.wind_impulse_z != 0.
        });
        assert!(!active_with_gust);
    }

    #[test]
    fn rotor_wash_presses_down_and_pushes_outward_in_one_unified_call() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.set_materials(|_| Material::Turf);
        field.set_weather(Vec2::new(3., 0.), 0.);
        let center = Vec2::new(128., 128.);
        // A hover of several frames builds the disc pressure and outwash skirt.
        for _ in 0..10 {
            field.rotor_wash(center, 40., 0.5 * crate::time::LOGIC_FRAME_TIMESTEP, false, |_| true);
        }
        let disc = field.sample(center);
        assert!(disc.pressure > 0., "downwash presses the disc: {disc:?}");
        assert!(disc.disturbance > 0., "the same call still loosens the surface");
        let skirt = field.sample(center + Vec2::X * 20.);
        assert!(skirt.wind_impulse.x > 0., "outwash blows radially outward: {:?}", skirt.wind_impulse);
        assert!(skirt.wind_impulse.y.abs() < skirt.wind_impulse.x);
        // effective_wind is ambient plus the local gust, west of the disc the
        // outward gust fights the ambient wind.
        assert_eq!(disc.effective_wind(), disc.wind + disc.wind_impulse);
        let east = field.sample(center + Vec2::X * 20.).effective_wind();
        let ambient = Vec2::new(3., 0.);
        assert!(east.x > ambient.x, "gust adds to ambient downwind: {east:?}");
        // Once the rotor leaves both transient channels fade to exact zero.
        for _ in 0..400 {
            field.advance(0.1);
        }
        assert_eq!(field.sample(center).pressure, 0.);
        assert_eq!(field.sample(center).wind_impulse, Vec2::ZERO);
        assert_eq!(field.wind_at(center), Vec2::new(3., 0.), "ambient wind survives");
    }

    #[test]
    fn divergent_fields_cannot_share_a_revision_source() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 80., 80.);
        let source = Arc::clone(field.revision_source());
        let mut tracks = field.clone();
        tracks.disturb(Vec2::splat(40.), 60., 4.);
        field.wet(Vec2::splat(40.), 120., 8.);
        assert_eq!(field.cell_revision(), tracks.cell_revision());
        assert!(Arc::ptr_eq(&source, field.revision_source()));
        assert!(!Arc::ptr_eq(&source, tracks.revision_source()));
    }

    #[test]
    fn cell_revision_rows_and_packing_track_only_what_moved() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 256., 256.);
        field.set_materials(|_| Material::Sand);
        let (cols, rows) = field.dimensions();
        // Installing materials marks every row.
        let rev_all = field.cell_revision();
        assert!(rev_all > 0);
        assert_eq!(field.changed_cell_rows(0), vec![(0, rows - 1)]);
        assert_eq!(field.changed_cell_rows(rev_all), Vec::<(usize, usize)>::new());
        // A localized blast stamps exactly the rows it touches.
        field.impulse_pressure(Vec2::new(128., 96.), 20., 1.);
        let rev_blast = field.cell_revision();
        assert!(rev_blast > rev_all);
        let rows_hit = field.changed_cell_rows(rev_all);
        assert!(!rows_hit.is_empty());
        for &(r0, r1) in &rows_hit {
            assert!(r1 - r0 < rows / 2, "localized event stays local: {rows_hit:?}");
        }
        // pack_rows_into matches texels word-for-word on the same span.
        let (r0, r1) = rows_hit[0];
        let mut packed = Vec::new();
        field.pack_rows_into(r0, r1, &mut packed);
        let texels = field.texels([0, r0, cols - 1, r1]);
        assert_eq!(packed.len(), texels.len());
        for (word, texel) in packed.iter().zip(&texels) {
            let bytes = word.to_le_bytes();
            assert_eq!(&bytes, texel, "packed word layout matches texel bytes");
        }
        // Reusing the scratch vector across uploads never reallocates wrongly.
        let mut scratch = vec![0xAAAAu32; 7];
        field.pack_rows_into(r0, r1, &mut scratch);
        assert_eq!(scratch, packed);
        // Nothing new since the blast revision: empty change list.
        assert_eq!(field.changed_cell_rows(rev_blast), Vec::<(usize, usize)>::new());
        // Evolution of the deposited cells advances the revision on its rows.
        field.advance(0.1);
        let evolved = field.changed_cell_rows(rev_blast);
        assert!(!evolved.is_empty(), "decaying cells re-stamp their rows");
        // Rain marks everything.
        field.set_weather(Vec2::ZERO, 1.);
        field.advance(0.1);
        let rev_rain = field.cell_revision();
        let wet_rows = field.changed_cell_rows(rev_blast);
        let covered: usize = wet_rows.iter().map(|&(a, b)| b + 1 - a).sum();
        assert_eq!(covered, rows, "rain is a global change: {wet_rows:?}");
        assert!(rev_rain > rev_blast);
    }

    #[test]
    fn uniform_rain_matches_local_water_balance_and_drains() {
        let mut moisture = SurfaceMoisture::default();
        let mut field = beach();
        field.set_weather(Vec2::ZERO, 1.);
        let p = Vec2::splat(128.);
        let dry = field.sample(p).dust_yield();
        for _ in 0..600 {
            moisture.advance_tick(1.);
            field.advance(crate::time::LOGIC_FRAME_TIMESTEP);
        }
        let mut fresh = beach();
        fresh.advance_on_ground(crate::time::LOGIC_FRAME_TIMESTEP, &moisture);
        assert_eq!(fresh.sample(p).wetness, field.sample(p).wetness);
        assert!(fresh.sample(p).dust_yield() < dry);
        assert!(moisture.get(Material::Sand) > moisture.get(Material::Concrete));
        for _ in 0..20000 {
            moisture.advance_tick(0.);
        }
        assert!(moisture.is_dry());
    }

    #[test]
    fn wet_sand_throws_less_dust_and_dries_over_time() {
        let mut f = beach();
        let p = Vec2::new(128., 128.);
        let dry = f.sample(p).dust_yield();
        f.wet(p, 40., 1.);
        let wet = f.sample(p).dust_yield();
        assert!(wet < dry * 0.95, "{wet} vs {dry}");
        for _ in 0..300 {
            f.advance(1.);
        }
        let later = f.sample(p);
        assert!(later.wetness < 0.05, "{later:?}");
        assert!((later.dust_yield() - dry).abs() < 0.05);
    }

    #[test]
    fn thermal_query_obeys_exposure_and_decays_with_height() {
        let mut field = beach();
        let p = Vec3::new(104., 2., 104.);
        assert!(field.thermal_at(p, || unreachable!()).is_none());
        field.heat(Vec2::splat(104.), 24., 1.);
        assert!(field.thermal_at(p, || None).is_none());
        assert!(field.thermal_at(p, || Some(3.)).is_none());
        let low = field.thermal_at(p, || Some(2.)).unwrap();
        let high = field.thermal_at(p + Vec3::Y * 40., || Some(2.)).unwrap();
        assert!(low.buoyancy() > 0.);
        assert_eq!(high.buoyancy(), low.buoyancy() * 0.5);
    }

    #[test]
    fn fire_dries_cools_and_glows_only_while_hot() {
        let mut f = beach();
        let p = Vec2::new(160., 160.);
        f.wet(p, 40., 1.);
        f.heat(p, 30., 1.5);
        let hot = f.sample(p);
        assert!(hot.glow()[0] > 0.3 && hot.buoyancy() > 10.);
        assert!(hot.wetness < 1.);
        for _ in 0..60 {
            f.advance(1.);
        }
        let cold = f.sample(p);
        assert_eq!(cold.glow(), [0., 0., 0.]);
        assert!(cold.heat < 0.01);
    }

    #[test]
    fn a_quiet_water_patch_retires_without_permanent_tick_work() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 64., 64.);
        field.set_materials(|_| Material::Water);
        field.disturb(Vec2::splat(24.), 12., 1.);
        assert!(!field.active.is_empty());
        field.advance(12. * DISTURBANCE_HALF_LIFE);
        assert!(field.active.is_empty());
        field.take_dirty();
        field.advance(0.1);
        assert!(field.take_dirty().is_none());
    }

    #[test]
    fn only_reached_water_can_cool_a_bank_and_never_the_deck_above() {
        let source = Vec2::new(72., 88.); // one cell inland
        let strike = |cutoff: f32, target| {
            let mut field = beach();
            field.deposit(target, source, 45., SurfaceEffect::Blast(1.), |p| p.x >= cutoff);
            field
        };
        let wet = strike(0., Receiver::Terrain);
        let dry = strike(64., Receiver::Terrain);
        assert!(wet.sample(source).wetness > 0.);
        assert!(wet.sample(source).heat < dry.sample(source).heat);
        assert_eq!(dry.sample(source).wetness, 0.);
        assert_eq!(wet.sample(source + Vec2::X * 48.).wetness, 0.);
        assert_eq!(wet.sample(source - Vec2::X * CELL).scorch, 0.);
        let deck = strike(0., Receiver::Layer(1));
        assert_eq!(deck.sample_on(Receiver::Layer(1), source).wetness, 0.);
        assert_eq!(deck.sample(source - Vec2::X * CELL).disturbance, 0.);
    }

    #[test]
    fn water_quenches_heat_and_never_dries() {
        let mut f = beach();
        let p = Vec2::new(24., 24.);
        f.heat(p, 30., 2.);
        f.blast(p, 30., 1.);
        f.advance(0.5);
        let s = f.sample(p);
        assert_eq!(s.material, Material::Water);
        assert_eq!(s.heat, 0.);
        assert_eq!(s.wetness, 1.);
    }

    #[test]
    fn blast_leaves_a_dark_lasting_scar_and_dirty_rectangle() {
        let mut f = beach();
        f.take_dirty();
        let p = Vec2::new(200., 200.);
        f.blast(p, 24., 1.);
        let [c0, r0, c1, r1] = f.take_dirty().unwrap();
        assert!(c0 <= 12 && c1 >= 12 && r0 <= 12 && r1 >= 12);
        assert!(f.take_dirty().is_none());
        let fresh = f.sample(p);
        assert!(fresh.albedo_scale() < 0.8 && fresh.disturbance > 0.5);
        for _ in 0..30 {
            f.advance(1.);
        }
        let later = f.sample(p);
        assert!(later.scorch > 0.5 * fresh.scorch && later.disturbance < 0.01);
        let texels = f.texels([12, 12, 12, 12]);
        assert_eq!(texels.len(), 1);
        assert!(texels[0][3] > 0);
    }

    #[test]
    fn identical_event_streams_agree_bit_for_bit() {
        let run = || {
            let mut f = beach();
            for i in 0..50 {
                let p = Vec2::new(70. + i as f32 * 3., 100. + (i % 7) as f32 * 9.);
                f.disturb(p, 20., 0.3);
                f.heat(p, 12., 0.2);
                f.advance(1. / 30.);
            }
            f.texels([0, 0, 15, 15])
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn wet_tracks_keep_contrast_until_dry_without_reversing_the_fade() {
        let mut field = beach();
        let point = Vec2::new(120., 120.);
        field.wet(point, 24., 1.);
        let wet = field.sample(point);
        assert!(wet.track_opacity(0.5) > 0.5);
        assert_eq!(wet.track_opacity(0.), 0.);
        assert_eq!(wet.track_opacity(1.), 1.);
        for i in 1..=255 {
            let alpha = i as f32 / 255.;
            assert!(wet.track_opacity(alpha) >= wet.track_opacity(alpha - 1. / 255.));
        }
        field.advance(300.);
        assert_eq!(field.sample(point).track_opacity(0.5), 0.5);
    }

    #[test]
    fn a_crossing_churns_water_without_an_underwater_scorch() {
        let mut field = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        field.set_materials(|_| Material::Water);
        let at = Vec2::splat(40.);
        field.remember_ground(
            at,
            &landscape::Cell {
                current: Vec2::X * 3.,
                sediment: 0.4,
                spent: 1.,
                ..Default::default()
            },
        );
        let water = field.sample(at);
        assert!(water.disturbance > 0.45);
        assert_eq!(water.scorch, 0.);
    }

    #[test]
    fn saved_ground_restores_char_and_exposed_soil_without_accumulating_heat() {
        let mut f = EnvironmentField::new(Vec2::ZERO, 96., 96.);
        let at = Vec2::splat(40.);
        let scar = landscape::Cell {
            spent: 0.8,
            relief: -2.,
            ..Default::default()
        };
        f.remember_ground(at, &scar);
        let first = f.sample(at);
        assert!(first.scorch > 0.25 && first.disturbance > 0.25);
        f.remember_ground(at, &scar);
        let second = f.sample(at);
        assert_eq!(first.scorch, second.scorch);
        assert_eq!(first.disturbance, second.disturbance);
        assert_eq!(second.heat, 0.);
        assert_eq!(f.sample(Vec2::splat(88.)).scorch, 0.);
    }

    #[test]
    fn hard_ground_resists_disturbance_and_marks_less() {
        let mut f = EnvironmentField::new(Vec2::ZERO, 64., 32.);
        f.set_materials(|p| if p.x < 32. { Material::Concrete } else { Material::Mud });
        f.disturb(Vec2::new(8., 8.), 8., 1.);
        f.disturb(Vec2::new(40., 8.), 8., 1.);
        let road = f.sample(Vec2::new(8., 8.));
        let mud = f.sample(Vec2::new(40., 8.));
        assert!(road.disturbance < mud.disturbance);
        assert!(road.track_depth() < mud.track_depth());
    }

    #[test]
    fn restored_scars_keep_char_without_heat_or_loose_soil() {
        let mut fresh = beach();
        let mut restored = beach();
        let point = Vec2::new(120., 120.);
        fresh.blast(point, 24., 1.);
        restored.scar(point, 24., 1.);
        let (blasted, scarred) = (fresh.sample(point), restored.sample(point));
        assert_eq!(scarred.scorch, blasted.scorch);
        assert!(blasted.heat > 0. && scarred.heat == 0.);
        assert!(blasted.disturbance > 0. && scarred.disturbance == 0.);
        restored.scar(point, 24., 1.);
        assert_eq!(restored.sample(point).scorch, scarred.scorch, "adoption is idempotent");
    }

    /// Timing witness for a large map with a few live patches. Run with
    /// `--ignored --nocapture` in release to read the per-frame cost.
    #[test]
    #[ignore = "timing witness"]
    fn large_quiet_map_advances_cheaply() {
        let mut f = EnvironmentField::new(Vec2::ZERO, 5120., 5120.);
        f.set_materials(|p| if p.x < 800. { Material::Water } else { Material::Sand });
        for i in 0..40 {
            f.blast(Vec2::new(1000. + 90. * i as f32, 2500.), 40., 1.);
        }
        let start = std::time::Instant::now();
        for _ in 0..300 {
            f.advance(1. / 30.);
        }
        eprintln!("{:?} per frame for {:?} cells", start.elapsed() / 300, f.dimensions());
    }

    #[test]
    fn fire_and_blasts_melt_snow_but_dry_soil() {
        let hot = |m: Material| {
            let mut field = EnvironmentField::new(Vec2::ZERO, 64., 64.);
            field.set_materials(|_| m);
            field.heat(Vec2::splat(32.), 20., 1.);
            for _ in 0..30 {
                field.advance_on_ground(1. / 30., &SurfaceMoisture::default());
            }
            field.sample(Vec2::splat(32.))
        };
        let snow = hot(Material::Snow);
        assert!(snow.wetness > 0.1, "a fire leaves slush: {snow:?}");
        assert!(snow.dust_yield() < Material::Snow.props().dust_yield, "slush throws no powder");
        assert_eq!(hot(Material::Soil).wetness, 0., "dry soil stays dry");

        let mut field = EnvironmentField::new(Vec2::ZERO, 64., 64.);
        field.set_materials(|_| Material::Snow);
        field.blast(Vec2::splat(32.), 20., 1.);
        assert!(field.sample(Vec2::splat(32.)).wetness > 0.1, "a shell crater in snow is wet");
    }

    #[test]
    fn a_map_draws_its_climate_from_its_own_ground() {
        let desert = Climate::from_materials(&[Material::Sand; 8]);
        let meadow = Climate::from_materials(&[Material::Turf; 8]);
        assert_eq!(desert.aridity, 1.);
        assert_eq!(meadow.aridity, 0.);
        assert_eq!(Climate::from_materials(&[Material::Sand, Material::Turf]), Climate::default());
        assert!(desert.breeze() > 1. && meadow.breeze() < 1.);
        // The same patch of soil dries faster on a desert map than in a meadow.
        let soil_after = |surroundings: Material| {
            let mut field = EnvironmentField::new(Vec2::ZERO, 128., 128.);
            let soil = Vec2::splat(64.);
            field.set_materials(|p| if p.distance(soil) < 12. { Material::Soil } else { surroundings });
            field.wet(soil, 4., 1.);
            for _ in 0..30 {
                field.advance(1.);
            }
            field.sample(soil).wetness
        };
        let (desert_soil, meadow_soil) = (soil_after(Material::Sand), soil_after(Material::Turf));
        assert!(desert_soil < meadow_soil, "desert {desert_soil}, meadow {meadow_soil}");
        let mut field = EnvironmentField::new(Vec2::ZERO, 64., 64.);
        field.set_materials(|_| Material::Sand);
        assert_eq!(field.climate(), desert);
    }
}

/// Thermal and surface consequences of one local source.
#[derive(Clone, Copy, Debug)]
pub enum SurfaceEffect {
    Heat(f32),
    Char(f32),
    Blast(f32),
    Spray(f32),
    Disturb(f32),
    Press { amount: f32, width: f32 },
}
