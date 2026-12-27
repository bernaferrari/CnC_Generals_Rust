//! Group and formation movement destination decisions owned by the simulation.
//!
//! C++ authority: `AIGroup::computeIndividualDestination` (AIGroup.cpp:456-482),
//! `friend_moveInfantryToPos` destination packing (AIGroup.cpp:661-1014),
//! `friend_moveVehicleToPos` (AIGroup.cpp:1247-1478), `clampWaypointPosition`
//! and `groupMoveToPosition` (AIGroup.cpp:1492-1727), `groupScatter` and
//! `groupTightenToPosition` including `getHelicopterOffset`
//! (AIGroup.cpp:1736-1904). `AIMoveToState::onEnter` consumes the resulting
//! group speed for stamped formations at AIStates.cpp:2035-2041 and
//! AIStates.cpp:3256-3263.
//!
//! The functions here own ordering, membership gates, offsets, lane assignment,
//! and scalar arithmetic. Hosts supply normalized object facts and execute all
//! object mutation, path storage/search, terrain probes, command admission,
//! audio, stealth mood effects, and presentation.
//!
//! Shipped Main adaptations preserved here rather than silently "corrected":
//! bounding radii are host-normalized geometry facts (unauthored geometry may
//! use selection radius); locomotor move priority is the authored
//! `GroupMovementPriority` when every member has a bound locomotor, and
//! otherwise falls back to march-speed tertiles;
//! coordinates are the host Y-up XZ ground plane rather than original XY; and
//! zero-length scatter/relative offsets use the host's deterministic fallback
//! instead of relying on normalized zero-vector behavior.

use generals_game_domain::math::PortableMath as _;
use crate::pathfinding::group::{
    is_group_gather_target, GroupColumnConfig,
};
use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use generals_game_domain::ObjectId;
use glam::Vec3Swizzles;
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// C++ `STD_WAYPOINT_CLAMP_MARGIN` (AIGroup.cpp:1494).
pub const STD_WAYPOINT_CLAMP_MARGIN: f32 = 4.0 * PATHFIND_CELL_SIZE_F;
/// C++ `STD_AIRCRAFT_EXTRA_MARGIN` (AIGroup.cpp:1495).
pub const STD_AIRCRAFT_EXTRA_MARGIN: f32 = 10.0 * PATHFIND_CELL_SIZE_F;

/// Host-normalized object facts consumed by group movement planning.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupMovementFacts {
    pub id: ObjectId,
    pub position: Vec3,
    pub bounding_radius: f32,
    pub formation_id: u32,
    pub formation_offset: Vec2,
    pub alive: bool,
    /// DISABLED_HELD or any containing parent in the shipped host model.
    pub held_or_contained: bool,
    /// Exact C++ `isDisabledByType(DISABLED_HELD)` fact. Column marching uses
    /// this narrower gate; the broader containing-parent fact is for group
    /// membership/destination planning.
    pub disabled_held: bool,
    pub immobile: bool,
    pub structure: bool,
    /// Host AIUpdate stand-in: mobile or able to attack.
    pub has_ai: bool,
    pub can_move: bool,
    pub infantry: bool,
    pub vehicle: bool,
    pub aircraft: bool,
    pub airborne_target: bool,
    pub produced_at_helipad: bool,
    /// C++ KINDOF_MOB_NEXUS, which excludes infantry from column marching.
    pub mob_nexus: bool,
    pub doing_ground_movement: bool,
    pub cliff_jumper: bool,
    /// Raw authored/template march speed. Members without a bound locomotor
    /// fall back to march-speed priority tertiles.
    pub max_speed: f32,
    /// Authored C++ `LocomotorTemplate::m_movePriority` of the current
    /// locomotor (0 back, 1 middle, 2 front), when one is bound.
    pub move_priority: Option<i32>,
    /// Effective current maximum speed used by C++ `AIGroup::getSpeed`.
    pub effective_max_speed: f32,
    /// Body damage state at the C++ movement-penalty state or worse.
    pub movement_penalty_or_worse: bool,
}

impl GroupMovementFacts {
    /// C++ AIGroup tighten/scatter/move-bbox member filter
    /// (AIGroup.cpp:1625-1635, :1763, :1861). The host adaptation also treats
    /// structures as non-movers and requires a living object.
    pub fn receives_move(self) -> bool {
        self.alive && !self.held_or_contained && !self.immobile && !self.structure && self.has_ai
    }

    /// C++ `getMinMaxAndCenter` member admission: skip held/no-AI members
    /// (AIGroup.cpp:339-362). Immobile objects with AI remain counted there.
    pub fn counts_in_group_bounds(self) -> bool {
        self.alive && !self.held_or_contained && self.has_ai
    }
}

/// C++ `AIGroup::getMinMaxAndCenter` aggregate facts (XZ host plane).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupBoundsCenter {
    pub min: Vec2,
    pub max: Vec2,
    pub center: Vec3,
    pub count: u32,
}

