//! Decoupled 30 Hz simulation / 120+ Hz presentation interpolation and
//! 8.33 ms frame-pacing budget monitor.
//!
//! This module is owned strictly by presentation / client code:
//! - It never mutates simulation state.
//! - It never reads or advances RNG.
//! - It introduces zero process statics, TLS, or interior-mutable globals.
//! - Steady-state tick swaps, interpolation queries, batch merges, and budget
//!   reporting perform zero heap allocations.

use crate::game_logic::ObjectId;
use glam::Vec3;

mod budget;
#[cfg(test)]
mod tests;

pub use budget::{
    BudgetReport, DEFAULT_BUDGET_HISTORY, FrameBudgetMonitor, FramePassBudget, FramePassDeltas,
    FramePassTimings, TARGET_FRAME_BUDGET_MS,
};

/// Default authoritative simulation rate (Hz).
pub const DEFAULT_SIM_HZ: f64 = 30.0;

/// Default fixed simulation timestep in seconds (`1.0 / 30.0`).
pub const DEFAULT_FIXED_DT: f64 = 1.0 / DEFAULT_SIM_HZ;

/// Default maximum simulation catch-up steps executed in a single rendered frame.
pub const DEFAULT_MAX_STEPS_PER_FRAME: u32 = 5;

/// Default squared world-space displacement above which pose interpolation
/// snaps directly to the latest simulation pose (100 world units = 10 cells).
pub const DEFAULT_TELEPORT_THRESHOLD_SQ: f32 = 10_000.0;

/// Clamps an interpolation factor into `[0.0, 1.0]` without extrapolation.
///
/// Non-finite values fail safe: `NaN` and `-inf` map to `0.0`, while `+inf`
/// maps to `1.0`. `-0.0` normalizes to `+0.0`.
#[inline]
pub fn clamp_alpha(alpha: f32) -> f32 {
    if !alpha.is_finite() {
        return if alpha == f32::INFINITY { 1.0 } else { 0.0 };
    }
    alpha.clamp(0.0, 1.0) + 0.0
}

/// Wraps an angle in radians into `(-π, π]`.
///
/// Non-finite inputs return `0.0`. Reduction uses `f64` so large accumulated
/// headings preserve precision near the branch cut.
#[inline]
pub fn wrap_angle_pi(angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    let pi = std::f64::consts::PI;
    let tau = std::f64::consts::TAU;
    let mut wrapped = (f64::from(angle) + pi).rem_euclid(tau) - pi;
    if wrapped <= -pi {
        wrapped = pi;
    }
    wrapped as f32
}

/// Interpolates between two angles in radians along the shortest arc.
///
/// `t` is clamped into `[0.0, 1.0]` via [`clamp_alpha`]. Exact endpoint calls
/// return `a` (`t == 0.0`) or `b` (`t == 1.0`) without rounding drift; interior
/// samples wrap into `(-π, π]`.
#[inline]
pub fn lerp_angle_shortest(a: f32, b: f32, t: f32) -> f32 {
    let t = clamp_alpha(t);
    if !b.is_finite() {
        return 0.0;
    }
    if !a.is_finite() {
        return wrap_angle_pi(b);
    }
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return b;
    }
    let delta = wrap_angle_pi(b - a);
    wrap_angle_pi(a + delta * t)
}

#[inline]
fn sanitize_teleport_threshold_sq(threshold_sq: f32) -> f32 {
    if threshold_sq.is_nan() || threshold_sq < 0.0 {
        DEFAULT_TELEPORT_THRESHOLD_SQ
    } else {
        threshold_sq
    }
}

#[inline]
fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() { scale } else { 1.0 }
}

/// Compact immutable per-object render pose sampled after a completed logic tick.
///
/// All angular fields are stored in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseSample {
    /// World-space position (Y-up engine coordinates).
    pub position: Vec3,
    /// Hull yaw heading in radians.
    pub yaw: f32,
    /// Hull pitch angle in radians.
    pub pitch: f32,
    /// Hull roll angle in radians.
    pub roll: f32,
    /// Uniform render scale factor (defaults to `1.0`).
    pub scale: f32,
    /// Simulation / navigation layer id; changes trigger an immediate snap.
    pub layer: u8,
    /// Lifetime generation for slot reuse / respawn detection; changes snap.
    pub epoch: u32,
    /// Primary turret yaw relative to hull in radians.
    pub turret_yaw: f32,
    /// Primary barrel/turret pitch in radians.
    pub barrel_pitch: f32,
}

impl Default for PoseSample {
    #[inline]
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            layer: 0,
            epoch: 0,
            turret_yaw: 0.0,
            barrel_pitch: 0.0,
        }
    }
}

