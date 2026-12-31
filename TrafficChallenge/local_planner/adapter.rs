//! Experimental Enhanced steering. The game owns orders, path nodes,
//! acceleration, swept collision response and arrival checks.
use super::*;
use generals_sim::pathfinding::SURFACE_GROUND;
use rts_traffic::fleet::Unit;

impl GameLogic {
    pub(super) fn plan_fleet(&mut self, crowd: &mut Crowd) {
        crowd.plans.clear();
        crowd.gate_orders.clear();
        crowd.alignment.clear();
        if !self.rules.motion_rules.enhanced() {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        let room = &self.logistics.field_operations.fieldcraft.room;
        // Reuse each world's snapshot buffers without holding a mutable
        // borrow of the driver while querying objects and terrain.
        let mut agents = std::mem::take(&mut self.kit_driver.samples);
        let mut goals = std::mem::take(&mut self.kit_driver.posts);
        agents.clear();
        goals.clear();
        agents.reserve(crowd.bodies.len());
        goals.reserve(crowd.bodies.len());
        for b in &crowd.bodies {
            let mut goal = b.at;
            let mut agent = Unit {
                id: b.id.0,
                position: b.at.to_array(),
                velocity: b.velocity.to_array(),
                forward: b.axis.to_array(),
                half_length: b.radius + b.disc_offset,
                half_width: b.radius,
                walker: b.is_walker,
                layer: b.layer,
                ..Unit::default()
            };
            if b.moving
                && let Some(o) = self.objects.get(&b.id)
                && !o.motion.locomotor.moving_backwards
                && !room.awaiting_route(o)
                && GroundRole::active(o).is_some()
                && let Some(target) = o.movement.target_position
            {
                goal = o
                    .motion
                    .navigation
                    .requested_destination
                    .unwrap_or(target)
                    .xz();
                let to = target.xz() - b.at;
                agent.direction = to.normalize_or_zero().to_array();
                agent.distance = if o.movement.has_next_path_node() {
                    f32::INFINITY
                } else {
                    to.length()
                };
                agent.stalled = o.motion.blocking.standstill.1 as u32;
                agent.speed = o.march_speed(self.rules.motion_rules);
            }
            agents.push(agent);
            goals.push(goal.to_array());
        }
        // Keep hostile crush targets out of a driver's avoidance layer
        // only when every active chassis can legally run them over.
        // The host still owns combat and collision response.
        if agents.len() <= 128 {
            separate_crush_targets(self, crowd, &mut agents);
        }
        let advice = self.kit_driver.plan(
            self.timing.frame,
            &agents,
            &goals,
            grid.origin().xz().to_array(),
            grid.grid_size(),
            &|x, y| {
                let cell = crate::game_logic::pathfinding::GridPos::new(x, y);
                !grid.in_logical_extent(cell)
                    || grid.is_static_blocked(cell)
                    || !grid.cell_passable_for(cell, SURFACE_GROUND, false)
            },
        );
        for (i, (a, result)) in agents.iter().zip(advice).enumerate() {
            if a.direction == [0.; 2] || a.speed <= 0. {
                crowd.plans.push(None);
                continue;
            }
            let id = crowd.bodies[i].id;
            let want = Vec3::new(a.direction[0], 0., a.direction[1]);
            let post = Vec2::from_array(goals[i]);
            if result.gate {
                crowd.gate_orders.insert(id, (post, result.alignment));
            }
            crowd.plans.push(Some(PreparedPlan {
                want,
                left: a.distance,
                plan: Plan {
                    course: Some(route_course(want, a.speed, result.velocity)),
                    stop_at_post: result.park && room.bound_for(id, post),
                    ..Plan::default()
                },
            }));
        }
        self.kit_driver.samples = agents;
        self.kit_driver.posts = goals;
    }
}

fn separate_crush_targets(world: &GameLogic, crowd: &Crowd, agents: &mut [Unit]) {
    let drivers: Vec<_> = agents
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.walker && a.speed > 0.)
        .filter_map(|(i, _)| world.objects.get(&crowd.bodies[i].id))
        .collect();
    if drivers.is_empty() {
        return;
    }
    for (b, a) in crowd.bodies.iter().zip(agents) {
        if b.is_walker
            && let Some(peer) = world.objects.get(&b.id)
            && drivers.iter().all(|driver| world.may_ram(driver, peer))
        {
            a.layer = u8::MAX;
        }
    }
}

