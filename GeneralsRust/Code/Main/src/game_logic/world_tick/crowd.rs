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
//! stepping aside are passing state and never saved.
use super::super::*;
use super::contact_policy::{GroundRole, collidable, walker_radius, wreck_response};
use game_engine::common::fast_hash::FxHashMap;
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3Swizzles, Vec4};
use std::collections::BTreeMap;

const CELL: f32 = 40.;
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
    cells: FxHashMap<(i32, i32), Vec<u32>>,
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

fn facing(o: &Object) -> Vec2 {
    let turn = o.get_orientation();
    Vec2::new(turn.p_cos(), -turn.p_sin())
}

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
    fn contact(self, to: Vec2, peer: &Body, reach: f32, two_ends: bool) -> Vec4 {
        let vx = self.vx - peer.going.x;
        let vy = self.vy - peer.going.y;
        let speed2 = vx * vx + vy * vy;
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
            if two_ends { disc(x + self.nose_x, y + self.nose_y); }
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
        going: Vec2::ZERO, half: 0., radius: 2., layer: 0,
        owner: None, man: false, moving: true, obliging: false,
    };
    for half in [0., 3.5] {
        let groups = Headings::prepare(&directions, 20., half);
        for length in [0., 6.] {
            peer.half = length;
            for velocity in [Vec2::ZERO, Vec2::X * 20., Vec2::new(-14., 3.)] {
                peer.going = velocity;
                for to in [Vec2::ZERO, Vec2::X, Vec2::new(10., 4.), Vec2::new(-8., 9.), Vec2::new(14., -3.)] {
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
                        let hit = groups[i / 4].contact(to, &peer, 4., half > 0.)[i % 4];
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
            let going = o.movement.velocity.xz();
            let sent = matches!(o.ai_state(), AIState::Moving | AIState::AttackMoving)
                || crate::game_logic::elbow_room::hauling(o)
                || (o.movement_yield.is_moving_away() && o.movement.target_position.is_some());
            let index = crowd.bodies.len() as u32;
            let body = Body {
                id: o.id, at: o.get_position().xz(), axis: facing(o), going, half, radius,
                layer: o.pathfind_layer, owner: o.owner_player_id, man,
                moving: !wreck && (sent || going.length_squared() > 4.),
                obliging: !wreck && !sent && o.ai_state() == AIState::Idle && o.can_move() && !o.is_disabled() && !o.status.using_ability,
            };
            crowd.widest = crowd.widest.max(half + radius);
            crowd.cells.entry(cell(body.at)).or_default().push(index);
            crowd.places.insert(o.id, index);
            crowd.bodies.push(body);
        }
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
        (lo.1..=hi.1).flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y)))
            .filter_map(|key| self.cells.get(&key)).flat_map(|bin| bin.iter().take(64))
            .map(|&i| &self.bodies[i as usize])
    }

    // Bound steering work even for an impossible spawn with hundreds
    // of bodies at one point. Keep exact collision and terrain queries
    // separate. Cycle the window by mover so one rank cannot dominate it.
    pub(super) fn rank_near(&self, me: &Body, reach: f32) -> impl Iterator<Item = &Body> {
        const WINDOW: usize = 64;
        let (lo, hi) = (cell(me.at - reach), cell(me.at + reach));
        let seed = me.id.0 as usize;
        (lo.1..=hi.1).flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y)))
            .filter_map(|key| self.cells.get(&key))
            .flat_map(move |rows| {
                let start = if rows.len() > WINDOW { seed % rows.len() } else { 0 };
                rows[start..].iter().chain(&rows[..start]).take(WINDOW)
            })
            .map(|&i| &self.bodies[i as usize])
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
    fn standing(&self, at: Vec2, radius: f32, but: ObjectId) -> bool {
        self.near(at, radius + self.widest).any(|b| b.id != but && !b.moving && !b.man
            && [b.half, -b.half].iter().any(|h| (b.at + b.axis * *h).distance(at) < b.radius + radius))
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
        let bound = me.half + peer.half + reach + travel * (1. + peer.going.length() / pace);
        if to.length_squared() > bound * bound { return; }
        // When parking, clip against actual box corners. Through traffic
        // uses the rounded prediction and still sweeps the exact hull.
        let parking = me.man && !peer.man && !peer.moving
            && !passage_goal.is_some_and(|goal| goal.distance_squared(peer.at) > 90. * 90.);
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
                heading.contact(to, peer, reach, me.half > 0.)
            };
            let contact = first * pace;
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
        let velocity = o.movement.velocity.xz();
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
        let clear = |i: usize| {
            if i == 0 { return true; }
            let dir = directions[i];
            let run = free[i].min(most).max(me.half + me.radius);
            let to = from + Vec3::new(dir.x, 0., dir.y) * run;
            if me.man { grid.solid_contact(from, to, false).is_none() }
            else { grid.steering_contact(from, to, dir, Vec2::new(me.half + me.radius, me.radius), o.crusher_level > 0).is_none() }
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

impl Sight<'_> {
    /// None if he has to look again when it is his turn.
    fn course(&self, crowd: &Crowd, o: &Object, want: Vec3, left: f32) -> Option<Plan> {
        let me = *crowd.bodies.get(*crowd.places.get(&o.id)? as usize)?;
        let mut want = want.xz().try_normalize()?;
        // In a mass infantry battle the pressure field already accounts
        // for crossing and opposing streams. A separate fifteen-heading
        // search per soldier is only useful near hulls, gaps and goals.
        if me.man && left > 16. && !crowd.foot.is_empty()
            && !crowd.mixed.contains(&cell(me.at))
            && !crowd.bays.contains_key(&me.id) && !crowd.leads.contains_key(&me.id)
            && !crowd.queue.contains_key(&me.id)
            && (crowd.bodies.len() >= 512 || (left > 28. && o.ai_state() == AIState::AttackMoving
                && crowd.cells.get(&cell(me.at)).is_some_and(|ids| ids.len() >= 8)))
            && let Some(v) = crowd.foot_course(&me, want)
        {
            let v = Vec3::new(v.x, 0., v.y);
            return Some(Plan { course: Some(Course {
                heading: v.normalize_or_zero(),
                speed_limit: o.effective_max_speed() * v.length(),
            }), ..Plan::default() });
        }
        let mut left = left;
        let mut plan = Plan::default();
        let waits = crowd.bays.contains_key(&me.id);
        if let Some(bay) = crowd.bays.get(&me.id) {
            let to = *bay - me.at;
            left = to.length();
            if left < 8. { plan.course = Some(Course { heading: Vec3::new(me.axis.x, 0., me.axis.y), speed_limit: 0. });
            return Some(plan); }
            want = to / left;
        }
        let led = crowd.leads.get(&me.id).and_then(|p| (*p - me.at).try_normalize());
        if let Some(way) = led { want = way; }
        let at = o.get_position().xz();
        if !me.man && left < 0.35 * (me.half + me.radius) && want.dot(me.axis) < 0.7 && !o.movement.has_next_path_node()
            && o.requested_destination.is_some_and(|to| self.room.bound_for(me.id, to.xz())) {
            plan.content = true;
        }
        let pace = o.effective_max_speed().min(o.desired_speed.max(1.)).max(4.);
        let look = if me.man { (pace * 1.6).clamp(14., 45.) } else { (pace * 2.2).clamp(45., 120.) };
        let look = look.min(left.max(me.half + me.radius));
        let mut search = HeadingSearch::new(crowd, &me, want, pace, look);
        // A moving friendly pedestrian only slows a chassis at a one-lane
        // approach. In an open field this pair cannot affect any heading.
        let mut narrow = None;
        // A man who has been stuck for a while squeezes past his own, or two
        // streams meeting in a narrow place would wait for each other for good.
        // Route retries are reserved for player orders. A neutral or
        // scripted mover can still be wedged and needs the same local
        // clearance recovery without reissuing its destination.
        let stalled = o.standstill.1 >= Object::IMPATIENT || self.room.stalled(me.id, self.frame);
        let wedged = me.man && stalled;
        // Nose to nose with nobody giving way, both back out to the same hand
        // and pass as closely as it takes.
        let fed_up = !me.man && !waits && !crowd.queue.contains_key(&me.id) && me.going.length_squared() < 4.
            && stalled;
        let passage_goal = o.requested_destination.filter(|_| me.man && o.ai_state() == AIState::Moving)
            .map(|p| p.xz());
        for peer in crowd.rank_near(&me, look + me.half + me.radius + crowd.widest + 20.) {
            if peer.id == me.id || peer.layer != me.layer { continue; }
            let soft = me.has_friendly_walker(peer);
            let crosses = soft && peer.moving && !peer.obliging;
            if crosses && !*narrow.get_or_insert_with(|| {
                self.room.gaps.iter().any(|gap| gap.within_approach(at))
            }) {
                continue;
            }
            let to = peer.at - at;
            let ahead = to.dot(want);
            let span = me.half + me.radius + peer.half + peer.radius;
            if ahead < -0.3 * me.half || to.length_squared() > (look + span + 20.).powi(2) { continue; }
            // Men walk between their own. Nobody needs a wide berth.
            let reach = me.radius + peer.radius + if fed_up { 0.2 } else if me.man && peer.man { 0.5 } else if peer.moving { 2.5 } else { 1.5 };
            if wedged && peer.man && peer.moving && peer.owner == me.owner { continue; }
            // Colleagues at a dock squeeze by when they cannot get around.
            if me.owner.is_some() && peer.owner == me.owner
                && (stalled || to.length_squared() < (me.radius + peer.radius).powi(2))
                && self.objects.get(&peer.id).is_some_and(|other| o.works_beside(other)) { continue; }
            // Nobody drives around men he can run over, or waits for them.
            if !me.man && peer.man && peer.owner != me.owner && o.rams()
                && let Some(man) = self.objects.get(&peer.id)
                && (self.rams?)(o, man) { continue; }
            let mut patience = look;
            if soft && peer.obliging {
                // He will have stepped aside by then.
                patience = 0.35 * pace;
            } else if peer.moving {
                let speed = peer.going.length();
                let course = if speed > 1. { peer.going / speed } else { peer.axis };
                let along = if speed > 1. || !crowd.bays.contains_key(&peer.id) { course.dot(want) } else { 1. };
                if !me.man && peer.man { patience = 0.12 * pace; }
                else if me.man == peer.man && along.abs() < 0.8 {
                    // Whoever is there sooner has the crossing. Both must come
                    // to the same answer, also when it is a tie, or they would
                    // swerve the same way and lock together.
                    let across = want.perp_dot(course);
                    let mine = to.perp_dot(course) / across / me.going.length().max(8.);
                    let theirs = to.perp_dot(want) / across / speed.max(8.);
                    let first = if (mine - theirs).abs() < 0.25 { me.id < peer.id } else { mine < theirs };
                    if first { patience = 0.4 * pace; }
                }
            } else if let Some(other) = self.objects.get(&peer.id)
                && (wreck_response(o, other).is_some_and(|r| !matches!(r, super::contact_policy::Response::Block))
                    || (o.can_crush_or_squish(other, false) && (self.rams?)(o, other)))
            {
                continue;
            }
            search.observe(peer, to, reach, patience, passage_goal);
        }
        let free = search.distances();
        let best = search.choose(crowd, self.grid, o, &free, fed_up);
        let dir = search.directions[best];
        let turn = crowd.fan[best].2;
        // Hulls are asked only when there is no decent way around them.
        let boxed = turn.abs() > 0.7 || free[best] < 0.45 * look;
        // Only those with somewhere to go may ask. Stepping aside and going
        // back is done around the others, or it would never end.
        let errand = o.movement_yield.is_moving_away();
        // A man wedged between parked hulls knocks on the armour.
        for (way, id, man) in search.asked {
            if errand { break; }
            if (man && !me.man && way < pace * 1.5) || (boxed && (me.man == man || wedged) && way < look) {
                plan.asked.push((id, want));
            }
        }
        let clearance = crowd.queue.get(&me.id).map_or(free[best], |room| free[best].min(*room));
        if clearance < if me.man { 0.8 } else { 2. } {
            // At zero speed the contact pass has no step to slide along
            // a vehicle. After a real stall try a short, swept step. A
            // queue or a reserved bay must still be respected.
            let can_probe = !errand && !waits && led.is_none()
                && !crowd.queue.contains_key(&me.id);
            let ahead = Vec3::new(want.x, 0., want.y);
            let hold = Course { heading: Vec3::new(me.axis.x, 0., me.axis.y), speed_limit: 0. };
            plan.course = Some(if can_probe && wedged {
                Course { heading: ahead, speed_limit: pace * 0.4 }
            } else if can_probe && fed_up && left > 2. * (me.half + me.radius)
                && o.standstill.1 >= 90
                && let Some(lane) = crowd.rank_course(o, ahead)
            {
                // Several stopped hulls can each predict that every way
                // out is occupied. Try the formation's passing side at a
                // crawl. Grid clearance and the swept hull still veto it.
                let heading = lane.normalize_or_zero();
                let radii = Vec2::new(me.half + me.radius, me.radius);
                let end = o.get_position() + heading * radii.x;
                if self.grid.steering_contact(o.get_position(), end, heading.xz(), radii, o.crusher_level > 0).is_none() {
                    Course { heading, speed_limit: pace * 0.2 }
                } else {
                    hold
                }
            } else {
                hold
            });
            return Some(plan);
        }
        let headway = if me.man { 0.3 } else { 0.5 };
        let limit = if clearance >= look * 0.98 { f32::INFINITY } else { clearance / headway };
        // Brake for pedestrians in a one-lane approach. In open terrain
        // soldiers already steer around the predicted path of the hull.
        // Braking there lets them catch the vehicle they just avoided.
        let in_traffic = search.crossing & (1 << best) != 0;
        let limit = if in_traffic { limit.min(0.4 * pace) } else { limit };
        plan.course = (best != 0 || limit.is_finite() || waits || led.is_some()).then(|| Course { heading: Vec3::new(dir.x, 0., dir.y), speed_limit: limit });
        Some(plan)
    }
}

