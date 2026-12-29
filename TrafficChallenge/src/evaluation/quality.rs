//! End-of-case quality measurements. Only delay samples and per-formation
//! extrema are retained here. No scene-sized work or allocation per tick.
use super::*;

mod motion;
pub(super) use motion::{Motion, Step};

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Control {
    pub score: f32,
    pub clean_finish: bool,
    pub stuck_units: usize,
    pub unsettled_at_post: usize,
    pub blocked_spawns: usize,
    pub worst_spawn_delay_s: f32,
    pub worst_stall_s: f32,
    pub worst_no_progress_s: f32,
    pub p95_delay_s: f32,
    pub p99_delay_s: f32,
    pub formation_recovery_s: f32,
    pub response_s: f32,
    pub stop_starts: u64,
    pub queue_restarts: u64,
    pub detached_fraction: f32,
    pub heading_reversals: u64,
    pub route_reversals: u64,
    pub overshoots: u64,
    pub idle_drift: f32,
}

#[derive(Default)]
pub(super) struct Summary {
    control: Control,
    delays: Vec<f32>,
    formations: BTreeMap<u16, (f32, f32)>,
    orders: u64,
    waiting: u64,
    drift: f64,
    detached: u64,
    formation_samples: u64,
}

pub(super) fn stuck(track: &Track) -> bool {
    track.since_progress >= 6 * HZ || track.motion.fidgeting()
}

impl Summary {
    pub fn spawn(&mut self, appeared: Option<u32>, scheduled: u32, end: u32) {
        let wait = appeared.unwrap_or(end).saturating_sub(scheduled) as f32 * DT;
        self.control.worst_spawn_delay_s = self.control.worst_spawn_delay_s.max(wait);
        if appeared.is_none() && scheduled < end {
            self.control.blocked_spawns += 1;
            self.control.stuck_units += 1;
        }
    }

    pub fn add(&mut self, group: u16, track: &Track, delay: f32) {
        let m = &track.motion;
        let q = &mut self.control;
        // A queue that cleared still affects time, but never incurs the
        // stranding penalty. A looping actor need not have stopped moving.
        q.unsettled_at_post += usize::from(m.fidgeting());
        q.stuck_units += usize::from(stuck(track));
        q.worst_stall_s = q.worst_stall_s.max(track.longest_stall as f32 * DT);
        q.worst_no_progress_s = q.worst_no_progress_s.max(m.worst_lull as f32 * DT);
        q.stop_starts += u64::from(m.restarts);
        q.queue_restarts += u64::from(m.yields);
        self.detached += u64::from(m.detached);
        self.formation_samples += u64::from(m.formation_samples);
        q.heading_reversals += u64::from(m.steering);
        q.route_reversals += u64::from(m.reversals);
        q.overshoots += u64::from(m.overshoots);
        self.drift += f64::from(m.drift);
        self.orders += u64::from(m.orders);
        self.waiting += u64::from(m.waiting);
        self.delays.push(delay);
        let (first, last) = self.formations.entry(group).or_insert((delay, delay));
        *first = first.min(delay);
        *last = last.max(delay);
    }

    pub fn finish(mut self, clean: bool) -> Control {
        let mut q = self.control;
        let n = self.delays.len();
        if n == 0 {
            return q;
        }
        self.delays.sort_unstable_by(f32::total_cmp);
        q.p95_delay_s = self.delays[(n * 95).div_ceil(100) - 1];
        q.p99_delay_s = self.delays[(n * 99).div_ceil(100) - 1];
        q.formation_recovery_s = self
            .formations
            .values()
            .map(|(first, last)| last - first)
            .fold(0., f32::max);
        q.detached_fraction = self.detached as f32 / self.formation_samples.max(1) as f32;
        q.idle_drift = (self.drift / n as f64) as f32;
        let orders = self.orders.max(1) as f32;
        q.response_s = self.waiting as f32 * DT / orders;
        q.clean_finish = clean && q.stuck_units == 0;
        q.score = q.quality(orders);
        q
    }
}

