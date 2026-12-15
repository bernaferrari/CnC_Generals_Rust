//! Continuous contact checks before publishing a locomotor or inertial step.
use super::super::*;
use generals_sim::pathfinding::PathfindLayerEnum;

#[derive(Clone, Copy)]
struct Hull {
    center: Vec3,
    axes: [Vec3; 2],
    half: Vec3,
    round: bool,
}

impl Hull {
    fn of(o: &Object) -> Self {
        let g = super::collide_dispatch::host_object_footprint(o);
        let dir = o.unit_direction_vector_2d();
        let lift = super::physics::collision_center_lift(o);
        let y = if lift > 0. {
            lift
        } else {
            o.physics_collide_sphere_radius()
        };
        Self {
            center: o.get_position() + Vec3::Y * lift,
            axes: [Vec3::new(dir.x, 0., dir.y), Vec3::new(-dir.y, 0., dir.x)],
            half: Vec3::new(
                g.major_radius,
                y,
                if g.is_box {
                    g.minor_radius
                } else {
                    g.major_radius
                },
            ),
            round: !g.is_box,
        }
    }

    fn span(self, axis: Vec3) -> f32 {
        if axis == Vec3::Y {
            return self.half.y;
        }
        if self.round {
            return self.half.x;
        }
        self.half.x * self.axes[0].dot(axis).abs() + self.half.z * self.axes[1].dot(axis).abs()
    }

    // Intersect the time intervals on each separating axis. Contact at t=0
    // permits travel away from a face and allows units to exit their factory.
    fn hit(self, other: Self, travel: Vec3) -> Option<(f32, Vec3)> {
        let delta = self.center - other.center;
        let mut enter = f32::NEG_INFINITY;
        let mut exit = 1.;
        let mut normal = Vec3::ZERO;
        for axis in [
            Vec3::Y,
            self.axes[0],
            self.axes[1],
            other.axes[0],
            other.axes[1],
        ] {
            let r = self.span(axis) + other.span(axis);
            let d = delta.dot(axis);
            let speed = travel.dot(axis);
            if speed.abs() < 1e-6 {
                if d.abs() >= r {
                    return None;
                }
                continue;
            }
            let near = (-speed.signum() * r - d) / speed;
            let far = (speed.signum() * r - d) / speed;
            if near > enter {
                enter = near;
                normal = -speed.signum() * axis;
            }
            exit = f32::min(exit, far);
            if enter >= exit {
                return None;
            }
        }
        (enter >= 0.).then_some((enter, normal))
    }
}

// A heightfield is linear between grid and triangle-edge crossings.
// Visit both possible diagonals so even a ridge between clear endpoints
// is tested, independent of the number of cells travelled this frame.
fn ridge_hit(from: Vec3, to: Vec3, height: impl Fn(Vec3) -> f32) -> Option<f32> {
    let d = to - from;
    let mut next = [f32::INFINITY; 4];
    let mut stride = next;
    for (i, (start, step)) in [
        (from.x, d.x),
        (from.z, d.z),
        (from.x + from.z, d.x + d.z),
        (from.x - from.z, d.x - d.z),
    ]
    .into_iter()
    .enumerate()
    {
        if step.abs() < 1e-6 {
            continue;
        }
        let s = start * step.signum() / 10.;
        stride[i] = 10. / step.abs();
        next[i] = (s.floor() + 1. - s) * stride[i];
    }
    let mut last = 0.;
    let mut clearance = from.y - height(from);
    loop {
        let mut t = 1f32;
        for n in next {
            t = t.min(n);
        }
        let p = from.lerp(to, t);
        let gap = p.y - height(p);
        if gap <= 0. && clearance > 0. {
            return Some(last + (t - last) * clearance / (clearance - gap));
        }
        if t >= 1. {
            return None;
        }
        for i in 0..4 {
            if next[i] <= t {
                next[i] += stride[i];
                if next[i] <= t {
                    return Some(t);
                }
            }
        }
        last = t;
        clearance = gap;
    }
}

fn collidable(o: &Object, frame: u32) -> bool {
    !o.status.no_collisions
        && !o.is_kind_of(KindOf::NoCollide)
        && o.contained_by.is_none()
        && frame >= o.ignore_collisions_until_frame
}

fn sweeps_world(o: &Object, frame: u32) -> bool {
    collidable(o, frame)
        && !o.is_kind_of(KindOf::Projectile)
        && !o.is_physics_held()
        && !o.allow_invalid_position
}

fn solid_pair(o: &Object, other: &Object, frame: u32) -> bool {
    other.id != o.id
        && !other.status.destroyed
        && collidable(other, frame)
        && !other.is_kind_of(KindOf::Bridge)
        && other.is_alive()
        && o.ignored_obstacle_id != Some(other.id)
        && other.ignored_obstacle_id != Some(o.id)
        && !o.is_ignoring_collisions_with(other.id)
        && !other.is_ignoring_collisions_with(o.id)
}

