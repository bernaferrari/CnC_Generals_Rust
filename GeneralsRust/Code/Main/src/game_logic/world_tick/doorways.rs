//! Traffic at one-lane gaps under the enhanced movement rules.
//!
//! Only the geometry and current direction of each gap survive a tick.
//! Approaches, queue spacing and waiting bays come from the same crowd
//! snapshot used by steering. Distances below are world units in XZ.
use super::super::*;
use super::contact_geometry::Hull;
use super::crowd::{Body, Crowd};
use crate::game_logic::elbow_room::Gap;
use generals_sim::pathfinding::{PathfindLayerEnum, SURFACE_GROUND};
use glam::{Vec2, Vec3Swizzles};

const GROUND: u8 = PathfindLayerEnum::Ground as u8;
const SIGHT: f32 = 200.;
const MAX_QUEUES: usize = 48;
const PARALLEL_SEARCH_THRESHOLD: usize = 48;
const GAP_MEMORY_TICKS: u32 = 15;
const STEP: f32 = 8.;
const SAMPLE: f32 = 4.;
const FOOT_APPROACH: f32 = 65.;

/// Direction is +1 along the gap axis and -1 against it. A stored flow
/// of zero means that the passage has not been assigned yet.
#[derive(Clone, Copy)]
struct Approach {
    id: ObjectId,
    direction: f32,
    distance: f32,
}

impl Approach {
    fn nearest_first(&self, other: &Self) -> std::cmp::Ordering {
        self.distance
            .total_cmp(&other.distance)
            .then(self.id.cmp(&other.id))
    }
}

struct Passage {
    gap: Gap,
    arrivals: Vec<Approach>,
}

struct QueuedHull<'a> {
    body: &'a Body,
    distance_to_entry: f32,
    half_length: f32,
}

struct Discovery {
    gap: Gap,
    route_distance: f32,
    heading: Vec2,
}

struct Crossing {
    passage: usize,
    approach: Approach,
}

/// New passages are only appended. A known crossing stays valid while
/// earlier drivers report discoveries, so its path only needs one scan.
enum RouteCheck {
    Known(Crossing),
    Probe,
}

struct DriverLook<'a> {
    body: &'a Body,
    route: RouteCheck,
}

#[derive(Debug, PartialEq)]
enum Guidance {
    Wait(Vec2),
    Steer(Vec2),
}

impl Gap {
    pub(super) fn within_approach(&self, at: Vec2) -> bool {
        self.at.distance_squared(at) < SIGHT * SIGHT
    }

    fn along(&self, p: Vec2) -> f32 {
        (p - self.at).dot(self.axis)
    }

    fn aside(&self, p: Vec2) -> f32 {
        (p - self.at).dot(self.axis.perp())
    }

    /// Positive longitudinal distance is before the passage center.
    /// Lateral offset always uses the stored axis, even for reverse traffic.
    fn before(&self, side: f32, out: f32, off: f32) -> Vec2 {
        self.at - self.axis * side * out + self.axis.perp() * off
    }

    // Distance to the mouth increases again after entry. Inside the passage,
    // keep signed progress so the leader never appears behind its follower.
    fn queue_distance(&self, position: Vec2, remaining: f32) -> f32 {
        let outside = -self.flow * self.along(position) - self.half;
        if outside > 0. && remaining > 0. {
            remaining
        } else {
            outside
        }
    }

    /// A stationary queue needs a full hull of clearance. A rolling queue
    /// can also use the space its leader will clear during the next headway.
    /// The live swept contact test still has final say over every step.
    fn following_room(&self, spacing: f32, lengths: f32, velocity: Vec2) -> f32 {
        let progress = velocity.dot(self.axis) * self.flow;
        let lead = (progress * 0.5).clamp(0., lengths * 0.5);
        (spacing + lead - lengths - 3.).max(0.)
    }

    fn alignment_distance(&self, half_length: f32) -> f32 {
        self.half + 2. * half_length
    }

    /// Line up before the entrance. A vehicle that has already passed the
    /// usual approach point must keep aiming ahead while it centers itself.
    fn entry_lead(&self, side: f32, out: f32, half_length: f32) -> Vec2 {
        // Finish the approach before entering the alignment zone. Leave
        // another half-length for the rear to swing onto the centerline.
        let approach = self.alignment_distance(half_length) + 0.5 * half_length;
        self.before(side, approach.min(out - 0.65 * half_length), 0.)
    }
}

fn open_to_hulls(grid: &PathfindingGrid, p: Vec2) -> bool {
    let cell = grid.world_to_grid(Vec3::new(p.x, 0., p.y));
    grid.is_valid_pos(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false)
}

#[derive(Debug, PartialEq)]
struct Opening {
    across: Vec2,
    width: f32,
    center_offset: f32,
}

/// Find the narrowest cross-section below the width required for passing.
fn narrows(grid: &PathfindingGrid, p: Vec2, dir: Vec2, need: f32) -> Option<Opening> {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let cell_at = |p: Vec2| grid.world_to_grid(Vec3::new(p.x, 0., p.y));
    let open =
        |cell| grid.is_valid_pos(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false);
    let center = cell_at(p);
    if !(need > SAMPLE) || !open(center) {
        return None;
    }
    let mut best = None;
    let mut limit = need;
    'axis: for across in [Vec2::X, Vec2::Y, Vec2::new(D, D), Vec2::new(D, -D)] {
        if !(across.dot(dir).abs() < 0.8) {
            continue;
        }
        let mut reach = [0., 0.];
        for (i, side) in [1.0_f32, -1.].into_iter().enumerate() {
            let mut previous = center;
            let ray = across * side;
            let other = reach[0];
            for k in 1..=(limit / SAMPLE) as i32 {
                // Retain the original sample positions, including rounding at
                // cell boundaries. Consecutive samples often share one cell.
                let cell = cell_at(p + ray * k as f32 * SAMPLE);
                if cell != previous {
                    if !open(cell) {
                        break;
                    }
                    previous = cell;
                }
                let distance = k as f32 * SAMPLE;
                // Width only grows. A tie belongs to the earlier axis.
                if other + distance + SAMPLE >= limit {
                    continue 'axis;
                }
                reach[i] = distance;
            }
        }
        let [a, b] = reach;
        limit = a + b + SAMPLE;
        best = Some(Opening {
            across,
            width: limit,
            center_offset: (a - b) / 2.,
        });
        if limit == SAMPLE {
            break;
        }
    }
    best
}

