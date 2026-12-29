//! Congestion estimates for one drain of the path queue. Reconstruct demand
//! from live formation paths so cancellations, reloads and split orders do
//! not need a parallel reservation lifecycle.
use super::{GridPos, KindOf, Object, PathfindingGrid, RankRoutes, SURFACE_GROUND, Vec3};
use crate::game_logic::GameLogic;
use game_engine::common::fast_hash::FxHashMap;
use generals_sim::object::group_movement::MASS_ORDER;
use generals_sim::pathfinding::PathfindLayerEnum;
use glam::{Vec2, Vec3Swizzles};

const SIDE: i32 = 4;
const GROUND: u8 = PathfindLayerEnum::Ground as u8;

#[derive(Default)]
struct Road {
    area: f32,
    demand: f32,
    flow: Vec2,
}

impl Road {
    fn measure(grid: &PathfindingGrid, x: i32, z: i32) -> Self {
        let mut open = 0;
        for row in z * SIDE..(z + 1) * SIDE {
            for col in x * SIDE..(x + 1) * SIDE {
                let p = GridPos::new(col, row);
                if grid.is_valid_pos(p)
                    && grid.in_logical_extent(p)
                    && !grid.is_static_blocked(p)
                    && grid.cell_passable_for(p, SURFACE_GROUND, false)
                {
                    open += 1;
                }
            }
        }
        Self {
            area: open.max(1) as f32 * grid.grid_size().powi(2),
            ..Self::default()
        }
    }

    fn pressure(&self, heading: Vec2) -> f32 {
        // Following traffic can file through. Opposing traffic needs room
        // to pass, and crossing traffic ties up both streams.
        let load = self.demand - 0.65 * self.flow.dot(heading);
        (load / self.area - 1.).clamp(0., 6.)
    }
}

#[derive(Default)]
pub(super) struct Traffic {
    roads: FxHashMap<(i32, i32), Road>,
    count: usize,
}

fn footprint(actor: &Object) -> f32 {
    if actor.is_kind_of(KindOf::Infantry) {
        64.
    } else {
        let shape = actor.geometry_info();
        (2. * shape.major_radius + 2.) * (2. * shape.minor_radius + 2.)
    }
}

impl Traffic {
    pub(super) fn cost(&self, p: GridPos, x: i32, y: i32) -> f32 {
        let Some(road) = self
            .roads
            .get(&(p.x.div_euclid(SIDE), p.y.div_euclid(SIDE)))
        else {
            return 0.;
        };
        road.pressure(Vec2::new(x as f32, y as f32).normalize())
    }

    fn tile(grid: &PathfindingGrid, at: Vec3) -> (i32, i32) {
        let p = grid.world_to_grid(at);
        (p.x.div_euclid(SIDE), p.y.div_euclid(SIDE))
    }

    fn record(
        &mut self,
        grid: &PathfindingGrid,
        from: Vec3,
        path: impl Iterator<Item = Vec3>,
        area: f32,
    ) {
        let mut prev = from;
        let mut last = None;
        let mut left = 48;
        for to in path.take(8) {
            let Some(dir) = (to - prev).xz().try_normalize() else {
                continue;
            };
            let n = ((to - prev).xz().abs().max_element() / (grid.grid_size() * SIDE as f32))
                .ceil()
                .max(1.) as usize;
            for i in 0..=n.min(left) {
                let at = prev.lerp(to, i as f32 / n as f32);
                if !grid.is_valid_pos(grid.world_to_grid(at)) {
                    return;
                }
                let key = Self::tile(grid, at);
                if last == Some(key) {
                    continue;
                }
                last = Some(key);
                let road = self
                    .roads
                    .entry(key)
                    .or_insert_with(|| Road::measure(grid, key.0, key.1));
                road.demand += area;
                road.flow += dir * area;
            }
            if left <= n {
                break;
            }
            left -= n;
            prev = to;
        }
    }

    fn delay(&self, grid: &PathfindingGrid, from: Vec3, to: Vec3) -> f32 {
        let delta = (to - from).xz();
        let Some(heading) = delta.try_normalize() else {
            return 0.;
        };
        let steps = (delta.length() / (grid.grid_size() * SIDE as f32))
            .ceil()
            .clamp(1., 48.) as u32;
        let mut sum = 0.;
        for i in 0..steps {
            let p = from.lerp(to, (i as f32 + 0.5) / steps as f32);
            if let Some(road) = self.roads.get(&Self::tile(grid, p)) {
                sum += road.pressure(heading);
            }
        }
        sum * delta.length() / steps as f32
    }

