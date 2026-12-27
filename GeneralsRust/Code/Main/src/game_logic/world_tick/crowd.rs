//! How ground units share the ground. Once per tick everybody's place and
//! speed is written down; every mover then looks a second or two ahead along
//! a fan of directions, takes the one that brings him closest to where he
//! wants to be, and goes no faster than the free way in front allows.
//!
//! Three manners settle the rest. Whoever reaches a crossing first goes first.
//! Men get out of the way of hulls. Friends who merely stand about step aside
//! when somebody wants through, and return to their place afterwards.
//!
//! Enhanced rules only. The notes live for one tick; the errands of those
//! stepping aside are passing state saved with the formation orders.
mod bins;
#[cfg(test)]
mod crossing_tests;

use super::super::*;
use super::contact_policy::{GroundRole, collidable, walker_radius, wreck_response};
use crate::game_logic::elbow_room::reserved_leg;
use game_engine::common::fast_hash::FxHashMap;
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3Swizzles, Vec4};
use std::collections::BTreeMap;

const CELL: f32 = 40.;
const MIN_STEERING_SPEED: f32 = 4.;
/// A driver slow enough to be blocked can give up its extra prediction
/// margin after five ticks. Never shrink the hull used by the contact sweep.
const TIGHT_TURN_TICKS: u16 = PROBE_TICKS / 2;
/// After a third of a second with no useful displacement, an unreserved vehicle
/// can make a short swept step to let the contact pass find a slide.
const PROBE_TICKS: u16 = generals_sim::time::LOGIC_HZ as u16 / 3;
/// Give normal steering and the first route retry time to clear a bend.
const WALKER_PROBE_TICKS: u16 = 2 * generals_sim::time::LOGIC_HZ as u16;
/// Directions tried, to either side of the wanted one.
const FAN: [f32; 8] = [0., 0.18, 0.38, 0.62, 0.92, 1.25, 1.65, 2.1];

const LANES: usize = 2 * FAN.len() - 1;

/// Portable trig is identical for every mover, regardless of heading. Build
/// the fan once per survey, then rotate it just once per traveller.
fn steering_fan() -> [(f32, f32, f32); LANES] {
    std::array::from_fn(|i| {
        let turn = FAN[i.div_ceil(2)] * if i % 2 == 1 { 1. } else { -1. };
        (turn.p_cos(), turn.p_sin(), turn)
    })
}

/// A unit as its neighbours see it: two discs along the hull, one for a man.
#[derive(Clone, Copy)]
pub(super) struct Body {
    pub(super) id: ObjectId,
    pub(super) at: Vec2,
    pub(super) axis: Vec2,
    pub(super) going: Vec2,
    speed: f32,
    course: Vec2,
    pub(super) half: f32,
    pub(super) radius: f32,
    pub(super) layer: u8,
    pub(super) owner: Option<u32>,
    pub(super) man: bool,
    pub(super) moving: bool,
    /// Stands idle and may be asked to step aside.
    pub(super) obliging: bool,
}

#[derive(Default)]
pub(super) struct Crowd {
    fan: [(f32, f32, f32); LANES],
    pub(super) bodies: Vec<Body>,
    cells: bins::Bins,
    pub(super) places: FxHashMap<ObjectId, u32>,
    widest: f32,
    // One moment per small infantry bin. Work per pedestrian stays
    // bounded even when several rows are entering the same doorway.
    foot: FxHashMap<(i32, i32, u8), FootBin>,
    mixed: game_engine::common::fast_hash::FxHashSet<(i32, i32)>,
    /// Who was asked to make way, by whom, and which way he is going.
    asked: BTreeMap<ObjectId, (ObjectId, Vec2)>,
    /// As good as there: a hull does not turn on the spot for the last steps.
    content: Vec<ObjectId>,
    /// Whoever drives in file into one, and how much closer he may come now.
    pub(super) queue: FxHashMap<ObjectId, f32>,
    /// Whoever has to wait at a one-lane gap, and where.
    pub(super) bays: FxHashMap<ObjectId, Vec2>,
    /// Where to line up before driving into one.
    pub(super) leads: FxHashMap<ObjectId, Vec2>,
    /// By body: what everybody made of it before the first one moved.
    plans: Vec<Option<Early>>,
}

#[derive(Debug)]
pub(super) struct Course { pub(super) heading: Vec3, pub(super) speed_limit: f32 }

fn cell(p: Vec2) -> (i32, i32) { let c = (p / CELL).floor(); (c.x as i32, c.y as i32) }

/// Four candidate headings at once. The last group repeats its final lane
/// for padding. Only the real headings participate in route selection.
const GROUPS: usize = LANES.div_ceil(4);

#[derive(Clone, Copy)]
struct Headings {
    vx: Vec4,
    vy: Vec4,
    nose_x: Vec4,
    nose_y: Vec4,
}

impl Headings {
    fn prepare(directions: &[Vec2; LANES], pace: f32, half: f32) -> [Self; GROUPS] {
        std::array::from_fn(|group| {
            let axis = |j: usize| Vec4::from_array(std::array::from_fn(|i| {
                directions[(group * 4 + i).min(LANES - 1)][j]
            }));
            let (x, y) = (axis(0), axis(1));
            Self { vx: x * pace, vy: y * pace, nose_x: x * half, nose_y: y * half }
        })
    }

    /// Earliest contact over both ends of both hulls. Pedestrians and
    /// circular bodies need just one disc. A separating overlap is free.
    #[inline]
    fn contact(self, to: Vec2, peer: &Body, reach: f32, half: f32) -> Vec4 {
        let vx = self.vx - peer.going.x;
        let vy = self.vy - peer.going.y;
        let speed2 = vx * vx + vy * vy;
        // Two elongated hulls would require four pairs of end discs.
        // Reject the entire group when all relative rays miss the circles
        // enclosing the hulls. Keep near tangencies for the exact test.
        if half > 0. && peer.half > 0. {
            let padding = 0.01 + 0.001 * (to.x.abs() + to.y.abs());
            let span = reach + half + peer.half + padding;
            let outside = to.length_squared() - span * span;
            if outside > 0. {
                let closing = vx * to.x + vy * to.y;
                let candidates = closing.cmpgt(Vec4::ZERO) & (closing * closing).cmpge(speed2 * outside);
                if !candidates.any() { return Vec4::splat(f32::INFINITY); }
            }
        }
        let mut first = Vec4::splat(f32::INFINITY);
        let mut disc = |px: Vec4, py: Vec4| {
            let gap = px * px + py * py - reach * reach;
            let closing = px * vx + py * vy;
            let det = closing * closing - speed2 * gap;
            let inside = gap.cmple(Vec4::ZERO);
            let hits = closing.cmpgt(Vec4::ZERO) & (inside | det.cmpgt(Vec4::ZERO));
            if !hits.any() { return; }
            let t = (closing - det.max(Vec4::ZERO).sqrt()) / speed2;
            let t = Vec4::select(inside, Vec4::ZERO, t);
            first = Vec4::select(hits & t.cmplt(first), t, first);
        };
        let mut end = |center: Vec2| {
            let (x, y) = (Vec4::splat(center.x), Vec4::splat(center.y));
            disc(x - self.nose_x, y - self.nose_y);
            if half > 0. { disc(x + self.nose_x, y + self.nose_y); }
        };
        let offset = peer.axis * peer.half;
        end(to + offset);
        if peer.half > 0. { end(to - offset); }
        first
    }
}

