//! Zero-allocation 120 FPS (8.33 ms) GPU frame-pass budget monitor.

/// Target GPU frame budget for 120 FPS presentation (milliseconds).
pub const TARGET_FRAME_BUDGET_MS: f32 = 8.33;

/// Default ring-buffer sample count retained by [`FrameBudgetMonitor`].
pub const DEFAULT_BUDGET_HISTORY: usize = 256;

const PASS_COUNT: usize = 7;

#[inline]
fn sanitize_ms(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

#[inline]
fn sum_ms(values: impl IntoIterator<Item = f32>) -> f32 {
    values
        .into_iter()
        .fold(0.0_f64, |acc, v| acc + f64::from(sanitize_ms(v))) as f32
}

/// Target per-pass GPU budget breakdown (milliseconds) for 120 FPS (8.33 ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FramePassBudget {
    pub terrain_vegetation_ms: f32,
    pub units_buildings_ms: f32,
    pub shadows_ms: f32,
    pub explosions_atmosphere_ms: f32,
    pub lighting_post_ms: f32,
    pub water_ms: f32,
    pub ui_composite_ms: f32,
    pub headroom_ms: f32,
}

impl FramePassBudget {
    /// Canonical 120 FPS (8.33 ms) GPU frame budget breakdown.
    pub const TARGET_120HZ: Self = Self {
        terrain_vegetation_ms: 1.40,
        units_buildings_ms: 1.50,
        shadows_ms: 1.00,
        explosions_atmosphere_ms: 1.50,
        lighting_post_ms: 0.90,
        water_ms: 0.50,
        ui_composite_ms: 0.50,
        headroom_ms: 1.03,
    };

    #[inline]
    fn active_passes(&self) -> [f32; PASS_COUNT] {
        [
            self.terrain_vegetation_ms,
            self.units_buildings_ms,
            self.shadows_ms,
            self.explosions_atmosphere_ms,
            self.lighting_post_ms,
            self.water_ms,
            self.ui_composite_ms,
        ]
    }

    /// Sum of the seven active GPU render pass budgets (7.30 ms for [`Self::TARGET_120HZ`]).
    #[inline]
    pub fn active_budget_ms(&self) -> f32 {
        sum_ms(self.active_passes())
    }

    /// Total target frame budget including headroom (8.33 ms for [`Self::TARGET_120HZ`]).
    #[inline]
    pub fn total_ms(&self) -> f32 {
        sum_ms(self.active_passes().into_iter().chain([self.headroom_ms]))
    }
}

impl Default for FramePassBudget {
    fn default() -> Self {
        Self::TARGET_120HZ
    }
}

/// Measured per-pass GPU timings (milliseconds) for a single rendered frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FramePassTimings {
    pub terrain_vegetation_ms: f32,
    pub units_buildings_ms: f32,
    pub shadows_ms: f32,
    pub explosions_atmosphere_ms: f32,
    pub lighting_post_ms: f32,
    pub water_ms: f32,
    pub ui_composite_ms: f32,
}

impl FramePassTimings {
    /// Zeroed frame timing sample.
    pub const ZERO: Self = Self {
        terrain_vegetation_ms: 0.0,
        units_buildings_ms: 0.0,
        shadows_ms: 0.0,
        explosions_atmosphere_ms: 0.0,
        lighting_post_ms: 0.0,
        water_ms: 0.0,
        ui_composite_ms: 0.0,
    };

    #[inline]
    fn passes(&self) -> [f32; PASS_COUNT] {
        [
            self.terrain_vegetation_ms,
            self.units_buildings_ms,
            self.shadows_ms,
            self.explosions_atmosphere_ms,
            self.lighting_post_ms,
            self.water_ms,
            self.ui_composite_ms,
        ]
    }

    #[inline]
    fn from_passes(passes: [f32; PASS_COUNT]) -> Self {
        Self {
            terrain_vegetation_ms: passes[0],
            units_buildings_ms: passes[1],
            shadows_ms: passes[2],
            explosions_atmosphere_ms: passes[3],
            lighting_post_ms: passes[4],
            water_ms: passes[5],
            ui_composite_ms: passes[6],
        }
    }

    #[inline]
    fn sanitized(self) -> Self {
        Self::from_passes(self.passes().map(sanitize_ms))
    }

