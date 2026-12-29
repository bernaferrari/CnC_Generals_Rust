//! Predict first contact along a fan of headings, four at a time.
//! Preserve index order for equal costs to keep runs deterministic.
use super::*;

/// Four candidate headings at once. The last group repeats its final lane
/// for padding. Only the real headings participate in route selection.
pub(super) const GROUPS: usize = LANES.div_ceil(4);

#[derive(Clone, Copy)]
pub(super) struct Headings {
    vx: Vec4,
    vy: Vec4,
    nose_x: Vec4,
    nose_y: Vec4,
}

impl Headings {
    fn prepare(directions: &[Vec2; LANES], pace: f32, half: f32) -> [Self; GROUPS] {
        std::array::from_fn(|group| {
            let axis = |j: usize| {
                Vec4::from_array(std::array::from_fn(|i| {
                    directions[(group * 4 + i).min(LANES - 1)][j]
                }))
            };
            let (x, y) = (axis(0), axis(1));
            Self {
                vx: x * pace,
                vy: y * pace,
                nose_x: x * half,
                nose_y: y * half,
            }
        })
    }

    /// Earliest contact over both ends of both hulls. Pedestrians and
    /// circular bodies need just one disc. A separating overlap is free.
    #[inline]
    fn contact(self, to: Vec2, peer: &Body, reach: f32, half: f32) -> Vec4 {
        let vx = self.vx - peer.velocity.x;
        let vy = self.vy - peer.velocity.y;
        let speed2 = vx * vx + vy * vy;
        // Two elongated hulls would require four pairs of end discs.
        // Reject the entire group when all relative rays miss the circles
        // enclosing the hulls. Keep near tangencies for the exact test.
        if half > 0. && peer.disc_offset > 0. {
            let padding = 0.01 + 0.001 * (to.x.abs() + to.y.abs());
            let span = reach + half + peer.disc_offset + padding;
            let outside = to.length_squared() - span * span;
            if outside > 0. {
                let closing = vx * to.x + vy * to.y;
                let candidates =
                    closing.cmpgt(Vec4::ZERO) & (closing * closing).cmpge(speed2 * outside);
                if !candidates.any() {
                    return Vec4::splat(f32::INFINITY);
                }
            }
        }
        let mut first = Vec4::splat(f32::INFINITY);
        let mut disc = |px: Vec4, py: Vec4| {
            let gap = px * px + py * py - reach * reach;
            let closing = px * vx + py * vy;
            let det = closing * closing - speed2 * gap;
            let inside = gap.cmple(Vec4::ZERO);
            let hits = closing.cmpgt(Vec4::ZERO) & (inside | det.cmpgt(Vec4::ZERO));
            if !hits.any() {
                return;
            }
            let t = (closing - det.max(Vec4::ZERO).sqrt()) / speed2;
            let t = Vec4::select(inside, Vec4::ZERO, t);
            first = Vec4::select(hits & t.cmplt(first), t, first);
        };
        let mut end = |center: Vec2| {
            let (x, y) = (Vec4::splat(center.x), Vec4::splat(center.y));
            disc(x - self.nose_x, y - self.nose_y);
            if half > 0. {
                disc(x + self.nose_x, y + self.nose_y);
            }
        };
        let offset = peer.axis * peer.disc_offset;
        end(to + offset);
        if peer.disc_offset > 0. {
            end(to - offset);
        }
        first
    }
}

