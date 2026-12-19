//! Unified, cache-friendly, zero-global environmental field & interaction bus.
//!
//! Consolidates wind, heat, moisture, pressure, disturbance, scorch, and snow
//! compression into contiguous SoA channels with sparse active-cell stepping.
//! Simulation objects publish typed [`WorldImpulse`] events instead of scripting
//! bespoke particle responses; every consumer (smoke, grass, trees, water, dust,
//! debris, fire spread) samples one coherent [`FieldSample`].
//!
//! Ownership: one [`UnifiedWorldField`] per owning world or presentation
//! instance. Zero process statics, zero TLS, zero RNG, zero wall-clock reads.
//! Coordinates are Y-up world units (`x`, `z` on the ground plane).

use crate::material::Material;
use glam::{Vec2, Vec3};

use super::{CELL, Climate};

mod step;
#[cfg(test)]
mod tests;

/// Maximum effective wind speed after soft saturation (world units / second).
const WIND_CAP: f32 = 64.;
/// Maximum effective heat after soft saturation (matches `environment.rs` core scale).
const HEAT_CAP: f32 = 2.;
/// Maximum effective blast/rotor overpressure after soft saturation.
const PRESSURE_CAP: f32 = 4.;
/// Maximum effective surface disturbance after soft saturation.
const DISTURBANCE_CAP: f32 = 1.;
/// Maximum effective scorch darkening after soft saturation.
const SCORCH_CAP: f32 = 1.;
/// Maximum effective snow compression after soft saturation.
const SNOW_COMPRESSION_CAP: f32 = 1.;
/// Maximum standing grass/foliage bend angle (radians, matches `EnvSample`).
const MAX_FOLIAGE_BEND: f32 = 0.6;

/// Surface response properties derived directly from [`Material`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceMaterialProps {
    pub friction: f32,
    pub hardness: f32,
    pub density: f32,
    pub flammability: f32,
    pub porosity: f32,
    pub dust_yield: f32,
    pub snow_depth_factor: f32,
}

impl SurfaceMaterialProps {
    /// Derive unified surface properties from the shared [`Material`] table.
    pub const fn from_material(material: Material) -> Self {
        let props = material.props();
        let snow_depth_factor = match material {
            Material::Snow => 1.,
            _ => 0.,
        };
        Self {
            friction: props.friction,
            hardness: props.hardness,
            density: props.density,
            flammability: props.flammability,
            porosity: props.porosity,
            dust_yield: props.dust_yield,
            snow_depth_factor,
        }
    }

    /// Surface softness (`0` = rigid, `1` = easily deformed/churned).
    pub fn softness(self) -> f32 {
        (1. - self.hardness).clamp(0., 1.)
    }
}

impl From<Material> for SurfaceMaterialProps {
    fn from(material: Material) -> Self {
        Self::from_material(material)
    }
}

/// Coherent environmental sample read by particles, foliage, water, tracks, and fire.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldSample {
    pub wind: Vec2,
    pub heat: f32,
    pub moisture: f32,
    pub pressure: f32,
    pub disturbance: f32,
    pub scorch: f32,
    pub snow_compression: f32,
    pub foliage_bend: Vec2,
}

impl FieldSample {
    /// Airborne dust fraction this surface yields under current moisture, churn, and scorch.
    pub fn dust_yield(&self, material: Material) -> f32 {
        let props = material.props();
        let wet = 1. - (1. - material.wet_dust_factor()) * self.moisture.clamp(0., 1.);
        let loosened = 1. + 0.5 * self.disturbance + 0.25 * self.scorch;
        (props.dust_yield * loosened).clamp(0., 1.) * wet
    }

    /// Wheel/track grip on `material`, damped by surface moisture and slush.
    pub fn traction(&self, material: Material) -> f32 {
        let base = material.drive_grip(self.moisture);
        if material == Material::Snow {
            // Fresh loose snow has poor grip; moderate compaction helps slightly
            // while meltwater slush reduces grip further.
            let pack = 1. + 0.15 * self.snow_compression.clamp(0., 1.);
            let slush = 1. - 0.35 * self.moisture.clamp(0., 1.);
            (base * pack * slush).clamp(0., 1.)
        } else {
            base
        }
    }
}

/// Typed physical force published onto the [`UnifiedWorldField`] bus.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldImpulse {
    RotorDownwash {
        pos: Vec3,
        radius: f32,
        thrust: f32,
        yaw_swirl: f32,
    },
    BlastWave {
        pos: Vec3,
        radius: f32,
        peak_pressure: f32,
        heat: f32,
        ejecta: f32,
    },
    VehicleTrack {
        pos: Vec3,
        forward: Vec2,
        width: f32,
        weight: f32,
        slip: f32,
    },
    FirePlume {
        pos: Vec3,
        radius: f32,
        heat: f32,
        soot: f32,
    },
    Rainfall {
        intensity: f32,
    },
    ImpactShock {
        pos: Vec3,
        velocity: Vec3,
        mass: f32,
        radius: f32,
    },
}