impl GameLogic {
    pub(super) fn fleet_course(
        &self,
        crowd: &mut Crowd,
        o: &Object,
        want: Vec3,
        left: f32,
    ) -> Option<Course> {
        if !self.rules.motion_rules.enhanced()
            || o.motion.locomotor.moving_backwards
            || GroundRole::active(o).is_none()
        {
            return None;
        }
        let index = *crowd.places.get(&o.id)? as usize;
        let body = &crowd.bodies[index];
        // A short route lead alone is not a parking instruction. Recheck
        // the current assignment here, including on a direct call.
        if crowd.plans.is_empty()
            && !body.is_walker
            && left.is_finite()
            && !reserved_leg(o)
            && !o.movement.has_next_path_node()
            && let Some(post) = o.motion.navigation.requested_destination
        {
            let radius = 0.35 * (body.disc_offset + body.radius);
            if left < radius
                && want.xz().dot(body.axis) < 0.7
                && body.at.distance_squared(post.xz()) < radius * radius
                && self
                    .logistics
                    .field_operations
                    .fieldcraft
                    .room
                    .bound_for(o.id, post.xz())
            {
                crowd.stop_at_post.push(o.id);
            }
        }
        if crowd.plans.is_empty() && body.is_walker {
            return self.foot_contact(crowd, o, body, want);
        }
        let prepared = crowd.plans.get_mut(index)?.take()?;
        if let Some((post, alignment)) = crowd.gate_orders.remove(&o.id) {
            // The opening is anchored to the final order. A route lead
            // may slide along the shoulder while the vehicle queues.
            let target = o
                .motion
                .navigation
                .requested_destination
                .or(o.movement.target_position)?;
            if post != target.xz() {
                return None;
            }
            if let Some(align) = alignment {
                crowd.alignment.insert(o.id, align);
            }
        } else if !prepared.fits(want, left) {
            return None;
        }
        let plan = prepared.plan;
        if plan.stop_at_post && !reserved_leg(o) {
            crowd.stop_at_post.push(o.id);
        }
        // Preserve the host's once-only handling of explicit requests.
        // The fleet generates velocities only and never asks a parked
        // bystander to change its order.
        for (id, direction) in plan.asked {
            crowd.request_yield(id, o.id, direction);
        }
        plan.course
    }

    // Between surveys the only pedestrian override is at immediate
    // contact. A stalled walker can resume through opposing walkers, but
    // approaches a chassis at a crawl under the normal collision sweep.
    fn foot_contact(&self, crowd: &Crowd, o: &Object, body: &Body, want: Vec3) -> Option<Course> {
        let hold = Course {
            heading: want,
            speed_limit: 0.,
        };
        if crowd.queue.get(&o.id).is_some_and(|gap| *gap <= 0.) {
            return Some(hold);
        }
        let mut opposed = false;
        for peer in crowd.near(body.at, body.radius + crowd.widest) {
            let separation = peer.at - body.at;
            let reach = body.radius + peer.radius + peer.disc_offset;
            if peer.id == o.id
                || peer.layer != body.layer
                || separation.dot(want.xz()) < 0.
                || separation.length_squared() > reach * reach
            {
                continue;
            }
            if !peer.is_walker {
                return Some(Course {
                    heading: want,
                    speed_limit: o.march_speed(self.rules.motion_rules) * 0.25,
                });
            }
            opposed |= peer.velocity.dot(want.xz()) < 0.;
        }
        (opposed && o.motion.blocking.standstill.1 < Object::IMPATIENT).then_some(hold)
    }
}

fn route_course(want: Vec3, pace: f32, [x, z]: [f32; 2]) -> Course {
    let v = Vec3::new(x, 0., z);
    Course {
        heading: v.try_normalize().unwrap_or(want),
        speed_limit: v.length().min(pace),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit_driver::follow_at;
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn local_planner_accepts_lateral_advice_and_stops() {
        let turn = route_course(Vec3::X, 8., [8., 6.]);
        assert_eq!(turn.speed_limit, 8.);
        assert!(turn.heading.z > 0.5);
        let stop = route_course(Vec3::X, 8., [0., 0.]);
        assert_eq!(stop.heading, Vec3::X);
        assert_eq!(stop.speed_limit, 0.);
    }

    #[test]
    fn local_planner_keeps_final_approach_and_queue_stops() {
        let mut u = Unit {
            direction: [1., 0.],
            distance: f32::INFINITY,
            speed: 10.,
            half_length: 5.,
            ..Unit::default()
        };
        assert_eq!(follow_at(&u, [0., 0.], 0.15), [0., 0.]);
        assert_eq!(follow_at(&u, [0., 1.], 0.15), [0., 1.5]);
        u.distance = 9.;
        assert_eq!(follow_at(&u, [0., 1.], 0.15), [10., 0.]);
    }

    #[test]
    fn local_planner_is_enhanced_only_and_preserves_route_authority() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut template = ThingTemplate::new("Walker");
        template.add_kind_of(KindOf::Infantry).set_health(100.);
        let id = ObjectId(7);
        let mut unit = Object::new(template, id, Team::Neutral);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        unit.set_position(Vec3::new(120., 0., 120.));
        unit.set_physical_velocity(Vec3::X * 8.);
        unit.movement.max_speed = 8.;
        unit.set_ai_state(
            AIState::Moving,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        let target = Vec3::new(280., 0., 120.);
        unit.movement.target_position = Some(target);
        world.objects.insert(id, unit);
        let mut crowd = Crowd::survey(&world);
        world.rules.motion_rules = MotionRules::Classic;
        world.look_ahead(&mut crowd);
        assert!(crowd.plans.is_empty());
        world.rules.motion_rules = MotionRules::Enhanced;
        world.look_ahead(&mut crowd);
        assert!(
            crowd.plans[0]
                .as_ref()
                .is_some_and(|p| p.fits(Vec3::X, 160.) && !p.fits(Vec3::Z, 160.))
        );
        let course = world
            .find_way(&mut crowd, &world.objects[&id], Vec3::X, 160.)
            .unwrap();
        assert!(course.heading.x > 0.99 && course.speed_limit > 0.);
        assert!(
            world
                .find_way(&mut crowd, &world.objects[&id], Vec3::X, 160.)
                .is_none()
        );
        world.look_ahead(&mut crowd);
        assert!(
            world
                .find_way(&mut crowd, &world.objects[&id], Vec3::Z, 160.)
                .is_none()
        );
        assert_eq!(world.objects[&id].movement.target_position, Some(target));
    }
}