pub fn evaluate_group_bounds_center(members: &[GroupMovementFacts]) -> Option<GroupBoundsCenter> {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    let mut sum = Vec3::ZERO;
    let mut count = 0u32;
    for member in members
        .iter()
        .copied()
        .filter(|m| m.counts_in_group_bounds())
    {
        let p = member.position;
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_z = min_z.min(p.z);
        max_z = max_z.max(p.z);
        sum += p;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some(GroupBoundsCenter {
        min: Vec2::new(min_x, min_z),
        max: Vec2::new(max_x, max_z),
        center: sum / count as f32,
        count,
    })
}

/// C++ `AIGroup::getSpeed` / `recompute` slowest-valid-member decision
/// (AIGroup.cpp:121-127, :391-428). Heavily damaged members do not drag the
/// group down. Returns zero when no positive-speed member participates.
pub fn evaluate_group_speed(members: &[GroupMovementFacts]) -> f32 {
    let mut best = f32::INFINITY;
    let mut saw = false;
    for member in members {
        if !member.alive
            || !member.can_move
            || member.immobile
            || member.structure
            || member.held_or_contained
            || member.movement_penalty_or_worse
        {
            continue;
        }
        let speed = member.effective_max_speed.max(0.0);
        if speed > 0.0 && speed < best {
            best = speed;
            saw = true;
        }
    }
    if saw {
        best
    } else {
        0.0
    }
}

/// Speed factor consumed by the host locomotor. `use_group=false` is the
/// FAST_AS_POSSIBLE reset in AIStates.cpp:137-139; otherwise the member is
/// capped to the group speed without being accelerated beyond its own maximum.
pub fn evaluate_group_speed_factor(use_group: bool, group_speed: f32, max_speed: f32) -> f32 {
    if !use_group {
        return 1.0;
    }
    if group_speed > 0.0 && max_speed > 1.0e-4 {
        (group_speed / max_speed).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// C++ formation admission in `groupMoveToPosition`: the first counted
/// member's nonzero formation id with at least two counted members, canceled
/// by helipad production or airborne fixed-wing aircraft
/// (AIGroup.cpp:1543, :1575-1586). This intentionally preserves the shipped
/// Main behavior of testing the first counted id rather than proving that all
/// counted ids match.
pub fn evaluate_stamped_formation(members: &[GroupMovementFacts]) -> bool {
    let mut first_id = None;
    let mut count = 0u32;
    for member in members
        .iter()
        .copied()
        .filter(|m| !m.held_or_contained && m.has_ai)
    {
        if member.produced_at_helipad || (member.aircraft && member.airborne_target) {
            return false;
        }
        if first_id.is_none() {
            first_id = Some(member.formation_id);
        }
        count += 1;
    }
    matches!(first_id, Some(id) if id != 0) && count >= 2
}

/// C++ `computeIndividualDestination` with `isFormation=false`
/// (AIGroup.cpp:456-482). Terrain height adjustment and pathfinder goal
/// registration are execution effects left to the host.
pub fn compute_individual_destination(
    pos: Vec3,
    center: Vec3,
    group_dest: Vec3,
    bounding_radius: f32,
) -> Vec3 {
    let mut dx = pos.x - center.x;
    let mut dz = pos.z - center.z;
    let mut length = (dx * dx + dz * dz).sqrt();
    let max_length = 6.0 * bounding_radius.max(0.0);
    if length > max_length {
        length = max_length;
    }
    if length > 1e-6 {
        let nlen = (dx * dx + dz * dz).sqrt().max(1e-6);
        dx = (dx / nlen) * length;
        dz = (dz / nlen) * length;
    } else {
        dx = 0.0;
        dz = 0.0;
    }
    Vec3::new(group_dest.x + dx, group_dest.y, group_dest.z + dz)
}

fn translation_plan(
    members: &[GroupMovementFacts],
    destination: Vec3,
    mut clear: impl FnMut(ObjectId, Vec3, Vec3) -> bool,
    max_blocked: usize,
) -> Option<Vec<(ObjectId, Vec3)>> {
    if members.len() < 2 || !destination.is_finite() || members.iter().any(|m| {
        !m.receives_move() || !m.can_move || m.aircraft || m.mob_nexus
            || !m.doing_ground_movement || !m.position.is_finite()
    }) {
        return None;
    }
    let group = evaluate_group_bounds_center(members)?;
    let delta = (destination - group.center).with_y(0.);
    let pitch = members.iter().map(|m| 2. * m.bounding_radius)
        .fold(PATHFIND_CELL_SIZE_F, f32::max);
    let extent = (group.max - group.min).max_element();
    if extent > 3. * pitch * (members.len() as f32).sqrt()
        || delta.length() > extent.max(12. * PATHFIND_CELL_SIZE_F) * 1.5
    {
        return None;
    }
    let mut deferred = Vec::new();
    let mut goals = Vec::with_capacity(members.len());
    for m in members {
        let goal = (m.position + delta).with_y(destination.y);
        if clear(m.id, m.position, goal) {
            goals.push((m.id, goal));
        } else if deferred.len() >= max_blocked {
            return None;
        } else {
            deferred.push((m.id, goal));
        }
    }
    goals.extend(deferred);
    Some(goals)
}

/// Local rank-preserving translation for enhanced player movement. Up to half
/// of the group may be momentarily obstructed; obstructed members keep their
/// translated goals but dispatch after the clear members.
pub fn local_group_goals(
    members: &[GroupMovementFacts],
    destination: Vec3,
    clear: impl FnMut(ObjectId, Vec3, Vec3) -> bool,
) -> Option<Vec<(ObjectId, Vec3)>> {
    translation_plan(members, destination, clear, members.len() / 2)
}

/// Room a foot soldier keeps to the next man.
const MAN_ROOM: f32 = 10.;

/// Somebody who already stands near the destination and is not part of the group.
#[derive(Clone, Copy, Debug)]
pub struct Bystander {
    pub at: Vec2,
    pub radius: f32,
    pub infantry: bool,
}

/// At this size, laying out a connected field of ranks costs less than
/// relaxing every soldier against every parked hull.
pub const MASS_ORDER: usize = 144;

/// Partition both clouds on the same axis. Each half receives exactly as
/// many places as it has movers. No pairwise assignment matrix or swaps.
fn match_ranks(rows: &mut [&GroupMovementFacts], slots: &mut [Vec2]) {
    if rows.len() < 2 { return; }
    let (lo, hi) = slots.iter().fold((slots[0], slots[0]), |(lo, hi), &p| (lo.min(p), hi.max(p)));
    // Split on the widest *shared* spread. A long north/south column
    // arriving at a square formation should not weave through itself.
    let (start, end) = rows.iter().fold((rows[0].position.xz(), rows[0].position.xz()),
        |(lo,hi), m| (lo.min(m.position.xz()), hi.max(m.position.xz())));
    let spread = (hi - lo) * (end - start);
    let axis = usize::from(spread.y > spread.x);
    let mid = rows.len() / 2;
    rows.select_nth_unstable_by(mid, |a, b| {
        let (x, y) = (a.position.xz(), b.position.xz());
        x[axis].total_cmp(&y[axis]).then(x[1-axis].total_cmp(&y[1-axis])).then(a.id.cmp(&b.id))
    });
    slots.select_nth_unstable_by(mid, |a, b| {
        a[axis].total_cmp(&b[axis]).then(a[1-axis].total_cmp(&b[1-axis]))
    });
    let (left, right) = rows.split_at_mut(mid);
    let (a, b) = slots.split_at_mut(mid);
    match_ranks(left, a);
    match_ranks(right, b);
}

/// Fill staggered ranks outwards from the click, skipping buildings, cliffs
/// and existing reservations. Give infantry the near edge before the much
/// wider vehicle ranks surround them and cut off the approach.
fn mass_ranks(
    members: &[GroupMovementFacts],
    goal: Vec2,
    y: f32,
    bystanders: &[Bystander],
    clear: &impl Fn(ObjectId, Vec2, bool) -> bool,
) -> Option<Vec<(ObjectId, Vec3)>> {
    let (mut foot, mut armor): (Vec<_>, Vec<_>) = members.iter().partition(|m| m.infantry);
    let center = |group: &[&GroupMovementFacts]| {
        group.iter().map(|m| m.position.xz()).sum::<Vec2>() / group.len().max(1) as f32
    };
    let (foot_from, armor_from) = (center(&foot) - goal, center(&armor) - goal);
    let pitch = armor.iter().map(|m| 2. * m.bounding_radius + 2.).fold(MAN_ROOM, f32::max);
    let radius = |n: usize, spacing: f32| (n as f32).sqrt() * spacing * 0.53;
    let (vehicles, men) = (radius(armor.len(), pitch), radius(foot.len(), MAN_ROOM));
    let width = bystanders.iter().map(|b| 2. * b.radius).fold(pitch, f32::max);
    let cell = |p: Vec2| { let v = (p / width).floor(); (v.x as i32, v.y as i32) };
    let mut occupied = HashMap::<_, Vec<(Vec2, f32)>>::new();
    for b in bystanders {
        occupied.entry(cell(b.at)).or_default().push((b.at, b.radius));
    }
    let mut goals = Vec::with_capacity(members.len());
    for (group, spacing, offset, hull) in [
        (&mut foot, MAN_ROOM, foot_from.clamp_length_max(vehicles * 0.75), false),
        (&mut armor, pitch, armor_from.clamp_length_max((vehicles + men) * 0.32), true),
    ] {
        if group.is_empty() { continue; }
        let origin = goal + offset;
        let mut places = Vec::with_capacity(group.len());
        let mut ring = Vec::new();
        // Enumerate concentric hexagonal shells, in order of actual distance
        // within each shell. The lattice itself guarantees mutual clearance.
        let limit = 16 + 2 * ((members.len() + bystanders.len()) as f32).sqrt().ceil() as i32;
        'fill: for r in 0..=limit {
            ring.clear();
            for i in -r..=r {
                let (lo, hi) = ((-r).max(-r - i), r.min(r - i));
                let step = if i.abs() == r { 1 } else { (hi - lo).max(1) };
                for j in (lo..=hi).step_by(step as usize) {
                    ring.push(Vec2::new(i as f32 + 0.5 * j as f32, 0.8660254 * j as f32) * spacing);
                }
            }
            ring.sort_unstable_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
            for delta in &ring {
                let at = origin + *delta;
                let (x, z) = cell(at);
                if !clear(group[places.len()].id, at, hull) { continue; }
                if (z-1..=z+1).any(|j| (x-1..=x+1).any(|i| {
                    occupied.get(&(i,j)).is_some_and(|v| v.iter().any(|&(other, r)|
                        at.distance_squared(other) < (r + spacing * 0.5).powi(2)))
                })) { continue; }
                places.push(at);
                if places.len() == group.len() { break 'fill; }
            }
        }
        if places.len() != group.len() { return None; }
        match_ranks(group, &mut places);
        for (m, at) in group.iter().zip(places) {
            // Mixed surface permissions can differ even within the same rank.
            if !clear(m.id, at, hull) { return None; }
            if !hull { occupied.entry(cell(at)).or_default().push((at, spacing * 0.5)); }
            goals.push((m.id, Vec3::new(at.x, y, at.y)));
        }
    }
    Some(goals)
}

/// Where every ground member of a group ends up when the player sends them
/// somewhere. The group keeps the shape it has: whoever was in front or on the
/// left stays there, so hardly anybody has to cross another's way. A straggling
/// group closes up on the march, a heap makes room. Nobody shares his place,
/// neither with the group nor with a vehicle already parked there. Men who
/// stand about make way for hulls by themselves.
pub fn plan_own_ground(
    members: &[GroupMovementFacts],
    destination: Vec3,
    bystanders: &[Bystander],
    settle: impl Fn(Vec2, bool) -> Vec2,
    clear: impl Fn(ObjectId, Vec2, bool) -> bool,
) -> Vec<(ObjectId, Vec3)> {
    let goal = settle(destination.xz(), members.iter().any(|m| !m.infantry));
    if members.len() >= MASS_ORDER {
        if let Some(goals) = mass_ranks(members, goal, destination.y, bystanders, &clear) {
            return goals;
        }
    }
    let count = members.len().max(1) as f32;
    let center = members.iter().fold(Vec2::ZERO, |sum, m| sum + m.position.xz()) / count;
    // Between two parked hulls a third one can still drive through.
    let size = |m: &GroupMovementFacts| if m.infantry { MAN_ROOM * 0.5 } else { m.bounding_radius * 1.15 + 1. };
    // Radius of a comfortable crowd of this size, and of the one there is.
    let snug = members.iter().map(|m| size(m).powi(2)).sum::<f32>().sqrt() * 1.2;
    let spread = (members.iter().map(|m| m.position.xz().distance_squared(center)).sum::<f32>() * 2. / count).sqrt();
    let scale = (snug / spread.max(1.)).min(1.);
    let mut places: Vec<(Vec2, f32, &GroupMovementFacts)> = members.iter()
        .map(|m| (goal + (m.position.xz() - center) * scale, size(m), m)).collect();
    // Next to a cliff the crowd as a whole moves over. Squeezed against the
    // edge one by one they would all have to cross each other's way.
    for _ in 0..24 {
        let shift = places.iter().map(|p| settle(p.0, !p.2.infantry) - p.0).sum::<Vec2>() / count;
        if shift.length_squared() < 1. { break; }
        for p in &mut places { p.0 += shift * 1.5; }
    }
    let goal = goal + places.iter().map(|p| p.0 - goal - (p.2.position.xz() - center) * scale).sum::<Vec2>() / count;
    places.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.2.id.0.cmp(&b.2.id.0)));
    let widest = places.iter().map(|p| p.1).fold(0., f32::max);
    let minds = |m: &GroupMovementFacts, b: &Bystander| m.infantry || !b.infantry;
    // Who might touch whom, by the patch of ground they stand on. A little
    // more than the widest pair, as they are pushed about during a round.
    let mut patches = Patches::new(widest * 2.4, places.len());
    let mut standing = Patches::new(widest + bystanders.iter().map(|b| b.radius).fold(0., f32::max), bystanders.len());
    for b in bystanders { standing.push(b.at); }
    // What a big crowd has not sorted out by then, the search below does.
    for round in 0..if places.len() > 200 { 50 } else { 90 } {
        // Closing up, then only making room.
        let pull = if round < 30 { 0.04 } else { 0. };
        // Men slip between the hulls: drawn in like them they would all end
        // up in the middle, with the others in their way.
        for p in &mut places { if !p.2.infantry || p.0.distance(goal) > snug { p.0 += (goal - p.0) * pull; } }
        let mut worst = 0f32;
        patches.clear();
        for p in &places { patches.push(p.0); }
        for i in 0..places.len() {
            for n in standing.near(places[i].0) {
                let b = &bystanders[n];
                let apart = places[i].0 - b.at;
                if apart.length_squared() >= (places[i].1 + b.radius).powi(2) { continue; }
                let room = places[i].1 + b.radius - apart.length();
                if room > 0. && minds(places[i].2, b) {
                    places[i].0 += apart.try_normalize().unwrap_or(Vec2::X) * room;
                    worst = worst.max(room);
                }
            }
            for j in patches.beside(i).filter(|&j| j > i) {
                let apart = places[i].0 - places[j].0;
                let both = places[i].1 + places[j].1;
                // Nearly all pairs end here, before the square root.
                if apart.length_squared() >= both * both { continue; }
                let room = both - apart.length();
                if room <= 0. { continue; }
                worst = worst.max(room);
                let push = apart.try_normalize().unwrap_or_else(|| Vec2::from_angle(i as f32 * 2.4)) * room;
                // The bigger one gives way less.
                let share = places[j].1.powi(2) / (places[i].1.powi(2) + places[j].1.powi(2));
                places[i].0 += push * share;
                places[j].0 -= push * (1. - share);
            }
        }
        for p in &mut places { p.0 = settle(p.0, !p.2.infantry); }
        if round >= 30 && worst < 0.5 { break; }
    }
    // Hulls first, from the middle outwards: a man finds a gap anywhere.
    places.sort_by(|a, b| a.2.infantry.cmp(&b.2.infantry)
        .then(a.0.distance_squared(goal).total_cmp(&b.0.distance_squared(goal))).then(a.2.id.0.cmp(&b.2.id.0)));
    // Places given away, by the patch of ground they are on: whatever is in the
    // way of a new one is on the same patch or on one next to it.
    // Hulls and men apart, or a man would go through every other man on ground
    // the size of a tank. Hulls come first, so they have only hulls to mind.
    let mut hulls = Taken::new(widest * 2., places.len());
    let mut men = Taken::new(MAN_ROOM, places.len());
    let spiral: Vec<Vec2> = (0..1200).map(|i| Vec2::from_angle(i as f32 * 2.4) * (i as f32).sqrt()).collect();
    // Ground near the click once given away stays so. Whoever comes later with
    // the same needs goes on searching where the last one stopped.
    let mut full: Vec<(f32, usize)> = Vec::new();
    let mut own: Vec<(ObjectId, Vec3)> = places.iter().map(|&(mark, size, m)| {
        let kind = full.iter().position(|f| f.0 == size).unwrap_or_else(|| { full.push((size, 0)); full.len() - 1 });
        let around = |from: Vec2, step: f32, tries: usize| spiral[..tries].iter().map(move |way| from + *way * step);
        // His mark, close by it, half way back to the click, anywhere near it.
        let free = |at: Vec2| hulls.leaves(at, size) && (!m.infantry || men.leaves(at, size));
        let fits = |at: Vec2| standing.near(at).map(|n| &bystanders[n])
            .all(|b| !minds(m, b) || at.distance(b.at) > (b.radius + size) * 0.88)
            && clear(m.id, at, !m.infantry);
        let at = around(mark, size * 0.7, if m.infantry { 200 } else { 40 })
            .chain(around(mark.lerp(goal, 0.5), size * 0.9, 80))
            .find(|&at| free(at) && fits(at))
            .or_else(|| {
                let step = size * 0.9;
                let gone = &mut full[kind].1;
                while spiral.get(*gone).is_some_and(|way| !free(goal + *way * step)) { *gone += 1; }
                spiral[*gone..].iter().map(|way| goal + *way * step).find(|&at| free(at) && fits(at))
            })
            .unwrap_or(mark);
        if m.infantry { men.give(at, size); } else { hulls.give(at, size); }
        (m.id, Vec3::new(at.x, destination.y, at.y))
    }).collect();
    // Who goes where among equals: so that nobody has to cross another's way
    // and no one has much farther to go than the rest.
    let who: Vec<_> = places.iter().map(|p| (p.2.position.xz(), p.1, p.2.infantry)).collect();
    for _ in 0..8 {
        let mut better = false;
        for i in 0..own.len() {
            for j in i + 1..own.len() {
                if who[i].2 != who[j].2 || (who[i].1 - who[j].1).abs() > 0.05 * who[i].1 { continue; }
                // Less in squares: (a - x)² + (b - y)² against (a - y)² + (b - x)².
                if (who[i].0 - who[j].0).dot(own[i].1.xz() - own[j].1.xz()) < -1. {
                    let at = own[i].1;
                    own[i].1 = own[j].1;
                    own[j].1 = at;
                    better = true;
                }
            }
        }
        if !better { break; }
    }
    own
}

/// Members of a crowd by the patch of ground they stand on. Patches far apart
/// may share a list. That costs a look, no more.
struct Patches {
    side: f32,
    wide: i32,
    patch: Vec<i32>,
    first: Vec<u32>,
    next: Vec<u32>,
}

impl Patches {
    const NOBODY: u32 = u32::MAX;

    fn new(side: f32, count: usize) -> Self {
        let wide = ((count as f32).sqrt() as i32 * 2 + 4).min(160);
        Self { side: side.max(1.), wide, patch: Vec::with_capacity(count), first: vec![Self::NOBODY; (wide * wide) as usize], next: Vec::with_capacity(count) }
    }

    fn clear(&mut self) {
        self.first.fill(Self::NOBODY);
        self.patch.clear();
        self.next.clear();
    }

    fn on(&self, at: Vec2) -> i32 {
        let c = (at / self.side).floor();
        (c.y as i32).rem_euclid(self.wide) * self.wide + (c.x as i32).rem_euclid(self.wide)
    }

    fn push(&mut self, at: Vec2) {
        let patch = self.on(at);
        let first = &mut self.first[patch as usize];
        self.next.push(*first);
        *first = self.patch.len() as u32;
        self.patch.push(patch);
    }

    /// Everyone on this patch or next to it, his own patch first.
    fn around(&self, patch: i32) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = (patch % self.wide, patch / self.wide);
        [0, -1, 1].into_iter().flat_map(move |dy| [0, -1, 1].into_iter().map(move |dx| (dx, dy))).flat_map(move |(dx, dy)| {
            let at = (y + dy).rem_euclid(self.wide) * self.wide + (x + dx).rem_euclid(self.wide);
            let on = |n: u32| (n != Self::NOBODY).then_some(n);
            std::iter::successors(on(self.first[at as usize]), move |&n| on(self.next[n as usize]))
        }).map(|n| n as usize)
    }

    fn near(&self, at: Vec2) -> impl Iterator<Item = usize> + '_ { self.around(self.on(at)) }

    fn beside(&self, member: usize) -> impl Iterator<Item = usize> + '_ { self.around(self.patch[member]) }
}