/// Smooth concave soft saturation: linear near 0, strictly bounded by `[0, cap)`.
#[inline]
fn soft_sat(raw: f32, cap: f32) -> f32 {
    if raw > 0. && cap > 0. {
        cap * (1. - (-raw / cap).exp())
    } else {
        0.
    }
}

#[inline]
fn saturate_vec2(v: Vec2, cap: f32) -> Vec2 {
    let len = v.length();
    if len > 1.0e-6 && len.is_finite() {
        v * (soft_sat(len, cap) / len)
    } else {
        Vec2::ZERO
    }
}

#[inline]
fn foliage_bend_from(wind: Vec2, moisture: f32) -> Vec2 {
    let wet = 1. - 0.3 * moisture.clamp(0., 1.);
    (wind * (0.012 * wet)).clamp_length_max(MAX_FOLIAGE_BEND)
}

#[inline]
fn clamp_axis(value: f32, len: usize) -> usize {
    (value.max(0.) as usize).min(len - 1)
}

/// Sparse, Structure-of-Arrays world field unifying air, thermal, moisture,
/// pressure, surface disturbance, scorch, and snow compaction.
#[derive(Clone, Debug)]
pub struct UnifiedWorldField {
    origin: Vec2,
    cell_size: f32,
    cols: usize,
    rows: usize,
    wind_x: Vec<f32>,
    wind_z: Vec<f32>,
    heat: Vec<f32>,
    moisture: Vec<f32>,
    pressure: Vec<f32>,
    disturbance: Vec<f32>,
    scorch: Vec<f32>,
    snow_compression: Vec<f32>,
    material: Vec<Material>,
    active_cells: Vec<u32>,
    scheduled: Vec<u8>,
    scratch_frontier: Vec<u32>,
    frontier_mark: Vec<u8>,
    ambient_wind: Vec2,
    rainfall: f32,
    climate: Climate,
}

impl UnifiedWorldField {
    /// Allocate a field covering a `width` × `depth` ground rectangle at `origin`
    /// using the standard [`CELL`] resolution.
    pub fn new(origin: Vec2, width: f32, depth: f32) -> Self {
        Self::with_cell_size(origin, width, depth, CELL)
    }

    /// Allocate a field with an explicit cell size (world units per cell).
    pub fn with_cell_size(origin: Vec2, width: f32, depth: f32, cell_size: f32) -> Self {
        let cell_size = if cell_size.is_finite() && cell_size > 0. {
            cell_size
        } else {
            CELL
        };
        let dim = |span: f32| {
            if span.is_finite() && span > 0. {
                ((span / cell_size).ceil() as usize).max(1)
            } else {
                1
            }
        };
        let cols = dim(width);
        let rows = dim(depth);
        let len = cols * rows;
        let origin = if origin.is_finite() {
            origin
        } else {
            Vec2::ZERO
        };
        Self {
            origin,
            cell_size,
            cols,
            rows,
            wind_x: vec![0.; len],
            wind_z: vec![0.; len],
            heat: vec![0.; len],
            moisture: vec![0.; len],
            pressure: vec![0.; len],
            disturbance: vec![0.; len],
            scorch: vec![0.; len],
            snow_compression: vec![0.; len],
            material: vec![Material::Soil; len],
            active_cells: Vec::new(),
            scheduled: vec![0; len],
            scratch_frontier: Vec::new(),
            frontier_mark: vec![0; len],
            ambient_wind: Vec2::ZERO,
            rainfall: 0.,
            climate: Climate::default(),
        }
    }

    /// Grid dimensions as `(cols, rows)`.
    pub fn dimensions(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }

    /// Number of cells currently tracked in the sparse active list.
    pub fn active_cell_count(&self) -> usize {
        self.active_cells.len()
    }

    /// Set the ambient background wind (world units / second).
    pub fn set_ambient_wind(&mut self, wind: Vec2) {
        self.ambient_wind = if wind.is_finite() { wind } else { Vec2::ZERO };
    }

    /// Current global rainfall intensity in `0..=1`.
    pub fn rainfall(&self) -> f32 {
        self.rainfall
    }

