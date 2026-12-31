//! Experimental Enhanced steering. The game owns orders, path nodes,
//! acceleration, swept collision response and arrival checks.
use super::*;
use generals_sim::pathfinding::SURFACE_GROUND;
use rts_traffic::fleet::{Fleet, Settings, Unit};
use rts_traffic::throat;

impl GameLogic {
    pub(super) fn plan_fleet(&self, crowd: &mut Crowd) {
        crowd.plans.clear();
        if !self.rules.motion_rules.enhanced() {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        let room = &self.logistics.field_operations.fieldcraft.room;
        let mut agents = Vec::with_capacity(crowd.bodies.len());
        let mut goals = Vec::with_capacity(crowd.bodies.len());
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
        // The single-file controller is for a local vehicle queue.
        // Walkers still use the full fleet snapshot and the swept pass.
        let passage = if agents.len() <= 128 && agents.iter().any(|u| !u.walker && u.speed > 0.) {
            let mut vehicles = agents.clone();
            for u in &mut vehicles {
                if u.walker {
                    u.direction = [0.; 2];
                }
            }
            throat::guide_with_lead(
                &vehicles,
                &goals,
                grid.origin().xz().to_array(),
                grid.grid_size(),
                1.5,
                |x, y| {
                    let cell = crate::game_logic::pathfinding::GridPos::new(x, y);
                    !grid.in_logical_extent(cell)
                        || grid.is_static_blocked(cell)
                        || !grid.cell_passable_for(cell, SURFACE_GROUND, false)
                },
            )
        } else {
            Vec::new()
        };
        let mut planner = Fleet::with_settings(Settings {
            steering: 0.8,
            walker_steering: 0.2,
            ..Settings::default()
        });
        // A route can begin inside an impassable tile. A second disc
        // veto would freeze the mover there. The game's swept hull check
        // still validates the actual turn and displacement every tick.
        let advice = planner.plan(&agents, 1. / generals_sim::time::LOGIC_HZ as f32, |_, _| {
            false
        });
        crowd.plans.extend(
            agents
                .iter()
                .zip(advice)
                .enumerate()
                .map(|(i, (a, result))| {
                    if a.direction == [0., 0.] || a.speed <= 0. {
                        return None;
                    }
                    let want = Vec3::new(a.direction[0], 0., a.direction[1]);
                    let velocity = passage
                        .get(i)
                        .copied()
                        .flatten()
                        .map(|v| limited_velocity(v, 0.))
                        .unwrap_or_else(|| follow(a, result.velocity));
                    Some(PreparedPlan {
                        want,
                        left: a.distance,
                        plan: Plan {
                            course: Some(route_course(want, a.speed, velocity)),
                            ..Plan::default()
                        },
                    })
                }),
        );
    }
}

// The host already brakes and stops at the final post. Preserve that
// approach within one hull length. A moving column needs a minimum
// request to overcome the host's own additional braking behind a leader.
fn follow(unit: &Unit, velocity: [f32; 2]) -> [f32; 2] {
    if unit.distance < 2. * unit.half_length {
        return (Vec2::from_array(unit.direction) * unit.speed).to_array();
    }
    limited_velocity(velocity, 0.15 * unit.speed)
}

fn limited_velocity(velocity: [f32; 2], minimum: f32) -> [f32; 2] {
    let v = Vec2::from_array(velocity);
    (v.normalize_or_zero() * v.length().max(minimum)).to_array()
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
        assert_eq!(follow(&u, [0., 0.]), [0., 0.]);
        assert_eq!(follow(&u, [0., 1.]), [0., 1.5]);
        u.distance = 9.;
        assert_eq!(follow(&u, [0., 1.]), [10., 0.]);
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