impl Opening {
    fn measure_gap(&self, grid: &PathfindingGrid, sample: Vec2, need: f32, now: u32) -> Gap {
        let mut mid = sample + self.across * self.center_offset;
        let mut width = self.width;
        // Rays only locate the two edges to within half a sample. Recover
        // the actual grid boundaries for axis-aligned passages. An exact
        // fit needs an exact center even when no node lies on the centerline.
        let size = grid.grid_size();
        if size >= SAMPLE && (self.across == Vec2::X || self.across == Vec2::Y) {
            let x = (mid - grid.origin().xz()).dot(self.across);
            let low = ((x - width * 0.5) / size).round() * size;
            let high = ((x + width * 0.5) / size).round() * size;
            mid += self.across * ((high + low) * 0.5 - x);
            width = high - low;
        }
        let axis = self.across.perp();
        let run = |side: f32| {
            (1..=20)
                .take_while(|&k| {
                    let point = mid + axis * side * k as f32 * STEP;
                    narrows(grid, point, axis, need).is_some()
                })
                .count() as f32
                * STEP
        };
        let forward = run(1.);
        let back = run(-1.);
        Gap {
            at: mid + axis * (forward - back) / 2.,
            axis,
            half: (forward + back) / 2. + STEP / 2.,
            width,
            flow: 0.,
            seen: now,
        }
    }
}

/// Follow the route to its first narrow cross-section.
fn door_ahead(grid: &PathfindingGrid, route: &[Vec2], me: &Body, now: u32) -> Option<Discovery> {
    let need = 4. * me.radius + 4.;
    let mut traveled = 0.;
    for pair in route.windows(2) {
        let leg = pair[1] - pair[0];
        let length = leg.length();
        if let Some(heading) = leg.try_normalize() {
            let mut step = 0.;
            while step <= length && traveled + step <= SIGHT {
                let sample = pair[0] + heading * step;
                if let Some(opening) = narrows(grid, sample, heading, need) {
                    return Some(Discovery {
                        gap: opening.measure_gap(grid, sample, need, now),
                        route_distance: traveled + step,
                        heading,
                    });
                }
                step += STEP;
            }
        }
        traveled += length;
    }
    None
}

fn clear_run(grid: &PathfindingGrid, body: &Body, to: Vec2) -> bool {
    let Some(way) = (to - body.at).try_normalize() else {
        return true;
    };
    grid.steering_contact(
        Vec3::new(body.at.x, 0., body.at.y),
        Vec3::new(to.x, 0., to.y),
        way,
        Vec2::new(body.disc_offset + body.radius, body.radius),
        false,
    )
    .is_none()
}

fn upcoming_points(unit: &Object) -> impl Iterator<Item = Vec2> + '_ {
    let movement = &unit.movement;
    let mut cursor = movement.path_cursor;
    let mut next = movement
        .current_path_position()
        .or(movement.target_position);
    std::iter::from_fn(move || {
        let point = next?.xz();
        cursor.advance(&movement.path);
        next = cursor
            .current()
            .and_then(|i| movement.path.node(i))
            .map(|n| n.position);
        Some(point)
    })
}

fn route_ahead(unit: &Object, start: Vec2) -> Vec<Vec2> {
    let mut route = vec![start];
    let mut distance = 0.;
    for point in upcoming_points(unit) {
        distance += route[route.len() - 1].distance(point);
        route.push(point);
        if distance > SIGHT {
            break;
        }
    }
    route
}

/// Prefer the nearer shoulder. Centered units split deterministically.
fn shoulder_side(id: ObjectId, offset: f32) -> f32 {
    if offset.abs() > 1. {
        offset.signum()
    } else if id.0.is_multiple_of(2) {
        1.
    } else {
        -1.
    }
}

impl Gap {
    fn direction(&self, heading: Vec2) -> f32 {
        if heading.dot(self.axis) >= 0. {
            1.
        } else {
            -1.
        }
    }

    /// The first three legs may cross a known passage even if the driver
    /// has temporarily steered off the original route.
    fn crossing_direction(&self, unit: &Object, mut from: Vec2) -> Option<f32> {
        for to in upcoming_points(unit).take(3) {
            let (a, b) = (self.along(from), self.along(to));
            if a * b < 0.
                && self.aside(from + (to - from) * (a / (a - b))).abs() < self.width / 2. + 30.
            {
                return Some(b.signum());
            }
            from = to;
        }
        None
    }

    /// The path stops crossing the midpoint before the rear has
    /// cleared the far jamb. Keep guiding a departing hull through the
    /// final grid sample, even if its next node turns off the centerline.
    fn departing(&self, unit: &Object, body: &Body) -> Option<f32> {
        let progress = self.along(body.at) * self.flow;
        let tail = body.disc_offset + body.radius;
        if self.flow == 0. || progress < 0. || progress >= self.half + tail + STEP
            || !self.needs_alignment(body)
        {
            return None;
        }
        let next = upcoming_points(unit).next()?;
        ((next - body.at).dot(self.axis) * self.flow > 0.).then_some(self.flow)
    }

