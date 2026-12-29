//! Shared scratch for a batch of ground orders. Discover terrain clearance
//! once per visited cell, independent of transient occupancy. On a retry, price
//! parked hulls separately and check that the vehicle can enter its first leg.
//! Special surfaces and difficult searches fall back to the layered solver.
mod capacity;
use super::{GridPos, KindOf, Object, PathfindingGrid, SURFACE_GROUND};
pub(in crate::game_logic) use capacity::FormationRoutes;
use glam::Vec3;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

#[derive(Default)]
pub(in crate::game_logic) struct RankRoutes {
    clearance: Vec<u8>,
    seen: Vec<u32>,
    cost: Vec<u32>,
    parent: Vec<usize>,
    heap: BinaryHeap<Reverse<(u32, u32, usize)>>,
    generation: u32,
    avoid_parked: bool,
    searches: usize,
    expanded: usize,
}

fn open_ground(grid: &PathfindingGrid, p: GridPos) -> bool {
    grid.is_valid_pos(p)
        && grid.in_logical_extent(p)
        && !grid.is_static_blocked(p)
        && grid.cell_passable_for(p, SURFACE_GROUND, false)
}

impl RankRoutes {
    fn clearance(&mut self, grid: &PathfindingGrid, p: GridPos) -> u8 {
        if !grid.is_valid_pos(p) {
            return 0;
        }
        let i = (p.y * grid.width + p.x) as usize;
        if self.clearance[i] == u8::MAX {
            let open = |at| open_ground(grid, at);
            self.clearance[i] = if !open(p) {
                0
            } else if (-1..=1).all(|x| (-1..=1).all(|y| open(GridPos::new(p.x + x, p.y + y)))) {
                2
            } else {
                1
            };
        }
        self.clearance[i]
    }

