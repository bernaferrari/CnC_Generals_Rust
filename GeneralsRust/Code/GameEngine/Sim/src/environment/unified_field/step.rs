//! Impulse deposition, cross-channel coupling, and sparse active-cell stepping.

use crate::material::Material;
use glam::{Vec2, Vec3};

use super::{HEAT_CAP, SurfaceMaterialProps, UnifiedWorldField, WorldImpulse, soft_sat};

/// Half-life constants for deterministic exponential decay (seconds).
const WIND_HALF_LIFE: f32 = 1.5;
const PRESSURE_HALF_LIFE: f32 = 0.8;
const HEAT_HALF_LIFE: f32 = 6.;
const DISTURBANCE_HALF_LIFE: f32 = 3.;
const SCORCH_HALF_LIFE: f32 = 240.;
const SNOW_COMPRESSION_HALF_LIFE: f32 = 120.;

/// Seconds for a fully porous, unheated surface to dry from saturated.
const DRY_SECONDS: f32 = 90.;
/// Seconds for a fully hot snow cell to melt into slush.
const MELT_SECONDS: f32 = 3.;
/// Seconds for full rainfall intensity to soak a surface by +1.
const RAIN_SOAK_SECONDS: f32 = 20.;

/// Below this magnitude a decaying channel snaps to zero so quiet cells retire.
const ACTIVE_EPSILON: f32 = 1.0e-4;

/// Scaling factors converting typed impulses into field channel units.
const BLAST_WIND_SCALE: f32 = 18.;
const ROTOR_WIND_SCALE: f32 = 12.;
const FIRE_INFLOW_SCALE: f32 = 4.;
const PRESSURE_GRADIENT_PUSH: f32 = 28.;
const TRACK_DISTURB_SCALE: f32 = 0.45;
const TRACK_SNOW_SCALE: f32 = 0.55;
const IMPACT_ENERGY_REF: f32 = 500.;

#[inline]
fn snap_zero(v: &mut f32) {
    if v.abs() < ACTIVE_EPSILON {
        *v = 0.;
    }
}

#[inline]
fn non_neg_finite(v: f32) -> f32 {
    if v.is_finite() { v.max(0.) } else { 0. }
}

#[inline]
fn is_valid_disc(pos: Vec3, radius: f32) -> bool {
    pos.is_finite() && radius.is_finite() && radius > 0.
}

#[derive(Clone, Copy)]
struct DecayFactors {
    wind: f32,
    pressure: f32,
    heat: f32,
    disturbance: f32,
    scorch: f32,
    snow_compression: f32,
}

impl DecayFactors {
    fn for_dt(dt: f32) -> Self {
        Self {
            wind: 0.5_f32.powf(dt / WIND_HALF_LIFE),
            pressure: 0.5_f32.powf(dt / PRESSURE_HALF_LIFE),
            heat: 0.5_f32.powf(dt / HEAT_HALF_LIFE),
            disturbance: 0.5_f32.powf(dt / DISTURBANCE_HALF_LIFE),
            scorch: 0.5_f32.powf(dt / SCORCH_HALF_LIFE),
            snow_compression: 0.5_f32.powf(dt / SNOW_COMPRESSION_HALF_LIFE),
        }
    }
}

#[derive(Clone, Copy)]
struct DiscPoint {
    idx: usize,
    mat: Material,
    /// Quartic smooth falloff `(1 - r²)²` in `(0, 1]`.
    weight: f32,
    /// Normalized radial distance `r / radius` in `[0, 1)`.
    r_norm: f32,
    /// Unit outward vector on the ground plane, or `Vec2::ZERO` at the center.
    radial: Vec2,
}