    fn occupant(&self, body: &Body, heading: Vec2) -> Option<Approach> {
        let distance = self.along(body.at).abs() - self.half - body.disc_offset - body.radius;
        (distance < 0. && self.aside(body.at).abs() < self.width / 2. + body.radius).then(|| {
            Approach {
                id: body.id,
                direction: self.direction(heading),
                distance,
            }
        })
    }

    /// When there is less than a track's width of maneuvering room,
    /// finish centering and turning before driving into the channel.
    fn needs_alignment(&self, body: &Body) -> bool {
        let at = body.at;
        let radius = body.radius;
        let room = self.width * 0.5 - radius;
        let outside = -self.flow * self.along(at);
        room >= 0. && room < radius * 0.5
            && self.aside(at).abs() <= self.width * 0.5 + radius
            && outside <= self.alignment_distance(body.disc_offset + radius)
    }

    pub(super) fn forward(&self) -> Vec3 {
        let along = self.axis * self.flow;
        Vec3::new(along.x, 0., along.y)
    }

    pub(super) fn align_velocity(&self, unit: &mut Object, dt: f32, speed: f32) {
        if dt <= 0. {
            return;
        }
        let along = self.forward();
        let lateral = self.axis.perp();
        let across = Vec3::new(lateral.x, 0., lateral.y);
        let hull = Hull::of(unit);
        let error = self.aside(hull.center.xz());
        let v = unit.physical_velocity();
        // Use the same projected corners as contact resolution. The tolerance
        // admits an exact fit facing back down the axis (sin(π) rounds off).
        let fits = error.abs() + hull.span(across) <= self.width * 0.5 + 1e-5;
        let facing_forward = unit.unit_direction_vector_2d().dot(self.axis * self.flow) > 0.;
        let velocity = if fits && facing_forward {
            along * along.dot(v).max(0.)
        } else {
            let correction = (-error / dt).clamp(-speed, speed);
            across * correction
        };
        unit.set_physical_velocity(velocity.with_y(v.y));
    }

    fn vehicle_lead(&self, grid: &PathfindingGrid, hull: &QueuedHull<'_>) -> Option<Vec2> {
        let body = hull.body;
        let outside = -self.flow * self.along(body.at);
        if outside <= self.half + hull.half_length {
            // A cell center beside the wall can turn a hull into the jamb.
            let exit = self.before(self.flow, -self.half - hull.half_length, 0.);
            return clear_run(grid, body, exit).then_some(exit);
        }
        if outside < 120.
            && self.aside(body.at).abs() > (self.width / 2. - body.radius - 3.).max(1.5)
        {
            let lead = self.entry_lead(self.flow, outside, hull.half_length);
            return (lead.distance(body.at) > 6.).then_some(lead);
        }
        None
    }

    fn waiting_bay(&self, grid: &PathfindingGrid, body: &Body, direction: f32) -> Option<Vec2> {
        let outside = -direction * self.along(body.at);
        if outside < self.half {
            return None;
        }
        let offset = self.aside(body.at);
        let length = body.disc_offset + body.radius;
        let nearest = self.half + 3.5 * length;
        let preferred = shoulder_side(body.id, offset);
        let edge = self.axis.perp() * (body.radius + 1.);
        // Try both wide shoulders before falling back to a narrow bay.
        // Only the wide shoulder has room to roll forward while turning.
        let shoulders = [
            (length + body.radius + 6., length),
            (2. * body.radius + 2., 0.),
        ];
        for (lane, advance) in shoulders {
            for side in [preferred, -preferred] {
                let lateral = if offset * side >= lane {
                    offset
                } else {
                    side * lane
                };
                // A tank already clear of the lane must keep its place.
                // Taper the forward roll as it finishes the sidestep.
                let shift = (lateral - offset).abs();
                let distance =
                    (outside - 3. * shift - advance.min(shift)).clamp(nearest, nearest + 60.);
                let bay = self.before(direction, distance, lateral);
                if open_to_hulls(grid, bay)
                    && open_to_hulls(grid, bay + edge)
                    && open_to_hulls(grid, bay - edge)
                    && clear_run(grid, body, bay)
                {
                    return Some(bay);
                }
            }
        }
        Some(if outside > nearest {
            self.before(direction, nearest, offset)
        } else {
            body.at
        })
    }

    fn foot_guidance(
        &self,
        grid: &PathfindingGrid,
        unit: &Object,
        body: &Body,
    ) -> Option<Guidance> {
        let distance_sq = self.at.distance_squared(body.at);
        if distance_sq > 125. * 125. {
            return None;
        }
        let direction = self.crossing_direction(unit, body.at)?;
        let outside = -direction * self.along(body.at);
        let offset = self.aside(body.at);
        // Hold walkers clear of an oncoming column. Anyone already in
        // the opening should clear it instead of turning around.
        if self.flow * direction < 0. && outside > self.half + 8. {
            let side = shoulder_side(body.id, offset);
            // Past the usual waiting point, step sideways at the current
            // depth. Walking back down the approach re-enters the queue.
            let bay = self.before(
                direction,
                outside.min(self.half + FOOT_APPROACH),
                side * offset.abs().max(40.),
            );
            if open_to_hulls(grid, bay) && clear_run(grid, body, bay) {
                return Some(Guidance::Wait(bay));
            }
        }
        if distance_sq > FOOT_APPROACH * FOOT_APPROACH {
            return None;
        }
        let half_lane = (self.width * 0.5 - body.radius - 2.).max(0.);
        let lateral = offset.clamp(-half_lane, half_lane);
        let target = if outside > self.half && offset.abs() > half_lane {
            self.before(direction, self.half + body.radius, lateral)
        } else {
            self.before(direction, -self.half - body.radius, lateral)
        };
        let from = unit.get_position();
        (body.at.distance_squared(target) > 1.
            && grid
                .solid_contact(from, Vec3::new(target.x, from.y, target.y), false)
                .is_none())
        .then_some(Guidance::Steer(target))
    }
}