    // Supercover in cell space, testing both corner neighbours on ties.
    fn clear(&mut self, grid: &PathfindingGrid, mut p: GridPos, q: GridPos, width: u8) -> bool {
        let (dx, dy) = (q.x - p.x, q.y - p.y);
        let (sx, sy) = (dx.signum(), dy.signum());
        let (mut x, mut y) = (dy.abs(), dx.abs());
        while p != q {
            let (step_x, step_y) = (x <= y, y <= x);
            if step_x
                && step_y
                && (self.clearance(grid, GridPos::new(p.x + sx, p.y)) < width
                    || self.clearance(grid, GridPos::new(p.x, p.y + sy)) < width)
            {
                return false;
            }
            if step_x {
                p.x += sx;
                x += 2 * dy.abs();
            }
            if step_y {
                p.y += sy;
                y += 2 * dx.abs();
            }
            if self.clearance(grid, p) < width
                || (self.avoid_parked && p != q && grid.parked.get(&p) == Some(&true))
            {
                return false;
            }
        }
        true
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn route(
        &mut self,
        grid: &PathfindingGrid,
        actor: &Object,
        to: Vec3,
        retry: bool,
    ) -> Option<Vec<Vec3>> {
        self.search(grid, actor, to, retry, None)
    }

    fn search(
        &mut self,
        grid: &PathfindingGrid,
        actor: &Object,
        to: Vec3,
        retry: bool,
        load: Option<(&capacity::Traffic, f32)>,
    ) -> Option<Vec<Vec3>> {
        if self.clearance.is_empty() {
            let n = (grid.width as usize).checked_mul(grid.height as usize)?;
            if n == 0 || n > 1_048_576 {
                return None;
            }
            self.clearance.resize(n, u8::MAX);
        }
        self.searches += 1;
        self.avoid_parked = retry && !grid.parked.is_empty();
        let from = actor.get_position();
        let vehicle = !actor.is_kind_of(KindOf::Infantry);
        let width = if vehicle { 2 } else { 1 };
        let sweep_exit = vehicle && retry;
        let (a, b) = (grid.world_to_grid(from), grid.world_to_grid(to));
        // A blocked spawn can leave its own cell. Never extend that exception
        // to a blocked goal, another blocked cell, or a start outside the map.
        let blocked_start = self.clearance(grid, a) == 0;
        if blocked_start && !(sweep_exit && grid.is_valid_pos(a) && grid.in_logical_extent(a)) {
            return None;
        }
        // Only the first step off a blocked spawn may still overlap it.
        let adjacent_exit = blocked_start && a.x.abs_diff(b.x).max(a.y.abs_diff(b.y)) == 1;
        let goal_width = if adjacent_exit { 1 } else { width };
        if self.clearance(grid, b) < goal_width {
            return None;
        }

        // The actual hull can be off-center or still pointing into a corner.
        // Check the same first leg during expansion and shortcut selection.
        let point = |cell| {
            if cell == b {
                return to;
            }
            let (x, z) = grid.cell_center_xz(cell);
            Vec3::new(x, from.y, z)
        };
        let can_leave = |cell| !sweep_exit || grid.ground_step_clear(actor, from, point(cell));
        // The search uses grid centers. A unit standing near a cell edge
        // can cross a different row on the actual first or last segment.
        let exact = |a, b| grid.ground_leg_clear(a, b, SURFACE_GROUND, false);
        if self.clear(grid, a, b, width) && can_leave(b) && exact(from, to) {
            return Some(vec![from, to]);
        }
        if a == b {
            return None;
        }

        // Most orders cross open ground. Only a detour needs the much
        // larger A* tables. Each later search reuses them by generation.
        if self.seen.is_empty() {
            let n = self.clearance.len();
            self.seen.resize(n, 0);
            self.cost.resize(n, 0);
            self.parent.resize(n, 0);
        }
        let index = |p: GridPos| (p.y * grid.width + p.x) as usize;
        let pos = |i: usize| GridPos::new(i as i32 % grid.width, i as i32 / grid.width);
        let h = |p: GridPos| {
            let (x, y) = (p.x.abs_diff(b.x), p.y.abs_diff(b.y));
            11 * x.max(y) + 5 * x.min(y)
        };
        self.generation += 1;
        self.heap.clear();
        self.heap.push(Reverse((h(a), 0, index(a))));
        self.seen[index(a)] = self.generation;
        self.cost[index(a)] = 0;
        let limit = self.expanded + 4096;
        while let Some(Reverse((_, cost, i))) = self.heap.pop() {
            if self.cost[i] != cost {
                continue;
            }
            let p = pos(i);
            if p == b {
                break;
            }
            self.expanded += 1;
            if self.expanded >= limit {
                return None;
            }
            // Match the shortcut test even when the route cannot be smoothed.
            // Paying a penalty cannot make a one-cell gap wide enough for a tank.
            let needed = if p == a && blocked_start { 1 } else { width };
            for (x, y) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ] {
                let q = GridPos::new(p.x + x, p.y + y);
                if self.clearance(grid, q) < needed {
                    continue;
                }
                let diagonal = x != 0 && y != 0;
                if diagonal
                    && (self.clearance(grid, GridPos::new(p.x + x, p.y)) < needed
                        || self.clearance(grid, GridPos::new(p.x, p.y + y)) < needed)
                {
                    continue;
                }
                if p == a && !can_leave(q) {
                    continue;
                }
                // A parked tank is expensive but never seals off a goal.
                // Keep the same distinction during shortcut selection above.
                let toll = if self.avoid_parked {
                    match grid.parked.get(&q) {
                        Some(true) => 48,
                        Some(false) if vehicle => 9,
                        _ => 0,
                    }
                } else {
                    0
                };
                let queue = load.map_or(0, |(traffic, price)| {
                    (price * traffic.cost(grid, q, x, y)) as u32
                });
                let g = cost + toll + queue + if diagonal { 14 } else { 10 };
                let j = index(q);
                if self.seen[j] == self.generation && self.cost[j] <= g {
                    continue;
                }
                self.seen[j] = self.generation;
                self.cost[j] = g;
                self.parent[j] = i;
                self.heap.push(Reverse((g + h(q), g, j)));
            }
        }
        if self.seen[index(b)] != self.generation {
            return None;
        }
        let mut path = vec![to];
        let (mut end, mut here) = (b, b);
        while here != a {
            let prev = pos(self.parent[index(here)]);
            if end != here
                && (!self.clear(grid, end, prev, width) || (prev == a && !can_leave(end)))
            {
                path.push(point(here));
                end = here;
            }
            here = prev;
        }
        path.push(from);
        path.reverse();
        let last = path.len() - 1;
        if !exact(from, path[1]) || !exact(path[last - 1], to) {
            return None;
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{HostGeometryType, LocomotorAppearance, ObjectId, Team, ThingTemplate};
    use generals_sim::pathfinding::PathfindCellType;

    pub(super) fn mover(kind: KindOf, at: Vec3) -> Object {
        let mut template = ThingTemplate::new("RankMover");
        template.add_kind_of(kind).set_health(100.);
        if kind == KindOf::Vehicle {
            template.geometry.geometry_info.authored = true;
            template.geometry.geometry_info.geom_type = HostGeometryType::Box;
            template.geometry.geometry_info.major_radius = 18.;
            template.geometry.geometry_info.minor_radius = 17.;
            template.geometry.geometry_info.height = 10.;
        }
        let mut actor = Object::new(template, ObjectId(1), Team::USA);
        actor.motion.locomotor.loco_appearance = if kind == KindOf::Vehicle {
            LocomotorAppearance::Treads
        } else {
            LocomotorAppearance::LegsTwo
        };
        actor.set_position(at);
        actor
    }

    #[test]
    fn an_off_center_start_cannot_clip_a_wall_missed_by_the_cell_line() {
        let mut grid = PathfindingGrid::new(240., 120., 10.);
        let from = Vec3::new(51., 0., 19.);
        let to = Vec3::new(151., 0., 49.);
        grid.set_blocked(GridPos::new(6, 2), true);
        let walker = mover(KindOf::Infantry, from);
        assert!(!grid.ground_leg_clear(from, to, SURFACE_GROUND, false));
        if let Some(path) = RankRoutes::default().route(&grid, &walker, to, false) {
            assert!(path.len() > 2);
            assert!(
                path.windows(2)
                    .all(|leg| { grid.ground_leg_clear(leg[0], leg[1], SURFACE_GROUND, false) })
            );
        }
    }

    #[test]
    fn a_clear_column_needs_no_search_tables_until_it_meets_a_wall() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        let (from, to) = (Vec3::new(45., 0., 45.), Vec3::new(345., 0., 45.));
        let tank = mover(KindOf::Vehicle, from);
        let mut routes = RankRoutes::default();
        grid.set_blocked(GridPos::new(20, 12), true);
        assert_eq!(routes.route(&grid, &tank, to, false).unwrap(), [from, to]);
        assert!(routes.seen.is_empty() && routes.cost.is_empty() && routes.parent.is_empty());
        let next = Vec3::new(345., 0., 195.);
        assert!(routes.route(&grid, &tank, next, false).unwrap().len() > 2);
        assert_eq!(routes.generation, 1);
    }

    #[test]
    fn tanks_detour_around_a_footpath_or_defer_to_the_layered_solver() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        let (from, to) = (Vec3::new(55., 0., 85.), Vec3::new(345., 0., 85.));
        let tank = mover(KindOf::Vehicle, from);
        let walker = mover(KindOf::Infantry, from);
        for y in 0..31 {
            if y != 8 {
                grid.set_cell_type(GridPos::new(20, y), PathfindCellType::Cliff);
            }
        }
        let mut routes = RankRoutes::default();
        for retry in [false, true] {
            let path = routes.route(&grid, &tank, to, retry).unwrap();
            assert!(path.iter().any(|p| p.z >= 320.));
            for leg in path.windows(2) {
                assert!(routes.clear(
                    &grid,
                    grid.world_to_grid(leg[0]),
                    grid.world_to_grid(leg[1]),
                    2
                ));
            }
        }
        for y in 31..40 {
            grid.set_cell_type(GridPos::new(20, y), PathfindCellType::Cliff);
        }
        let mut routes = RankRoutes::default();
        assert!(routes.route(&grid, &tank, to, false).is_none());
        assert_eq!(
            routes.route(&grid, &walker, to, false),
            Some(vec![from, to])
        );
    }