impl UnifiedWorldField {
    /// Publish one typed physical impulse onto the field. Superposition across
    /// overlapping impulses is additive per cell and smoothly soft-saturated on
    /// read, keeping results symmetric regardless of publish order.
    pub fn publish(&mut self, impulse: WorldImpulse) {
        match impulse {
            WorldImpulse::RotorDownwash {
                pos,
                radius,
                thrust,
                yaw_swirl,
            } => self.apply_rotor_downwash(pos, radius, thrust, yaw_swirl),
            WorldImpulse::BlastWave {
                pos,
                radius,
                peak_pressure,
                heat,
                ejecta,
            } => self.apply_blast_wave(pos, radius, peak_pressure, heat, ejecta),
            WorldImpulse::VehicleTrack {
                pos,
                forward,
                width,
                weight,
                slip,
            } => self.apply_vehicle_track(pos, forward, width, weight, slip),
            WorldImpulse::FirePlume {
                pos,
                radius,
                heat,
                soot,
            } => self.apply_fire_plume(pos, radius, heat, soot),
            WorldImpulse::Rainfall { intensity } => {
                self.rainfall = non_neg_finite(intensity).min(1.);
            }
            WorldImpulse::ImpactShock {
                pos,
                velocity,
                mass,
                radius,
            } => self.apply_impact_shock(pos, velocity, mass, radius),
        }
    }

    /// Publish a batch of impulses in sequence.
    pub fn publish_all(&mut self, impulses: impl IntoIterator<Item = WorldImpulse>) {
        for impulse in impulses {
            self.publish(impulse);
        }
    }

    /// Advance coupled field dynamics by `dt` seconds deterministically.
    /// Quiet ticks with no rainfall touch only `active_cells` (O(active)).
    pub fn step(&mut self, dt: f32) {
        if !(dt.is_finite() && dt > 0.) || self.material.is_empty() {
            return;
        }

        // Phase 1: pressure gradients push wind outward symmetrically.
        self.step_pressure_gradients(dt);

        // Phase 2: coupled thermal, moisture, snow, wind, pressure, and churn decay.
        let rain = self.rainfall;
        let drying = if rain > 0. { 1. } else { self.climate.drying() };
        let decay = DecayFactors::for_dt(dt);

        if rain > 0. {
            for idx in 0..self.material.len() {
                if self.evolve_cell(idx, dt, rain, drying, decay) {
                    self.schedule(idx);
                }
            }
            return;
        }

        let mut cursor = 0;
        while cursor < self.active_cells.len() {
            let idx = self.active_cells[cursor] as usize;
            if self.evolve_cell(idx, dt, rain, drying, decay) {
                cursor += 1;
            } else {
                self.scheduled[idx] = 0;
                self.active_cells.swap_remove(cursor);
            }
        }
    }

    /// Gather reads immutable `pressure`, so output is independent of active order.
    fn step_pressure_gradients(&mut self, dt: f32) {
        if self.active_cells.is_empty() {
            return;
        }
        let cols = self.cols;
        let rows = self.rows;
        for n in 0..self.active_cells.len() {
            let idx = self.active_cells[n] as usize;
            if self.pressure[idx] > 0. {
                self.mark_neighborhood(idx);
            }
        }

        let accel_dt = dt.min(0.25) * PRESSURE_GRADIENT_PUSH;
        let inv_two_dx = 0.5 / self.cell_size;
        for n in 0..self.scratch_frontier.len() {
            let idx = self.scratch_frontier[n] as usize;
            let col = idx % cols;
            let row = idx / cols;
            let p_l = self.pressure[row * cols + col.saturating_sub(1)];
            let p_r = self.pressure[row * cols + (col + 1).min(cols - 1)];
            let p_d = self.pressure[row.saturating_sub(1) * cols + col];
            let p_u = self.pressure[(row + 1).min(rows - 1) * cols + col];
            let push = Vec2::new(p_l - p_r, p_d - p_u) * (inv_two_dx * accel_dt);
            if push.x != 0. || push.y != 0. {
                self.add_wind(idx, push);
                self.schedule(idx);
            }
        }
        for idx in self.scratch_frontier.drain(..) {
            self.frontier_mark[idx as usize] = 0;
        }
    }

