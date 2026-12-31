//! Assign one lane per vehicle group in a deep, wide, straight passage.
//! Orders may arrive at different times. A group's clock starts on release.
use glam::Vec2;
use rts_traffic::passage::Passage;
use traffic_challenge::{Agent, Command, DT, Grid, Kind};

struct Entry {
    group: u16,
    goal: Option<Vec2>,
    enter: Vec2,
    exit: Vec2,
    side: f32,
    ready: f32,
}
pub struct Tunnel {
    axis: usize,
    kind: Kind,
    entries: Vec<Entry>,
}
impl Tunnel {
    pub fn new(grid: &Grid, actors: &[Agent], p: Passage) -> Option<Self> {
        let x = p.axis;
        let y = 1 - x;
        let kind = actors.first()?.kind;
        let half = grid.half(kind);
        if kind == Kind::Infantry || p.half_depth < 3. * half.x {
            return None;
        }
        let pitch = 2. * half.y + grid.vehicle_gap();
        let mut groups = std::collections::BTreeMap::<u16, (f32, usize, f32)>::new();
        for a in actors {
            if !a.active()
                || a.kind != kind
                || (a.pos[x] - p.center[x]).abs() < p.half_depth + 8. * half.x
            {
                return None;
            }
            let side = (p.center[x] - a.pos[x]).signum();
            let v = groups.entry(a.group).or_insert((0., 0, side));
            if v.2 != side {
                return None;
            }
            v.0 += a.pos[y];
            v.1 += 1;
        }
        if groups.len() < 2 || 2. * p.half_width < pitch * groups.len() as f32 {
            return None;
        }
        // Sort groups laterally so the approaches do not interleave.
        let mut ranks: Vec<_> = groups
            .iter()
            .map(|(&id, &(sum, n, _))| (id, sum / n as f32))
            .collect();
        ranks.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut entries = vec![];
        for a in actors {
            let mut enter = Vec2::from_array(p.center);
            let side = (p.center[x] - a.pos[x]).signum();
            let rank = ranks.iter().position(|&(g, _)| g == a.group)?;
            enter[y] +=
                (2. * rank as f32 + 1. - ranks.len() as f32) * p.half_width / ranks.len() as f32;
            enter[x] -= side * (p.half_depth + 4. * half.x);
            let mut exit = enter;
            exit[x] = p.center[x] + side * (p.half_depth + 2. * half.x);
            entries.push(Entry {
                group: a.group,
                enter,
                exit,
                goal: None,
                side,
                ready: 0.,
            });
        }
        // Dispatch the front rank first, from its nearest member outwards.
        // Account for travel time to the merge so the next car can start early.
        for (g, _) in ranks {
            let mut order: Vec<_> = actors
                .iter()
                .enumerate()
                .filter(|(_, a)| a.group == g)
                .map(|(i, a)| {
                    let d = (entries[i].enter - a.pos).abs();
                    (i, d, d.length())
                })
                .collect();
            order.sort_by(|a, b| {
                a.1[x]
                    .total_cmp(&b.1[x])
                    .then_with(|| a.1[y].total_cmp(&b.1[y]))
            });
            let mut next = 0f32;
            for (i, _, distance) in order {
                let delay = (next - distance).max(0.);
                entries[i].ready = delay / grid.speed(kind);
                // Allow turning space in addition to a vehicle and its clearance.
                next = distance + delay + 3. * half.x + grid.vehicle_gap();
            }
        }
        Some(Self {
            kind,
            axis: x,
            entries,
        })
    }
    pub fn plan(&mut self, grid: &Grid, actors: &[Agent], out: &mut [Command]) -> bool {
        if self.entries.len() != actors.len() {
            return false;
        }
        let x = self.axis;
        let half = grid.half(self.kind);
        for ((a, e), cmd) in actors.iter().zip(&mut self.entries).zip(out) {
            if !a.active()
                || a.kind != self.kind
                || a.group != e.group
                || e.goal.is_some() && e.goal != a.goal
            {
                return false;
            }
            *cmd = Command::default();
            let Some(goal) = a.goal else { continue };
            if (goal[x] - e.exit[x]) * e.side < 3. * half.x {
                return false;
            }
            e.goal = a.goal;
            if e.ready > 0. {
                e.ready -= DT;
                continue;
            }
            let before = (e.enter[x] - a.pos[x]) * e.side;
            // Turn before reaching the merge, then look ahead along the lane
            // until the rear of the vehicle has cleared the exit.
            let target = if before > 0. && a.pos.distance(e.enter) > 2.5 * half.x {
                let mut t = e.enter;
                t[x] += e.side * (2.5 * half.x - before).max(0.);
                t
            } else if (e.exit[x] - a.pos[x]) * e.side > 0. {
                let mut t = e.exit;
                t[x] = a.pos[x] + e.side * 1.5 * half.x;
                t
            } else {
                goal
            };
            let d = target - a.pos;
            if target == goal && d.length() < a.tolerance() * 0.55 {
                continue;
            }
            let limits = grid.limits(a.kind, a.pos);
            let speed = if target == goal {
                (1.75 * limits.acceleration * (d.length() - 0.2 * a.tolerance()).max(0.))
                    .sqrt()
                    .min(limits.speed)
            } else {
                limits.speed
            };
            cmd.velocity = d.normalize_or_zero() * speed;
            cmd.reverse = target == goal
                && d.length() < 80.
                && d.dot(Vec2::from_angle(a.heading)) < -0.5 * d.length();
        }
        true
    }
}