    #[test]
    fn a_diagonal_vehicle_step_needs_clearance_on_both_shoulders() {
        let mut grid = PathfindingGrid::new(150., 150., 10.);
        grid.set_blocked(GridPos::new(7, 4), true);
        grid.set_blocked(GridPos::new(4, 7), true);
        let (from, to) = (Vec3::new(55., 0., 55.), Vec3::new(65., 0., 65.));
        let mut routes = RankRoutes::default();
        let detour = routes
            .route(&grid, &mover(KindOf::Vehicle, from), to, false)
            .unwrap();
        assert!(detour.len() > 2);
        assert_eq!(
            routes.route(&grid, &mover(KindOf::Infantry, from), to, false),
            Some(vec![from, to])
        );
    }

    #[test]
    fn stalled_tank_keeps_a_clear_first_leg_even_after_smoothing() {
        let mut grid = PathfindingGrid::new(320., 320., 10.);
        grid.set_blocked(GridPos::new(10, 10), true);
        let (from, to) = (Vec3::new(81., 0., 84.), Vec3::new(205., 0., 85.));
        let tank = mover(KindOf::Vehicle, from);
        let mut routes = RankRoutes::default();
        // The centerline has a full cell of clearance. The near corner of
        // this tank still clips the wall on the first eastbound step.
        assert_eq!(routes.route(&grid, &tank, to, false).unwrap(), [from, to]);
        assert!(!grid.ground_step_clear(&tank, from, Vec3::new(95., 0., 85.)));
        assert!(!grid.ground_step_clear(&tank, from, to));
        let detour = routes.route(&grid, &tank, to, true).unwrap();
        assert!(detour.len() > 2);
        assert!(grid.ground_step_clear(&tank, from, detour[1]));
        assert_eq!(detour.last(), Some(&to));
        let same_cell = Vec3::new(89., 0., 85.);
        assert!(routes.route(&grid, &tank, same_cell, true).is_none());
    }