    fn evolve_cell(
        &mut self,
        idx: usize,
        dt: f32,
        rain: f32,
        drying: f32,
        k: DecayFactors,
    ) -> bool {
        let mat = self.material[idx];
        self.wind_x[idx] *= k.wind;
        self.wind_z[idx] *= k.wind;
        self.pressure[idx] *= k.pressure;
        snap_zero(&mut self.wind_x[idx]);
        snap_zero(&mut self.wind_z[idx]);
        snap_zero(&mut self.pressure[idx]);

        if mat == Material::Water {
            self.moisture[idx] = 1.;
            self.heat[idx] = 0.;
            self.scorch[idx] = 0.;
            self.snow_compression[idx] = 0.;
            self.disturbance[idx] *= k.disturbance;
            snap_zero(&mut self.disturbance[idx]);
            return self.wind_x[idx] != 0.
                || self.wind_z[idx] != 0.
                || self.pressure[idx] != 0.
                || self.disturbance[idx] != 0.;
        }

        let props = SurfaceMaterialProps::from_material(mat);
        let wet = self.moisture[idx];
        let mut h = self.heat[idx];
        if h != 0. {
            h *= k.heat.powf(1. + 2. * wet + 3. * rain);
            snap_zero(&mut h);
            self.heat[idx] = h;
        }
        let heat_eff = soft_sat(h, HEAT_CAP);
        let dry =
            drying * dt / DRY_SECONDS * (1.15 - props.porosity) * (1. + 4. * heat_eff.min(1.5));

        let mut melt = 0.;
        if props.snow_depth_factor > 0. && h > 0. {
            let melt_rate = dt / MELT_SECONDS * heat_eff.min(1.5);
            let comp_melted = self.snow_compression[idx] * (melt_rate * 1.5).min(1.);
            self.snow_compression[idx] = (self.snow_compression[idx] - comp_melted).max(0.);
            melt = melt_rate + comp_melted * 0.5;
        }
        self.moisture[idx] = (wet - dry + melt + rain * dt / RAIN_SOAK_SECONDS).clamp(0., 1.);
        snap_zero(&mut self.moisture[idx]);

        self.snow_compression[idx] *= k.snow_compression;
        snap_zero(&mut self.snow_compression[idx]);

        if self.disturbance[idx] != 0. {
            self.disturbance[idx] *= k.disturbance.powf(1. + self.moisture[idx] + 2. * rain);
            snap_zero(&mut self.disturbance[idx]);
        }
        if self.scorch[idx] != 0. {
            self.scorch[idx] *= k.scorch;
            snap_zero(&mut self.scorch[idx]);
        }

        self.wind_x[idx] != 0.
            || self.wind_z[idx] != 0.
            || self.heat[idx] != 0.
            || self.moisture[idx] != 0.
            || self.pressure[idx] != 0.
            || self.disturbance[idx] != 0.
            || self.scorch[idx] != 0.
            || self.snow_compression[idx] != 0.
    }

    #[inline]
    fn add_wind(&mut self, idx: usize, wind: Vec2) {
        self.wind_x[idx] += wind.x;
        self.wind_z[idx] += wind.y;
    }

    #[inline]
    fn mark_frontier(&mut self, idx: usize) {
        if self.frontier_mark[idx] == 0 {
            self.frontier_mark[idx] = 1;
            self.scratch_frontier.push(idx as u32);
        }
    }

    fn mark_neighborhood(&mut self, idx: usize) {
        let col = idx % self.cols;
        let row = idx / self.cols;
        self.mark_frontier(idx);
        if col > 0 {
            self.mark_frontier(idx - 1);
        }
        if col + 1 < self.cols {
            self.mark_frontier(idx + 1);
        }
        if row > 0 {
            self.mark_frontier(idx - self.cols);
        }
        if row + 1 < self.rows {
            self.mark_frontier(idx + self.cols);
        }
    }

