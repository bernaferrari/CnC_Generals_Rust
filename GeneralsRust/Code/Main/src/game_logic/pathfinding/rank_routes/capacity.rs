//! Congestion estimates for one drain of the path queue. Reconstruct demand
//! from live formation paths so cancellations, reloads and split orders do
//! not need a parallel reservation lifecycle.
use super::{GridPos, KindOf, Object, PathfindingGrid, RankRoutes, SURFACE_GROUND, Vec3};
use crate::game_logic::GameLogic;
use game_engine::common::fast_hash::FxHashMap;
use generals_sim::object::group_movement::MASS_ORDER;
use generals_sim::pathfinding::PathfindLayerEnum;
use glam::{Vec2, Vec3Swizzles};

// A road tile spans four navigation cells in each direction. Only
// measure terrain when a route actually reads a projected traffic tile.
type Tile = (i32, i32);
const SIDE: i32 = 4;
const HORIZON: usize = 48;
const GROUND: u8 = PathfindLayerEnum::Ground as u8;

#[derive(Default)]
struct Road {
    area: std::cell::OnceCell<f32>,
    demand: f32,
    flow: Vec2,
}

impl Road {
    fn measure(grid: &PathfindingGrid, (x, z): Tile) -> f32 {
        let mut open = 0;
        for row in z * SIDE..(z + 1) * SIDE {
            for col in x * SIDE..(x + 1) * SIDE {
                let p = GridPos::new(col, row);
                if super::open_ground(grid, p) {
                    open += 1;
                }
            }
        }
        open.max(1) as f32 * grid.grid_size().powi(2)
    }

    fn pressure(&self, grid: &PathfindingGrid, tile: Tile, heading: Vec2) -> f32 {
        let area = *self.area.get_or_init(|| Self::measure(grid, tile));
        // Following traffic can file through. Opposing traffic needs room
        // to pass, and crossing traffic ties up both streams.
        let load = self.demand - 0.65 * self.flow.dot(heading);
        (load / area - 1.).clamp(0., 6.)
    }
}

#[derive(Default)]
pub(super) struct Traffic {
    roads: FxHashMap<Tile, Road>,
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

// The supercover is cheap, but a cell center can clear a jamb that
// catches the outside track. Sweep only candidates that improve the score.
fn bend_clear(grid: &PathfindingGrid, actor: &Object, from: Vec3, via: Vec3, to: Vec3) -> bool {
    use crate::game_logic::HostGeometryType;
    let shape = actor.geometry_info();
    let radii = Vec2::new(shape.major_radius, shape.minor_radius);
    let hull =
        shape.authored && shape.geom_type == HostGeometryType::Box && radii.min_element() > 0.;
    [(from, via), (via, to)].into_iter().all(|(a, b)| {
        grid.ground_leg_clear(a, b, SURFACE_GROUND, false)
            && (!hull
                || (b - a).xz().try_normalize().is_some_and(|heading| {
                    grid.passing_lane_end(a, b, heading, radii, false).is_none()
                }))
    })
}

impl Traffic {
    // A* chooses which side of a solid barrier to take. Long open
    // straights skip A* and use the same pressure in spread() below.
    pub(super) fn cost(&self, grid: &PathfindingGrid, p: GridPos, x: i32, y: i32) -> f32 {
        let tile = Self::tile(p);
        let Some(road) = self.roads.get(&tile) else {
            return 0.;
        };
        let heading = Vec2::new(x as f32, y as f32);
        road.pressure(
            grid,
            tile,
            if x != 0 && y != 0 {
                heading * std::f32::consts::FRAC_1_SQRT_2
            } else {
                heading
            },
        )
    }

