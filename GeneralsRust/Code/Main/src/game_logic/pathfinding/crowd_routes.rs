//! One search shared by everyone heading for the same place.
//!
//! The first few units of an order search for themselves. Once several want
//! the same neighbourhood, a single search grows outward from it, only as far
//! as the units that ask, and each later unit just walks downhill along it.
//! A hundred soldiers then cost about as much as one, and set off together.
use super::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

/// Requests for one neighbourhood before a shared search is worth it.
const CROWD: usize = 4;
/// Cells between a goal and the search centre that still share the search.
const REACH: i32 = 18;
/// Frames that requests count as the same crowd.
const TOGETHER: u64 = 45;
/// Frames before danger and wreckage are looked at afresh.
const FRESH: u64 = 150;
/// An army of all arms spreads over a dozen neighbourhoods. Too few kept, and
/// their searches push each other out and start over for every unit.
const KEPT: usize = 32;
const FAR: u32 = u32::MAX;

/// What makes two travellers see the same ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Traveller {
    pub surfaces: u32,
    pub crusher: bool,
    pub foot: bool,
    pub human: bool,
}

impl Traveller {
    fn passes(self, grid: &PathfindingGrid, at: GridPos) -> bool {
        grid.is_valid_pos(at)
            && (!self.human || grid.in_logical_extent(at))
            && grid.cell_type(at) != PathfindCellType::Cliff
            && grid.cell_passable_for_layer(at, PathfindLayerEnum::Ground, self.surfaces, self.crusher)
    }

    fn wide(self, grid: &PathfindingGrid) -> bool {
        grid.courtesy && !self.foot && grid.query_path_diameter >= 2
    }

    // Like rank routes, reserve both shoulders for a vehicle. Check terrain
    // only: transient occupants must not close the road for the whole crowd.
    fn fits(self, grid: &PathfindingGrid, at: GridPos) -> bool {
        self.passes(grid, at)
            && (!self.wide(grid)
                || NEIGHBOR_STEPS
                    .iter()
                    .all(|&(dx, dy)| self.passes(grid, GridPos::new(at.x + dx, at.y + dy))))
    }

    /// Cost of standing here: danger, squeezes, and scraping along walls.
    fn toll(self, grid: &PathfindingGrid, at: GridPos, near_wall: bool) -> u32 {
        let mut toll = grid
            .hazard_cost(at, PathfindLayerEnum::Ground, self.foot)
            .max(0) as u32;
        if grid.is_pinched(at) {
            toll += 24;
        }
        if let Some(&inside) = grid.parked.get(&at) {
            toll += match (inside, self.foot) { (true, true) => 15, (true, false) => 30, (false, true) => 4, (false, false) => 8 };
        }
        if near_wall {
            toll += 5;
        }
        toll
    }

    fn open(self, grid: &PathfindingGrid, from: GridPos, to: GridPos, close: bool) -> bool {
        let mut open = true;
        let wide = self.wide(grid);
        let mut previous = from;
        generals_sim::pathfinding::visit_cell_line((from.x, from.y), (to.x, to.y), |via, c| {
            let at = GridPos::new(c.0, c.1);
            // The line visitor includes one of a diagonal's two shoulders.
            // A wide chassis must also fit on the other side of the corner.
            open = self.fits(grid, at)
                && (!wide
                    || previous.x == at.x
                    || previous.y == at.y
                    || self.fits(
                        grid,
                        GridPos::new(previous.x + at.x - via.0, previous.y + at.y - via.1),
                    ))
                && (close || at == from || grid.parked.get(&at) != Some(&true))
                && !grid.is_pinched(at)
                && grid.hazard_cost(at, PathfindLayerEnum::Ground, self.foot) == 0;
            previous = GridPos::new(via.0, via.1);
            open && (!wide || at != to)
        });
        open
    }

    /// Emit cells only once the probe succeeds. A blocked line needs no
    /// temporary allocation, and the probe may inspect a shoulder past the goal.
    fn append_line(from: GridPos, goal: GridPos, cells: &mut Vec<GridPos>) {
        generals_sim::pathfinding::visit_cell_line((from.x, from.y), (goal.x, goal.y), |_, c| {
            let next = GridPos::new(c.0, c.1);
            if next != from {
                cells.push(next);
            }
            next != goal
        });
    }