impl Control {
    fn quality(&self, orders: f32) -> f32 {
        use super::scoring::severity;
        let excess = |x: f32, grace: f32, scale: f32| severity((x - grace).max(0.), scale);
        let frequency = |events: u64, scale: f32| severity(events as f32 / orders, scale);
        let penalty = if self.clean_finish { 0. } else { 0.03 }
            + 0.08 * severity(self.stuck_units as f32, 1.)
            + 0.02 * excess(self.worst_spawn_delay_s, 1., 4.)
            + 0.02 * excess(self.worst_stall_s, 4., 8.)
            + 0.02 * excess(self.worst_no_progress_s, 6., 10.)
            + 0.015 * excess(self.p95_delay_s, 2., 8.)
            + 0.015 * excess(self.p99_delay_s, 2., 8.)
            + 0.03 * excess(self.formation_recovery_s, 3., 8.)
            + 0.035 * excess(self.response_s, 0.5, 2.)
            + 0.025 * frequency(self.stop_starts - self.queue_restarts, 2.)
            + 0.03 * severity(self.detached_fraction, 0.2)
            + 0.025 * frequency(self.heading_reversals, 3.)
            + 0.025 * frequency(self.route_reversals, 1.)
            + 0.025 * frequency(self.overshoots, 1.)
            + 0.02 * excess(self.idle_drift, 0.5, 4.);
        100. * (1. - penalty)
    }
}

/// At 2 Hz measure separation in formation space, so a long line maintaining
/// its relative offsets has zero error. Shuttle assignments are independent.
/// Use local flow as evidence for forgiving one stop per order. Neither test
/// scans neighboring actors individually, even for a dense 100k-unit crowd.
pub(super) fn sample_neighbors(grid: &Grid, agents: &[Agent], tracks: &mut [Track]) {
    use glam::DVec2;
    use std::collections::BTreeSet;
    let coordinated = !grid.objective.shuttle
        && grid.objective.facility.is_none_or(|link| {
            matches!(link.kind, crate::Service::Overpass | crate::Service::Tunnel)
        });
    let mut groups: BTreeMap<u16, (DVec2, usize)> = BTreeMap::new();
    let mut flowing = BTreeSet::new();
    let any_stalls = tracks.iter().any(|t| t.current_stall > 0);
    let cell = |a: &Agent| (a.pos / 60.).floor().as_ivec2().to_array();
    for a in agents.iter().filter(|a| a.active()) {
        if any_stalls && a.velocity.length_squared() >= (0.25 * grid.speed(a.kind)).powi(2) {
            flowing.insert(cell(a));
        }
        if !coordinated {
            continue;
        }
        if let Some(goal) = a.goal {
            let (sum, count) = groups.entry(a.group).or_default();
            *sum += (a.pos - goal).as_dvec2();
            *count += 1;
        }
    }
    for (a, t) in agents.iter().zip(tracks) {
        let Some(goal) = a.goal.filter(|_| a.active()) else {
            continue;
        };
        if t.current_stall > 0 && !flowing.is_empty() {
            let [x, y] = cell(a);
            if (-1..=1).any(|dx| (-1..=1).any(|dy| flowing.contains(&[x + dx, y + dy]))) {
                t.motion.notice_flow();
            }
        }
        if let Some(&(sum, count)) = groups.get(&a.group)
            && count > 1
        {
            let allowance = 2. * grid.objective.rally_radius.unwrap_or_else(|| a.tolerance())
                + 1.5 * grid.speed(a.kind);
            let error = (a.pos - goal) - (sum / count as f64).as_vec2();
            t.motion.formation_samples += 1;
            t.motion.detached += u32::from(error.length_squared() > allowance * allowance);
        }
    }
}

#[cfg(test)]
mod tests;
