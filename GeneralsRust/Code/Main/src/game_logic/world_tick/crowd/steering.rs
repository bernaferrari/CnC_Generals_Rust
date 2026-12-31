//! One steering decision per mover. Both parallel predictions and the
//! serial fallback use the same goal, observations, and clearance rules.
mod avoidance;
#[cfg(test)]
mod crossing_tests;
mod prediction;
#[cfg(test)]
mod tests;

use super::super::contact_policy::{Response, wreck_response};
use super::*;
use glam::Vec4;
use prediction::{GROUPS, Headings};

const MIN_STEERING_SPEED: f32 = 4.;
/// A driver slow enough to be blocked can give up its extra prediction
/// margin after five ticks. Never shrink the hull used by the contact sweep.
const TIGHT_TURN_TICKS: u16 = PROBE_TICKS / 2;
/// After a third of a second with no useful displacement, an unreserved vehicle
/// can make a short swept step to let the contact pass find a slide.
const PROBE_TICKS: u16 = generals_sim::time::LOGIC_HZ as u16 / 3;
/// Give normal steering and the first route retry time to clear a bend.
const WALKER_PROBE_TICKS: u16 = 2 * generals_sim::time::LOGIC_HZ as u16;

/// What one mover makes of the crowd around him.
#[derive(Default)]
struct Plan {
    course: Option<Course>,
    stop_at_post: bool,
    asked: Vec<(ObjectId, Vec2)>,
}

/// A plan made before the first of them moved, and what it was made for.
pub(super) struct PreparedPlan {
    want: Vec3,
    left: f32,
    plan: Plan,
}

impl PreparedPlan {
    /// The goal shifts a hair every tick. A new order or a bend turns further.
    fn fits(&self, want: Vec3, left: f32) -> bool {
        self.want.dot(want) > 0.9995 && (self.left == left || (self.left - left).abs() < 2.)
    }
}

/// Clearance along each possible heading, measured in world units.
/// Traffic policy decides how far ahead each peer can influence the mover.
/// The search only compares contact geometry, then checks terrain in order.
struct HeadingSearch<'a> {
    me: &'a Body,
    pace: f32,
    look: f32,
    directions: [Vec2; LANES],
    headings: [Headings; GROUPS],
    free: [Vec4; GROUPS],
    crossing: u32,
    in_column: bool,
    parked_ahead: Option<(f32, Body)>,
    candidates: Vec<YieldCandidate>,
}

struct YieldCandidate {
    distance: f32,
    id: ObjectId,
    is_walker: bool,
}

/// The part of the world that steering reads. Nothing in here can change
/// while it is borrowed, so any number of movers may look at once.
struct Sight<'a> {
    objects: &'a HostObjectStore,
    room: &'a crate::game_logic::elbow_room::ElbowRoom,
    grid: &'a crate::game_logic::PathfindingGrid,
    frame: u32,
    /// Who may be run over takes the whole world to answer. Without it such a
    /// mover plans when it is his turn.
    rams: Option<&'a dyn Fn(&Object, &Object) -> bool>,
}

/// The effective goal after doorway guidance. A bay can shorten the
/// approach, a lead can redirect it, and a queue caps the final clearance.
struct SteeringGoal {
    want: Vec2,
    left: f32,
    doorway_guided: bool,
    queue: Option<f32>,
    stalled: bool,
    close_pass: bool,
}

impl SteeringGoal {
    fn stalled_walker(&self, me: &Body) -> bool {
        me.is_walker && self.stalled
    }

    fn prediction_radius(&self, me: &Body, peer: &Body) -> f32 {
        let margin = if self.close_pass {
            0.2
        } else if me.is_walker && peer.is_walker {
            0.5
        } else if peer.moving {
            2.5
        } else {
            1.5
        };
        me.radius + peer.radius + margin
    }
}

impl Course {
    fn hold(me: &Body) -> Self {
        Self {
            heading: Vec3::new(me.axis.x, 0., me.axis.y),
            speed_limit: 0.,
        }
    }
}