    /// Total measured GPU frame duration across all seven render passes (ms).
    #[inline]
    pub fn total_ms(&self) -> f32 {
        sum_ms(self.passes())
    }

    /// Computes signed per-pass deltas (`measured - budget`, in milliseconds).
    ///
    /// Positive values indicate a pass exceeded its budget; negative values
    /// indicate spare capacity within that pass.
    #[inline]
    pub fn deltas_against(&self, budget: &FramePassBudget) -> FramePassDeltas {
        let s = self.sanitized();
        let total = s.total_ms();
        let budget_total = budget.total_ms();
        FramePassDeltas {
            terrain_vegetation_ms: s.terrain_vegetation_ms - budget.terrain_vegetation_ms,
            units_buildings_ms: s.units_buildings_ms - budget.units_buildings_ms,
            shadows_ms: s.shadows_ms - budget.shadows_ms,
            explosions_atmosphere_ms: s.explosions_atmosphere_ms - budget.explosions_atmosphere_ms,
            lighting_post_ms: s.lighting_post_ms - budget.lighting_post_ms,
            water_ms: s.water_ms - budget.water_ms,
            ui_composite_ms: s.ui_composite_ms - budget.ui_composite_ms,
            total_ms: total - budget_total,
            headroom_remaining_ms: budget_total - total,
        }
    }
}

/// Signed per-pass variance relative to a [`FramePassBudget`] (`measured - budget`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FramePassDeltas {
    pub terrain_vegetation_ms: f32,
    pub units_buildings_ms: f32,
    pub shadows_ms: f32,
    pub explosions_atmosphere_ms: f32,
    pub lighting_post_ms: f32,
    pub water_ms: f32,
    pub ui_composite_ms: f32,
    /// `measured_total_ms - budget.total_ms()` (positive means over 8.33 ms).
    pub total_ms: f32,
    /// `budget.total_ms() - measured_total_ms` (negative means over 8.33 ms).
    pub headroom_remaining_ms: f32,
}

/// Aggregated pacing summary produced by [`FrameBudgetMonitor::report`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BudgetReport {
    /// Number of samples currently in the ring-buffer window.
    pub sample_count: usize,
    /// Cumulative number of frames recorded since creation or reset.
    pub total_frames_recorded: u64,
    /// Target total frame budget in milliseconds (default `8.33`).
    pub target_frame_ms: f32,
    /// 50th percentile (median) total GPU frame time in the window (ms).
    pub p50_ms: f32,
    /// 95th percentile total GPU frame time in the window (ms).
    pub p95_ms: f32,
    /// 99th percentile total GPU frame time in the window (ms).
    pub p99_ms: f32,
    /// Minimum total GPU frame time in the window (ms).
    pub min_ms: f32,
    /// Maximum total GPU frame time in the window (ms).
    pub max_ms: f32,
    /// Count of frames in the window whose total duration exceeded `target_frame_ms`.
    pub over_budget_frames: usize,
    /// Cumulative count of over-budget frames since creation or reset.
    pub total_over_budget_frames: u64,
    /// Mean per-pass GPU timings across the window (ms).
    pub mean_passes_ms: FramePassTimings,
    /// Mean per-pass deltas (`mean_measured - budget`) across the window (ms).
    pub mean_pass_deltas_ms: FramePassDeltas,
    /// Per-pass deltas for the most recently recorded frame (ms).
    pub latest_pass_deltas_ms: FramePassDeltas,
}

impl BudgetReport {
    /// Returns `true` when every frame in the window fit within `target_frame_ms`.
    #[inline]
    pub fn within_budget(&self) -> bool {
        self.over_budget_frames == 0
    }

    /// Fraction of frames in the window that exceeded `target_frame_ms` (`[0.0, 1.0]`).
    #[inline]
    pub fn over_budget_ratio(&self) -> f32 {
        if self.sample_count == 0 {
            0.0
        } else {
            self.over_budget_frames as f32 / self.sample_count as f32
        }
    }
}

