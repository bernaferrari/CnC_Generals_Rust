//! Continuous contact checks before publishing a locomotor or inertial step.
use generals_game_domain::math::PortableMath as _;
use super::super::*;
use super::contact_policy::{
    ContactPhase, GroundRole, Response, TravelRules, collidable, mobile, separate_traffic,
    solid_pair,
};
use generals_sim::pathfinding::PathfindLayerEnum;
use generals_sim::time::{LOGIC_FRAMES_PER_SECOND, LOGIC_FRAME_TIMESTEP};

use super::contact_geometry::{Hull, TrafficShape};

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

// When a tick would skip an entire destructible body, keep one actual
// overlapping pose for the normal partition callbacks. They own damage,
// allegiance, the direction of fall, stumps and FX. Keep momentum so the
// vehicle can continue on the next tick.
fn crossing_pose(
    o: &Object,
    other: &Object,
    travel: Vec3,
    enter: f32,
    phase: ContactPhase,
) -> Option<f32> {
    use super::collide_dispatch::{host_geom_collides_at_pos, host_object_collide_geom};
    let flat = travel.with_y(0.);
    let len_sq = flat.length_squared();
    if len_sq < 0.01 {
        return None;
    }
    let from = o.get_position();
    let closest = (other.get_position() - from).dot(flat) / len_sq;
    if closest <= enter || closest >= 1. {
        return None;
    }
    let (shape, angle) = host_object_collide_geom(o);
    if host_geom_collides_at_pos(from + travel, shape, angle, other).is_some() {
        return None;
    }
    // SquishCollide and ToppleUpdate need an approaching vehicle.
    // CrushDie instead tests that the vehicle passed the center.
    let t = if matches!(phase, ContactPhase::Approach) {
        closest - (closest - enter) * 0.2
    } else {
        closest + (closest - enter).min(1. - closest) * 0.05
    };
    host_geom_collides_at_pos(from + travel * t, shape, angle, other).map(|_| t)
}

// An intermediate contact can shorten a step without blocking the mover.
// Never infer obstruction from distance or a change in velocity.
#[derive(Debug, PartialEq)]
pub(super) struct TravelStep {
    pub(super) end: Vec3,
    pub(super) velocity: Vec3,
    blocked: bool,
}

impl TravelStep {
    fn free(end: Vec3, velocity: Vec3) -> Self {
        Self {
            end,
            velocity,
            blocked: false,
        }
    }

    fn stop(&mut self, from: Vec3, fraction: f32, normal: Vec3) {
        let delta = self.end - from;
        self.end = from + delta * (fraction - 0.01 / delta.length()).max(0.);
        self.velocity -= normal * self.velocity.dot(normal).min(0.);
        self.blocked = true;
    }
}

// Previous segments are valid only for the current integration pass. Index
// their midpoints so a crossing can be found even after both actors leave
// the shared partition cell. No persistent state or replay ordering changes.
#[derive(Default)]
pub(in crate::game_logic) struct TravelPass {
    pub(super) crowd: super::crowd::Crowd,
    walker_cells: WalkerCells,
    // Consecutive ranks with identical remaining displacement share the
    // exact leg geometry. No position, collision or arrival is inherited.
    // Direct-mapped so interleaved ranks can reuse results without a
    // heap allocation or changing any driver's collision priority.
    legs: [Option<(Vec3, Vec3, f32, f32)>; 16],
    strides: [Option<Stride>; 16],
    bands: std::collections::BTreeMap<i32, std::collections::BTreeMap<i32, TraceCell>>,
    segments: Vec<Segment>,
    // Only vehicles need the additional turret hulls.
    vehicles: Vec<TrafficShape>,
    widest: Vec3,
    // An ordinary pedestrian step uses local separation against walking
    // peers. Keep fast and mixed segments available for continuous contact.
    has_solid_trace: bool,
}

/// At normal speed walkers separate from each other and yield to vehicles.
/// Cache the remaining blockers once per pass, including in mixed cells.
/// Membership changes invalidate the list. Fast movement always uses the
/// full sweep and pending moves still have their live bounds checked.
#[derive(Default)]
pub(super) struct WalkerCells {
    residual: game_engine::common::fast_hash::FxHashMap<(usize, Exclusion), Residual>,
    ranks: game_engine::common::fast_hash::FxHashMap<usize, (u32, u32, u8)>,
}

use crate::game_logic::partition_manager::CellOccupant;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Exclusion {
    Walkers,
    Rank(u32, u8),
    Shove(u32),
}

#[derive(Default)]
struct Residual {
    stamp: Option<(u32, usize)>,
    rows: Vec<CellOccupant>,
}

impl WalkerCells {
    // Classify once even when a wall or a vehicle shares a cell with
    // infantry. The ordinary narrow phase rechecks every candidate.
    fn blockers<'a>(&'a mut self, world: &GameLogic, key: (i32, i32), rows: &'a [CellOccupant],
        exclusion: Exclusion) -> &'a [CellOccupant]
    {
        let Some((slot, generation)) = world.partition_manager.admission_stamp(key.0, key.1)
            else { return rows };
        let list = self.residual.entry((slot, exclusion)).or_default();
        let stamp = Some((generation, rows.len()));
        if list.stamp != stamp {
            list.rows.clear();
            list.rows.extend(rows.iter().filter(|row| {
                let Some(b) = world.objects.get(&ObjectId(row.id)) else { return true };
                match exclusion {
                    Exclusion::Walkers => GroundRole::of(b) != Some(GroundRole::Walker)
                        || b.is_kind_of(KindOf::Structure) || b.is_kind_of(KindOf::Hulk),
                    Exclusion::Rank(owner, layer) => world.rank_group(b) != Some((owner, layer)),
                    Exclusion::Shove(owner) => b.owner_player_id != Some(owner)
                        || GroundRole::active(b) != Some(GroundRole::Vehicle),
                }
            }).copied());
            list.stamp = stamp;
        }
        &list.rows
    }

    // Cache an all-friendly cell only for this pass. Registration of
    // another actor invalidates the stamp. Previously processed ranks
    // can move from marching to parked without ceasing to share space.
    pub(super) fn ranks_only(
        &mut self, world: &GameLogic, mover: &Object, key: (i32, i32),
        rows: &[crate::game_logic::partition_manager::CellOccupant],
    ) -> bool {
        let Some(owner) = mover.owner_player_id else { return false };
        if rows.len() > 32 {
            return self.blockers(world, key, rows, Exclusion::Rank(owner, mover.pathfind_layer)).is_empty();
        }
        let Some((slot, generation)) = world.partition_manager.admission_stamp(key.0, key.1) else {
            return false;
        };
        let stamp = (generation, owner, mover.pathfind_layer);
        if self.ranks.get(&slot) == Some(&stamp) { return true; }
        if rows.len() < 2 || !rows.iter().all(|r| world.objects.get(&ObjectId(r.id))
            .is_some_and(|b| world.yielding_rank_peer(mover, b))) { return false; }
        self.ranks.insert(slot, stamp);
        true
    }
}