    fn tile(p: GridPos) -> Tile {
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
        let mut left = HORIZON;
        for to in path.take(8) {
            let Some(dir) = (to - prev).xz().try_normalize() else {
                continue;
            };
            let n = ((to - prev).xz().abs().max_element() / (grid.grid_size() * SIDE as f32))
                .ceil()
                .max(1.) as usize;
            for i in 0..=n.min(left) {
                let at = prev.lerp(to, i as f32 / n as f32);
                let cell = grid.world_to_grid(at);
                if !grid.is_valid_pos(cell) {
                    return;
                }
                let key = Self::tile(cell);
                if last == Some(key) {
                    continue;
                }
                last = Some(key);
                let road = self.roads.entry(key).or_default();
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
            .clamp(1., HORIZON as f32) as u32;
        let mut sum = 0.;
        for i in 0..steps {
            let p = from.lerp(to, (i as f32 + 0.5) / steps as f32);
            let tile = Self::tile(grid.world_to_grid(p));
            if let Some(road) = self.roads.get(&tile) {
                sum += road.pressure(grid, tile, heading);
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
                if routes.clearance(grid, p) < width
                    || (routes.avoid_parked && grid.parked.get(&p) == Some(&true))
                {
                    continue;
                }
                let (x, z) = grid.cell_center_xz(p);
                let point = Vec3::new(x, via.y, z);
                let distance = length(point);
                if distance > original * 1.18 || distance >= best {
                    continue;
                }
                let score = distance + strength * cost(point);
                if score >= best
                    || !routes.clear(grid, a, p, width)
                    || !routes.clear(grid, p, b, width)
                    || !bend_clear(grid, actor, from, point, to)
                    || (retry
                        && width == 2
                        && i == 1
                        && !grid.ground_step_clear(actor, from, point))
                {
                    continue;
                }
                best = score;
                choice = Some(point);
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
pub(in crate::game_logic) struct FormationRoutes {
    ranks: RankRoutes,
    by_owner: Option<FxHashMap<u32, Traffic>>,
}

impl FormationRoutes {
    pub(in crate::game_logic) fn has_budget(&self) -> bool {
        self.ranks.searches < 128 && self.ranks.expanded < 16_384
    }

    fn survey(world: &GameLogic) -> FxHashMap<u32, Traffic> {
        let mut by_owner = FxHashMap::<u32, Traffic>::default();
        let room = &world.logistics.field_operations.fieldcraft.room;
        if room.post_ids().len() < MASS_ORDER {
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
            if actor.motion.pathfind_layer != GROUND
                || !actor.can_move()
                || actor.transit.contained_by.is_some()
                || !room.on_formation_move(actor)
            {
                continue;
            }
            let traffic = by_owner.entry(owner).or_default();
            traffic.count += 1;
            let from = actor.get_position();
            let area = footprint(actor);
            if !actor.motion.navigation.waiting_for_path {
                let path = actor
                    .movement
                    .path
                    .iter_from_raw(actor.movement.path_cursor.current())
                    .take_while(|(_, n)| n.layer.unwrap_or(GROUND) == GROUND)
                    .map(|(_, n)| n.position);
                traffic.record(grid, from, path, area);
            }
            if let Some(goal) = actor.motion.navigation.requested_destination {
                let end = grid.world_to_grid(goal);
                if grid.is_valid_pos(end) {
                    // Parked ranks need space on both sides to maneuver.
                    traffic.roads.entry(Traffic::tile(end)).or_default().demand += 2. * area;
                }
            }
        }
        by_owner.retain(|_, traffic| traffic.count >= MASS_ORDER);
        by_owner
    }

    pub(in crate::game_logic) fn route(
        &mut self,
        world: &GameLogic,
        actor: &Object,
        goal: Vec3,
    ) -> Option<Vec<Vec3>> {
        let room = &world.logistics.field_operations.fieldcraft.room;
        let grid = &world.pathfinding_system.grid;
        if actor.transit.contained_by.is_some()
            || !actor.can_move()
            || actor.motion.blocking.is_blocked_and_stuck
            || actor.motion.blocking.ignored_obstacle_id.is_some()
            || actor.motion.pathfind_layer != GROUND
            || actor.motion.locomotor.locomotor_surfaces != 0 && actor.motion.locomotor.locomotor_surfaces & SURFACE_GROUND == 0
            || !room.on_formation_move(actor)
        {
            return None;
        }
        let strength = world.logistics.field_operations.fieldcraft.experiment.lane_strength;
        let price = world.logistics.field_operations.fieldcraft.experiment.congestion_price;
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
        let retry = room.stalled(actor.id, world.timing.frame);
        let load = traffic
            .as_deref()
            .filter(|_| price > 0.)
            .map(|t| (t, price));
        let mut path = self.ranks.search(grid, actor, goal, retry, load)?;
        if let Some(traffic) = traffic.as_deref().filter(|_| strength > 0.) {
            traffic.spread(&mut self.ranks, grid, actor, &mut path, strength, retry);
        }
        // A mass order outlives its traffic survey as members arrive.
        // Check the final route before accepting it or recording its demand.
        if grid.has_hazards()
            && path
                .windows(2)
                .any(|w| grid.segment_risk(w[0], w[1], actor.is_kind_of(KindOf::Infantry)) > 0)
        {
            return None;
        }
        if let Some(traffic) = traffic {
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
        let tile = (2, 2);
        let open = Road::measure(&grid, tile);
        let mut road = Road::default();
        road.area.set(open).unwrap();
        for x in 8..12 {
            for z in [8, 9] {
                grid.set_blocked(GridPos::new(x, z), true);
            }
        }
        let mut narrow = Road::default();
        assert_eq!(Road::measure(&grid, tile) * 2., open);
        for r in [&mut road, &mut narrow] {
            r.demand = 1800.;
            r.flow = Vec2::X * 1200.;
        }
        assert!(narrow.pressure(&grid, tile, Vec2::Y) > road.pressure(&grid, tile, Vec2::Y));
        assert!(road.pressure(&grid, tile, -Vec2::X) > road.pressure(&grid, tile, Vec2::Y));
        assert!(road.pressure(&grid, tile, Vec2::Y) > road.pressure(&grid, tile, Vec2::X));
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
    fn an_outgoing_heading_cannot_start_inside_the_wall_it_is_leaving() {
        let mut grid = PathfindingGrid::new(240., 240., 10.);
        let from = Vec3::new(55., 0., 205.);
        let via = Vec3::new(105., 0., 175.);
        let to = Vec3::new(155., 0., 205.);
        let mut actor = mover(KindOf::Vehicle, from);
        let mut shape = *actor.geometry_info();
        shape.major_radius = 15.;
        shape.minor_radius = 10.;
        actor.set_geometry_shape(shape);
        assert!(bend_clear(&grid, &actor, from, via, to));
        grid.set_blocked(GridPos::new(9, 15), true);
        let radii = Vec2::new(15., 10.);
        let heading = (to - via).xz().normalize();
        assert!(
            grid.steering_contact(via, to, heading, radii, false)
                .is_none()
        );
        assert!(
            grid.passing_lane_end(via, to, heading, radii, false)
                .is_some()
        );
        assert!(!bend_clear(&grid, &actor, from, via, to));
    }

    #[test]
    fn a_free_center_cell_cannot_hide_a_grazing_flank_or_a_parked_bend() {
        let from = Vec3::new(55., 0., 205.);
        let to = Vec3::new(545., 0., 205.);
        let actor = mover(KindOf::Vehicle, from);
        let mut grid = PathfindingGrid::new(600., 400., 10.);
        let grazing = Vec3::new(305., 0., 105.);
        grid.set_blocked(GridPos::new(30, 8), true);
        let mut routes = RankRoutes::default();
        let mut path = routes.route(&grid, &actor, to, true).unwrap();
        assert_eq!(routes.clearance(&grid, grid.world_to_grid(grazing)), 2);
        assert!(!bend_clear(&grid, &actor, from, grazing, to));
        let mut traffic = Traffic::default();
        for _ in 0..12 {
            traffic.record(&grid, to, std::iter::once(from), footprint(&actor));
        }
        traffic.spread(&mut routes, &grid, &actor, &mut path, 1., true);
        assert_eq!(path.len(), 3);
        assert!(bend_clear(&grid, &actor, from, path[1], to));
        let chosen = grid.world_to_grid(path[1]);
        grid.parked.insert(chosen, true);
        let mut retry = routes.route(&grid, &actor, to, true).unwrap();
        traffic.spread(&mut routes, &grid, &actor, &mut retry, 1., true);
        assert!(retry.iter().all(|&p| grid.world_to_grid(p) != chosen));
    }

    #[test]
    fn competing_routes_choose_the_less_loaded_side_of_a_wall() {
        let mut grid = PathfindingGrid::new(600., 440., 10.);
        let from = Vec3::new(55., 0., 205.);
        let to = Vec3::new(545., 0., 205.);
        let tank = mover(KindOf::Vehicle, from);
        for row in 13..=28 {
            grid.set_blocked(GridPos::new(30, row), true);
        }
        let mut routes = RankRoutes::default();
        for congested_above in [true, false] {
            let mut traffic = Traffic::default();
            // Load every road tile on only one side. A cost attached to a
            // shortcut alone cannot change which side of a wall we take.
            for row in 0..11 {
                if (row < 5) != congested_above {
                    continue;
                }
                let z = (row * 40 + 5) as f32;
                for _ in 0..12 {
                    traffic.record(
                        &grid,
                        Vec3::new(405., 0., z),
                        std::iter::once(Vec3::new(205., 0., z)),
                        footprint(&tank),
                    );
                }
            }
            let path = routes
                .search(&grid, &tank, to, false, Some((&traffic, 2.)))
                .unwrap();
            assert_eq!(path.last(), Some(&to));
            assert!(
                path.iter().any(|point| if congested_above {
                    point.z > 290.
                } else {
                    point.z < 130.
                }),
                "{path:?}"
            );
        }
    }

    #[test]
    fn last_marching_member_still_defers_hazardous_routes_to_normal_search() {
        use crate::game_logic::{AIState, ObjectAudio, ObjectId};
        use generals_sim::environment::landscape::{Deposit, Ground};

        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(200., 200., 10.);
        let from = Vec3::new(35., 0., 75.);
        let to = Vec3::new(155., 0., 75.);
        let mut tank = mover(KindOf::Vehicle, from);
        tank.owner_player_id = Some(1);
        tank.set_ai_state(AIState::Moving, 0, &mut ObjectAudio::record(&mut Vec::new()));
        tank.motion.navigation.requested_destination = Some(to);
        let id = tank.id;
        world.objects.insert(id, tank);
        // Only this tank remains from an order large enough for rank routes.
        world.logistics.field_operations.fieldcraft.room.assign(
            (0..MASS_ORDER).map(|i| (ObjectId(id.0 + i as u32), to.xz())),
        );
        assert!(FormationRoutes::survey(&world).is_empty());
        let driver = &world.objects[&id];
        assert_eq!(
            FormationRoutes::default().route(&world, driver, to).unwrap(),
            [from, to]
        );

        let mut field = Ground::default();
        field.deposit(Vec2::splat(72.), Deposit::Heat, 4.);
        world.pathfinding_system.grid.observe_landscape(&field);
        assert!(world.pathfinding_system.grid.segment_risk(from, to, false) > 0);
        assert!(FormationRoutes::default().route(&world, driver, to).is_none());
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
            tank.motion.navigation.requested_destination = Some(to);
            tank.movement.set_path_coords(vec![from, to]);
            world.objects.insert(id, tank);
            ids.push(id);
        }
        world.share_berths(&ids[..1]);
        world.share_berths(&ids[1..]);
        let roads = FormationRoutes::survey(&world);
        assert_eq!(roads[&1].count, MASS_ORDER + 1);
        assert!(roads[&1].delay(&world.pathfinding_system.grid, left, right) > 0.);
        world.logistics.field_operations.fieldcraft.experiment.lane_strength = 1.;
        let driver = &world.objects[&ids[0]];
        let mut batch = FormationRoutes::default();
        let path = batch.route(&world, driver, right).unwrap();
        assert_eq!(
            path.len(),
            3,
            "the smaller order should see the opposing column"
        );
        assert_eq!(path.last(), Some(&right));
        // A capture, bridge traversal and replaced order each invalidate the
        // previous traffic projection before the next path queue runs.
        world.objects.get_mut(&ids[0]).unwrap().owner_player_id = Some(2);
        assert_eq!(FormationRoutes::survey(&world)[&1].count, MASS_ORDER);
        let captured = &world.objects[&ids[0]];
        assert!(
            FormationRoutes::default()
                .route(&world, captured, right)
                .is_none()
        );
        world.objects.get_mut(&ids[1]).unwrap().motion.pathfind_layer = PathfindLayerEnum::Bridge1 as u8;
        assert!(FormationRoutes::survey(&world).is_empty());
        world.objects.get_mut(&ids[1]).unwrap().motion.pathfind_layer = GROUND;
        world
            .objects
            .get_mut(&ids[2])
            .unwrap()
            .motion.navigation.requested_destination = Some(right);
        assert!(FormationRoutes::survey(&world).is_empty());
    }
}