impl GameLogic {
    // The same short downward probe supplies support to physics and the
    // landing animation. Only an actual roof contact counts, never an
    // arbitrary building somewhere above the actor or a passing aircraft.
    pub(in crate::game_logic) fn contact_floor(&self, o: &Object, pos: Vec3, terrain: f32) -> f32 {
        if pos.y <= terrain + 0.05 || !collidable(o, self.frame) {
            return terrain;
        }
        let mut body = Hull::of(o);
        body.center += pos - o.get_position() + Vec3::Y * 0.06;
        let r = Vec3::splat(body.half.x.hypot(body.half.z));
        let mut support = terrain;
        self.partition_manager
            .visit_sweep_candidates(pos - r, pos + r, |id| {
                let Some(other) = self.objects.get(&ObjectId(id)) else {
                    return;
                };
                if !other.is_kind_of(KindOf::Structure) || !solid_pair(o, other, self.frame) {
                    return;
                }
                if let Some((t, _)) = body.hit(Hull::of(other), -Vec3::Y * 0.12) {
                    support = support.max(pos.y + 0.06 - t * 0.12);
                }
            });
        support
    }

    pub(super) fn sweep_travel(
        &self,
        o: &Object,
        mut to: Vec3,
        mut velocity: Vec3,
    ) -> (Vec3, Vec3) {
        let from = o.get_position();
        let travel = to - from;
        if !travel.is_finite()
            || travel == Vec3::ZERO
            || !sweeps_world(o, self.frame)
            || o.jet_ai.takeoff_in_progress
            || o.jet_ai.landing_in_progress
            || self.heli_takeoff_or_landing.motion(o.id).is_some()
            || self.authored_paradrop_owns_motion(o.id, o)
        {
            return (to, velocity);
        }
        let grid = &self.pathfinding_system.grid;
        let airborne = from.y > o.ground_height + 0.05;
        if !airborne && o.pathfind_layer != PathfindLayerEnum::Ground as u8 {
            return (to, velocity);
        }
        let hull = Hull::of(o);
        let size = hull.half.x.hypot(hull.half.z);
        let lo = from.min(to) - Vec3::splat(size);
        let hi = from.max(to) + Vec3::splat(size);
        let mut earliest = 1.;
        let mut normal = Vec3::ZERO;
        let mut first_id = u32::MAX;
        self.partition_manager.visit_sweep_candidates(lo, hi, |id| {
            let id = ObjectId(id);
            if id == o.id || o.ignored_obstacle_id == Some(id) {
                return;
            }
            let Some(other) = self.objects.get(&id) else {
                return;
            };
            let building = other.is_kind_of(KindOf::Structure) && !other.is_kind_of(KindOf::Bridge);
            let flight = airborne && other.is_kind_of(KindOf::Aircraft) && other.is_above_terrain();
            if !(building || flight) || !solid_pair(o, other, self.frame) {
                return;
            }
            if let Some((t, n)) = hull.hit(Hull::of(other), travel)
                && (t < earliest || (t == earliest && id.0 < first_id))
            {
                first_id = id.0;
                earliest = t;
                normal = n;
            }
        });
        if airborne && travel.with_y(0.).length_squared() > 0.0001 {
            let owner = self.world_services.terrain();
            let read = owner.read().unwrap_or_else(|e| e.into_inner());
            let map = read.height_map();
            if let Some(t) = ridge_hit(from, to, |p| {
                self.terrain_ground_with_height_map(p, map)
                    .unwrap_or(o.ground_height)
            }) && t < earliest
            {
                // Keep the incoming vertical speed for the landing and bounce
                // callbacks. A ridge is ground, not a floating obstacle.
                let hit = from.lerp(to, t);
                let y = self
                    .terrain_ground_with_height_map(hit, map)
                    .unwrap_or(o.ground_height);
                return (hit.with_y(y), velocity);
            }
        }
        if earliest < 1. {
            to = from.lerp(to, (earliest - 0.01 / travel.length()).max(0.));
            velocity -= normal * velocity.dot(normal).min(0.);
        }
        (to, velocity)
    }
}

