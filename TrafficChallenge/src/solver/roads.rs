//! Compress strips of solid terrain into openings. A route only needs to
//! remember the lanes it booked, not a list of every tile it will cross.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Crossing {
    pub lane: usize,
    pub sign: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Lane {
    pub entry: f32,
    pub exit: f32,
    pub center: f32,
    pub width: f32,
    pub single: bool,
    // Seconds of anticipated service in each direction.
    demand: [f32; 2],
}

#[derive(Default)]
pub(super) struct Roads {
    pub axis: usize,
    pub lanes: Vec<Lane>,
    strips: Vec<std::ops::Range<usize>>,
    low_side: Option<usize>,
}

impl Roads {
    pub fn survey(grid: &Grid, agents: &[Agent]) -> Self {
        // A long island can be wider than it is tall. Survey lanes along
        // the dominant trip direction, falling back to the thinner dimension
        // on mixed approaches.
        let mut used = [vec![false; grid.width], vec![false; grid.height]];
        for (i, _) in grid.blocked.iter().enumerate().filter(|(_, solid)| **solid) {
            used[0][i % grid.width] = true;
            used[1][i / grid.width] = true;
        }
        let counts = used.each_ref().map(|v| v.iter().filter(|&&b| b).count());
        let travel: Vec2 = agents
            .iter()
            .filter_map(|a| a.goal.map(|g| (g - a.pos).abs()))
            .sum();
        let axis = if travel.max_element() > 2. * travel.min_element() {
            usize::from(travel.y > travel.x)
        } else {
            usize::from(counts[0] > counts[1])
        };
        let low_side = approach_side(agents, axis);
        let mut result = Roads {
            axis,
            low_side,
            ..Default::default()
        };
        // Don't divide an open road into nominal lanes too small for
        // the widest vehicle in the convoy. Narrow shortcuts remain usable.
        let lane_width = agents
            .iter()
            .filter(|a| a.active())
            .map(|a| 2. * grid.half(a.kind).y + 2.)
            .fold(2. * grid.half(Kind::Tank).y + 3., f32::max);
        let along = &used[axis];
        let across = used[1 - axis].len();
        let mut x = 0;
        while x < along.len() {
            if !along[x] {
                x += 1;
                continue;
            }
            let start = x;
            while x < along.len() && along[x] {
                x += 1;
            }
            let first = result.lanes.len();
            let mut low = 0;
            for row in 0..=across {
                if row < across
                    && (start..x).all(|col| {
                        let (x, y) = if axis == 0 { (col, row) } else { (row, col) };
                        !grid.blocked[y * grid.width + x]
                    })
                {
                    continue;
                }
                if low < row {
                    let width = (row - low) as f32 * grid.cell;
                    let count = ((width / lane_width) as usize).max(1);
                    let span = width / count as f32;
                    for lane in 0..count {
                        result.lanes.push(Lane {
                            entry: start as f32 * grid.cell,
                            exit: x as f32 * grid.cell,
                            center: low as f32 * grid.cell + (lane as f32 + 0.5) * span,
                            width: span,
                            single: false,
                            demand: [0.; 2],
                        });
                    }
                }
                low = row + 1;
            }
            if first < result.lanes.len() {
                if result.lanes.len() == first + 1 {
                    result.lanes[first].single = true;
                }
                result.strips.push(first..result.lanes.len());
            }
        }
        result
    }

    pub fn reserve(&mut self, grid: &Grid, agent: &Agent, goal: Vec2) -> Vec<Crossing> {
        let mut route = Vec::new();
        let x = self.axis;
        let y = 1 - x;
        let sign = (goal[x] - agent.pos[x]).signum();
        let side = usize::from(sign > 0.);
        let half = grid.half(agent.kind);
        let speed = grid.speed(agent.kind);
        for strip in &self.strips {
            let road = self.lanes[strip.start];
            if agent.pos[x].min(goal[x]) >= road.entry || agent.pos[x].max(goal[x]) <= road.exit {
                continue;
            }
            // Split a two-lane road into one lane per direction. A series
            // of junctions needs free lane choice between successive gates.
            let preferred = self
                .low_side
                .filter(|_| self.strips.len() == 1 && strip.len() == 2)
                .map(|lower| strip.start + usize::from(lower != side));
            let travel = |index: usize| {
                let lane = self.lanes[index];
                let first = if sign > 0. { lane.entry } else { lane.exit };
                let last = if sign > 0. { lane.exit } else { lane.entry };
                let distance = (agent.pos[x] - first).hypot(agent.pos[y] - lane.center)
                    + (goal[x] - last).hypot(goal[y] - lane.center);
                distance / speed + 0.18 * lane.demand[side] + 1.2 * lane.demand[1 - side]
            };
            let choice = |i: usize| preferred.is_some_and(|preferred| preferred != i);
            let Some((index, _)) = strip
                .clone()
                .filter(|&i| self.lanes[i].width >= 2. * half.y)
                .map(|i| (i, travel(i)))
                .min_by(|a, b| {
                    choice(a.0)
                        .cmp(&choice(b.0))
                        .then_with(|| a.1.total_cmp(&b.1))
                })
            else {
                continue;
            };
            let lane = &mut self.lanes[index];
            let files = (lane.width / (2. * half.y + 2.)).floor().max(1.);
            lane.demand[side] += (2. * half.x + 3.) / (files * speed);
            route.push(Crossing { lane: index, sign });
        }
        if sign < 0. {
            route.reverse();
        }
        route
    }
}

// Match each convoy to the side it approaches from to avoid a crossing
// at the entrance. With one direction only, leave both lanes available.
fn approach_side(agents: &[Agent], axis: usize) -> Option<usize> {
    let mut sums = [0.; 2];
    let mut counts = [0; 2];
    for a in agents {
        let Some(goal) = a.goal else { continue };
        let delta = goal - a.pos;
        if delta[axis].abs() > delta[1 - axis].abs() {
            let side = usize::from(delta[axis] > 0.);
            sums[side] += a.pos[1 - axis];
            counts[side] += 1;
        }
    }
    if counts.contains(&0) {
        return None;
    }
    Some(usize::from(
        sums[1] / (counts[1] as f32) < sums[0] / (counts[0] as f32),
    ))
}