#[test]
fn packed_headings_match_scalar_contacts_including_overlaps_and_equal_speeds() {
    let directions = steering_fan().map(|(x, y, _)| Vec2::new(x, y));
    let mut peer = Body {
        id: ObjectId(1), at: Vec2::ZERO, axis: Vec2::new(0.8, 0.6),
        going: Vec2::ZERO, speed: 0., course: Vec2::X, half: 0., radius: 2., layer: 0,
        owner: None, man: false, moving: true, obliging: false,
    };
    for half in [0., 3.5] {
        let groups = Headings::prepare(&directions, 20., half);
        for length in [0., 6.] {
            peer.half = length;
            for velocity in [Vec2::ZERO, Vec2::X * 20., Vec2::new(-14., 3.)] {
                peer.going = velocity;
                for to in [Vec2::ZERO, Vec2::X, Vec2::new(10., 4.), Vec2::new(-8., 9.), Vec2::new(14., -3.), Vec2::new(100., 4.), Vec2::new(-90., 53.)] {
                    for (i, &dir) in directions.iter().enumerate() {
                        let mut expected = f32::INFINITY;
                        for theirs in [length, -length] {
                            for mine in [half, -half] {
                                let p = to + peer.axis * theirs - dir * mine;
                                let v = dir * 20. - velocity;
                                let gap = p.length_squared() - 16.;
                                let closing = p.dot(v);
                                let det = closing * closing - v.length_squared() * gap;
                                if closing <= 0. { continue; }
                                if gap <= 0. { expected = 0.; }
                                else if det > 0. {
                                    expected = expected.min((closing - det.sqrt()) / v.length_squared());
                                }
                            }
                        }
                        let hit = groups[i / 4].contact(to, &peer, 4., half)[i % 4];
                        assert_eq!(hit, expected, "lane {i}, offset {to:?}, velocity {velocity:?}");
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
            if center[i].abs() >= half[i] { return f32::INFINITY; }
            continue;
        }
        let mid = center[i] / v;
        let span = half[i] / v.abs();
        enter = enter.max(mid - span);
        exit = exit.min(mid + span);
    }
    if exit <= enter.max(0.) { return f32::INFINITY; }
    if enter < 0. {
        // Already inside the comfort margin. Allow an outward or
        // tangential step along the nearest face.
        let depth = half - center.abs();
        let axis = usize::from(depth.y < depth.x);
        return if velocity[axis] * center[axis] > 0. { 0. } else { f32::INFINITY };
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

#[derive(Default)]
struct FootBin {
    center: Vec2,
    velocity: Vec2,
    count: u32,
}

fn foot_cell(p: Vec2) -> (i32, i32) {
    let grid = (p / 10.).floor();
    (grid.x as i32, grid.y as i32)
}

impl Crowd {
    pub(super) fn survey(world: &GameLogic) -> Self {
        let mut crowd = Self { fan: steering_fan(), ..Self::default() };
        for (_, o) in world.objects.registered() {
            // A prize on the ground is walked around like a wreck.
            let prize = world.air_drops.lies_there(o.id);
            let wreck = prize || o.is_kind_of(KindOf::Hulk);
            let Some(role) = GroundRole::of(o).or(wreck.then_some(GroundRole::Vehicle)) else { continue };
            if !prize && !collidable(o, world.frame) || o.status.destroyed || (!wreck && !o.is_alive()) { continue; }
            let man = role == GroundRole::Walker;
            let shape = o.geometry_info();
            let radius = if man { walker_radius(o) } else { shape.minor_radius.min(shape.major_radius).max(2.) };
            let radius = if prize { crate::game_logic::air_drops::PRIZE_ROOM } else { radius };
            let half = if man || prize { 0. } else { (shape.major_radius.max(shape.minor_radius) - radius).max(0.) };
            let going = o.physical_velocity().xz();
            let sent = matches!(o.ai_state(), AIState::Moving | AIState::AttackMoving)
                || crate::game_logic::elbow_room::hauling(o)
                || (o.movement_yield.is_moving_away() && o.movement.target_position.is_some());
            let index = crowd.bodies.len() as u32;
            let speed = going.length();
            let axis = o.unit_direction_vector_2d();
            let body = Body {
                id: o.id, at: o.get_position().xz(), axis, going, half, radius, speed,
                course: if speed > 1. { going / speed } else { axis },
                layer: o.pathfind_layer, owner: o.owner_player_id, man,
                moving: !wreck && (sent || going.length_squared() > 4.),
                obliging: !wreck && !sent && o.ai_state() == AIState::Idle && o.can_move() && !o.is_disabled() && !o.status.using_ability,
            };
            crowd.widest = crowd.widest.max(half + radius);
            crowd.places.insert(o.id, index);
            crowd.bodies.push(body);
        }
        crowd.cells = bins::Bins::build(&crowd.bodies);
        if crowd.bodies.len() >= generals_sim::object::group_movement::MASS_ORDER {
            for b in &crowd.bodies {
                if b.man {
                    let (x,z) = foot_cell(b.at);
                    let bin = crowd.foot.entry((x,z,b.layer)).or_default();
                    bin.center += b.at;
                    bin.velocity += b.going;
                    bin.count += 1;
                } else {
                    // A vehicle can affect men in adjacent bins too.
                    let reach = b.radius + b.half + 18.;
                    if !reach.is_finite() || reach > 3. * CELL {
                        // Unusual geometry keeps exact steering for the pass.
                        crowd.foot.clear();
                        break;
                    }
                    let (x0,z0) = cell(b.at - reach);
                    let (x1,z1) = cell(b.at + reach);
                    for z in z0..=z1 {
                        for x in x0..=x1 { crowd.mixed.insert((x,z)); }
                    }
                }
            }
        }
        crowd
    }

    fn foot_course(&self, me: &Body, forward: Vec2) -> Option<Vec2> {
        if self.foot.is_empty() || self.mixed.contains(&cell(me.at)) { return None; }
        let (x,z) = foot_cell(me.at);
        let mut pressure = Vec2::ZERO;
        let mut opposing = 0_f32;
        let side = forward.perp();
        for j in z.saturating_sub(1)..=z.saturating_add(1) {
            for i in x.saturating_sub(1)..=x.saturating_add(1) {
                let Some(bin) = self.foot.get(&(i,j,me.layer)) else { continue };
                let own = i == x && j == z;
                let n = (bin.count - u32::from(own)) as f32;
                if n == 0. { continue; }
                let offset = (bin.center - me.at * bin.count as f32) / n;
                let d2 = offset.length_squared();
                if d2 >= 144. { continue; }
                let weight = (1. - d2 / 144.) * n.min(4.);
                pressure -= offset * weight;
                if offset.dot(forward) > 0.
                    && (bin.velocity - if own { me.going } else { Vec2::ZERO }).dot(forward) < -n * 2.
                {
                    opposing = opposing.max(weight);
                }
            }
        }
        // Opposing streams both step to their own left. Keep a continuous
        // forward component so a column cannot be pinned by its rear ranks.
        let drift = (pressure.dot(side) * 0.024 + opposing * 0.17).clamp(-0.58, 0.58);
        let pace = (1. + pressure.dot(forward) * 0.014).clamp(0.65, 1.);
        Some((forward * pace + side * drift).clamp_length_max(1.))
    }

    pub(super) fn near(&self, at: Vec2, reach: f32) -> impl Iterator<Item = &Body> {
        let (lo, hi) = (cell(at - reach), cell(at + reach));
        self.cells.nearby(lo, hi, 0).map(|i| &self.bodies[i])
    }

    pub(super) fn rank_near(&self, me: &Body, reach: f32) -> impl Iterator<Item = &Body> {
        let (lo, hi) = (cell(me.at - reach), cell(me.at + reach));
        self.cells.nearby(lo, hi, me.id.0 as usize).map(|i| &self.bodies[i])
    }

    /// The steering radius stays local even at high speed. Neighbours
    /// pushing in the same direction only need elbow room. Crossing streams
    /// choose a consistent passing side before their noses meet.
    pub(super) fn rank_course(&self, o: &Object, direction: Vec3) -> Option<Vec3> {
        let me = self.bodies.get(*self.places.get(&o.id)? as usize)?;
        if self.queue.contains_key(&o.id) || self.bays.contains_key(&o.id) || self.leads.contains_key(&o.id) {
            return None;
        }
        let forward = direction.xz();
        if me.man && let Some(v) = self.foot_course(me, forward) {
            return Some(Vec3::new(v.x, 0., v.y));
        }
        let side = forward.perp();
        let mut push = Vec2::ZERO;
        let mut bend = 0_f32;
        let mut throttle = 1_f32;
        // Fast columns need to pick a passing side before meeting nose
        // to nose. Keep the shorter lookahead for parallel traffic.
        let reach = me.radius + me.half + self.widest + if me.man { 12. } else { 48. };
        for b in self.rank_near(me, reach) {
            if b.id == me.id || b.layer != me.layer || (!me.man && b.man) { continue; }
            let offset = b.at - me.at;
            let dist2 = offset.length_squared();
            if dist2 >= reach * reach || dist2 < 1.0e-6 { continue; }
            let gap = dist2.sqrt();
            let normal = offset / gap;
            let ahead = offset.dot(forward);
            let room = me.radius + b.radius + me.half * normal.dot(me.axis).abs()
                + b.half * normal.dot(b.axis).abs() + if me.man { 1. } else { 4. };
            if gap < room {
                push -= normal * ((room - gap) / room);
            }
            let along = b.going.dot(forward);
            let opposing = along < -2.;
            let horizon = if opposing && !me.man { 48. } else { 24. };
            if ahead < 0. || ahead > room + horizon { continue; }
            let lateral = offset.dot(side);
            let across = me.radius + b.radius + b.half * b.axis.dot(side).abs() + 2.;
            if lateral.abs() > across { continue; }
            if !me.man && b.moving && lateral.abs() < across * 0.82 && ahead < room + 12. {
                let closing = ((room + 12. - ahead) / 14.).clamp(0., 1.);
                let leader = (along / o.effective_max_speed().max(1.)).clamp(0.35, 1.);
                throttle = throttle.min(1. - closing * (1. - leader));
            }
            if !opposing && b.moving && along > 0.6 * me.going.length() { continue; }
            let weight = (1. - lateral.abs() / across) * (1. - ahead / (room + horizon));
            let turn = if (opposing && lateral < across * 0.4) || lateral <= 0. { weight } else { -weight };
            if turn.abs() > bend.abs() { bend = turn; }
        }
        // A pressure gradient should separate lanes, never reverse the
        // whole rank just because another column is thicker.
        let offset = (push * 2.4).clamp_length_max(0.85);
        // In a packed crossing, summing all the braking suggestions
        // can erase the entire stride before the contact pass even runs.
        // Use the most restrictive leader for speed and reserve the
        // pressure field primarily for choosing a lane.
        let advance = (throttle + 0.45 * offset.dot(forward)).max(0.55);
        let drift = (1.45 * bend + offset.dot(side)).clamp(-0.88, 0.88);
        let velocity = (forward * advance + side * drift).clamp_length_max(1.);
        Some(Vec3::new(velocity.x, 0., velocity.y))
    }

    /// Brake only the closing component of the actual step, after acceleration
    /// and corner smoothing. Each moving partner can spend half the gap. Use
    /// the inscribed discs here, leaving corners to the oriented contact pass.
    pub(super) fn rank_stride(&self, o: &Object, velocity: Vec3, dt: f32) -> Vec3 {
        let Some(me) = self.places.get(&o.id).map(|&i| &self.bodies[i as usize]) else {
            return velocity;
        };
        let step = velocity.xz() * dt;
        if (me.man && !self.foot.is_empty() && !self.mixed.contains(&cell(me.at)))
            || me.owner.is_none() || step.length_squared() < 1e-8 { return velocity; }
        let stride = step.length();
        let reach = me.radius + self.widest + 2. * stride;
        let mut closing = 0.;
        let mut axis = Vec2::ZERO;
        let mut neighbours = 0;
        for b in self.rank_near(me, reach) {
            if b.layer != me.layer || me.owner != b.owner || (me.man && b.man) || b.id == me.id { continue; }
            let to = b.at - me.at;
            let core = me.radius + b.radius;
            let square = to.length_squared();
            if square > (core + 2. * stride + 4.).powi(2) || square < 1e-6 { continue; }
            neighbours += 1;
            if to.dot(step) <= 0. { continue; }
            let d = square.sqrt();
            let free = (d - core).max(0.) * if b.moving { 0.5 } else { 1. };
            let normal = to / d;
            let excess = step.dot(normal) - free;
            if excess > closing {
                closing = excess;
                axis = normal;
            }
        }
        if closing <= 0. { return velocity; }
        // Resolve one limiting contact. Projecting against every vehicle
        // in turn locks the crossing and traps the entire column behind it.
        // In a pack, share the correction with the passive separation pass.
        let crowded = neighbours > 1;
        let brake = if crowded { 0.24 } else { 1. };
        let mut slide = step - axis * (closing * brake);
        // Square-on, either driver chooses the same hand relative to its
        // own heading. Preserve lateral momentum once the pass has begun.
        let side = axis.perp();
        let across = step.dot(side);
        if across.abs() < 0.15 * stride && closing > 0.45 * stride {
            let turn = if across < -0.04 * stride { -1. } else { 1. };
            slide += side * (turn * closing * if crowded { 0.24 } else { 0.6 });
        }
        Vec3::new(slide.x, 0., slide.y) / dt
    }

    /// Standing vehicles and men here, but for one.
    /// Near a parking space a greedy search can prefer the blocked direct
    /// route forever. Try both shoulders of the column as two-corner paths.
    /// The nearest face defines the axes even when the goal is off to a side.
    /// Recompute from this tick's stationary hulls. No temporary order, save
    /// state or destination reservation can outlive a departing vehicle.
    fn around_parked(&self, me: &Body, blocker: Body, goal: Vec2,
        grid: &crate::game_logic::PathfindingGrid, unit: &Object) -> Option<Vec2> {
        let relative = blocker.at - me.at;
        let major = relative.dot(blocker.axis);
        let minor = relative.dot(blocker.axis.perp());
        let (front, depth, width) = if major.abs() - blocker.half >= minor.abs() {
            (blocker.axis * major.signum(), blocker.half + blocker.radius, blocker.radius)
        } else {
            (blocker.axis.perp() * minor.signum(), blocker.radius, blocker.half + blocker.radius)
        };
        let side = front.perp();
        let face = relative.dot(front) - depth;
        if face < me.radius - 0.1 || goal.dot(front) <= face { return None; }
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
            if peer.man || peer.moving || peer.layer != me.layer || peer.id == blocker.id { continue; }
            let delta = peer.at - me.at;
            let span = |n: Vec2| peer.radius + inset + peer.half * n.dot(peer.axis).abs();
            let x = delta.dot(front);
            if x + span(front) <= near || x - span(front) >= far { continue; }
            let y = delta.dot(side);
            spans[count] = (y - span(side), y + span(side));
            count += 1;
            if count == spans.len() { break; }
        }
        let spans = &spans[..count];
        for _ in 0..spans.len() {
            let before = edges;
            for &(lo, hi) in spans {
                if lo < edges[0] && hi > edges[1] {
                    edges = [edges[0].max(hi), edges[1].min(lo)];
                }
            }
            if edges == before { break; }
        }
        let from = unit.get_position();
        let world = |delta: Vec2| from + Vec3::new(delta.x, 0., delta.y);
        let clear = |a, b| grid.ground_leg_clear(a, b, unit.ground_surfaces(), false);
        let mut best = None;
        for edge in edges {
            if edge.abs() > range { continue; }
            let a = front * near + side * edge;
            let b = front * far + side * edge;
            let next = if a.length_squared() < 1. { b } else { a };
            let cost = a.length() + b.distance(a) + goal.distance(b);
            if best.is_some_and(|(old, _)| cost >= old) { continue; }
            if clear(from, world(next)) && clear(world(a), world(b)) {
                best = Some((cost, next));
            }
        }
        best.and_then(|(_, next)| next.try_normalize())
    }

    fn standing(&self, at: Vec2, me: &Body) -> bool {
        self.near(at, me.radius + self.widest).any(|b| b.layer == me.layer && b.id != me.id && !b.moving && !b.man
            && [b.half, -b.half].iter().any(|h| (b.at + b.axis * *h).distance(at) < b.radius + me.radius))
    }
}

/// What one mover makes of the crowd around him.
#[derive(Default)]
struct Plan { course: Option<Course>, content: bool, asked: Vec<(ObjectId, Vec2)> }

/// A plan made before the first of them moved, and what it was made for.
struct Early { want: Vec3, left: f32, plan: Plan }

impl Early {
    /// The goal shifts a hair every tick. A new order or a bend turns further.
    fn fits(&self, want: Vec3, left: f32) -> bool {
        self.want.dot(want) > 0.9995 && (self.left == left || (self.left - left).abs() < 2.)
    }
}

/// Can any heading at this pace reach the peer before the horizon?
/// In the travel time t the reachable disc expands by pace*t. For a
/// slower peer containment is monotone, so only the endpoint matters.
/// For a faster peer the minimum of the squared gap is a quadratic.
#[inline]
fn can_intercept(to: Vec2, velocity: Vec2, speed: f32, pace: f32, travel: f32, radius: f32) -> bool {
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
    for v in [Vec2::ZERO, Vec2::X * 10., Vec2::new(12., -3.), Vec2::new(-35., 50.)] {
        for step in 0..=20 {
            let t = step as f32 * 0.1;
            for (x, z, _) in steering_fan() {
                let contact = Vec2::new(x, z) * (10. * t + 2.) - v * t;
                assert!(check(contact, v), "lost {contact:?} with {v:?} at {t}");
            }
        }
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
    parked_ahead: Option<(f32, Body)>,
    asked: Vec<(f32, ObjectId, bool)>,
}

impl<'a> HeadingSearch<'a> {
    fn new(crowd: &Crowd, me: &'a Body, want: Vec2, pace: f32, look: f32) -> Self {
        let right = want.perp();
        let directions = crowd.fan.map(|(cos, sin, _)| want * cos + right * sin);
        Self {
            me, pace, look, directions,
            headings: Headings::prepare(&directions, pace, me.half),
            free: [Vec4::splat(look); GROUPS],
            crossing: 0,
            parked_ahead: None,
            asked: Vec::new(),
        }
    }

    fn observe(&mut self, peer: &Body, to: Vec2, reach: f32, patience: f32, passage_goal: Option<Vec2>) {
        let (me, pace, look) = (self.me, self.pace, self.look);
        let soft = me.has_friendly_walker(peer);
        let crosses = soft && peer.moving && !peer.obliging;
        // Reject contacts beyond the prediction horizon before sweeping all
        // fifteen headings. Include both hull ends and the peer's full travel.
        // Idle peers can receive a step-aside request out to the full look.
        let travel = if peer.obliging { look.max(patience) } else { patience };
        // Parking uses an expanded box, including its corners. Through
        // traffic uses two round ends and a final exact hull sweep.
        let parking = me.man && !peer.man && !peer.moving
            && !passage_goal.is_some_and(|goal| goal.distance_squared(peer.at) > 90. * 90.);
        let radius = if parking {
            Vec2::new(peer.half + reach, reach).length()
        } else {
            me.half + peer.half + reach
        };
        if !can_intercept(to, peer.going, peer.speed, pace, travel, radius) {
            return;
        }
        let local = |v: Vec2| Vec2::new(v.dot(peer.axis), v.dot(peer.axis.perp()));
        for (group, &heading) in self.headings.iter().enumerate() {
            let first = if parking {
                let center = local(to);
                let half = Vec2::new(peer.half + reach, reach);
                Vec4::from_array(std::array::from_fn(|i| {
                    let v = Vec2::new(heading.vx[i], heading.vy[i]) - peer.going;
                    parked_contact(center, half, local(v))
                }))
            } else {
                heading.contact(to, peer, reach, me.half)
            };
            let contact = first * pace;
            if parking && group == 0 && contact.x < look
                && self.parked_ahead.is_none_or(|(old, _)| contact.x < old)
            {
                self.parked_ahead = Some((contact.x, *peer));
            }
            if crosses {
                self.crossing |= contact.cmplt(Vec4::splat(patience)).bitmask() << (group * 4);
                continue;
            }
            let way = if soft { contact.max(Vec4::splat(0.2 * pace)) } else { contact };
            let closer = way.cmplt(Vec4::splat(patience)) & way.cmplt(self.free[group]);
            self.free[group] = Vec4::select(closer, way, self.free[group]);
            if group == 0 && way.x < look && peer.obliging && peer.owner == me.owner && peer.owner.is_some() {
                self.asked.push((way.x, peer.id, peer.man));
            }
        }
    }

    fn distances(&self) -> [f32; LANES] {
        std::array::from_fn(|i| self.free[i / 4][i % 4])
    }

    fn choose(&self, crowd: &Crowd, grid: &crate::game_logic::PathfindingGrid, o: &Object,
              free: &[f32; LANES], fed_up: bool) -> usize {
        let (me, look, directions) = (self.me, self.look, &self.directions);
        let velocity = o.physical_velocity().xz();
        let forward = if velocity.length_squared() > 9. { velocity.normalize_or_zero() } else { me.axis };
        let far = |i: usize| {
            let (cos, _, turn) = crowd.fan[i];
            let f = free[i];
            // What is left to go from the end of the free stretch. A change of
            // mind costs a little, and all agree to pass on the same side.
            let swing = 1. - directions[i].dot(forward);
            (look * look + f * f - 2. * look * f * cos).max(0.).sqrt()
                + if fed_up { 0.7 * (look - f).max(0.) } else { 0. }
                + look * (0.07 * swing + if turn < 0. { 0.02 } else { 0. })
        };
        let costs: [f32; LANES] = std::array::from_fn(far);
        let from = o.get_position();
        // Whoever is wedged is glad of a hull's length to turn in.
        let (tries, most) = if fed_up { (LANES, 2. * (me.half + me.radius)) } else { (6, look * 0.6) };
        // Near a corner the projected route may fit once the chassis
        // has turned, while the current nose catches on the very first
        // step. Only widen the search after a third of a second without
        // progress. A builder or factory exit keeps its dedicated route.
        let turning_room = !me.man && o.needs_turning_room();
        let tries = if turning_room { LANES } else { tries };
        let clear = |i: usize| {
            if i == 0 && !turning_room { return true; }
            let dir = directions[i];
            let run = free[i].min(most).max(me.half + me.radius);
            let heading = Vec3::new(dir.x, 0., dir.y);
            if turning_room && !grid.can_enter_heading(o, heading, run) {
                return false;
            }
            let to = from + heading * run;
            let crush = o.crusher_level > 0;
            grid.ground_leg_clear(from, to, o.ground_surfaces(), crush)
                && (me.man || grid.steering_contact(from, to, dir, Vec2::new(me.half + me.radius, me.radius), crush).is_none())
        };
        // Open ground usually accepts the first choice. Only rank the
        // alternatives when terrain vetoes it. Keep index order for ties.
        let compare = |&a: &usize, &b: &usize| costs[a].total_cmp(&costs[b]).then(a.cmp(&b));
        let best = (0..LANES).min_by(compare).unwrap_or(0);
        if clear(best) { return best; }
        let mut ranked: [usize; LANES] = std::array::from_fn(|i| i);
        ranked.sort_unstable_by(compare);
        ranked.into_iter().take(tries).skip(1).find(|&i| clear(i)).unwrap_or(0)
    }
}

impl Body {
    fn rear_allowance(&self) -> f32 { 0.3 * self.half }

    /// Friendly infantry have time to clear a vehicle's lane.
    fn has_friendly_walker(&self, peer: &Body) -> bool {
        !self.man && peer.man && peer.owner == self.owner
    }
}

#[test]
fn neutral_walkers_break_a_deadlock_without_replacing_their_orders() {
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut template = ThingTemplate::new("CrossingWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    for id in 1..=2 {
        let mut actor = Object::new(template.clone(), ObjectId(id), Team::Neutral);
        actor.loco_appearance = LocomotorAppearance::LegsTwo;
        actor.set_position(Vec3::new(100. + id as f32, 0., 100.));
        actor.movement.max_speed = 8.;
        actor.movement.velocity = if id == 1 { Vec3::X * 8. } else { -Vec3::X * 8. };
        actor.movement.target_position = Some(actor.get_position() + actor.movement.velocity * 10.);
        world.objects.insert(actor.id, actor);
    }
    let mut crowd = Crowd::survey(&world);
    let id = ObjectId(1);
    let goal = world.objects[&id].movement.target_position;
    let limit = |w: &GameLogic, crowd: &mut Crowd| {
        w.find_way(crowd, &w.objects[&id], Vec3::X, 80.).map(|c| c.speed_limit)
    };
    assert_eq!(limit(&world, &mut crowd), Some(0.));
    world.objects.get_mut(&id).unwrap().standstill.1 = Object::IMPATIENT;
    assert_eq!(limit(&world, &mut crowd), None, "resume the original route");
    assert_eq!(world.objects[&id].movement.target_position, goal);

    // A parked chassis needs a real sweep even for a stalled pedestrian.
    // The short probe must never let that unit slip through a traffic hold.
    let peer = &mut crowd.bodies[crowd.places[&ObjectId(2)] as usize];
    peer.man = false;
    peer.moving = false;
    peer.going = Vec2::ZERO;
    peer.speed = 0.;
    peer.course = peer.axis;
    assert!(limit(&world, &mut crowd).is_some_and(|speed| speed > 0. && speed < 4.));
    crowd.queue.insert(id, 0.);
    assert_eq!(limit(&world, &mut crowd), Some(0.));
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
    fn stalled_walker(&self, me: &Body) -> bool { me.man && self.stalled }

    fn prediction_radius(&self, me: &Body, peer: &Body) -> f32 {
        let margin = if self.close_pass {
            0.2
        } else if me.man && peer.man {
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
        Self { heading: Vec3::new(me.axis.x, 0., me.axis.y), speed_limit: 0. }
    }
}

impl Sight<'_> {
    /// None if he has to look again when it is his turn.
    fn course(&self, crowd: &Crowd, o: &Object, want: Vec3, left: f32) -> Option<Plan> {
        let me = crowd.bodies.get(*crowd.places.get(&o.id)? as usize)?;
        let want = want.xz().try_normalize()?;
        // In a mass infantry battle the pressure field already accounts
        // for crossing and opposing streams. A separate fifteen-heading
        // search per soldier is only useful near hulls, gaps and goals.
        if me.man && left > 16. && !crowd.foot.is_empty()
            && !crowd.mixed.contains(&cell(me.at))
            && !crowd.bays.contains_key(&me.id) && !crowd.leads.contains_key(&me.id)
            && !crowd.queue.contains_key(&me.id)
            && (crowd.bodies.len() >= 512 || (left > 28. && o.ai_state() == AIState::AttackMoving
                && crowd.cells.get(cell(me.at)).len() >= 8))
            && let Some(v) = crowd.foot_course(me, want)
        {
            let v = Vec3::new(v.x, 0., v.y);
            return Some(Plan { course: Some(Course {
                heading: v.normalize_or_zero(),
                speed_limit: o.effective_max_speed() * v.length(),
            }), ..Plan::default() });
        }
        let mut plan = Plan::default();
        let Some(goal) = self.steering_goal(crowd, me, o, want, left) else {
            plan.course = Some(Course::hold(me));
            return Some(plan);
        };
        plan.content = !me.man && !reserved_leg(o) && goal.left < 0.35 * (me.half + me.radius)
            && goal.want.dot(me.axis) < 0.7 && !o.movement.has_next_path_node()
            && o.requested_destination.is_some_and(|to| self.room.bound_for(me.id, to.xz()));
        let pace = o.effective_max_speed().min(o.desired_speed.max(1.)).max(MIN_STEERING_SPEED);
        let look = if me.man { (pace * 1.6).clamp(14., 45.) } else { (pace * 2.2).clamp(45., 120.) };
        let look = look.min(goal.left.max(me.half + me.radius));
        let mut search = HeadingSearch::new(crowd, me, goal.want, pace, look);
        self.observe_neighbours(crowd, o, &goal, &mut search)?;
        search.finish_plan(crowd, self.grid, o, &goal, &mut plan);
        Some(plan)
    }

    /// A driver already in the waiting bay must hold before any lead
    /// or alternative heading can redirect the ordered route.
    fn steering_goal(&self, crowd: &Crowd, me: &Body, o: &Object, mut want: Vec2, mut left: f32) -> Option<SteeringGoal> {
        let bay = crowd.bays.get(&me.id);
        if let Some(bay) = bay {
            let to = *bay - me.at;
            left = to.length();
            if left < 8. { return None; }
            want = to / left;
        }
        let lead = crowd.leads.get(&me.id).and_then(|p| (*p - me.at).try_normalize());
        // Scripted movers also need clearance recovery, even without
        // a player order eligible for a route retry.
        let stalled = o.standstill.1 >= Object::IMPATIENT || self.room.stalled(me.id, self.frame);
        let queue = crowd.queue.get(&me.id).copied();
        // A stopped driver can look for a tighter turn while lining up
        // for an entrance. A probe still requires an unreserved route.
        let close_pass = !me.man
            && bay.is_none()
            && queue.is_none()
            && me.speed < MIN_STEERING_SPEED * 0.5
            && (stalled || o.standstill.1 >= TIGHT_TURN_TICKS);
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
    fn observe_neighbours(&self, crowd: &Crowd, o: &Object, goal: &SteeringGoal,
                          search: &mut HeadingSearch<'_>) -> Option<()> {
        let (me, pace, look, want) = (search.me, search.pace, search.look, goal.want);
        let at = o.get_position().xz();
        let wedged = goal.stalled_walker(me);
        // A moving friendly pedestrian only slows a chassis at a one-lane
        // approach. In an open field this pair cannot affect any heading.
        let mut narrow = None;
        let passage_goal = o.requested_destination.filter(|_| me.man && o.ai_state() == AIState::Moving)
            .map(|p| p.xz());
        let reach = look + me.half + me.radius + crowd.widest + 20.;
        for row in crowd.cells.forward_rows(me, at, want, reach) {
            for &index in row {
                let peer = &crowd.bodies[index as usize];
                if peer.id == me.id || peer.layer != me.layer { continue; }
                let to = peer.at - at;
                let span = me.half + me.radius + peer.half + peer.radius;
                if to.dot(want) < -me.rear_allowance()
                    || to.length_squared() > (look + span + 20.).powi(2) { continue; }
                let soft = me.has_friendly_walker(peer);
                if soft && peer.moving && !peer.obliging && !*narrow.get_or_insert_with(|| {
                    self.room.gaps.iter().any(|gap| gap.within_approach(at))
                }) { continue; }
                if wedged && peer.man && peer.owner == me.owner
                    && (peer.moving || self.objects.get(&peer.id).is_some_and(|other| o.slips_past(other)))
                {
                    continue;
                }
                // Colleagues at a dock squeeze by when they cannot get around.
                if me.owner.is_some() && peer.owner == me.owner
                    && (goal.stalled || to.length_squared() < (me.radius + peer.radius).powi(2))
                    && self.objects.get(&peer.id).is_some_and(|other| o.works_beside(other)) { continue; }
                if !me.man && peer.man && peer.owner != me.owner && o.rams()
                    && let Some(man) = self.objects.get(&peer.id)
                    && (self.rams?)(o, man) { continue; }
                // An idle friendly walker will have stepped aside by then.
                let patience = if soft && peer.obliging {
                    0.35 * pace
                } else if peer.moving {
                    search.crossing_distance(crowd, peer, to, want)
                } else {
                    if let Some(other) = self.objects.get(&peer.id)
                        && (wreck_response(o, other).is_some_and(|r| !matches!(r, super::contact_policy::Response::Block))
                            || (o.can_crush_or_squish(other, false) && (self.rams?)(o, other)))
                    {
                        continue;
                    }
                    look
                };
                search.observe(peer, to, goal.prediction_radius(me, peer), patience, passage_goal);
            }
        }
        Some(())
    }
}

impl HeadingSearch<'_> {
    /// Both drivers must agree on who reaches the crossing first. Object
    /// identity breaks close ties without consuming a random draw.
    fn crossing_distance(&self, crowd: &Crowd, peer: &Body, to: Vec2, want: Vec2) -> f32 {
        if !self.me.man && peer.man { return 0.12 * self.pace; }
        if self.me.man != peer.man || peer.course.dot(want).abs() >= 0.8
            || (peer.speed <= 1. && crowd.bays.contains_key(&peer.id))
        {
            return self.look;
        }
        let across = want.perp_dot(peer.course);
        let mine = to.perp_dot(peer.course) / across / self.me.speed.max(8.);
        let theirs = to.perp_dot(want) / across / peer.speed.max(8.);
        let first = if (mine - theirs).abs() < 0.25 { self.me.id < peer.id } else { mine < theirs };
        if first { 0.4 * self.pace } else { self.look }
    }

    fn detour_target(&self, grid: &PathfindingGrid, o: &Object, goal: &SteeringGoal,
                     distance: f32, blocker: Body) -> Option<Vec2> {
        if goal.stalled && goal.left.is_finite() { return Some(goal.want * goal.left); }
        if distance > self.me.radius + 2. || grid.has_hazards() || o.ai_state() != AIState::Moving
            || o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
        {
            return None;
        }
        let post = o.requested_destination?;
        let delta = post.xz() - self.me.at;
        let beyond = (post.xz() - blocker.at).dot(goal.want);
        if delta.length_squared() > 60. * 60. || beyond <= blocker.half + blocker.radius + self.me.radius {
            return None;
        }
        if !grid.ground_leg_clear(o.get_position(), post, o.ground_surfaces(), false) { return None; }
        Some(delta)
    }

    // A stationary actor can have forward velocity but no displacement
    // when a sweep repeatedly stops it against a corner. Give an
    // unreserved walker one clear sideways step rather than continuing
    // to accelerate into the same face. The normal physical sweep and
    // the original route remain in charge of movement.
    fn step_past_corner(&self, crowd: &Crowd, grid: &PathfindingGrid, o: &Object,
                        free: &[f32; LANES]) -> Option<Course> {
        if o.standstill.1 < WALKER_PROBE_TICKS || o.ai_state() != AIState::Moving
            || o.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8
            || o.ignored_obstacle_id.is_some() || grid.has_hazards()
        {
            return None;
        }
        // Leave a distant crossing to its queue even on a tick when
        // the doorway controller has no temporary lead for this walker.
        let from = o.get_position();
        if o.requested_destination?.xz().distance_squared(from.xz()) > 60. * 60. { return None; }
        let span = (self.me.radius * 2. + 1.).max(7.);
        // A probe has to end. Standstill counts displacement from a fixed
        // point, so steering sideways until it resets can trap a walker in
        // a loop even after the lane ahead has opened. Resume the route
        // after the time needed to clear a shoulder.
        let probe_ticks = (span * generals_sim::time::LOGIC_HZ as f32 / (self.pace * 0.75)).ceil() as u16;
        if o.standstill.1 % WALKER_PROBE_TICKS >= probe_ticks.min(WALKER_PROBE_TICKS / 2) { return None; }
        let hand = (o.standstill.1 / WALKER_PROBE_TICKS) % 2;
        // Try a tangent first, then back away from a concave corner.
        for turn in [1.65, 2.1, 1.25] {
            for side in [hand, 1 - hand] {
                let sign = if side == 0 { -1. } else { 1. };
                let i = crowd.fan.iter().position(|lane| lane.2 == turn * sign)?;
                if free[i] < span { continue; }
                let dir = self.directions[i];
                let heading = Vec3::new(dir.x, 0., dir.y);
                if grid.ground_leg_clear(from, from + heading * span, o.ground_surfaces(), false) {
                    return Some(Course { heading, speed_limit: self.pace * 0.75 });
                }
            }
        }
        None
    }

    fn request_clearance(&self, plan: &mut Plan, goal: &SteeringGoal, vehicles_only: bool) {
        if let Some(&(_, id, _)) = self.asked.iter()
            .filter(|(_, _, walker)| !vehicles_only || !walker)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        {
            plan.asked.push((id, goal.want));
        }
    }

    fn finish_plan(&self, crowd: &Crowd, grid: &PathfindingGrid, o: &Object,
                   goal: &SteeringGoal, plan: &mut Plan) {
        let (me, pace, look) = (self.me, self.pace, self.look);
        let free = self.distances();
        let best = self.choose(crowd, grid, o, &free, goal.close_pass);
        let errand = o.movement_yield.is_moving_away();
        let can_probe = !errand && !goal.doorway_guided && goal.queue.is_none();
        // The direct steering target can be a temporary bend beneath a
        // parked tank. Aim the shoulder detour at the post on the far side
        // when it is close and the terrain is clear. Keep the original
        // route and leave scripted, hazardous and queued approaches alone.
        if can_probe && goal.stalled && reserved_leg(o) {
            self.request_clearance(plan, goal, false);
        } else if can_probe && goal.stalled_walker(me) && o.standstill.1 >= WALKER_PROBE_TICKS {
            // The terrain can admit a detour that the parked hull still blocks.
            // Keep the request alive even when a shoulder probe finds a lane.
            self.request_clearance(plan, goal, true);
        }
        if can_probe && goal.stalled_walker(me) && !reserved_leg(o) && best == 0
            && let Some(course) = self.step_past_corner(crowd, grid, o, &free)
        {
            plan.course = Some(course);
            return;
        } else if can_probe && me.man && !reserved_leg(o)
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
            for &(way, id, man) in &self.asked {
                if (man && !me.man && way < pace * 1.5)
                    || (boxed && (me.man == man || goal.stalled_walker(me)) && way < look)
                {
                    plan.asked.push((id, goal.want));
                }
            }
        }

        let clearance = goal.queue.map_or(free[best], |room| free[best].min(room));
        if clearance < if me.man { 0.8 } else { 2. } {
            plan.course = Some(if can_probe {
                self.probe_or_hold(crowd, grid, o, goal)
            } else {
                Course::hold(me)
            });
            return;
        }
        let headway = if me.man { 0.3 } else { 0.5 };
        let limit = if clearance >= look * 0.98 { f32::INFINITY } else { clearance / headway };
        // Brake for pedestrians in a one-lane approach. In open terrain
        // soldiers already steer around the predicted path of the hull.
        let in_traffic = self.crossing & (1 << best) != 0;
        let limit = if in_traffic { limit.min(0.4 * pace) } else { limit };
        let dir = self.directions[best];
        if best != 0 || limit.is_finite() || goal.doorway_guided {
            plan.course = Some(Course { heading: Vec3::new(dir.x, 0., dir.y), speed_limit: limit });
        }
    }

    /// At zero speed there is no step for the contact pass to slide along
    /// an obstacle. Only an unreserved mover may attempt a short swept step.
    fn probe_or_hold(&self, crowd: &Crowd, grid: &PathfindingGrid, o: &Object, goal: &SteeringGoal) -> Course {
        let me = self.me;
        let ahead = Vec3::new(goal.want.x, 0., goal.want.y);
        if goal.stalled_walker(me) {
            return Course { heading: ahead, speed_limit: self.pace * 0.4 };
        }
        if goal.close_pass && goal.left > 2. * (me.half + me.radius)
            && o.standstill.1 >= PROBE_TICKS
            && let Some(lane) = crowd.rank_course(o, ahead)
        {
            // Stopped hulls can each predict every exit is occupied. Try
            // the formation's passing side at a crawl if the terrain fits.
            let heading = lane.normalize_or_zero();
            let radii = Vec2::new(me.half + me.radius, me.radius);
            let end = o.get_position() + heading * radii.x;
            if grid.steering_contact(o.get_position(), end, heading.xz(), radii, o.crusher_level > 0).is_none() {
                return Course { heading, speed_limit: self.pace * 0.2 };
            }
        }
        Course::hold(me)
    }
}

impl GameLogic {
    pub(super) fn fellow_travellers(&self, a: ObjectId, b: ObjectId) -> bool {
        let (Some(a), Some(b)) = (self.objects.get(&a), self.objects.get(&b)) else { return false };
        a.owner_player_id == b.owner_player_id
            && GroundRole::active(a).is_some() && GroundRole::active(b).is_some()
    }

    /// Skip clear routing bends so units don't all queue for the same spot.
    /// A waypoint chosen by the player still has to be reached.
    pub(super) fn cut_corners(&mut self, ids: &[ObjectId]) {
        for id in ids {
            let Some(o) = self.objects.get(id).filter(|o| o.movement.has_next_path_node() && GroundRole::active(o).is_some()
                && o.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8) else { continue };
            // A retry may have deliberately routed around parked armor.
            // Preserve its bends until the unit is moving freely again.
            if reserved_leg(o) || self.fieldcraft.room.stalled(*id, self.frame)
            {
                continue;
            }
            let man = o.is_kind_of(KindOf::Infantry);
            let at = o.get_position();
            let m = &o.movement;
            let Some(current) = m.path_cursor.current().and_then(|i| m.path.node(i)) else { continue };
            let Some(next) = current.next_optimized.and_then(|i| m.path.node(i)) else { continue };
            let node = current.position;
            let distance_sq = node.xz().distance_squared(at.xz());
            let reach = if man { 40. } else { 60. };
            if distance_sq > reach * reach { continue; }
            let grid = &self.pathfinding_system.grid;
            let cell_sq = grid.grid_size().powi(2);
            // The pathfinder can leave a cell center just before the exact
            // click. Skipping that center projects the mover past the short
            // return leg, losing the waypoint as well. Rank routes contain
            // generated lane points and use their own progress rules.
            let before_waypoint = !next.can_optimize && next.next_optimized.is_some()
                && node.xz().distance_squared(next.position.xz()) <= cell_sq;
            if distance_sq > cell_sq && (!current.can_optimize || before_waypoint)
                && !self.fieldcraft.room.marching(o)
            {
                continue;
            }
            // Bends on and before a bridge lead onto it.
            if m.path.nodes().iter().any(|n| n.layer.is_some_and(|l| l != o.pathfind_layer)) { continue; }
            let next = next.position;
            // Whoever is still in the yard of his factory leaves by the door.
            if grid.is_static_blocked(grid.world_to_grid(at)) { continue; }
            if !grid.ground_leg_clear(at, next, o.ground_surfaces(), o.crusher_level > 0) { continue; }
            // Never immediately undo a route around a burning road.
            if grid.has_hazards() && grid.segment_risk(at, next, man)
                > grid.segment_risk(at, node, man) + grid.segment_risk(node, next, man)
            {
                continue;
            }
            if !man {
                let shape = o.geometry_info();
                let Some(way) = (next - at).xz().try_normalize() else { continue };
                let radii = Vec2::new(shape.major_radius, shape.minor_radius);
                // A shortcut has to be enterable before the chassis turns.
                // Testing only the future heading can discard the one bend
                // keeping the nose clear of a wall.
                let heading = Vec3::new(way.x, 0., way.y);
                if grid.steering_contact(at, next, way, radii, o.crusher_level > 0).is_some()
                    || !grid.can_enter_heading(o, heading, next.xz().distance(at.xz()))
                {
                    continue;
                }
            }
            let Some(o) = self.objects.get_mut(id) else { continue };
            o.movement.path_cursor.advance(&o.movement.path);
            o.refresh_follow_path_extra_distance();
            o.movement.target_position = Some(next.with_y(at.y));
        }
    }

    /// Everybody looks where to go at once, before the first of them moves.
    /// Looking only reads the notes and the ground, so all cores share it.
    pub(super) fn look_ahead(&self, crowd: &mut Crowd) {
        /// Fewer than this are quicker done one after the other.
        const WORTH_IT: usize = 96;
        if crowd.bodies.iter().filter(|b| b.moving).count() < WORTH_IT { return; }
        use rayon::prelude::*;
        let (objects, room, grid, frame) = (&self.objects, &self.fieldcraft.room, &self.pathfinding_system.grid, self.frame);
        let notes = &*crowd;
        let plans = crowd.bodies.par_iter().with_min_len(24).map(|b| {
            if !b.moving { return None; }
            let sight = Sight { objects, room, grid, frame, rams: None };
            let o = objects.get(&b.id)?;
            // Ranks steer by their own rule.
            if o.moving_backwards || GroundRole::active(o).is_none() || room.marching(o) { return None; }
            let to = (o.movement.target_position? - o.get_position()).with_y(0.);
            let want = to.try_normalize()?;
            let left = if o.movement.has_next_path_node() { f32::INFINITY } else { to.length() };
            sight.course(notes, o, want, left).map(|plan| Early { want, left, plan })
        }).collect();
        crowd.plans = plans;
    }

    /// Where to steer and how fast, on the way `want` towards a point `left` away.
    pub(super) fn find_way(&self, crowd: &mut Crowd, o: &Object, want: Vec3, left: f32) -> Option<Course> {
        if !self.motion_rules.enhanced() || o.moving_backwards || GroundRole::active(o).is_none() { return None; }
        let index = *crowd.places.get(&o.id)? as usize;
        // What he saw before anybody moved still holds, unless he has a
        // different way to go by now.
        let early = crowd.plans.get_mut(index).and_then(Option::take).filter(|early| early.fits(want, left));
        let plan = match early {
            Some(early) => early.plan,
            None => {
                let rams = |o: &Object, man: &Object| self.may_ram(o, man);
                Sight { objects: &self.objects, room: &self.fieldcraft.room, grid: &self.pathfinding_system.grid, frame: self.frame, rams: Some(&rams) }
                    .course(crowd, o, want, left)?
            }
        };
        if plan.content { crowd.content.push(o.id); }
        for (id, want) in plan.asked { crowd.asked.entry(id).or_insert((o.id, want)); }
        plan.course
    }

    /// Those asked step aside, by as much as it takes and no further.
    pub(super) fn step_aside(&mut self, crowd: &mut Crowd) {
        let now = self.frame;
        self.fieldcraft.halt.append(&mut crowd.content);
        for (id, (from, want)) in std::mem::take(&mut crowd.asked) {
            let (Some(&i), Some(&k)) = (crowd.places.get(&id), crowd.places.get(&from)) else { continue };
            let (body, mover) = (crowd.bodies[i as usize], crowd.bodies[k as usize]);
            let errand = self.fieldcraft.room.errand(id);
            if errand.is_some_and(|e| now < e.since + 12) { continue; }
            let off = (body.at - mover.at).perp_dot(want);
            // Width of the lane, and of himself once he has turned to go.
            let need = mover.radius + body.radius + if body.man { 2. } else { body.half * 0.5 + 4. } - off.abs();
            if need <= 0. { continue; }
            let side = if off >= 0. { -1. } else { 1. };
            let Some(o) = self.objects.get(&id) else { continue };
            // Another command may have claimed the bystander since the
            // shared pre-movement survey. Never divert that new order.
            if o.ai_state() != AIState::Idle || !o.can_move() || o.is_disabled()
                || o.status.using_ability || o.movement.target_position.is_some()
                || !self.objects.get(&from).is_some_and(|driver|
                    driver.pathfind_layer == o.pathfind_layer && driver.owner_player_id == o.owner_player_id)
            {
                continue;
            }
            // The rank contact pass already gives the through lane to
            // the arriving member. A second, independent yield order can
            // drag a parked hull off its assigned post into the next row.
            if !body.man && self.fieldcraft.room.in_rank(o)
                && self.objects.get(&from).is_some_and(|driver| self.yielding_rank_peer(o, driver))
            {
                continue;
            }
            let height = o.get_position().y;
            let surfaces = o.ground_surfaces();
            let grid = &self.pathfinding_system.grid;
            let reach = 2. * off.abs() + need;
            // Infantry can filter through the column, while one parked
            // chassis can be pushed off its post by successive arrivals.
            let post = if body.man { None } else { self.fieldcraft.room.yield_post(id, body.at) };
            let clearance = (body.radius + body.half + mover.radius + 4.).max(12.);
            let spot = [(side, need, 0.), (side, need * 0.85, 0.), (-side, reach, 0.), (side, need, body.radius * 2.), (side, need * 1.8, 0.), (-side, reach * 1.4, 0.)].into_iter()
                .map(|(side, out, on)| body.at + want.perp() * side * out + want * on)
                .find(|&p| {
                    if post.is_some_and(|home| p.distance_squared(home) > clearance * clearance) {
                        return false;
                    }
                    let at = Vec3::new(p.x, height, p.y);
                    grid.ground_leg_clear(o.get_position(), at, surfaces, false)
                        // His nose has to fit as well.
                        && (body.man || [1., -1.].iter().all(|side| {
                            let edge = p + want.perp() * *side * (body.half + body.radius);
                            grid.cell_passable_for(grid.world_to_grid(Vec3::new(edge.x, height, edge.y)), surfaces, false)
                        }))
                        && !crowd.standing(p, &body)
                });
            let Some(spot) = spot else { continue };
            if !self.stroll(id, from, spot) { continue; }
            self.fieldcraft.room.ask(id, post.unwrap_or(body.at), now);
            // He is under way now: the next one asking sees him go.
            crowd.bodies[i as usize].at = spot;
        }
    }

    /// A few steps on his own account, without disturbing what he is there for.
    pub(in crate::game_logic) fn stroll(&mut self, id: ObjectId, by: ObjectId, to: Vec2) -> bool {
        let Some(from) = self.objects.get(&id).map(|o| o.get_position()) else { return false };
        let to = Vec3::new(to.x, from.y, to.y);
        let o = &self.objects[&id];
        if o.checks_ground_path(self.frame)
            && !self.pathfinding_system.grid.ground_leg_clear(from, to, o.ground_surfaces(), o.crusher_level > 0)
        {
            return false;
        }
        let to = to.with_y(self.terrain_ground_height_at(to).unwrap_or(from.y));
        let path = crate::game_logic::pathfinding::PathRoute::from_coords(vec![from, to]);
        let frame = self.frame;
        self.objects.get_mut(&id).is_some_and(|o| {
            o.movement_yield.finish_move_away();
            if !o.apply_move_away_path(by, &path, frame) { return false; }
            // A short courtesy step has no reason to keep the mover in yield
            // mode for ten seconds when another hull blocks the return trip.
            o.movement_yield.move_away_frames = 36;
            true
        })
    }
}

#[cfg(test)]
#[test]
fn a_courtesy_step_can_pass_under_a_parked_vehicle_on_a_bridge() {
    use generals_sim::pathfinding::PathfindLayerEnum;
    let step = |layer: PathfindLayerEnum| {
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut template = ThingTemplate::new("YieldingTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        let [driver, parked, obstacle] = [1, 2, 3].map(ObjectId);
        for (id, x, z) in [(driver, 72., 120.), (parked, 120., 120.), (obstacle, 120., 104.)] {
            let mut tank = Object::new(template.clone(), id, Team::USA);
            tank.loco_appearance = LocomotorAppearance::Treads;
            tank.set_position(Vec3::new(x, 0., z));
            let mut shape = *tank.geometry_info();
            shape.authored = true;
            shape.major_radius = 6.;
            shape.minor_radius = 6.;
            tank.set_geometry_shape(shape);
            world.objects.insert(id, tank);
        }
        world.set_owned_pathfinder_layer(obstacle, layer as u8);
        let mut crowd = Crowd::survey(&world);
        crowd.asked.insert(parked, (driver, Vec2::X));
        world.step_aside(&mut crowd);
        world.objects[&parked].movement.target_position.unwrap().xz()
    };
    // The preferred shoulder is sixteen units away. A parked tank on
    // that shoulder forces the opposite choice only on the same road.
    assert_eq!(step(PathfindLayerEnum::Bridge1), Vec2::new(120., 104.));
    assert_eq!(step(PathfindLayerEnum::Ground), Vec2::new(120., 136.));
}

#[cfg(test)]
#[test]
fn corner_cutting_keeps_special_routes_banks_and_fire_detours() {
    use generals_sim::pathfinding::PathfindCellType;
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("ShortcutWalker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut unit = Object::new(template, id, Team::Neutral);
    let start = Vec3::new(105., 0., 105.);
    let bend = start + Vec3::Z * 36.;
    let goal = start + Vec3::X * 70.;
    unit.loco_appearance = LocomotorAppearance::LegsTwo;
    unit.set_position(start);
    unit.movement.set_path_coords(vec![start, bend, goal]);
    unit.movement.path_cursor = unit.movement.path.cursor_at_ordinal(1);
    unit.is_exact_path = true;
    world.objects.insert(id, unit);
    let advance = |world: &mut GameLogic| {
        world.cut_corners(&[id]);
        world.objects[&id].movement.current_path_position()
    };
    assert_eq!(advance(&mut world), Some(bend));
    world.objects.get_mut(&id).unwrap().is_exact_path = false;
    assert_eq!(advance(&mut world), Some(bend), "keep the explicit waypoint");
    world.objects.get_mut(&id).unwrap().movement.path.set_node_can_optimize(1, true);
    let bank = start + Vec3::X * 30.;
    let cell = world.pathfinding_system.grid.world_to_grid(bank);
    world.pathfinding_system.grid.set_cell_type(cell, PathfindCellType::Water);
    assert_eq!(advance(&mut world), Some(bend));
    world.pathfinding_system.grid.set_cell_type(cell, PathfindCellType::Clear);
    let mut ground = generals_sim::environment::landscape::Ground::default();
    ground.burn(bank.xz(), 2.);
    world.pathfinding_system.grid.refresh_landscape(&mut ground);
    assert_eq!(advance(&mut world), Some(bend));
    world.pathfinding_system.grid.refresh_landscape(&mut Default::default());
    assert_eq!(advance(&mut world), Some(goal));
}

#[cfg(test)]
#[test]
fn a_stalled_driver_checks_the_nose_before_committing_to_a_turn() {
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut grid = crate::game_logic::PathfindingGrid::new(200., 200., 10.);
    grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(55., 0., 55.)), false, false);
    let mut template = ThingTemplate::new("TurningTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(54);
    let mut actor = Object::new(template, id, Team::Neutral);
    actor.loco_appearance = LocomotorAppearance::Treads;
    let mut shape = *actor.geometry_info();
    shape.authored = true;
    shape.geom_type = crate::game_logic::HostGeometryType::Box;
    shape.major_radius = 8.;
    shape.minor_radius = 5.;
    actor.set_geometry_shape(shape);
    let from = Vec3::new(41.9, 0., 46.);
    actor.set_orientation(0.);
    actor.set_position(from);
    actor.standstill.1 = 15;
    world.objects.insert(id, actor);
    let crowd = Crowd::survey(&world);
    let actor = &world.objects[&id];
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let want = Vec2::new(0.8, -0.6);
    let search = HeadingSearch::new(&crowd, me, want, 30., 45.);
    let probe = |v: Vec2| from + Vec3::new(v.x, 0., v.y) * me.radius;
    assert!(grid.steering_contact(from, probe(want), want, Vec2::new(8., 5.), false).is_none());
    assert!(!grid.ground_step_clear(actor, from, probe(want)));
    let lane = search.choose(&crowd, &grid, actor, &search.distances(), false);
    assert!(grid.ground_step_clear(actor, from, probe(search.directions[lane])));

    let goal = probe(want);
    let bend = from - Vec3::Z * 5.;
    world.pathfinding_system.grid = grid;
    let actor = world.objects.get_mut(&id).unwrap();
    actor.movement.set_path_coords(vec![from, bend, goal]);
    actor.movement.path_cursor = actor.movement.path.cursor_at_ordinal(1);
    world.cut_corners(&[id]);
    assert_eq!(world.objects[&id].movement.current_path_position(), Some(bend));
    world.objects.get_mut(&id).unwrap().set_orientation((-want.y).p_atan2(want.x));
    world.cut_corners(&[id]);
    assert_eq!(world.objects[&id].movement.current_path_position(), Some(goal));
}

#[cfg(test)]
#[test]
fn special_routes_clear_the_nearest_blocker_without_losing_the_order() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(640., 640., 10.);
    let mut template = ThingTemplate::new("ExactRouteTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let id = ObjectId(1);
    let mut actor = Object::new(template, id, Team::USA);
    actor.loco_appearance = LocomotorAppearance::Treads;
    actor.set_position(Vec3::new(200., 0., 200.));
    world.objects.insert(id, actor);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let mut search = HeadingSearch::new(&crowd, me, Vec2::X, 30., 45.);
    search.asked = vec![(31., ObjectId(2), false), (8., ObjectId(3), false)];
    let mut goal = SteeringGoal { want: Vec2::X, left: 80., stalled: true,
        doorway_guided: false, queue: None, close_pass: true };
    for kind in 0..3 {
        let o = world.objects.get_mut(&id).unwrap();
        o.is_attack_path = kind == 0;
        o.is_safe_path = kind == 1;
        o.is_exact_path = kind == 2;
        for queue in [None, Some(0.)] {
            goal.queue = queue;
            let mut plan = Plan::default();
            search.finish_plan(&crowd, &world.pathfinding_system.grid, o, &goal, &mut plan);
            if queue.is_none() {
                assert_eq!(plan.asked, vec![(ObjectId(3), Vec2::X)]);
            } else {
                assert!(plan.asked.is_empty());
            }
            assert!(!plan.content);
        }
    }
}

#[cfg(test)]
#[test]
fn walker_uses_the_far_post_to_pass_a_parked_tank_without_cutting_walls() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut t = ThingTemplate::new("FootTraffic");
    t.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut walker = Object::new(t, id, Team::USA);
    walker.loco_appearance = LocomotorAppearance::LegsTwo;
    let from = Vec3::new(110., 0., 150.);
    let post = from + Vec3::X * 45.;
    walker.set_position(from);
    walker.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    walker.requested_destination = Some(post);
    world.objects.insert(id, walker);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let blocker = Body { id: ObjectId(2), at: me.at + Vec2::X * 15., axis: Vec2::X,
        man: false, moving: false, half: 4., radius: 7., ..*me };
    let goal = SteeringGoal { want: Vec2::X, left: f32::INFINITY, stalled: false,
        doorway_guided: false, queue: None, close_pass: false };
    let mut search = HeadingSearch::new(&crowd, me, goal.want, 20., 30.);
    search.parked_ahead = Some((1., blocker));
    let o = &world.objects[&id];
    let grid = &mut world.pathfinding_system.grid;
    let mut plan = Plan::default();
    search.finish_plan(&crowd, grid, o, &goal, &mut plan);
    let course = plan.course.unwrap();
    assert!(course.heading.z.abs() > 0.5);
    assert!(plan.asked.is_empty());
    grid.set_cell_obstacle(grid.world_to_grid(from + Vec3::X * 20.), false, false);
    assert!(search.detour_target(grid, o, &goal, 1., blocker).is_none());
}

#[cfg(test)]
#[test]
fn pinned_infantry_probe_the_shoulder_without_skipping_doorway_or_exact_orders() {
    let mut world = GameLogic::new();
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut t = ThingTemplate::new("CornerWalker");
    t.add_kind_of(KindOf::Infantry).set_health(100.);
    let id = ObjectId(1);
    let mut walker = Object::new(t, id, Team::USA);
    walker.loco_appearance = LocomotorAppearance::LegsTwo;
    walker.set_position(Vec3::new(150., 0., 150.));
    walker.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
    walker.requested_destination = Some(Vec3::new(210., 0., 150.));
    walker.standstill.1 = WALKER_PROBE_TICKS - 1;
    world.objects.insert(id, walker);
    let crowd = Crowd::survey(&world);
    let me = &crowd.bodies[crowd.places[&id] as usize];
    let search = HeadingSearch::new(&crowd, me, Vec2::X, 20., 30.);
    let mut goal = SteeringGoal { want: Vec2::X, left: 60., stalled: true,
        doorway_guided: false, queue: None, close_pass: false };
    let plan = |world: &GameLogic, goal: &SteeringGoal| {
        let mut result = Plan::default();
        search.finish_plan(&crowd, &world.pathfinding_system.grid, &world.objects[&id], goal, &mut result);
        result.course
    };
    assert!(plan(&world, &goal).is_none());
    world.objects.get_mut(&id).unwrap().standstill.1 = WALKER_PROBE_TICKS;
    let first = plan(&world, &goal).unwrap().heading;
    assert!(first.z.abs() > 0.9);
    world.objects.get_mut(&id).unwrap().standstill.1 = WALKER_PROBE_TICKS + WALKER_PROBE_TICKS / 2;
    assert!(plan(&world, &goal).is_none(), "return to the original route after one sidestep");
    world.objects.get_mut(&id).unwrap().standstill.1 = WALKER_PROBE_TICKS * 2;
    assert!(first.z * plan(&world, &goal).unwrap().heading.z < 0.);
    let mut blocked = HeadingSearch::new(&crowd, me, Vec2::X, 20., 30.);
    blocked.asked = vec![(1., ObjectId(2), true), (3., ObjectId(3), false), (4., ObjectId(4), false)];
    let mut retry = Plan::default();
    blocked.finish_plan(&crowd, &world.pathfinding_system.grid, &world.objects[&id], &goal, &mut retry);
    assert_eq!(retry.asked, vec![(ObjectId(3), Vec2::X)]);
    assert!(retry.course.is_some());
    goal.queue = Some(0.);
    assert_eq!(plan(&world, &goal).unwrap().speed_limit, 0.);
    goal.queue = None;
    world.objects.get_mut(&id).unwrap().is_exact_path = true;
    assert!(plan(&world, &goal).is_none());
}

#[test]
fn passing_ranks_do_not_issue_a_second_yield_order_to_parked_hulls() {
    let mut world = GameLogic::new();
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
    let mut template = ThingTemplate::new("RankTank");
    template.add_kind_of(KindOf::Vehicle).set_health(100.);
    let [driver, parked] = [ObjectId(1), ObjectId(2)];
    let goal = Vec3::new(180., 0., 120.);
    let post = Vec3::new(110., 0., 120.);
    for (id, at) in [(driver, post - Vec3::X * 24.), (parked, post)] {
        let mut tank = Object::new(template.clone(), id, Team::USA);
        tank.owner_player_id = Some(1);
        tank.loco_appearance = LocomotorAppearance::Treads;
        tank.set_position(at);
        if id == driver {
            tank.set_ai_state(AIState::Moving, 1, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
            tank.requested_destination = Some(goal);
        }
        world.objects.insert(id, tank);
    }
    let posts = (1..1 + generals_sim::object::group_movement::MASS_ORDER as u32)
        .map(|i| (ObjectId(i), if i == driver.0 { goal.xz() } else { post.xz() }));
    world.fieldcraft.room.assign(posts);
    let request = |world: &mut GameLogic| {
        let mut crowd = Crowd::survey(world);
        crowd.asked.insert(parked, (driver, Vec2::X));
        world.step_aside(&mut crowd);
        world.objects[&parked].movement_yield.is_moving_away()
    };
    assert!(!request(&mut world));
    world.fieldcraft.room.assign([(driver, goal.xz())].into_iter());
    assert!(request(&mut world), "an independent move may ask for room");
}