impl GameLogic {
    pub(super) fn fellow_travellers(&self, a: ObjectId, b: ObjectId) -> bool {
        let (Some(a), Some(b)) = (self.objects.get(&a), self.objects.get(&b)) else { return false };
        a.owner_player_id == b.owner_player_id
            && GroundRole::active(a).is_some() && GroundRole::active(b).is_some()
    }

    /// A bend in the road is no place to be reached: once the way beyond it
    /// is clear, it is left aside. Otherwise all would queue for one spot.
    pub(super) fn cut_corners(&mut self, ids: &[ObjectId]) {
        for id in ids {
            let Some(o) = self.objects.get(id).filter(|o| o.movement.has_next_path_node() && GroundRole::active(o).is_some()
                && o.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8) else { continue };
            // A retry may have deliberately routed around parked armor.
            // Preserve its bends until the unit is moving freely again.
            if self.fieldcraft.room.stalled(*id, self.frame) { continue; }
            let man = o.is_kind_of(KindOf::Infantry);
            let at = o.get_position();
            let m = &o.movement;
            let (Some(node), Some(next)) = (m.current_path_position(), {
                let mut ahead = m.path_cursor;
                ahead.advance(&m.path);
                ahead.current().and_then(|i| m.path.node(i))
            }) else { continue };
            // Bends on and before a bridge lead onto it.
            if m.path.nodes().iter().any(|n| n.layer.is_some_and(|l| l != o.pathfind_layer)) { continue; }
            let near = node.xz().distance(at.xz());
            if near > if man { 40. } else { 60. } { continue; }
            let next = next.position;
            let grid = &self.pathfinding_system.grid;
            // Whoever is still in the yard of his factory leaves by the door.
            if grid.is_static_blocked(grid.world_to_grid(at)) { continue; }
            let clear = if man { grid.solid_contact(at, next, false).is_none() } else {
                let shape = o.geometry_info();
                let Some(way) = (next - at).xz().try_normalize() else { continue };
                grid.steering_contact(at, next, way, Vec2::new(shape.major_radius, shape.minor_radius), o.crusher_level > 0).is_none()
            };
            if !clear { continue; }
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
            let height = o.get_position().y;
            let surfaces = if o.locomotor_surfaces == 0 { generals_sim::pathfinding::SURFACE_GROUND } else { o.locomotor_surfaces };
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
                    let cell = grid.world_to_grid(at);
                    grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, false)
                        && grid.solid_contact(Vec3::new(body.at.x, height, body.at.y), at, false).is_none()
                        // His nose has to fit as well.
                        && (body.man || [1., -1.].iter().all(|side| {
                            let edge = p + want.perp() * *side * (body.half + body.radius);
                            grid.cell_passable_for(grid.world_to_grid(Vec3::new(edge.x, height, edge.y)), surfaces, false)
                        }))
                        && !crowd.standing(p, body.radius, id)
                });
            let Some(spot) = spot else { continue };
            self.fieldcraft.room.ask(id, post.unwrap_or(body.at), now);
            self.stroll(id, from, spot);
            // He is under way now: the next one asking sees him go.
            crowd.bodies[i as usize].at = spot;
        }
    }

    /// A few steps on his own account, without disturbing what he is there for.
    pub(in crate::game_logic) fn stroll(&mut self, id: ObjectId, by: ObjectId, to: Vec2) -> bool {
        let Some(from) = self.objects.get(&id).map(|o| o.get_position()) else { return false };
        let to = Vec3::new(to.x, from.y, to.y);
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