#[test]
fn packed_headings_match_scalar_contacts_including_overlaps_and_equal_speeds() {
    let directions = steering_fan().map(|(x, y, _)| Vec2::new(x, y));
    let mut peer = Body {
        id: ObjectId(1),
        at: Vec2::ZERO,
        axis: Vec2::new(0.8, 0.6),
        velocity: Vec2::ZERO,
        speed: 0.,
        course: Vec2::X,
        disc_offset: 0.,
        radius: 2.,
        layer: 0,
        owner: None,
        is_walker: false,
        moving: true,
        may_yield: false,
    };
    for half in [0., 3.5] {
        let groups = Headings::prepare(&directions, 20., half);
        for length in [0., 6.] {
            peer.disc_offset = length;
            for velocity in [Vec2::ZERO, Vec2::X * 20., Vec2::new(-14., 3.)] {
                peer.velocity = velocity;
                for to in [
                    Vec2::ZERO,
                    Vec2::X,
                    Vec2::new(10., 4.),
                    Vec2::new(-8., 9.),
                    Vec2::new(14., -3.),
                    Vec2::new(100., 4.),
                    Vec2::new(-90., 53.),
                ] {
                    for (i, &dir) in directions.iter().enumerate() {
                        let mut expected = f32::INFINITY;
                        for theirs in [length, -length] {
                            for mine in [half, -half] {
                                let p = to + peer.axis * theirs - dir * mine;
                                let v = dir * 20. - velocity;
                                let gap = p.length_squared() - 16.;
                                let closing = p.dot(v);
                                let det = closing * closing - v.length_squared() * gap;
                                if closing <= 0. {
                                    continue;
                                }
                                if gap <= 0. {
                                    expected = 0.;
                                } else if det > 0. {
                                    expected =
                                        expected.min((closing - det.sqrt()) / v.length_squared());
                                }
                            }
                        }
                        let hit = groups[i / 4].contact(to, &peer, 4., half)[i % 4];
                        assert_eq!(
                            hit, expected,
                            "lane {i}, offset {to:?}, velocity {velocity:?}"
                        );
                    }
                }
            }
        }
    }
}

// The two discs used to predict moving traffic leave the corners of
// parked armor exposed. Clip infantry headings against the actual box
// before a soldier walks into that blind spot and the sweep stops him.
// The ray starts at the origin in the vehicle's local coordinate system.
fn parked_contact(center: Vec2, half: Vec2, velocity: Vec2) -> f32 {
    let mut enter = f32::NEG_INFINITY;
    let mut exit = f32::INFINITY;
    for i in 0..2 {
        let v = velocity[i];
        if v.abs() < 1e-5 {
            if center[i].abs() >= half[i] {
                return f32::INFINITY;
            }
            continue;
        }
        let mid = center[i] / v;
        let span = half[i] / v.abs();
        enter = enter.max(mid - span);
        exit = exit.min(mid + span);
    }
    if exit <= enter.max(0.) {
        return f32::INFINITY;
    }
    if enter < 0. {
        // Already inside the comfort margin. Allow an outward or
        // tangential step along the nearest face.
        let depth = half - center.abs();
        let axis = usize::from(depth.y < depth.x);
        return if velocity[axis] * center[axis] > 0. {
            0.
        } else {
            f32::INFINITY
        };
    }
    enter
}

#[test]
fn infantry_steer_clear_of_corners_but_can_leave_the_margin() {
    let half = Vec2::new(15., 9.);
    let tank = Vec2::new(25., 8.);
    assert_eq!(parked_contact(tank, half, Vec2::X * 5.), 2.);
    assert!(parked_contact(tank, half, -Vec2::X).is_infinite());
    assert!(parked_contact(Vec2::new(25., 10.), half, Vec2::X).is_infinite());
    let edge = Vec2::new(14., 0.);
    assert_eq!(parked_contact(edge, half, Vec2::X), 0.);
    assert!(parked_contact(edge, half, Vec2::Y).is_infinite());
    assert!(parked_contact(edge, half, -Vec2::X).is_infinite());
}

/// In the travel time t the reachable disc expands by pace*t. For a
/// slower peer containment is monotone, so only the endpoint matters.
/// For a faster peer the minimum of the squared gap is a quadratic.
#[inline]
fn can_intercept(
    to: Vec2,
    velocity: Vec2,
    speed: f32,
    pace: f32,
    travel: f32,
    radius: f32,
) -> bool {
    let horizon = travel / pace;
    // The margin admits numerical ties at tangency. The exact lane
    // comparisons below still decide the outcome at those boundaries.
    let radius = radius + 0.01;
    let t = if speed <= pace {
        horizon
    } else {
        let slope = radius * pace - to.dot(velocity);
        (slope / (speed * speed - pace * pace)).clamp(0., horizon)
    };
    let reach = radius + t * pace;
    (to + velocity * t).length_squared() <= reach * reach
}

