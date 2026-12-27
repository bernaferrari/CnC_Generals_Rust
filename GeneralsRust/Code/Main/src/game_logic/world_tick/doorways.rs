//! One-lane gaps. Where a wall, a bridgehead or two houses leave room for a
//! single hull, friends coming from both sides take turns: whoever is in the
//! gap has it, then the side that is nearer. The others wait beside the way
//! out, not in front of it, so that those coming through have somewhere to go.
//!
//! The gaps are found afresh every tick from where everybody is going. Only
//! whose turn it is at each is remembered, so that nobody loses it halfway.
use super::super::*;
use super::crowd::{Body, Crowd};
use crate::game_logic::elbow_room::Gap;
use generals_sim::pathfinding::SURFACE_GROUND;
use glam::{Vec2, Vec3Swizzles};

/// How far ahead along his way a driver looks for a gap.
const SIGHT: f32 = 200.;
// Queue only a bounded number of live choke points per world. Other
// passages retain normal local steering until a ticket expires.
const MAX_QUEUES: usize = 48;
const STEP: f32 = 8.;
/// Hold walkers outside the space needed to turn an exiting column.
/// Use the same approach length for guidance when their turn begins.
const FOOT_APPROACH: f32 = 65.;

/// Those who will come through a gap: who, which way, and how far still.
type Coming = Vec<(ObjectId, f32, f32)>;

impl Gap {
    pub(super) fn within_approach(&self, at: Vec2) -> bool {
        self.at.distance_squared(at) < SIGHT * SIGHT
    }

    fn along(&self, p: Vec2) -> f32 { (p - self.at).dot(self.axis) }
    fn aside(&self, p: Vec2) -> f32 { (p - self.at).dot(self.axis.perp()) }
    /// `out` before it as seen by those going its `side` way, `off` its middle.
    fn before(&self, side: f32, out: f32, off: f32) -> Vec2 { self.at - self.axis * side * out + self.axis.perp() * off }

    // Distance to the mouth increases again after entry. Inside the passage,
    // keep signed progress so the leader never appears behind its follower.
    fn queue_distance(&self, position: Vec2, remaining: f32) -> f32 {
        let outside = -self.flow * self.along(position) - self.half;
        if outside > 0. && remaining > 0. { remaining } else { outside }
    }

    /// A stationary queue needs a full hull of clearance. A rolling queue
    /// can also use the space its leader will clear during the next headway.
    /// The live swept contact test still has final say over every step.
    fn following_room(&self, spacing: f32, lengths: f32, velocity: Vec2) -> f32 {
        let progress = velocity.dot(self.axis) * self.flow;
        let lead = (progress * 0.5).clamp(0., lengths * 0.5);
        (spacing + lead - lengths - 3.).max(0.)
    }

    /// Line up before the entrance. A vehicle that has already passed the
    /// usual approach point must keep aiming ahead while it centers itself.
    fn entry_lead(&self, side: f32, out: f32, half_length: f32) -> Vec2 {
        let approach = self.half + 1.3 * half_length;
        self.before(side, approach.min(out - 0.65 * half_length), 0.)
    }
}

/// Corners of a driver's way.
type Look = Vec<Vec2>;

fn open_to_hulls(grid: &PathfindingGrid, p: Vec2) -> bool {
    let cell = grid.world_to_grid(Vec3::new(p.x, 0., p.y));
    grid.is_valid_pos(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false)
}

/// The narrowest way across `p` if there is no room for two of `need`.
fn narrows(grid: &PathfindingGrid, p: Vec2, dir: Vec2, need: f32) -> Option<(Vec2, f32, f32)> {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const SAMPLE: f32 = 4.;
    let cell_at = |p: Vec2| grid.world_to_grid(Vec3::new(p.x, 0., p.y));
    let open = |cell| grid.is_valid_pos(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false);
    let center = cell_at(p);
    if !(need > SAMPLE) || !open(center) { return None; }
    let mut best = None;
    let mut limit = need;
    'axis: for across in [Vec2::X, Vec2::Y, Vec2::new(D, D), Vec2::new(D, -D)] {
        if !(across.dot(dir).abs() < 0.8) { continue; }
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
                    if !open(cell) { break; }
                    previous = cell;
                }
                let distance = k as f32 * SAMPLE;
                // Width only grows. A tie belongs to the earlier axis.
                if other + distance + SAMPLE >= limit { continue 'axis; }
                reach[i] = distance;
            }
        }
        let [a, b] = reach;
        limit = a + b + SAMPLE;
        best = Some((across, limit, (a - b) / 2.));
        if limit == SAMPLE { break; }
    }
    best
}