// A friendly rank already reserves space in the shared contact pass.
// Skip its entire trace list, even if another army occupies this cell.
// A fast mover, outsider or aircraft can still query all the segments.
#[derive(Default)]
struct TraceCell {
    common: [Vec<SegmentGroup>; 2],
    ranks: Vec<((u32, u8), [Vec<SegmentGroup>; 2])>,
}

impl TraceCell {
    fn add(&mut self, rank: Option<(u32, u8)>, pedestrian: bool, i: usize, mid: Vec3, extent: Vec3) {
        let groups = if let Some(key) = rank {
            let k = self.ranks.iter().position(|r| r.0 == key).unwrap_or_else(|| {
                self.ranks.push((key, Default::default()));
                self.ranks.len() - 1
            });
            &mut self.ranks[k].1
        } else {
            &mut self.common
        };
        SegmentGroup::append(&mut groups[usize::from(pedestrian)], i, mid, extent);
    }

    fn candidates(&self, skip: Option<(u32, u8)>, pedestrian: bool) -> impl Iterator<Item = &SegmentGroup> {
        // A single vehicle in another cell must not cause every pair
        // of walking traces to visit one another again.
        std::iter::once(&self.common).chain(self.ranks.iter()
            .filter(move |(rank, _)| Some(*rank) != skip)
            .map(|(_, groups)| groups))
            .flat_map(move |groups| groups.iter().take(if pedestrian { 1 } else { 2 }))
            // Sampled neighbours are fine for steering. A skipped trajectory
            // here could be the only one crossing our path this tick.
            .flatten()
    }
}

/// Four consecutive paths in one cell. Reject a whole
/// group on Z before fetching the other axes, let alone the actors. In a
/// long marching column most groups are far ahead or behind the mover.
#[derive(Default)]
struct SegmentGroup {
    mid: [glam::Vec4; 3],
    extent: [glam::Vec4; 3],
    indices: [usize; 4],
    len: usize,
}

impl SegmentGroup {
    fn append(band: &mut Vec<Self>, index: usize, mid: Vec3, extent: Vec3) {
        if band.last().is_none_or(|group| group.len == 4) {
            band.push(Self::default());
        }
        let group = band.last_mut().expect("opened a segment group");
        let lane = group.len;
        group.indices[lane] = index;
        for axis in 0..3 {
            group.mid[axis][lane] = mid[axis];
            group.extent[axis][lane] = extent[axis];
        }
        group.len += 1;
    }

    #[inline]
    fn overlaps(&self, mid: Vec3, extent: Vec3) -> impl Iterator<Item = usize> + '_ {
        use glam::Vec4;
        let outside = |axis: usize| {
            (Vec4::splat(mid[axis]) - self.mid[axis]).abs()
                .cmpgt(Vec4::splat(extent[axis]) + self.extent[axis]).bitmask()
        };
        // Use the original strict rejection (including NaN fallthrough).
        // Lowest lane first keeps tie-breaking on simultaneous hits intact.
        let mut live = ((1u32 << self.len) - 1) & !outside(2);
        if live != 0 {
            live &= !(outside(0) | outside(1));
        }
        std::iter::from_fn(move || {
            if live == 0 { return None; }
            let lane = live.trailing_zeros() as usize;
            live &= live - 1;
            Some(self.indices[lane])
        })
    }
}

/// A translation never rotates its actor. The primary sweep, any tangent
/// retries and the accepted trace all use this one footprint and turret pose.
struct SweepBody<'a> {
    actor: &'a Object,
    hull: Hull,
    role: Option<GroundRole>,
    traffic: Option<TrafficShape>,
    span: Vec3,
    stride_squared: f32,
}

struct TraceBounds {
    fast: bool,
    delta: Vec3,
    mid: Vec3,
    extent: Vec3,
    pedestrian: bool,
}

fn trace_band(x: f32) -> i32 { (x / 40.).floor() as i32 }

impl<'a> SweepBody<'a> {
    fn new(world: &GameLogic, actor: &'a Object) -> Self {
        let role = if world.motion_rules.enhanced() { GroundRole::of(actor) } else { None };
        let hull = Hull::for_traffic(actor, role);
        let traffic = (role == Some(GroundRole::Vehicle)).then(|| TrafficShape::new(hull, actor));
        let span = traffic.map_or_else(
            || Vec3::new(hull.span(Vec3::X), hull.half.y, hull.span(Vec3::Z)),
            TrafficShape::extent,
        );
        let stride_squared = (2. * hull.half.x.min(hull.half.z)).powi(2);
        Self { actor, hull, role, traffic, span, stride_squared }
    }