#[test]
fn intercept_filter_retains_hits_at_both_ends_and_mid_crossing() {
    let check = |to: Vec2, v: Vec2| can_intercept(to, v, v.length(), 10., 20., 2.);
    assert!(check(Vec2::X, Vec2::X * 24.));
    assert!(check(Vec2::X * 22., Vec2::ZERO));
    assert!(check(Vec2::new(20., 10.), Vec2::X * -20.));
    assert!(!check(Vec2::X * 3., Vec2::X * 10.));
    for v in [
        Vec2::ZERO,
        Vec2::X * 10.,
        Vec2::new(12., -3.),
        Vec2::new(-35., 50.),
    ] {
        for step in 0..=20 {
            let t = step as f32 * 0.1;
            for (x, z, _) in steering_fan() {
                let contact = Vec2::new(x, z) * (10. * t + 2.) - v * t;
                assert!(check(contact, v), "lost {contact:?} with {v:?} at {t}");
            }
        }
    }
}

impl<'a> HeadingSearch<'a> {
    pub(super) fn new(crowd: &Crowd, me: &'a Body, want: Vec2, pace: f32, look: f32) -> Self {
        let right = want.perp();
        let directions = crowd.fan.map(|(cos, sin, _)| want * cos + right * sin);
        Self {
            me,
            pace,
            look,
            directions,
            headings: Headings::prepare(&directions, pace, me.disc_offset),
            free: [Vec4::splat(look); GROUPS],
            crossing: 0,
            in_column: false,
            parked_ahead: None,
            candidates: Vec::new(),
        }
    }

    pub(super) fn observe(
        &mut self,
        peer: &Body,
        to: Vec2,
        reach: f32,
        patience: f32,
        passage_goal: Option<Vec2>,
    ) {
        let (me, pace, look) = (self.me, self.pace, self.look);
        let soft = me.has_friendly_walker(peer);
        let crosses = soft && peer.moving && !peer.may_yield;
        // Reject contacts beyond the prediction horizon before sweeping all
        // fifteen headings. Include both hull ends and the peer's full travel.
        // Idle peers can receive a step-aside request out to the full look.
        let travel = if peer.may_yield {
            look.max(patience)
        } else {
            patience
        };
        // Parking uses an expanded box, including its corners. Through
        // traffic uses two round ends and a final exact hull sweep.
        let parking = me.is_walker
            && !peer.is_walker
            && !peer.moving
            && !passage_goal.is_some_and(|goal| goal.distance_squared(peer.at) > 90. * 90.);
        let radius = if parking {
            Vec2::new(peer.disc_offset + reach, reach).length()
        } else {
            me.disc_offset + peer.disc_offset + reach
        };
        if !can_intercept(to, peer.velocity, peer.speed, pace, travel, radius) {
            return;
        }
        let local = |v: Vec2| Vec2::new(v.dot(peer.axis), v.dot(peer.axis.perp()));
        for (group, &heading) in self.headings.iter().enumerate() {
            let first = if parking {
                let center = local(to);
                let half = Vec2::new(peer.disc_offset + reach, reach);
                Vec4::from_array(std::array::from_fn(|i| {
                    let v = Vec2::new(heading.vx[i], heading.vy[i]) - peer.velocity;
                    parked_contact(center, half, local(v))
                }))
            } else {
                heading.contact(to, peer, reach, me.disc_offset)
            };
            let contact = first * pace;
            if parking
                && group == 0
                && contact.x < look
                && self.parked_ahead.is_none_or(|(old, _)| contact.x < old)
            {
                self.parked_ahead = Some((contact.x, *peer));
            }
            if crosses {
                self.crossing |= contact.cmplt(Vec4::splat(patience)).bitmask() << (group * 4);
                continue;
            }
            let way = if soft {
                contact.max(Vec4::splat(0.2 * pace))
            } else {
                contact
            };
            let closer = way.cmplt(Vec4::splat(patience)) & way.cmplt(self.free[group]);
            self.free[group] = Vec4::select(closer, way, self.free[group]);
            if group == 0
                && way.x < look
                && peer.may_yield
                && peer.owner == me.owner
                && peer.owner.is_some()
            {
                self.candidates.push(YieldCandidate {
                    distance: way.x,
                    id: peer.id,
                    is_walker: peer.is_walker,
                });
            }
        }
    }