impl PoseSample {
    /// Projects a frozen [`super::RenderableObject`] into a compact pose sample.
    ///
    /// Converts `turret_angle_deg` and `turret_pitch_deg` from degrees to radians
    /// and maps `orientation` to `yaw` and `float_pitch` to `pitch`.
    #[inline]
    pub fn from_renderable(ro: &super::RenderableObject, layer: u8, epoch: u32) -> Self {
        Self {
            position: ro.position,
            yaw: ro.orientation,
            pitch: ro.float_pitch,
            roll: 0.0,
            scale: sanitize_scale(ro.mesh_scale),
            layer,
            epoch,
            turret_yaw: ro.turret_angle_deg.to_radians(),
            barrel_pitch: ro.turret_pitch_deg.to_radians(),
        }
    }

    /// Projects a frozen [`super::UnitRenderInput`] into a compact pose sample.
    #[inline]
    pub fn from_unit_render_input(input: &super::UnitRenderInput, layer: u8, epoch: u32) -> Self {
        Self {
            position: input.position,
            yaw: input.orientation,
            pitch: input.float_pitch,
            roll: 0.0,
            scale: sanitize_scale(input.mesh_scale),
            layer,
            epoch,
            turret_yaw: input.turret_angle_deg.to_radians(),
            barrel_pitch: input.turret_pitch_deg.to_radians(),
        }
    }

    /// Returns `true` when interpolating from `self` to `current` must snap
    /// directly to `current` (layer change, epoch change, non-finite position,
    /// or displacement exceeding `teleport_threshold_sq`).
    #[inline]
    pub fn should_snap(&self, current: &Self, teleport_threshold_sq: f32) -> bool {
        if self.layer != current.layer || self.epoch != current.epoch {
            return true;
        }
        let disp_sq = self.position.distance_squared(current.position);
        !disp_sq.is_finite() || disp_sq > teleport_threshold_sq
    }

