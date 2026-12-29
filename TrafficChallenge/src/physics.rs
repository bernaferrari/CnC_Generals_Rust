//! Fixed-step planar motion. All proposals read the same previous pose. Contacts
//! are accumulated in stable index order, then applied together with wall sweeps.
use crate::{Agent, Command, DT, Grid, Kind};
use glam::Vec2;

const SLOP: f32 = 0.0001;
const RESIDUAL: f32 = 0.5;
const EMPTY: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Hull {
    axis: Vec2,
    half: Vec2,
    disc: bool,
    group: u16,
}

impl Hull {
    fn of(grid: &Grid, a: &Agent) -> Self {
        Self {
            axis: Vec2::from_angle(a.heading),
            half: grid.half(a.kind),
            disc: a.kind == Kind::Infantry,
            group: a.group,
        }
    }

    fn bounds(self) -> Vec2 {
        if self.disc {
            self.half
        } else {
            self.axis.abs() * self.half.x + self.axis.perp().abs() * self.half.y
        }
    }

    fn span(self, n: Vec2) -> f32 {
        self.axis.dot(n).abs() * self.half.x + self.axis.perp().dot(n).abs() * self.half.y
    }

    // Outward correction for a disc centered at d relative to this chassis.
    // Inside the box, take the nearest face, even at the exact center.
    fn push_disc(self, d: Vec2, radius: f32) -> Vec2 {
        let side = self.axis.perp();
        let local = Vec2::new(d.dot(self.axis), d.dot(side));
        let excess = local - local.clamp(-self.half, self.half);
        if excess != Vec2::ZERO {
            return radial_push(self.axis * excess.x + side * excess.y, radius);
        }
        let gap = self.half - local.abs();
        if gap.x < gap.y {
            self.axis * (radius + gap.x).copysign(local.x)
        } else {
            side * (radius + gap.y).copysign(local.y)
        }
    }

    // Minimum vector that separates the second hull from the first.
    fn separate(self, b: Self, d: Vec2) -> Vec2 {
        match (self.disc, b.disc) {
            (true, true) => radial_push(d, self.half.x + b.half.x),
            (false, true) => self.push_disc(d, b.half.x),
            (true, false) => -b.push_disc(-d, self.half.x),
            (false, false) => {
                let mut best = f32::INFINITY;
                let mut push = Vec2::ZERO;
                for axis in [self.axis, self.axis.perp(), b.axis, b.axis.perp()] {
                    let projection = d.dot(axis);
                    let depth = self.span(axis) + b.span(axis) - projection.abs();
                    if depth <= SLOP {
                        return Vec2::ZERO;
                    }
                    if depth < best {
                        best = depth;
                        push = axis * depth.copysign(projection);
                    }
                }
                push
            }
        }
    }

    // A translated box sweeps a convex polygon. Its separating axes are the
    // hull axes, tile axes and the normal to the displacement. The disc case
    // has rounded corners.
    fn sweeps_tile(self, from: Vec2, to: Vec2, half_cell: f32) -> bool {
        let step = to - from;
        let tile = Vec2::splat(half_cell);
        let misses = |axis: Vec2, span: f32| {
            let extent = span + tile.dot(axis.abs()) - SLOP * axis.length();
            let a = from.dot(axis);
            let b = to.dot(axis);
            a.min(b) >= extent || a.max(b) <= -extent
        };
        let bounds = self.bounds();
        if misses(Vec2::X, bounds.x) || misses(Vec2::Y, bounds.y) {
            return false;
        }
        let across = step.perp();
        if self.disc {
            let r = self.half.x;
            if step != Vec2::ZERO && misses(across, r * step.length()) {
                return false;
            }
            // A corner can also separate along a line from an endpoint.
            for end in [from, to] {
                let n = end - end.clamp(-tile, tile);
                if n != Vec2::ZERO && misses(n, r * n.length()) {
                    return false;
                }
            }
            return true;
        }
        !misses(self.axis, self.half.x)
            && !misses(self.axis.perp(), self.half.y)
            && (step == Vec2::ZERO || !misses(across, self.span(across)))
    }