    /// The partition query allows for the longest barrel in the world.
    /// Most pairs only need two bodies. Reject those pairs before building
    /// a peer's oriented geometry, and reserve gun room only for armed peers.
    fn hit(&self, world: &GameLogic, other: &Object, travel: Vec3, rules: &TravelRules,
           own_bounds: &ContactBounds) -> Option<(f32, Vec3, Response)> {
        let o = self.actor;
        let wreck = self.role.and_then(|_| super::contact_policy::wreck_response(o, other));
        if wreck.is_none() && (!rules.candidate(other) || !solid_pair(o, other, world.frame)) {
            return None;
        }
        let peer_role = self.role.and_then(|_| GroundRole::of(other));
        let other_vehicle = self.traffic.is_some() && peer_role == Some(GroundRole::Vehicle);
        if self.traffic.is_some() && !own_bounds.may_touch(other)
            && !(other_vehicle && TrafficShape::has_gun(other))
        {
            return None;
        }
        let peer = Hull::for_traffic(other, peer_role);
        let (time, normal) = if matches!(wreck, Some(Response::Block)) {
            self.hull.chassis_hit(peer, travel)
        } else if wreck.is_some() {
            self.hull.hit(peer, travel)
        } else if let Some(traffic) = self.traffic
            && other.is_kind_of(KindOf::Structure) && TrafficShape::has_gun(o)
        {
            traffic.obstacle_hit(peer, travel)
        } else if let Some(traffic) = self.traffic
            && other_vehicle && !world.fellow_travellers(o.id, other.id)
            && separate_traffic(world, o, other)
        {
            traffic.hit(TrafficShape::new(peer, other), travel)
        } else {
            self.hull.hit(peer, travel)
        }?;
        Some((time, normal, wreck.unwrap_or_else(|| rules.response(world, o, other))))
    }

    fn trace(&self, end: Vec3, crowd_size: usize) -> Option<TraceBounds> {
        let start = self.actor.get_position();
        if end == start || !end.is_finite() || !start.is_finite() { return None; }
        let delta = end - start;
        let fast = delta.length_squared() > self.stride_squared;
        Some(TraceBounds {
            fast,
            delta,
            mid: self.hull.center + delta * 0.5,
            extent: self.span + delta.abs() * 0.5,
            pedestrian: crowd_size >= generals_sim::object::group_movement::MASS_ORDER
                && self.role == Some(GroundRole::Walker)
                && !fast,
        })
    }
}

struct Segment {
    id: ObjectId,
    birth: std::sync::Weak<()>,
    hull: Hull,
    vehicle: Option<usize>,
    fast: bool,
    pedestrian: bool,
    delta: Vec3,
    end: Vec3,
}

struct Stride {
    angle: f32,
    rates: generals_sim::object::locomotor_motion::LocomotorForceFacts,
    impulse: Vec3,
}

impl TravelPass {
    /// A rank with equal bearing, footing, speed and acceleration has
    /// exactly one velocity increment. A collision, slope or change of
    /// orders changes the key immediately. No unit borrows a peer's pose.
    pub(super) fn walking_impulse(
        &mut self,
        angle: f32,
        rates: generals_sim::object::locomotor_motion::LocomotorForceFacts,
    ) -> Vec3 {
        if rates.signed_goal_speed == rates.forward_speed {
            return Vec3::ZERO;
        }
        let key = angle.to_bits().wrapping_mul(0x9e37_79b9) ^ rates.forward_speed.to_bits().rotate_left(11);
        let slot = &mut self.strides[(key >> 28) as usize];
        if let Some(stride) = slot.as_ref()
            && stride.angle.to_bits() == angle.to_bits() && stride.rates == rates
        {
            return stride.impulse;
        }
        let applied = generals_sim::object::locomotor_motion::evaluate_locomotor_force_step(rates);
        let impulse = if applied == 0. { Vec3::ZERO } else {
            Vec3::new(angle.p_cos(), 0., -angle.p_sin()) * applied
        };
        *slot = Some(Stride { angle, rates, impulse });
        impulse
    }

    pub(super) fn leg_geometry(&mut self, offset: Vec3) -> (Vec3, f32, f32) {
        let hash = offset.x.to_bits().wrapping_add(offset.z.to_bits().rotate_left(13));
        let slot = &mut self.legs[(hash.wrapping_mul(0x9e37_79b9) >> 28) as usize];
        if let Some((key, direction, distance, angle)) = *slot
            && key.to_array().map(f32::to_bits) == offset.to_array().map(f32::to_bits)
        {
            return (direction, distance, angle);
        }
        let direction = offset.normalize_or_zero();
        let distance = (offset.x * offset.x + offset.z * offset.z).sqrt();
        let angle = (-direction.z).p_atan2(direction.x);
        *slot = Some((offset, direction, distance, angle));
        (direction, distance, angle)
    }

    pub(super) fn for_movers(count: usize) -> Self {
        Self {
            segments: Vec::with_capacity(count),
            ..Self::default()
        }
    }