    fn apply_rotor_downwash(&mut self, pos: Vec3, radius: f32, thrust: f32, yaw_swirl: f32) {
        if !is_valid_disc(pos, radius) || !thrust.is_finite() || thrust <= 0. {
            return;
        }
        let swirl_coeff = if yaw_swirl.is_finite() { yaw_swirl } else { 0. };
        let height_atten = (1. - pos.y.max(0.) / (radius * 2.5)).clamp(0., 1.);
        if height_atten <= 0. {
            return;
        }
        self.for_each_in_disc(Vec2::new(pos.x, pos.z), radius, |field, pt| {
            let w = pt.weight * height_atten;
            let tangent = Vec2::new(-pt.radial.y, pt.radial.x);
            let wind = (pt.radial * (ROTOR_WIND_SCALE * pt.r_norm)
                + tangent * (swirl_coeff * pt.r_norm))
                * (thrust * w);
            field.add_wind(pt.idx, wind);
            field.pressure[pt.idx] += thrust * w;
            let soft = if pt.mat == Material::Water {
                1.
            } else {
                SurfaceMaterialProps::from_material(pt.mat).softness()
            };
            field.disturbance[pt.idx] += thrust * w * soft;
            true
        });
    }

    fn apply_blast_wave(
        &mut self,
        pos: Vec3,
        radius: f32,
        peak_pressure: f32,
        heat: f32,
        ejecta: f32,
    ) {
        if !is_valid_disc(pos, radius) {
            return;
        }
        let p_in = non_neg_finite(peak_pressure);
        let h_in = non_neg_finite(heat);
        let e_in = non_neg_finite(ejecta);
        if p_in == 0. && h_in == 0. && e_in == 0. {
            return;
        }
        let h_atten = 1. / (1. + pos.y.max(0.) / radius);
        self.for_each_in_disc(Vec2::new(pos.x, pos.z), radius, |field, pt| {
            let wf = pt.weight * h_atten;
            field.pressure[pt.idx] += p_in * wf;
            let wind = pt.radial * (p_in * BLAST_WIND_SCALE * wf * (0.35 + 0.65 * pt.r_norm));
            field.add_wind(pt.idx, wind);
            if pt.mat == Material::Water {
                field.disturbance[pt.idx] += (p_in * 0.5 + e_in) * wf;
            } else {
                let props = SurfaceMaterialProps::from_material(pt.mat);
                field.heat[pt.idx] += h_in * wf * pt.weight;
                field.disturbance[pt.idx] += e_in * wf * (0.3 + 0.7 * props.softness());
                field.scorch[pt.idx] += (0.5 * h_in + 0.3 * p_in).min(2.)
                    * wf
                    * pt.weight
                    * (1. - 0.3 * props.hardness);
            }
            true
        });
    }

    fn apply_vehicle_track(
        &mut self,
        pos: Vec3,
        forward: Vec2,
        width: f32,
        weight: f32,
        slip: f32,
    ) {
        if !pos.is_finite()
            || !forward.is_finite()
            || !width.is_finite()
            || width <= 0.
            || !weight.is_finite()
            || weight <= 0.
        {
            return;
        }
        let slip_clamped = non_neg_finite(slip);
        let radius = (width * 0.5).max(self.cell_size * 0.25);
        let small = ((self.cell_size - radius) / (self.cell_size * 0.5)).clamp(0., 1.);
        let reach = radius.max(self.cell_size);
        let center = Vec2::new(pos.x, pos.z);
        let Some((c0, r0, c1, r1)) = self.clamped_bounds(center, reach) else {
            return;
        };
        let forward_unit = forward.normalize_or_zero();
        let effort = weight * (0.35 + slip_clamped);
        let r2_max = radius * radius;
        for row in r0..=r1 {
            for col in c0..=c1 {
                let point = self.cell_center(col, row);
                let mut w = 0.;
                if small < 1. {
                    let d2 = point.distance_squared(center) / r2_max;
                    if d2 < 1. {
                        let env = 1. - d2;
                        w = env * env;
                    }
                }
                if small > 0. {
                    let axis =
                        (Vec2::ONE - (point - center).abs() / self.cell_size).max(Vec2::ZERO);
                    w += small * (axis.x * axis.y - w);
                }
                if w <= 0. {
                    continue;
                }
                let idx = row * self.cols + col;
                let mat = self.material[idx];
                if mat == Material::Water {
                    self.disturbance[idx] += effort * w * 0.25;
                } else {
                    let props = SurfaceMaterialProps::from_material(mat);
                    self.disturbance[idx] +=
                        effort * w * (0.2 + 0.8 * props.softness()) * TRACK_DISTURB_SCALE;
                    if props.snow_depth_factor > 0. {
                        self.snow_compression[idx] += weight
                            * (0.6 + 0.4 * slip_clamped)
                            * props.snow_depth_factor
                            * w
                            * TRACK_SNOW_SCALE;
                    }
                    self.add_wind(idx, -forward_unit * (effort * w * 0.5));
                }
                self.schedule(idx);
            }
        }
    }