impl Sight<'_> {
    /// None if he has to look again when it is his turn.
    fn course(&self, crowd: &Crowd, o: &Object, want: Vec3, left: f32) -> Option<Plan> {
        let me = crowd.body(o.id)?;
        let want = want.xz().try_normalize()?;
        // In a mass infantry battle the pressure field already accounts
        // for crossing and opposing streams. A separate fifteen-heading
        // search per soldier is only useful near hulls, gaps and goals.
        if me.is_walker
            && left > 16.
            && !crowd.guided(me.id)
            && (crowd.bodies.len() >= 512
                || (left > 28.
                    && o.ai_state() == AIState::AttackMoving
                    && crowd.cells.get(cell(me.at)).len() >= 8))
            && let Some(v) = crowd.infantry.course(me, want)
        {
            let v = Vec3::new(v.x, 0., v.y);
            return Some(Plan {
                course: Some(Course {
                    heading: v.normalize_or_zero(),
                    speed_limit: o.march_speed(generals_sim::world_rules::MotionRules::Enhanced) * v.length(),
                }),
                ..Plan::default()
            });
        }
        let mut plan = Plan::default();
        let Some(goal) = self.steering_goal(crowd, me, o, want, left) else {
            plan.course = Some(Course::hold(me));
            return Some(plan);
        };
        // A short steering lead can still belong to the previous route.
        // Only settle a vehicle that is also close to its assigned post.
        let stop_radius = 0.35 * (me.disc_offset + me.radius);
        plan.stop_at_post = !me.is_walker
            && !reserved_leg(o)
            && goal.left < stop_radius
            && goal.want.dot(me.axis) < 0.7
            && !o.movement.has_next_path_node()
            && o.motion.navigation.requested_destination.is_some_and(|to| {
                me.at.distance_squared(to.xz()) < stop_radius * stop_radius
                    && self.room.bound_for(me.id, to.xz())
            });
        let pace = o
            .march_speed(generals_sim::world_rules::MotionRules::Enhanced)
            .min(o.motion.locomotor.desired_speed.max(1.))
            .max(MIN_STEERING_SPEED);
        let look = if me.is_walker {
            (pace * 1.6).clamp(14., 45.)
        } else {
            (pace * 2.2).clamp(45., 120.)
        };
        let look = look.min(goal.left.max(me.disc_offset + me.radius));
        let mut search = HeadingSearch::new(crowd, me, goal.want, pace, look);
        self.observe_neighbours(crowd, o, &goal, &mut search)?;
        search.finish_plan(crowd, self.grid, o, &goal, &mut plan);
        Some(plan)
    }

    /// A driver already in the waiting bay must hold before any lead
    /// or alternative heading can redirect the ordered route.
    fn steering_goal(
        &self,
        crowd: &Crowd,
        me: &Body,
        o: &Object,
        mut want: Vec2,
        mut left: f32,
    ) -> Option<SteeringGoal> {
        // A turn that never comes is no longer worth waiting for.
        let patient = !o.fed_up();
        let bay = crowd.bays.get(&me.id).filter(|_| patient);
        if let Some(bay) = bay {
            let to = *bay - me.at;
            left = to.length();
            if left < 8. {
                return None;
            }
            want = to / left;
        }
        let lead = crowd
            .leads
            .get(&me.id)
            .filter(|_| patient)
            .and_then(|p| (*p - me.at).try_normalize());
        // Scripted movers also need clearance recovery, even without
        // a player order eligible for a route retry.
        let stalled = o.motion.blocking.standstill.1 >= Object::IMPATIENT || self.room.stalled(me.id, self.frame);
        let queue = crowd.queue.get(&me.id).copied().filter(|_| patient);
        // A stopped driver can look for a tighter turn while lining up
        // for an entrance. A probe still requires an unreserved route.
        let close_pass = !me.is_walker
            && bay.is_none()
            && queue.is_none()
            && me.speed < MIN_STEERING_SPEED * 0.5
            && (stalled || o.motion.blocking.standstill.1 >= TIGHT_TURN_TICKS);
        Some(SteeringGoal {
            want: lead.unwrap_or(want),
            left,
            doorway_guided: bay.is_some() || lead.is_some(),
            queue,
            stalled,
            close_pass,
        })
    }

    /// A missing ram decision defers the entire plan to the serial pass.
    /// No requests or orders are published while observing neighbours.
    fn observe_neighbours(
        &self,
        crowd: &Crowd,
        o: &Object,
        goal: &SteeringGoal,
        search: &mut HeadingSearch<'_>,
    ) -> Option<()> {
        let (me, pace, look, want) = (search.me, search.pace, search.look, goal.want);
        let at = o.get_position().xz();
        let wedged = goal.stalled_walker(me);
        // A moving friendly pedestrian only slows a chassis at a one-lane
        // approach. In an open field this pair cannot affect any heading.
        // A vehicle must remain free to line up for a turn before the
        // queue issues its first bay or lead. Reuse this for walker priority.
        let narrow = !me.is_walker
            && self.room.gaps.iter().any(|gap| gap.within_approach(at));
        search.in_column = !narrow && self.room.in_rank(o);
        let passage_goal = o
            .motion.navigation.requested_destination
            .filter(|_| me.is_walker && o.ai_state() == AIState::Moving)
            .map(|p| p.xz());
        let reach = look + me.disc_offset + me.radius + crowd.widest + 20.;
        for row in crowd.cells.forward_rows(me, at, want, reach) {
            for &index in row {
                let peer = &crowd.bodies[index as usize];
                if peer.id == me.id || peer.layer != me.layer {
                    continue;
                }
                let to = peer.at - at;
                let span = me.disc_offset + me.radius + peer.disc_offset + peer.radius;
                if to.dot(want) < -me.rear_allowance()
                    || to.length_squared() > (look + span + 20.).powi(2)
                {
                    continue;
                }
                let soft = me.has_friendly_walker(peer);
                if soft
                    && peer.moving
                    && !peer.may_yield
                    && !narrow
                {
                    continue;
                }
                if wedged
                    && peer.is_walker
                    && peer.owner == me.owner
                    && (peer.moving
                        || self
                            .objects
                            .get(&peer.id)
                            .is_some_and(|other| o.slips_past(other)))
                {
                    continue;
                }
                // Colleagues at a dock squeeze by when they cannot get around.
                if me.owner.is_some()
                    && peer.owner == me.owner
                    && (goal.stalled || to.length_squared() < (me.radius + peer.radius).powi(2))
                    && self
                        .objects
                        .get(&peer.id)
                        .is_some_and(|other| {
                            o.works_beside(other) || goal.stalled && o.slips_past(other)
                        })
                {
                    continue;
                }
                if !me.is_walker
                    && peer.is_walker
                    && peer.owner != me.owner
                    && o.rams()
                    && let Some(walker) = self.objects.get(&peer.id)
                    && (self.rams?)(o, walker)
                {
                    continue;
                }
                // An idle friendly walker will have stepped aside by then.
                let patience = if soft && peer.may_yield {
                    0.35 * pace
                } else if peer.moving {
                    search.crossing_distance(crowd, peer, to, want)
                } else {
                    if let Some(other) = self.objects.get(&peer.id)
                        && (wreck_response(o, other).is_some_and(|r| !matches!(r, Response::Block))
                            || (o.can_crush_or_squish(other, false) && (self.rams?)(o, other)))
                    {
                        continue;
                    }
                    look
                };
                search.observe(
                    peer,
                    to,
                    goal.prediction_radius(me, peer),
                    patience,
                    passage_goal,
                );
            }
        }
        Some(())
    }
}