/// Places given away.
struct Taken { patches: Patches, places: Vec<(Vec2, f32)> }

impl Taken {
    fn new(side: f32, count: usize) -> Self { Self { patches: Patches::new(side, count), places: Vec::with_capacity(count) } }

    fn give(&mut self, at: Vec2, size: f32) {
        self.patches.push(at);
        self.places.push((at, size));
    }

    fn leaves(&self, at: Vec2, size: f32) -> bool {
        self.patches.near(at).map(|n| self.places[n]).all(|(other, r)| at.distance_squared(other) > ((r + size) * 0.88).powi(2))
    }
}

/// Free-move ordering and relative-position preservation from the
/// `groupMoveToPosition` loop (AIGroup.cpp:1637-1694). The nearest member is
/// the center and receives the exact click.
pub fn plan_free_move_destinations(
    members: &[GroupMovementFacts],
    destination: Vec3,
) -> Vec<(ObjectId, Vec3)> {
    if members.is_empty() {
        return Vec::new();
    }
    let mut ordered = members.to_vec();
    ordered.sort_by(|a, b| {
        let da = (a.position.x - destination.x).p_hypot(a.position.z - destination.z);
        let db = (b.position.x - destination.x).p_hypot(b.position.z - destination.z);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    let center = ordered[0].position;
    ordered
        .iter()
        .enumerate()
        .map(|(index, member)| {
            let goal = if index == 0 {
                destination
            } else {
                compute_individual_destination(
                    member.position,
                    center,
                    destination,
                    member.bounding_radius,
                )
            };
            (member.id, goal)
        })
        .collect()
}

fn column_priorities(kind: &[GroupMovementFacts]) -> HashMap<ObjectId, i32> {
    // C++ AIGroup.cpp:819-848 reads getCurLocomotor()->getMovePriority().
    if kind.iter().all(|m| m.move_priority.is_some()) {
        return kind.iter().map(|m| (m.id, m.move_priority.unwrap_or(1))).collect();
    }
    let mut speeds: Vec<(ObjectId, f32)> = kind.iter().map(|m| (m.id, m.max_speed)).collect();
    speeds.sort_by(|a, b| b.1.total_cmp(&a.1));
    let n = speeds.len() as i32;
    let mut out = HashMap::with_capacity(speeds.len());
    for (index, (id, _)) in speeds.iter().enumerate() {
        let index = index as i32;
        let priority = if n < 3 {
            1
        } else if index < speeds.len().div_ceil(3) as i32 {
            2
        } else if index >= 2 * n / 3 {
            0
        } else {
            1
        };
        out.insert(*id, priority);
    }
    out
}

/// C++ min-count + closest-to-desired lane pick (AIGroup.cpp:851-888).
fn pick_min_count_lane(counts: &[i32], lanes: &[usize], desired: i32) -> Option<usize> {
    let min = lanes.iter().map(|&i| counts[i]).min()?;
    let mut best = None;
    let mut best_delta = i32::MAX;
    for &i in lanes {
        if counts[i] != min {
            continue;
        }
        let delta = (desired - i as i32).abs();
        if delta < best_delta {
            best_delta = delta;
            best = Some(i);
        }
    }
    best
}

/// Destination-side packing shared by `friend_moveInfantryToPos` and
/// `friend_moveVehicleToPos`. This is intentionally not full ground-path node
/// following: the shipped Main adaptation keeps only the destination pack.
///
/// Infantry anchors: initial normal sort and desired deltas AIGroup.cpp:755-818,
/// priority-adjusted forward sort :819-833, even-out :838-895, destination
/// stagger/depth :971-992. Vehicle anchors: corresponding simplified pass
/// AIGroup.cpp:1247-1478. Retail `#if 0` disables the vehicle priority pass,
/// so only infantry uses priority ordering here.
pub fn plan_column_kind(
    members: &[GroupMovementFacts],
    destination: Vec3,
    num_columns: i32,
    min_count: i32,
    min_distance: f32,
) -> Option<Vec<(ObjectId, Vec3)>> {
    let infantry = num_columns >= 3;
    let n = members.len() as i32;
    if n < min_count {
        return None;
    }

    let priority_of = column_priorities(members);
    let mut center = Vec3::ZERO;
    for member in members {
        center += member.position;
    }
    center /= members.len() as f32;

    let mut dir_x = destination.x - center.x;
    let mut dir_z = destination.z - center.z;
    let dist = (dir_x * dir_x + dir_z * dir_z).sqrt();
    if dist < min_distance {
        return None;
    }
    dir_x /= dist;
    dir_z /= dist;
    // C++ startVectorNormal (-y,x) on XY; host ground plane XZ uses (-z,x).
    let nx = -dir_z;
    let nz = dir_x;

    let mut ordered: Vec<(ObjectId, f32, f32, i32)> = members
        .iter()
        .map(|member| {
            let dx = member.position.x - center.x;
            let dz = member.position.z - center.z;
            (
                member.id,
                dx * nx + dz * nz,
                dx * dir_x + dz * dir_z,
                *priority_of.get(&member.id).unwrap_or(&1),
            )
        })
        .collect();
    ordered.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let units_to_path = ordered.len() as i32;
    let mut desired: Vec<(i32, i32)> = Vec::with_capacity(ordered.len());
    let half = num_columns / 2;
    for cur_index in 0..units_to_path {
        let mut divisor = ((units_to_path + 1) / num_columns).max(1);
        let mut column_delta = 1 - cur_index / divisor;
        column_delta = column_delta.clamp(-half, half);
        if num_columns == 2 && column_delta == 0 {
            column_delta = -1;
        }
        let wide = if infantry {
            divisor = ((units_to_path + 3) / 5).max(1);
            let mut five = 2 - cur_index / divisor;
            five = five.clamp(-2, 2);
            if units_to_path < 16 {
                five = column_delta;
            }
            five
        } else {
            divisor = ((units_to_path + 1) / 3).max(1);
            let mut three = 1 - cur_index / divisor;
            if three < -1 {
                three = -1;
            }
            if units_to_path < 5 {
                three = column_delta;
            }
            three
        };
        desired.push((column_delta, wide));
    }

    let mut final_order: Vec<usize> = (0..ordered.len()).collect();
    final_order.sort_by(|&a, &b| {
        let (pa, pb) = if infantry {
            (ordered[a].3, ordered[b].3)
        } else {
            (1, 1)
        };
        pb.cmp(&pa).then_with(|| {
            ordered[b]
                .2
                .partial_cmp(&ordered[a].2)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });

    let mut narrow_counts = [0_i32; 3];
    let mut wide_counts = [0_i32; 5];
    let mut assigned = desired.clone();
    let bands: &[i32] = if infantry { &[2, 1, 0] } else { &[1] };
    for &band in bands {
        for &ui in &final_order {
            if infantry && ordered[ui].3 != band {
                continue;
            }
            let (desired_narrow, desired_wide) = desired[ui];
            let narrow_lanes: &[usize] = if infantry { &[0, 1, 2] } else { &[0, 2] };
            if let Some(best) =
                pick_min_count_lane(&narrow_counts, narrow_lanes, desired_narrow + 1)
            {
                narrow_counts[best] += 1;
                assigned[ui].0 = best as i32 - 1;
            }
            let wide_lanes: &[usize] = if infantry {
                &[0, 1, 2, 3, 4]
            } else {
                &[0, 1, 2]
            };
            let wide_desired_index = desired_wide + if infantry { 2 } else { 1 };
            if let Some(best) = pick_min_count_lane(&wide_counts, wide_lanes, wide_desired_index) {
                wide_counts[best] += 1;
                assigned[ui].1 = best as i32 - if infantry { 2 } else { 1 };
            }
            if (infantry && units_to_path < 16) || (!infantry && units_to_path < 5) {
                assigned[ui].1 = assigned[ui].0;
            }
        }
    }

    let mut out = Vec::with_capacity(ordered.len());
    let mut column_factor = [0_i32; 5];
    let dest_width = if infantry {
        PATHFIND_CELL_SIZE_F * 2.2
    } else if units_to_path >= 5 {
        PATHFIND_CELL_SIZE_F * 3.2
    } else {
        PATHFIND_CELL_SIZE_F * 1.5
    };
    for &ui in &final_order {
        let (id, _, _, priority) = ordered[ui];
        let (_, wide) = assigned[ui];
        let factor = column_factor[(wide + 2) as usize];
        column_factor[(wide + 2) as usize] += 1;
        let stagger = if factor & 1 == 1 {
            PATHFIND_CELL_SIZE_F
        } else {
            0.0
        };
        let priority_depth = if infantry {
            (2 - priority) as f32 * PATHFIND_CELL_SIZE_F
        } else {
            0.0
        };
        let depth = factor as f32 * dest_width + priority_depth;
        let goal = Vec3::new(
            destination.x + nx * (wide as f32 * dest_width + stagger),
            destination.y,
            destination.z + nz * (wide as f32 * dest_width + stagger),
        ) - Vec3::new(dir_x, 0.0, dir_z) * depth;
        out.push((id, goal));
    }
    Some(out)
}

/// Split the mixed selection exactly as the host adaptation of
/// `friend_moveInfantryToPos`/`friend_moveVehicleToPos`: each kind packs
/// independently, while un-packed kinds fall back to free movement.
pub fn plan_group_column_destinations(
    members: &[GroupMovementFacts],
    destination: Vec3,
) -> Option<Vec<(ObjectId, Vec3)>> {
    plan_group_column_destinations_with_config(members, destination, GroupColumnConfig::default())
}

/// Authored-`TAiData` variant of [`plan_group_column_destinations`]
/// (`AIGroup.cpp:773`, `:1242`, `AI.cpp:165-167`).
pub fn plan_group_column_destinations_with_config(
    members: &[GroupMovementFacts],
    destination: Vec3,
    config: GroupColumnConfig,
) -> Option<Vec<(ObjectId, Vec3)>> {
    let infantry: Vec<_> = members.iter().copied().filter(|m| m.infantry).collect();
    let vehicles: Vec<_> = members
        .iter()
        .copied()
        .filter(|m| m.vehicle && !m.infantry)
        .collect();
    let mut out = Vec::new();
    if let Some(column) = plan_column_kind(
        &infantry,
        destination,
        3,
        config.min_infantry_for_group,
        config.min_distance_for_group,
    ) {
        out.extend(column);
    }
    if let Some(column) = plan_column_kind(
        &vehicles,
        destination,
        2,
        config.min_vehicles_for_group,
        config.min_distance_for_group,
    ) {
        out.extend(column);
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Full destination planning for `AIGroup::groupMoveToPosition` free and
/// formation paths (AIGroup.cpp:1543-1727). The returned order is the command
/// issue order observed by the shipped host.
pub fn plan_group_move_destinations(
    members: &[GroupMovementFacts],
    destination: Vec3,
) -> Vec<(ObjectId, Vec3)> {
    plan_group_move_destinations_with_config(members, destination, GroupColumnConfig::default())
}

/// Authored-`TAiData` variant of [`plan_group_move_destinations`].
pub fn plan_group_move_destinations_with_config(
    members: &[GroupMovementFacts],
    destination: Vec3,
    config: GroupColumnConfig,
) -> Vec<(ObjectId, Vec3)> {
    if members.is_empty() {
        return Vec::new();
    }
    let mut movers: Vec<_> = members
        .iter()
        .copied()
        .filter(|m| !m.held_or_contained && m.has_ai)
        .collect();
    if movers.is_empty() {
        return Vec::new();
    }
    if movers.len() == 1 {
        if movers[0].immobile {
            return Vec::new();
        }
        return vec![(movers[0].id, destination)];
    }

    if evaluate_stamped_formation(members) {
        return movers
            .into_iter()
            .map(|member| {
                (
                    member.id,
                    Vec3::new(
                        destination.x + member.formation_offset.x,
                        destination.y,
                        destination.z + member.formation_offset.y,
                    ),
                )
            })
            .collect();
    }

    movers.retain(|member| !member.immobile);
    if movers.is_empty() {
        return Vec::new();
    }
    if movers.len() == 1 {
        return vec![(movers[0].id, destination)];
    }

    if let Some(column) = plan_group_column_destinations_with_config(&movers, destination, config) {
        let packed: std::collections::HashSet<ObjectId> =
            column.iter().map(|(id, _)| *id).collect();
        let leftover: Vec<_> = movers
            .iter()
            .copied()
            .filter(|m| !packed.contains(&m.id))
            .collect();
        if leftover.is_empty() {
            return column;
        }
        let mut out = column;
        out.extend(plan_free_move_destinations(&leftover, destination));
        return out;
    }

    plan_free_move_destinations(&movers, destination)
}

/// `addWaypoint=true` always suppresses formation/column behavior and uses
/// individual relative destinations (AIGroup.cpp:1544-1553, :1674-1694).
pub fn plan_add_waypoint_destinations(
    members: &[GroupMovementFacts],
    destination: Vec3,
) -> Vec<(ObjectId, Vec3)> {
    let movers: Vec<_> = members
        .iter()
        .copied()
        .filter(|m| !m.held_or_contained && m.has_ai && !m.immobile)
        .collect();
    plan_free_move_destinations(&movers, destination)
}

/// Gather-target admission, including the fixed-wing airborne cancellation in
/// AIGroup.cpp:1559-1608. The rectangular cell cap itself lives in
/// `pathfinding::group::is_group_gather_target`.
pub fn evaluate_group_gather_move(members: &[GroupMovementFacts], destination: Vec3) -> bool {
    if members.len() < 2 {
        return false;
    }
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    let mut count = 0u32;
    for member in members
        .iter()
        .copied()
        .filter(|m| !m.held_or_contained && m.has_ai)
    {
        if member.aircraft && member.airborne_target && !member.produced_at_helipad {
            return false;
        }
        let p = member.position;
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_z = min_z.min(p.z);
        max_z = max_z.max(p.z);
        count += 1;
    }
    if count < 2 {
        return false;
    }
    is_group_gather_target(
        Vec2::new(min_x, min_z),
        Vec2::new(max_x, max_z),
        Vec2::new(destination.x, destination.z),
    )
}

/// C++ `getHelicopterOffset` spiral (AIGroup.cpp:1799-1826), mapped to host XZ.
pub fn helicopter_offset(pos: Vec3, idx: i32) -> Vec3 {
    if idx <= 0 {
        return pos;
    }
    const CIRCLE: f32 = 2.0 * std::f32::consts::PI;
    const HELI_DIAMETER: f32 = 70.0;
    let mut radius = HELI_DIAMETER;
    let mut circumference = radius * CIRCLE;
    let mut angle = 0.0f32;
    let mut angle_between = HELI_DIAMETER / circumference * CIRCLE;
    let mut h = 1;
    while h < idx {
        angle += angle_between;
        if angle > CIRCLE {
            radius += HELI_DIAMETER;
            circumference = radius * CIRCLE;
            angle_between = HELI_DIAMETER / circumference * CIRCLE;
            angle -= CIRCLE;
        }
        h += 1;
    }
    Vec3::new(
        pos.x + angle.p_sin() * radius,
        pos.y,
        pos.z + angle.p_cos() * radius,
    )
}

/// `groupTightenToPosition` ordering and helicopter slot assignment
/// (AIGroup.cpp:1842-1904). Host executes tighten/path effects in this order.
pub fn plan_tighten_destinations(
    members: &[GroupMovementFacts],
    destination: Vec3,
) -> Vec<(ObjectId, Vec3)> {
    let mut movers: Vec<(GroupMovementFacts, f32)> = members
        .iter()
        .copied()
        .filter(|m| m.receives_move())
        .map(|member| {
            let dx = member.position.x - destination.x;
            let dz = member.position.z - destination.z;
            (member, dx * dx + dz * dz)
        })
        .collect();
    movers.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut heli_idx = 0i32;
    movers
        .into_iter()
        .map(|(member, _)| {
            let dest = if member.produced_at_helipad {
                let slot = helicopter_offset(destination, heli_idx);
                heli_idx += 1;
                slot
            } else {
                destination
            };
            (member.id, dest)
        })
        .collect()
}

/// `groupScatter` far-to-near centrifugal destinations (AIGroup.cpp:1736-1785).
/// The 0.01 center nudge is part of C++'s zero-length disambiguation and is
/// preserved exactly, including its mutation once per issued mover.
pub fn plan_scatter_destinations(members: &[GroupMovementFacts]) -> Option<Vec<(ObjectId, Vec3)>> {
    let mut center = Vec3::ZERO;
    let mut center_count = 0i32;
    let mut movers = Vec::new();
    for member in members
        .iter()
        .copied()
        .filter(|m| m.alive && !m.held_or_contained && m.has_ai)
    {
        center += member.position;
        center_count += 1;
        if member.receives_move() {
            movers.push(member);
        }
    }
    if movers.is_empty() || center_count == 0 {
        return None;
    }
    center /= center_count as f32;
    movers.sort_by(|a, b| {
        let da = (a.position.x - center.x).p_hypot(a.position.z - center.z);
        let db = (b.position.x - center.x).p_hypot(b.position.z - center.z);
        db.partial_cmp(&da).unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut center_nudge = center;
    let mut out = Vec::with_capacity(movers.len());
    for member in movers {
        center_nudge.x -= 0.01;
        let mut dx = member.position.x - center_nudge.x;
        let mut dz = member.position.z - center_nudge.z;
        let len = (dx * dx + dz * dz).sqrt();
        if len > 0.001 {
            dx /= len;
            dz /= len;
        } else {
            dx = 1.0;
            dz = 0.0;
        }
        let push = 4.0 * member.bounding_radius;
        out.push((
            member.id,
            Vec3::new(
                member.position.x + dx * push,
                member.position.y,
                member.position.z + dz * push,
            ),
        ));
    }
    Some(out)
}

/// Waypoint-path member offset plan used by the shipped host's
/// `groupFollowWaypointPathAsTeam` adaptation. C++ itself delegates offsetting
/// to `AIFollowWaypointPathState` (AIStates.cpp:3842-3898, :3997-4048): the
/// state captures each object's vector from the group center. Where a shared
/// formation stamp exists, Main preserves the stamped offset instead.
pub fn plan_follow_waypoint_offsets(
    members: &[GroupMovementFacts],
    first_waypoint: Vec3,
    as_team: bool,
) -> Vec<(ObjectId, Vec2)> {
    let mut movers: Vec<_> = members
        .iter()
        .copied()
        .filter(|m| m.alive && m.has_ai)
        .collect();
    if movers.is_empty() {
        return Vec::new();
    }
    let mut center = Vec3::ZERO;
    for member in &movers {
        center += member.position;
    }
    center /= movers.len() as f32;
    let first_id = movers[0].formation_id;
    let use_formation =
        as_team && first_id != 0 && movers.iter().all(|member| member.formation_id == first_id);
    movers.sort_by(|a, b| {
        let da = (a.position.x - first_waypoint.x).p_hypot(a.position.z - first_waypoint.z);
        let db = (b.position.x - first_waypoint.x).p_hypot(b.position.z - first_waypoint.z);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    });
    movers
        .into_iter()
        .map(|member| {
            let offset = if as_team {
                if use_formation {
                    member.formation_offset
                } else {
                    Vec2::new(member.position.x - center.x, member.position.z - center.z)
                }
            } else {
                Vec2::ZERO
            };
            (member.id, offset)
        })
        .collect()
}

/// `clampWaypointPosition` after the helipad/aircraft extra-margin walk
/// (AIGroup.cpp:1497-1521, :1569-1593). Host supplies world bounds and keeps
/// the incoming Y coordinate; C++ height resampling is a terrain effect.
pub fn clamp_group_waypoint_position(
    mut pos: Vec3,
    members: &[GroupMovementFacts],
    world_min: Vec3,
    world_max: Vec3,
) -> Vec3 {
    if !pos.x.is_finite() || !pos.z.is_finite() {
        return pos;
    }
    let mut extra_margin = 0.0f32;
    for member in members {
        if member.produced_at_helipad {
            extra_margin = extra_margin.max(member.bounding_radius);
        } else if member.aircraft {
            extra_margin = extra_margin.max(STD_AIRCRAFT_EXTRA_MARGIN);
        }
    }
    let margin = STD_WAYPOINT_CLAMP_MARGIN + extra_margin;
    let lo_x = world_min.x + margin;
    let hi_x = world_max.x - margin;
    let lo_z = world_min.z + margin;
    let hi_z = world_max.z - margin;
    let inside = pos.x >= lo_x && pos.x <= hi_x && pos.z >= lo_z && pos.z <= hi_z;
    if !inside {
        let (cx_lo, cx_hi) = if lo_x <= hi_x {
            (lo_x, hi_x)
        } else {
            (hi_x, lo_x)
        };
        let (cz_lo, cz_hi) = if lo_z <= hi_z {
            (lo_z, hi_z)
        } else {
            (hi_z, lo_z)
        };
        pos.x = pos.x.clamp(cx_lo, cx_hi);
        pos.z = pos.z.clamp(cz_lo, cz_hi);
    }
    pos
}

/// C++ `PATH_DIAMETER_IN_CELLS` thinning distance used by the shared ground
/// path column walk (AIGroup.cpp:672 and :917-924).
pub const GROUP_PATH_THIN_DISTANCE_CELLS: f32 = 6.0;

/// C++ per-member column assignment over the packed group goals
/// (AIGroup.cpp:769-894 infantry and :1269-1291 vehicles). Main's shipped
/// destination-side adaptation recovers the lane from the packed goal because
/// C++'s transient `m_groundPath` node reuse and `ai->setTmpValue` handoff are
/// not host object state. The lane arithmetic itself is owned here.
///
/// Returns `(columnDelta, rank factor, infantry)` by member. The rank factor
/// is the per-lane occurrence count consumed by the alternating half-cell
/// stagger in `plan_column_march_path`.
pub fn plan_group_march_lanes(
    members: &[GroupMovementFacts],
    goals: &[(ObjectId, Vec3)],
    destination: Vec3,
    dir: Vec2,
) -> HashMap<ObjectId, (i32, i32, bool)> {
    plan_group_march_lanes_with_config(
        members,
        goals,
        destination,
        dir,
        GroupColumnConfig::default(),
    )
}

/// Authored-`TAiData` variant of [`plan_group_march_lanes`]
/// (`AIGroup.cpp:773`, `:1242`).
pub fn plan_group_march_lanes_with_config(
    members: &[GroupMovementFacts],
    goals: &[(ObjectId, Vec3)],
    destination: Vec3,
    dir: Vec2,
    config: GroupColumnConfig,
) -> HashMap<ObjectId, (i32, i32, bool)> {
    let normal = Vec2::new(-dir.y, dir.x);
    let mut infantry: Vec<(ObjectId, f32)> = Vec::new();
    let mut vehicles: Vec<(ObjectId, f32)> = Vec::new();
    for &(id, goal) in goals {
        let Some(member) = members.iter().copied().find(|member| member.id == id) else {
            continue;
        };
        if member.disabled_held || !member.has_ai {
            continue;
        }
        let lateral = (goal.x - destination.x) * normal.x + (goal.z - destination.z) * normal.y;
        if member.infantry && !member.mob_nexus {
            infantry.push((id, lateral));
        } else if member.vehicle && member.doing_ground_movement {
            vehicles.push((id, lateral));
        }
    }
    if members.iter().any(|member| member.mob_nexus) {
        infantry.clear();
    }

    let mut out = HashMap::new();
    for (list, num_columns, min_count) in [
        (&mut infantry, 3_i32, config.min_infantry_for_group),
        (&mut vehicles, 2_i32, config.min_vehicles_for_group),
    ] {
        let n = list.len() as i32;
        if n < min_count.max(1) {
            continue;
        }
        // C++ sorts FAR_TO_NEAR on the normal projection before assigning
        // lane indices (AIGroup.cpp:801-803 and :1271-1272).
        list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let divisor = ((n + 1) / num_columns).max(1);
        let half = num_columns / 2;
        let mut lane_counts = [0_i32; 3];
        for (i, &(id, _)) in list.iter().enumerate() {
            let mut column_delta = 1 - (i as i32 / divisor);
            if num_columns == 2 && column_delta == 0 {
                column_delta = -1;
            }
            column_delta = column_delta.clamp(-half, half);
            let factor = lane_counts[(column_delta + 1) as usize];
            lane_counts[(column_delta + 1) as usize] += 1;
            out.insert(id, (column_delta, factor, num_columns == 3));
        }
    }
    out
}

/// C++ formation-path reuse slice (AIGroup.cpp:683-696 and
/// friend_moveFormationToPos): retain the first optimized node farther than
/// six cells from the path start through the last optimized node farther than
/// six cells from the path end. Main then appends its separately adjusted
/// destination per member.
///
/// Returns `(start_index, end_index)` inclusive, or `None` when the reusable
/// ground path is too short, matching C++'s path discard/failure branch.
pub fn plan_formation_spine_slice(spine: &[Vec3], cell_size: f32) -> Option<(usize, usize)> {
    let far_enough_sqr =
        (GROUP_PATH_THIN_DISTANCE_CELLS * cell_size) * (GROUP_PATH_THIN_DISTANCE_CELLS * cell_size);
    let distance_sqr = |a: Vec3, b: Vec3| {
        let dx = a.x - b.x;
        let dz = a.z - b.z;
        dx * dx + dz * dz
    };
    let start_point = *spine.first()?;
    let end_point = *spine.last()?;
    let start_index = spine
        .iter()
        .position(|node| distance_sqr(*node, start_point) > far_enough_sqr)?;
    let end_index = spine
        .iter()
        .rposition(|node| distance_sqr(*node, end_point) > far_enough_sqr)?;
    (end_index > start_index).then_some((start_index, end_index))
}

/// C++ per-node column walk over the reusable group ground path
/// (AIGroup.cpp:897-1008). This owns node thinning, corner normals, lateral
/// lane offsets, alternating rank stagger, forward-progress admission, and the
/// tail trim. Main supplies host map clamps and owns path installation,
/// destination adjustment, terrain height probes, and command effects.
///
/// Coordinates use Main's shipped Y-up XZ ground-plane adaptation. `goal` is
/// already the member's packed destination; C++ derives it at the end of the
/// same walk, while Main's slice-38 adaptation derives destinations before the
/// shared path search.
#[allow(clippy::too_many_arguments)]
pub fn plan_column_march_path(
    spine: &[Vec3],
    unit_start: Vec3,
    goal: Vec3,
    column_delta: i32,
    factor: i32,
    infantry: bool,
    dir: Vec2,
    cell_size: f32,
    world_min_xz: Vec2,
    world_max_xz: Vec2,
) -> Option<Vec<Vec3>> {
    let far_enough_sqr =
        (GROUP_PATH_THIN_DISTANCE_CELLS * cell_size) * (GROUP_PATH_THIN_DISTANCE_CELLS * cell_size);
    let lane_width = if infantry {
        cell_size * 2.1
    } else {
        cell_size * 1.5
    };
    let dist_sqr = |a: Vec3, b: Vec3| {
        let dx = a.x - b.x;
        let dz = a.z - b.z;
        dx * dx + dz * dz
    };
    if spine.len() < 2 {
        return None;
    }
    let spine_start = *spine.first()?;
    let mut node = spine
        .iter()
        .position(|p| dist_sqr(*p, spine_start) > far_enough_sqr)?;
    let clamp_map = |mut p: Vec3| {
        p.x =
            p.x.clamp(world_min_xz.x + cell_size, world_max_xz.x - cell_size);
        p.z =
            p.z.clamp(world_min_xz.y + cell_size, world_max_xz.y - cell_size);
        p
    };
    let mut previous_index = 0usize;
    let mut previous_position = unit_start;
    let mut path = Vec::new();
    while node < spine.len() {
        let Some(next) =
            (node + 1..spine.len()).find(|&j| dist_sqr(spine[j], spine[node]) > far_enough_sqr)
        else {
            break;
        };
        let corner_x = spine[next].x - spine[previous_index].x;
        let corner_z = spine[next].z - spine[previous_index].z;
        let corner_len = (corner_x * corner_x + corner_z * corner_z).sqrt();
        if corner_len > 1e-4 {
            let normal_x = -corner_z / corner_len;
            let normal_z = corner_x / corner_len;
            let mut dest = spine[node];
            let lateral = lane_width * column_delta as f32
                + if factor & 1 == 1 {
                    0.5 * cell_size
                } else {
                    -0.5 * cell_size
                };
            dest.x += lateral * normal_x;
            dest.z += lateral * normal_z;
            dest = clamp_map(dest);
            let cur_x = dest.x - previous_position.x;
            let cur_z = dest.z - previous_position.z;
            if corner_x * cur_x + corner_z * cur_z > 0.0 {
                path.push(dest);
                previous_position = dest;
            }
        }
        node += 1;
        if node < spine.len() {
            let mut probe = previous_index + 1;
            while probe < node {
                if dist_sqr(spine[probe], spine[node]) > far_enough_sqr {
                    previous_index = probe;
                }
                probe += 1;
            }
        }
    }
    if path.is_empty() {
        return None;
    }
    while path.len() > 1 {
        let last = *path.last()?;
        let goal_x = goal.x - last.x;
        let goal_z = goal.z - last.z;
        if dir.x * goal_x + dir.y * goal_z <= 0.0 {
            path.pop();
        } else {
            break;
        }
    }
    path.push(goal);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: u32, x: f32, z: f32) -> GroupMovementFacts {
        GroupMovementFacts {
            id: ObjectId(id),
            position: Vec3::new(x, 0.0, z),
            bounding_radius: 10.0,
            formation_id: 0,
            formation_offset: Vec2::ZERO,
            alive: true,
            held_or_contained: false,
            disabled_held: false,
            immobile: false,
            structure: false,
            has_ai: true,
            can_move: true,
            infantry: true,
            vehicle: false,
            aircraft: false,
            airborne_target: false,
            produced_at_helipad: false,
            mob_nexus: false,
            doing_ground_movement: true,
            cliff_jumper: false,
            max_speed: 20.0,
            effective_max_speed: 20.0,
            movement_penalty_or_worse: false,
            move_priority: None,
        }
    }

    fn lane_of(goal: Vec3, destination: Vec3) -> i32 {
        -((goal.x - destination.x) / 22.0).round() as i32
    }

    #[test]
    fn two_thousand_mixed_ranks_avoid_reservations_and_preserve_order() {
        let mut group: Vec<_> = (0..2000).map(|i| {
            let mut m = member(i+1, (i % 50) as f32 * 16., (i / 50) as f32 * 15.);
            m.infantry = i >= 1000;
            m.vehicle = !m.infantry;
            m.bounding_radius = if m.infantry { 3. } else { 12. };
            m
        }).collect();
        let goal = Vec2::new(1200., 1200.);
        let parked = [Bystander { at: goal, radius: 66., infantry: false }];
        let plan = |group: &[GroupMovementFacts]| {
            mass_ranks(group, goal, 0., &parked, &|_, at, _| at.x < 1530.).unwrap()
        };
        let places = plan(&group);
        assert_eq!(places.len(), group.len());
        group.reverse();
        assert_eq!(places, plan(&group));
        // One unit of clearance beyond the 12-unit hull and a ten-unit
        // infantry pitch. Allow for float roundoff in the staggered rows.
        let radius = |id: ObjectId| if id.0 > 1000 { MAN_ROOM * 0.5 } else { 12. + 1. };
        for (i, &(id, pos)) in places.iter().enumerate() {
            assert!(pos.x < 1530. && pos.xz().distance(goal) >= radius(id) + 66.);
            assert!(places[..i].iter().all(|&(other, at)| pos.distance_squared(at) >= (radius(id) + radius(other) - 0.001).powi(2)));
        }
    }

    #[test]
    fn everyone_sent_somewhere_gets_ground_of_his_own() {
        for (men, hulls) in [(5, 0), (0, 6), (24, 6), (100, 12)] {
            let group: Vec<_> = (0..men + hulls)
                .map(|i| {
                    let mut m = member(i + 1, (i % 9) as f32 * 4., (i / 9) as f32 * 4.);
                    (m.infantry, m.vehicle) = (i < men, i >= men);
                    m.bounding_radius = if i < men { 6. } else { 18. };
                    m
                })
                .collect();
            let click = Vec3::new(700., 0., 300.);
            // Nobody can stand on the far side of a cliff through the middle.
            let goals = plan_own_ground(&group, click, &[], |at, _| at.min(Vec2::new(711., f32::MAX)), |_, at, _| at.x < 712.);
            assert_eq!(goals.len(), group.len());
            for (i, (id, at)) in goals.iter().enumerate() {
                assert!(at.x < 712. && at.distance(click) < 420.);
                for (other, to) in &goals[..i] {
                    let near = if id.0 <= men && other.0 <= men { 5. } else { 18. };
                    assert!(at.distance(*to) > near, "{id:?} {other:?} {}", at.distance(*to));
                }
            }
        }
    }

    #[test]
    fn sixteen_unit_column_pack_uses_five_columns() {
        let destination = Vec3::new(0.0, 0.0, 500.0);
        let movers: Vec<_> = (0..16_u32)
            .map(|i| member(i + 1, (i as f32 - 7.5) * 12.0, 0.0))
            .collect();
        let packed = plan_column_kind(&movers, destination, 3, 3, 100.0)
            .expect("16 infantry must column-pack");
        assert_eq!(packed.len(), 16);
        let lanes: std::collections::HashSet<i32> = packed
            .iter()
            .map(|(_, goal)| lane_of(*goal, destination))
            .collect();
        assert_eq!(lanes, std::collections::HashSet::from([-2, -1, 0, 1, 2]));
        let mut counts = HashMap::new();
        for (_, goal) in &packed {
            *counts.entry(lane_of(*goal, destination)).or_insert(0) += 1;
        }
        assert!(counts.values().all(|count| *count <= 4));
    }

    #[test]
    fn locomotor_priority_orders_column_depth() {
        let destination = Vec3::new(0.0, 0.0, 500.0);
        let mut movers: Vec<_> = (0..9_u32)
            .map(|i| member(i + 1, (i as f32 - 4.0) * 12.0, 0.0))
            .collect();
        for (index, mover) in movers.iter_mut().enumerate() {
            mover.max_speed = if index < 3 {
                30.0
            } else if index < 6 {
                20.0
            } else {
                10.0
            };
        }
        let packed = plan_column_kind(&movers, destination, 3, 3, 100.0)
            .expect("9 infantry must column-pack");
        let mean_depth = |ids: &[u32]| -> f32 {
            ids.iter()
                .map(|id| {
                    packed
                        .iter()
                        .find(|(oid, _)| oid.0 == *id)
                        .map(|(_, goal)| destination.z - goal.z)
                        .unwrap_or(0.0)
                })
                .sum::<f32>()
                / ids.len() as f32
        };
        let front = mean_depth(&[1, 2, 3]);
        let middle = mean_depth(&[4, 5, 6]);
        let back = mean_depth(&[7, 8, 9]);
        assert!(middle - front >= 9.5, "depths=({front},{middle},{back})");
        assert!(back - middle >= 9.5, "depths=({front},{middle},{back})");
        assert!(middle - front <= 55.0 && back - middle <= 55.0);
    }

    #[test]
    fn authored_move_priority_overrides_march_speed() {
        let destination = Vec3::new(0.0, 0.0, 500.0);
        let mut movers: Vec<_> = (0..9_u32)
            .map(|i| member(i + 1, (i as f32 - 4.0) * 12.0, 0.0))
            .collect();
        // Fastest members author MOVES_BACK; slowest author MOVES_FRONT.
        for (index, mover) in movers.iter_mut().enumerate() {
            mover.max_speed = 30.0 - 10.0 * (index / 3) as f32;
            mover.move_priority = Some((index / 3) as i32);
        }
        let packed = plan_column_kind(&movers, destination, 3, 3, 100.0).unwrap();
        let depth = |id: u32| {
            packed.iter().find(|(oid, _)| oid.0 == id).map(|(_, g)| destination.z - g.z).unwrap()
        };
        assert!(depth(1) > depth(9) + 9.5, "authored back trails authored front");
        // One unbound member keeps the whole group on the speed proxy.
        movers[0].move_priority = None;
        let proxy = plan_column_kind(&movers, destination, 3, 3, 100.0).unwrap();
        let mut unbound = movers.clone();
        for mover in &mut unbound {
            mover.move_priority = None;
        }
        assert_eq!(proxy, plan_column_kind(&unbound, destination, 3, 3, 100.0).unwrap());
    }

    #[test]
    fn free_move_nearest_member_is_center_and_offsets_are_capped() {
        let destination = Vec3::new(100.0, 0.0, 100.0);
        let mut far = member(2, 1_000.0, 0.0);
        far.bounding_radius = 10.0;
        let near = member(1, 95.0, 0.0);
        let goals = plan_free_move_destinations(&[far, near], destination);
        assert_eq!(goals[0], (ObjectId(1), destination));
        let (_, second) = goals[1];
        assert_eq!(second.x, destination.x + 60.0);
        assert_eq!(second.z, destination.z);
    }

    #[test]
    fn stamped_formation_uses_offsets_and_aircraft_cancel() {
        let mut a = member(1, 0.0, 0.0);
        let mut b = member(2, 10.0, 0.0);
        a.formation_id = 7;
        b.formation_id = 7;
        a.formation_offset = Vec2::new(-5.0, 0.0);
        b.formation_offset = Vec2::new(5.0, 0.0);
        let destination = Vec3::new(100.0, 0.0, 50.0);
        assert!(evaluate_stamped_formation(&[a, b]));
        let goals = plan_group_move_destinations(&[a, b], destination);
        assert!(goals
            .iter()
            .any(|(id, goal)| *id == ObjectId(2) && *goal == Vec3::new(105.0, 0.0, 50.0)));
        b.aircraft = true;
        b.airborne_target = true;
        assert!(!evaluate_stamped_formation(&[a, b]));
    }

    #[test]
    fn tighten_assigns_helicopter_slots_in_near_order() {
        let destination = Vec3::new(50.0, 0.0, 50.0);
        let mut heli = member(1, 45.0, 50.0);
        heli.produced_at_helipad = true;
        heli.infantry = false;
        heli.vehicle = true;
        let ground = member(2, 40.0, 50.0);
        let goals = plan_tighten_destinations(&[heli, ground], destination);
        assert_eq!(goals[0], (ObjectId(1), destination));
        assert_eq!(goals[1], (ObjectId(2), destination));
    }

    #[test]
    fn scatter_moves_far_units_first_and_nudges_center() {
        let center_member = member(1, 0.0, 0.0);
        let near_member = member(3, 1.0, 0.0);
        let far_member = member(2, 30.0, 0.0);
        let goals = plan_scatter_destinations(&[center_member, far_member, near_member]).unwrap();
        assert_eq!(goals[0].0, ObjectId(2));
        assert!(goals[0].1.x > 30.0);
    }

    #[test]
    fn group_speed_ignores_penalized_and_held_members() {
        let mut slow = member(1, 0.0, 0.0);
        slow.max_speed = 5.0;
        slow.effective_max_speed = 5.0;
        slow.movement_penalty_or_worse = true;
        let mut held = member(2, 0.0, 0.0);
        held.max_speed = 1.0;
        held.effective_max_speed = 1.0;
        held.held_or_contained = true;
        let mut fast = member(3, 0.0, 0.0);
        fast.max_speed = 30.0;
        fast.effective_max_speed = 30.0;
        assert_eq!(evaluate_group_speed(&[slow, held, fast]), 30.0);
        assert_eq!(evaluate_group_speed_factor(true, 15.0, 30.0), 0.5);
        assert_eq!(evaluate_group_speed_factor(false, 15.0, 30.0), 1.0);
    }
    #[test]
    fn march_lane_gate_uses_exact_held_not_containing_parent() {
        let mut members: Vec<_> = (0..4_u32)
            .map(|i| member(i + 1, 0.0, i as f32))
            .collect();
        members[0].held_or_contained = true; // contained, but not DISABLED_HELD
        let goals: Vec<_> = members.iter().map(|m| (m.id, m.position)).collect();
        let lanes = plan_group_march_lanes(&members, &goals, Vec3::ZERO, Vec2::X);
        assert!(lanes.contains_key(&members[0].id));

        members[0].disabled_held = true;
        let lanes = plan_group_march_lanes(&members, &goals, Vec3::ZERO, Vec2::X);
        assert!(!lanes.contains_key(&members[0].id));
        assert!(lanes.contains_key(&members[1].id));
    }

    #[test]
    fn vehicle_column_requires_four_by_default_and_honors_authored_ai_data() {
        let make_vehicle = |id: u32, x: f32, z: f32| {
            let mut m = member(id, x, z);
            m.infantry = false;
            m.vehicle = true;
            m
        };
        let three = [
            make_vehicle(1, 0.0, 0.0),
            make_vehicle(2, 0.0, 15.0),
            make_vehicle(3, 0.0, 30.0),
        ];
        let dest = Vec3::new(300.0, 0.0, 0.0);
        // C++ AI.cpp:907 / AIGroup.cpp:1242: m_minVehiclesForGroup defaults to 4.
        assert!(
            plan_group_column_destinations(&three, dest).is_none(),
            "3 vehicles must fall back to free movement under C++ default threshold 4"
        );
        let three_goals: Vec<_> = three.iter().map(|m| (m.id, m.position)).collect();
        assert!(
            plan_group_march_lanes(&three, &three_goals, Vec3::ZERO, Vec2::X).is_empty(),
            "3 vehicles must not enter march lanes under C++ default threshold 4"
        );

        let four = [
            make_vehicle(1, 0.0, 0.0),
            make_vehicle(2, 0.0, 15.0),
            make_vehicle(3, 0.0, 30.0),
            make_vehicle(4, 0.0, 45.0),
        ];
        assert!(
            plan_group_column_destinations(&four, dest).is_some(),
            "4 vehicles must enter vehicle column formation under default threshold 4"
        );
        let four_goals: Vec<_> = four.iter().map(|m| (m.id, m.position)).collect();
        assert_eq!(
            plan_group_march_lanes(&four, &four_goals, Vec3::ZERO, Vec2::X).len(),
            4
        );

        // Authored AI.ini thresholds override the default.
        let custom = GroupColumnConfig {
            min_infantry_for_group: 5,
            min_vehicles_for_group: 3,
            min_distance_for_group: 500.0,
        };
        assert!(
            plan_group_column_destinations_with_config(&three, dest, custom).is_none(),
            "authored MinDistanceForGroup=500 must reject 300-unit march"
        );
        assert!(
            plan_group_column_destinations_with_config(
                &three,
                Vec3::new(600.0, 0.0, 0.0),
                custom,
            )
            .is_some(),
            "authored MinVehiclesForGroup=3 must admit 3 vehicles past MinDistanceForGroup"
        );
        assert_eq!(
            plan_group_march_lanes_with_config(&three, &three_goals, Vec3::ZERO, Vec2::X, custom)
                .len(),
            3
        );
    }

}