    #[test]
    fn a_stalled_vehicle_can_exit_a_blocked_start_but_not_enter_it() {
        let mut grid = PathfindingGrid::new(320., 320., 10.);
        grid.set_blocked(GridPos::new(10, 10), true);
        let (from, to) = (Vec3::new(105., 0., 105.), Vec3::new(115., 0., 105.));
        let mut tank = mover(KindOf::Vehicle, from);
        let mut routes = RankRoutes::default();
        assert_eq!(routes.route(&grid, &tank, to, true).unwrap(), [from, to]);
        tank.set_position(to);
        assert!(routes.route(&grid, &tank, from, true).is_none());
    }

    #[test]
    fn retries_route_around_parked_armor_and_release_the_lane_when_it_leaves() {
        let mut grid = PathfindingGrid::new(320., 320., 10.);
        let (a, b) = (Vec3::new(35., 0., 155.), Vec3::new(285., 0., 155.));
        let tank = (
            glam::Vec2::splat(155.),
            glam::Vec2::X,
            glam::Vec2::new(16., 9.),
        );
        grid.mark_parked(std::iter::once(tank));
        let mut routes = RankRoutes::default();
        let actor = mover(KindOf::Vehicle, a);
        let detour = routes.route(&grid, &actor, b, true).unwrap();
        assert!(detour.len() > 2);
        for leg in detour.windows(2) {
            let from = grid.world_to_grid(leg[0]);
            let to = grid.world_to_grid(leg[1]);
            assert_ne!(grid.parked.get(&to), Some(&true));
            assert!(routes.clear(&grid, from, to, 2));
        }
        grid.mark_parked(std::iter::empty());
        assert_eq!(routes.route(&grid, &actor, b, true).unwrap(), [a, b]);
    }

    #[test]
    fn a_batch_reuses_clearance_without_reusing_a_previous_path() {
        let mut grid = PathfindingGrid::new(320., 320., 10.);
        for i in 0..23 {
            grid.set_cell_type(GridPos::new(12, i), PathfindCellType::Impassable);
        }
        let mut routes = RankRoutes::default();
        let (a, b) = (Vec3::new(35., 0., 35.), Vec3::new(255., 0., 35.));
        for (from, to) in [(a, b), (b, a)] {
            let path = routes
                .route(&grid, &mover(KindOf::Vehicle, from), to, false)
                .unwrap();
            assert_eq!((path.first(), path.last()), (Some(&from), Some(&to)));
            assert!(path.len() >= 3);
            assert!(
                path.windows(2)
                    .all(|w| grid.solid_contact(w[0], w[1], false).is_none())
            );
        }
        let above = Vec3::new(35., 0., 255.);
        assert_eq!(
            routes.route(&grid, &mover(KindOf::Infantry, a), above, false),
            Some(vec![a, above])
        );
        assert_eq!(
            routes.route(&grid, &mover(KindOf::Vehicle, above), above, false),
            Some(vec![above, above])
        );
        assert_eq!(
            routes.route(
                &grid,
                &mover(KindOf::Infantry, a),
                Vec3::new(125., 0., 35.),
                false
            ),
            None
        );
        assert_eq!(routes.searches, 5);
    }

    #[test]
    fn rank_shortcuts_cannot_cut_corners_or_cross_water() {
        let mut grid = PathfindingGrid::new(100., 100., 10.);
        grid.set_cell_type(GridPos::new(1, 0), PathfindCellType::Water);
        grid.set_cell_type(GridPos::new(0, 1), PathfindCellType::Impassable);
        let mut routes = RankRoutes::default();
        let actor = mover(KindOf::Infantry, Vec3::new(5., 0., 5.));
        assert!(
            routes
                .route(&grid, &actor, Vec3::new(45., 0., 45.), false)
                .is_none()
        );
    }
}