impl HeadingSearch<'_> {
    /// Both drivers must agree on who reaches the crossing first. Object
    /// identity breaks close ties without consuming a random draw.
    fn crossing_distance(&self, crowd: &Crowd, peer: &Body, to: Vec2, want: Vec2) -> f32 {
        if !self.me.is_walker && peer.is_walker {
            return 0.12 * self.pace;
        }
        if self.me.is_walker != peer.is_walker
            || peer.course.dot(want).abs() >= 0.8
            || (peer.speed <= 1. && crowd.bays.contains_key(&peer.id))
        {
            return self.look;
        }
        let across = want.perp_dot(peer.course);
        let mine = to.perp_dot(peer.course) / across / self.me.speed.max(8.);
        let theirs = to.perp_dot(want) / across / peer.speed.max(8.);
        let first = if (mine - theirs).abs() < 0.25 {
            self.me.id < peer.id
        } else {
            mine < theirs
        };
        if first { 0.4 * self.pace } else { self.look }
    }

    fn request_clearance(&self, plan: &mut Plan, goal: &SteeringGoal, vehicles_only: bool) {
        if let Some(nearest) = self
            .candidates
            .iter()
            .filter(|unit| !vehicles_only || !unit.is_walker)
            .min_by(|a, b| a.distance.total_cmp(&b.distance).then(a.id.cmp(&b.id)))
        {
            plan.asked.push((nearest.id, goal.want));
        }
    }

    fn finish_plan(
        &self,
        crowd: &Crowd,
        grid: &PathfindingGrid,
        o: &Object,
        goal: &SteeringGoal,
        plan: &mut Plan,
    ) {
        let (me, pace, look) = (self.me, self.pace, self.look);
        let free = self.distances();
        let best = self.choose(crowd, grid, o, &free, goal.close_pass);
        let errand = o.motion.movement_yield.is_moving_away();
        let can_probe = !errand && !goal.doorway_guided && goal.queue.is_none();
        // The direct steering target can be a temporary bend beneath a
        // parked tank. Aim the shoulder detour at the post on the far side
        // when it is close and the terrain is clear. Keep the original
        // route and leave scripted, hazardous and queued approaches alone.
        if can_probe && goal.stalled && reserved_leg(o) {
            self.request_clearance(plan, goal, false);
        } else if can_probe && goal.stalled_walker(me) && o.motion.blocking.standstill.1 >= WALKER_PROBE_TICKS {
            // The terrain can admit a detour that the parked hull still blocks.
            // Keep the request alive even when a shoulder probe finds a lane.
            self.request_clearance(plan, goal, true);
        }
        if can_probe
            && goal.stalled_walker(me)
            && !reserved_leg(o)
            && best == 0
            && let Some(course) = self.step_past_corner(crowd, grid, o, &free)
        {
            plan.course = Some(course);
            return;
        } else if can_probe
            && me.is_walker
            && !reserved_leg(o)
            && let Some((distance, blocker)) = self.parked_ahead
            && let Some(target) = self.detour_target(grid, o, goal, distance, blocker)
            && let Some(heading) = crowd.around_parked(me, blocker, target, grid, o)
        {
            plan.course = Some(Course {
                heading: Vec3::new(heading.x, 0., heading.y),
                speed_limit: 0.75 * pace,
            });
            return;
        }

        // Requests depend on the best unqueued route. Joining a queue
        // must not cause a vehicle to ask everyone ahead to step aside.
        if !errand && plan.asked.is_empty() {
            let boxed = crowd.fan[best].2.abs() > 0.7 || free[best] < 0.45 * look;
            // A driver at the back of a queue cannot reach everyone in
            // sight. Leave room to start even at rest, but only warn walkers
            // along the reachable part of the next second of travel.
            let direct = goal.queue.map_or(free[0], |room| free[0].min(room));
            let advance = me.velocity.dot(goal.want).max(0.).min(direct);
            let warn = (advance + 0.2 * pace + me.radius).min(1.5 * pace);
            for &YieldCandidate {
                distance: way,
                id,
                is_walker,
            } in &self.candidates
            {
                if (is_walker && !me.is_walker && way < warn)
                    || (boxed
                        && (me.is_walker == is_walker || goal.stalled_walker(me))
                        && way < look)
                {
                    plan.asked.push((id, goal.want));
                }
            }
        }

        let clearance = goal.queue.map_or(free[best], |room| free[best].min(room));
        if clearance < if me.is_walker { 0.8 } else { 2. } {
            plan.course = Some(if can_probe {
                self.probe_or_hold(crowd, grid, o, goal, &free)
            } else {
                Course::hold(me)
            });
            return;
        }
        let headway = if me.is_walker { 0.3 } else { 0.5 };
        let limit = if clearance >= look * 0.98 {
            f32::INFINITY
        } else {
            clearance / headway
        };
        // Brake for pedestrians in a one-lane approach. In open terrain
        // soldiers already steer around the predicted path of the hull.
        let in_traffic = self.crossing & (1 << best) != 0;
        let limit = if in_traffic {
            limit.min(0.4 * pace)
        } else {
            limit
        };
        let dir = self.directions[best];
        if best != 0 || limit.is_finite() || goal.doorway_guided {
            plan.course = Some(Course {
                heading: Vec3::new(dir.x, 0., dir.y),
                speed_limit: limit,
            });
        }
    }
}
impl GameLogic {
    /// Everybody looks where to go at once, before the first of them moves.
    /// Looking only reads the notes and the ground, so all cores share it.
    pub(in super::super) fn look_ahead(&self, crowd: &mut Crowd) {
        /// Fewer than this are quicker done one after the other.
        const PARALLEL_THRESHOLD: usize = 96;
        let mut moving = crowd.bodies.iter().filter(|b| b.moving);
        if moving.nth(PARALLEL_THRESHOLD - 1).is_none() {
            return;
        }
        use rayon::prelude::*;
        let (objects, room, grid, frame) = (
            &self.objects,
            &self.logistics.field_operations.fieldcraft.room,
            &self.pathfinding_system.grid,
            self.timing.frame,
        );
        let notes = &*crowd;
        let plans = crowd
            .bodies
            .par_iter()
            .with_min_len(24)
            .map(|b| {
                if !b.moving {
                    return None;
                }
                let sight = Sight {
                    objects,
                    room,
                    grid,
                    frame,
                    rams: None,
                };
                let o = objects.get(&b.id)?;
                // accept_march_route holds a redirected rank until its new
                // path arrives. Keep its body visible to other drivers.
                if o.motion.locomotor.moving_backwards
                    || room.awaiting_route(o)
                    || GroundRole::active(o).is_none()
                {
                    return None;
                }
                let to = (o.movement.target_position? - o.get_position()).with_y(0.);
                let want = to.try_normalize()?;
                let left = if o.movement.has_next_path_node() {
                    f32::INFINITY
                } else {
                    to.length()
                };
                sight
                    .course(notes, o, want, left)
                    .map(|plan| PreparedPlan { want, left, plan })
            })
            .collect();
        crowd.plans = plans;
    }

