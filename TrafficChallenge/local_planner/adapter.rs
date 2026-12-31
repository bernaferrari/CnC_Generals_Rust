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
                let left = if o.movement.has_next_path_node() {
                    f32::INFINITY
                } else {
                    distance
                };
                requests.push((index, Vec3::new(want.x, 0., want.y), left));
                agent.preferred = (want * o.march_speed(self.rules.motion_rules)).to_array();
                agent.mobile = true;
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
        crowd.plans.resize_with(agents.len(), || None);
        for (index, want, left) in requests {
            let [x, z] = advice[index].velocity;
            let v = Vec3::new(x, 0., z);
            let Some(heading) = v.try_normalize() else {
                continue;
            };
            // A changed waypoint invalidates this proposal in find_way.
            crowd.plans[index] = Some(PreparedPlan {
                want,
                left,
                plan: Plan {
                    course: Some(Course {
                        heading,
                        speed_limit: v.length(),
                    }),
                    ..Plan::default()
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::world_rules::MotionRules;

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
        assert_eq!(world.objects[&id].movement.target_position, Some(target));
    }
}
