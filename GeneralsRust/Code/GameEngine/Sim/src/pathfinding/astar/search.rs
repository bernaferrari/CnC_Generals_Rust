//! One A* request. The grid and its callbacks are borrowed only for this search.
//! AIPathfind.cpp:5942-6694 (layer changes, line seeds and internalFindPath).

use super::super::cell::{
    COST_DIAGONAL, COST_ORTHOGONAL, PATHFIND_CELL_SIZE_F, SURFACE_AIR, ZONE_IMPASSABLE_COST,
};
use super::super::passability::TerrainStep;
use super::super::visit_cell_line;
use super::{
    AStarNode, AStarPathfinder, GridCoord, OCCUPANCY_REJECT_COST, OpenSet, PathfindCell,
    PathfindCellType, PathfindLayerEnum, SearchKey, SearchOptions, SearchPathNode, SearchScratch,
    SearchVisit, SearchVisits,
};
use PathfindLayerEnum::Ground;

type LayerGrid<'a> = Option<&'a [Vec<Option<PathfindCell>>]>;
type SearchResult = Result<(Vec<SearchPathNode>, usize), usize>;

pub(super) struct Search<'grid, 'rules> {
    grid: &'grid AStarPathfinder,
    goal: GridCoord,
    surfaces: u32,
    rules: SearchOptions<'rules>,
    goal_cost: Option<u32>,
    tunneling: bool,
}

impl<'grid, 'rules> Search<'grid, 'rules> {
    pub(super) fn new(
        grid: &'grid AStarPathfinder,
        goal: GridCoord,
        surfaces: u32,
        rules: SearchOptions<'rules>,
    ) -> Self {
        Self {
            grid,
            goal,
            surfaces,
            tunneling: rules.starts_tunneling,
            rules,
            goal_cost: None,
        }
    }

    pub(super) fn run(mut self, start: GridCoord) -> SearchResult {
        let (layer, start_cell) = self.grid.search_endpoint(start, self.rules.start_layer);
        let (dest, goal_cell) = self.grid.search_endpoint(self.goal, self.rules.dest_layer);
        if (!self.tunneling && !self.passable(start, start_cell))
            || !self.passable(self.goal, goal_cell)
        {
            return Err(0);
        }
        if start != self.goal && !self.tunneling && layer == Ground && dest == Ground {
            if self.can_seed()
                && start_cell.is_some_and(|cell| {
                    cell.get_connect_layer() == PathfindLayerEnum::Invalid
                        && cell.get_type() != PathfindCellType::Cliff
                })
                && let Some(path) = self.clear_ground_line(start)
            {
                // A seeded goal wins the second pop, even on a long line.
                return Ok((path, 2));
            }
            if !self.rules.allow_partial && self.ground_goal_blocked(start) {
                return Err(0);
            }
        }

        self.grid
            .with_scratch(|scratch| self.explore((start, layer), dest, scratch))
    }

    #[inline]
    fn terrain(&self, coord: GridCoord, cell: &PathfindCell) -> TerrainStep {
        self.grid.terrain_step(
            coord,
            cell,
            self.surfaces,
            self.rules.is_crusher,
            self.rules.ignore_cells,
        )
    }

    fn passable(&self, coord: GridCoord, cell: Option<&PathfindCell>) -> bool {
        cell.is_some_and(|c| self.terrain(coord, c).passable())
            || self.rules.force_passable.is_some_and(|force| force(coord))
    }

    fn can_seed(&self) -> bool {
        self.rules.seed_line_to_goal && !self.rules.downhill_only && !self.tunneling
    }