    /// Moving participants read earlier drivers' committed poses. Restore prepends
    /// objects in archive order, so that list cannot decide right of way.
    /// Keep the usual newest-ID-first priority in both movement passes.
    /// Only exchange traffic slots, leaving all other callbacks in place.
    pub(super) fn traffic_order<'a, T, F: Fn(&T) -> ObjectId>(
        world: &GameLogic,
        entries: &'a [T],
        id: F,
    ) -> impl Iterator<Item = &'a T> + use<'a, T, F> {
        let mut slots = Vec::new();
        let mut traffic = Vec::new();
        // A fresh world's registration order is usually already descending.
        // In that case avoid all object lookups, allocation and sorting.
        if world.motion_rules.enhanced()
            && !entries.windows(2).all(|pair| id(&pair[0]).0 >= id(&pair[1]).0)
        {
            for (slot, entry) in entries.iter().enumerate() {
                let key = id(entry);
                if world.objects.get(&key).is_some_and(|actor| {
                    actor.chinook_ai.is_some() || world.can_divert(actor)
                        || super::street_traffic::steering_role(actor).is_some()
                }) {
                    slots.push(slot);
                    traffic.push((key.0, entry));
                }
            }
            traffic.sort_unstable_by_key(|&(key, _)| std::cmp::Reverse(key));
        }
        let mut ordered = slots.into_iter().zip(traffic).peekable();
        entries.iter().enumerate().map(move |(index, entry)| {
            ordered.next_if(|(slot, _)| *slot == index)
                .map_or(entry, |(_, (_, actor))| actor)
        })
    }

    /// One step, which slips along whatever it grazes instead of sticking to it.
    fn advance(&mut self, world: &GameLogic, o: &Object, to: Vec3, velocity: Vec3) -> TravelStep {
        if !world.sweeps_actor(o) { return TravelStep::free(to, velocity); }
        let body = SweepBody::new(world, o);
        let mut step = self.probe(world, &body, to, velocity);
        if step.blocked && world.motion_rules.enhanced() && GroundRole::active(o).is_some() {
            let start = o.get_position();
            let (wish, along) = ((to - start).with_y(0.), step.velocity.with_y(0.));
            let pace = velocity.with_y(0.).length();
            if pace > 0.1 && along.length() > 0.12 * pace && wish.dot(along) > 0. {
                let round = to - wish + along * (wish.length() / pace);
                let other = self.probe(world, &body, round, step.velocity);
                // The original march cleared the grid, but the new tangent
                // can point through a different cell beside the obstacle.
                // Keep the first contact if the alternative would leave the lane.
                if (other.end - start).dot(wish) > (step.end - start).dot(wish)
                    && (!o.checks_ground_path(world.frame)
                        || world.pathfinding_system.grid
                            .ground_step_clear(o, start, other.end))
                {
                    step = other;
                }
            }
            // A head-on foot contact can erase the entire forward step.
            // Once progress stalls, feel for an open shoulder. Hold the
            // same hand through the turn and sweep the alternative too.
            if o.standstill.1 >= 9 && o.ai_state() == AIState::Moving
                && GroundRole::of(o) == Some(GroundRole::Walker)
                && o.pathfind_layer == PathfindLayerEnum::Ground as u8
                && (step.end - start).with_y(0.).length_squared() < 0.09 * wish.length_squared()
                && let Some(forward) = wish.try_normalize()
            {
                let side = Vec3::new(-forward.z, 0., forward.x);
                for sign in [1., -1.] {
                    let heading = side * sign;
                    let next = start + heading * wish.length();
                    let grid = &world.pathfinding_system.grid;
                    if !grid.is_valid_pos(grid.world_to_grid(next)) || !grid.ground_step_clear(o, start, next) {
                        continue;
                    }
                    let probe = self.probe(world, &body, next, (heading * pace).with_y(velocity.y));
                    if (probe.end - start).dot(heading) > 0.7 * wish.length() {
                        step = probe;
                        break;
                    }
                }
            }
        }
        // A deflection or stop can shorten a fast step to a walking stride.
        // Reserve only the segment actually committed.
        if let Some(trace) = self.trace(world, &body, step.end) {
            self.leave_trace(world, &body, step.end, trace);
        }
        step
    }

    fn trace(&self, world: &GameLogic, body: &SweepBody<'_>, end: Vec3) -> Option<TraceBounds> {
        if !world.motion_rules.enhanced() || !body.actor.is_alive() || !mobile(body.actor) {
            return None;
        }
        body.trace(end, self.crowd.places.len())
    }

    fn probe(&mut self, world: &GameLogic, body: &SweepBody<'_>, to: Vec3, velocity: Vec3) -> TravelStep {
        let o = body.actor;
        let mut step = world.divert_flight(o, to, velocity).unwrap_or_else(|| {
            world.sweep_geometry_in_pass(body, to, velocity, world.flight_owner(o), Some(&mut self.walker_cells), false)
        });
        let Some(TraceBounds { mid, extent, delta, pedestrian, fast }) = self.trace(world, body, step.end) else {
            return step;
        };
        if pedestrian && !self.has_solid_trace { return step; }
        let hull = body.hull;
        let traffic = body.traffic;
        let start = o.get_position();
        let range = extent + self.widest;
        let mut first = 1.;
        let mut normal = Vec3::ZERO;
        // A step longer than a body width can clear the other unit entirely
        // before formation spacing gets a chance to resolve an overlap.
        let ranks = !fast && world.fieldcraft.room.marching(o);
        let skip = o.owner_player_id.filter(|_| ranks).map(|owner| (owner, o.pathfind_layer));
        // Range both axes. A single X band may contain a whole column.
        // Sparse ranges also bound the search for unusually fast movers.
        let columns = self.bands.range(trace_band(mid.x - range.x)..=trace_band(mid.x + range.x));
        for (_, segments) in columns.flat_map(|(_, column)| {
            column.range(trace_band(mid.z - range.z)..=trace_band(mid.z + range.z))
        }) {
            for index in segments.candidates(skip, pedestrian).flat_map(|group| group.overlaps(mid, extent)) {
                let prev = &self.segments[index];
                if pedestrian && prev.pedestrian { continue; }
                let Some(other) = world.objects.get(&prev.id) else {
                    continue;
                };
                if !std::ptr::eq(
                    prev.birth.as_ptr(),
                    std::sync::Arc::as_ptr(&other.visual_draw_identity_token),
                ) || other.get_position() != prev.end
                    || (ranks && !prev.fast && world.yielding_rank_peer(o, other))
                    || !solid_pair(o, other, world.frame)
                    || !separate_traffic(world, o, other)
                    || (!fast && !prev.fast && super::contact_policy::shoulders_aside(o, other))
                {
                    continue;
                }
                // Compare positions at the same fractional tick. A spatial
                // intersection alone must not stop a later arrival.
                let mut check = |hull: Hull, peer: Hull| {
                    let Some((t, n)) = hull.hit(peer, delta - prev.delta) else {
                        return;
                    };
                    let (stop, n) = if n.dot(prev.delta) > 0. {
                        hull.hit_corridor(peer, delta, prev.delta)
                            .unwrap_or((0., n))
                    } else {
                        (t, n)
                    };
                    if stop < first {
                        first = stop;
                        normal = n;
                    }
                };
                // Friends lift their guns over each other.
                if let (Some(a), Some(vehicle), false) = (traffic, prev.vehicle, world.fellow_travellers(o.id, other.id)) {
                    for (left, right) in a.pairs(self.vehicles[vehicle]) {
                        check(left, right);
                    }
                } else {
                    check(hull, prev.hull);
                }
            }
        }
        if first < 1. {
            step.stop(start, first, normal);
        }
        step
    }

    /// Those who move later this tick must not cross the way just taken.
    fn leave_trace(&mut self, world: &GameLogic, body: &SweepBody<'_>, end: Vec3, trace: TraceBounds) {
        let TraceBounds { delta, mid, extent, pedestrian, fast } = trace;
        let o = body.actor;
        self.widest = self.widest.max(extent);
        let rank = if fast { None } else { world.rank_group(o) };
        self.bands.entry(trace_band(mid.x)).or_default().entry(trace_band(mid.z)).or_default()
            .add(rank, pedestrian, self.segments.len(), mid, extent);
        let vehicle = body.traffic.map(|shape| {
            self.vehicles.push(shape);
            self.vehicles.len() - 1
        });
        self.has_solid_trace |= !pedestrian;
        self.segments.push(Segment {
            fast,
            pedestrian,
            id: o.id,
            birth: std::sync::Arc::downgrade(&o.visual_draw_identity_token),
            hull: body.hull,
            vehicle,
            delta,
            end,
        });
    }
}

