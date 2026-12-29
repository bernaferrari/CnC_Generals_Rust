//! Commit courtesy steps after movement, in bystander ID order.
//! Recheck live orders before reserving space in the surveyed crowd.
use super::*;
use game_engine::common::fast_hash::FxHashSet;

#[derive(Clone, Copy)]
pub(super) struct YieldRequest {
    driver: ObjectId,
    direction: Vec2,
}

impl Crowd {
    pub(super) fn request_yield(&mut self, id: ObjectId, driver: ObjectId, direction: Vec2) {
        self.requests
            .entry(id)
            .or_insert(YieldRequest { driver, direction });
    }
}

/// A step may cross a cell boundary. Keep the survey and its bins immutable
/// and replace only the parked hulls that actually accepted a new order.
#[derive(Default)]
struct Reservations {
    leaving: FxHashSet<ObjectId>,
    arrivals: FxHashMap<(i32, i32), Vec<Body>>,
}

impl Reservations {
    fn reserve(&mut self, body: &Body, at: Vec2) {
        if body.is_walker || body.moving {
            return;
        }
        self.leaving.insert(body.id);
        self.arrivals
            .entry(cell(at))
            .or_default()
            .push(Body { at, ..*body });
    }

    fn occupied(&self, crowd: &Crowd, me: &Body, at: Vec2) -> bool {
        let reach = me.radius + crowd.widest;
        // A committed destination must check the whole cell. The prediction
        // budget used by the steering fan can omit a parked hull.
        bins::cells(cell(at - reach), cell(at + reach)).any(|key| {
            let parked = crowd
                .cells
                .get(key)
                .iter()
                .map(|&i| &crowd.bodies[i as usize])
                .filter(|b| !b.moving && !b.is_walker && !self.leaving.contains(&b.id));
            let arriving = self.arrivals.get(&key).into_iter().flatten();
            parked.chain(arriving).any(|b| {
                b.layer == me.layer
                    && b.id != me.id
                    && [b.disc_offset, -b.disc_offset]
                        .into_iter()
                        .any(|h| (b.at + b.axis * h).distance(at) < b.radius + me.radius)
            })
        })
    }
}

struct CourtesyStep {
    destination: Vec2,
    return_to: Vec2,
}

impl YieldRequest {
    /// Prefer the nearest shoulder, then try the opposite side and wider steps.
    fn destinations(&self, body: &Body, mover: &Body) -> Option<impl Iterator<Item = Vec2>> {
        let offset = (body.at - mover.at).perp_dot(self.direction);
        let margin = if body.is_walker {
            2.
        } else {
            body.disc_offset * 0.5 + 4.
        };
        let near = mover.radius + body.radius + margin - offset.abs();
        if near <= 0. {
            return None;
        }
        let far = 2. * offset.abs() + near;
        let side = if offset >= 0. { -1. } else { 1. };
        let lateral = self.direction.perp() * side;
        let candidates = [
            (near, 0.),
            (near * 0.85, 0.),
            (-far, 0.),
            (near, body.radius * 2.),
            (near * 1.8, 0.),
            (-far * 1.4, 0.),
        ];
        Some(
            candidates
                .into_iter()
                .map(move |(out, along)| body.at + lateral * out + self.direction * along),
        )
    }

    fn fits(&self, grid: &PathfindingGrid, unit: &Object, body: &Body, at: Vec2) -> bool {
        let from = unit.get_position();
        let surfaces = unit.ground_surfaces();
        let world = |p: Vec2| Vec3::new(p.x, from.y, p.y);
        let reach = self.direction.perp() * (body.disc_offset + body.radius);
        grid.ground_leg_clear(from, world(at), surfaces, false)
            && (body.is_walker
                || [at + reach, at - reach].into_iter().all(|end| {
                    grid.cell_passable_for(grid.world_to_grid(world(end)), surfaces, false)
                }))
    }
}

impl GameLogic {
    pub(in super::super) fn step_aside(&mut self, crowd: &mut Crowd) {
        self.logistics.field_operations.fieldcraft.halt.append(&mut crowd.stop_at_post);
        let mut reservations = Reservations::default();
        for (id, request) in std::mem::take(&mut crowd.requests) {
            let Some(body) = crowd.body(id) else { continue };
            let Some(step) = self.courtesy_step(crowd, &reservations, body, request) else {
                continue;
            };
            if self.stroll(id, request.driver, step.destination) {
                self.logistics.field_operations.fieldcraft.room.ask(id, step.return_to, self.timing.frame);
                reservations.reserve(body, step.destination);
            }
        }
    }