    /// Interpolates from `self` (previous tick) toward `current` (latest tick)
    /// using clamped `alpha` in `[0.0, 1.0]`, shortest-arc angles, and snap guards.
    ///
    /// Snap guards are evaluated before the `alpha == 0.0` fast path so a
    /// respawned or teleported object never flashes at its old location.
    #[inline]
    pub fn interpolate_to(&self, current: &Self, alpha: f32, teleport_threshold_sq: f32) -> Self {
        if self.should_snap(current, teleport_threshold_sq) {
            return *current;
        }
        let t = clamp_alpha(alpha);
        if t == 0.0 {
            return *self;
        }
        if t == 1.0 {
            return *current;
        }
        let scale = if self.scale.is_finite() && current.scale.is_finite() {
            self.scale + (current.scale - self.scale) * t
        } else {
            current.scale
        };
        Self {
            position: self.position.lerp(current.position, t),
            yaw: lerp_angle_shortest(self.yaw, current.yaw, t),
            pitch: lerp_angle_shortest(self.pitch, current.pitch, t),
            roll: lerp_angle_shortest(self.roll, current.roll, t),
            scale,
            layer: current.layer,
            epoch: current.epoch,
            turret_yaw: lerp_angle_shortest(self.turret_yaw, current.turret_yaw, t),
            barrel_pitch: lerp_angle_shortest(self.barrel_pitch, current.barrel_pitch, t),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PoseEntry {
    id: ObjectId,
    pose: PoseSample,
}

/// Double-buffered presentation pose interpolator between two completed 30 Hz
/// simulation ticks.
///
/// Entries are kept strictly sorted by [`ObjectId`] so single lookups are
/// `O(log N)` and batch merges ([`Self::interpolate_all`]) run as a cache-friendly
/// two-pointer `O(P + C)` pass in deterministic [`ObjectId`] order with zero
/// steady-state heap allocations.
#[derive(Debug, Clone)]
pub struct PresentationInterpolator {
    previous: Vec<PoseEntry>,
    current: Vec<PoseEntry>,
    previous_frame: Option<u32>,
    current_frame: Option<u32>,
    teleport_threshold_sq: f32,
}

impl Default for PresentationInterpolator {
    fn default() -> Self {
        Self::new(DEFAULT_TELEPORT_THRESHOLD_SQ)
    }
}

impl PresentationInterpolator {
    /// Creates an empty interpolator with the given squared teleport snap threshold.
    ///
    /// Negative or `NaN` thresholds fall back to [`DEFAULT_TELEPORT_THRESHOLD_SQ`];
    /// `+inf` disables distance-based snapping while preserving layer/epoch snaps.
    pub fn new(teleport_threshold_sq: f32) -> Self {
        Self {
            previous: Vec::new(),
            current: Vec::new(),
            previous_frame: None,
            current_frame: None,
            teleport_threshold_sq: sanitize_teleport_threshold_sq(teleport_threshold_sq),
        }
    }

    /// Creates an interpolator with pre-allocated previous and current buffers.
    pub fn with_capacity(capacity: usize, teleport_threshold_sq: f32) -> Self {
        Self {
            previous: Vec::with_capacity(capacity),
            current: Vec::with_capacity(capacity),
            previous_frame: None,
            current_frame: None,
            teleport_threshold_sq: sanitize_teleport_threshold_sq(teleport_threshold_sq),
        }
    }

    /// Clears both pose buffers and frame tags while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.previous.clear();
        self.current.clear();
        self.previous_frame = None;
        self.current_frame = None;
    }

    /// Promotes the current buffer to previous and clears the incoming buffer
    /// without reallocating.
    pub fn begin_logic_tick(&mut self, frame: u32) {
        std::mem::swap(&mut self.previous, &mut self.current);
        self.current.clear();
        self.previous_frame = self.current_frame;
        self.current_frame = Some(frame);
    }

    /// Records the latest completed simulation pose for `id`.
    ///
    /// Ascending `ObjectId` order (the standard roster iteration order) runs in
    /// amortized `O(1)` with zero shifts. Duplicate IDs overwrite the previous
    /// sample for the same tick; out-of-order inserts maintain sorted order.
    pub fn record_pose(&mut self, id: ObjectId, pose: PoseSample) {
        if let Some(last) = self.current.last_mut() {
            if id > last.id {
                self.current.push(PoseEntry { id, pose });
                return;
            }
            if id == last.id {
                last.pose = pose;
                return;
            }
            match self.current.binary_search_by_key(&id, |entry| entry.id) {
                Ok(idx) => self.current[idx].pose = pose,
                Err(idx) => self.current.insert(idx, PoseEntry { id, pose }),
            }
        } else {
            self.current.push(PoseEntry { id, pose });
        }
    }

    /// Computes the interpolated pose for `id` at clamped `alpha` in `[0.0, 1.0]`.
    ///
    /// Returns `None` when `id` is absent from the latest committed tick, and
    /// returns the committed pose directly when `id` is newly spawned (absent
    /// from the previous tick).
    pub fn interpolate_pose(&self, id: ObjectId, alpha: f32) -> Option<PoseSample> {
        let curr_idx = self
            .current
            .binary_search_by_key(&id, |entry| entry.id)
            .ok()?;
        let curr = &self.current[curr_idx].pose;
        let Ok(prev_idx) = self.previous.binary_search_by_key(&id, |entry| entry.id) else {
            return Some(*curr);
        };
        let prev = &self.previous[prev_idx].pose;
        Some(prev.interpolate_to(curr, alpha, self.teleport_threshold_sq))
    }

    /// Writes interpolated poses for all objects in the latest tick into `out`
    /// in deterministic ascending [`ObjectId`] order.
    ///
    /// Reuses `out`'s existing allocation (`out.clear()`), performing zero heap
    /// allocations once `out.capacity() >= self.current_len()`.
    pub fn interpolate_all(&self, alpha: f32, out: &mut Vec<(ObjectId, PoseSample)>) {
        out.clear();
        let t = clamp_alpha(alpha);
        let prev_slice = self.previous.as_slice();
        let mut prev_idx = 0usize;
        for curr in &self.current {
            while prev_idx < prev_slice.len() && prev_slice[prev_idx].id < curr.id {
                prev_idx += 1;
            }
            let pose = if prev_idx < prev_slice.len() && prev_slice[prev_idx].id == curr.id {
                let prev = &prev_slice[prev_idx].pose;
                prev_idx += 1;
                prev.interpolate_to(&curr.pose, t, self.teleport_threshold_sq)
            } else {
                curr.pose
            };
            out.push((curr.id, pose));
        }
    }

    /// Number of entries in the previous tick buffer.
    #[inline]
    pub fn previous_len(&self) -> usize {
        self.previous.len()
    }

    /// Number of entries in the current tick buffer.
    #[inline]
    pub fn current_len(&self) -> usize {
        self.current.len()
    }

    /// Allocated capacity of the previous tick buffer.
    #[inline]
    pub fn previous_capacity(&self) -> usize {
        self.previous.capacity()
    }

    /// Allocated capacity of the current tick buffer.
    #[inline]
    pub fn current_capacity(&self) -> usize {
        self.current.capacity()
    }

    /// Logic frame tag of the previous tick buffer, if any.
    #[inline]
    pub fn previous_frame(&self) -> Option<u32> {
        self.previous_frame
    }

    /// Logic frame tag of the current tick buffer, if any.
    #[inline]
    pub fn current_frame(&self) -> Option<u32> {
        self.current_frame
    }

    /// Active squared teleport snap threshold.
    #[inline]
    pub fn teleport_threshold_sq(&self) -> f32 {
        self.teleport_threshold_sq
    }

    /// Updates the squared teleport snap threshold.
    ///
    /// Negative or `NaN` values fall back to [`DEFAULT_TELEPORT_THRESHOLD_SQ`].
    #[inline]
    pub fn set_teleport_threshold_sq(&mut self, threshold_sq: f32) {
        self.teleport_threshold_sq = sanitize_teleport_threshold_sq(threshold_sq);
    }
}

/// Fixed-timestep accumulator decoupling 30 Hz simulation ticks from arbitrary
/// presentation refresh rates (30 / 60 / 120 / 144 / 240+ Hz).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TickScheduler {
    /// Fixed simulation step duration in seconds (default `1.0 / 30.0`).
    pub fixed_dt: f64,
    /// Unconsumed elapsed time in seconds awaiting the next simulation step.
    pub accumulator: f64,
    /// Hard cap on simulation steps returned by a single [`Self::advance`] call
    /// to prevent spiral-of-death feedback loops after stalls.
    pub max_steps_per_frame: u32,
}

impl Default for TickScheduler {
    fn default() -> Self {
        Self {
            fixed_dt: DEFAULT_FIXED_DT,
            accumulator: 0.0,
            max_steps_per_frame: DEFAULT_MAX_STEPS_PER_FRAME,
        }
    }
}

impl TickScheduler {
    /// Creates a scheduler with the requested fixed timestep and catch-up cap.
    ///
    /// Invalid timesteps (`<= 0.0` or non-finite) fall back to [`DEFAULT_FIXED_DT`].
    /// `max_steps_per_frame` is clamped to at least `1`.
    pub fn new(fixed_dt: f64, max_steps_per_frame: u32) -> Self {
        let fixed_dt = if fixed_dt.is_finite() && fixed_dt > 0.0 {
            fixed_dt
        } else {
            DEFAULT_FIXED_DT
        };
        Self {
            fixed_dt,
            accumulator: 0.0,
            max_steps_per_frame: max_steps_per_frame.max(1),
        }
    }

