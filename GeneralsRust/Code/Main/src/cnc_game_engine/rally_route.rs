//! The way a unit will walk from a factory door to its rally point, for the
//! line on the ground. It only reads the map of blocked cells: the real
//! route is found by the simulation once the unit exists, and nothing drawn
//! may touch that search.
use crate::game_logic::pathfinding::{GridPos, PathfindingGrid};
use generals_sim::pathfinding::SURFACE_GROUND;
use glam::{IVec2, Vec2};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// A route from a factory door to its flag, kept while it can be walked.
pub(super) struct Route {
    from: Vec2,
    to: Vec2,
    pub(super) bends: Vec<Vec2>,
    /// It never crossed anything solid, so doing so now means it is outdated.
    sound: bool,
}

impl Route {
    pub(super) fn find(grid: &PathfindingGrid, from: Vec2, to: Vec2, half: f32, yard: Yard) -> Option<Self> {
        let bends = find(grid, from, to, half, yard)?;
        let sound = holds(grid, from, &bends, to, yard);
        Some(Self { from, to, bends, sound })
    }

    pub(super) fn valid(&self, grid: &PathfindingGrid, from: Vec2, to: Vec2, yard: Yard) -> bool {
        self.from.distance_squared(from) < 1. && self.to.distance_squared(to) < 1.
            && (!self.sound || holds(grid, from, &self.bends, to, yard))
    }
}

/// Give up beyond this many cells and let the caller draw something simple.
const PATIENCE: usize = 60_000;
/// Walking through something solid. Never worth it unless boxed in, as the
/// doorstep of some factories is.
const SOLID: u32 = 600;

struct Ground<'a> { grid: &'a PathfindingGrid, origin: Vec2, size: f32, yard: Yard }

/// The factory itself. Whoever is made in it walks across its own yard.
#[derive(Clone, Copy)]
pub(super) struct Yard { pub(super) at: Vec2, pub(super) ahead: Vec2, pub(super) half: Vec2 }

impl Yard {
    fn holds(&self, p: Vec2) -> bool {
        let to = p - self.at;
        to.dot(self.ahead).abs() <= self.half.x && to.perp_dot(self.ahead).abs() <= self.half.y
    }
}

impl Ground<'_> {
    fn cell(&self, p: Vec2) -> IVec2 { ((p - self.origin) / self.size).floor().as_ivec2() }
    fn center(&self, c: IVec2) -> Vec2 { self.origin + (c.as_vec2() + 0.5) * self.size }
    fn inside(&self, c: IVec2) -> bool { self.grid.is_valid_pos(GridPos { x: c.x, y: c.y }) }
    fn open(&self, c: IVec2) -> bool {
        self.yard.holds(self.center(c)) || self.grid.cell_passable_for(GridPos { x: c.x, y: c.y }, SURFACE_GROUND, false)
    }

    /// A body of some width can go straight from `a` to `b`.
    fn clear(&self, a: Vec2, b: Vec2, half: f32) -> bool {
        let leg = b - a;
        let steps = (leg.length() / (self.size * 0.4)).ceil().max(1.);
        let side = leg.normalize_or_zero().perp() * half;
        (0..=steps as usize).all(|i| {
            let p = a + leg * (i as f32 / steps);
            [p - side, p, p + side].into_iter().all(|p| self.open(self.cell(p)))
        })
    }
}