    fn courtesy_step(
        &self,
        crowd: &Crowd,
        reservations: &Reservations,
        body: &Body,
        request: YieldRequest,
    ) -> Option<CourtesyStep> {
        let room = &self.logistics.field_operations.fieldcraft.room;
        if room
            .errand(body.id)
            .is_some_and(|e| !e.can_step_aside(self.timing.frame))
        {
            return None;
        }
        let unit = self.objects.get(&body.id)?;
        let driver = self.objects.get(&request.driver)?;
        // Never divert an order issued after the survey. Keep a parked hull
        // in place for its own rank, but let a crossing column ask for room.
        if !can_yield(unit)
            || unit.movement.target_position.is_some()
            || driver.motion.pathfind_layer != unit.motion.pathfind_layer
            || driver.owner_player_id != unit.owner_player_id
            || (!body.is_walker && room.same_rank(unit, driver))
        {
            return None;
        }

        let mover = crowd.body(request.driver)?;
        // Measure each step from the assigned post. Otherwise a column
        // can walk a bystander across the map one small request at a time.
        let post = room.yield_post(body.id, body.at);
        let clearance = (body.radius + body.disc_offset + mover.radius + 4.).max(12.);
        let destination = request.destinations(body, mover)?.find(|&p| {
            post.is_none_or(|home| p.distance_squared(home) <= clearance * clearance)
                && request.fits(&self.pathfinding_system.grid, unit, body, p)
                && !reservations.occupied(crowd, body, p)
        })?;
        Some(CourtesyStep {
            destination,
            return_to: post.unwrap_or(body.at),
        })
    }

    /// A few steps on his own account, without disturbing what he is there for.
    pub(in crate::game_logic) fn stroll(&mut self, id: ObjectId, by: ObjectId, to: Vec2) -> bool {
        let Some(from) = self.objects.get(&id).map(|o| o.get_position()) else {
            return false;
        };
        let to = Vec3::new(to.x, from.y, to.y);
        let o = &self.objects[&id];
        if o.checks_ground_path(self.timing.frame)
            && !self.pathfinding_system.grid.ground_leg_clear(
                from,
                to,
                o.ground_surfaces(),
                o.motion.collision.crusher_level > 0,
            )
        {
            return false;
        }
        let to = to.with_y(self.terrain_ground_height_at(to).unwrap_or(from.y));
        let path = crate::game_logic::pathfinding::PathRoute::from_coords(vec![from, to]);
        let frame = self.timing.frame;
        self.objects.get_mut(&id).is_some_and(|o| {
            o.motion.movement_yield.finish_move_away();
            if !o.apply_move_away_path(by, &path, frame) {
                return false;
            }
            // A short courtesy step has no reason to keep the mover in yield
            // mode for ten seconds when another hull blocks the return trip.
            o.motion.movement_yield.move_away_frames = 36;
            true
        })
    }
}

#[cfg(test)]
fn parked_tanks(positions: &[(ObjectId, f32, f32)]) -> GameLogic {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("YieldingTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    for &(id, x, z) in positions {
        let mut tank = Object::new(template.clone(), id, Team::USA);
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.set_position(Vec3::new(x, 0., z));
        let mut shape = *tank.geometry_info();
        shape.authored = true;
        shape.major_radius = 6.;
        shape.minor_radius = 6.;
        tank.set_geometry_shape(shape);
        world.objects.insert(id, tank);
    }
    world
}

#[test]
fn another_passing_vehicle_cannot_walk_a_soldier_away_from_its_post() {
    let [driver, walker] = [ObjectId(1), ObjectId(2)];
    let post = Vec2::splat(120.);
    let mut world = parked_tanks(&[(driver, 72., 108.)]);
    let mut template = ThingTemplate::new("PostedWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let mut soldier = Object::new(template, walker, Team::USA);
    soldier.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    soldier.set_position(Vec3::new(120., 0., 108.));
    world.objects.insert(walker, soldier);
    let crowd = Crowd::survey(&world);
    let request = YieldRequest {
        driver,
        direction: Vec2::X,
    };
    let step = |world: &GameLogic| {
        world
            .courtesy_step(
                &crowd,
                &Reservations::default(),
                crowd.body(walker).unwrap(),
                request,
            )
            .unwrap()
    };
    // Without an assigned post the nearest shoulder is available.
    assert!(step(&world).destination.y < 108.);
    world.logistics.field_operations.fieldcraft.room.assign([(walker, post)].into_iter());
    let next = step(&world);
    assert_eq!(next.return_to, post);
    assert!(next.destination.distance(post) < 12.);
}

#[test]
fn accepted_steps_reserve_the_new_cell_in_bystander_order() {
    let [first, second, east, west] = [1, 2, 3, 4].map(ObjectId);
    let mut world = parked_tanks(&[
        (first, 120., 120.),
        (second, 120., 88.),
        (east, 72., 120.),
        (west, 168., 88.),
    ]);
    let mut crowd = Crowd::survey(&world);
    // Both want z=104. Its 12-unit clearance excludes the first unit's
    // original cell, which starts at z=120.
    crowd.request_yield(second, west, -Vec2::X);
    crowd.request_yield(first, east, Vec2::X);
    crowd.request_yield(first, west, -Vec2::X);
    world.step_aside(&mut crowd);
    let target = |id| world.objects[&id].movement.target_position.unwrap().xz();
    assert_eq!(target(first), Vec2::new(120., 104.));
    assert_eq!(target(second), Vec2::new(120., 72.));
}

#[test]
fn order_received_after_survey_takes_priority_over_a_request_to_yield() {
    let [driver, parked] = [1, 2].map(ObjectId);
    let mut world = parked_tanks(&[(driver, 72., 120.), (parked, 120., 120.)]);
    let mut crowd = Crowd::survey(&world);
    crowd.request_yield(parked, driver, Vec2::X);
    let order = Some(Vec3::new(260., 0., 72.));
    world
        .objects
        .get_mut(&parked)
        .unwrap()
        .movement
        .target_position = order;
    world.step_aside(&mut crowd);
    assert_eq!(world.objects[&parked].movement.target_position, order);
    assert!(world.logistics.field_operations.fieldcraft.room.errand(parked).is_none());
}

#[test]
fn a_courtesy_step_can_pass_under_a_parked_vehicle_on_a_bridge() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    let step = |layer: PathfindLayerEnum| {
        let [driver, parked, obstacle] = [1, 2, 3].map(ObjectId);
        let mut world = parked_tanks(&[
            (driver, 72., 120.),
            (parked, 120., 120.),
            (obstacle, 120., 104.),
        ]);
        world.set_owned_pathfinder_layer(obstacle, layer as u8);
        let mut crowd = Crowd::survey(&world);
        crowd.request_yield(parked, driver, Vec2::X);
        world.step_aside(&mut crowd);
        world.objects[&parked]
            .movement
            .target_position
            .unwrap()
            .xz()
    };
    // The preferred shoulder is sixteen units away. A parked tank on
    // that shoulder forces the opposite choice only on the same road.
    assert_eq!(step(PathfindLayerEnum::Bridge1), Vec2::new(120., 104.));
    assert_eq!(step(PathfindLayerEnum::Ground), Vec2::new(120., 136.));
}