impl GameLogic {
    pub(super) fn sweep_locomotor_step(
        &mut self,
        id: ObjectId,
        mut to: Vec3,
        check_grid: bool,
    ) -> Vec3 {
        let o = &self.objects[&id];
        let requested = to;
        let mut velocity = o.movement.velocity;
        if check_grid
            && o.pathfind_layer == PathfindLayerEnum::Ground as u8
            && sweeps_world(o, self.frame)
            && !o.is_above_terrain()
            && let Some((stop, along)) =
                self.pathfinding_system
                    .grid
                    .ground_contact(o, o.get_position(), to, true)
        {
            to = stop;
            velocity = along.with_y(velocity.y);
        }
        let (pos, velocity) = self.sweep_travel(o, to, velocity);
        if pos != requested {
            let o = self.objects.get_mut(&id).unwrap();
            o.movement.velocity = velocity;
            o.invalidate_velocity_magnitude();
            o.is_blocked = true;
        }
        pos
    }

    pub(super) fn swept_motion_start(
        &mut self,
        id: ObjectId,
        ground: f32,
    ) -> crate::game_logic::object::MotionContact {
        use crate::game_logic::object::MotionContact;
        let o = &self.objects[&id];
        if !sweeps_world(o, self.frame) || o.is_kind_of(KindOf::Immobile) {
            return MotionContact::Start(ground);
        }
        let from = o.get_position();
        let mut to = o.motion_destination(self.frame);
        if !to.is_finite() || to == from {
            return MotionContact::Start(ground);
        }
        let grid = &self.pathfinding_system.grid;
        let mut v = o.movement.velocity;
        if from.y <= ground + 0.05
            && o.pathfind_layer == PathfindLayerEnum::Ground as u8
            && let Some((stop, along)) = grid.ground_contact(o, from, to.with_y(from.y), true)
        {
            to = stop.with_y(to.y);
            v = along.with_y(v.y);
        }
        let (pos, velocity) = self.sweep_travel(o, to, v);
        let floor = if from.x != pos.x || from.z != pos.z {
            self.terrain_ground_height_at(pos).map_or(ground, |h| {
                self.physics_ground_y_with_deck(
                    o,
                    grid.layer_height_clipped(pos, o.pathfind_layer, h),
                )
            })
        } else {
            ground
        };
        let floor = if pos.y <= from.y && (pos != to || !o.is_alive()) {
            self.contact_floor(o, pos, floor)
        } else {
            floor
        };
        if velocity != o.movement.velocity {
            let o = self.objects.get_mut(&id).unwrap();
            o.movement.velocity = velocity;
            o.invalidate_velocity_magnitude();
        }
        MotionContact::Swept(floor, pos)
    }
}

// Cheap conservative XZ gate. Use the same half-extents as the exact
// geometry dispatcher, including the legacy unauthored fallback.
pub(super) struct ContactBounds {
    position: Vec3,
    radius: f32,
}

impl ContactBounds {
    pub(super) fn of(o: &Object) -> Self {
        let g = super::collide_dispatch::host_object_footprint(o);
        let radius = if g.is_box {
            g.major_radius.abs() + g.minor_radius.abs()
        } else {
            g.major_radius.abs()
        };
        Self {
            position: o.get_position(),
            radius,
        }
    }

    pub(super) fn may_touch(&self, other: &Object) -> bool {
        let b = Self::of(other);
        let d = self.position - b.position;
        let r = self.radius + b.radius + 0.01;
        d.x * d.x + d.z * d.z <= r * r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(id: u32, kind: KindOf, pos: Vec3) -> Object {
        let mut t = ThingTemplate::new("SweepProbe");
        t.add_kind_of(kind);
        t.geometry_info.authored = true;
        t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        t.geometry_info.major_radius = 2.;
        t.geometry_info.minor_radius = 3.;
        t.geometry_info.height = 10.;
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        o.set_position(pos);
        o
    }

    #[test]
    fn overshoot_checks_thin_rotated_buildings_and_flight_clearance() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut wall = actor(1, KindOf::Structure, Vec3::new(150., 0., 100.));
        wall.set_orientation(0.71);
        world.partition_manager.register_object_geometry(
            1,
            150.,
            100.,
            super::super::collide_dispatch::host_object_footprint(&wall),
        );
        world.objects.insert(wall.id, wall);
        let mut jet = actor(2, KindOf::Aircraft, Vec3::new(20., 6., 100.));
        let d = Vec3::X * 300.;
        for height in [6., 11.] {
            jet.set_position(jet.get_position().with_y(height));
            let end = jet.get_position() + d;
            let (p, v) = world.sweep_travel(&jet, end, d);
            if height < 10. {
                assert!((140.0..150.0).contains(&p.x), "{p:?}");
                assert!(v.length() < d.length());
            } else {
                assert_eq!(p, end);
            }
        }
        jet.set_position(Vec3::new(150., 50., 100.));
        let (p, _) = world.sweep_travel(&jet, Vec3::new(150., -40., 100.), -Vec3::Y * 90.);
        assert!((10.0..10.02).contains(&p.y), "{p:?}");
        assert!((world.contact_floor(&jet, p, 0.) - 10.).abs() < 0.001);
        assert_eq!(world.contact_floor(&jet, p + Vec3::X * 20., 0.), 0.);
    }