    /// Where to steer and how fast, on the way `want` towards a point `left` away.
    pub(in super::super) fn find_way(
        &self,
        crowd: &mut Crowd,
        o: &Object,
        want: Vec3,
        left: f32,
    ) -> Option<Course> {
        if !self.rules.motion_rules.enhanced() || o.motion.locomotor.moving_backwards || GroundRole::active(o).is_none() {
            return None;
        }
        let index = *crowd.places.get(&o.id)? as usize;
        // What he saw before anybody moved still holds, unless he has a
        // different way to go by now.
        let prepared = crowd
            .plans
            .get_mut(index)
            .and_then(Option::take)
            .filter(|prepared| prepared.fits(want, left));
        let plan = match prepared {
            Some(prepared) => prepared.plan,
            None => {
                let rams = |o: &Object, walker: &Object| self.may_ram(o, walker);
                Sight {
                    objects: &self.objects,
                    room: &self.logistics.field_operations.fieldcraft.room,
                    grid: &self.pathfinding_system.grid,
                    frame: self.timing.frame,
                    rams: Some(&rams),
                }
                .course(crowd, o, want, left)?
            }
        };
        if plan.stop_at_post {
            crowd.stop_at_post.push(o.id);
        }
        for (id, want) in plan.asked {
            crowd.request_yield(id, o.id, want);
        }
        plan.course
    }
}