    pub(super) fn distances(&self) -> [f32; LANES] {
        std::array::from_fn(|i| self.free[i / 4][i % 4])
    }

    pub(super) fn choose(
        &self,
        crowd: &Crowd,
        grid: &crate::game_logic::PathfindingGrid,
        o: &Object,
        free: &[f32; LANES],
        fed_up: bool,
    ) -> usize {
        let (me, look, directions) = (self.me, self.look, &self.directions);
        // A wedged hull may scrape its corners. Weighing them again each tick
        // only has him turn to and fro on the spot.
        let turning_room = !me.is_walker && o.needs_turning_room() && !o.wedged();
        // A detour leaves at least half the look distance times the chord
        // between headings. Its turn savings are capped below that bound.
        // A stalled chassis must still test its current yaw.
        if !turning_room && free[0] == look {
            return 0;
        }
        let velocity = o.physical_velocity().xz();
        let forward = if velocity.length_squared() > 9. {
            velocity.normalize_or_zero()
        } else {
            me.axis
        };
        // In a column, changing sides forces the following rank to react
        // too. Price the chord of a turn at cruising speed, allowing for a
        // turn back toward the goal. Use facing so a sideways shove won't
        // reverse a passing decision. Keep the lighter momentum preference
        // for doorway guidance and recovery, where a sharp turn may be vital.
        let turn_radius = if !fed_up && !turning_room && self.in_column && !crowd.guided(me.id) {
            let rate = o.march_turn_rate(generals_sim::world_rules::MotionRules::Enhanced);
            (1.5 * self.pace / rate.max(0.01)).min(look * 0.35)
        } else {
            0.
        };
        let far = |i: usize| {
            let (cos, _, turn) = crowd.fan[i];
            let f = free[i];
            // Break otherwise equal choices toward the same passing side.
            let bias = if turn < 0. { 0.02 } else { 0. };
            let turn_cost = if turn_radius > 0. {
                turn_radius * me.axis.distance(directions[i]) + bias * look
            } else {
                let swing = 1. - directions[i].dot(forward);
                look * (0.07 * swing + bias)
            };
            (look * look + f * f - 2. * look * f * cos).max(0.).sqrt()
                + if fed_up { 0.7 * (look - f).max(0.) } else { 0. }
                + turn_cost
        };
        let costs: [f32; LANES] = std::array::from_fn(far);
        let from = o.get_position();
        // Whoever is wedged is glad of a hull's length to turn in.
        let (tries, most) = if fed_up {
            (LANES, 2. * (me.disc_offset + me.radius))
        } else {
            (6, look * 0.6)
        };
        // Near a corner the projected route may fit once the chassis
        // has turned, while the current nose catches on the very first
        // step. Only widen the search after a third of a second without
        // progress. A builder or factory exit keeps its dedicated route.
        let tries = if turning_room { LANES } else { tries };
        let clear = |i: usize| {
            if i == 0 && !turning_room {
                return true;
            }
            let dir = directions[i];
            let run = free[i].min(most).max(me.disc_offset + me.radius);
            let heading = Vec3::new(dir.x, 0., dir.y);
            if turning_room && !grid.can_enter_heading(o, heading, run) {
                return false;
            }
            let to = from + heading * run;
            let crush = o.motion.collision.crusher_level > 0;
            grid.ground_leg_clear(from, to, o.ground_surfaces(), crush)
                && (me.is_walker
                    || grid
                        .steering_contact(
                            from,
                            to,
                            dir,
                            Vec2::new(me.disc_offset + me.radius, me.radius),
                            crush,
                        )
                        .is_none())
        };
        // Open ground usually accepts the first choice. Only rank the
        // alternatives when terrain vetoes it. Keep index order for ties.
        let compare = |&a: &usize, &b: &usize| costs[a].total_cmp(&costs[b]).then(a.cmp(&b));
        let best = (0..LANES).min_by(compare).unwrap_or(0);
        if clear(best) {
            return best;
        }
        let mut ranked: [usize; LANES] = std::array::from_fn(|i| i);
        ranked.sort_unstable_by(compare);
        ranked
            .into_iter()
            .take(tries)
            .skip(1)
            .find(|&i| clear(i))
            .unwrap_or(0)
    }
}