    /// A line seed can bypass an occupancy rejection, as can another layer.
    /// Cache the goal observation only when it cannot come from a bridge.
    fn ground_goal_blocked(&mut self, start: GridCoord) -> bool {
        if !self.grid.has_elevated_layer_near(self.goal) {
            self.goal_cost = self.rules.extra_cost.map(|cost| cost(self.goal, Ground));
        }
        let can_seed =
            |c| self.can_seed() && self.rules.line_cell_ok.is_none_or(|ok| ok(c, Ground));
        if self
            .goal_cost
            .is_some_and(|cost| cost >= OCCUPANCY_REJECT_COST)
            && !can_seed(self.goal)
        {
            return true;
        }
        self.rules.dozer_obstacle_ok.is_none()
            && self.grid.sealed_off(start, self.goal, |c| {
                self.rules.cell_allowed.is_none_or(|ok| ok(c))
                    && self.passable(c, self.grid.get_ground_cell(c))
                    && (self
                        .rules
                        .extra_cost
                        .is_none_or(|cost| cost(c, Ground) < OCCUPANCY_REJECT_COST)
                        || can_seed(c))
            })
    }

    fn explore(
        &mut self,
        start: SearchKey,
        dest: PathfindLayerEnum,
        scratch: &mut SearchScratch,
    ) -> SearchResult {
        let mut best = start;
        let mut distance = start.0.diagonal_distance(&self.goal);
        scratch
            .visits
            .insert(start, SearchVisit::open(0, None, false));
        enqueue(&mut scratch.open_set, start, 0, distance);

        let mut examined = 0;
        let mut layer = Ground;
        let mut elevated = None;
        while let Some((current, parent)) = scratch.pop_next() {
            examined += 1;
            let key = (current.coord, current.layer);
            if key == (self.goal, dest) {
                return Ok((
                    self.grid.reconstruct_path_with_layers(&scratch.visits, key),
                    examined,
                ));
            }
            let remaining = current.coord.diagonal_distance(&self.goal);
            if remaining < distance {
                distance = remaining;
                best = key;
            }
            if current.layer != layer {
                layer = current.layer;
                elevated = self.grid.layer_grid_slice(layer);
            }
            self.expand(current, parent, elevated, scratch);
        }
        if self.rules.allow_partial {
            Ok((
                self.grid
                    .reconstruct_path_with_layers(&scratch.visits, best),
                examined,
            ))
        } else {
            Err(examined)
        }
    }

    /// Fast path and ordinary line seeds share the same admission rules.
    fn line_clear(
        &self,
        coord: GridCoord,
        cell: Option<&PathfindCell>,
        from: PathfindLayerEnum,
    ) -> bool {
        self.rules.cell_allowed.is_none_or(|ok| ok(coord))
            && self.passable(coord, cell)
            && cell.is_some_and(|cell| {
                (cell.get_layer() != Ground
                    || self
                        .grid
                        .zone_passable_in_bounds(coord.x as usize, coord.y as usize))
                    && !cell.is_pinched()
                    && cell.get_type() != PathfindCellType::Cliff
            })
            && self.rules.line_cell_ok.is_none_or(|ok| ok(coord, from))
    }

    fn clear_ground_line(&self, start: GridCoord) -> Option<Vec<SearchPathNode>> {
        let node = |coord| SearchPathNode {
            coord,
            layer: Ground,
            blocked_by_ally: false,
            is_cliff: false,
        };
        let mut path = vec![node(start)];
        visit_cell_line(
            (start.x, start.y),
            (self.goal.x, self.goal.y),
            |_, (x, y)| {
                let coord = GridCoord::new(x, y);
                if !self.line_clear(coord, self.grid.get_ground_cell(coord), Ground) {
                    return false;
                }
                path.push(node(coord));
                coord != self.goal
            },
        );
        path.last()
            .is_some_and(|node| node.coord == self.goal)
            .then_some(path)
    }