#[test]
fn crossing_formations_can_ask_a_parked_hull_to_yield_and_keep_its_post() {
    use generals_sim::object::group_movement::MASS_ORDER;

    let [driver, parked] = [ObjectId(1), ObjectId(2)];
    let mut world = parked_tanks(&[(driver, 72., 120.), (parked, 120., 120.)]);
    let goal = Vec3::new(260., 0., 120.);
    let post = Vec2::splat(120.);
    let unit = world.objects.get_mut(&driver).unwrap();
    unit.set_ai_state(
        AIState::Moving,
        1,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    unit.motion.navigation.requested_destination = Some(goal);
    for (leader, destination) in [(driver, goal.xz()), (parked, post)] {
        world
            .logistics.field_operations.fieldcraft
            .room
            .assign((0..MASS_ORDER as u32).map(|i| (ObjectId(leader.0 + 2 * i), destination)));
    }
    let room = &world.logistics.field_operations.fieldcraft.room;
    assert!(room.in_rank(&world.objects[&driver]));
    assert!(room.in_rank(&world.objects[&parked]));
    let mut crowd = Crowd::survey(&world);
    crowd.request_yield(parked, driver, Vec2::X);
    world.step_aside(&mut crowd);
    let parked_unit = &world.objects[&parked];
    assert!(parked_unit.motion.movement_yield.is_moving_away());
    assert_eq!(
        parked_unit.movement.target_position.unwrap().xz(),
        Vec2::new(120., 104.)
    );
    assert!(world.logistics.field_operations.fieldcraft.room.bound_for(parked, post));
    assert!(world.logistics.field_operations.fieldcraft.room.errand(parked).is_some());
    assert_eq!(world.objects[&driver].motion.navigation.requested_destination, Some(goal));
}

#[test]
fn passing_ranks_do_not_issue_a_second_yield_order_to_parked_hulls() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("RankTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let [driver, parked] = [ObjectId(1), ObjectId(2)];
    let goal = Vec3::new(180., 0., 120.);
    let post = Vec3::new(110., 0., 120.);
    for (id, at) in [(driver, post - Vec3::X * 24.), (parked, post)] {
        let mut tank = Object::new(template.clone(), id, Team::USA);
        tank.owner_player_id = Some(1);
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.set_position(at);
        if id == driver {
            tank.set_ai_state(
                AIState::Moving,
                1,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            tank.motion.navigation.requested_destination = Some(goal);
        }
        world.objects.insert(id, tank);
    }
    let posts = (1..1 + generals_sim::object::group_movement::MASS_ORDER as u32).map(|i| {
        (
            ObjectId(i),
            if i == driver.0 { goal.xz() } else { post.xz() },
        )
    });
    world.logistics.field_operations.fieldcraft.room.assign(posts);
    let request = |world: &mut GameLogic| {
        let mut crowd = Crowd::survey(world);
        crowd.request_yield(parked, driver, Vec2::X);
        world.step_aside(&mut crowd);
        world.objects[&parked].motion.movement_yield.is_moving_away()
    };
    assert!(!request(&mut world));
    world
        .logistics.field_operations.fieldcraft
        .room
        .assign([(driver, goal.xz())].into_iter());
    assert!(request(&mut world), "an independent move may ask for room");
}
