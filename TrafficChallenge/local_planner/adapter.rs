//! Game-side experiment only. The host owns routing, reservations, vehicle
//! policy, acceleration, arrival, sweeps, and all changes to simulation state.
use super::*;
use generals_sim::pathfinding::SURFACE_GROUND;
use rts_traffic::{Agent, Planner};

impl GameLogic {
    pub(super) fn plan_walkers(&self, crowd: &mut Crowd) {
        if !self.rules.motion_rules.enhanced() {
            return;
        }
        self.builtin_look_ahead(crowd);
        if !crowd.plans.is_empty() && crowd.bodies.iter().any(|b| b.moving && b.is_walker) {
            self.refine_walker_plans(crowd);
        }
    }

    fn refine_walker_plans(&self, crowd: &mut Crowd) {
        let grid = &self.pathfinding_system.grid;
        let room = &self.logistics.field_operations.fieldcraft.room;
        let mut requests = Vec::new();
        let agents: Vec<_> = crowd
            .bodies
            .iter()
            .enumerate()
            .map(|(index, b)| {
                let mut agent = Agent {
                    id: b.id.0,
                    position: b.at.to_array(),
                    velocity: b.velocity.to_array(),
                    // An actor that keeps its host controller can still be
                    // moving. Model its current course, never command it.
                    mobile: b.moving,
                    preferred: b.velocity.to_array(),
                    radius: b.radius + b.disc_offset,
                    layer: b.layer,
                    ..Agent::default()
                };
                // Keep native policies near the destination, on decks and when
                // recovering from a stall. Idle actors remain visible as obstacles.
                if !b.moving
                    || !b.is_walker
                    || b.layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
                    || crowd.guided(b.id)
                    || crowd.channels.contains_key(&b.id)
                {
                    return agent;
                }
                let Some(o) = self.objects.get(&b.id) else {
                    return agent;
                };
                if o.ai_state() != AIState::Moving
                    || o.motion.locomotor.moving_backwards
                    || o.motion.blocking.standstill.1 > 0
                    || reserved_leg(o)
                    || room.awaiting_route(o)
                    || room.stalled(b.id, self.timing.frame)
                    || GroundRole::active(o).is_none()
                {
                    return agent;
                }
                let Some(to) = o.movement.target_position.map(|p| p.xz() - b.at) else {
                    return agent;
                };
                let distance = to.length();
                if distance < 4. * b.radius.max(4.) {
                    return agent;
                }
                if let Some(Some(p)) = crowd.plans.get(index) {
                    if p.plan.stop_at_post || !p.plan.asked.is_empty() {
                        return agent;
                    }
                }
                let want = to / distance;
                requests.push((index, Vec3::new(want.x, 0., want.y)));
                agent.preferred = (want * o.march_speed(self.rules.motion_rules)).to_array();
                agent
            })
            .collect();
        if requests.is_empty() {
            return;
        }
        let mut planner = Planner::default();
        let advice = planner.plan(
            &agents,
            1. / generals_sim::time::LOGIC_HZ as f32,
            |[x, z], r| {
                let origin = grid.origin();
                if x - r < origin.x || z - r < origin.z {
                    return true;
                }
                let lo = grid.world_to_grid(Vec3::new(x - r, 0., z - r));
                let hi = grid.world_to_grid(Vec3::new(x + r, 0., z + r));
                (lo.y..=hi.y).any(|row| {
                    (lo.x..=hi.x).any(|col| {
                        let cell = crate::game_logic::pathfinding::GridPos::new(col, row);
                        !grid.in_logical_extent(cell)
                            || grid.is_static_blocked(cell)
                            || !grid.cell_passable_for(cell, SURFACE_GROUND, false)
                    })
                })
            },
        );
        for (index, want) in requests {
            // A missing prediction defers to the serial pass. In particular,
            // never suppress its clearance requests by manufacturing a plan.
            let Some(prepared) = &mut crowd.plans[index] else {
                continue;
            };
            let pace = Vec2::from_array(agents[index].preferred).length();
            if let Some(course) = route_course(want, pace, advice[index].velocity) {
                prepared.plan.course = Some(course);
            }
        }
    }
}

// Adopt longitudinal advice only. The planner's first sidestep is about
// 15 degrees. A narrow tolerance accepts rounding but rejects every such
// turn, leaving lateral decisions to the host's rectangular hull checks.
fn route_course(want: Vec3, pace: f32, [x, z]: [f32; 2]) -> Option<Course> {
    let v = Vec3::new(x, 0., z);
    let heading = v.try_normalize()?;
    (heading.dot(want) >= 0.999).then(|| Course {
        heading,
        speed_limit: v.length().min(pace),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn local_planner_rejects_sidesteps_and_caps_speed() {
        for proposal in [[0., 0.], [7., 2.], [7., -2.], [-8., 0.]] {
            assert!(route_course(Vec3::X, 8., proposal).is_none());
        }
        assert_eq!(route_course(Vec3::X, 8., [3., 0.]).unwrap().speed_limit, 3.);
        assert_eq!(
            route_course(Vec3::X, 8., [10., 0.]).unwrap().speed_limit,
            8.
        );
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
            crowd.plans.is_empty(),
            "a serial decision must remain deferred"
        );
        // Supply the same prepared slot a batch would own, keeping this
        // fixture independent of the engine's parallelization threshold.
        crowd.plans.push(Some(PreparedPlan {
            want: Vec3::X,
            left: 160.,
            plan: Plan::default(),
        }));
        world.refine_walker_plans(&mut crowd);
        assert!(
            crowd.plans[0]
                .as_ref()
                .is_some_and(|p| p.fits(Vec3::X, 160.) && !p.fits(Vec3::Z, 160.))
        );
        let course = world
            .find_way(&mut crowd, &world.objects[&id], Vec3::X, 160.)
            .unwrap();
        assert!(course.heading.x > 0.99 && course.speed_limit > 0.);
        assert_eq!(world.objects[&id].movement.target_position, Some(target));
    }
}