impl Passage {
    fn new(gap: Gap) -> Self {
        Self {
            gap,
            arrivals: Vec::new(),
        }
    }

    fn known_crossing(doors: &[Self], unit: &Object, body: &Body) -> Option<Crossing> {
        doors.iter().enumerate().find_map(|(passage, door)| {
            let gap = &door.gap;
            if !gap.within_approach(body.at) {
                return None;
            }
            let direction = gap.crossing_direction(unit, body.at)
                .or_else(|| gap.departing(unit, body))?;
            let distance = body.at.distance(gap.before(direction, gap.half, 0.));
            Some(Crossing {
                passage,
                approach: Approach {
                    id: body.id,
                    direction,
                    distance,
                },
            })
        })
    }

    fn register(
        doors: &mut Vec<Self>,
        unit: &Object,
        driver: DriverLook<'_>,
        found: Option<Discovery>,
    ) {
        let body = driver.body;
        // An earlier driver may already have reported this passage.
        let crossing = match driver.route {
            RouteCheck::Known(known) => Some(known),
            RouteCheck::Probe => Self::known_crossing(doors, unit, body),
        };
        if let Some(crossing) = crossing {
            doors[crossing.passage].arrivals.push(crossing.approach);
            return;
        }
        let Some(found) = found else { return };
        let index = doors
            .iter()
            .position(|d| {
                d.gap.at.distance(found.gap.at) < 30. && d.gap.axis.dot(found.gap.axis).abs() > 0.7
            })
            .unwrap_or(doors.len());
        if index == doors.len() {
            if index == MAX_QUEUES {
                return;
            }
            doors.push(Self::new(found.gap));
        }
        let passage = &mut doors[index];
        passage.arrivals.push(Approach {
            id: body.id,
            direction: passage.gap.direction(found.heading),
            distance: found.route_distance,
        });
    }

    /// A hull already inside takes priority. Prefer the existing flow
    /// among occupants, then the deepest hull and finally the lowest ID.
    fn select_flow(&self, occupants: impl Iterator<Item = Approach>) -> Option<f32> {
        let flow = self.gap.flow;
        if let Some(first) = occupants.min_by(|a, b| {
            (a.direction != flow)
                .cmp(&(b.direction != flow))
                .then_with(|| a.nearest_first(b))
        }) {
            return Some(first.direction);
        }
        if self
            .arrivals
            .iter()
            .any(|a| a.direction == flow && a.distance < 70.)
        {
            return Some(flow);
        }
        self.arrivals
            .iter()
            .min_by(|a, b| a.nearest_first(b))
            .map(|a| a.direction)
    }

    fn guide_vehicles(
        &mut self,
        grid: &PathfindingGrid,
        crowd: &mut Crowd,
        headings: &[Option<Vec2>],
        now: u32,
    ) {
        let occupants = crowd
            .occupants(self.gap.at, self.gap.half + 60.)
            .filter_map(|(slot, body)| self.gap.occupant(body, headings[slot]?));
        let Some(flow) = self.select_flow(occupants) else {
            return;
        };
        self.gap.flow = flow;
        self.gap.seen = now;
        let gap = &self.gap;
        let mut file: Vec<_> = self
            .arrivals
            .iter()
            .filter(|a| a.direction == flow)
            .filter_map(|a| {
                let body = &crowd.bodies[*crowd.places.get(&a.id)? as usize];
                Some(QueuedHull {
                    body,
                    distance_to_entry: gap.queue_distance(body.at, a.distance),
                    half_length: body.disc_offset + body.radius,
                })
            })
            .collect();
        file.sort_unstable_by(|a, b| {
            a.distance_to_entry
                .total_cmp(&b.distance_to_entry)
                .then(a.body.id.cmp(&b.body.id))
        });

        for hull in &file {
            if gap.needs_alignment(hull.body) {
                crowd.channels.insert(hull.body.id, *gap);
            }
            if let Some(lead) = gap.vehicle_lead(grid, hull) {
                crowd.leads.insert(hull.body.id, lead);
            }
        }
        for pair in file.windows(2) {
            let (leader, follower) = (&pair[0], &pair[1]);
            if follower.distance_to_entry > 0. {
                let room = gap.following_room(
                    follower.distance_to_entry - leader.distance_to_entry,
                    leader.half_length + follower.half_length,
                    leader.body.velocity,
                );
                crowd.queue.insert(follower.body.id, room);
            }
        }
        for arrival in self.arrivals.iter().filter(|a| a.direction != flow) {
            let Some(&slot) = crowd.places.get(&arrival.id) else {
                continue;
            };
            if let Some(bay) =
                gap.waiting_bay(grid, &crowd.bodies[slot as usize], arrival.direction)
            {
                crowd.bays.insert(arrival.id, bay);
            }
        }
    }
}