#[test]
fn clear_forward_lane_matches_full_search_even_when_reversing() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("OpenLaneTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let mut driver = Object::new(template, ObjectId(1), Team::USA);
    driver.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
    driver.set_position(Vec3::new(200., 0., 200.));
    let me = Body::from_object(&world, &driver).unwrap();
    let crowd = Crowd {
        fan: steering_fan(),
        ..Crowd::default()
    };
    for look in [2., 14., 45., 120.] {
        let search = HeadingSearch::new(&crowd, &me, Vec2::new(0.6, 0.8), 30., look);
        // Give every competing lane its geometric minimum remaining distance.
        let nearest = crowd.fan.map(|(cos, _, _)| look * cos.max(0.));
        for dir in search.directions {
            driver.set_physical_velocity(Vec3::new(-dir.x, 0., -dir.y) * 20.);
            for free in [nearest, [look; LANES]] {
                for tight in [false, true] {
                    driver.motion.blocking.standstill.1 = 0;
                    let chosen = search.choose(&crowd, &grid, &driver, &free, tight);
                    // Force full scoring and a chassis sweep on the same open grid.
                    driver.motion.blocking.standstill.1 = 10;
                    assert!(driver.needs_turning_room());
                    let full = search.choose(&crowd, &grid, &driver, &free, tight);
                    assert_eq!(full, 0);
                    assert_eq!(chosen, full);
                }
            }
        }
        driver.motion.blocking.standstill.1 = 0;
        let mut blocked = [look; LANES];
        blocked[0] = 0.;
        assert_ne!(search.choose(&crowd, &grid, &driver, &blocked, false), 0);
    }
}

#[test]
fn a_committed_passing_side_survives_a_tie_but_yields_to_a_blockage() {
    let world = GameLogic::new();
    let grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("CrossingWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let mut walker = Object::new(template, ObjectId(1), Team::USA);
    walker.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    walker.set_position(Vec3::new(200., 0., 200.));
    walker.movement.turn_rate = std::f32::consts::TAU;
    walker.movement.max_speed = 30.;
    walker.set_orientation(FAN[1]);
    // A nudge toward the opposite shoulder does not change the facing.
    walker.set_physical_velocity(Vec3::Z * 8.);
    let me = Body::from_object(&world, &walker).unwrap();
    let crowd = Crowd {
        fan: steering_fan(),
        ..Crowd::default()
    };
    let mut search = HeadingSearch::new(&crowd, &me, Vec2::X, 30., 45.);
    search.in_column = true;
    let pick = |free| search.choose(&crowd, &grid, &walker, &free, false);
    let mut free = [0.; LANES];
    // Two open shoulders with the direct heading blocked.
    free[1] = search.look;
    free[2] = search.look;
    let lane = pick(free);
    assert!(search.directions[lane].dot(me.axis) > 0.999);
    // A real loss of clearance overrides that preference immediately.
    free[lane] = 0.;
    assert!(search.directions[pick(free)].y > 0.);
    free[0] = search.look;
    assert_eq!(pick(free), 0);
}