    fn spread(
        &self,
        routes: &mut RankRoutes,
        grid: &PathfindingGrid,
        actor: &Object,
        path: &mut Vec<Vec3>,
        strength: f32,
        retry: bool,
    ) {
        let direct = path.len() == 2;
        let width = if actor.is_kind_of(KindOf::Infantry) {
            1
        } else {
            2
        };
        let cell = grid.grid_size();
        for i in 1..=if direct { 1 } else { (path.len() - 2).min(6) } {
            let from = path[i - 1];
            let to = path[if direct { 1 } else { i + 1 }];
            let via = if direct { from.lerp(to, 0.5) } else { path[i] };
            if (to - from).xz().length_squared() < (8. * cell).powi(2) {
                continue;
            }
            let cost = |at| self.delay(grid, from, at) + self.delay(grid, at, to);
            let delay = cost(via);
            if delay < 2. * cell {
                continue;
            }
            let length = |at: Vec3| (at - from).xz().length() + (to - at).xz().length();
            let original = length(via);
            let mut best = original + strength * delay - cell;
            let mut choice = None;
            let side = (to - from).xz().normalize().perp() * cell;
            let (a, b) = (grid.world_to_grid(from), grid.world_to_grid(to));
            for offset in [3., -3., 6., -6., 10., -10., 15., -15.] {
                let bend = via + Vec3::new(side.x, 0., side.y) * offset;
                let p = grid.world_to_grid(bend);
                if !grid.is_valid_pos(p) || routes.clearance(grid, p) < width {
                    continue;
                }
                let (x, z) = grid.cell_center_xz(p);
                let point = Vec3::new(x, via.y, z);
                let distance = length(point);
                if distance > original * 1.18 || distance >= best {
                    continue;
                }
                if !routes.clear(grid, a, p, width)
                    || !routes.clear(grid, p, b, width)
                    || (retry
                        && width == 2
                        && i == 1
                        && !grid.ground_step_clear(actor, from, point))
                {
                    continue;
                }
                let score = distance + strength * cost(point);
                if score < best {
                    best = score;
                    choice = Some(point);
                }
            }
            if let Some(at) = choice {
                if direct {
                    path.insert(1, at);
                } else {
                    path[i] = at;
                }
            }
        }
    }
}

#[derive(Default)]
pub(in crate::game_logic) struct Capacity {
    by_owner: Option<FxHashMap<u32, Traffic>>,
}

impl Capacity {
    fn survey(world: &GameLogic) -> FxHashMap<u32, Traffic> {
        let mut by_owner = FxHashMap::<u32, Traffic>::default();
        let room = &world.fieldcraft.room;
        if room.post_count() < MASS_ORDER {
            return by_owner;
        }
        let grid = &world.pathfinding_system.grid;
        for id in room.post_ids() {
            let Some(actor) = world.objects.get(&id) else {
                continue;
            };
            let Some(owner) = actor.owner_player_id else {
                continue;
            };
            if actor.pathfind_layer != GROUND
                || !actor.can_move()
                || actor.contained_by.is_some()
                || !room.on_formation_move(actor)
            {
                continue;
            }
            let traffic = by_owner.entry(owner).or_default();
            traffic.count += 1;
            let from = actor.get_position();
            let area = footprint(actor);
            if !actor.waiting_for_path {
                let path = actor
                    .movement
                    .path
                    .iter_from_raw(actor.movement.path_cursor.current())
                    .take_while(|(_, n)| n.layer.unwrap_or(GROUND) == GROUND)
                    .map(|(_, n)| n.position);
                traffic.record(grid, from, path, area);
            }
            if let Some(goal) = actor.requested_destination {
                let key = Traffic::tile(grid, goal);
                if grid.is_valid_pos(grid.world_to_grid(goal)) {
                    traffic
                        .roads
                        .entry(key)
                        .or_insert_with(|| Road::measure(grid, key.0, key.1))
                        .demand += 2. * area;
                }
            }
        }
        by_owner.retain(|_, traffic| traffic.count >= MASS_ORDER);
        by_owner
    }