/// The first gap on his way, how far it is, and which way he goes through.
fn door_ahead(grid: &PathfindingGrid, route: &[Vec2], me: &Body, now: u32) -> Option<(Gap, f32, Vec2)> {
    let need = 4. * me.radius + 4.;
    let mut gone = 0.;
    for pair in route.windows(2) {
        let (from, leg) = (pair[0], pair[1] - pair[0]);
        let long = leg.length();
        if let Some(dir) = leg.try_normalize() {
            let mut s = 0.;
            while s <= long && gone + s <= SIGHT {
                if let Some((across, width, off)) = narrows(grid, from + dir * s, dir, need) {
                    let mid = from + dir * s + across * off;
                    let axis = across.perp();
                    let run = |side: f32| (1..=20).take_while(|&k| narrows(grid, mid + axis * side * k as f32 * STEP, axis, need).is_some()).count() as f32 * STEP;
                    let (a, b) = (run(1.), run(-1.));
                    let door = Gap { at: mid + axis * (a - b) / 2., axis, half: (a + b) / 2. + STEP / 2., width, flow: 0., seen: now };
                    return Some((door, gone + s, dir));
                }
                s += STEP;
            }
        }
        gone += long;
    }
    None
}

impl GameLogic {
    fn open_to_hulls(&self, p: Vec2) -> bool { open_to_hulls(&self.pathfinding_system.grid, p) }

    fn clear_run(&self, b: &Body, to: Vec2) -> bool {
        let Some(way) = (to - b.at).try_normalize() else { return true };
        self.pathfinding_system.grid.steering_contact(Vec3::new(b.at.x, 0., b.at.y), Vec3::new(to.x, 0., to.y), way,
            Vec2::new(b.half + b.radius, b.radius), false).is_none()
    }

    fn narrows(&self, p: Vec2, dir: Vec2, need: f32) -> Option<(Vec2, f32, f32)> { narrows(&self.pathfinding_system.grid, p, dir, need) }

    /// Off his line, his way still leads through a gap others know of.
    fn crosses(o: &Object, me: &Body, gap: &Gap) -> Option<f32> {
        let mut from = me.at;
        let mut ahead = o.movement.path_cursor;
        let mut next = o.movement.current_path_position().or(o.movement.target_position);
        for _ in 0..3 {
            let to = next?.xz();
            let (a, b) = (gap.along(from), gap.along(to));
            if a * b < 0. && gap.aside(from + (to - from) * (a / (a - b))).abs() < gap.width / 2. + 30. { return Some(b.signum()); }
            from = to;
            ahead.advance(&o.movement.path);
            next = ahead.current().and_then(|i| o.movement.path.node(i)).map(|n| n.position);
        }
        None
    }

    /// The corners of his way as far as he looks, himself first.
    fn route_ahead(&self, o: &Object, at: Vec2) -> Look {
        let mut route = vec![at];
        let mut gone = 0.;
        let mut ahead = o.movement.path_cursor;
        let mut next = o.movement.current_path_position().or(o.movement.target_position);
        while let Some(to) = next.map(|n| n.xz()) {
            gone += route[route.len() - 1].distance(to);
            route.push(to);
            if gone > SIGHT { break; }
            ahead.advance(&o.movement.path);
            next = ahead.current().and_then(|i| o.movement.path.node(i)).map(|n| n.position);
        }
        route
    }

