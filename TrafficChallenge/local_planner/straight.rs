//! Fast path for small formations on unobstructed straight roads.
//! Reserve the conflict area once per order. Keep every row at a common
//! approach speed so a rear vehicle cannot overtake a braking leader.
use glam::Vec2;
use traffic_challenge::{Agent, Command, DT, Grid, Kind};

struct Lane {
    start: Vec2,
    goal: Vec2,
    kind: Kind,
    group: u16,
    axis: usize,
    forward: Vec2,
    speed: f32,
    acceleration: f32,
    cap: f32,
    entry: f32,
    exit: f32,
    half: Vec2,
}
pub struct March {
    lanes: Vec<Lane>,
}
impl March {
    pub fn new(grid: &Grid, actors: &[Agent]) -> Option<Self> {
        if actors.is_empty() || actors.len() > 128 || grid.objective != Default::default() {
            return None;
        }
        let mut kinds = [None; 2];
        let mut lanes = Vec::with_capacity(actors.len());
        for a in actors {
            let goal = a.goal?;
            let d = goal - a.pos;
            let x = usize::from(d.y.abs() > d.x.abs());
            if !a.active()
                || d[1 - x].abs() > 0.01
                || d[x].abs() < grid.cell
                || a.velocity.length_squared() > 0.01
            {
                return None;
            }
            if kinds[x].is_some_and(|k| k != a.kind) {
                return None;
            }
            kinds[x] = Some(a.kind);
            let f = d.normalize();
            if f.dot(Vec2::from_angle(a.heading)) < 0.9999 {
                return None;
            }
            let h = grid.half(a.kind);
            let pad = if x == 0 { h } else { Vec2::new(h.y, h.x) };
            let (x0, y0) = grid.tile(a.pos.min(goal) - pad);
            let (x1, y1) = grid.tile(a.pos.max(goal) + pad);
            if (y0..=y1).any(|y| {
                (x0..=x1).any(|x| {
                    grid.solid(x, y)
                        || grid.ground[y as usize * grid.width + x as usize]
                            != traffic_challenge::Ground::Firm
                })
            }) {
                return None;
            }
            let speed = grid.speed(a.kind);
            lanes.push(Lane {
                start: a.pos,
                goal,
                kind: a.kind,
                group: a.group,
                axis: x,
                forward: f,
                speed,
                acceleration: grid.accel(a.kind),
                cap: speed,
                entry: f32::INFINITY,
                exit: 0.,
                half: pad,
            });
        }
        let mut caps = [f32::INFINITY; 2];
        let mut bounds = vec![(f32::INFINITY, 0f32); lanes.len()];
        for (i, a) in lanes.iter().enumerate() {
            for (j, b) in lanes.iter().enumerate() {
                if i == j {
                    continue;
                }
                let x = a.axis;
                let y = 1 - x;
                let pad = a.half + b.half + Vec2::splat(grid.vehicle_gap() + 1.);
                let near = (b.start - a.start).dot(a.forward) - pad[x];
                if a.axis == b.axis {
                    if (a.start[y] - b.start[y]).abs() < pad[y]
                        && ((b.start[x] - a.start[x]).abs() < pad[x]
                            || a.forward != b.forward
                            || a.kind != b.kind
                            || ((a.goal - a.start) - (b.goal - b.start)).length_squared() > 0.01)
                    {
                        return None;
                    }
                    continue;
                }
                // A crossing stream may enter only after the quicker axis has
                // cleared its farthest conflict. Include acceleration from rest.
                if a.speed > b.speed || (a.speed == b.speed && x == 0) {
                    continue;
                }
                let far = (a.start - b.start).dot(b.forward) + pad[y];
                if near <= 0.
                    || far <= 0.
                    || (b.goal - b.start).length() <= far
                    || (a.goal - a.start).length() <= near
                {
                    return None;
                }
                if far < b.speed * b.speed / (2. * b.acceleration)
                    || (b.goal - b.start).length() - far < b.speed * b.speed / (2. * b.acceleration)
                {
                    return None;
                }
                let clear = far / b.speed + 0.5 * b.speed / b.acceleration + 2. * DT;
                caps[x] = caps[x].min(near / clear);
                bounds[i].0 = bounds[i].0.min(near);
                bounds[j].1 = bounds[j].1.max(far);
            }
        }
        for (a, (near, far)) in lanes.iter_mut().zip(bounds) {
            a.cap = a.cap.min(caps[a.axis]);
            a.entry = near;
            a.exit = far;
        }
        Some(Self { lanes })
    }
    pub fn plan(&self, actors: &[Agent], out: &mut [Command]) -> bool {
        if actors.len() != self.lanes.len() {
            return false;
        }
        // Release on measured clearance. If a leader has slowed down,
        // the other stream still has room to brake at the stop line.
        let occupied = actors
            .iter()
            .zip(&self.lanes)
            .any(|(a, l)| l.exit > 0. && (a.pos - l.start).dot(l.forward) < l.exit);
        for ((a, l), cmd) in actors.iter().zip(&self.lanes).zip(out) {
            if !a.active()
                || a.goal != Some(l.goal)
                || a.kind != l.kind
                || a.group != l.group
                || (a.pos[1 - l.axis] - l.start[1 - l.axis]).abs() > 1.
            {
                return false;
            }
            let left = (l.goal - a.pos).dot(l.forward);
            let cap = if occupied && l.entry.is_finite() {
                let room = (l.entry - (a.pos - l.start).dot(l.forward) - l.cap * DT).max(0.);
                l.cap.min((2. * l.acceleration * room).sqrt())
            } else {
                l.speed
            };
            let speed = (2. * l.acceleration * (left - 0.75 * a.tolerance()).max(0.))
                .sqrt()
                .min(cap);
            *cmd = Command {
                velocity: l.forward * speed,
                reverse: false,
            };
        }
        true
    }
}