    pub(super) fn seed_line(
        &self,
        parent: GridCoord,
        mut cost: u32,
        elevated: LayerGrid<'_>,
        parent_cell: Option<&PathfindCell>,
        open: &mut OpenSet,
        visits: &mut SearchVisits,
    ) {
        let mut previous = (parent, parent_cell.map(PathfindCell::get_layer));
        let resolve = |c| self.grid.get_cell_with_layer_grid(c, elevated);
        visit_cell_line(
            (parent.x, parent.y),
            (self.goal.x, self.goal.y),
            |(x, y), (tx, ty)| {
                let from = GridCoord::new(x, y);
                let to = GridCoord::new(tx, ty);
                let layer = if previous.0 == from {
                    previous.1
                } else {
                    resolve(from).map(PathfindCell::get_layer)
                };
                let Some(layer) = layer else { return false };
                let Some(cell) = resolve(to) else {
                    return false;
                };
                let target = (to, cell.get_layer());
                previous = (to, Some(target.1));

                let clear = || self.line_clear(to, Some(cell), layer);
                let pass = if layer == Ground && target.1 == Ground && visits.dense_enabled() {
                    visits.ground_line_clear_idx(ty as usize * self.grid.width + tx as usize, clear)
                } else {
                    clear()
                };
                if !pass {
                    return false;
                }

                // Only a line seed may improve a previously visited cell. Even when
                // keeping the old parent, it clears the ally flag and inherits its cost.
                let next = cost.saturating_add(COST_ORTHOGONAL / 2);
                if let Some(visit) = visits.get_mut(&target) {
                    if next >= visit.g_score {
                        visit.blocked_by_ally = false;
                        cost = visit.g_score;
                        return true;
                    }
                    *visit = SearchVisit::open(next, Some((from, layer)), false);
                } else {
                    visits.insert(target, SearchVisit::open(next, Some((from, layer)), false));
                }
                enqueue(open, target, next, to.diagonal_distance(&self.goal));
                cost = next;
                true
            },
        );
    }
}

impl SearchScratch {
    /// Stale heap entries never count against the host's search budget.
    fn pop_next(&mut self) -> Option<(AStarNode, Option<GridCoord>)> {
        let mut parent = None;
        let node = self.open_set.pop_live(|node| {
            let Some(accepted) = self.visits.accept_and_close(node) else {
                return false;
            };
            parent = accepted;
            true
        })?;
        Some((node, parent))
    }
}

#[inline]
fn enqueue(open: &mut OpenSet, (coord, layer): SearchKey, g_score: u32, heuristic: u32) {
    open.push(AStarNode {
        coord,
        layer,
        g_score,
        f_score: g_score.saturating_add(heuristic),
        enqueue_order: 0,
    });
}

// Orthogonal neighbors must come first. Each diagonal needs at least one
// adjacent orthogonal opening (AIPathfind.cpp:6125-6128, 6181-6185).
const DIRECTIONS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];
const ADJACENT: [u8; 4] = [0b0011, 0b0110, 0b1100, 0b1001];

/// Resolve the three columns once per expansion. An absent or impassable
/// elevated slot falls back to the underlying ground cell.
struct Column<'a> {
    ground: &'a [PathfindCell],
    elevated: &'a [Option<PathfindCell>],
}

impl<'a> Column<'a> {
    fn at(grid: &'a AStarPathfinder, layer: LayerGrid<'a>, x: i32) -> Self {
        let x = x as usize;
        Self {
            ground: grid.ground_column(x).unwrap_or_default(),
            elevated: layer
                .and_then(|cells| cells.get(x))
                .map(Vec::as_slice)
                .unwrap_or_default(),
        }
    }

    #[inline]
    fn cell(&self, y: i32) -> Option<&'a PathfindCell> {
        let y = y as usize;
        let ground = self.ground.get(y)?;
        Some(
            self.elevated
                .get(y)
                .and_then(Option::as_ref)
                .filter(|c| c.get_type() != PathfindCellType::Impassable)
                .unwrap_or(ground),
        )
    }
}

/// State shared by the eight steps out of a single cell. Height observations
/// are lazy because they may involve a host terrain query.
struct Expansion {
    current: AStarNode,
    previous_direction: Option<(i32, i32)>,
    height: Option<f32>,
    open_sides: u8,
    interior_zone_passable: Option<bool>,
}

