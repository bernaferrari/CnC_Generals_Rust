//! Ordered waypoints for obstructed approaches outside the lane router.
//! Plan early on dense maps, or once after a stall. The caller budgets searches.
//! The host remains responsible for swept-hull checks at corners.
use glam::Vec2;
use std::{cmp::Reverse, collections::BinaryHeap};
use traffic_challenge::{Agent, Grid, Kind};

#[derive(Default, PartialEq)]
enum Approach {
    #[default]
    Local,
    Obstructed,
    Formation,
}

fn obstructed(grid: &Grid) -> bool {
    // Count separate obstacles along a ray. A single perforated
    // straight divider is already handled by the shared lane router.
    let many = |length: i32, lines: i32, flip: bool| {
        (0..lines).any(|j| {
            let mut runs = 0;
            let mut previous = false;
            for i in 0..length {
                let solid = if flip {
                    grid.solid(j, i)
                } else {
                    grid.solid(i, j)
                };
                if solid && !previous {
                    runs += 1;
                }
                if runs >= 5 {
                    return true;
                }
                previous = solid;
            }
            false
        })
    };
    let (w, h) = (grid.width as i32, grid.height as i32);
    many(w, h, false) || many(h, w, true)
}

#[derive(Default)]
pub struct Routes {
    // None keeps lane guidance. An empty path follows the goal directly.
    paths: Vec<Option<Vec<Vec2>>>,
    approach: Approach,
    search: Search,
}
impl Routes {
    pub fn assign(&mut self, grid: &Grid, actors: &[Agent]) {
        self.reset(actors.len());
        self.approach = if super::bends::assign(grid, actors, &mut self.paths) {
            Approach::Formation
        } else if !self.paths.is_empty() && obstructed(grid) {
            Approach::Obstructed
        } else {
            Approach::Local
        };
    }
    pub fn formation(&self) -> bool {
        self.approach == Approach::Formation
    }
    pub fn steering(&self, lanes: bool) -> f32 {
        match self.approach {
            Approach::Obstructed => 0.3,
            Approach::Local if lanes => 0.15,
            _ => 1.,
        }
    }
    pub fn request_if_needed(&mut self, grid: &Grid, id: usize, a: &Agent, stalled: u32) -> bool {
        (stalled >= 30 || (self.approach == Approach::Obstructed && a.kind != Kind::Infantry))
            && self.request(grid, id, a)
    }
    fn reset(&mut self, n: usize) {
        self.paths.clear();
        self.search.penalties.clear();
        // Per-unit detours are for small groups. Large formations share lanes.
        if n <= 512 {
            self.paths.resize_with(n, || None);
        }
    }
    pub fn active(&self, id: usize) -> bool {
        self.paths.get(id).is_some_and(Option::is_some)
    }
    fn request(&mut self, grid: &Grid, id: usize, a: &Agent) -> bool {
        if self.paths.is_empty() || self.active(id) {
            return false;
        }
        let Some(goal) = a.goal else { return false };
        let mut path = Vec::new();
        // Leave some room to turn. A narrow tile is expensive but can be
        // the only way to reach a wider corridor.
        let r = grid.half(a.kind).min_element() * 1.1;
        if !visible(grid, a.pos, goal, r) {
            self.search.find(grid, a.pos, goal, r, &mut path);
        }
        self.paths[id] = Some(path);
        true
    }
    pub fn guide(&mut self, id: usize, pos: Vec2, cell: f32) -> Option<Vec2> {
        let reach = match self.approach {
            Approach::Formation => 3.,
            Approach::Obstructed => 1.7,
            Approach::Local => 1.5,
        };
        let path = self.paths.get_mut(id)?.as_mut()?;
        while path
            .last()
            .is_some_and(|&p| pos.distance_squared(p) < (reach * cell).powi(2))
        {
            path.pop();
        }
        path.last().copied()
    }
}

fn clear(grid: &Grid, p: Vec2, radius: f32) -> bool {
    let (x0, y0) = grid.tile(p - Vec2::splat(radius));
    let (x1, y1) = grid.tile(p + Vec2::splat(radius));
    (y0..=y1).all(|y| (x0..=x1).all(|x| !grid.solid(x, y)))
}
fn visible(grid: &Grid, a: Vec2, b: Vec2, r: f32) -> bool {
    let steps = (a.distance(b) * 2. / grid.cell).ceil().max(1.) as usize;
    (0..=steps).all(|i| clear(grid, a.lerp(b, i as f32 / steps as f32), r))
}