#[inline]
fn percentile_nearest_rank(sorted: &[f32], pct: f64) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((pct / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

/// Zero-allocation fixed-capacity ring buffer monitoring GPU pass timings
/// against a [`FramePassBudget`] (default: 8.33 ms / 120 FPS).
#[derive(Debug, Clone)]
pub struct FrameBudgetMonitor<const N: usize = DEFAULT_BUDGET_HISTORY> {
    budget: FramePassBudget,
    samples: [FramePassTimings; N],
    head: usize,
    len: usize,
    total_frames_recorded: u64,
    total_over_budget_frames: u64,
}

impl FrameBudgetMonitor<DEFAULT_BUDGET_HISTORY> {
    /// Creates a monitor with the default 256-frame history and 120 FPS (8.33 ms) budget.
    pub const fn new() -> Self {
        Self::with_budget(FramePassBudget::TARGET_120HZ)
    }
}

impl Default for FrameBudgetMonitor<DEFAULT_BUDGET_HISTORY> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> FrameBudgetMonitor<N> {
    /// Creates a monitor with a compile-time ring capacity `N` and default 8.33 ms budget.
    pub const fn with_history() -> Self {
        Self::with_budget(FramePassBudget::TARGET_120HZ)
    }

    /// Creates a monitor with a compile-time ring capacity `N` and custom budget.
    pub const fn with_budget(budget: FramePassBudget) -> Self {
        Self {
            budget,
            samples: [FramePassTimings::ZERO; N],
            head: 0,
            len: 0,
            total_frames_recorded: 0,
            total_over_budget_frames: 0,
        }
    }

    /// Returns the active per-pass budget.
    #[inline]
    pub const fn budget(&self) -> &FramePassBudget {
        &self.budget
    }

    /// Maximum number of samples retained in the ring buffer.
    #[inline]
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Number of valid samples currently retained in the ring buffer.
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when no samples have been recorded since creation or reset.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Clears all recorded samples and cumulative counters without allocating.
    pub fn reset(&mut self) {
        self.head = 0;
        self.len = 0;
        self.total_frames_recorded = 0;
        self.total_over_budget_frames = 0;
    }

    /// Records one completed frame's per-pass timings into the ring buffer.
    pub fn record(&mut self, timings: FramePassTimings) {
        let clean = timings.sanitized();
        self.total_frames_recorded += 1;
        if clean.total_ms() > self.budget.total_ms() {
            self.total_over_budget_frames += 1;
        }
        if N == 0 {
            return;
        }
        self.samples[self.head] = clean;
        self.head = (self.head + 1) % N;
        if self.len < N {
            self.len += 1;
        }
    }

    /// Returns the most recently recorded frame sample, if any.
    pub fn latest(&self) -> Option<FramePassTimings> {
        if N == 0 || self.len == 0 {
            return None;
        }
        let idx = if self.head == 0 { N - 1 } else { self.head - 1 };
        Some(self.samples[idx])
    }

    /// Computes percentiles, over-budget counts, and per-pass budget deltas
    /// using stack storage only (zero heap allocation).
    pub fn report(&self) -> BudgetReport {
        let target_frame_ms = self.budget.total_ms();
        if N == 0 || self.len == 0 {
            return BudgetReport {
                sample_count: 0,
                total_frames_recorded: self.total_frames_recorded,
                target_frame_ms,
                total_over_budget_frames: self.total_over_budget_frames,
                ..BudgetReport::default()
            };
        }

        let mut totals = [0.0_f32; N];
        let mut pass_sums = [0.0_f64; PASS_COUNT];
        let mut over_budget_frames = 0usize;

        for (slot, sample) in totals.iter_mut().zip(&self.samples[..self.len]) {
            let total = sample.total_ms();
            *slot = total;
            if total > target_frame_ms {
                over_budget_frames += 1;
            }
            for (sum, val) in pass_sums.iter_mut().zip(sample.passes()) {
                *sum += f64::from(val);
            }
        }

        let sorted = &mut totals[..self.len];
        sorted.sort_unstable_by(f32::total_cmp);

        let inv = 1.0 / self.len as f64;
        let mean_passes_ms = FramePassTimings::from_passes(pass_sums.map(|s| (s * inv) as f32));
        let mean_pass_deltas_ms = mean_passes_ms.deltas_against(&self.budget);
        let latest_pass_deltas_ms = self
            .latest()
            .map_or_else(FramePassDeltas::default, |s| s.deltas_against(&self.budget));

        BudgetReport {
            sample_count: self.len,
            total_frames_recorded: self.total_frames_recorded,
            target_frame_ms,
            p50_ms: percentile_nearest_rank(sorted, 50.0),
            p95_ms: percentile_nearest_rank(sorted, 95.0),
            p99_ms: percentile_nearest_rank(sorted, 99.0),
            min_ms: sorted[0],
            max_ms: sorted[self.len - 1],
            over_budget_frames,
            total_over_budget_frames: self.total_over_budget_frames,
            mean_passes_ms,
            mean_pass_deltas_ms,
            latest_pass_deltas_ms,
        }
    }
}

#[test]
fn frame_budget_monitor_sums_to_8_33_and_tracks_percentiles() {
    let budget = FramePassBudget::TARGET_120HZ;
    assert!((budget.active_budget_ms() - 7.30).abs() < 1e-5);
    assert!((budget.total_ms() - TARGET_FRAME_BUDGET_MS).abs() < 1e-5);
    assert!((budget.total_ms() - 8.33).abs() < 1e-5);

    let mut monitor = FrameBudgetMonitor::<100>::with_history();
    let empty = monitor.report();
    assert_eq!(empty.sample_count, 0);
    assert!(empty.within_budget());
    assert_eq!(empty.over_budget_ratio(), 0.0);

    // Record 100 frames with total times 1.0, 2.0, ..., 100.0 * 0.1 ms = 0.1 .. 10.0 ms.
    // Frames 84..=100 (17 frames) exceed 8.33 ms.
    for i in 1u32..=100 {
        let total = i as f32 * 0.1;
        let per_pass = total / 7.0;
        monitor.record(FramePassTimings {
            terrain_vegetation_ms: per_pass,
            units_buildings_ms: per_pass,
            shadows_ms: per_pass,
            explosions_atmosphere_ms: per_pass,
            lighting_post_ms: per_pass,
            water_ms: per_pass,
            ui_composite_ms: per_pass,
        });
    }

    let report = monitor.report();
    assert_eq!(report.sample_count, 100);
    assert_eq!(report.total_frames_recorded, 100);
    assert!((report.p50_ms - 5.0).abs() < 1e-4);
    assert!((report.p95_ms - 9.5).abs() < 1e-4);
    assert!((report.p99_ms - 9.9).abs() < 1e-4);
    assert!((report.min_ms - 0.1).abs() < 1e-4);
    assert!((report.max_ms - 10.0).abs() < 1e-4);
    assert_eq!(report.over_budget_frames, 17);
    assert_eq!(report.total_over_budget_frames, 17);
    assert!(!report.within_budget());
    assert!((report.over_budget_ratio() - 0.17).abs() < 1e-5);
    assert!((report.latest_pass_deltas_ms.total_ms - (10.0 - 8.33)).abs() < 1e-4);
    assert!((report.latest_pass_deltas_ms.headroom_remaining_ms - (8.33 - 10.0)).abs() < 1e-4);

    // Overwrite the full ring with within-budget frames: window recovers,
    // while cumulative counter keeps historical over-budget frames.
    let good = FramePassTimings {
        terrain_vegetation_ms: 1.20,
        units_buildings_ms: 1.30,
        shadows_ms: 0.90,
        explosions_atmosphere_ms: 1.10,
        lighting_post_ms: 0.80,
        water_ms: 0.40,
        ui_composite_ms: 0.40,
    };
    for _ in 0..100 {
        monitor.record(good);
    }
    let recovered = monitor.report();
    assert_eq!(recovered.sample_count, 100);
    assert_eq!(recovered.total_frames_recorded, 200);
    assert_eq!(recovered.over_budget_frames, 0);
    assert_eq!(recovered.total_over_budget_frames, 17);
    assert!(recovered.within_budget());
    assert!((recovered.p50_ms - 6.10).abs() < 1e-4);
    assert!((recovered.mean_pass_deltas_ms.terrain_vegetation_ms - (-0.20)).abs() < 1e-4);
    assert!((recovered.mean_pass_deltas_ms.units_buildings_ms - (-0.20)).abs() < 1e-4);
    assert!((recovered.latest_pass_deltas_ms.headroom_remaining_ms - 2.23).abs() < 1e-4);

    // Default-capacity constructor compiles cleanly without turbofish.
    let mut default_mon = FrameBudgetMonitor::new();
    assert_eq!(default_mon.capacity(), DEFAULT_BUDGET_HISTORY);
    default_mon.record(good);
    assert_eq!(default_mon.len(), 1);
    default_mon.reset();
    assert!(default_mon.is_empty());
}