impl GameLogic {
    fn doorway_heading(&self, body: &Body) -> Option<Vec2> {
        if body.is_walker || !body.moving || body.layer != GROUND || body.owner.is_none() {
            return None;
        }
        let unit = self.objects.get(&body.id)?;
        // Dock traffic has its own queue. A redirected vehicle still
        // occupies the road but cannot reserve it for the old heading.
        if unit.work.on_supply_run || self.logistics.field_operations.fieldcraft.room.awaiting_route(unit) {
            return None;
        }
        let next = unit
            .movement
            .current_path_position()
            .or(unit.movement.target_position)?;
        (next.xz() - body.at).try_normalize()
    }

    fn discover_passages(
        &self,
        crowd: &Crowd,
        headings: &[Option<Vec2>],
        drivers: Vec<usize>,
        doors: &mut Vec<Passage>,
    ) {
        // Only looking runs in parallel. Commit discoveries in survey order
        // so worker scheduling cannot change right of way.
        let (known, objects) = (&*doors, &self.objects);
        let (grid, now) = (&self.pathfinding_system.grid, self.timing.frame);
        let look = |slot: usize| {
            let body = &crowd.bodies[slot];
            let way = headings[slot]?;
            let unit = objects.get(&body.id)?;
            // Keep guiding the tail of a column after the other drivers
            // leave. A lone stalled hull can also need a centerline.
            if let Some(crossing) = Passage::known_crossing(known, unit, body) {
                return Some((DriverLook { body, route: RouteCheck::Known(crossing) }, None));
            }
            let met = crowd.rank_near(body, 2. * SIGHT).any(|(row, peer)| {
                peer.id != body.id
                    && peer.owner == body.owner
                    && !peer.is_walker
                    && peer.moving
                    && headings[row].is_some_and(|theirs| {
                        theirs.dot(way) < -0.3 || peer.at.distance_squared(body.at) < 80. * 80.
                    })
            });
            if !met && !unit.needs_turning_room() { return None; }
            let door = door_ahead(grid, &route_ahead(unit, body.at), body, now);
            Some((DriverLook { body, route: RouteCheck::Probe }, door))
        };
        let found: Vec<_> = if drivers.len() >= PARALLEL_SEARCH_THRESHOLD {
            use rayon::prelude::*;
            drivers.into_par_iter().with_min_len(24).map(look).collect()
        } else {
            drivers.into_iter().map(look).collect()
        };
        for (driver, discovery) in found.into_iter().flatten() {
            if let Some(unit) = self.objects.get(&driver.body.id) {
                Passage::register(doors, unit, driver, discovery);
            }
        }
    }

    fn guide_walkers_at_passages(&self, crowd: &mut Crowd, doors: &[Passage]) {
        if doors.is_empty() {
            return;
        }
        let grid = &self.pathfinding_system.grid;
        for body in &crowd.bodies {
            if !body.is_walker || !body.moving || body.layer != GROUND {
                continue;
            }
            let Some(unit) = self.objects.get(&body.id) else {
                continue;
            };
            if unit.motion.movement_yield.is_moving_away() {
                continue;
            }
            match doors
                .iter()
                .find_map(|door| door.gap.foot_guidance(grid, unit, body))
            {
                Some(Guidance::Wait(at)) => {
                    crowd.bays.insert(body.id, at);
                }
                Some(Guidance::Steer(at)) => {
                    crowd.leads.insert(body.id, at);
                }
                None => {}
            }
        }
    }

