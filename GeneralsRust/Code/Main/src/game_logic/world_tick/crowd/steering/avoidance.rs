//! Local recovery around stopped vehicles and tight corners.
//! The route and all contact sweeps remain authoritative.
use super::*;

impl Crowd {
    /// Near a parking space a greedy search can prefer the blocked direct
    /// route forever. Try both shoulders of the column as two-corner paths.
    /// The nearest face defines the axes even when the goal is off to a side.
    /// Recompute from this tick's stationary hulls. No temporary order, save
    /// state or destination reservation can outlive a departing vehicle.
    pub(super) fn around_parked(
        &self,
        me: &Body,
        blocker: Body,
        goal: Vec2,
        grid: &crate::game_logic::PathfindingGrid,
        unit: &Object,
    ) -> Option<Vec2> {
        let relative = blocker.at - me.at;
        let major = relative.dot(blocker.axis);
        let minor = relative.dot(blocker.axis.perp());
        let (front, depth, width) = if major.abs() - blocker.disc_offset >= minor.abs() {
            (
                blocker.axis * major.signum(),
                blocker.disc_offset + blocker.radius,
                blocker.radius,
            )
        } else {
            (
                blocker.axis.perp() * minor.signum(),
                blocker.radius,
                blocker.disc_offset + blocker.radius,
            )
        };
        let side = front.perp();
        let face = relative.dot(front) - depth;
        if face < me.radius - 0.1 || goal.dot(front) <= face {
            return None;
        }
        let inset = me.radius + 1.;
        let near = face - inset;
        let far = face + 2. * (depth + inset);
        let offset = relative.dot(side);
        let mut edges = [offset + width + inset, offset - width - inset];
        // Merge neighboring shoulders in the same row. Limit the horizon
        // and the work. The real sweep remains authoritative outside it.
        let range = (depth + width + 24.).min(56.);
        let mut spans = [(0., 0.); 16];
        let mut count = 0;
        for peer in self.near(blocker.at, range + self.widest) {
            if peer.is_walker || peer.moving || peer.layer != me.layer || peer.id == blocker.id {
                continue;
            }
            let delta = peer.at - me.at;
            let span = |n: Vec2| peer.radius + inset + peer.disc_offset * n.dot(peer.axis).abs();
            let x = delta.dot(front);
            if x + span(front) <= near || x - span(front) >= far {
                continue;
            }
            let y = delta.dot(side);
            spans[count] = (y - span(side), y + span(side));
            count += 1;
            if count == spans.len() {
                break;
            }
        }
        let spans = &spans[..count];
        for _ in 0..spans.len() {
            let before = edges;
            for &(lo, hi) in spans {
                if lo < edges[0] && hi > edges[1] {
                    edges = [edges[0].max(hi), edges[1].min(lo)];
                }
            }
            if edges == before {
                break;
            }
        }
        let from = unit.get_position();
        let world = |delta: Vec2| from + Vec3::new(delta.x, 0., delta.y);
        let clear = |a, b| grid.ground_leg_clear(a, b, unit.ground_surfaces(), false);
        let mut best = None;
        for edge in edges {
            if edge.abs() > range {
                continue;
            }
            let a = front * near + side * edge;
            let b = front * far + side * edge;
            let next = if a.length_squared() < 1. { b } else { a };
            let cost = a.length() + b.distance(a) + goal.distance(b);
            if best.is_some_and(|(old, _)| cost >= old) {
                continue;
            }
            if clear(from, world(next)) && clear(world(a), world(b)) {
                best = Some((cost, next));
            }
        }
        best.and_then(|(_, next)| next.try_normalize())
    }
}
impl HeadingSearch<'_> {
    pub(super) fn detour_target(
        &self,
        grid: &PathfindingGrid,
        o: &Object,
        goal: &SteeringGoal,
        distance: f32,
        blocker: Body,
    ) -> Option<Vec2> {
        if goal.stalled && goal.left.is_finite() {
            return Some(goal.want * goal.left);
        }
        if distance > self.me.radius + 2.
            || grid.has_hazards()
            || o.ai_state() != AIState::Moving
            || o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
        {
            return None;
        }
        let post = o.motion.navigation.requested_destination?;
        let delta = post.xz() - self.me.at;
        let beyond = (post.xz() - blocker.at).dot(goal.want);
        if delta.length_squared() > 60. * 60.
            || beyond <= blocker.disc_offset + blocker.radius + self.me.radius
        {
            return None;
        }
        if !grid.ground_leg_clear(o.get_position(), post, o.ground_surfaces(), false) {
            return None;
        }
        Some(delta)
    }

    // A stationary actor can have forward velocity but no displacement
    // when a sweep repeatedly stops it against a corner. Give an
    // unreserved walker one clear sideways step rather than continuing
    // to accelerate into the same face. The normal physical sweep and
    // the original route remain in charge of movement.
    pub(super) fn step_past_corner(
        &self,
        crowd: &Crowd,
        grid: &PathfindingGrid,
        o: &Object,
        free: &[f32; LANES],
    ) -> Option<Course> {
        if o.motion.blocking.standstill.1 < WALKER_PROBE_TICKS
            || o.ai_state() != AIState::Moving
            || o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            || o.motion.blocking.ignored_obstacle_id.is_some()
            || grid.has_hazards()
        {
            return None;
        }
        // Leave a distant crossing to its queue even on a tick when
        // the doorway controller has no temporary lead for this walker.
        let from = o.get_position();
        if o.motion.navigation.requested_destination?.xz().distance_squared(from.xz()) > 60. * 60. {
            return None;
        }
        let span = (self.me.radius * 2. + 1.).max(7.);
        // A probe has to end. Standstill counts displacement from a fixed
        // point, so steering sideways until it resets can trap a walker in
        // a loop even after the lane ahead has opened. Resume the route
        // after the time needed to clear a shoulder.
        let probe_ticks =
            (span * generals_sim::time::LOGIC_HZ as f32 / (self.pace * 0.75)).ceil() as u16;
        if o.motion.blocking.standstill.1 % WALKER_PROBE_TICKS >= probe_ticks.min(WALKER_PROBE_TICKS / 2) {
            return None;
        }
        let hand = (o.motion.blocking.standstill.1 / WALKER_PROBE_TICKS) % 2;
        // Try a tangent first, then back away from a concave corner.
        for turn in [1.65, 2.1, 1.25] {
            for side in [hand, 1 - hand] {
                let sign = if side == 0 { -1. } else { 1. };
                let i = crowd.fan.iter().position(|lane| lane.2 == turn * sign)?;
                if free[i] < span {
                    continue;
                }
                let dir = self.directions[i];
                let heading = Vec3::new(dir.x, 0., dir.y);
                if grid.ground_leg_clear(from, from + heading * span, o.ground_surfaces(), false) {
                    return Some(Course {
                        heading,
                        speed_limit: self.pace * 0.75,
                    });
                }
            }
        }
        None
    }

    /// A short blocked lane can still win on turn cost. Before probing
    /// through predicted traffic, try the narrowest forward turn with room
    /// for the nose. Check both the current hull and its projected heading.
    fn open_shoulder(
        &self,
        grid: &PathfindingGrid,
        o: &Object,
        goal: &SteeringGoal,
        free: &[f32; LANES],
    ) -> Option<Vec3> {
        if o.ai_state() != AIState::Moving
            || o.motion.locomotor.loco_appearance != LocomotorAppearance::Treads
            || o.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            || o.motion.blocking.ignored_obstacle_id.is_some()
            || reserved_leg(o)
        {
            return None;
        }
        let from = o.get_position();
        let span = self.me.disc_offset + self.me.radius;
        let radii = Vec2::new(span, self.me.radius);
        let crush = o.motion.collision.crusher_level > 0;
        // The fan alternates sides in increasing turn order. Never send
        // a chassis backwards into the ranks behind the crossing.
        for (&dir, &room) in self.directions.iter().zip(free).skip(1) {
            if room < span || dir.dot(goal.want) <= 0. {
                continue;
            }
            let heading = Vec3::new(dir.x, 0., dir.y).normalize_or_zero();
            let end = from + heading * span;
            if grid.can_enter_heading(o, heading, span)
                && grid.ground_leg_clear(from, end, o.ground_surfaces(), crush)
                && grid.segment_risk(from, end, false) == 0
                && grid.steering_contact(from, end, heading.xz(), radii, crush).is_none()
            {
                return Some(heading);
            }
        }
        None
    }

    /// At zero speed there is no step for the contact pass to slide along
    /// an obstacle. Only an unreserved mover may attempt a short swept step.
    pub(super) fn probe_or_hold(
        &self,
        crowd: &Crowd,
        grid: &PathfindingGrid,
        o: &Object,
        goal: &SteeringGoal,
        free: &[f32; LANES],
    ) -> Course {
        let me = self.me;
        let ahead = Vec3::new(goal.want.x, 0., goal.want.y);
        if goal.stalled_walker(me) {
            return Course {
                heading: ahead,
                speed_limit: self.pace * 0.4,
            };
        }
        if goal.close_pass
            && goal.left > 2. * (me.disc_offset + me.radius)
            && o.motion.blocking.standstill.1 >= PROBE_TICKS
            && !crowd.guided(me.id)
        {
            if let Some(heading) = self.open_shoulder(grid, o, goal, free) {
                return Course {
                    heading,
                    speed_limit: self.pace * 0.2,
                };
            }
            let Some(lane) = crowd.rank_course(o, ahead) else {
                return Course::hold(me);
            };
            // Stopped hulls can each predict every exit is occupied. Try
            // the formation's passing side at a crawl if the terrain fits.
            let heading = lane.normalize_or_zero();
            let radii = Vec2::new(me.disc_offset + me.radius, me.radius);
            let end = o.get_position() + heading * radii.x;
            if grid
                .steering_contact(
                    o.get_position(),
                    end,
                    heading.xz(),
                    radii,
                    o.motion.collision.crusher_level > 0,
                )
                .is_none()
            {
                return Course {
                    heading,
                    speed_limit: self.pace * 0.2,
                };
            }
        }
        Course::hold(me)
    }
}