    fn blocked(self, grid: &Grid, at: Vec2, step: Vec2) -> bool {
        let bounds = self.bounds() - Vec2::splat(SLOP);
        let end = at + step;
        let (x0, y0) = grid.tile(at.min(end) - bounds);
        let (x1, y1) = grid.tile(at.max(end) + bounds);
        for y in y0..=y1 {
            for x in x0..=x1 {
                if grid.solid_for(self.group, x, y) {
                    let center = grid.center(x, y);
                    // Project the world-space endpoints actually committed by the
                    // integrator. At map scale, rounding at + step can change a
                    // small crowd correction by a substantial fraction.
                    if self.sweeps_tile(at - center, end - center, 0.5 * grid.cell) {
                        return true;
                    }
                }
            }
        }
        false
    }

    // Try the full sweep first. At a wall slide along a free component.
    // Passive separation and active locomotion use the same terrain rule.
    fn travel(self, grid: &Grid, at: Vec2, step: Vec2) -> Vec2 {
        if step == Vec2::ZERO || !self.blocked(grid, at, step) {
            return step;
        }
        let x = Vec2::new(step.x, 0.);
        let y = Vec2::new(0., step.y);
        let components = if step.x.abs() > step.y.abs() {
            [x, y]
        } else {
            [y, x]
        };
        components
            .into_iter()
            .find(|v| *v != Vec2::ZERO && !self.blocked(grid, at, *v))
            .unwrap_or(Vec2::ZERO)
    }

    // Enclose the rotating corners by the midpoint box expanded by their
    // maximum arc length. Subdivide only near a wall, never in open terrain.
    fn can_turn(self, grid: &Grid, at: Vec2, yaw: f32, turn: f32, splits: u8) -> bool {
        let half_turn = turn * 0.5;
        let mid = yaw + half_turn;
        let envelope = Self {
            axis: Vec2::from_angle(mid),
            half: self.half + Vec2::splat(self.half.length() * half_turn.abs()),
            disc: false,
            group: self.group,
        };
        !envelope.blocked(grid, at, Vec2::ZERO)
            || (splits > 0
                && self.can_turn(grid, at, yaw, half_turn, splits - 1)
                && self.can_turn(grid, at, mid, half_turn, splits - 1))
    }
}

fn radial_push(d: Vec2, radius: f32) -> Vec2 {
    let d2 = d.length_squared();
    if d2 >= radius * radius {
        return Vec2::ZERO;
    }
    if d2 == 0. {
        return Vec2::X * radius;
    }
    d * (radius / d2.sqrt() - 1.)
}

fn separate_decks(grid: &Grid, a: &Agent, b: &Agent) -> bool {
    a.group != b.group
        && grid
            .objective
            .facility
            .is_some_and(|f| f.kind == crate::Service::Overpass)
}

pub fn overlap(grid: &Grid, a: &Agent, b: &Agent) -> f32 {
    if !a.active() || !b.active() || separate_decks(grid, a, b) {
        return 0.;
    }
    Hull::of(grid, a)
        .separate(Hull::of(grid, b), b.pos - a.pos)
        .length()
}

pub fn hits_wall(grid: &Grid, a: &Agent) -> bool {
    a.active() && Hull::of(grid, a).blocked(grid, a.pos, Vec2::ZERO)
}

/// Retain the occupied part of a casualty's final footprint. Rasterize against
/// the collision model itself, including rotated corners and the contact slop.
pub(crate) fn wreck_cells(grid: &Grid, a: &Agent) -> Vec<usize> {
    let hull = Hull::of(grid, a);
    let (x0, y0) = grid.tile(a.pos - hull.bounds());
    let (x1, y1) = grid.tile(a.pos + hull.bounds());
    let mut cells = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            let d = a.pos - grid.center(x, y);
            if !grid.solid(x, y) && hull.sweeps_tile(d, d, grid.cell * 0.5) {
                cells.push(y as usize * grid.width + x as usize);
            }
        }
    }
    cells
}

