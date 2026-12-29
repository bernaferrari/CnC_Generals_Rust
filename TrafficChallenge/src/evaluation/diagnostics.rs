//! Spatially local jam windows. Keep a bounded set of the earliest and most
//! persistent clusters, even when the course lasts ten simulated minutes.
use super::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Incident {
    pub event: &'static str,
    pub started_at_seconds: f32,
    pub duration_seconds: f32,
    pub affected_units: usize,
    pub location: Vec2,
    pub formation: u16,
}

#[derive(Default)]
struct Cluster {
    since: u32,
    peak: usize,
    position: Vec2,
    sum: Vec2,
    count: usize,
}

#[derive(Default)]
pub(super) struct Diagnostics {
    live: BTreeMap<(u16, i32, i32), Cluster>,
    done: Vec<Incident>,
}

impl Diagnostics {
    pub fn sample(&mut self, tick: u32, grid: &Grid, agents: &[Agent], tracks: &mut [Track]) {
        if !tick.is_multiple_of(HOLD) {
            return;
        }
        quality::sample_neighbors(grid, agents, tracks);
        for (a, t) in agents.iter().zip(tracks) {
            if !a.active() || a.goal.is_none() || t.current_stall == 0 {
                continue;
            }
            let cell = (a.pos / 100.).floor();
            let c = self
                .live
                .entry((a.group, cell.x as i32, cell.y as i32))
                .or_insert_with(|| Cluster {
                    since: tick - HOLD,
                    ..Default::default()
                });
            c.sum += a.pos;
            c.count += 1;
        }
        self.flush(tick - HOLD, false);
    }

    fn flush(&mut self, end: u32, all: bool) {
        self.live.retain(|&(group, _, _), c| {
            if c.count > 0 && !all {
                if c.count > c.peak {
                    c.peak = c.count;
                    c.position = c.sum / c.count as f32;
                }
                c.count = 0;
                c.sum = Vec2::ZERO;
                return true;
            }
            let elapsed = end - c.since;
            if elapsed >= HZ * 2 {
                self.done.push(Incident {
                    event: if c.peak >= 3 && elapsed >= HZ * 3 {
                        "deadlock"
                    } else {
                        "stall"
                    },
                    started_at_seconds: c.since as f32 * DT,
                    duration_seconds: elapsed as f32 * DT,
                    affected_units: c.peak,
                    location: c.position,
                    formation: group,
                });
            }
            false
        });
        if self.done.len() > 128 {
            self.trim();
        }
    }

    fn trim(&mut self) {
        self.done
            .sort_by(|a, b| a.started_at_seconds.total_cmp(&b.started_at_seconds));
        // Preserve the first sign of trouble even if a larger jam follows.
        if self.done.len() > 32 {
            let weight = |x: &Incident| x.affected_units as f32 * x.duration_seconds;
            self.done[1..].sort_by(|a, b| weight(b).total_cmp(&weight(a)));
            self.done.truncate(32);
            self.done
                .sort_by(|a, b| a.started_at_seconds.total_cmp(&b.started_at_seconds));
        }
    }

    pub fn finish(mut self, tick: u32) -> Vec<Incident> {
        self.flush(tick, true);
        self.trim();
        self.done
    }
}