#[derive(Default)]
struct Search {
    // Clearance costs are shared across searches with the same footprint.
    radius: f32,
    penalties: Vec<u8>,
    cost: Vec<u32>,
    parent: Vec<usize>,
    open: BinaryHeap<Reverse<(u32, u32, usize)>>,
}
impl Search {
    fn find(&mut self, g: &Grid, start: Vec2, goal: Vec2, r: f32, path: &mut Vec<Vec2>) {
        let (sx, sy) = g.tile(start);
        let (tx, ty) = g.tile(goal);
        if g.solid(sx, sy) || g.solid(tx, ty) {
            return;
        }
        let index = |x: i32, y: i32| y as usize * g.width + x as usize;
        let xy = |id: usize| ((id % g.width) as i32, (id / g.width) as i32);
        let first = index(sx, sy);
        let last = index(tx, ty);
        if self.radius != r {
            self.radius = r;
            self.penalties.clear();
        }
        self.penalties.resize(g.blocked.len(), u8::MAX);
        self.cost.resize(g.blocked.len(), u32::MAX);
        self.cost.fill(u32::MAX);
        self.parent.resize(g.blocked.len(), 0);
        self.open.clear();
        self.cost[first] = 0;
        self.open.push(Reverse((0, 0, first)));
        while let Some(Reverse((_, cost, id))) = self.open.pop() {
            if cost != self.cost[id] {
                continue;
            }
            if id == last {
                // Walk backwards from the goal, retaining only the bends.
                let mut head = goal;
                let mut prev = goal;
                let mut cur = last;
                while cur != first {
                    cur = self.parent[cur];
                    let (x, y) = xy(cur);
                    let p = if cur == first { start } else { g.center(x, y) };
                    if !visible(g, head, p, r) && prev != head {
                        path.push(prev);
                        head = prev;
                    }
                    prev = p;
                }
                return;
            }
            let (x, y) = xy(id);
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let u = x + dx;
                    let v = y + dy;
                    if g.solid(u, v) || g.solid(u, y) || g.solid(x, v) {
                        continue;
                    }
                    let next = index(u, v);
                    let step = cost + if dx == 0 || dy == 0 { 10 } else { 14 };
                    if step >= self.cost[next] {
                        continue;
                    }
                    let penalty = &mut self.penalties[next];
                    if *penalty == u8::MAX {
                        let p = g.center(u, v);
                        *penalty = if clear(g, p, r + g.cell * 0.8) {
                            0
                        } else if clear(g, p, r) {
                            8
                        } else {
                            100
                        };
                    }
                    let new = step + u32::from(*penalty);
                    if new >= self.cost[next] {
                        continue;
                    }
                    self.cost[next] = new;
                    self.parent[next] = id;
                    let (ax, ay) = (tx.abs_diff(u), ty.abs_diff(v));
                    // Octile distance in the same units as the 10/14 step costs.
                    let heuristic = 10 * ax.max(ay) + 4 * ax.min(ay);
                    self.open.push(Reverse((new + heuristic, new, next)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use traffic_challenge::scenarios;

    #[test]
    fn a_stalled_vehicle_can_route_around_a_divider_and_drop_the_detour() {
        let mut grid = Grid::new(32, 24, 10.);
        for y in 0..15 {
            grid.block(16, y);
        }
        let mut vehicle = scenarios::build("open", 0).unwrap().agents[0];
        vehicle.pos = grid.center(4, 6);
        let goal = grid.center(27, 6);
        vehicle.goal = Some(goal);
        let mut routes = Routes::default();
        routes.reset(1);
        assert!(routes.request(&grid, 0, &vehicle));
        assert!(!routes.request(&grid, 0, &vehicle));
        let first = routes.guide(0, vehicle.pos, grid.cell).unwrap();
        assert!(first.y > 150.);
        let mut pos = vehicle.pos;
        for _ in 0..32 {
            let Some(next) = routes.guide(0, pos, grid.cell) else {
                break;
            };
            assert!(visible(
                &grid,
                pos,
                next,
                grid.half(vehicle.kind).min_element()
            ));
            pos = next;
        }
        assert!(visible(
            &grid,
            pos,
            goal,
            grid.half(vehicle.kind).min_element()
        ));
        assert!(routes.search.penalties.contains(&100));
        routes.assign(&Grid::new(32, 24, 10.), &[vehicle]);
        assert!(routes.search.penalties.is_empty());
        assert!(!routes.active(0));
        assert_eq!(routes.guide(0, vehicle.pos, grid.cell), None);
        routes.reset(1000);
        assert!(!routes.request(&grid, 0, &vehicle));
    }
}
