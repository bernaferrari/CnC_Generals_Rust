//! Consumer policy for ground steering. No route search or host state.
//! Coordinates, extents and speeds use the host's world units and seconds.
use glam::Vec2;
use rts_traffic::fleet::{Fleet, Settings, Unit};

// Use the same approach distance for entering and leaving a passing arc.
const PASSING_DISTANCE: f32 = 10.;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Alignment {
    pub axis: usize,
    pub lateral_speed: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Command {
    pub velocity: [f32; 2],
    pub alignment: Option<Alignment>,
    pub gate: bool,
    pub park: bool,
}

#[derive(Default)]
pub(crate) struct Controller {
    pub(crate) samples: Vec<Unit>,
    pub(crate) posts: Vec<[f32; 2]>,
    fleet: Option<Fleet>,
    mixed: Option<Fleet>,
    obstacles: Vec<Unit>,
    column_orders: std::collections::BTreeMap<u32, [f32; 2]>,
    opening: Option<Aperture>,
    probe: Option<(u32, usize)>,
    commands: Vec<Command>,
    turning: std::collections::BTreeMap<u32, [f32; 2]>,
    embedded: Option<(usize, bool)>,
    convoy: Option<Fleet>,
    parked_traffic: Option<Fleet>,
}

impl Controller {
    pub fn plan(
        &mut self,
        tick: u32,
        agents: &[Unit],
        goals: &[[f32; 2]],
        origin: [f32; 2],
        cell: f32,
        solid: &dyn Fn(i32, i32) -> bool,
    ) -> &[Command] {
        assert_eq!(agents.len(), goals.len());
        if agents.len() > 256 {
            self.opening = None;
            self.probe = None;
            self.embedded = None;
            self.turning.clear();
            self.column_orders.clear();
            return self.plan_large(agents);
        }
        let mut moving = 0;
        let mut parked = 0;

        // Look for opposing direct orders, excluding intermediate route bends.
        let mut displacement = Vec2::ZERO;
        let mut travel = 0.;
        let mut direction = Vec2::ZERO;
        let mut opposed = false;
        for (a, g) in agents.iter().zip(goals) {
            if a.walker {
                continue;
            } else if a.speed > 0. {
                moving += 1;
                let d = Vec2::from_array(*g) - Vec2::from_array(a.position);
                let length = d.length();
                displacement += d;
                travel += length;
                if length <= PASSING_DISTANCE * a.half_length || !a.distance.is_finite() {
                    continue;
                }
                let f = d / length;
                if direction == Vec2::ZERO {
                    direction = f;
                }
                opposed |= direction.dot(f) < -0.85;
            } else {
                parked += 1;
            }
        }
        // Only a short local queue can own an isolated opening. Check
        // its geometry again on changes in demand and at regular intervals.
        let local = agents.len() <= 128;
        if !local || moving == 0 {
            self.opening = None;
            self.probe = None;
        } else if self
            .probe
            .is_none_or(|(frame, n)| n != moving || tick.wrapping_sub(frame) >= 15)
        {
            self.probe = Some((tick, moving));
            self.opening = locate(agents, goals, origin, cell, solid);
        }
        let gate = self.opening;
        // A small armored column can pass in a shallow arc. Bind each
        // decision to a specific actor and order, never to its array slot.
        let column = local && gate.is_none() && agents.iter().filter(|a| a.walker).count() <= 1;
        // Use a higher minimum request when many chassis start inside
        // obstacles. The host still resolves actual contacts and braking.
        if self
            .embedded
            .is_none_or(|(n, _)| n.abs_diff(agents.len()) > n / 4)
        {
            let blocked = agents
                .iter()
                .filter(|a| {
                    let p = (Vec2::from_array(a.position) - Vec2::from_array(origin)) / cell;
                    !a.walker && solid(p.x.floor() as i32, p.y.floor() as i32)
                })
                .count();
            self.embedded = Some((agents.len(), blocked * 8 > agents.len()));
        }
        let rough = self.embedded.is_some_and(|(_, b)| b);
        if !column || moving == 0 {
            self.turning.clear();
        } else if !rough && opposed && moving > 1 {
            self.turning.clear();
            self.turning.extend(
                agents
                    .iter()
                    .zip(goals)
                    .filter(|(a, _)| !a.walker && a.speed > 0.)
                    .map(|(a, g)| (a.id, *g)),
            );
        }

        let crossing = !self.turning.is_empty() && column;
        // Large parallel orders need room to fan out near their posts.
        // Record the cohort at departure, while its headings still agree.
        // Subsequent individual orders must never inherit an old heading.
        let redirected = !self.column_orders.is_empty()
            && agents.iter().zip(goals).any(|(a, g)| {
                a.speed > 0. && !a.walker && self.column_orders.get(&a.id) != Some(g)
            });
        if rough || crossing || gate.is_some() || moving == 0 || redirected {
            self.column_orders.clear();
        } else if column
            && moving > 64
            && displacement.length() > 0.99 * travel
            && self.column_orders.is_empty()
        {
            self.column_orders.extend(
                agents
                    .iter()
                    .zip(goals)
                    .filter(|(a, _)| !a.walker && a.speed > 0.)
                    .map(|(a, g)| (a.id, *g)),
            );
        }
        let heading = displacement.normalize_or_zero();
        let follows_column = |a: &Unit, goal: [f32; 2]| {
            !a.walker
                && !self.column_orders.is_empty()
                && heading != Vec2::ZERO
                && Vec2::from_array(a.position).distance_squared(Vec2::from_array(goal))
                    > (5. * a.half_length).powi(2)
        };
        let aligned = |a: &Unit| {
            let course = Vec2::from_array(a.direction)
                .lerp(heading, 0.75)
                .normalize_or_zero();
            let forward = Vec2::from_array(a.forward);
            // Turn into the formation before requesting the full change in
            // heading. Keep the course dominant even when facing backwards.
            let aim = if !self.column_orders.is_empty() && course.dot(forward) < 0.7 {
                course.lerp(forward, 0.45).normalize_or_zero()
            } else {
                course
            };
            (aim * a.speed).to_array()
        };
        // While the entire column is cruising no one uses individual advice.
        if !self.column_orders.is_empty()
            && agents
                .iter()
                .zip(goals)
                .all(|(a, g)| a.speed <= 0. || follows_column(a, *g))
        {
            self.commands.clear();
            self.commands.extend(agents.iter().map(|a| Command {
                velocity: if a.speed > 0. && a.direction != [0.; 2] {
                    aligned(a)
                } else {
                    [0.; 2]
                },
                ..Command::default()
            }));
            return &self.commands;
        }
        let queue = gate.map(|g| queue(g, agents, goals, cell));
        // Keep short homogeneous convoys in file while turning. The
        // ordinary escape timer can otherwise scatter a group from rest.
        let fleet = if column && !rough && !crossing && agents.len() <= 64 {
            self.convoy.get_or_insert_with(|| {
                Fleet::with_settings(Settings {
                    steering: 0.8,
                    walker_steering: 0.2,
                    escape_after: 30.,
                    headway: 0.15,
                    ..Settings::default()
                })
            })
        } else if local && gate.is_none() && !rough && !column && moving > 0 && parked > moving {
            // When most hulls cannot yield, start turning farther out.
            self.parked_traffic.get_or_insert_with(|| {
                Fleet::with_settings(Settings {
                    steering: 0.8,
                    walker_steering: 0.2,
                    horizon: 0.65,
                    ..Settings::default()
                })
            })
        } else {
            self.fleet.get_or_insert_with(|| {
                Fleet::with_settings(Settings {
                    steering: 0.8,
                    walker_steering: 0.2,
                    ..Settings::default()
                })
            })
        };
        // A disc can start embedded in terrain. Swept hulls validate
        // displacement after steering, including escape from such starts.
        let advice = fleet.plan(agents, 1. / 30., |_, _| false);
        self.commands.clear();
        let can_ram = local && agents.iter().any(|a| a.walker && a.layer == u8::MAX);
        let floor = if rough || can_ram { 0.6 } else { 0.15 };
        // Keep a parallel charge in rank while driving through legal crush
        // targets. A bystander elsewhere on the map cannot start a charge.
        let charge = can_ram
            && moving <= 64
            && !rough
            && !crossing
            && gate.is_none()
            && displacement.length() > 0.99 * travel;
        for (i, a) in agents.iter().enumerate() {
            let mut command = Command::default();
            if a.speed > 0. && a.direction != [0.; 2] {
                let goal = Vec2::from_array(goals[i]);
                let p = Vec2::from_array(a.position);
                let f = Vec2::from_array(a.direction);
                let charging = charge
                    && !a.walker
                    && a.distance.is_finite()
                    && goal.distance_squared(p) > (3. * a.half_length).powi(2)
                    && agents.iter().any(|b| {
                        b.walker
                            && b.layer == u8::MAX
                            && Vec2::from_array(b.position).distance_squared(p)
                                < (10. * a.half_length).powi(2)
                    });
                let mut v = if a.walker && gate.is_none() && local && !column && parked > moving {
                    f * a.speed
                } else if follows_column(a, goals[i]) || charging {
                    Vec2::from_array(aligned(a))
                } else {
                    Vec2::from_array(follow_at(a, advice[i].velocity, floor))
                };
                // Round intermediate bends as the ranks open. In a column,
                // keep the waypoint dominant. On rough ground only cut a
                // sharp detour when the line to the post is clear. Neither
                // case changes the route, the hull sweep or permission to park.
                let opening_ranks = !self.column_orders.is_empty();
                if (opening_ranks || rough)
                    && gate.is_none()
                    && !a.walker
                    && !a.distance.is_finite()
                {
                    let delta = goal - p;
                    let distance = delta.length();
                    let reach = if opening_ranks { 6. } else { 12. };
                    if distance > 2. * a.half_length && distance < reach * a.half_length {
                        let toward = delta.normalize_or_zero();
                        if opening_ranks {
                            v = f.lerp(toward, 0.4).normalize_or_zero() * a.speed;
                        } else if f.dot(toward) < 0.7
                            && clear_line(
                                (p - Vec2::from_array(origin)) / cell,
                                delta / cell,
                                solid,
                            )
                        {
                            v = f.lerp(toward, 0.75).normalize_or_zero() * a.speed;
                        }
                    }
                }
                if crossing
                    && self.turning.get(&a.id) == Some(&goals[i])
                    && a.distance > 2. * a.half_length
                {
                    // Release each driver independently. Continuing to curve
                    // into the parking ranks cuts across neighboring posts.
                    let delta = goal - p;
                    let distance = delta.length();
                    if a.half_length > 0. && distance > PASSING_DISTANCE * a.half_length {
                        let dir = delta.normalize_or_zero();
                        let bend = (distance / a.half_length / 15.).min(1.);
                        v = (dir + dir.perp() * bend).normalize_or_zero() * a.speed;
                    }
                }
                if let Some(g) = gate {
                    let x = g.axis;
                    let y = 1 - x;
                    let side = (goal[x] - g.c[x]).signum();
                    let along = (p[x] - g.c[x]) * side;
                    let offset = g.c[y] - p[y];
                    if let Some(vel) = queue.as_ref().and_then(|q| q[i]) {
                        command.gate = true;
                        v = Vec2::from_array(vel);
                        if along > -6. * cell
                            && along < g.depth + a.half_length + 0.5 * cell
                            && offset.abs() < cell
                            && a.forward[x] * side >= 0.75
                            && v[x] * side > 0.
                        {
                            // Remove residual cross-track error before the
                            // nose reaches the wall. The driver still turns
                            // and accelerates under normal traction limits.
                            let cap = 0.5 * a.speed;
                            command.alignment = Some(Alignment {
                                axis: x,
                                lateral_speed: (offset * 30.).clamp(-cap, cap),
                            });
                            v[x] = side * v.length();
                            v[y] = 0.;
                        }
                    } else if a.walker
                        && along > -12. * cell
                        && along < g.depth + a.half_width + cell
                        && offset.abs() < 8. * cell
                        && (goal[x] - g.c[x]).abs() > g.depth
                    {
                        let mut aim = Vec2::ZERO;
                        aim[x] = side * (-along - g.depth - 2. * cell).max(cell);
                        aim[y] = offset;
                        let speed = v.length().max(0.7 * a.speed);
                        v = aim.normalize_or_zero() * speed;
                    }
                }
                let radius = 0.35 * a.half_length;
                command.park = (gate.is_some() || rough)
                    && !a.walker
                    && a.distance < radius
                    && p.distance(goal) < radius
                    && (f.dot(Vec2::from_array(a.forward)) < 0.7 || (rough && a.stalled >= 12));
                command.velocity = v.to_array();
            }
            self.commands.push(command);
        }
        &self.commands
    }

    fn plan_large(&mut self, agents: &[Unit]) -> &[Command] {
        // The host supplies each pedestrian's route. Keep position, size and
        // current velocity visible to vehicles, but clear intent so the fleet
        // treats these walkers as obstacles and skips their steering searches.
        let active = |a: &Unit| a.speed > 0. && a.direction != [0.; 2];
        self.commands.clear();
        self.obstacles.clear();
        if !agents.iter().any(|a| !a.walker && active(a)) {
            // All active orders are on foot. No chassis needs a neighbor grid.
            self.commands.extend(agents.iter().map(|a| Command {
                velocity: if active(a) {
                    (Vec2::from_array(a.direction) * a.speed).to_array()
                } else {
                    [0.; 2]
                },
                ..Command::default()
            }));
            return &self.commands;
        }
        let input = if agents.iter().any(|a| a.walker && active(a)) {
            self.obstacles.extend(agents.iter().copied().map(|mut a| {
                if a.walker {
                    a.direction = [0.; 2];
                }
                a
            }));
            &self.obstacles[..]
        } else {
            agents
        };
        let fleet = self.mixed.get_or_insert_with(|| {
            Fleet::with_settings(Settings {
                steering: 0.8,
                headway: 0.15,
                ..Settings::default()
            })
        });
        let advice = fleet.plan(input, 1. / 30., |_, _| false);
        self.commands
            .extend(agents.iter().zip(advice).map(|(a, cmd)| {
                let velocity = if !active(a) {
                    [0.; 2]
                } else if a.walker {
                    (Vec2::from_array(a.direction) * a.speed).to_array()
                } else {
                    // Limit the initial braking of a rolling queue. Once
                    // stalled, a driver needs the full range of slow speeds.
                    let floor = if a.stalled < 3 { 0.45 } else { 0.15 };
                    follow_at(a, cmd.velocity, floor)
                };
                Command {
                    velocity,
                    ..Command::default()
                }
            }));
        &self.commands
    }
}

// Traverse the short center line in grid coordinates. Sampling at fixed
// intervals can skip a thin corner of a blocked tile. Bound the work even
// when the caller uses a much finer grid than the vehicle footprint.
fn clear_line(start: Vec2, delta: Vec2, solid: &dyn Fn(i32, i32) -> bool) -> bool {
    let mut tile = start.floor();
    let end = (start + delta).floor();
    let step = delta.signum();
    let edge = tile + step.max(Vec2::ZERO);
    let mut gap = (edge - start).abs();
    let span = delta.abs();
    for _ in 0..64 {
        if solid(tile.x as i32, tile.y as i32) {
            return false;
        }
        if tile == end {
            return true;
        }
        // Compare the times to the next grid lines without dividing by
        // zero on horizontal or vertical legs.
        let axis =
            usize::from(tile.x == end.x || (tile.y != end.y && gap.y * span.x < gap.x * span.y));
        tile[axis] += step[axis];
        gap[axis] += 1.;
    }
    false
}

#[derive(Clone, Copy, Debug)]
struct Aperture {
    c: Vec2,
    axis: usize,
    depth: f32,
    half: f32,
}
// Probe long routes only. Require an isolated straight divider and
// clear banks on both sides before taking over the local approach.
fn locate(
    agents: &[Unit],
    goals: &[[f32; 2]],
    origin: [f32; 2],
    cell: f32,
    solid: &dyn Fn(i32, i32) -> bool,
) -> Option<Aperture> {
    for (a, g) in agents
        .iter()
        .zip(goals)
        .filter(|(a, _)| !a.walker && a.speed > 0.)
        .take(6)
    {
        let d = Vec2::from_array(*g) - Vec2::from_array(a.position);
        let x = usize::from(d.y.abs() > d.x.abs());
        let y = 1 - x;
        if d[x].abs() < cell * 6. {
            continue;
        }
        let p = (Vec2::from_array(a.position) - Vec2::from_array(origin)) / cell;
        let wall = |i, j| if x == 0 { solid(i, j) } else { solid(j, i) };
        for step in 0..(d[x].abs() / cell).min(64.) as i32 {
            let i = p[x].floor() as i32 + step * d[x].signum() as i32;
            let j = (p[y] + (i as f32 + 0.5 - p[x]) * d[y] / d[x]).floor() as i32;
            if !(wall(i, j) || wall(i, j - 2) || wall(i, j + 2)) {
                continue;
            }
            for lo in j - 12..=j + 12 {
                if wall(i, lo) || !wall(i, lo - 1) || wall(i - 1, lo - 1) {
                    continue;
                }
                let width = (1..=4).find(|k| wall(i, lo + k)).unwrap_or(0);
                let depth = (1..=3).find(|k| !wall(i + k, lo - 1)).unwrap_or(0);
                if width < 2 || depth == 0 {
                    continue;
                }
                if !(i - 3..i + depth + 3).all(|r| {
                    (lo - 5..lo + width + 5).all(|s| {
                        wall(r, s)
                            == ((i..i + depth).contains(&r) && !(lo..lo + width).contains(&s))
                    })
                }) {
                    continue;
                }
                let mut c = Vec2::from_array(origin);
                c[x] += cell * (i as f32 + 0.5 * depth as f32);
                c[y] += cell * (lo as f32 + 0.5 * width as f32);
                return Some(Aperture {
                    c,
                    axis: x,
                    depth: 0.5 * depth as f32 * cell,
                    half: 0.5 * width as f32 * cell,
                });
            }
        }
    }
    None
}
// Rank by approach distance, including the offset from the opening.
// Wait on the shoulder until the last leading hull has cleared the lip.
fn queue(g: Aperture, agents: &[Unit], goals: &[[f32; 2]], cell: f32) -> Vec<Option<[f32; 2]>> {
    let x = g.axis;
    let y = 1 - x;
    let mut queue = vec![];
    let mut out = vec![None; agents.len()];
    let mut first = 0f32;
    for (i, a) in agents.iter().enumerate() {
        if a.speed == 0. || a.walker || a.half_width > g.half {
            continue;
        }
        let pos = Vec2::from_array(a.position) - g.c;
        let goal = Vec2::from_array(goals[i]) - g.c;
        let side = goal[x].signum();
        let along = pos[x] * side;
        if along < -64. * cell
            || pos[y].abs() > 20. * cell
            || along >= g.depth + a.half_length + cell
            || goal[x].abs() <= g.depth + a.half_length
        {
            continue;
        }
        let before = (-along - g.depth - 4. * cell).max(0.);
        let dist = -along + (before.hypot(pos[y]) - before) * 0.65;
        first = first.max(side);
        queue.push((i, side, along, pos[y], before, dist));
    }
    // With no foot traffic on the approach, a short queue can use the
    // nearer shoulder and take a shallower angle back into the opening.
    let short = queue.len() <= 2;
    let clear = short
        && !agents.iter().any(|a| {
            a.walker && Vec2::from_array(a.position).distance_squared(g.c) < (20. * cell).powi(2)
        });
    let hold = if short { 3.5 } else { 7. };
    if first == 0. {
        first = -1.;
    }
    queue.sort_by(|a, b| a.5.total_cmp(&b.5));
    let mut leader: Option<(f32, f32, f32)> = None;
    for (i, side, along, lateral, before, dist) in queue {
        let a = &agents[i];
        let mut v = Vec2::ZERO;
        if side != first {
            let target = g.half + a.half_length + cell;
            if lateral.abs() < target - 2. {
                v[y] = if lateral.abs() > cell || (clear && lateral != 0.) {
                    lateral.signum()
                } else {
                    -1.
                } * target
                    - lateral;
                v[x] = side * (-along - g.depth - cell * hold).max(0.);
                v = v.clamp_length_max(a.speed * 0.8);
            }
        } else {
            let mut speed = a.speed;
            if let Some((distance, extent, pace)) = leader {
                let gap: f32 = dist - distance - a.half_length - extent - 0.5 * cell;
                speed = speed.min((pace + gap * 1.5).max(0.));
            }
            let ahead = if clear {
                2. * a.half_length
            } else {
                1.5 * cell
            };
            v[x] = side * before.max(ahead);
            v[y] = -lateral;
            leader = Some((
                dist,
                a.half_length,
                (a.velocity[x] * side).max(0.).min(speed),
            ));
            v = v.normalize_or_zero() * speed;
        }
        out[i] = Some(v.to_array());
    }
    out
}

impl Alignment {
    pub(crate) fn apply(&self, mut velocity: [f32; 2], speed: f32) -> [f32; 2] {
        velocity[1 - self.axis] = self.lateral_speed.clamp(-0.5 * speed, 0.5 * speed);
        Vec2::from_array(velocity)
            .clamp_length_max(speed)
            .to_array()
    }
}

// The host already brakes and stops at the final post. Preserve the
// approach within one hull length. An explicit zero remains a full stop.
pub(crate) fn follow_at(a: &Unit, velocity: [f32; 2], floor: f32) -> [f32; 2] {
    if a.distance < 2. * a.half_length {
        return (Vec2::from_array(a.direction) * a.speed).to_array();
    }
    let raw = Vec2::from_array(velocity);
    (raw.normalize_or_zero() * raw.length().max(floor * a.speed)).to_array()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_uses_the_nearer_shoulder_unless_walkers_share_the_approach() {
        let gate = Aperture {
            axis: 0,
            c: Vec2::ZERO,
            depth: 10.,
            half: 15.,
        };
        let car = Unit {
            position: [-100., 0.],
            half_length: 15.,
            half_width: 10.,
            speed: 60.,
            ..Unit::default()
        };
        let mut units = [
            car,
            Unit {
                position: [100., 5.],
                ..car
            },
            Unit {
                walker: true,
                position: [800., 0.],
                ..car
            },
        ];
        let goals = [[100., 0.], [-100., 0.], [0.; 2]];
        let waiting = |units: &[Unit]| queue(gate, units, &goals, 10.)[1].unwrap();
        assert!(waiting(&units)[1] > 0.);
        units[2].position = [90., 5.];
        assert!(waiting(&units)[1] < 0.);
        units[1].position[1] = -5.;
        assert!(waiting(&units[..2])[1] < 0.);
    }

    #[test]
    fn passing_drivers_leave_the_arc_independently() {
        let first = Unit {
            id: 1,
            position: [0.; 2],
            direction: [1., 0.],
            forward: [1., 0.],
            half_length: 15.,
            half_width: 10.,
            speed: 60.,
            distance: 500.,
            ..Unit::default()
        };
        let mut units = [
            first,
            Unit {
                id: 2,
                position: [500., 200.],
                direction: [-1., 0.],
                forward: [-1., 0.],
                ..first
            },
        ];
        let goals = [[500., 0.], [0., 200.]];
        let mut controller = Controller::default();
        let out = controller.plan(1, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert!(out[0].velocity[1] > 0. && out[1].velocity[1] < 0.);
        units[0].position = [400., 0.];
        units[0].distance = 100.;
        let out = controller.plan(2, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert_eq!(out[0].velocity, [60., 0.]);
        assert!(out[1].velocity[1] < 0.);
    }

    #[test]
    fn align_on_both_axes_and_drop_commands_after_the_wall_opens() {
        for axis in 0..2 {
            let point = |x, y| if axis == 0 { [x, y] } else { [y, x] };
            let driver = Unit {
                id: 1,
                position: point(70., 103.),
                forward: point(1., 0.),
                direction: point(1., 0.),
                half_width: 10.,
                half_length: 15.,
                speed: 60.,
                distance: f32::INFINITY,
                ..Unit::default()
            };
            let walker = Unit {
                id: 2,
                position: point(70., 92.),
                walker: true,
                half_width: 2.,
                half_length: 2.,
                ..driver
            };
            let agents = [driver, walker];
            let goals = [point(225., 100.); 2];
            let mut controller = Controller::default();
            let wall = |i, j| {
                let (x, y) = if axis == 0 { (i, j) } else { (j, i) };
                (10..12).contains(&x) && !(9..11).contains(&y)
            };
            let plans = controller.plan(1, &agents, &goals, [0.; 2], 10., &wall);
            assert!(plans[0].gate);
            let align = plans[0].alignment.unwrap();
            assert_eq!(align.axis, axis);
            assert_eq!(align.lateral_speed, -30.);
            let v = align.apply(point(60., 0.), 60.);
            assert!(Vec2::from_array(v).length() <= 60.001 && v[1 - axis] < 0.);
            assert!(plans[1].velocity[1 - axis] > 0.);
            let plans = controller.plan(16, &agents, &goals, [0.; 2], 10., &|_, _| false);
            assert!(!plans[0].gate && plans[0].alignment.is_none());
        }
    }

    #[test]
    fn a_charge_needs_a_nearby_legal_target_on_a_direct_route() {
        let driver = Unit {
            id: 1,
            direction: [1., 0.],
            forward: [1., 0.],
            half_length: 15.,
            half_width: 10.,
            speed: 60.,
            distance: 500.,
            ..Unit::default()
        };
        let mut units = [
            driver,
            Unit {
                id: 2,
                position: [0., 200.],
                ..driver
            },
            Unit {
                id: 3,
                layer: u8::MAX,
                walker: true,
                position: [100., 0.],
                ..Unit::default()
            },
        ];
        let goals = [[500., 0.], [500., 300.], [100., 0.]];
        let mut controller = Controller::default();
        let mut lateral = |units: &[Unit]| {
            controller.plan(1, units, &goals, [0.; 2], 10., &|_, _| false)[0].velocity[1]
        };
        assert!(lateral(&units) > 0.);
        units[0].distance = f32::INFINITY;
        assert_eq!(lateral(&units), 0.);
        units[0] = driver;
        units[2].position[0] = 800.;
        assert_eq!(lateral(&units), 0.);
        units[2].position[0] = 100.;
        units[2].layer = driver.layer;
        assert_eq!(lateral(&units), 0.);
    }

    #[test]
    fn queued_vehicles_can_slow_to_a_crawl_after_a_stall() {
        let car = Unit {
            direction: [1., 0.],
            forward: [1., 0.],
            half_length: 10.,
            half_width: 6.,
            speed: 60.,
            distance: 200.,
            ..Unit::default()
        };
        let mut cars = [
            car,
            Unit {
                id: 1,
                position: [20., 0.],
                ..car
            },
        ];
        let mut controller = Controller::default();
        let rolling = controller.plan_large(&cars)[0].velocity[0];
        cars[0].stalled = 3;
        let crawling = controller.plan_large(&cars)[0].velocity[0];
        assert!(crawling > 0. && crawling < rolling && rolling < car.speed);
        cars[0].direction = [0.; 2];
        assert_eq!(controller.plan_large(&cars)[0].velocity, [0.; 2]);
    }

    #[test]
    fn rough_approach_rechecks_the_post_and_terrain_without_parking_at_a_bend() {
        let car = Unit {
            id: 1,
            position: [5., 5.],
            direction: [0., 1.],
            forward: [0., 1.],
            half_length: 15.,
            half_width: 10.,
            speed: 60.,
            distance: f32::INFINITY,
            ..Unit::default()
        };
        let parked = Unit {
            id: 2,
            position: [505., 505.],
            speed: 0.,
            ..car
        };
        let mut controller = Controller::default();
        let mut drive = |tick, car, x, blocked| {
            controller.plan(
                tick,
                &[car, parked],
                &[[x, 5.], parked.position],
                [0.; 2],
                10.,
                &|i, j| (i, j) == (50, 50) || (blocked && (i, j) == (5, 0)),
            )[0]
        };
        let turn = drive(1, car, 105., false);
        assert!(turn.velocity[0] > 50. && turn.velocity[1] > 0. && !turn.park);
        assert_eq!(drive(2, car, 105., true).velocity, [0., 60.]);
        assert!(drive(3, car, -95., false).velocity[0] < -50.);
        let near = drive(4, car, 7., false);
        assert_eq!(near.velocity, [0., 60.]);
        assert!(!near.park);
    }

    #[test]
    fn post_visibility_checks_short_corner_crossings_in_both_directions() {
        let a = Vec2::new(0.25, 0.25);
        let b = Vec2::new(3.25, 2.75);
        let wall = |x, y| (x, y) == (1, 0);
        assert!(!clear_line(a, b - a, &wall));
        assert!(!clear_line(b, a - b, &wall));
        assert!(clear_line(a, Vec2::Y * 5., &wall));
        assert!(!clear_line(a, Vec2::X, &wall));
        assert!(!clear_line(a, Vec2::X * 100., &|_, _| false));
    }

    #[test]
    fn turning_into_a_column_keeps_forward_motion_and_rounds_the_last_bend() {
        let mut units: Vec<_> = (0..72)
            .map(|id| Unit {
                id,
                position: [100., 50. * id as f32],
                direction: [1., 0.],
                forward: [0., 1.],
                half_length: 15.,
                half_width: 10.,
                speed: 60.,
                distance: 600.,
                ..Unit::default()
            })
            .collect();
        let goals: Vec<_> = units.iter().map(|u| [700., u.position[1]]).collect();
        let mut controller = Controller::default();
        let launch = controller.plan(1, &units, &goals, [0.; 2], 10., &|_, _| false);
        let v = Vec2::from_array(launch[0].velocity);
        assert!(v.x > v.y && v.y > 0. && (v.length() - 60.).abs() < 0.001);
        units[0].position = [640., 0.];
        units[0].direction = [0., 1.];
        units[0].distance = f32::INFINITY;
        let bend = controller.plan(2, &units, &goals, [0.; 2], 10., &|_, _| false);
        let [x, y] = bend[0].velocity;
        assert!(y > x && x > 0. && !bend[0].park);
    }

    #[test]
    fn shared_heading_tracks_order_identity_and_releases_final_approaches() {
        let mut units: Vec<_> = (0..72)
            .map(|id| Unit {
                id,
                position: [100., 50. * id as f32],
                direction: [1., 0.],
                forward: [1., 0.],
                half_length: 15.,
                half_width: 10.,
                speed: 60.,
                distance: 600.,
                ..Unit::default()
            })
            .collect();
        let mut goals: Vec<_> = units.iter().map(|u| [700., u.position[1]]).collect();
        units[0].direction = [0.8, 0.6];
        let mut controller = Controller::default();
        let out = controller.plan(1, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert!(out[0].velocity[1] > 0. && out[0].velocity[1] < 12.);
        units[0].position = [690., 0.];
        units[0].distance = 10.;
        let out = controller.plan(2, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert_eq!(out[0].velocity, [48., 36.]);
        goals[1] = [100., 700.];
        controller.plan(3, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert!(controller.column_orders.is_empty());
    }

    #[test]
    fn large_groups_keep_pedestrians_visible_and_follow_their_routes() {
        let mut units: Vec<_> = (0..300)
            .map(|id| Unit {
                id,
                position: [id as f32 * 10., 0.],
                direction: [0., 1.],
                forward: [0., 1.],
                velocity: [1., 9.],
                half_length: 3.,
                half_width: 3.,
                walker: true,
                speed: 30.,
                distance: 100.,
                ..Unit::default()
            })
            .collect();
        units[0].walker = false;
        units[1].speed = 0.;
        let mut controller = Controller::default();
        let commands = controller.plan(
            1,
            &units,
            &vec![[0., 100.]; units.len()],
            [0.; 2],
            10.,
            &|_, _| panic!("mass orders should not probe terrain"),
        );
        assert_eq!(commands[1].velocity, [0.; 2]);
        assert_eq!(commands[2].velocity, [0., 30.]);
        assert_eq!(controller.obstacles[2].velocity, units[2].velocity);
        assert_eq!(controller.obstacles[2].direction, [0.; 2]);
        assert_eq!(controller.obstacles[0].direction, units[0].direction);
        let goals = vec![[0., 100.]; units.len()];
        units[0].speed = 0.;
        let plans = controller.plan(2, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert_eq!(plans[0].velocity, [0.; 2]);
        assert_eq!(plans[2].velocity, [0., 30.]);
        assert!(controller.obstacles.is_empty());
        units.iter_mut().for_each(|u| u.walker = false);
        let plans = controller.plan(3, &units, &goals, [0.; 2], 10., &|_, _| false);
        assert_eq!(plans[2].velocity, [0., 30.]);
        assert!(controller.obstacles.is_empty());
    }
}
