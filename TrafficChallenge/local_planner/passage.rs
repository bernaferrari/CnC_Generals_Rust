//! Detect a single straight divider from the current occupancy grid.
//! Leave winding routes, multiple gaps and special objectives to the host.
use rts_traffic::passage::{Crossing, Passage, Traveller};
use traffic_challenge::{Agent, Command, DT, Grid, Kind};

fn divider(grid: &Grid, axis: usize) -> Option<Passage> {
    let size = [grid.width, grid.height];
    let cross = 1 - axis;
    let solid = |u: usize, v: usize| {
        let (x, y) = if axis == 0 { (u, v) } else { (v, u) };
        grid.solid(x as i32, y as i32)
    };
    let mut walls = (0..size[axis]).filter(|&u| solid(u, 0));
    let start = walls.next()?;
    let end = walls.next_back().unwrap_or(start) + 1;
    let mut gap = (0..size[cross]).filter(|&v| !solid(start, v));
    let low = gap.next()?;
    let high = gap.next_back().unwrap_or(low) + 1;
    if start == 0 || end == size[axis] || low == 0 || high == size[cross] {
        return None;
    }
    for u in 0..size[axis] {
        for v in 0..size[cross] {
            if solid(u, v) != ((start..end).contains(&u) && !(low..high).contains(&v)) {
                return None;
            }
        }
    }
    let mut center = [0.; 2];
    center[axis] = (start + end) as f32 * grid.cell * 0.5;
    center[cross] = (low + high) as f32 * grid.cell * 0.5;
    Some(Passage {
        axis,
        center,
        half_depth: (end - start) as f32 * grid.cell * 0.5,
        half_width: (high - low) as f32 * grid.cell * 0.5,
    })
}

pub struct Queue {
    mode: Mode,
    revision: u32,
}

enum Mode {
    Single {
        scheduler: Crossing,
        travellers: Vec<Traveller>,
    },
    Parallel(super::tunnel::Tunnel),
}

impl Queue {
    pub fn new(grid: &Grid, actors: &[Agent]) -> Option<Self> {
        if grid.objective != Default::default() || actors.is_empty() {
            return None;
        }
        let p = divider(grid, 0).or_else(|| divider(grid, 1))?;
        if let Some(tunnel) = super::tunnel::Tunnel::new(grid, actors, p) {
            return Some(Self {
                mode: Mode::Parallel(tunnel),
                revision: grid.revision,
            });
        }
        let mut travellers = Vec::with_capacity(actors.len());
        for a in actors {
            let goal = a.goal?;
            let half = grid.half(a.kind);
            let from = a.pos[p.axis] - p.center[p.axis];
            let to = goal[p.axis] - p.center[p.axis];
            if !a.active()
                || from * to >= 0.
                || from.abs().min(to.abs()) < p.half_depth + half.x
                || half.y >= p.half_width
            {
                return None;
            }
            let limits = grid.limits(a.kind, a.pos);
            travellers.push(Traveller {
                position: a.pos.to_array(),
                goal: goal.to_array(),
                half_length: half.x,
                half_width: half.y,
                speed: limits.speed,
                acceleration: limits.acceleration,
                tolerance: a.tolerance(),
                walker: a.kind == Kind::Infantry,
            });
        }
        Some(Self {
            mode: Mode::Single {
                scheduler: Crossing::new(p, &travellers),
                travellers,
            },
            revision: grid.revision,
        })
    }
    pub fn plan(&mut self, grid: &Grid, actors: &[Agent], out: &mut [Command]) -> bool {
        if grid.objective != Default::default() || grid.revision != self.revision {
            return false;
        }
        let (scheduler, travellers) = match &mut self.mode {
            Mode::Parallel(tunnel) => return tunnel.plan(grid, actors, out),
            Mode::Single {
                scheduler,
                travellers,
            } => (scheduler, travellers),
        };
        if actors.len() != travellers.len() {
            return false;
        }
        for (a, t) in actors.iter().zip(travellers.iter_mut()) {
            if !a.active()
                || grid.half(a.kind).to_array() != [t.half_length, t.half_width]
                || a.goal.map(|v| v.to_array()) != Some(t.goal)
            {
                return false;
            }
            t.position = a.pos.to_array();
        }
        for (c, v) in out.iter_mut().zip(scheduler.plan(travellers, DT)) {
            *c = Command {
                velocity: v.into(),
                reverse: false,
            };
        }
        true
    }
}
