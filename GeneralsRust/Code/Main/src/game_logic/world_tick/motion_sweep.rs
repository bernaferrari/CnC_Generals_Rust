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
        let hull = Hull::of(actor);
        let role = if world.motion_rules.enhanced() { GroundRole::of(actor) } else { None };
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
        let other_vehicle = self.traffic.is_some() && GroundRole::of(other) == Some(GroundRole::Vehicle);
        if self.traffic.is_some() && !own_bounds.may_touch(other)
            && !(other_vehicle && TrafficShape::has_gun(other))
        {
            return None;
        }
        let peer = Hull::of(other);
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
        // Marching owns horizontal velocity in units/sec. Free physics
        // integrates per tick. Use its own vertical prediction in both.
        let mut motion = peer.motion_destination(self.frame) - peer.get_position();
        // Braking still advances along the route, even at zero forward
        // speed. Predict the same minimum step as advance_chassis.
        if peer.is_braking && let Some(target) = peer.movement.target_position {
            let from = peer.get_position();
            motion = (peer.braking_cheat_step(from, target, LOGIC_FRAME_TIMESTEP) - from).with_y(motion.y);
        } else if peer.horizontal_stepped_frame.is_some() {
            motion = (peer.movement.velocity / LOGIC_FRAMES_PER_SECOND).with_y(motion.y);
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
        let mut velocity = o.movement.velocity;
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
        if step.blocked || to != requested || step.velocity != o.movement.velocity {
            if let Some(o) = self.objects.get_mut(&id) {
                o.movement.velocity = step.velocity;
                o.invalidate_velocity_magnitude();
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
        let mut v = o.movement.velocity;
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
        if velocity != o.movement.velocity {
            if let Some(o) = self.objects.get_mut(&id) {
                o.movement.velocity = velocity;
                o.invalidate_velocity_magnitude();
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
mod tests {
    use super::*;

    #[test]
    fn a_march_skips_its_entire_column_but_keeps_other_segments() {
        let mut cell = TraceCell::default();
        for i in 0..2000 { cell.add(Some((1, 0)), true, i, Vec3::ZERO, Vec3::ONE); }
        cell.add(None, false, 2000, Vec3::ZERO, Vec3::ONE);
        cell.add(Some((2, 0)), false, 2001, Vec3::ZERO, Vec3::ONE);
        cell.add(Some((1, 1)), false, 2002, Vec3::ZERO, Vec3::ONE);
        let indices = |skip| cell.candidates(skip, false)
            .flat_map(|group| group.overlaps(Vec3::ZERO, Vec3::ONE)).collect::<Vec<_>>();
        assert_eq!(indices(Some((1, 0))), [2000, 2001, 2002]);
        assert_eq!(indices(None).len(), 2000 + 3);
        assert_eq!(cell.candidates(None, true).count(), 3);
    }

    #[test]
    fn crossing_behind_a_crowd_is_never_sampled_away() {
        let mut cell = TraceCell::default();
        for i in 0..2000 {
            let mid = if i == 1701 { Vec3::ZERO } else { Vec3::X * 20. };
            cell.add(Some((2, 0)), false, i, mid, Vec3::ONE);
        }
        let crossing = cell.candidates(Some((1, 0)), false)
            .flat_map(|group| group.overlaps(Vec3::ZERO, Vec3::ONE)).collect::<Vec<_>>();
        assert_eq!(crossing, [1701]);
    }

    #[test]
    fn packed_traces_match_scalar_contacts_in_insertion_order() {
        let mut groups = Vec::new();
        let mut paths = Vec::new();
        for i in 0..71 {
            let mid = Vec3::new((i % 9) as f32, (i % 3) as f32, (i / 4) as f32 * 10.);
            let span = Vec3::new(1., 0.5, if i % 7 == 0 { 25. } else { 2. });
            let index = i * 3 + 11;
            SegmentGroup::append(&mut groups, index, mid, span);
            paths.push((index, mid, span));
            for z in [-4., 0., 4., 69., 80., 170., f32::NAN] {
                let center = Vec3::new(3., 0., z);
                let extent = Vec3::new(2., 0.5, 2.);
                let expected = paths.iter().filter_map(|&(id, p, e)| {
                    (!(center - p).abs().cmpgt(extent + e).any()).then_some(id)
                });
                assert!(groups.iter().flat_map(|g| g.overlaps(center, extent)).eq(expected));
            }
        }
    }

    #[test]
    fn stride_rejoins_after_braking_turns_and_uneven_footing() {
        use generals_sim::object::locomotor_motion::{LocomotorForceFacts, evaluate_locomotor_force_step};
        let mut pass = TravelPass::for_movers(2000);
        let base = LocomotorForceFacts {
            appearance: crate::game_logic::LocomotorAppearance::LegsTwo,
            signed_goal_speed: 20., forward_speed: 10., acceleration: 14.,
            braking: 5., braking_factor: 1., move_backwards: false, dt: 1. / 30.,
        };
        for (angle, facts) in [
            (0.5f32, base), (0.5, base), (0.5, LocomotorForceFacts { forward_speed: 25., ..base }),
            (1., base), (1., LocomotorForceFacts { acceleration: 8., ..base }),
            (0.5, base), (0.5, LocomotorForceFacts { forward_speed: 20., ..base }),
        ] {
            let expected = Vec3::new(angle.p_cos(), 0., -angle.p_sin()) * evaluate_locomotor_force_step(facts);
            assert_eq!(pass.walking_impulse(angle, facts), expected);
        }
    }

    fn actor(id: u32, kind: KindOf, pos: Vec3) -> Object {
        let mut t = ThingTemplate::new("SweepProbe");
        t.add_kind_of(kind);
        t.geometry_info.authored = true;
        t.geometry_info.geom_type = crate::game_logic::HostGeometryType::Box;
        t.geometry_info.major_radius = 2.;
        t.geometry_info.minor_radius = 3.;
        t.geometry_info.height = 10.;
        let mut o = Object::new(t, ObjectId(id), Team::USA);
        o.set_position(pos);
        o
    }

    #[test]
    fn stationary_carrier_refreshes_nested_payload_before_motion() {
        let mut world = GameLogic::new();
        let mut carrier = actor(1, KindOf::Immobile, Vec3::ZERO);
        carrier.occupants.push(ObjectId(2));
        let mut vehicle = actor(2, KindOf::Vehicle, Vec3::X * 20.);
        vehicle.physics_mass = 12.;
        vehicle.occupants.push(ObjectId(3));
        let mut passenger = actor(3, KindOf::Infantry, Vec3::X * 40.);
        passenger.physics_mass = 3.;
        for unit in [carrier, vehicle, passenger] {
            register_body(&mut world, unit);
        }
        world.tick_physics_collisions_all();
        assert_eq!(world.objects[&ObjectId(1)].contained_items_mass, 15.);
        assert_eq!(world.objects[&ObjectId(2)].contained_items_mass, 3.);
    }

    #[test]
    fn long_gun_stops_at_a_building_but_clears_a_low_wall() {
        let mut w = GameLogic::new();
        w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut a = actor(1, KindOf::Vehicle, Vec3::new(50., 0., 100.));
        a.loco_appearance = LocomotorAppearance::Treads;
        a.turret_ai.turret_enabled = true;
        a.turret_runtime.gun = Some(crate::assets::models::Barrel {
            art_angles: (0., 0.),
            pitches: true,
            pivot: Vec3::Z * 7.,
            hinge: Vec3::Z * 7.,
            center: Vec3::new(22., 0., 7.),
            half: Vec3::new(18., 0.6, 0.6),
        });
        let pos = Vec3::new(100., 0., 100.);
        register_body(&mut w, actor(2, KindOf::Structure, pos));
        let sweep = |w: &GameLogic| w.sweep_travel(&a, pos, Vec3::X * 50.);
        let stop = sweep(&w);
        assert!(stop.blocked && (57.0..=58.).contains(&stop.end.x), "{:?}", stop.end);
        // Identical geometry on ALT must still block with the main turret off.
        a.alt_turret_ai = Some(Box::new(std::mem::take(&mut a.turret_ai)));
        a.alt_turret_runtime = Some(Box::new(std::mem::take(&mut a.turret_runtime)));
        let sweep = |w: &GameLogic| w.sweep_travel(&a, pos, Vec3::X * 50.);
        assert_eq!(sweep(&w).end, stop.end);
        w.objects.get_mut(&ObjectId(2)).unwrap().set_position(pos - Vec3::Y * 6.);
        let stop = sweep(&w);
        assert!(stop.blocked && (95.0..=96.).contains(&stop.end.x), "{:?}", stop.end);
    }

    #[test]
    fn parked_tank_cannot_swing_through_a_neighbor_but_can_reverse() {
        let mut w = GameLogic::new();
        w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut a = actor(1, KindOf::Vehicle, Vec3::new(100., 0., 100.));
        a.loco_appearance = LocomotorAppearance::Treads;
        a.turret_ai.turret_enabled = true;
        a.turret_ai.turret_angle_deg = 90.;
        a.turret_runtime.gun = Some(crate::assets::models::Barrel {
            art_angles: (0., 0.),
            pitches: true,
            pivot: Vec3::Z * 7.,
            hinge: Vec3::Z * 7.,
            center: Vec3::new(8., 0., 7.),
            half: Vec3::new(7., 0.6, 0.6),
        });
        let b = actor(2, KindOf::Vehicle, Vec3::new(109., 0., 109.));
        w.partition_manager.register_object_geometry(
            2, 109., 109., super::super::collide_dispatch::host_object_footprint(&b),
        );
        let id = a.id;
        w.objects.insert(id, a);
        w.objects.insert(b.id, b);
        assert!(!w.admit_turret_turn(id, (0., 0.)));
        let yaw = w.objects[&id].turret_ai.turret_angle_deg;
        assert!(yaw > 0. && yaw < 45.);
        w.objects.get_mut(&id).unwrap().turret_ai.turret_angle_deg = 0.;
        assert!(w.admit_turret_turn(id, (yaw, 0.)));
    }

    fn parked_tanks(positions: &[(u32, f32, f32)]) -> GameLogic {
        let mut w = GameLogic::new();
        w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        for &(id, x, yaw) in positions {
            let mut tank = actor(id, KindOf::Vehicle, Vec3::new(x, 0., 100.));
            tank.loco_appearance = LocomotorAppearance::Treads;
            tank.turret_ai.turret_enabled = true;
            tank.turret_ai.turret_angle_deg = yaw;
            tank.turret_runtime.gun = Some(crate::assets::models::Barrel {
                art_angles: (0., 0.), pitches: true,
                pivot: Vec3::Z * 7., hinge: Vec3::Z * 7.,
                center: Vec3::new(16., 0., 7.), half: Vec3::new(13., 0.7, 0.7),
            });
            register_body(&mut w, tank);
        }
        w
    }

    #[test]
    fn wall_pinned_tank_yields_no_distance_and_free_peer_takes_the_remainder() {
        for (left, right) in [(1, 2), (2, 1)] {
            let mut w = parked_tanks(&[(left, 100., 0.), (right, 157.6, 180.)]);
            register_body(&mut w, actor(3, KindOf::Structure, Vec3::new(96., 0., 100.)));
            w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            assert_eq!(w.objects[&ObjectId(left)].get_position().x, 100.);
            let x = w.objects[&ObjectId(right)].get_position().x;
            assert!((x - 158.).abs() < 0.001, "free peer stopped at {x}");
        }
    }

    #[test]
    fn enclosed_tanks_clear_their_guns_without_moving_through_walls() {
        let mut w = parked_tanks(&[(1, 100., 0.), (2, 157.6, 180.)]);
        for (id, x) in [(3, 96.), (4, 161.6)] {
            register_body(&mut w, actor(id, KindOf::Structure, Vec3::new(x, 0., 100.)));
        }
        for (id, x) in [(5, 100.), (7, 157.6)] {
            for (key, z) in [(id, 94.), (id + 1, 106.)] {
                register_body(&mut w, actor(key, KindOf::Structure, Vec3::new(x, 0., z)));
            }
        }
        for _ in 0..12 {
            let before = w.objects[&ObjectId(1)].turret_ai.turret_angle_deg;
            w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            let ai = &w.objects[&ObjectId(1)].turret_ai;
            assert!((ai.turret_angle_deg - before).abs() <= ai.turret_turn_rate_rad.to_degrees() + 0.001);
        }
        let a = &w.objects[&ObjectId(1)];
        let b = &w.objects[&ObjectId(2)];
        assert_eq!(a.get_position(), Vec3::new(100., 0., 100.));
        assert_eq!(b.get_position(), Vec3::new(157.6, 0., 100.));
        let shape = |o: &Object| TrafficShape::new(Hull::of(o), o);
        assert_eq!(shape(a).attachment_push(shape(b)), Vec3::ZERO);
    }

    #[test]
    fn parked_barrel_clears_structure_without_moving_the_building() {
        let mut w = parked_tanks(&[(1, 100., 0.)]);
        let wall = Vec3::new(130.6, 0., 100.);
        register_body(&mut w, actor(2, KindOf::Structure, wall));
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert_eq!(w.objects[&ObjectId(2)].get_position(), wall);
        let x = w.objects[&ObjectId(1)].get_position().x;
        assert!((x - 99.6).abs() < 0.001, "tank stopped at {x}");
    }

    #[test]
    fn a_heap_of_friends_makes_room_and_then_rests() {
        // Dropped almost on top of each other. The middle ones must get out too.
        let rows: Vec<_> = (0..4).map(|i| (i + 1, 190. + 4. * i as f32, 0.)).collect();
        let mut w = parked_tanks(&rows);
        for id in 1..=4 { w.objects.get_mut(&ObjectId(id)).unwrap().owner_player_id = Some(1); }
        let hull = |w: &GameLogic, id| Hull::of(&w.objects[&ObjectId(id)]);
        for _ in 0..240 { w.update_owned_partition_with_effects(&mut Default::default()).unwrap(); }
        for a in 1..=4u32 {
            for b in a + 1..=4 {
                let (p, q) = (hull(&w, a), hull(&w, b));
                assert_eq!(p.separation(q, q.center - p.center), Vec3::ZERO, "{a} and {b} still overlap");
            }
        }
        let rest: Vec<_> = (1..=4).map(|id| w.objects[&ObjectId(id)].get_position()).collect();
        for _ in 0..30 { w.update_owned_partition_with_effects(&mut Default::default()).unwrap(); }
        for (i, at) in rest.iter().enumerate() {
            assert!(w.objects[&ObjectId(i as u32 + 1)].get_position().distance(*at) < 0.6, "still drifting");
        }
    }

    #[test]
    fn parked_barrels_recover_without_chassis_contact_and_stop_at_the_tip() {
        let mut w = parked_tanks(&[(1, 100., 0.), (2, 157.6, 180.)]);
        let gap = |w: &GameLogic| w.objects[&ObjectId(2)].get_position().x
            - w.objects[&ObjectId(1)].get_position().x;
        let resolve = |w: &mut GameLogic| {
            w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        };
        w.objects.get_mut(&ObjectId(2)).unwrap().turret_ai.turret_pitch_deg = 45.;
        resolve(&mut w);
        assert!((gap(&w) - 57.6).abs() < 0.001);
        w.objects.get_mut(&ObjectId(2)).unwrap().turret_ai.turret_pitch_deg = 0.;
        resolve(&mut w);
        assert!((gap(&w) - 58.).abs() < 0.001, "gap {}", gap(&w));
        resolve(&mut w);
        assert!((gap(&w) - 58.).abs() < 0.001);
        // Friendly tanks can raise their guns to pass. Opposing traffic
        // must stop at the tip, but can still reverse out of contact.
        w.objects.get_mut(&ObjectId(1)).unwrap().owner_player_id = Some(1);
        w.objects.get_mut(&ObjectId(2)).unwrap().owner_player_id = Some(1);
        let a = &w.objects[&ObjectId(1)];
        let start = a.get_position();
        assert!(!w.sweep_travel(a, start + Vec3::X, Vec3::X).blocked);
        w.objects.get_mut(&ObjectId(2)).unwrap().owner_player_id = Some(2);
        let a = &w.objects[&ObjectId(1)];
        assert!(w.sweep_travel(a, start + Vec3::X, Vec3::X).blocked);
        assert!(!w.sweep_travel(a, start - Vec3::X, -Vec3::X).blocked);
    }

    #[test]
    fn tracked_gun_clearance_turns_with_turret_and_leaves_reverse_open() {
        let mut a = actor(1, KindOf::Vehicle, Vec3::ZERO);
        a.loco_appearance = LocomotorAppearance::Treads;
        a.turret_ai.turret_enabled = true;
        let mut b = actor(2, KindOf::Vehicle, Vec3::X * 6.);
        let shape = |o: &Object| TrafficShape::new(Hull::of(o), o);
        let peer = shape(&b);
        let (t, _) = shape(&a).hit(peer, Vec3::X * 10.).unwrap();
        assert!((t - 0.03).abs() < 0.001);
        assert!(shape(&a).hit(peer, -Vec3::X).is_none());
        b.loco_appearance = LocomotorAppearance::Treads;
        b.turret_ai.turret_enabled = true;
        b.turret_ai.turret_angle_deg = 180.;
        b.set_position(Vec3::X * 8.);
        let (t, _) = shape(&a).hit(shape(&b), Vec3::X * 10.).unwrap();
        assert!((t - 0.06).abs() < 0.001);
        a.turret_ai.turret_angle_deg = -90.;
        assert!(shape(&a).hit(peer, Vec3::X).is_none());
        let side = actor(3, KindOf::Vehicle, -Vec3::Z * 7.);
        assert!(shape(&a).hit(shape(&side), -Vec3::Z * 0.5).is_some());
        a.turret_ai.turret_pitch_deg = 75.;
        assert!(shape(&a).hit(shape(&side), -Vec3::Z * 0.5).is_none());
    }

    #[test]
    fn tread_on_wreck_requires_motion_and_grounded_contact() {
        use super::super::contact_policy::tread_on_wreck;
        let mut driver = actor(1, KindOf::Vehicle, Vec3::ZERO);
        driver.loco_appearance = LocomotorAppearance::Treads;
        let mut wreck = actor(2, KindOf::Vehicle, Vec3::X);
        driver.movement.velocity = Vec3::X;
        assert!(!tread_on_wreck(&driver, &wreck));
        wreck.health.current = 0.;
        wreck.status.destroyed = true;
        assert!(tread_on_wreck(&driver, &wreck));
        driver.movement.velocity = Vec3::ZERO;
        assert!(!tread_on_wreck(&driver, &wreck));
        driver.movement.velocity = Vec3::X;
        wreck.set_position(Vec3::X * 30.);
        assert!(!tread_on_wreck(&driver, &wreck));
        wreck.set_position(Vec3::X);
        super::super::contact_policy::flatten_wreck(&mut wreck);
        assert!(!tread_on_wreck(&driver, &wreck));
    }

    #[test]
    fn overshoot_checks_thin_rotated_buildings_and_flight_clearance() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut wall = actor(1, KindOf::Structure, Vec3::new(150., 0., 100.));
        wall.set_orientation(0.71);
        world.partition_manager.register_object_geometry(
            1,
            150.,
            100.,
            super::super::collide_dispatch::host_object_footprint(&wall),
        );
        world.objects.insert(wall.id, wall);
        let mut jet = actor(2, KindOf::Aircraft, Vec3::new(20., 6., 100.));
        let d = Vec3::X * 300.;
        for height in [6., 11.] {
            jet.set_position(jet.get_position().with_y(height));
            let end = jet.get_position() + d;
            let TravelStep {
                end: p,
                velocity: v,
                ..
            } = world.sweep_travel(&jet, end, d);
            if height < 10. {
                assert!((140.0..150.0).contains(&p.x), "{p:?}");
                assert!(v.length() < d.length());
            } else {
                assert_eq!(p, end);
            }
        }
        jet.set_position(Vec3::new(150., 50., 100.));
        let TravelStep { end: p, .. } =
            world.sweep_travel(&jet, Vec3::new(150., -40., 100.), -Vec3::Y * 90.);
        assert!((10.0..10.02).contains(&p.y), "{p:?}");
        assert!((world.contact_floor(&jet, p, 0.) - 10.).abs() < 0.001);
        assert_eq!(world.contact_floor(&jet, p + Vec3::X * 20., 0.), 0.);
        assert!((world.fall_support(&jet, p, p.y).1 - 10.).abs() < 0.001);
    }

    fn register_body(w: &mut GameLogic, obj: Object) {
        let p = obj.get_position();
        w.partition_manager.register_object_geometry(
            obj.id.0,
            p.x,
            p.z,
            super::super::collide_dispatch::host_object_footprint(&obj),
        );
        w.objects.insert(obj.id, obj);
    }

    #[test]
    fn infantry_slides_off_a_vehicle_roof_and_resumes_falling() {
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let base = Vec3::new(100., 0., 100.);
        register_body(&mut world, actor(1, KindOf::Vehicle, base));
        let mut walker = actor(2, KindOf::Infantry, base + Vec3::Y * 12.);
        walker.loco_appearance = LocomotorAppearance::LegsTwo;
        for tick in 0..20 {
            let step = world.sweep_travel(&walker, walker.get_position() - Vec3::Y * 3., -Vec3::Y * 90.);
            if tick == 0 {
                assert!(step.blocked && step.end.y >= 10.);
            }
            if step.end.y < 10. {
                assert!((step.end - base).with_y(0.).length() >= 4.);
                return;
            }
            walker.set_position(step.end);
        }
        panic!("stationary roof trapped a falling walker");
    }

    #[test]
    fn wreck_blocks_light_traffic_and_intercepts_a_fast_crusher_once() {
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut wreck = actor(1, KindOf::Vehicle, Vec3::new(100., 0., 100.));
        wreck.health.current = 0.;
        wreck.set_status_no_collisions(true);
        register_body(&mut world, wreck);
        let mut car = actor(2, KindOf::Vehicle, Vec3::new(40., 0., 100.));
        car.loco_appearance = LocomotorAppearance::WheelsFour;
        let end = Vec3::new(170., 0., 100.);
        let step = |w: &GameLogic, o: &Object| w.sweep_travel(o, end, Vec3::X * 130.);
        assert!(step(&world, &car).blocked);
        car.loco_appearance = LocomotorAppearance::Treads;
        let contact = step(&world, &car);
        assert!(!contact.blocked && (96.0..100.).contains(&contact.end.x));
        let shell = world.objects.get_mut(&ObjectId(1)).unwrap();
        super::super::contact_policy::flatten_wreck(shell);
        assert!(shell.drawable_hidden && shell.front_crushed && shell.back_crushed);
        assert_eq!(step(&world, &car).end, end);
    }

    #[test]
    fn slow_mixed_traffic_respects_floor_and_vehicle_priority() {
        use generals_sim::world_rules::MotionRules;
        for walking in [true, false] {
            for layer in [PathfindLayerEnum::Ground, PathfindLayerEnum::Top] {
                let mut world = GameLogic::new();
                let start = Vec3::new(100., 0., 100.);
                let make = |id, pos, walker| {
                    let mut o = actor(
                        id,
                        if walker {
                            KindOf::Infantry
                        } else {
                            KindOf::Vehicle
                        },
                        pos,
                    );
                    o.loco_appearance = if walker {
                        LocomotorAppearance::LegsTwo
                    } else {
                        LocomotorAppearance::WheelsFour
                    };
                    o.pathfind_layer = layer as u8;
                    o
                };
                let mover = make(1, start, walking);
                let parked = make(2, start + Vec3::X * 4.5, !walking);
                register_body(&mut world, parked);
                let step = |w: &GameLogic| w.sweep_travel(&mover, start + Vec3::X, Vec3::X);
                for rules in [MotionRules::Classic, MotionRules::Enhanced] {
                    world.motion_rules = rules;
                    world.objects.get_mut(&ObjectId(2)).unwrap().pathfind_layer = layer as u8;
                    // Classic only sweeps fast traffic. At walking speed the
                    // enhanced sweep makes the walker yield to the vehicle.
                    assert_eq!(step(&world).blocked, walking && rules.enhanced(),
                        "walking={walking}, layer={layer:?}, rules={rules:?}");
                    world.objects.get_mut(&ObjectId(2)).unwrap().pathfind_layer =
                        PathfindLayerEnum::Bridge1 as u8;
                    assert!(!step(&world).blocked);
                }
            }
        }
    }

    #[test]
    fn airborne_sweep_catches_unsampled_tip_across_cell_boundary() {
        let mut world = GameLogic::new();
        let peer = actor(1, KindOf::Aircraft, Vec3::new(39.9, 50., 100.));
        register_body(&mut world, peer);
        let pos = Vec3::new(45., 50., 100.);
        let flyer = actor(2, KindOf::Aircraft, pos);
        // The peer extends to 41.9 but legacy COI only stamps x=37.9.
        let step = world.sweep_travel(&flyer, pos - Vec3::X * 1.2, -Vec3::X * 1.2);
        assert!(step.blocked && (43.9..43.92).contains(&step.end.x), "{step:?}");
    }

    #[test]
    fn enhanced_traffic_preserves_nonparticipant_slots() {
        use generals_sim::world_rules::MotionRules;
        let mut world = GameLogic::new();
        for (id, kind, height) in [
            (1, KindOf::Aircraft, 60.),
            (2, KindOf::Vehicle, 0.),
            (3, KindOf::Aircraft, 0.),
            (4, KindOf::Aircraft, 90.),
        ] {
            let object = actor(id, kind, Vec3::new(100., height, 100.));
            world.objects.insert(object.id, object);
        }
        let ids = [1, 2, 3, 4].map(ObjectId);
        let order = |world: &GameLogic| {
            TravelPass::traffic_order(world, &ids, |id| *id).copied().collect::<Vec<_>>()
        };
        world.motion_rules = MotionRules::Classic;
        assert_eq!(order(&world), ids);
        world.motion_rules = MotionRules::Enhanced;
        assert_eq!(order(&world), [4, 2, 3, 1].map(ObjectId));
    }

    #[test]
    fn opposing_flights_diverge_before_contact_without_losing_speed() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        for (id, x, vx) in [(1, 100., 2.), (2, 140., -2.)] {
            let mut jet = actor(id, KindOf::Aircraft, Vec3::new(x, 50., 100.));
            jet.movement.velocity = Vec3::X * vx;
            register_body(&mut w, jet);
        }
        for id in [1, 2] {
            let jet = &w.objects[&ObjectId(id)];
            let v = jet.movement.velocity;
            let p = jet.get_position();
            let step = TravelPass::default().advance(&w, jet, p + v, v);
            assert!(!step.blocked && step.velocity.z * v.x > 0.);
            assert_eq!(step.end.y, p.y);
            assert!(((step.end - p).length() - 2.).abs() < 0.0001);
            assert!((step.end - p - step.velocity).length() < 0.0001);
        }
    }

    #[test]
    fn separated_or_controlled_flights_keep_course() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let p = Vec3::new(100., 50., 100.);
        let v = Vec3::X * 2.;
        let mut lead = actor(1, KindOf::Aircraft, p + v * 8.);
        lead.movement.velocity = v;
        register_body(&mut w, lead);
        let mut jet = actor(2, KindOf::Aircraft, p);
        assert!(w.divert_flight(&jet, p + v, v).is_none());
        w.objects.get_mut(&ObjectId(1)).unwrap().movement.velocity = -v;
        assert!(w.divert_flight(&jet, p + v, v).is_some());
        jet.jet_ai.landing_in_progress = true;
        assert!(w.divert_flight(&jet, p + v, v).is_none());
        jet.jet_ai.landing_in_progress = false;
        jet.ignored_obstacle_id = Some(ObjectId(1));
        assert!(w.divert_flight(&jet, p + v, v).is_none());
        jet.ignored_obstacle_id = None;
        jet.set_position(p + Vec3::Y * 12.);
        assert!(w.divert_flight(&jet, jet.get_position() + v, v).is_none());
    }

    #[test]
    fn reserve_the_whole_diversion_before_steering() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let p = Vec3::new(100., 50., 100.);
        let v = Vec3::X * 2.;
        let jet = actor(2, KindOf::Aircraft, p);
        register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 8.));
        // Right is clear for the first step, blocked before the encounter.
        register_body(
            &mut w,
            actor(3, KindOf::Structure, p + Vec3::new(9., 0., 9.)),
        );
        let step = w.divert_flight(&jet, p + v, v).unwrap();
        assert!(step.end.z < p.z && step.end.y == p.y);
    }

    #[test]
    fn narrow_pass_uses_free_side_before_climbing() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let p = Vec3::new(100., 50., 100.);
        let v = Vec3::X * 2.;
        let jet = actor(2, KindOf::Aircraft, p);
        register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 5.));
        register_body(&mut w, actor(3, KindOf::Structure, p + Vec3::Z * 6.2));
        let step = w.divert_flight(&jet, p + v, v).unwrap();
        assert!(step.end.z < p.z && step.end.y == p.y);
        register_body(&mut w, actor(4, KindOf::Structure, p - Vec3::Z * 6.2));
        let step = w.divert_flight(&jet, p + v, v).unwrap();
        assert!(step.end.y > p.y && step.end.z == p.z && step.end.x == p.x);
    }

    #[test]
    fn boxed_flight_yields_to_occupied_or_incoming_overhead_traffic() {
        for (offset, motion, should_climb) in [
            (Vec3::Y * 15., Vec3::ZERO, false),
            (Vec3::new(10., 15., 0.), Vec3::ZERO, false),
            (Vec3::new(0., 15., 24.), -Vec3::Z * 2., false),
            (Vec3::new(0., 15., 24.), Vec3::Z * 2., true),
            (Vec3::Y * 24., Vec3::ZERO, true),
        ] {
            let mut w = GameLogic::new();
            w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
            let p = Vec3::new(100., 50., 100.);
            let v = Vec3::X * 2.;
            let jet = actor(2, KindOf::Aircraft, p);
            register_body(&mut w, actor(1, KindOf::Aircraft, p + v * 5.));
            for (id, side) in [(3, -1.), (4, 1.)] {
                register_body(
                    &mut w,
                    actor(id, KindOf::Structure, p + Vec3::Z * side * 6.2),
                );
            }
            let mut overhead = actor(5, KindOf::Aircraft, p + offset);
            overhead.movement.velocity = motion;
            register_body(&mut w, overhead);
            let step = TravelPass::default().advance(&w, &jet, p + v, v);
            assert_eq!(
                step.end.y > p.y,
                should_climb,
                "{offset:?} {motion:?} {step:?}"
            );
            if !should_climb {
                assert_eq!(step.end.y, p.y);
                assert!(step.end.x < p.x + v.x && step.velocity.x < v.x);
            }
        }
    }

    #[test]
    fn aircraft_crossing_an_entire_airframe_respects_altitude_and_exclusions() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let hovering = actor(1, KindOf::Aircraft, Vec3::new(150., 50., 100.));
        world.partition_manager.register_object_geometry(
            1,
            150.,
            100.,
            super::super::collide_dispatch::host_object_footprint(&hovering),
        );
        world.objects.insert(hovering.id, hovering);
        let mut plane = actor(2, KindOf::Aircraft, Vec3::new(20., 50., 100.));
        let d = Vec3::X * 300.;
        let cross = |o: &Object| world.sweep_travel(o, o.get_position() + d, d);
        let TravelStep {
            end: p,
            velocity: v,
            ..
        } = cross(&plane);
        assert!((145.9..146.).contains(&p.x), "{p:?}");
        assert_eq!(v, Vec3::ZERO);
        plane.ignored_obstacle_id = Some(ObjectId(1));
        assert_eq!(cross(&plane), TravelStep::free(plane.get_position() + d, d));
        plane.ignored_obstacle_id = None;
        plane.set_position(plane.get_position().with_y(61.));
        assert_eq!(cross(&plane), TravelStep::free(plane.get_position() + d, d));
    }

    #[test]
    fn grounded_gravity_preserves_landing_input_without_reserving_a_second_path() {
        use crate::game_logic::object::MotionContact;
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        for (id, height, velocity, traces) in [
            (1, 0., -Vec3::Y * 0.15, 0),
            (2, 0., Vec3::Y * 0.15, 1),
            (3, 0.1, -Vec3::Y * 0.15, 1),
            (4, 0., Vec3::new(1., -0.15, 0.), 1),
        ] {
            let at = Vec3::new(50. * id as f32, height, 100.);
            let mut unit = actor(id, KindOf::Vehicle, at);
            unit.loco_appearance = LocomotorAppearance::Treads;
            unit.ground_height = 0.;
            unit.physics_motion.allow_to_fall = false;
            unit.movement.velocity = velocity;
            let expected = unit.motion_destination(world.frame);
            register_body(&mut world, unit);
            let mut pass = TravelPass::default();
            let proposal = world.swept_motion_start(ObjectId(id), 0., &mut pass);
            assert!(matches!(proposal, MotionContact::Swept(0., p) if p == expected), "{id}");
            assert_eq!(pass.segments.len(), traces, "{id}");
        }
    }

    #[test]
    fn rear_axle_can_turn_without_swinging_the_chassis_into_a_wall() {
        for blocked in [false, true] {
            let mut world = GameLogic::new();
            world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
            let from = Vec3::new(85., 12.5, 100.01);
            let mut car = actor(1, KindOf::Vehicle, from);
            car.loco_appearance = LocomotorAppearance::WheelsFour;
            car.turn_pivot_offset = -0.5;
            car.set_orientation(0.);
            let id = car.id;
            register_body(&mut world, car);
            if blocked {
                let grid = &mut world.pathfinding_system.grid;
                grid.set_cell_obstacle(grid.world_to_grid(from - Vec3::Z), false, false);
            }
            world.rotate_owned_pivot_with_effects(
                id, from - Vec3::Z * 50., 0.05, 1, &mut Default::default(),
            ).unwrap();
            let car = &world.objects[&id];
            let end = car.get_position();
            assert!((car.get_orientation() - 0.05).abs() < 0.001);
            assert_eq!(from.y, end.y);
            assert_eq!(end.z >= 100., blocked, "{end:?}");
            assert!(world.pathfinding_system.grid.solid_contact(from, end, false).is_none());
        }
    }

    #[test]
    fn deflection_off_a_rotated_wall_must_stay_on_open_ground() {
        let mut world = GameLogic::new();
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let from = Vec3::new(85., 0., 100.1);
        let mut car = actor(1, KindOf::Vehicle, from);
        car.loco_appearance = LocomotorAppearance::Treads;
        let mut wall = actor(2, KindOf::Structure, from + Vec3::new(5.6, 0., 2.8));
        wall.set_orientation(-std::f32::consts::FRAC_PI_4);
        register_body(&mut world, wall);
        let run = |w: &GameLogic| {
            TravelPass::default().advance(w, &car, from + Vec3::X * 2., Vec3::X * 60.)
        };
        let free = run(&world);
        assert!(free.end.z < 100., "{free:?}");
        let grid = &mut world.pathfinding_system.grid;
        grid.set_cell_obstacle(grid.world_to_grid(free.end), false, false);
        let guarded = run(&world);
        assert!(guarded.blocked && guarded.end.x > from.x, "{guarded:?}");
        assert!(world.pathfinding_system.grid.solid_contact(from, guarded.end, false).is_none());
    }

    #[test]
    fn off_map_endpoints_cannot_skip_walls_or_pinched_corners() {
        let mut grid = PathfindingGrid::new(400., 400., 10.);
        let from = Vec3::new(5., 0., 5.);
        for p in [from + Vec3::X * 10., from + Vec3::Z * 10.] {
            grid.set_cell_obstacle(grid.world_to_grid(p), false, false);
        }
        for to in [Vec3::new(500., 0., 5.), Vec3::new(500., 0., 500.)] {
            let hit = grid.solid_contact(from, to, false).unwrap();
            assert!((9.9..10.).contains(&hit.x), "{hit:?}");
        }
    }

    #[test]
    fn crossing_segments_respect_time_and_altitude_in_both_orders() {
        for (kind, peer) in [
            (KindOf::Aircraft, KindOf::Aircraft),
            (KindOf::Vehicle, KindOf::Vehicle),
            (KindOf::Infantry, KindOf::Infantry),
            (KindOf::Infantry, KindOf::Vehicle),
        ] {
            for reverse in [false, true] {
                for (x, y, blocked) in [(150., 0., true), (220., 0., false), (150., 30., false)] {
                    let mut w = GameLogic::new();
                    w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
                    let height = if kind == KindOf::Aircraft { 50. } else { 0. };
                    let mut paths = [
                        (actor(1, kind, Vec3::new(50., height, 150.)), Vec3::X * 200.),
                        (
                            actor(2, peer, Vec3::new(x, height + y, 50.)),
                            Vec3::Z * 200.,
                        ),
                    ];
                    if kind != peer {
                        paths[0].0.loco_appearance = LocomotorAppearance::LegsTwo;
                        paths[1].0.loco_appearance = LocomotorAppearance::Treads;
                        for (actor, _) in &mut paths {
                            actor.owner_player_id = Some(1);
                        }
                    }
                    if reverse {
                        paths.reverse();
                    }
                    let mut pass = TravelPass::default();
                    for (index, (mut o, v)) in paths.into_iter().enumerate() {
                        let target = o.get_position() + v;
                        let end = pass.advance(&w, &o, target, v).end;
                        if index == 1 && blocked {
                            let along = if reverse { end.x } else { end.z };
                            let limit = if reverse { 146. } else { 144. };
                            assert!((limit - 0.1..limit).contains(&along), "{end:?}");
                        } else {
                            assert_eq!(end, target);
                        }
                        o.set_position(end);
                        w.objects.insert(o.id, o);
                    }
                }
            }
        }
    }

    #[test]
    fn a_structure_stops_overrun_before_the_tree_behind_it() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut vehicle = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
        vehicle.crusher_level = 2;
        let mut tree = actor(2, KindOf::Immobile, Vec3::new(130., 0., 100.));
        tree.topple_data = Some(Default::default());
        let mut wall = actor(3, KindOf::Structure, Vec3::new(90., 0., 100.));
        wall.team = Team::GLA;
        wall.crushable_level = 0;
        for o in [tree, wall] {
            w.partition_manager.register_object_geometry(
                o.id.0,
                o.get_position().x,
                100.,
                super::super::collide_dispatch::host_object_footprint(&o),
            );
            w.objects.insert(o.id, o);
        }
        let TravelStep {
            end,
            velocity: speed,
            blocked,
        } = w.sweep_travel(&vehicle, Vec3::new(280., 0., 100.), Vec3::X * 250.);
        assert!((85.9..86.).contains(&end.x), "{end:?}");
        assert!(blocked);
        assert_eq!(speed, Vec3::ZERO);
    }

    #[test]
    fn approaching_ranks_share_the_gap_and_keep_their_sideways_motion() {
        let mut w = GameLogic::new();
        for (id, x, sign) in [(1, 100., 1.), (2, 106., -1.)] {
            let mut o = actor(id, KindOf::Vehicle, Vec3::new(x, 0., 100.));
            o.owner_player_id = Some(1);
            o.loco_appearance = LocomotorAppearance::Treads;
            o.movement.velocity = Vec3::new(60., 0., 10.) * sign;
            register_body(&mut w, o);
        }
        let crowd = super::super::crowd::Crowd::survey(&w);
        for (id, sign) in [(1, 1.), (2, -1.)] {
            let o = &w.objects[&ObjectId(id)];
            let slide = crowd.rank_stride(o, o.movement.velocity, 0.1);
            assert!(slide.abs_diff_eq(Vec3::new(10., 0., 10.) * sign, 0.001), "{slide:?}");
            let retreat = -o.movement.velocity;
            assert!(crowd.rank_stride(o, retreat, 0.1).abs_diff_eq(retreat, 0.001));
        }
    }

    #[test]
    fn opposing_ranks_take_opposite_sides_and_a_third_neighbor_cannot_lock_the_lane() {
        let mut w = GameLogic::new();
        let tank = |id, x, z, sign: f32| {
            let mut o = actor(id, KindOf::Vehicle, Vec3::new(x, 0., z));
            o.owner_player_id = Some(1);
            o.loco_appearance = LocomotorAppearance::Treads;
            o.movement.velocity = Vec3::X * (40. * sign);
            o
        };
        register_body(&mut w, tank(1, 100., 100., 1.));
        register_body(&mut w, tank(2, 104., 100., -1.));
        let stride = |world: &GameLogic, id| {
            let o = &world.objects[&ObjectId(id)];
            super::super::crowd::Crowd::survey(world).rank_stride(o, o.movement.velocity, 0.1)
        };
        let a = stride(&w, 1);
        let b = stride(&w, 2);
        assert!(a.z * b.z < 0. && a.x == 0. && b.x == 0.);
        register_body(&mut w, tank(3, 102., 104., -1.));
        for (id, sign) in [(1, 1.), (2, -1.)] {
            let v = stride(&w, id);
            assert!(v.x * sign > 0. && v.length() <= 40.);
        }
    }

    #[test]
    fn fast_tread_cannot_skip_over_a_friendly_pedestrian() {
        let mut w = GameLogic::new();
        w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut tank = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
        tank.owner_player_id = Some(1);
        tank.loco_appearance = LocomotorAppearance::Treads;
        tank.crusher_level = 3;
        let mut man = actor(2, KindOf::Infantry, Vec3::new(130., 0., 100.));
        man.owner_player_id = Some(1);
        man.loco_appearance = LocomotorAppearance::LegsTwo;
        man.crushable_level = 0;
        man.has_squish_collide = true;
        register_body(&mut w, man);
        let step = w.sweep_travel(&tank, Vec3::new(280., 0., 100.), Vec3::X * 250.);
        assert!(step.blocked && step.end.x <= 126.);
    }

    #[test]
    fn armor_right_of_way_is_directional_and_never_overrides_ownership() {
        for (driver, parked, same_owner, crush) in [
            (2, 2, false, false),
            (2, 3, false, false),
            (3, 2, false, true),
            (3, 2, true, false),
        ] {
            let mut w = GameLogic::new();
            w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
            w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
            let mut a = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
            a.loco_appearance = LocomotorAppearance::Treads;
            a.owner_player_id = Some(1);
            a.crusher_level = driver;
            a.crushable_level = driver;
            a.movement.velocity = Vec3::X * 250.;
            let mut b = actor(2, KindOf::Vehicle, Vec3::new(130., 0., 100.));
            b.loco_appearance = LocomotorAppearance::Treads;
            b.owner_player_id = Some(if same_owner { 1 } else { 2 });
            b.crusher_level = parked;
            b.crushable_level = parked;
            // Bad content should never make a tank behave like a pedestrian.
            b.has_squish_collide = true;
            assert_eq!(a.can_crush_or_squish(&b, false), crush);
            register_body(&mut w, b);
            let step = w.sweep_travel(&a, Vec3::new(280., 0., 100.), a.movement.velocity);
            assert_eq!(step.blocked, !crush, "{driver} vs {parked}, same owner {same_owner}");
            if crush {
                assert!((130.0..134.0).contains(&step.end.x), "{:?}", step.end);
            } else {
                assert!(step.end.x <= 126., "{:?}", step.end);
            }
        }
    }

    #[test]
    fn fast_vehicle_delivers_a_real_contact_before_it_passes_a_tree_or_infantry() {
        for tree in [false, true] {
            let mut w = GameLogic::new();
            // The original crush modules. Enhanced has run_over.rs instead.
            w.motion_rules = generals_sim::world_rules::MotionRules::Classic;
            w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
            let mut vehicle = actor(1, KindOf::Vehicle, Vec3::new(30., 0., 100.));
            vehicle.crusher_level = 2;
            vehicle.movement.velocity = Vec3::X * 250.;
            let mut target = actor(
                2,
                if tree {
                    KindOf::Immobile
                } else {
                    KindOf::Infantry
                },
                Vec3::new(130., 0., 100.),
            );
            target.team = Team::GLA;
            if tree {
                target.topple_data = Some(Default::default());
            } else {
                target.crushable_level = 0;
                target.has_squish_collide = true;
            }
            w.partition_manager.register_object_geometry(
                2,
                130.,
                100.,
                super::super::collide_dispatch::host_object_footprint(&target),
            );
            w.objects.insert(target.id, target);
            let id = vehicle.id;
            w.objects.insert(id, vehicle);
            let end = w.sweep_locomotor_step(
                id,
                Vec3::new(280., 0., 100.),
                false,
                &mut TravelPass::default(),
            );
            assert!((126.0..130.).contains(&end.x), "{end:?}");
            let mover = w.objects.get_mut(&id).unwrap();
            assert_eq!(mover.movement.velocity.x, 250.);
            assert!(!mover.is_blocked);
            mover.set_position(end);
            assert!(
                super::super::collide_dispatch::host_geom_collides(
                    &w.objects[&id],
                    &w.objects[&ObjectId(2)]
                )
                .is_some()
            );
            w.try_physics_collide(id, ObjectId(2), 2.).unwrap();
            if tree {
                let fall = w.objects[&ObjectId(2)].topple_data.as_ref().unwrap();
                assert!(!fall.is_able_to_be_toppled() && fall.dir_x > 0.);
            } else {
                w.try_physics_collide(ObjectId(2), id, 2.).unwrap();
                assert!(!w.objects[&ObjectId(2)].is_alive());
            }
        }
    }

    #[test]
    fn head_on_ground_traffic_cannot_swap_places() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut pass = TravelPass::default();
        for (id, x) in [(1, 40.), (2, 240.)] {
            let o = actor(id, KindOf::Vehicle, Vec3::new(x, 0., 100.));
            world.partition_manager.register_object_geometry(
                id,
                x,
                100.,
                super::super::collide_dispatch::host_object_footprint(&o),
            );
            world.objects.insert(o.id, o);
        }
        for (id, dx) in [(1, 250.), (2, -250.)] {
            let id = ObjectId(id);
            let goal = world.objects[&id].get_position() + Vec3::X * dx;
            let end = world.sweep_locomotor_step(id, goal, false, &mut pass);
            world.objects.get_mut(&id).unwrap().set_position(end);
        }
        let a = world.objects[&ObjectId(1)].get_position();
        let b = world.objects[&ObjectId(2)].get_position();
        assert!(a.x + 4. <= b.x, "{a:?} {b:?}");
    }

    #[test]
    fn flight_legs_only_exempt_their_own_pad() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        for (id, x) in [(1, 80.), (2, 160.)] {
            let wall = actor(id, KindOf::Structure, Vec3::new(x, 0., 100.));
            w.partition_manager.register_object_geometry(
                id,
                x,
                100.,
                super::super::collide_dispatch::host_object_footprint(&wall),
            );
            w.objects.insert(wall.id, wall);
        }
        let start = Vec3::new(30., 5., 100.);
        let to = start + Vec3::X * 240.;
        for landing in [false, true] {
            for helicopter in [false, true] {
                let mut jet = actor(3, KindOf::Aircraft, start);
                jet.allow_invalid_position = true;
                if helicopter {
                    w.heli_takeoff_or_landing.set_motion(
                        jet.id,
                        generals_sim::helipad_motion::HelipadMotion::new(
                            ObjectId(1),
                            start,
                            to,
                            landing,
                        ),
                    );
                } else {
                    w.heli_takeoff_or_landing.remove(jet.id);
                    jet.producer_id = Some(ObjectId(1));
                    jet.jet_ai.takeoff_in_progress = !landing;
                    jet.jet_ai.landing_in_progress = landing;
                }
                let TravelStep {
                    end, velocity: v, ..
                } = w.sweep_travel(&jet, to, to - start);
                assert!((155.9..156.).contains(&end.x), "{end:?}");
                assert_eq!(v, Vec3::ZERO);
            }
        }
    }

    #[test]
    fn ridge_between_clear_endpoints_survives_long_steps_in_both_directions() {
        let a = Vec3::new(3., 5., 2.);
        let b = Vec3::new(1603., 5., 2.);
        for (start, end, x) in [(a, b, 795.), (b, a, 805.)] {
            let t = ridge_hit(start, end, |p| (10. - (p.x - 800.).abs()).max(0.)).unwrap();
            assert!((start.lerp(end, t).x - x).abs() < 0.001);
        }
    }

    #[test]
    fn inertial_step_stops_at_a_grid_wall() {
        let mut w = GameLogic::new();
        w.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let grid = &mut w.pathfinding_system.grid;
        grid.set_cell_obstacle(grid.world_to_grid(Vec3::new(105., 0., 105.)), false, false);
        let mut car = actor(3, KindOf::Vehicle, Vec3::new(20., 0., 105.));
        car.loco_appearance = LocomotorAppearance::Treads;
        car.movement.velocity = Vec3::X * 250.;
        let id = car.id;
        w.objects.insert(id, car);
        let motion = w.swept_motion_start(id, 0., &mut TravelPass::default());
        w.drive_owned_contact_with_effects(
            id,
            motion,
            Object::step_motion_contact_with_effects,
            &mut Default::default(),
        )
        .unwrap();
        let p = w.objects[&id].get_position();
        assert!((97.9..98.).contains(&p.x), "{p:?}");
        assert_eq!(w.objects[&id].movement.velocity.x, 0.);
    }

    #[test]
    fn crowded_sweep_keeps_the_wall_and_notices_a_new_arrival() {
        let mut w = GameLogic::new();
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud.init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.).unwrap();
        w.partition_manager.configure_grid_from_shroud(&shroud);
        let at = Vec3::new(60., 0., 60.);
        for id in 1..=96 {
            let mut man = actor(id, KindOf::Infantry, at);
            man.loco_appearance = LocomotorAppearance::LegsTwo;
            register_body(&mut w, man);
        }
        register_body(&mut w, actor(97, KindOf::Structure, at));
        let mut cells = WalkerCells::default();
        let mut obstacles = |world: &GameLogic| {
            let rows = world.partition_manager.cell_slice(1, 1).unwrap();
            cells.blockers(world, (1,1), rows, Exclusion::Walkers)
                .iter().map(|r| r.id).collect::<Vec<_>>()
        };
        assert_eq!(obstacles(&w), [97]);
        w.partition_manager.unregister_object(97);
        register_body(&mut w, actor(98, KindOf::Vehicle, at));
        assert_eq!(obstacles(&w), [98]);
    }

    #[test]
    fn a_single_wall_stops_every_driver_regardless_of_its_place_in_a_dense_cell() {
        let mut w = GameLogic::new();
        w.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut shroud = generals_sim::shroud::ShroudManager::new();
        shroud.init_shroud_grid_at_origin_with_cell_size([0., 0.], 160., 160., 40.).unwrap();
        w.partition_manager.configure_grid_from_shroud(&shroud);
        let start = Vec3::new(50., 0., 60.);
        for id in 1..=130 {
            register_body(&mut w, actor(id, KindOf::Vehicle, start + Vec3::X * 20.));
        }
        register_body(&mut w, actor(131, KindOf::Structure, start + Vec3::X * 4.5));
        let mut pass = TravelPass::default();
        for id in 200..210 {
            let mut driver = actor(id, KindOf::Vehicle, start);
            driver.loco_appearance = LocomotorAppearance::WheelsFour;
            let step = pass.advance(&w, &driver, start + Vec3::X, Vec3::X * 30.);
            assert!(step.blocked && (50.4..=50.5).contains(&step.end.x), "driver {id}: {:?}", step.end);
        }
    }

    #[test]
    fn crowded_cell_bounds_keep_every_exact_contact() {
        let actors: Vec<_> = (0..256)
            .map(|i| {
                actor(
                    i + 1,
                    KindOf::Infantry,
                    Vec3::new((i % 16) as f32 * 4., 0., (i / 16) as f32 * 4.),
                )
            })
            .collect();
        let mut pairs = 0;
        let mut admitted = 0;
        for (i, a) in actors.iter().enumerate() {
            let bounds = ContactBounds::of(a);
            for b in &actors[..i] {
                pairs += 1;
                if bounds.may_touch(b) {
                    admitted += 1;
                } else {
                    assert!(super::super::collide_dispatch::host_geom_collides(a, b).is_none());
                }
            }
        }
        let run = |filtered: bool| {
            let now = std::time::Instant::now();
            let mut count = 0;
            for (i, a) in actors.iter().enumerate() {
                let bounds = ContactBounds::of(a);
                for b in &actors[..i] {
                    if (!filtered || bounds.may_touch(b))
                        && super::super::collide_dispatch::host_geom_collides(a, b).is_some()
                    {
                        count += 1;
                    }
                }
            }
            (count, now.elapsed())
        };
        let (reference, full) = run(false);
        let (actual, filtered) = run(true);
        assert_eq!(reference, actual);
        eprintln!(
            "Crowd bounds admitted {admitted}/{pairs}, {actual} contacts, full {full:?}, filtered {filtered:?}"
        );
        assert!(admitted > 0 && admitted < pairs / 8);
    }
}