    fn straight(
        self,
        grid: &PathfindingGrid,
        start: GridPos,
        goal: GridPos,
    ) -> Option<Vec<GridPos>> {
        if !self.open(grid, start, goal, false) {
            return None;
        }
        let mut cells = vec![start];
        Self::append_line(start, goal, &mut cells);
        (cells.last() == Some(&goal)).then_some(cells)
    }
}

// Allocate costs only for reached parts of the grid. The eight possible
// directions leave room for a settled flag without narrowing the u32 cost.
const PAGE: usize = 256;
const SETTLED: u8 = 1 << 7;

#[derive(Debug)]
struct RoutePage {
    cost: [u32; PAGE],
    toward: [u8; PAGE],
}

/// A search growing outward from where the crowd is going.
#[derive(Debug)]
struct Shared {
    centre: GridPos,
    by: Traveller,
    wide: bool,
    terrain: u64,
    born: u64,
    pages: Vec<Option<Box<RoutePage>>>,
    edge: BinaryHeap<Reverse<(u32, u32)>>,
}

impl Shared {
    fn index(grid: &PathfindingGrid, at: GridPos) -> usize {
        at.y as usize * grid.width as usize + at.x as usize
    }

    fn new(grid: &PathfindingGrid, centre: GridPos, by: Traveller, born: u64) -> Self {
        let cells = grid.width as usize * grid.height as usize;
        let mut pages = Vec::new();
        pages.resize_with(cells.div_ceil(PAGE), || None);
        let mut search = Self {
            centre,
            by,
            wide: by.wide(grid),
            terrain: grid.terrain_gen,
            born,
            pages,
            edge: BinaryHeap::new(),
        };
        search.relax(Self::index(grid, centre), 0, 0);
        search
    }

    #[inline]
    fn cost(&self, i: usize) -> u32 {
        self.pages[i / PAGE]
            .as_ref()
            .map_or(FAR, |page| page.cost[i % PAGE])
    }

    #[inline]
    fn settled_direction(&self, i: usize) -> Option<usize> {
        let state = self.pages[i / PAGE].as_ref()?.toward[i % PAGE];
        (state & SETTLED != 0).then_some((state & !SETTLED) as usize)
    }

    #[inline]
    fn page_mut(&mut self, i: usize) -> &mut RoutePage {
        self.pages[i / PAGE].get_or_insert_with(|| {
            Box::new(RoutePage {
                cost: [FAR; PAGE],
                toward: [0; PAGE],
            })
        })
    }

    #[inline]
    fn relax(&mut self, i: usize, cost: u32, direction: u8) {
        let page = self.page_mut(i);
        let offset = i % PAGE;
        if cost < page.cost[offset] {
            page.cost[offset] = cost;
            page.toward[offset] = direction;
            self.edge.push(Reverse((cost, i as u32)));
        }
    }

    fn admits(&self, grid: &PathfindingGrid, at: GridPos) -> bool {
        if !self.wide {
            return self.by.passes(grid, at);
        }
        // A reached cell already passed this search's terrain and width test.
        grid.is_valid_pos(at) && (self.cost(Self::index(grid, at)) != FAR || self.by.fits(grid, at))
    }

    /// Grow until `start` is reached. Returns the number of cells looked at.
    fn grow(&mut self, grid: &PathfindingGrid, start: usize) -> usize {
        if self.settled_direction(start).is_some() {
            return 0;
        }
        let mut looked = 0;
        while let Some(Reverse((cost, cell))) = self.edge.pop() {
            let i = cell as usize;
            let state = &mut self.page_mut(i).toward[i % PAGE];
            if *state & SETTLED != 0 {
                continue;
            }
            *state |= SETTLED;
            looked += 1;
            let at = GridPos::new(cell as i32 % grid.width, cell as i32 / grid.width);
            // NEIGHBOR_STEPS visits the cardinal cells before the diagonals.
            // A narrow traveller uses the same four checks for the wall toll.
            // Wide vehicles pay it only for terrain, not for a tight shoulder.
            let adjacent = |n: usize| {
                let (dx, dy) = NEIGHBOR_STEPS[n];
                GridPos::new(at.x + dx, at.y + dy)
            };
            let shoulders: [bool; 4] = std::array::from_fn(|n| self.admits(grid, adjacent(n)));
            let near_wall = if self.wide {
                (0..4).any(|n| !self.by.passes(grid, adjacent(n)))
            } else {
                shoulders.contains(&false)
            };
            let toll = self.by.toll(grid, at, near_wall);
            for n in 0..NEIGHBOR_STEPS.len() {
                let from = adjacent(n);
                let allowed = if n < 4 {
                    shoulders[n]
                } else {
                    // The last diagonal joins shoulder 3 back to 0.
                    shoulders[n - 4] && shoulders[(n - 3) % 4] && self.admits(grid, from)
                };
                if !allowed {
                    continue;
                }
                let next = cost + toll + if n >= 4 { 14 } else { 10 };
                self.relax(Self::index(grid, from), next, n as u8);
            }
            // Keep the frontier complete for the next member of the crowd.
            if i == start {
                break;
            }
        }
        looked
    }