    fn apply_fire_plume(&mut self, pos: Vec3, radius: f32, heat: f32, soot: f32) {
        if !is_valid_disc(pos, radius) {
            return;
        }
        let h_in = non_neg_finite(heat);
        let s_in = non_neg_finite(soot);
        if h_in == 0. && s_in == 0. {
            return;
        }
        let h_atten = 1. / (1. + pos.y.max(0.) / radius);
        self.for_each_in_disc(Vec2::new(pos.x, pos.z), radius, |field, pt| {
            if pt.mat == Material::Water {
                return false;
            }
            let wf = pt.weight * h_atten;
            let props = SurfaceMaterialProps::from_material(pt.mat);
            field.heat[pt.idx] += h_in * wf;
            field.scorch[pt.idx] += s_in * wf * (1. - 0.3 * props.hardness);
            if pt.r_norm > 1.0e-5 {
                let inward = -pt.radial * (h_in * wf * FIRE_INFLOW_SCALE);
                field.add_wind(pt.idx, inward);
            }
            true
        });
    }

    fn apply_impact_shock(&mut self, pos: Vec3, velocity: Vec3, mass: f32, radius: f32) {
        if !is_valid_disc(pos, radius) || !velocity.is_finite() || !mass.is_finite() || mass <= 0. {
            return;
        }
        let speed_sq = velocity.length_squared();
        if speed_sq <= 0. {
            return;
        }
        let energy = (0.5 * mass * speed_sq / IMPACT_ENERGY_REF).sqrt().min(4.);
        let horiz_bias = Vec2::new(velocity.x, velocity.z).normalize_or_zero();
        self.for_each_in_disc(Vec2::new(pos.x, pos.z), radius, |field, pt| {
            field.pressure[pt.idx] += energy * pt.weight;
            let wind = (pt.radial * 0.75 + horiz_bias * 0.25)
                * (energy * BLAST_WIND_SCALE * 0.6 * pt.weight);
            field.add_wind(pt.idx, wind);
            if pt.mat == Material::Water {
                field.disturbance[pt.idx] += energy * pt.weight;
            } else {
                let props = SurfaceMaterialProps::from_material(pt.mat);
                field.disturbance[pt.idx] += energy * pt.weight * (0.25 + 0.75 * props.softness());
                if props.snow_depth_factor > 0. {
                    field.snow_compression[pt.idx] +=
                        energy * pt.weight * 0.4 * props.snow_depth_factor;
                }
            }
            true
        });
    }

    fn for_each_in_disc(
        &mut self,
        center: Vec2,
        radius: f32,
        mut apply: impl FnMut(&mut Self, DiscPoint) -> bool,
    ) {
        let Some((c0, r0, c1, r1)) = self.clamped_bounds(center, radius) else {
            return;
        };
        let r2_max = radius * radius;
        for row in r0..=r1 {
            for col in c0..=c1 {
                let delta = self.cell_center(col, row) - center;
                let dist_sq = delta.length_squared();
                if dist_sq >= r2_max {
                    continue;
                }
                let r2 = dist_sq / r2_max;
                if r2 >= 1. {
                    continue;
                }
                let env = 1. - r2;
                let r_norm = r2.sqrt();
                let radial = if r_norm > 1.0e-5 {
                    (delta / radius) / r_norm
                } else {
                    Vec2::ZERO
                };
                let idx = row * self.cols + col;
                let pt = DiscPoint {
                    idx,
                    mat: self.material[idx],
                    weight: env * env,
                    r_norm,
                    radial,
                };
                if apply(self, pt) {
                    self.schedule(idx);
                }
            }
        }
    }
}