    pub(in crate::game_logic) fn route(
        &mut self,
        ranks: &mut RankRoutes,
        world: &GameLogic,
        actor: &Object,
        goal: Vec3,
    ) -> Option<Vec<Vec3>> {
        let room = &world.fieldcraft.room;
        let grid = &world.pathfinding_system.grid;
        let strength = world.fieldcraft.experiment.lane_strength;
        let price = world.fieldcraft.experiment.congestion_price;
        let traffic = if strength != 0. || price > 0. {
            actor.owner_player_id.and_then(|owner| {
                self.by_owner
                    .get_or_insert_with(|| Self::survey(world))
                    .get_mut(&owner)
            })
        } else {
            None
        };
        if traffic.is_none() && !room.marching(actor) {
            return None;
        }
        let retry = room.stalled(actor.id, world.frame);
        let load = traffic
            .as_deref()
            .filter(|_| price > 0.)
            .map(|t| (t, price));
        let mut path = ranks.search(grid, actor, goal, retry, load)?;
        if let Some(traffic) = traffic {
            if strength > 0. {
                traffic.spread(ranks, grid, actor, &mut path, strength, retry);
            }
            if path
                .windows(2)
                .any(|w| grid.segment_risk(w[0], w[1], actor.is_kind_of(KindOf::Infantry)) > 0)
            {
                return None;
            }
            traffic.record(
                grid,
                actor.get_position(),
                path.iter().skip(1).copied(),
                footprint(actor),
            );
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::mover;
    use super::*;

    #[test]
    fn lost_road_width_and_oncoming_traffic_raise_crossing_cost() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        let mut road = Road::measure(&grid, 2, 2);
        for x in 8..12 {
            for z in [8, 9] {
                grid.set_blocked(GridPos::new(x, z), true);
            }
        }
        let mut narrow = Road::measure(&grid, 2, 2);
        assert_eq!(narrow.area * 2., road.area);
        for r in [&mut road, &mut narrow] {
            r.demand = 1800.;
            r.flow = Vec2::X * 1200.;
        }
        assert!(narrow.pressure(Vec2::Y) > road.pressure(Vec2::Y));
        assert!(road.pressure(-Vec2::X) > road.pressure(Vec2::Y));
        assert!(road.pressure(Vec2::Y) > road.pressure(Vec2::X));
    }

    #[test]
    fn opposing_column_uses_an_open_lane_but_never_cuts_through_walls() {
        let from = Vec3::new(55., 0., 205.);
        let to = Vec3::new(545., 0., 205.);
        let actor = mover(KindOf::Vehicle, from);
        for constrained in [false, true] {
            let mut grid = PathfindingGrid::new(600., 400., 10.);
            if constrained {
                for x in 0..60 {
                    for z in [18, 22] {
                        grid.set_blocked(GridPos::new(x, z), true);
                    }
                }
            }
            let mut routes = RankRoutes::default();
            let mut path = routes.route(&grid, &actor, to, false).unwrap();
            assert_eq!(path, [from, to]);
            let mut traffic = Traffic::default();
            traffic.spread(&mut routes, &grid, &actor, &mut path, 1., false);
            assert_eq!(path, [from, to]);
            for _ in 0..12 {
                traffic.record(&grid, to, std::iter::once(from), footprint(&actor));
            }
            traffic.spread(&mut routes, &grid, &actor, &mut path, 1., false);
            assert_eq!(path.first(), Some(&from));
            assert_eq!(path.last(), Some(&to));
            assert_eq!(path.len(), if constrained { 2 } else { 3 });
            for leg in path.windows(2) {
                assert!(routes.clear(
                    &grid,
                    grid.world_to_grid(leg[0]),
                    grid.world_to_grid(leg[1]),
                    2
                ));
            }
            if !constrained {
                let delay: f32 = path
                    .windows(2)
                    .map(|leg| traffic.delay(&grid, leg[0], leg[1]))
                    .sum();
                assert!(delay < traffic.delay(&grid, from, to));
            }
        }
    }

    #[test]
    fn separate_orders_share_only_their_owners_live_ground_routes() {
        use crate::game_logic::{AIState, ObjectAudio, ObjectId};
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
        let left = Vec3::new(55., 0., 205.);
        let right = Vec3::new(545., 0., 205.);
        let mut ids = Vec::new();
        for i in 0..=MASS_ORDER {
            let (from, to) = if i == 0 { (left, right) } else { (right, left) };
            let mut tank = mover(KindOf::Vehicle, from);
            let id = ObjectId(i as u32 + 1);
            tank.id = id;
            tank.owner_player_id = Some(1);
            tank.set_ai_state(
                AIState::Moving,
                0,
                &mut ObjectAudio::record(&mut Vec::new()),
            );
            tank.requested_destination = Some(to);
            tank.movement.set_path_coords(vec![from, to]);
            world.objects.insert(id, tank);
            ids.push(id);
        }
        world.share_berths(&ids[..1]);
        world.share_berths(&ids[1..]);
        let roads = Capacity::survey(&world);
        assert_eq!(roads[&1].count, MASS_ORDER + 1);
        assert!(roads[&1].delay(&world.pathfinding_system.grid, left, right) > 0.);
        // A capture, bridge traversal and replaced order each invalidate the
        // previous traffic projection before the next path queue runs.
        world.objects.get_mut(&ids[0]).unwrap().owner_player_id = Some(2);
        assert_eq!(Capacity::survey(&world)[&1].count, MASS_ORDER);
        world.objects.get_mut(&ids[1]).unwrap().pathfind_layer = PathfindLayerEnum::Bridge1 as u8;
        assert!(Capacity::survey(&world).is_empty());
        world.objects.get_mut(&ids[1]).unwrap().pathfind_layer = GROUND;
        world
            .objects
            .get_mut(&ids[2])
            .unwrap()
            .requested_destination = Some(right);
        assert!(Capacity::survey(&world).is_empty());
    }
}