    /// Walk downhill, then peel off to this unit's own spot once it is in view.
    fn walk(&self, grid: &PathfindingGrid, start: GridPos, goal: GridPos) -> Option<Vec<GridPos>> {
        let mut at = start;
        let mut cells = vec![at];
        loop {
            let left = (at.x - goal.x).abs().max((at.y - goal.y).abs());
            if left <= REACH + 4 && self.by.open(grid, at, goal, left <= 4 || at == self.centre) {
                Traveller::append_line(at, goal, &mut cells);
                return (cells.last() == Some(&goal)).then_some(cells);
            }
            let i = Self::index(grid, at);
            if at == self.centre {
                return None;
            }
            let (dx, dy) = NEIGHBOR_STEPS[self.settled_direction(i)?];
            at = GridPos::new(at.x - dx, at.y - dy);
            cells.push(at);
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct CrowdRoutes {
    asked: VecDeque<(GridPos, Traveller, u64, u32)>,
    shared: Vec<Shared>,
}

fn near(a: GridPos, b: GridPos) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) <= REACH
}

impl PathfindingGrid {
    /// Look again at who stands where, before a batch of routes.
    pub(crate) fn mark_parked(&mut self, hulls: impl Iterator<Item = (glam::Vec2, glam::Vec2, glam::Vec2)>) {
        self.parked.clear();
        for (at, axis, half) in hulls {
            let reach = half.length() + 12.;
            let (lo, hi) = (at - reach, at + reach);
            let (lo, hi) = (self.world_to_grid(Vec3::new(lo.x, 0., lo.y)), self.world_to_grid(Vec3::new(hi.x, 0., hi.y)));
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let (cx, cy) = self.cell_center_xz(GridPos::new(x, y));
                    let d = glam::Vec2::new(cx, cy) - at;
                    let within = |room: f32| d.dot(axis).abs() < half.x + room && d.perp_dot(axis).abs() < half.y + room;
                    if within(12.) { *self.parked.entry(GridPos::new(x, y)).or_default() |= within(3.); }
                }
            }
        }
    }
}

impl CrowdRoutes {
    pub(super) fn len(&self) -> usize {
        self.shared.len()
    }

    pub(super) fn clear(&mut self) {
        self.asked.clear();
        self.shared.clear();
    }