impl GameLogic {
    fn flight_owner(&self, o: &Object) -> Option<ObjectId> {
        self.heli_takeoff_or_landing
            .motion(o.id)
            .map(|m| m.airfield_id)
            .or_else(|| {
                (o.jet_ai.takeoff_in_progress
                    || o.jet_ai.landing_in_progress
                    || o.jet_ai.taxi_to_takeoff
                    || o.jet_ai.rtb_landing_phase != 0)
                    .then_some(o.producer_id)
                    .flatten()
            })
    }

    // A controlled approach still sweeps against outsiders. Only free
    // pilots may divert or receive a second, passive course correction.
    pub(super) fn can_divert(&self, o: &Object) -> bool {
        super::contact_policy::free_flight(o)
            && self.flight_owner(o).is_none()
            && o.shock.stun_frames == 0
            && !self.authored_paradrop_owns_motion(o.id, o)
    }

    fn sweeps_actor(&self, o: &Object) -> bool {
        collidable(o, self.frame)
            && !o.is_kind_of(KindOf::Projectile)
            && !o.is_physics_held()
            // Off-grid navigation (e.g. ChinookAIUpdate.cpp:141) does
            // not make a flying cabin intangible. Explicit collision
            // exemptions and controlled pads still have their own rules.
            && (!o.allow_invalid_position
                || super::contact_policy::free_flight(o)
                || (self.motion_rules.enhanced() && o.chinook_ai.is_some() && o.precise_z_pos)
                || self.flight_owner(o).is_some())
            && !self.authored_paradrop_owns_motion(o.id, o)
    }

    fn flight_displacement(&self, peer: &Object) -> Vec3 {
        // The locomotor may have already consumed this tick's horizontal
        // step. Forecast a complete step while keeping the predicted height.
        let mut motion = peer.motion_destination(self.frame) - peer.get_position();
        // Braking still advances along the route, even at zero forward
        // speed. Predict the same minimum step as advance_chassis.
        if peer.is_braking && let Some(target) = peer.movement.target_position {
            let from = peer.get_position();
            motion = (peer.braking_cheat_step(from, target, LOGIC_FRAME_TIMESTEP) - from).with_y(motion.y);
        } else if peer.horizontal_stepped_frame.is_some() {
            motion = peer.velocity_per_tick().with_y(motion.y);
        }
        motion
    }

    // Reserve both the maneuver and its exit against stationary hulls
    // and predicted traffic. Only pilots with a conflict need this scan.
    fn flight_path_clear(
        &self,
        o: &Object,
        rise: Vec3,
        exit: Vec3,
        ticks: f32,
        pass_ticks: f32,
    ) -> bool {
        let hull = Hull::of(o);
        let mut high = hull;
        high.center += rise;
        self.objects.registered().all(|(_, peer)| {
            let aircraft = peer.is_kind_of(KindOf::Aircraft);
            if !(aircraft || peer.is_kind_of(KindOf::Structure)) || !solid_pair(o, peer, self.frame)
            {
                return true;
            }
            let mut body = Hull::of(peer);
            // Reserve space occupied now as well as predicted intersections.
            if hull.hit(body, rise).is_some() || high.hit(body, exit).is_some() {
                return false;
            }
            if !aircraft {
                return true;
            }
            let motion = self.flight_displacement(peer);
            if !motion.is_finite() || hull.hit(body, rise - motion * ticks).is_some() {
                return false;
            }
            body.center += motion * ticks;
            high.hit(body, exit - motion * pass_ticks).is_none()
        })
    }