    pub(super) fn mind_doorways(&mut self, crowd: &mut Crowd) {
        let now = self.timing.frame;
        let grid = &self.pathfinding_system.grid;
        let mut doors: Vec<_> = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.gaps)
            .into_iter()
            .filter(|gap| {
                now.wrapping_sub(gap.seen) <= GAP_MEMORY_TICKS
                    && narrows(grid, gap.at, gap.axis, gap.width + 8.).is_some()
            })
            .take(MAX_QUEUES)
            .map(Passage::new)
            .collect();
        // Keep headings aligned with the frozen cell rows, but schedule
        // only eligible drivers. Walkers still need remembered passages.
        let mut drivers = Vec::new();
        let mut headings = Vec::new();
        for (slot, body) in crowd.bodies.iter().enumerate() {
            if let Some(heading) = self.doorway_heading(body) {
                if headings.is_empty() {
                    headings.resize(crowd.bodies.len(), None);
                }
                headings[slot] = Some(heading);
                drivers.push(slot);
            }
        }
        if !drivers.is_empty() {
            self.discover_passages(crowd, &headings, drivers, &mut doors);
            for passage in &mut doors {
                passage.guide_vehicles(grid, crowd, &headings, now);
            }
        }
        self.guide_walkers_at_passages(crowd, &doors);
        self.logistics.field_operations.fieldcraft.room.gaps = doors.into_iter().map(|door| door.gap).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outdated_path_cannot_reserve_a_passage_after_a_reversal() {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let mut template = ThingTemplate::new("QueuedTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        let id = ObjectId(1);
        let mut tank = Object::new(template, id, Team::USA);
        let at = Vec3::new(200., 0., 200.);
        tank.set_position(at);
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        tank.owner_player_id = Some(1);
        tank.set_ai_state(AIState::Moving, 1, &mut ObjectAudio::record(&mut Vec::new()));
        tank.movement.target_position = Some(at + Vec3::X * 80.);
        tank.motion.navigation.requested_destination = Some(at - Vec3::X * 80.);
        tank.motion.navigation.waiting_for_path = true;
        world.objects.insert(id, tank);
        world.share_berths(&[id]);
        let crowd = Crowd::survey(&world);
        let body = &crowd.bodies[0];
        assert_eq!(world.doorway_heading(body), None);
        let tank = world.objects.get_mut(&id).unwrap();
        tank.motion.navigation.waiting_for_path = false;
        tank.movement.target_position = tank.motion.navigation.requested_destination;
        assert_eq!(world.doorway_heading(body), Some(-Vec2::X));
    }

    #[test]
    fn channel_clearance_accounts_for_yaw_and_offset_in_both_directions() {
        let mut template = ThingTemplate::new("DoorwayTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        template.geometry.geometry_info.authored = true;
        template.geometry.geometry_info.geom_type = HostGeometryType::Box;
        template.geometry.geometry_info.major_radius = 15.;
        template.geometry.geometry_info.minor_radius = 10.;
        template.geometry.geometry_info.height = 10.;
        let mut tank = Object::new(template, ObjectId(1), Team::USA);
        tank.motion.locomotor.loco_appearance = LocomotorAppearance::Treads;
        for (flow, yaw) in [(1., 0.), (-1., std::f32::consts::PI)] {
            let mut gap = Gap {
                at: Vec2::splat(200.),
                axis: Vec2::X,
                half: 10.,
                width: 20.,
                flow,
                seen: 0,
            };
            let forward = Vec3::new(18. * flow, 1., 0.);
            let mut drive = |gap: &Gap, heading: f32, offset: f32| {
                tank.set_position(Vec3::new(200. - flow * 30., 0., 200. + offset));
                tank.set_orientation(heading);
                tank.set_physical_velocity(forward);
                gap.align_velocity(&mut tank, 1. / 30., 30.);
                tank.physical_velocity()
            };
            assert_eq!(drive(&gap, yaw, 0.), forward);
            assert_eq!(drive(&gap, yaw + 0.004, 0.), Vec3::Y);
            gap.width = 20.2;
            assert_eq!(drive(&gap, yaw + 0.005, 0.), forward);
            let recenter = drive(&gap, yaw + 0.005, 0.05);
            assert_eq!(recenter.x, 0.);
            assert!(recenter.z < 0.);
            assert_eq!(recenter.y, 1.);
        }
    }

    #[test]
    fn parallel_probes_preserve_known_and_new_queues_in_survey_order() {
        use generals_sim::pathfinding::PathfindCellType;

        let mut world = GameLogic::new();
        let grid = &mut world.pathfinding_system.grid;
        *grid = PathfindingGrid::new(600., 600., 10.);
        for x in [195., 205.] {
            for z in [85., 115., 235., 265.] {
                let cell = grid.world_to_grid(Vec3::new(x, 0., z));
                grid.set_cell_type(cell, PathfindCellType::Impassable);
            }
        }
        let mut template = ThingTemplate::new("DoorwayTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        // Interleave a remembered crossing, an excluded supply truck and
        // three independent probes of the same new opening.
        let last = PARALLEL_SEARCH_THRESHOLD as u32 + 1;
        for id in 1..=last {
            let (x, z) = match id {
                1 => (150., 100.),
                2 => (175., 100.),
                3 => (150., 250.),
                4 => (120., 100.),
                5 => (120., 250.),
                6 => (295., 100.),
                7 => (295., 250.),
                _ => (60. + (id % 7) as f32 * 16., 360. + (id / 7) as f32 * 16.),
            };
            let mut unit = Object::new(template.clone(), ObjectId(id), Team::Neutral);
            unit.owner_player_id = Some(0);
            unit.motion.pathfind_layer = GROUND;
            unit.work.on_supply_run = id == 2;
            unit.set_position(Vec3::new(x, 0., z));
            unit.set_physical_velocity(Vec3::X * if x < 200. { 8. } else { -8. });
            unit.movement.target_position =
                Some(unit.get_position() + unit.physical_velocity() * 20.);
            world.objects.insert(unit.id, unit);
        }
        let run = |world: &mut GameLogic, full: bool| {
            world.logistics.field_operations.fieldcraft.room.gaps = vec![Gap {
                at: Vec2::new(200., 100.),
                axis: Vec2::X,
                half: 10.,
                width: 20.,
                flow: 1.,
                seen: world.timing.frame,
            }];
            let mut crowd = Crowd::survey(world);
            for body in &mut crowd.bodies {
                body.radius = 5.;
                body.disc_offset = 3.;
                if body.id == ObjectId(last) {
                    // Only this open-road driver changes eligibility.
                    body.moving = full;
                }
            }
            let eligible = crowd
                .bodies
                .iter()
                .filter_map(|b| world.doorway_heading(b))
                .count();
            assert_eq!(eligible, PARALLEL_SEARCH_THRESHOLD - usize::from(!full));
            world.mind_doorways(&mut crowd);
            (
                world.logistics.field_operations.fieldcraft.room.gaps.clone(),
                crowd.queue,
                crowd.bays,
                crowd.leads,
            )
        };
        let serial = run(&mut world, false);
        let parallel = run(&mut world, true);
        assert_eq!(serial, parallel);
        let (gaps, queue, bays, _) = parallel;
        assert_eq!(gaps.len(), 2);
        assert_eq!(gaps[0].axis, Vec2::X, "preserve the remembered passage");
        assert_eq!(queue.len(), 2);
        assert!(queue.contains_key(&ObjectId(4)) && queue.contains_key(&ObjectId(5)));
        assert_eq!(bays.len(), 2);
        assert!(bays.contains_key(&ObjectId(6)) && bays.contains_key(&ObjectId(7)));
    }

    #[test]
    fn doorway_probes_match_full_rays_across_widths_angles_and_cell_edges() {
        use crate::game_logic::pathfinding::GridPos;
        use generals_sim::pathfinding::PathfindCellType;

        // The original rule samples both full rays before selecting an axis.
        fn full_rays(
            grid: &PathfindingGrid,
            p: Vec2,
            dir: Vec2,
            need: f32,
        ) -> Option<(Vec2, f32, f32)> {
            const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
            if !open_to_hulls(grid, p) {
                return None;
            }
            [Vec2::X, Vec2::Y, Vec2::new(D, D), Vec2::new(D, -D)]
                .into_iter()
                .filter(|across| across.dot(dir).abs() < 0.8)
                .filter_map(|across| {
                    let reach = |side: f32| {
                        (1..=(need / 4.) as i32)
                            .take_while(|&k| open_to_hulls(grid, p + across * side * k as f32 * 4.))
                            .count() as f32
                            * 4.
                    };
                    let (a, b) = (reach(1.), reach(-1.));
                    (a + b + 4. < need).then_some((across, a + b + 4., (a - b) / 2.))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
        }

        for size in [3.5, 10., 17.] {
            let mut grid = PathfindingGrid::new(32. * size, 32. * size, size);
            for i in 2..30 {
                grid.set_cell_type(GridPos::new(i, 10), PathfindCellType::Impassable);
                grid.set_cell_type(GridPos::new(i, 14), PathfindCellType::Water);
                grid.set_cell_type(GridPos::new(19, i), PathfindCellType::Obstacle);
            }
            for x in [-1.5, 0., 5.5, 17., 18.999, 19., 31.75] {
                for y in [0., 7.5, 10., 11., 12.5, 13.999, 15., 31.5] {
                    let p = Vec2::new(x, y) * size;
                    for dir in [
                        Vec2::X,
                        -Vec2::Y,
                        Vec2::ONE.normalize(),
                        Vec2::new(-1., 1.).normalize(),
                        Vec2::new(0.8, 0.6),
                        Vec2::new(0.6, -0.8),
                        Vec2::new(-0.28, 0.96),
                    ] {
                        for need in [0., 4., 4.01, 8., 12., 15.99, 16., 16.01, 25., 40., 60., 96.] {
                            assert_eq!(
                                narrows(&grid, p, dir, need).map(|o| (
                                    o.across,
                                    o.width,
                                    o.center_offset
                                )),
                                full_rays(&grid, p, dir, need),
                                "cell size {size}, p {p:?}, dir {dir:?}, need {need}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn exact_fit_uses_grid_edges_regardless_of_the_sample_position() {
        use generals_sim::pathfinding::PathfindCellType;
        let mut grid = PathfindingGrid::new_with_origin(
            Vec3::new(3., 0., 2.), 400., 400., 10.,
        );
        for z in [87., 117.] {
            let cell = grid.world_to_grid(Vec3::new(198., 0., z));
            grid.set_cell_type(cell, PathfindCellType::Impassable);
        }
        for at in [93., 96.5, 102., 105., 111.] {
            let sample = Vec2::new(198., at);
            for dir in [-Vec2::X, Vec2::X] {
                let opening = narrows(&grid, sample, dir, 40.).unwrap();
                let gap = opening.measure_gap(&grid, sample, 40., 0);
                assert_eq!(gap.width, 20.);
                assert_eq!(gap.at.y, 102.);
            }
        }
    }

    #[test]
    fn queue_uses_only_bounded_forward_progress_of_its_leader() {
        let mut gap = Gap {
            at: Vec2::ZERO,
            axis: Vec2::X,
            half: 10.,
            width: 20.,
            flow: 1.,
            seen: 0,
        };
        for flow in [-1., 1.] {
            gap.flow = flow;
            let inside = gap.before(flow, 6., 1.);
            assert_eq!(gap.queue_distance(inside, 4.1), -4.);
            assert_eq!(gap.queue_distance(gap.before(flow, 19., 0.), 9.), 9.);
            let ahead = Vec2::X * flow * 12.;
            assert_eq!(gap.following_room(24., 20., Vec2::ZERO), 1.);
            assert_eq!(gap.following_room(24., 20., ahead), 7.);
            assert_eq!(gap.following_room(24., 20., -ahead), 1.);
            assert_eq!(gap.following_room(24., 20., ahead.perp()), 1.);
            assert_eq!(gap.following_room(24., 20., 10. * ahead), 11.);
        }
    }

    #[test]
    fn a_tank_centering_at_the_mouth_never_aims_back_at_the_queue() {
        let gap = Gap {
            at: Vec2::new(1150., 1080.),
            axis: Vec2::X,
            half: 10.,
            width: 20.,
            flow: 1.,
            seen: 0,
        };
        for side in [-1., 1.] {
            let early = gap.entry_lead(side, 100., 12.);
            assert!(-side * gap.along(early) > gap.alignment_distance(12.));
            let mut last = f32::NEG_INFINITY;
            for out in [100., 34., 21., 15., 10.5] {
                let tank = gap.before(side, out, -5.);
                let lead = gap.entry_lead(side, out, 12.);
                assert_eq!(gap.aside(lead), 0.);
                assert!((lead - tank).dot(gap.axis * side) > 6.);
                let progress = gap.along(lead) * side;
                assert!(progress >= last);
                last = progress;
            }
        }
    }

    #[test]
    fn parked_tanks_hold_their_place_along_either_shoulder() {
        let mut world = GameLogic::new();
        let mut template = ThingTemplate::new("WaitingTank");
        template.add_kind_of(KindOf::Vehicle).set_health(100.);
        let id = ObjectId(1);
        let mut tank = Object::new(template, id, Team::Neutral);
        tank.set_position(Vec3::splat(200.).with_y(0.));
        world.objects.insert(id, tank);
        let mut crowd = Crowd::survey(&world);
        let tank = &mut crowd.bodies[0];
        tank.radius = 5.;
        tank.disc_offset = 3.;
        let grid = PathfindingGrid::new(400., 400., 10.);
        let gap = Gap {
            at: Vec2::splat(200.),
            axis: Vec2::X,
            half: 10.,
            width: 20.,
            flow: 1.,
            seen: 0,
        };
        for direction in [-1., 1.] {
            for side in [-1., 1.] {
                tank.at = gap.before(direction, 80., side * 18.);
                let bay = gap.waiting_bay(&grid, tank, direction).unwrap();
                // One unit shy of the wide shoulder. No full-length lurch.
                assert_eq!(bay, gap.before(direction, 76., side * 19.));
                tank.at = bay;
                assert_eq!(gap.waiting_bay(&grid, tank, direction), Some(bay));
            }
        }
    }

    #[test]
    fn walkers_yield_on_the_near_shoulder_without_retreating_from_the_mouth() {
        let mut world = GameLogic::new();
        world.pathfinding_system.grid = PathfindingGrid::new(400., 400., 10.);
        let mut template = ThingTemplate::new("DoorwayWalker");
        template.add_kind_of(KindOf::Infantry).set_health(100.);
        let id = ObjectId(1);
        let mut unit = Object::new(template, id, Team::Neutral);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        unit.motion.pathfind_layer = GROUND;
        world.objects.insert(id, unit);
        for direction in [-1., 1.] {
            let gap = Gap {
                at: Vec2::splat(200.),
                axis: Vec2::X,
                half: 10.,
                width: 20.,
                flow: -direction,
                seen: 0,
            };
            for side in [-1., 1.] {
                for outside in [110., 20., 15.] {
                    let at = gap.before(direction, outside, side * 5.);
                    let unit = world.objects.get_mut(&id).unwrap();
                    unit.set_position(Vec3::new(at.x, 0., at.y));
                    unit.set_physical_velocity(Vec3::X * direction * 8.);
                    unit.movement.target_position =
                        Some(Vec3::new(200. + direction * 100., 0., 200.));
                    let mut crowd = Crowd::survey(&world);
                    world.guide_walkers_at_passages(&mut crowd, &[Passage::new(gap)]);
                    if outside == 15. {
                        assert!(!crowd.bays.contains_key(&id));
                        assert!((crowd.leads[&id] - at).x * direction > 0.);
                    } else {
                        let bay = crowd.bays[&id];
                        assert_eq!(gap.aside(bay), side * 40.);
                        assert_eq!(-direction * gap.along(bay), outside.min(75.));
                    }
                }
            }
        }
    }

    #[test]
    fn remembered_passage_guides_walkers_without_drivers_until_expiry() {
        use generals_sim::pathfinding::PathfindCellType;

        let mut world = GameLogic::new();
        let grid = &mut world.pathfinding_system.grid;
        *grid = PathfindingGrid::new(400., 400., 10.);
        for z in [185., 215.] {
            let cell = grid.world_to_grid(Vec3::new(205., 0., z));
            grid.set_cell_type(cell, PathfindCellType::Impassable);
        }
        let mut template = ThingTemplate::new("DoorwayWalker");
        template.add_kind_of(KindOf::Infantry).set_health(100.);
        let id = ObjectId(1);
        let mut unit = Object::new(template, id, Team::Neutral);
        unit.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
        unit.motion.pathfind_layer = GROUND;
        unit.set_position(Vec3::new(150., 0., 205.));
        unit.set_physical_velocity(Vec3::X * 8.);
        unit.movement.target_position = Some(Vec3::new(300., 0., 200.));
        world.objects.insert(id, unit);
        world.logistics.field_operations.fieldcraft.room.gaps = vec![Gap {
            at: Vec2::splat(200.),
            axis: Vec2::X,
            half: 10.,
            width: 20.,
            flow: -1.,
            seen: 0,
        }];
        for now in [GAP_MEMORY_TICKS, GAP_MEMORY_TICKS + 1] {
            world.timing.frame = now;
            let mut crowd = Crowd::survey(&world);
            assert_eq!(crowd.bodies.len(), 1);
            assert!(world.doorway_heading(&crowd.bodies[0]).is_none());
            world.mind_doorways(&mut crowd);
            let remembered = now == GAP_MEMORY_TICKS;
            assert_eq!(crowd.bays.contains_key(&id), remembered);
            assert_eq!(world.logistics.field_operations.fieldcraft.room.gaps.len(), usize::from(remembered));
        }
    }

    #[test]
    fn occupants_precede_waiters_and_a_nearby_column_keeps_its_turn() {
        let gap = Gap {
            at: Vec2::ZERO,
            axis: Vec2::X,
            half: 10.,
            width: 20.,
            flow: 1.,
            seen: 0,
        };
        let mut passage = Passage::new(gap);
        let driver = |id, direction, distance| Approach {
            id: ObjectId(id),
            direction,
            distance,
        };
        assert_eq!(passage.select_flow(std::iter::empty()), None);
        passage.arrivals = vec![driver(3, -1., 4.), driver(1, 1., 69.)];
        assert_eq!(passage.select_flow(std::iter::empty()), Some(1.));
        let inside = driver(7, -1., -8.);
        assert_eq!(passage.select_flow([inside].into_iter()), Some(-1.));
        assert_eq!(
            passage.select_flow([inside, driver(8, 1., -1.)].into_iter()),
            Some(1.)
        );
        passage.arrivals[1].distance = 70.;
        assert_eq!(passage.select_flow(std::iter::empty()), Some(-1.));
        passage.gap.flow = 0.;
        passage.arrivals[1].distance = 4.;
        assert_eq!(passage.select_flow(std::iter::empty()), Some(1.));
        passage.arrivals.reverse();
        assert_eq!(passage.select_flow(std::iter::empty()), Some(1.));
    }
}