    /// Cells from `start` to `goal` along the crowd's search, if there is a
    /// crowd going there, and the number of cells looked at to find them.
    pub(super) fn route(
        &mut self,
        grid: &PathfindingGrid,
        by: Traveller,
        unit: u32,
        start: GridPos,
        goal: GridPos,
        now: u64,
    ) -> (Option<Vec<GridPos>>, usize) {
        if !by.fits(grid, start) || !by.fits(grid, goal) {
            return (None, 0);
        }
        self.shared
            .retain(|s| s.terrain == grid.terrain_gen && now.wrapping_sub(s.born) < FRESH);
        let found = self
            .shared
            .iter()
            .position(|s| s.by == by && s.wide == by.wide(grid) && near(s.centre, goal));
        if found.is_none() {
            self.asked
                .retain(|a| now.wrapping_sub(a.2) < TOGETHER && a.3 != unit);
            self.asked.push_back((goal, by, now, unit));
            if self.asked.len() > 256 {
                self.asked.pop_front();
            }
            if self
                .asked
                .iter()
                .filter(|a| a.1 == by && near(a.0, goal))
                .nth(CROWD - 1)
                .is_none()
            {
                return (None, 0);
            }
        }
        if let Some(cells) = by.straight(grid, start, goal) {
            return (Some(cells), 0);
        }
        let which = found.unwrap_or_else(|| {
            if self.shared.len() == KEPT {
                self.shared.remove(0);
            }
            self.shared.push(Shared::new(grid, goal, by, now));
            self.shared.len() - 1
        });
        let shared = &mut self.shared[which];
        let i = Shared::index(grid, start);
        let looked = shared.grow(grid, i);
        // A long way round on the ground may mean a bridge is the real road.
        let (dx, dy) = ((start.x - goal.x).unsigned_abs(), (start.y - goal.y).unsigned_abs());
        let straight = 10 * dx.max(dy) + 4 * dx.min(dy);
        if shared.settled_direction(i).is_none()
            || (!grid.bridge_layers.is_empty() && shared.cost(i) > straight + straight / 3 + 100)
        {
            return (None, looked);
        }
        (shared.walk(grid, start, goal), looked)
    }
}