    // Predict one encounter at a time. A formation flying together has
    // no closing velocity. On a head-on course each pilot keeps right.
    fn divert_flight(&self, o: &Object, to: Vec3, velocity: Vec3) -> Option<TravelStep> {
        if !self.motion_rules.enhanced()
            || !self.can_divert(o)
            || !self.sweeps_actor(o)
        {
            return None;
        }
        let from = o.get_position();
        let delta = to - from;
        let speed = delta.with_y(0.).length();
        if !delta.is_finite() || speed < 0.001 {
            return None;
        }
        let forward = delta.with_y(0.) / speed;
        let right = forward.cross(Vec3::Y);
        let hull = Hull::of(o);
        // Bound the partition query even for large scripted strides.
        let horizon = (100. / speed).clamp(1., 15.);
        let reach = Vec3::splat(speed * horizon * 2. + (hull.half.x * hull.half.x + hull.half.z * hull.half.z).sqrt());
        let mut first = None;
        self.partition_manager
            .visit_distinct_sweep_candidates(from - reach, from + reach, |id| {
                let Some(peer) = self.objects.get(&ObjectId(id)) else {
                    return;
                };
                if !peer.is_kind_of(KindOf::Aircraft)
                    || !peer.is_above_terrain()
                    || !solid_pair(o, peer, self.frame)
                {
                    return;
                }
                let other = Hull::of(peer);
                let offset = other.center - hull.center;
                if offset.dot(forward) <= 0. {
                    return;
                }
                let motion = self.flight_displacement(peer);
                let relative = (delta - motion) * horizon;
                if !relative.is_finite() || offset.dot(relative) <= 0. {
                    return;
                }
                let Some((time, _)) = hull.hit(other, relative) else {
                    return;
                };
                if first.is_none_or(|(t, key, _, _)| (time, id) < (t, key)) {
                    let miss = offset - relative * time;
                    let side = if miss.dot(right) > 0.01 {
                        -right
                    } else {
                        right
                    };
                    first = Some((time, id, side, other));
                }
            });
        let (time, id, side, other) = first?;
        let width = hull.span(side) + other.span(side);
        let turn = (width / (speed * (time * horizon).max(1.))).min(0.95);
        let heading = forward * (1. - turn * turn).sqrt();
        for lateral in [side, -side] {
            let direction = heading + lateral * turn;
            let end = from + (direction * speed).with_y(delta.y);
            let v = (direction * velocity.with_y(0.).length()).with_y(velocity.y);
            let step = self.sweep_travel(o, end, v);
            let ticks = (time * horizon).max(1.);
            if !step.blocked
                && self.flight_path_clear(o, (end - from) * ticks, Vec3::ZERO, ticks, 0.)
            {
                return Some(step);
            }
        }
        // Only one pilot climbs in a pinch. Never descend toward terrain
        // or feed a persistent upward impulse into the altitude controller.
        if o.id.0 > id && delta.y >= 0. {
            let mut lift = (speed * 0.35).min(hull.half.y * 0.25);
            if o.speed_limit_z > 0. {
                lift = lift.min(o.speed_limit_z);
            }
            let height = other.center.y + other.half.y - (hull.center.y - hull.half.y) + 0.1;
            let distance = (other.center - hull.center).dot(forward)
                + hull.span(forward)
                + other.span(forward);
            if lift > 0.
                && height > 0.
                && self.flight_path_clear(
                    o,
                    Vec3::Y * height,
                    forward * distance,
                    height / lift,
                    distance / speed,
                )
            {
                return Some(self.sweep_travel(o, from + Vec3::Y * lift.min(height), velocity));
            }
        }
        // Keep enough room to react next frame while the other pilot clears.
        // Leave the vertical controller alone and retain the ordinary sweep.
        let yield_scale = (time * horizon * 0.25).min(0.75);
        let end = from + (delta * yield_scale).with_y(delta.y);
        Some(self.sweep_travel(o, end, (velocity * yield_scale).with_y(velocity.y)))
    }

    // The same short downward probe supplies support to physics and the
    // landing animation. Only an actual roof contact counts, never an
    // arbitrary building somewhere above the actor or a passing aircraft.
    pub(in crate::game_logic) fn contact_floor(&self, o: &Object, pos: Vec3, terrain: f32) -> f32 {
        if pos.y <= terrain + 0.05 || !collidable(o, self.frame) {
            return terrain;
        }
        let mut body = Hull::of(o);
        body.center += pos - o.get_position() + Vec3::Y * 0.06;
        let r = Vec3::splat((body.half.x * body.half.x + body.half.z * body.half.z).sqrt());
        let owner = self.flight_owner(o);
        let mut support = terrain;
        self.partition_manager
            .visit_sweep_candidates(pos - r, pos + r, |id| {
                let Some(other) = self.objects.get(&ObjectId(id)) else {
                    return;
                };
                if Some(other.id) == owner
                    || !other.is_kind_of(KindOf::Structure)
                    || !solid_pair(o, other, self.frame)
                {
                    return;
                }
                if let Some((t, _)) = body.hit(Hull::of(other), -Vec3::Y * 0.12) {
                    support = support.max(pos.y + 0.06 - t * 0.12);
                }
            });
        support
    }

    pub(super) fn sweep_travel(&self, o: &Object, to: Vec3, velocity: Vec3) -> TravelStep {
        if !self.sweeps_actor(o) {
            return TravelStep::free(to, velocity);
        }
        self.sweep_geometry(o, to, velocity, self.flight_owner(o))
    }

    /// A crowd coming apart. Friends in it all give way in the same tick, so
    /// they must not hold each other in place. Walls and enemies still do.
    pub(super) fn sweep_correction(&self, o: &Object, to: Vec3, cells: &mut WalkerCells) -> TravelStep {
        if !self.sweeps_actor(o) {
            return TravelStep::free(to, Vec3::ZERO);
        }
        let shove = GroundRole::of(o) == Some(GroundRole::Vehicle);
        self.sweep_geometry_in_pass(&SweepBody::new(self, o), to, Vec3::ZERO, self.flight_owner(o), Some(cells), shove)
    }

    pub(super) fn sweep_geometry(
        &self,
        o: &Object,
        to: Vec3,
        velocity: Vec3,
        owner: Option<ObjectId>,
    ) -> TravelStep {
        self.sweep_geometry_in_pass(&SweepBody::new(self, o), to, velocity, owner, None, false)
    }

    // Friendly ranks resolve their spacing together, once, in the
    // partition. Individual hard stops here would lock two streams together.
    fn rank_group(&self, o: &Object) -> Option<(u32, u8)> {
        let owner = o.owner_player_id?;
        (GroundRole::active(o).is_some() && !o.is_kind_of(KindOf::Structure)
            && !o.is_kind_of(KindOf::Hulk) && self.fieldcraft.room.in_rank(o))
            .then_some((owner, o.pathfind_layer))
    }

    pub(super) fn yielding_rank_peer(&self, o: &Object, other: &Object) -> bool {
        o.owner_player_id.is_some_and(|owner| self.rank_group(other) == Some((owner, o.pathfind_layer)))
    }