    /// Assign surface materials from a ground-plane classifier. Water cells
    /// start permanently saturated without occupying the active list.
    pub fn set_materials(&mut self, mut material_at: impl FnMut(Vec2) -> Material) {
        for row in 0..self.rows {
            for col in 0..self.cols {
                let idx = row * self.cols + col;
                let mat = material_at(self.cell_center(col, row));
                self.material[idx] = mat;
                if mat == Material::Water {
                    self.moisture[idx] = 1.;
                    self.heat[idx] = 0.;
                    self.scorch[idx] = 0.;
                    self.snow_compression[idx] = 0.;
                }
            }
        }
        self.climate = Climate::from_materials(&self.material);
    }

    /// Return the material installed in the cell containing `pos`, if in bounds.
    pub fn material_at(&self, pos: Vec2) -> Option<Material> {
        let (col, row) = self.cell_coords(pos)?;
        Some(self.material[row * self.cols + col])
    }

    /// Continuous bilinear sample at ground coordinate `pos`. Returns the
    /// neutral ambient state for out-of-bounds or non-finite coordinates.
    pub fn sample(&self, pos: Vec2) -> FieldSample {
        if self.cell_coords(pos).is_none() {
            return self.ambient_sample();
        }

        let g = (pos - self.origin) / self.cell_size - 0.5;
        let base = g.floor();
        let f = g - base;
        let c0 = clamp_axis(base.x, self.cols);
        let c1 = clamp_axis(base.x + 1., self.cols);
        let r0 = clamp_axis(base.y, self.rows);
        let r1 = clamp_axis(base.y + 1., self.rows);
        let i00 = r0 * self.cols + c0;
        let i10 = r0 * self.cols + c1;
        let i01 = r1 * self.cols + c0;
        let i11 = r1 * self.cols + c1;

        let bilerp = |ch: &[f32]| {
            let top = ch[i00] + (ch[i10] - ch[i00]) * f.x;
            let bottom = ch[i01] + (ch[i11] - ch[i01]) * f.x;
            top + (bottom - top) * f.y
        };

        let wind = saturate_vec2(
            self.ambient_wind + Vec2::new(bilerp(&self.wind_x), bilerp(&self.wind_z)),
            WIND_CAP,
        );
        let moisture = bilerp(&self.moisture).clamp(0., 1.);
        FieldSample {
            wind,
            heat: soft_sat(bilerp(&self.heat), HEAT_CAP),
            moisture,
            pressure: soft_sat(bilerp(&self.pressure), PRESSURE_CAP),
            disturbance: soft_sat(bilerp(&self.disturbance), DISTURBANCE_CAP),
            scorch: soft_sat(bilerp(&self.scorch), SCORCH_CAP),
            snow_compression: soft_sat(bilerp(&self.snow_compression), SNOW_COMPRESSION_CAP),
            foliage_bend: foliage_bend_from(wind, moisture),
        }
    }

    fn ambient_sample(&self) -> FieldSample {
        let wind = saturate_vec2(self.ambient_wind, WIND_CAP);
        FieldSample {
            wind,
            foliage_bend: foliage_bend_from(wind, 0.),
            ..Default::default()
        }
    }

    #[inline]
    fn cell_coords(&self, pos: Vec2) -> Option<(usize, usize)> {
        if !pos.is_finite() || self.material.is_empty() {
            return None;
        }
        let cell = ((pos - self.origin) / self.cell_size).floor();
        if cell.x < 0. || cell.y < 0. || cell.x >= self.cols as f32 || cell.y >= self.rows as f32 {
            return None;
        }
        Some((cell.x as usize, cell.y as usize))
    }

    /// Inclusive `(c0, r0, c1, r1)` grid bounds covering `center ± reach`, or
    /// `None` when the square lies entirely outside the grid.
    #[inline]
    fn clamped_bounds(&self, center: Vec2, reach: f32) -> Option<(usize, usize, usize, usize)> {
        if self.material.is_empty() {
            return None;
        }
        let lo = ((center - reach - self.origin) / self.cell_size).floor();
        let hi = ((center + reach - self.origin) / self.cell_size).floor();
        if hi.x < 0. || hi.y < 0. || lo.x >= self.cols as f32 || lo.y >= self.rows as f32 {
            return None;
        }
        Some((
            lo.x.max(0.) as usize,
            lo.y.max(0.) as usize,
            (hi.x as usize).min(self.cols - 1),
            (hi.y as usize).min(self.rows - 1),
        ))
    }

    #[inline]
    fn cell_center(&self, col: usize, row: usize) -> Vec2 {
        self.origin + Vec2::new(col as f32 + 0.5, row as f32 + 0.5) * self.cell_size
    }

    #[inline]
    fn schedule(&mut self, idx: usize) {
        if self.scheduled[idx] == 0 {
            self.scheduled[idx] = 1;
            self.active_cells.push(idx as u32);
        }
    }
}
