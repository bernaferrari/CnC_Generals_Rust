//! Timing is collected outside deterministic outcomes. All quantiles use
//! nearest ranks within one run, including its cold first tick.
use super::HZ;
use serde::Serialize;

const BUDGET_MS: f64 = 1000. / HZ as f64;

#[derive(Serialize, Debug)]
pub struct Cost {
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub peak_ms: f64,
    pub late_ticks: usize,
    pub longest_late_streak: usize,
    pub first_decile_p95_ms: f64,
    pub last_decile_p95_ms: f64,
}

fn rank(count: usize, percentile: usize) -> usize {
    (count * percentile).div_ceil(100) - 1
}

fn window_p95(samples: &mut [f64]) -> f64 {
    let index = rank(samples.len(), 95);
    *samples.select_nth_unstable_by(index, f64::total_cmp).1
}

impl Cost {
    pub(super) fn new(mut samples: Vec<f64>) -> Self {
        // Preserve order until the run-length statistics are complete.
        let (mut late_ticks, mut streak, mut longest_late_streak) = (0, 0, 0);
        for &ms in &samples {
            if ms > BUDGET_MS {
                late_ticks += 1;
                streak += 1;
                longest_late_streak = longest_late_streak.max(streak);
            } else {
                streak = 0;
            }
        }
        let n = samples.len();
        let window = n.div_ceil(10);
        let first_decile_p95_ms = window_p95(&mut samples[..window]);
        let last_decile_p95_ms = window_p95(&mut samples[n - window..]);
        samples.sort_unstable_by(f64::total_cmp);
        Self {
            mean_ms: samples.iter().sum::<f64>() / n as f64,
            p50_ms: samples[rank(n, 50)],
            p95_ms: samples[rank(n, 95)],
            p99_ms: samples[rank(n, 99)],
            peak_ms: samples[n - 1],
            late_ticks,
            longest_late_streak,
            first_decile_p95_ms,
            last_decile_p95_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_and_endurance_windows_keep_chronology() {
        let c = Cost::new((1..=100).rev().map(f64::from).collect());
        assert_eq!(
            (c.p50_ms, c.p95_ms, c.p99_ms, c.peak_ms),
            (50., 95., 99., 100.)
        );
        assert_eq!((c.first_decile_p95_ms, c.last_decile_p95_ms), (100., 10.));
        assert_eq!((c.late_ticks, c.longest_late_streak), (67, 67));
    }

    #[test]
    fn an_on_time_frame_breaks_the_streak() {
        let c = Cost::new(vec![50., BUDGET_MS, 41., 41., 40.]);
        assert_eq!((c.late_ticks, c.longest_late_streak), (4, 3));
        assert_eq!(c.p99_ms, 50.);
    }
}