    fn sweep_geometry_in_pass(
        &self,
        body: &SweepBody<'_>,
        to: Vec3,
        velocity: Vec3,
        owner: Option<ObjectId>,
        cells: Option<&mut WalkerCells>,
        shoved: bool,
    ) -> TravelStep {
        let o = body.actor;
        let from = o.get_position();
        let travel = to - from;
        if !travel.is_finite() || travel == Vec3::ZERO {
            return TravelStep::free(to, velocity);
        }
        let airborne = from.y > o.ground_height + 0.05;
        let ground = body.role;
        if ground.is_none()
            && owner.is_none()
            && !airborne
            && o.pathfind_layer != PathfindLayerEnum::Ground as u8
        {
            return TravelStep::free(to, velocity);
        }
        let hull = body.hull;
        let size = (hull.half.x * hull.half.x + hull.half.z * hull.half.z).sqrt();
        // Slow drivers still need to see parked vehicles. The segment
        // pass only records bodies that actually moved this tick.
        // Reserve stationary footprints when a full body could be skipped.
        let fast = mobile(o) && travel.length_squared() > body.stride_squared;
        let margin = if ground.is_some()
            || (self.motion_rules.enhanced() && o.is_kind_of(KindOf::Aircraft))
        {
            self.partition_manager.sweep_cell_margin()
        } else {
            0.
        };
        let ranks = !fast && ground.is_some() && self.fieldcraft.room.marching(o);
        let own = if body.traffic.is_some() && TrafficShape::has_gun(o) {
            body.span.with_y(0.).length()
        } else { size };
        let size = if body.traffic.is_some() {
            own + self.max_gun_reach.max(TrafficShape::EXTRA_REACH)
        } else { own };
        let mid = from + travel * 0.5;
        let half_step = travel.with_y(0.).length() * 0.5;
        let bounds = ContactBounds { position: mid, radius: size + half_step };
        let own_bounds = ContactBounds { position: mid, radius: own + half_step };
        let rules = TravelRules::new(o, airborne, owner.is_some(), fast, ground);
        let mut event_time = 1.0_f32;
        let mut earliest = 1.0_f32;
        let mut normal = Vec3::ZERO;
        let mut first_id = u32::MAX;
        // A footprint can span several partition cells. Keep first-visit
        // order for contact ties without sorting or allocating per mover.
        // A collision in this tiny table simply repeats the narrow test.
        let mut seen = [None; 64];
        // Walk the capsule around the path so diagonal sweeps scale with
        // length. The margin covers partially registered hull tips.
        let capsule_radius = size + margin;
        let partition = &self.partition_manager;
        let exclusion = if ranks {
            o.owner_player_id.map(|owner| Exclusion::Rank(owner, o.pathfind_layer))
        } else if shoved {
            o.owner_player_id.map(Exclusion::Shove)
        } else if !fast && ground.is_some() {
            Some(Exclusion::Walkers)
        } else { None };
        let mut cache = cells.zip(exclusion);
        let mut accept = |occupant: &CellOccupant| {
            let id = occupant.id;
            if seen[id as usize & 63].replace(id) == Some(id) {
                return;
            }
            let id = ObjectId(id);
            if Some(id) == owner || id == o.id || o.ignored_obstacle_id == Some(id) {
                return;
            }
            let Some(other) = self.objects.get(&id) else {
                return;
            };
            if !bounds.may_touch(other) || (ranks && self.yielding_rank_peer(o, other)) {
                return;
            }
            if shoved && other.is_alive() && other.owner_player_id == o.owner_player_id
                && GroundRole::active(other) == Some(GroundRole::Vehicle) {
                return;
            }
            let Some((t, n, response)) = body.hit(self, other, travel, &rules, &own_bounds) else { return };
            if t >= event_time || t > earliest { return; }
            match response {
                Response::Touch(phase) => {
                    if let Some(sample) = crossing_pose(o, other, travel, t, phase) {
                        event_time = event_time.min(sample);
                    }
                }
                Response::Block if t < earliest || id.0 < first_id => {
                    first_id = id.0;
                    earliest = t;
                    normal = n;
                }
                _ => {}
            }
        };
        partition.for_each_swept_segment_cell(from, to, capsule_radius, |x, z| {
            let Some(mut rows) = partition.cell_slice(x, z) else { return };
            if let Some((cells, mode)) = cache.as_mut() {
                if rows.len() > 32 || (*mode == Exclusion::Walkers && rows.len() >= 4) {
                    rows = cells.blockers(self, (x, z), rows, *mode);
                } else if matches!(mode, Exclusion::Rank(..)) && cells.ranks_only(self, o, (x, z), rows) {
                    return;
                }
            }
            // Every remaining obstacle matters, even the 65th in a cell.
            // Reject by distance in groups of four before reading the objects.
            partition.visit_reachable::<false>(rows, bounds.position, bounds.radius, &mut accept);
        });
        if (airborne || owner.is_some()) && travel.with_y(0.).length_squared() > 0.0001 {
            let owner = self.world_services.terrain();
            let read = crate::read_or_recover(owner);
            let map = read.height_map();
            // The previous deck height is not terrain on the far bank.
            let fallback = if o.pathfind_layer == generals_sim::pathfinding::PathfindLayerEnum::Ground as u8 {
                o.ground_height
            } else {
                0.
            };
            let ground_at = |p| self.terrain_ground_with_height_map(p, map).unwrap_or(fallback);
            if let Some(t) = ridge_hit(from, to, ground_at) && t < earliest.min(event_time)
            {
                // Keep the incoming vertical speed for the landing and bounce
                // callbacks. A ridge is ground, not a floating obstacle.
                let hit = from.lerp(to, t);
                let y = ground_at(hit);
                return TravelStep {
                    end: hit.with_y(y),
                    velocity,
                    blocked: true,
                };
            }
        }
        if event_time < earliest {
            return TravelStep::free(from + travel * event_time, velocity);
        }
        let mut step = TravelStep::free(to, velocity);
        if earliest < 1. {
            step.stop(from, earliest, normal);
            // A chassis is not a walkable floor. Keep the initial impact,
            // then sweep the tangent on subsequent contact. Horizontal travel
            // cannot enter this descending-only branch again.
            if ground == Some(GroundRole::Walker) && travel.y < 0. && normal.y > 0.9
                && from.y - step.end.y < 0.08
                && let Some(roof) = self.objects.get(&ObjectId(first_id))
                && GroundRole::of(roof) == Some(GroundRole::Vehicle)
            {
                let roof = Hull::of(roof);
                let (out, _) = roof.disc_contact(hull.center - roof.center);
                let tangent = travel.with_y(0.);
                let slide = tangent + out * (0.55 - tangent.dot(out)).max(0.);
                step = self.sweep_geometry(o, from + slide, slide * LOGIC_FRAMES_PER_SECOND, owner);
                step.blocked = true;
            }
        }
        step
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn sweep_locomotor_step(
        &mut self,
        id: ObjectId,
        mut to: Vec3,
        check_grid: bool,
        pass: &mut TravelPass,
    ) -> Vec3 {
        let o = &self.objects[&id];
        let requested = to;
        let incoming = o.physical_velocity();
        let mut velocity = incoming;
        if check_grid
            && self.flight_owner(o).is_none()
            && o.pathfind_layer == PathfindLayerEnum::Ground as u8
            && self.sweeps_actor(o)
            && !o.is_above_terrain()
            && let Some((stop, along)) =
                self.pathfinding_system
                    .grid
                    .ground_contact(o, o.get_position(), to)
        {
            to = stop;
            velocity = along.with_y(velocity.y);
        }
        #[cfg(test)]
        if let Some(steps) = &mut self.observed_flight_steps
            && o.is_kind_of(KindOf::Aircraft)
            && (to - o.get_position()).with_y(0.).length_squared() > 0.0001
        {
            steps.entry(id).or_default().push(velocity.x.p_hypot(velocity.z));
        }
        let step = pass.advance(self, o, to, velocity);
        if step.blocked || to != requested || step.velocity != incoming {
            if let Some(o) = self.objects.get_mut(&id) {
                o.set_physical_velocity(step.velocity);
                if step.blocked || to != requested {
                    o.is_blocked = true;
                }
            }
        }
        step.end
    }

    /// Sample the surface where the sweep ended. A fall crossing from a
    /// bridge onto a river bank must not rebound from the takeoff tile.
    pub(super) fn stamp_ground_rebound(&mut self, id: ObjectId, at: Vec3) {
        let Some(o) = self.objects.get(&id) else { return };
        if !self.motion_rules.enhanced() || !o.shock.allow_bounce {
            return;
        }
        let deck = o.pathfind_layer != PathfindLayerEnum::Ground as u8;
        let mut rebound = if !deck && self.is_underwater_at(at) {
            0.25
        } else {
            crate::game_logic::ground_surface::ContactSurface::at(
                self.ground_surface.as_ref(), &self.landscape.ground, at, deck,
            ).rebound()
        };
        if let Some(material) = o.debris_draw.as_ref().and_then(|chunk| chunk.material) {
            rebound *= material.body_rebound();
        }
        let bias = rebound - 1.;
        if o.ground_rebound_bias.to_bits() != bias.to_bits()
            && let Some(o) = self.objects.get_mut(&id)
        {
            o.ground_rebound_bias = bias;
        }
    }

    /// Every other landing path (scripts, payload drops) keeps the authored
    /// stiffness, and a restored world never inherits a stamped value.
    pub(super) fn clear_ground_rebound(&mut self, id: ObjectId) {
        if self.objects.get(&id).is_some_and(|o| o.ground_rebound_bias.to_bits() != 0)
            && let Some(o) = self.objects.get_mut(&id)
        {
            o.ground_rebound_bias = 0.;
        }
    }

    pub(super) fn swept_motion_start(
        &mut self,
        id: ObjectId,
        ground: f32,
        pass: &mut TravelPass,
    ) -> crate::game_logic::object::MotionContact {
        use crate::game_logic::object::MotionContact;
        let o = &self.objects[&id];
        let from = o.get_position();
        let mut to = o.motion_destination(self.frame);
        if !to.is_finite() || to == from || !self.sweeps_actor(o) || o.is_kind_of(KindOf::Immobile) {
            if to.is_finite() && to.y <= ground && from.y > ground {
                self.stamp_ground_rebound(id, to);
            }
            return MotionContact::Start(ground);
        }
        // The locomotor already swept XZ. Gravity can now propose a second
        // segment entirely below the supporting floor. Keep the raw proposal
        // for the landing response, but never reserve an underground path or
        // rescan the surrounding crowd for a zero-length physical step.
        if from.y == ground && to.y < ground && from.x == to.x && from.z == to.z
            && self.motion_rules.enhanced() && o.checks_ground_path(self.frame)
            && o.ground_height == ground && o.shock.stun_frames == 0
            && !o.physics_motion.allow_to_fall && GroundRole::active(o).is_some()
        {
            return MotionContact::Swept(ground, to);
        }
        let grid = &self.pathfinding_system.grid;
        let incoming = o.physical_velocity();
        let mut v = incoming;
        if self.flight_owner(o).is_none()
            && from.y <= ground + 0.05
            && o.pathfind_layer == PathfindLayerEnum::Ground as u8
            && let Some((stop, along)) = grid.ground_contact(o, from, to.with_y(from.y))
        {
            to = stop.with_y(to.y);
            v = along.with_y(v.y);
        }
        let TravelStep {
            end: pos, velocity, ..
        } = pass.advance(self, o, to, v);
        let falling_wreck = !o.is_alive() && pos.y <= from.y;
        let floor = if falling_wreck {
            self.fall_support(o, pos, from.y).1
        } else if from.x != pos.x || from.z != pos.z {
            self.terrain_ground_height_at(pos).map_or(ground, |h| {
                self.physics_ground_y_with_deck(
                    o,
                    grid.layer_height_clipped(pos, o.pathfind_layer, h),
                )
            })
        } else {
            ground
        };
        let floor = if !falling_wreck && pos.y <= from.y && pos != to {
            self.contact_floor(o, pos, floor)
        } else {
            floor
        };
        if velocity != incoming {
            if let Some(o) = self.objects.get_mut(&id) {
                o.set_physical_velocity(velocity);
            }
        }
        if pos.y <= floor && from.y > floor {
            self.stamp_ground_rebound(id, pos);
        }
        MotionContact::Swept(floor, pos)
    }
}

// Cheap conservative XZ gate. Use the same half-extents as the exact
// geometry dispatcher, including the legacy unauthored fallback.
pub(super) struct ContactBounds {
    pub(in crate::game_logic) position: Vec3,
    pub(in crate::game_logic) radius: f32,
}

impl ContactBounds {
    #[inline]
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

    #[inline]
    pub(super) fn may_touch(&self, other: &Object) -> bool {
        let b = Self::of(other);
        let d = self.position - b.position;
        let r = self.radius + b.radius + 0.01;
        d.x * d.x + d.z * d.z <= r * r
    }
}

#[cfg(test)]
mod tests;