impl Expansion {
    fn new(grid: &AStarPathfinder, current: AStarNode, parent: Option<GridCoord>) -> Self {
        let GridCoord { x, y } = current.coord;
        let size = AStarPathfinder::ZONE_BLOCK_SIZE as usize;
        let interior = |v: i32| (v as usize % size).wrapping_sub(1) < size - 2;
        Self {
            current,
            previous_direction: parent.map(|p| (x - p.x, y - p.y)),
            height: None,
            open_sides: 0,
            interior_zone_passable: (interior(x) && interior(y))
                .then(|| grid.zone_passable_in_bounds(x as usize, y as usize)),
        }
    }

    #[inline]
    fn height_at_start(&mut self, read: &dyn Fn(GridCoord) -> f32) -> f32 {
        *self.height.get_or_insert_with(|| read(self.current.coord))
    }
}

struct Neighbor<'a> {
    coord: GridCoord,
    cell: &'a PathfindCell,
    direction: usize,
}

impl Neighbor<'_> {
    fn key(&self) -> SearchKey {
        (self.coord, self.cell.get_layer())
    }

    fn diagonal(&self) -> bool {
        self.direction >= 4
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Admission {
    Natural,
    Forced,
    Dozer,
    Tunnel,
}

impl Search<'_, '_> {
    fn expand(
        &mut self,
        current: AStarNode,
        parent: Option<GridCoord>,
        layer: LayerGrid<'_>,
        scratch: &mut SearchScratch,
    ) {
        let GridCoord { x, y } = current.coord;
        if !self.grid.in_bounds(current.coord) {
            return;
        }
        let columns = [x - 1, x, x + 1].map(|cx| Column::at(self.grid, layer, cx));
        let center = columns[1].cell(y);
        if let Some(cell) = center {
            self.grid.change_layer(
                &current,
                cell.get_connect_layer(),
                &mut scratch.open_set,
                &mut scratch.visits,
            );
        }
        if self.can_seed() {
            self.seed_line(
                current.coord,
                current.g_score,
                layer,
                center,
                &mut scratch.open_set,
                &mut scratch.visits,
            );
        }

        let mut expansion = Expansion::new(self.grid, current, parent);
        for (direction, (dx, dy)) in DIRECTIONS.into_iter().enumerate() {
            let Some(cell) = columns[(dx + 1) as usize].cell(y + dy) else {
                continue;
            };
            let step = Neighbor {
                coord: GridCoord::new(x + dx, y + dy),
                cell,
                direction,
            };
            self.visit_neighbor(&mut expansion, step, scratch);
        }
    }

    #[inline]
    fn visit_neighbor(
        &mut self,
        expansion: &mut Expansion,
        step: Neighbor<'_>,
        scratch: &mut SearchScratch,
    ) {
        let key = step.key();
        let dense = key.1 == Ground && scratch.visits.dense_enabled();
        let index = step.coord.y as usize * self.grid.width + step.coord.x as usize;
        // Ordinary expansion never reopens or re-costs a visited cell.
        let seen = if dense {
            scratch.visits.contains_ground_idx(index)
        } else {
            scratch.visits.contains_key(&key)
        };
        if seen
            || self.rules.cell_allowed.is_some_and(|ok| !ok(step.coord))
            || (step.diagonal() && expansion.open_sides & ADJACENT[step.direction - 4] == 0)
        {
            return;
        }

        let Some(cost) = self.step_cost(expansion, &step) else {
            return;
        };
        let current = &expansion.current;
        let total = current.g_score.saturating_add(cost);
        let ally = self
            .rules
            .blocked_by_ally
            .is_some_and(|observe| observe(step.coord, current.layer));
        let visit = SearchVisit::open(total, Some((current.coord, current.layer)), ally);
        if dense {
            scratch.visits.insert_ground_idx(index, visit);
        } else {
            scratch.visits.insert(key, visit);
        }
        let estimate = if self.tunneling {
            0
        } else {
            step.coord.diagonal_distance(&self.goal)
        };
        enqueue(&mut scratch.open_set, key, total, estimate);
    }

    #[inline]
    fn admit(&self, step: &Neighbor<'_>, terrain: &TerrainStep) -> Option<Admission> {
        // The host observes every candidate, even naturally passable ones.
        let forced = self
            .rules
            .force_passable
            .is_some_and(|force| force(step.coord));
        if terrain.passable() {
            Some(Admission::Natural)
        } else if forced {
            Some(Admission::Forced)
        } else if step.cell.get_type() == PathfindCellType::Obstacle
            && self
                .rules
                .dozer_obstacle_ok
                .is_some_and(|ok| ok(step.coord))
        {
            Some(Admission::Dozer)
        } else {
            self.tunneling.then_some(Admission::Tunnel)
        }
    }

    #[inline]
    fn step_cost(&mut self, expansion: &mut Expansion, step: &Neighbor<'_>) -> Option<u32> {
        let terrain = self.terrain(step.coord, step.cell);
        let admission = self.admit(step, &terrain)?;
        let mut height = None;
        if self.rules.downhill_only
            && let Some(read) = self.rules.ground_height
        {
            let from = expansion.height_at_start(read);
            let to = read(step.coord);
            if from < to {
                return None;
            }
            height = Some(to);
        }

        // Even an occupied side opens a diagonal. A dozer-only side never does.
        if !step.diagonal() && admission != Admission::Dozer {
            expansion.open_sides |= 1 << step.direction;
        }
        let mut cost = self.movement_cost(expansion, step, &terrain, admission);
        let occupancy = self.occupancy_cost(step.coord, expansion.current.layer);
        let rejected = occupancy >= OCCUPANCY_REJECT_COST;
        if rejected && !self.tunneling {
            return None;
        }
        cost = cost.saturating_add(if rejected {
            occupancy - OCCUPANCY_REJECT_COST
        } else {
            occupancy
        });

        if step.cell.get_type() == PathfindCellType::Cliff
            && !step.cell.is_pinched()
            && let Some(read) = self.rules.ground_height
        {
            let from = expansion.height_at_start(read);
            let to = height.unwrap_or_else(|| read(step.coord));
            if (from - to).abs() >= PATHFIND_CELL_SIZE_F {
                // A steep cliff does not pay the flat-cliff penalty.
                cost = cost.saturating_sub(7 * COST_DIAGONAL);
            }
        }

        // This takes effect immediately, including for later siblings.
        if matches!(admission, Admission::Natural | Admission::Dozer)
            && !rejected
            && !step.cell.is_pinched()
        {
            self.tunneling = false;
        }
        Some(cost)
    }

    #[inline]
    fn occupancy_cost(&self, coord: GridCoord, layer: PathfindLayerEnum) -> u32 {
        if coord == self.goal
            && let Some(cost) = self.goal_cost
        {
            return cost;
        }
        self.rules.extra_cost.map_or(0, |cost| cost(coord, layer))
    }

    #[inline]
    fn movement_cost(
        &self,
        expansion: &Expansion,
        step: &Neighbor<'_>,
        terrain: &TerrainStep,
        admission: Admission,
    ) -> u32 {
        let mut cost = terrain
            .cost(expansion.previous_direction, DIRECTIONS[step.direction])
            .unwrap_or_else(|| {
                // Only forced, dozer or tunneling steps can reach a solid cell.
                let base = if step.diagonal() {
                    COST_DIAGONAL
                } else {
                    COST_ORTHOGONAL
                };
                if self.tunneling {
                    base + 10 * COST_ORTHOGONAL
                } else {
                    base
                }
            });
        if step.cell.is_pinched() {
            cost += COST_ORTHOGONAL;
        }
        if step.cell.get_type() == PathfindCellType::Obstacle {
            // Air and crushers skip the additional obstacle penalty on valid steps.
            let exempt = admission == Admission::Natural
                && (self.rules.is_crusher || self.surfaces & SURFACE_AIR != 0);
            if !exempt {
                cost += 100 * COST_ORTHOGONAL;
            }
        }
        if step.cell.get_layer() == Ground
            && !expansion.interior_zone_passable.unwrap_or_else(|| {
                self.grid
                    .zone_passable_in_bounds(step.coord.x as usize, step.coord.y as usize)
            })
        {
            cost += ZONE_IMPASSABLE_COST;
        }
        cost
    }
}