    /// Who waits this tick, and where.
    pub(super) fn mind_doorways(&mut self, crowd: &mut Crowd) {
        let now = self.frame;
        // Those known already come first, and with them whose turn it is.
        let mut doors: Vec<(Gap, Coming)> = std::mem::take(&mut self.fieldcraft.room.gaps).into_iter()
            .filter(|g| now.wrapping_sub(g.seen) <= 15 && self.narrows(g.at, g.axis, g.width + 8.).is_some())
            .take(MAX_QUEUES).map(|g| (g, Vec::new())).collect();
        let ground = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        let bound = |b: &Body| {
            if b.man || !b.moving || b.layer != ground || b.owner.is_none() { return None; }
            let o = self.objects.get(&b.id)?;
            // Collectors pass each other anyhow, see `Object::works_beside`.
            // Mass ranks follow their own clearance-tested waypoints.
            // A single-file ticket queue across an entire field would
            // funnel every column through the same entrance.
            if o.on_supply_run || self.fieldcraft.room.marching(o) { return None; }
            let m = &o.movement;
            (m.current_path_position().or(m.target_position)?.xz() - b.at).try_normalize()
        };
        let ways: Vec<Option<Vec2>> = crowd.bodies.iter().map(bound).collect();
        // Looking ahead only reads the ground, so all drivers look at once.
        // Settling who goes first is done in order below.
        let looks: Vec<Option<Look>> = {
            let look = |(i, me): (usize, &Body)| {
                let way = ways[i]?;
                // Alone there is nothing to settle: it takes somebody to queue
                // with, or somebody coming the other way.
                let met = crowd.rank_near(me, 2. * SIGHT).any(|p| p.id != me.id && p.owner == me.owner && !p.man && p.moving
                    && crowd.places.get(&p.id).and_then(|&k| ways[k as usize])
                        .is_some_and(|theirs| theirs.dot(way) < -0.3 || p.at.distance_squared(me.at) < 80. * 80.));
                if !met { return None; }
                let unit = self.objects.get(&me.id)?;
                // A known approach is still resolved in driver order below.
                // No need to sample the same strip of ground for each vehicle.
                if doors.iter().any(|(gap, _)| gap.within_approach(me.at)
                    && Self::crosses(unit, me, gap).is_some()) {
                    return Some(Vec::new());
                }
                Some(self.route_ahead(unit, me.at))
            };
            crowd.bodies.iter().enumerate().map(look).collect()
        };
        let grid = &self.pathfinding_system.grid;
        let now_seen = self.frame;
        let ahead = |(me, route): (&Body, &Option<Look>)| route.as_ref().and_then(|r| door_ahead(grid, r, me, now_seen));
        let found: Vec<Option<(Gap, f32, Vec2)>> = if looks.iter().flatten().count() >= 48 {
            use rayon::prelude::*;
            crowd.bodies.par_iter().zip(&looks).map(ahead).collect()
        } else {
            crowd.bodies.iter().zip(&looks).map(ahead).collect()
        };
        for (i, me) in crowd.bodies.iter().enumerate() {
            if looks[i].is_none() { continue; }
            let Some(o) = self.objects.get(&me.id) else { continue };
            if let Some((k, side)) = doors.iter().enumerate().filter(|(_, d)| d.0.within_approach(me.at))
                .find_map(|(k, d)| Self::crosses(o, me, &d.0).map(|side| (k, side)))
            {
                let gap = &doors[k].0;
                let left = me.at.distance(gap.before(side, gap.half, 0.));
                doors[k].1.push((me.id, side, left));
                continue;
            }
            let Some((gap, left, dir)) = found[i].clone() else { continue };
            let k = doors.iter().position(|d| d.0.at.distance(gap.at) < 30. && d.0.axis.dot(gap.axis).abs() > 0.7)
                .unwrap_or(doors.len());
            if k == doors.len() {
                if k == MAX_QUEUES { continue; }
                doors.push((gap, Vec::new()));
            }
            let side = if dir.dot(doors[k].0.axis) >= 0. { 1. } else { -1. };
            doors[k].1.push((me.id, side, left));
        }
        for (gap, coming) in &mut doors {
            // In it, or with one end still in it.
            let inside = crowd.near(gap.at, gap.half + 60.).filter_map(|b| {
                let way = ways[*crowd.places.get(&b.id)? as usize]?;
                let s = gap.along(b.at).abs() - gap.half - b.half - b.radius;
                (s < 0. && gap.aside(b.at).abs() < gap.width / 2. + b.radius)
                    .then_some((s, b.id, if way.dot(gap.axis) >= 0. { 1. } else { -1. }))
            }).min_by(|a, b| (a.2 != gap.flow).cmp(&(b.2 != gap.flow)).then(a.0.total_cmp(&b.0)).then(a.1.cmp(&b.1)));
            // As long as one of them is at the mouth it stays their turn.
            let still = Some(gap.flow).filter(|f| coming.iter().any(|c| c.1 == *f && c.2 < 70.));
            let nearest = coming.iter().min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
            let Some(flow) = inside.map(|i| i.2).or(still).or(nearest.map(|n| n.1)) else { continue };
            (gap.flow, gap.seen) = (flow, now);
            let gap = &*gap;
            // One behind the other into the mouth, nearest first.
            let mut file: Vec<(f32, ObjectId, f32)> = coming.iter().filter(|c| c.1 == flow).filter_map(|&(id, _, left)| {
                let b = &crowd.bodies[*crowd.places.get(&id)? as usize];
                Some((gap.queue_distance(b.at, left), id, b.half + b.radius))
            }).collect();
            file.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            // Those who had stepped off the road line up with it first.
            for &(_, id, long) in &file {
                let b = &crowd.bodies[crowd.places[&id] as usize];
                let (out, over) = (-flow * gap.along(b.at), gap.aside(b.at));
                if out <= gap.half + long {
                    // A cell-centre waypoint beside the wall can turn a hull
                    // into the jamb. Steer through the centre to the far lip.
                    let exit = gap.before(flow, -gap.half - long, 0.);
                    if self.clear_run(b, exit) {
                        crowd.leads.insert(id, exit);
                    }
                } else if out < 120. && over.abs() > (gap.width / 2. - b.radius - 3.).max(1.5) {
                    let lead = gap.entry_lead(flow, out, long);
                    if lead.distance(b.at) > 6. { crowd.leads.insert(id, lead); }
                }
            }
            for pair in file.windows(2) {
                let (front, back) = (pair[0], pair[1]);
                if back.0 > 0. {
                    let leader = &crowd.bodies[crowd.places[&front.1] as usize];
                    let room = gap.following_room(back.0 - front.0, front.2 + back.2, leader.going);
                    crowd.queue.insert(back.1, room);
                }
            }
            for &(id, side, _) in coming.iter() {
                if side == flow { continue; }
                let Some(b) = crowd.places.get(&id).map(|&k| crowd.bodies[k as usize]) else { continue };
                let long = b.half + b.radius;
                // Seen from the gap, on his side of it.
                let (out, over) = (-side * gap.along(b.at), gap.aside(b.at));
                if out < gap.half { continue; }
                let near = gap.half + 3.5 * long;
                let hand = if over.abs() > 1. { over.signum() } else if id.0 % 2 == 0 { 1. } else { -1. };
                let place = |s: f32, off: f32| gap.before(side, s, off);
                // Wide of the way out if the ground allows, else just beside it.
                let shoulders = [(long + b.radius + 6., long), (2. * b.radius + 2., 0.)];
                let at = shoulders.into_iter()
                    .flat_map(|(lane, advance)| [(hand, lane, advance), (-hand, lane, advance)])
                    .find_map(|(hand, lane, advance)| {
                        let off = if over * hand >= lane { over } else { hand * lane };
                        // A wide shoulder leaves room for the nose to swing
                        // while the queue rolls up. In the narrow fallback
                        // bay, finish the sidestep and hold clear of the wall.
                        let s = (out - 3. * (off - over).abs() - advance).clamp(near, near + 60.);
                        let edge = gap.axis.perp() * (b.radius + 1.);
                        let at = place(s, off);
                        (self.open_to_hulls(at) && self.open_to_hulls(at + edge) && self.open_to_hulls(at - edge) && self.clear_run(&b, at)).then_some(at)
                    })
                    .unwrap_or_else(|| if out > near { place(near, over) } else { b.at });
                crowd.bays.insert(id, at);
            }
        }
        // A foot path can graze the corner of a blocked cell even when its
        // centerline is valid. Aim through the usable width of the opening,
        // without joining the long vehicle queue. Never shortcut a wall.
        if !doors.is_empty() {
            for b in &crowd.bodies {
                if !b.man || !b.moving || b.layer != ground { continue; }
                let Some(unit) = self.objects.get(&b.id) else { continue };
                if unit.movement_yield.is_moving_away() || self.fieldcraft.room.marching(unit) { continue; }
                for (gap, _) in &doors {
                    if gap.at.distance_squared(b.at) > 125. * 125. { continue; }
                    let Some(side) = Self::crosses(unit, b, gap) else { continue };
                    // Hold foot traffic clear of the exit of an oncoming
                    // column. Anyone already in the opening should clear it.
                    let outside = -side * gap.along(b.at);
                    if gap.flow * side < 0. && outside > gap.half + 8. {
                        let over = gap.aside(b.at);
                        let hand = if over.abs() > 1. { over.signum() }
                            else if b.id.0 % 2 == 0 { 1. } else { -1. };
                        // Keep the nearest shoulder, with space for a hull to
                        // emerge and turn. Never steer into a blocked shoulder.
                        let wait = gap.before(side, gap.half + FOOT_APPROACH, hand * over.abs().max(40.));
                        if self.open_to_hulls(wait) && self.clear_run(b, wait) {
                            crowd.bays.insert(b.id, wait);
                            break;
                        }
                    }
                    if gap.at.distance_squared(b.at) > FOOT_APPROACH * FOOT_APPROACH { continue; }
                    let half_lane = (gap.width * 0.5 - b.radius - 2.).max(0.);
                    let offset = gap.aside(b.at).clamp(-half_lane, half_lane);
                    let to = if outside > gap.half && gap.aside(b.at).abs() > half_lane {
                        gap.before(side, gap.half + b.radius, offset)
                    } else {
                        gap.before(side, -gap.half - b.radius, offset)
                    };
                    if b.at.distance_squared(to) > 1. && grid.solid_contact(
                        unit.get_position(), Vec3::new(to.x, unit.get_position().y, to.y), false,
                    ).is_none() {
                        crowd.leads.insert(b.id, to);
                        break;
                    }
                }
            }
        }
        self.fieldcraft.room.gaps = doors.into_iter().map(|d| d.0).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doorway_probes_match_full_rays_across_widths_angles_and_cell_edges() {
        use crate::game_logic::pathfinding::GridPos;
        use generals_sim::pathfinding::PathfindCellType;

        // The original rule samples both full rays before selecting an axis.
        fn full_rays(grid: &PathfindingGrid, p: Vec2, dir: Vec2, need: f32) -> Option<(Vec2, f32, f32)> {
            const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
            if !open_to_hulls(grid, p) { return None; }
            [Vec2::X, Vec2::Y, Vec2::new(D, D), Vec2::new(D, -D)].into_iter()
                .filter(|across| across.dot(dir).abs() < 0.8)
                .filter_map(|across| {
                    let reach = |side: f32| (1..=(need / 4.) as i32)
                        .take_while(|&k| open_to_hulls(grid, p + across * side * k as f32 * 4.))
                        .count() as f32 * 4.;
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
                        Vec2::X, -Vec2::Y, Vec2::ONE.normalize(), Vec2::new(-1., 1.).normalize(),
                        Vec2::new(0.8, 0.6), Vec2::new(0.6, -0.8), Vec2::new(-0.28, 0.96),
                    ] {
                        for need in [0., 4., 4.01, 8., 12., 15.99, 16., 16.01, 25., 40., 60., 96.] {
                            assert_eq!(narrows(&grid, p, dir, need), full_rays(&grid, p, dir, need),
                                "cell size {size}, p {p:?}, dir {dir:?}, need {need}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn queue_uses_only_bounded_forward_progress_of_its_leader() {
        let mut gap = Gap { at: Vec2::ZERO, axis: Vec2::X, half: 10.,
            width: 20., flow: 1., seen: 0 };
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
        let gap = Gap { at: Vec2::new(1150., 1080.), axis: Vec2::X, half: 10.,
            width: 20., flow: 1., seen: 0 };
        for side in [-1., 1.] {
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
}
