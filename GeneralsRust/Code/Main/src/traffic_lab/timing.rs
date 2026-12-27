//! Calculate time statistics after the simulation, outside the timed loop.
use super::*;

struct TickTimes {
    mean: f64,
    worst: f64,
    last_60: f64,
    quarter: f64,
    median: f64,
    p95: f64,
    p99: f64,
}

impl TickTimes {
    fn summarize(mut ticks: Vec<f64>) -> Self {
        let n = ticks.len();
        let mean = ticks.iter().sum::<f64>() / n as f64;
        let tail = n.min(60);
        let last_60 = ticks.iter().rev().take(tail).sum::<f64>() / tail as f64;
        ticks.sort_unstable_by(f64::total_cmp);
        Self {
            mean,
            worst: ticks[n - 1],
            last_60,
            quarter: ticks[n / 4],
            median: ticks[n / 2],
            p95: ticks[(n * 95).div_ceil(100) - 1],
            p99: ticks[n * 99 / 100],
        }
    }
}

fn log_slowest(ticks: &[f64]) {
    let mut spikes: Vec<_> = ticks.iter().copied().enumerate().collect();
    spikes.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!(
        "longest: {}",
        spikes
            .iter()
            .take(14)
            .map(|(tick, ms)| format!("{tick}={ms:.0}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
}

impl Samples {
    pub(super) fn report(
        self,
        scene: &Scene,
        friendly: &[Actor],
        opponents: &[Actor],
        goals: &FormationGoals,
        world: &GameLogic,
    ) -> Measurement {
        log_slowest(&self.tick_ms);
        let times = TickTimes::summarize(self.tick_ms);
        let (report, movement_passed) =
            metrics::score(scene, friendly, goals, times.mean, times.worst);
        let moving = friendly
            .iter()
            .filter(|a| a.track.last().is_some_and(|t| t.2))
            .count();
        let deadline = scene.orders[0].0 as usize + DEADLINE_TICKS - 1;
        let moving_at_twenty = friendly
            .iter()
            .filter(|a| a.track.get(deadline).is_some_and(|t| t.2))
            .count();
        let waiting_seconds =
            self.waiting_ticks as f64 / HZ as f64 / (friendly.len() + opponents.len()) as f64;
        let last_wait_seconds = f64::from(self.last_wait) / HZ as f64;
        let mut report = format!(
            "{report}, p95 {:.2}, last 60 {:.2} | orders {:.2} ms | moving {moving} (at 20s {moving_at_twenty}) | quarter {:.2} median {:.2} p99 {:.2} | waited for a route {waiting_seconds:.2}s each, last at {last_wait_seconds:.1}s",
            times.p95, times.last_60, self.orders_ms, times.quarter, times.median, times.p99,
        );
        if !opponents.is_empty() {
            let remaining = opponents
                .iter()
                .filter(|a| world.host_object(a.id).is_some_and(|o| o.is_alive()))
                .count();
            report.push_str(&format!(
                " | enemies remaining {remaining}/{}",
                opponents.len()
            ));
        }
        Measurement {
            report,
            movement_passed,
            p95_ms: times.p95,
        }
    }
}

#[test]
fn percentile_uses_nearest_rank_but_tail_uses_chronological_order() {
    let times = TickTimes::summarize((1..=61).rev().map(f64::from).collect());
    assert_eq!(times.mean, 31.);
    assert_eq!(times.worst, 61.);
    assert_eq!(times.p95, 58.);
    assert_eq!(times.last_60, 30.5);
}