/// Bends between `from` and `to`, both left out.
fn find(grid: &PathfindingGrid, from: Vec2, to: Vec2, half: f32, yard: Yard) -> Option<Vec<Vec2>> {
    let origin = grid.origin();
    let ground = Ground { grid, origin: Vec2::new(origin.x, origin.z), size: grid.grid_size(), yard };
    if ground.clear(from, to, half) { return Some(Vec::new()); }
    let (start, goal) = (ground.cell(from), ground.cell(to));
    if !ground.inside(start) || !ground.inside(goal) { return None; }
    let width = grid.width();
    let index = |c: IVec2| (c.y * width + c.x) as usize;
    let mut best = vec![u32::MAX; (width * grid.height()) as usize];
    let mut came = vec![0u8; best.len()];
    let around = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)].map(IVec2::from);
    let guess = |c: IVec2| {
        let d = (goal - c).abs();
        (10 * d.max_element() + 4 * d.min_element()) as u32
    };
    let mut open = BinaryHeap::from([Reverse((guess(start), 0u32, start.x, start.y))]);
    best[index(start)] = 0;
    let mut seen = 0;
    loop {
        let Reverse((_, cost, x, y)) = open.pop()?;
        let at = IVec2::new(x, y);
        if at == goal { break; }
        if cost > best[index(at)] { continue; }
        seen += 1;
        if seen > PATIENCE { return None; }
        let free = around.map(|d| ground.open(at + d));
        for (k, d) in around.into_iter().enumerate() {
            let next = at + d;
            if !ground.inside(next) { continue; }
            // No squeezing between two corners.
            let squeezed = k >= 4 && !(free[k - 4] && free[(k - 3) % 4]);
            let mut step = if k < 4 { 10 } else { 14 };
            if !free[k] || squeezed { step += SOLID; }
            // Keep a little off the walls, as people do.
            if around[..4].iter().any(|&n| !ground.open(next + n)) { step += 6; }
            let total = cost + step;
            if total < best[index(next)] {
                best[index(next)] = total;
                came[index(next)] = k as u8;
                open.push(Reverse((total + guess(next), total, next.x, next.y)));
            }
        }
    }
    let mut cells = vec![to];
    let mut at = goal;
    while at != start {
        at -= around[came[index(at)] as usize];
        cells.push(ground.center(at));
    }
    *cells.last_mut()? = from;
    cells.reverse();
    // Pull the string tight.
    let mut bends = Vec::new();
    let mut here = 0;
    while here + 1 < cells.len() {
        let next = (here + 2..cells.len()).rev()
            .find(|&k| ground.clear(cells[here], cells[k], half)).unwrap_or(here + 1);
        if next + 1 < cells.len() { bends.push(cells[next]); }
        here = next;
    }
    Some(bends)
}

/// Whether a route found earlier can still be walked.
fn holds(grid: &PathfindingGrid, from: Vec2, bends: &[Vec2], to: Vec2, yard: Yard) -> bool {
    let origin = grid.origin();
    let ground = Ground { grid, origin: Vec2::new(origin.x, origin.z), size: grid.grid_size(), yard };
    let mut last = from;
    bends.iter().chain([&to]).all(|&next| ground.clear(std::mem::replace(&mut last, next), next, 0.))
}

/// Nobody turns on the spot: round every bend a little.
pub(super) fn rounded(points: &[Vec2]) -> Vec<Vec2> {
    let mut out = Vec::with_capacity(points.len() * 4);
    out.extend(points.first());
    for leg in points.windows(3) {
        let [a, corner, b] = [leg[0], leg[1], leg[2]];
        let room = |p: Vec2| (p.distance(corner) * 0.45).min(14.);
        let (p, q) = (corner + (a - corner).normalize_or_zero() * room(a), corner + (b - corner).normalize_or_zero() * room(b));
        out.extend([0., 0.25, 0.5, 0.75, 1.].map(|t| p.lerp(corner, t).lerp(corner.lerp(q, t), t)));
    }
    if points.len() > 1 { out.extend(points.last()); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_keeps_the_ends_and_stays_near_the_bend() {
        let bend = [Vec2::ZERO, Vec2::new(100., 0.), Vec2::new(100., 100.)];
        let line = rounded(&bend);
        assert_eq!((line[0], *line.last().unwrap()), (bend[0], bend[2]));
        let gap = line.iter().map(|p| p.distance(bend[1])).fold(f32::MAX, f32::min);
        assert!(gap > 1. && gap < 10.);
        assert_eq!(rounded(&bend[..2]), bend[..2]);
    }
}