fn drive(grid: &Grid, a: &mut Agent, cmd: Command) -> Hull {
    let mut hull = Hull::of(grid, a);
    let limits = grid.limits(a.kind, a.pos);
    let reverse = cmd.reverse && a.kind.tracked();
    let max_speed = if reverse {
        limits.speed * 0.6
    } else {
        limits.speed
    };
    let wish = if cmd.velocity.is_finite() {
        cmd.velocity.clamp_length_max(max_speed)
    } else {
        Vec2::ZERO
    };
    if wish != Vec2::ZERO {
        let limit = limits.turn_rate * DT;
        let facing = if reverse { -wish } else { wish };
        let turn = hull
            .axis
            .perp_dot(facing)
            .atan2(hull.axis.dot(facing))
            .clamp(-limit, limit);
        if turn.abs() > 1e-6 && (hull.disc || hull.can_turn(grid, a.pos, a.heading, turn, 3)) {
            let yaw = a.heading + turn;
            let heading = (yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let rotated = Hull {
                axis: Vec2::from_angle(heading),
                ..hull
            };
            // The arc envelope covers the mathematical endpoint. Angle wrapping
            // rounds again, so also check the exact pose we are about to commit.
            if hull.disc || !rotated.blocked(grid, a.pos, Vec2::ZERO) {
                a.heading = heading;
                hull = rotated;
            }
        }
    }
    let dv = limits.acceleration * DT;
    let velocity = if hull.disc {
        a.velocity + (wish - a.velocity).clamp_length_max(dv)
    } else {
        // Signed speed preserves braking distance across changes of gear.
        let speed = a.velocity.dot(hull.axis);
        let along = wish.dot(hull.axis);
        let target = if reverse {
            along.min(0.)
        } else {
            along.max(0.)
        };
        hull.axis * (speed + (target - speed).clamp(-dv, dv))
    };
    let step = hull.travel(grid, a.pos, velocity * DT);
    a.pos += step;
    a.velocity = step / DT;
    hull
}

/// A walker caught on a moving bumper steps toward its closer shoulder.
/// Just using the face normal would carry the walker in front indefinitely.
fn sidestep(push: Vec2, offset: Vec2, stride: Vec2) -> Vec2 {
    if push.dot(stride) <= 0. {
        return push;
    }
    let length = stride.length();
    let forward = stride / length;
    let side = forward.perp();
    let extra = (push.dot(forward) - push.dot(side).abs()).clamp(0., length);
    push + side * extra.copysign(offset.dot(side))
}

/// Scratch shared by every step of a run. One center per body, so each pair
/// is visited once without a pair set or a per-agent spatial allocation.
#[derive(Default)]
pub struct Physics {
    heads: Vec<usize>,
    next: Vec<usize>,
    hulls: Vec<Hull>,
    diameter: f32,
    corrections: Vec<Vec2>,
    correction_distance: f64,
    pushes: Vec<f32>,
}

impl Physics {
    /// Actual displacement from contact resolution, including contacts
    /// separated successfully before the residual overlap measurement.
    pub fn correction_distance(&self) -> f64 {
        self.correction_distance
    }

    pub fn pushes(&self) -> &[f32] {
        &self.pushes
    }

    pub fn step(&mut self, grid: &Grid, agents: &mut [Agent], commands: &[Command]) -> usize {
        self.step_with_barriers(grid, None, agents, commands)
    }

    pub(crate) fn step_with_barriers(
        &mut self,
        grid: &Grid,
        barriers: Option<&Grid>,
        agents: &mut [Agent],
        commands: &[Command],
    ) -> usize {
        assert_eq!(agents.len(), commands.len());
        let terrain = |a: &Agent| {
            barriers
                .filter(|closed| !hits_wall(closed, a))
                .unwrap_or(grid)
        };
        self.correction_distance = 0.;
        self.pushes.resize(agents.len(), 0.);
        self.pushes.fill(0.);
        self.hulls.clear();
        self.diameter = 2. * grid.half(Kind::Infantry).x;
        for (a, &cmd) in agents.iter_mut().zip(commands) {
            if !a.active() {
                self.hulls.push(Hull::of(grid, a));
                continue;
            }
            let hull = drive(terrain(a), a, cmd);
            if !hull.disc {
                self.diameter = self.diameter.max(2. * hull.half.length());
            }
            self.hulls.push(hull);
        }
        self.next.resize(agents.len(), EMPTY);
        self.corrections.resize(agents.len(), Vec2::ZERO);
        for _ in 0..2 {
            self.corrections.fill(Vec2::ZERO);
            if self.pairs(grid, agents, true) == 0 {
                return 0;
            }
            for (id, ((a, hull), &push)) in agents
                .iter_mut()
                .zip(&self.hulls)
                .zip(&self.corrections)
                .enumerate()
            {
                if push != Vec2::ZERO {
                    let step = hull.travel(terrain(a), a.pos, push.clamp_length_max(2.));
                    self.correction_distance += f64::from(step.length());
                    self.pushes[id] += step.length();
                    a.pos += step;
                }
            }
        }
        self.pairs(grid, agents, false)
    }

    fn pairs(&mut self, grid: &Grid, agents: &[Agent], resolve: bool) -> usize {
        // Smaller bins keep all-pedestrian crowds close to linear even at
        // 100,000 actors. A diagonal bounds every orientation of a chassis.
        let diameter = self.diameter;
        let width = ((grid.width as f32 * grid.cell) / diameter).ceil() as usize + 2;
        let height = ((grid.height as f32 * grid.cell) / diameter).ceil() as usize + 2;
        self.heads.resize(width * height, EMPTY);
        self.heads.fill(EMPTY);
        let mut count = 0;
        for (i, a) in agents.iter().enumerate() {
            if !a.active() {
                continue;
            }
            let x = ((a.pos.x / diameter) as usize).min(width - 3) + 1;
            let y = ((a.pos.y / diameter) as usize).min(height - 3) + 1;
            let here = y * width + x;
            let hull = self.hulls[i];
            for row in [here - width, here, here + width] {
                for cell in row - 1..=row + 1 {
                    let mut link = self.heads[cell];
                    while link != EMPTY {
                        let j = link;
                        link = self.next[j];
                        let b = &agents[j];
                        let d = b.pos - a.pos;
                        if d.length_squared() >= diameter * diameter {
                            continue;
                        }
                        if separate_decks(grid, a, b) {
                            continue;
                        }
                        let other = self.hulls[j];
                        let push = hull.separate(other, d);
                        if !resolve {
                            count += usize::from(push.length_squared() > RESIDUAL * RESIDUAL);
                            continue;
                        }
                        if push != Vec2::ZERO {
                            count += 1;
                            let (left, right) = response(a, b, push);
                            self.corrections[i] += left;
                            self.corrections[j] += right;
                        }
                    }
                }
            }
            self.next[i] = self.heads[here];
            self.heads[here] = i;
        }
        count
    }
}

fn response(a: &Agent, b: &Agent, push: Vec2) -> (Vec2, Vec2) {
    match (a.kind == Kind::Infantry, b.kind == Kind::Infantry) {
        (true, false) => (sidestep(-push, a.pos - b.pos, b.velocity * DT), Vec2::ZERO),
        (false, true) => (Vec2::ZERO, sidestep(push, b.pos - a.pos, a.velocity * DT)),
        _ if a.goal.is_none() && b.goal.is_some() => (Vec2::ZERO, push),
        _ if b.goal.is_none() && a.goal.is_some() => (-push, Vec2::ZERO),
        _ => (-0.5 * push, 0.5 * push),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(kind: Kind, x: f32, y: f32) -> Agent {
        Agent {
            kind,
            group: 0,
            pos: Vec2::new(x, y),
            heading: 0.,
            velocity: Vec2::ZERO,
            goal: None,
        }
    }

    #[cfg(feature = "demo")]
    #[test]
    fn tank_classes_share_track_rules_but_have_distinct_driving_limits() {
        let mut grid = Grid::new(100, 100, 10.);
        let mut previous = None;
        for kind in [Kind::LightTank, Kind::Tank, Kind::HeavyTank] {
            let start = agent(kind, 500., 500.);
            let mut tank = start;
            let straight = Command {
                velocity: Vec2::X * 100.,
                reverse: false,
            };
            drive(&grid, &mut tank, straight);
            let first = tank.velocity.x;
            for _ in 1..2 * crate::HZ {
                drive(&grid, &mut tank, straight);
            }
            let top = tank.velocity.x;
            assert!((top - grid.speed(kind)).abs() < 1e-4);
            tank = start;
            drive(
                &grid,
                &mut tank,
                Command {
                    velocity: Vec2::Y * 100.,
                    reverse: false,
                },
            );
            let turn = tank.heading;
            assert!(first > 0. && turn > 0.);
            if let Some((accel, speed, yaw)) = previous {
                assert!(first < accel && top < speed && turn < yaw);
            }
            previous = Some((first, top, turn));

            tank = start;
            for _ in 0..crate::HZ {
                drive(
                    &grid,
                    &mut tank,
                    Command {
                        velocity: -straight.velocity,
                        reverse: true,
                    },
                );
            }
            assert_eq!(tank.heading, 0.);
            assert!((tank.velocity.x + 0.6 * top).abs() < 1e-4);
            let cell = 50 * grid.width + 50;
            grid.ground[cell] = crate::Ground::Mud;
            assert_eq!(grid.limits(kind, start.pos).speed, 0.68 * top);
            grid.ground[cell] = crate::Ground::Firm;
        }
    }

    #[cfg(feature = "demo")]
    #[test]
    fn mixed_armor_posts_fit_and_the_shortcut_excludes_heavies() {
        let scene = crate::scenarios::mixed_armor();
        let grid = &scene.grid;
        let mut actors = scene.agents;
        for goals in [false, true] {
            for (i, a) in actors.iter_mut().enumerate() {
                if goals {
                    a.pos = a.goal.unwrap();
                }
                assert!(!hits_wall(grid, a), "unit {i} in wall");
            }
            for (i, a) in actors.iter().enumerate() {
                for b in &actors[..i] {
                    assert_eq!(overlap(grid, a, b), 0.);
                }
            }
        }

        let crosses = |kind, y| {
            let mut tank = agent(kind, 350., y);
            for _ in 0..7 * crate::HZ {
                drive(
                    grid,
                    &mut tank,
                    Command {
                        velocity: Vec2::X * 100.,
                        reverse: false,
                    },
                );
                assert!(!hits_wall(grid, &tank));
            }
            tank.pos.x - grid.half(kind).x > 470.
        };
        assert!(crosses(Kind::LightTank, 150.));
        assert!(!crosses(Kind::HeavyTank, 150.));
        assert!(crosses(Kind::HeavyTank, 345.));
    }

    #[test]
    fn a_track_cannot_cut_a_corner_or_turn_through_a_wall() {
        let mut grid = Grid::new(20, 20, 10.);
        grid.block(8, 8);
        let mut tank = agent(Kind::Tank, 70., 70.);
        assert!(!hits_wall(&grid, &tank));
        let hull = Hull::of(&grid, &tank);
        assert!(hull.blocked(&grid, tank.pos, Vec2::new(45., 30.)));
        assert!(!hull.can_turn(&grid, tank.pos, 0., std::f32::consts::PI, 3));
        tank.heading = std::f32::consts::FRAC_PI_4;
        assert!(hits_wall(&grid, &tank));
        tank.pos = Vec2::splat(12.);
        assert!(hits_wall(&grid, &tank));
    }

    #[test]
    fn submillimeter_correction_checks_the_actual_representable_endpoint() {
        let mut grid = Grid::new(144, 156, 10.);
        grid.block(68, 29);
        let mut tank = agent(Kind::Tank, 661.1694, 292.3311);
        tank.heading = -0.495687;
        let push = Vec2::new(9.230632e-5, 0.027559126);
        let hull = Hull::of(&grid, &tank);
        assert!(!hits_wall(&grid, &tank));
        let rounded = tank.pos + push;
        assert!(rounded.x - tank.pos.x > push.x);
        assert!(hull.blocked(&grid, rounded, Vec2::ZERO));
        let accepted = hull.travel(&grid, tank.pos, push);
        assert_eq!(accepted, Vec2::new(0., push.y));
        tank.pos += accepted;
        assert!(!hits_wall(&grid, &tank));
    }

    #[test]
    fn a_tiny_turn_cannot_round_the_back_corner_into_a_wall() {
        let mut grid = Grid::new(144, 156, 10.);
        for x in 68..76 {
            grid.block(x, 107);
        }
        let mut tank = agent(Kind::Tank, 744.85126, 1059.7383);
        tank.heading = 3.1251452;
        tank.velocity = Vec2::new(-47.993507, 0.);
        assert!(!hits_wall(&grid, &tank));
        drive(
            &grid,
            &mut tank,
            Command {
                reverse: false,
                velocity: Vec2::new(-47.993507, 0.78951806),
            },
        );
        assert!(!hits_wall(&grid, &tank));
    }

    #[test]
    fn a_rounded_walker_clears_the_tile_corner_but_cannot_tunnel() {
        let mut grid = Grid::new(15, 15, 10.);
        grid.block(7, 7);
        let walker = agent(Kind::Infantry, 68., 68.);
        let hull = Hull::of(&grid, &walker);
        assert!(!hits_wall(&grid, &walker));
        assert!(hull.blocked(&grid, walker.pos, Vec2::ONE));
        assert!(hull.blocked(&grid, Vec2::new(50., 75.), 50. * Vec2::X));
        assert!(!hull.blocked(&grid, Vec2::new(50., 67.5), 50. * Vec2::X));
        assert!(!hull.blocked(&grid, Vec2::new(65., 71.), Vec2::new(6., -6.)));
    }

    #[test]
    fn swept_contacts_include_interior_hits_with_both_endpoints_clear() {
        let mut grid = Grid::new(200, 200, 1.);
        grid.block(100, 100);
        for kind in [Kind::Infantry, Kind::Car, Kind::Tank] {
            for i in 0..128 {
                let yaw = i as f32 * 0.17;
                let a = agent(kind, 50., 76. + (i % 49) as f32);
                let hull = Hull::of(&grid, &Agent { heading: yaw, ..a });
                let step = Vec2::new(100., (i % 11) as f32 - 5.);
                assert!(!hull.blocked(&grid, a.pos, Vec2::ZERO));
                assert!(!hull.blocked(&grid, a.pos + step, Vec2::ZERO));
                let sampled = (0..=100)
                    .any(|t| hull.blocked(&grid, a.pos + step * (t as f32 / 100.), Vec2::ZERO));
                if sampled {
                    assert!(hull.blocked(&grid, a.pos, step));
                }
            }
        }
    }

    #[test]
    fn vehicle_commands_respect_acceleration_heading_and_braking() {
        let grid = Grid::new(100, 100, 10.);
        let mut physics = Physics::default();
        let mut agents = [agent(Kind::Tank, 500., 500.)];
        let turn = Command {
            reverse: false,
            velocity: Vec2::Y * 400.,
        };
        physics.step(&grid, &mut agents, &[turn]);
        assert!((agents[0].heading - Kind::Tank.turn_rate() * DT).abs() < 1e-5);
        assert!(agents[0].velocity.length() <= Kind::Tank.accel() * DT + 1e-5);
        for _ in 0..44 {
            physics.step(&grid, &mut agents, &[turn]);
        }
        assert!((agents[0].velocity.y - Kind::Tank.speed()).abs() < 1e-4);
        for _ in 0..30 {
            physics.step(&grid, &mut agents, &[Command::default()]);
        }
        assert_eq!(agents[0].velocity, Vec2::ZERO);
    }

    #[test]
    fn a_moving_bumper_guides_a_walker_to_the_nearer_shoulder() {
        let grid = Grid::new(40, 20, 10.);
        for side in [-1., 1.] {
            let mut pair = [
                agent(Kind::Car, 100., 100.),
                agent(Kind::Infantry, 120., 100. + side),
            ];
            pair[0].goal = Some(Vec2::new(300., 100.));
            let cmd = [
                Command {
                    reverse: false,
                    velocity: Vec2::X * 60.,
                },
                Command::default(),
            ];
            let mut physics = Physics::default();
            for _ in 0..45 {
                physics.step(&grid, &mut pair, &cmd);
            }
            assert!(pair[0].pos.x > pair[1].pos.x + 20.);
            assert!((pair[1].pos.y - 100.) * side > 8.);
            assert!(pair[1].pos.x < 140.);
            assert_eq!(overlap(&grid, &pair[0], &pair[1]), 0.);
        }
    }

    #[test]
    fn residual_count_matches_all_pairs_including_coincident_centers() {
        let grid = Grid::new(36, 30, 10.);
        let mut agents: Vec<_> = (0..80)
            .map(|i| {
                let kind = [Kind::Infantry, Kind::Car, Kind::Tank][i % 3];
                let mut a = agent(
                    kind,
                    70. + (i % 10) as f32 * 16.,
                    80. + (i / 10) as f32 * 14.,
                );
                a.heading = i as f32 * 1.7;
                a
            })
            .collect();
        agents[0] = agents[1];
        let mut physics = Physics::default();
        let cmds = vec![Command::default(); agents.len()];
        let count = physics.step(&grid, &mut agents, &cmds);
        let mut expected = 0;
        for (i, a) in agents.iter().enumerate() {
            assert!(!hits_wall(&grid, a));
            for b in &agents[..i] {
                expected += usize::from(overlap(&grid, a, b) > RESIDUAL);
            }
        }
        assert!(count > 0);
        assert_eq!(count, expected);
    }
}