/// Fan a crowd out round a corner instead of letting everyone clip its tip.
/// `lane` is how far from the inside this unit passes; the ends stay put.
pub(super) fn take_lane(
    points: &mut [Vec3],
    lane: f32,
    mut clear: impl FnMut(Vec3, Vec3) -> bool,
) {
    for i in 1..points.len().saturating_sub(1) {
        let (before, at, after) = (points[i - 1], points[i], points[i + 1]);
        let back = (before - at).with_y(0.).normalize_or_zero();
        let on = (after - at).with_y(0.).normalize_or_zero();
        // Both legs lean toward the inside of the turn.
        let out = -(back + on);
        if out.length_squared() < 0.01 {
            continue;
        }
        let room = lane
            .min((before - at).with_y(0.).length() * 0.4)
            .min((after - at).with_y(0.).length() * 0.4);
        for share in [1.0, 0.5] {
            let moved = at + out.normalize() * (room * share);
            if clear(before, moved) && clear(moved, after) {
                points[i] = moved;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOOT: Traveller = Traveller {
        surfaces: generals_sim::pathfinding::SURFACE_GROUND,
        crusher: false,
        foot: true,
        human: false,
    };

    const TANK: Traveller = Traveller {
        foot: false,
        ..FOOT
    };

    #[test]
    fn local_search_crosses_pages_and_keeps_an_unfinished_frontier() {
        // One page per row. The four equidistant neighbors settle in index
        // order, so the cell on the next row is the fifth one examined.
        let grid = PathfindingGrid::new(PAGE as f32 * 10., 640., 10.);
        let centre = GridPos::new(128, 32);
        let mut shared = Shared::new(&grid, centre, FOOT, 0);
        let near = Shared::index(&grid, GridPos::new(128, 33));
        let far = Shared::index(&grid, GridPos::new(128, 34));
        assert_eq!(shared.grow(&grid, near), 5);
        assert_eq!(shared.pages.iter().flatten().count(), 5);
        assert_eq!(shared.cost(near), 10);
        assert_eq!(shared.cost(far), 20);
        assert_eq!(shared.settled_direction(far), None);
        assert_eq!(shared.grow(&grid, near), 0);
        assert!(shared.grow(&grid, far) > 0);
        assert_eq!(
            NEIGHBOR_STEPS[shared.settled_direction(far).unwrap()],
            (0, 1)
        );
        assert_eq!(shared.cost(0), FAR);
    }

    #[test]
    fn every_diagonal_requires_both_open_shoulders() {
        let centre = GridPos::new(4, 4);
        for &(dx, dy) in &NEIGHBOR_STEPS[4..] {
            for (block_x, block_y) in [(dx, 0), (0, dy)] {
                let mut grid = PathfindingGrid::new(90., 90., 10.);
                let blocked = GridPos::new(centre.x + block_x, centre.y + block_y);
                grid.set_cell_type(blocked, PathfindCellType::Impassable);
                let mut shared = Shared::new(&grid, centre, FOOT, 0);
                let diagonal = GridPos::new(centre.x + dx, centre.y + dy);
                assert_eq!(shared.grow(&grid, Shared::index(&grid, centre)), 1);
                assert_eq!(shared.cost(Shared::index(&grid, diagonal)), FAR);
                assert_eq!(shared.cost(Shared::index(&grid, blocked)), FAR);
            }
        }
    }

    #[test]
    fn enhanced_tanks_share_a_wide_detour_but_walkers_and_classic_keep_the_gap() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        grid.set_query_footprint(2, false);
        grid.courtesy = true;
        for y in 0..31 {
            if y != 8 {
                grid.set_cell_type(GridPos::new(20, y), PathfindCellType::Cliff);
            }
        }
        let (start, goal) = (GridPos::new(5, 8), GridPos::new(34, 8));
        assert!(TANK.straight(&grid, start, goal).is_none());
        assert!(FOOT.straight(&grid, start, goal).is_some());
        let mut crowd = CrowdRoutes::default();
        for unit in 1..=CROWD as u32 {
            let _ = crowd.route(&grid, TANK, unit, start, goal, 0);
        }
        let (route, looked) = crowd.route(&grid, TANK, 10, start, goal, 1);
        let route = route.unwrap();
        assert_eq!(looked, 0);
        assert!(route.iter().any(|p| p.x == 20 && p.y >= 32));
        assert!(route.iter().all(|&p| TANK.fits(&grid, p)));
        // Seal the detour. A fresh search must defer to the ordinary solver.
        for y in 31..40 {
            grid.set_cell_type(GridPos::new(20, y), PathfindCellType::Cliff);
        }
        let (route, looked) = crowd.route(&grid, TANK, 11, start, goal, 2);
        assert!(looked > 0);
        assert!(route.is_none());
        grid.courtesy = false;
        assert!(TANK.straight(&grid, start, goal).is_some());
    }

    #[test]
    fn tank_shortcuts_check_the_other_side_of_a_diagonal_step() {
        let mut grid = PathfindingGrid::new(150., 150., 10.);
        grid.set_query_footprint(2, false);
        grid.courtesy = true;
        let (start, goal) = (GridPos::new(5, 5), GridPos::new(6, 6));
        grid.set_blocked(GridPos::new(7, 4), true);
        assert!(TANK.fits(&grid, start) && TANK.fits(&grid, goal));
        assert!(TANK.straight(&grid, start, goal).is_none());
        assert!(FOOT.straight(&grid, start, goal).is_some());
    }

    #[test]
    fn a_crowd_shares_one_search_round_a_wall() {
        let mut system = PathfindingSystem::new(600., 600.);
        for y in 0..50 {
            system.grid.set_cell_type(GridPos::new(30, y), PathfindCellType::Impassable);
        }
        let mut crowd = CrowdRoutes::default();
        let mut later = 0;
        for n in 0..20 {
            let start = GridPos::new(10, 5 + n);
            let goal = GridPos::new(48 + n % 5, 10 + n / 5);
            let (cells, looked) = crowd.route(&system.grid, FOOT, n as u32 + 1, start, goal, 10);
            assert_eq!(cells.is_some(), n as usize >= CROWD - 1, "unit {n}");
            if n as usize >= CROWD {
                later += looked;
            }
            if let Some(cells) = cells {
                assert_eq!((cells[0], *cells.last().unwrap()), (start, goal));
                assert!(cells.iter().all(|&c| FOOT.passes(&system.grid, c)));
                assert!(cells.windows(2).all(|w| (w[0].x - w[1].x).abs().max((w[0].y - w[1].y).abs()) == 1));
            }
        }
        assert!(later < 1200, "later units nearly ride free: {later}");
        assert_eq!(crowd.len(), 1);
    }

    #[test]
    fn lanes_swing_wide_of_the_corner_and_keep_the_ends() {
        let ends = [Vec3::ZERO, Vec3::new(100., 0., 0.), Vec3::new(100., 0., 100.)];
        let mut wide = ends;
        take_lane(&mut wide, 20., |_, _| true);
        assert_eq!((wide[0], wide[2]), (ends[0], ends[2]));
        assert!(wide[1].x > 110. && wide[1].z < -10.);
        let mut walled = ends;
        take_lane(&mut walled, 20., |_, _| false);
        assert_eq!(walled, ends);
    }
}