    #[test]
    fn aircraft_crossing_an_entire_airframe_respects_altitude_and_exclusions() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let hovering = actor(1, KindOf::Aircraft, Vec3::new(150., 50., 100.));
        world.partition_manager.register_object_geometry(
            1,
            150.,
            100.,
            super::super::collide_dispatch::host_object_footprint(&hovering),
        );
        world.objects.insert(hovering.id, hovering);
        let mut plane = actor(2, KindOf::Aircraft, Vec3::new(20., 50., 100.));
        let d = Vec3::X * 300.;
        let cross = |o: &Object| world.sweep_travel(o, o.get_position() + d, d);
        let (p, v) = cross(&plane);
        assert!((145.9..146.).contains(&p.x), "{p:?}");
        assert_eq!(v, Vec3::ZERO);
        plane.ignored_obstacle_id = Some(ObjectId(1));
        assert_eq!(cross(&plane), (plane.get_position() + d, d));
        plane.ignored_obstacle_id = None;
        plane.set_position(plane.get_position().with_y(61.));
        assert_eq!(cross(&plane), (plane.get_position() + d, d));
    }

    #[test]
    fn off_map_endpoints_cannot_skip_walls_or_pinched_corners() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        let from = Vec3::new(5., 0., 5.);
        for p in [from + Vec3::X * 10., from + Vec3::Z * 10.] {
            grid.set_cell_obstacle(grid.world_to_grid(p), false, false);
        }
        for to in [Vec3::new(500., 0., 5.), Vec3::new(500., 0., 500.)] {
            let hit = grid.solid_contact(from, to, false).unwrap();
            assert!((9.9..10.).contains(&hit.x), "{hit:?}");
        }
    }

    #[test]
    fn ridge_between_clear_endpoints_survives_long_steps_in_both_directions() {
        let a = Vec3::new(3., 5., 2.);
        let b = Vec3::new(1603., 5., 2.);
        for (start, end, x) in [(a, b, 795.), (b, a, 805.)] {
            let t = ridge_hit(start, end, |p| (10. - (p.x - 800.).abs()).max(0.)).unwrap();
            assert!((start.lerp(end, t).x - x).abs() < 0.001);
        }
    }

    #[test]
    fn inertial_step_stops_at_a_grid_wall() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let grid = &mut w.pathfinding_system.grid;
        grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(105., 0., 105.)), false, false);
        let mut car = actor(3, KindOf::Vehicle, Vec3::new(20., 0., 105.));
        car.loco_appearance = LocomotorAppearance::Treads;
        car.movement.velocity = Vec3::X * 250.;
        let id = car.id;
        w.objects.insert(id, car);
        let motion = w.swept_motion_start(id, 0.);
        w.drive_owned_contact_with_effects(
            id,
            motion,
            Object::step_motion_contact_with_effects,
            &mut Default::default(),
        )
        .unwrap();
        let p = w.objects[&id].get_position();
        assert!((97.9..98.).contains(&p.x), "{p:?}");
        assert_eq!(w.objects[&id].movement.velocity.x, 0.);
    }

    #[test]
    fn crowded_cell_bounds_keep_every_exact_contact() {
        let actors: Vec<_> = (0..256)
            .map(|i| {
                actor(
                    i + 1,
                    KindOf::Infantry,
                    Vec3::new((i % 16) as f32 * 4., 0., (i / 16) as f32 * 4.),
                )
            })
            .collect();
        let mut pairs = 0;
        let mut admitted = 0;
        for (i, a) in actors.iter().enumerate() {
            let bounds = ContactBounds::of(a);
            for b in &actors[..i] {
                pairs += 1;
                if bounds.may_touch(b) {
                    admitted += 1;
                } else {
                    assert!(super::super::collide_dispatch::host_geom_collides(a, b).is_none());
                }
            }
        }
        let run = |filtered: bool| {
            let now = std::time::Instant::now();
            let mut count = 0;
            for (i, a) in actors.iter().enumerate() {
                let bounds = ContactBounds::of(a);
                for b in &actors[..i] {
                    if (!filtered || bounds.may_touch(b))
                        && super::super::collide_dispatch::host_geom_collides(a, b).is_some()
                    {
                        count += 1;
                    }
                }
            }
            (count, now.elapsed())
        };
        let (reference, full) = run(false);
        let (actual, filtered) = run(true);
        assert_eq!(reference, actual);
        eprintln!(
            "Crowd bounds admitted {admitted}/{pairs}, {actual} contacts, full {full:?}, filtered {filtered:?}"
        );
        assert!(admitted > 0 && admitted < pairs / 8);
    }
}