    /// Resets the accumulated residual time to zero.
    #[inline]
    pub fn reset(&mut self) {
        self.accumulator = 0.0;
    }

    /// Returns the current clamped interpolation alpha in `[0.0, 1.0]`.
    #[inline]
    pub fn alpha(&self) -> f32 {
        if !self.fixed_dt.is_finite() || self.fixed_dt <= 0.0 {
            return 0.0;
        }
        clamp_alpha((self.accumulator / self.fixed_dt) as f32)
    }

    /// Advances the accumulator by `frame_dt` seconds and returns
    /// `(steps_to_run, interpolation_alpha)`.
    ///
    /// If accumulated time exceeds `fixed_dt * max_steps_per_frame`, execution
    /// clamps to `max_steps_per_frame` and discards the excess backlog so frame
    /// pacing recovers cleanly. Negative or non-finite `frame_dt` values are
    /// ignored.
    pub fn advance(&mut self, frame_dt: f64) -> (u32, f32) {
        if !self.fixed_dt.is_finite() || self.fixed_dt <= 0.0 {
            self.accumulator = 0.0;
            return (0, 0.0);
        }
        if !self.accumulator.is_finite() || self.accumulator < 0.0 {
            self.accumulator = 0.0;
        }
        if frame_dt.is_finite() && frame_dt > 0.0 {
            self.accumulator += frame_dt;
        }

        let max_steps = self.max_steps_per_frame.max(1);
        let max_accum = self.fixed_dt * f64::from(max_steps);
        // Absorb sub-nanosecond IEEE 754 accumulation drift across integer
        // multi-rate divisors (e.g., 144 Hz / 240 Hz summing to 3.0 s at 30 Hz).
        let boundary_eps = self.fixed_dt * 1e-9;

        if self.accumulator + boundary_eps >= max_accum {
            self.accumulator = 0.0;
            return (max_steps, 0.0);
        }

        let mut steps = 0u32;
        while steps < max_steps && self.accumulator + boundary_eps >= self.fixed_dt {
            self.accumulator = (self.accumulator - self.fixed_dt).max(0.0);
            steps += 1;
        }
        if self.accumulator <= boundary_eps {
            self.accumulator = 0.0;
        }

        (steps, self.alpha())
    }
}
