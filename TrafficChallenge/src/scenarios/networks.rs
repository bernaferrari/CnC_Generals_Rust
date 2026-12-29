//! Workloads that depend on a whole road network or competing traffic flows.
use super::{generated::Layout, *};

impl Layout {
    /// Both ends of *every* assignment have dedicated bays. A fast arrival
    /// can therefore turn around while other units are still on the first leg.
    pub(super) fn dispatch(&mut self, name: &'static str, seconds: u32) -> Scene {
        let mut s = course(name, 96, 80, seconds);
        s.rules.shuttle = true;
        for col in [25, 44, 63] {
            let row = 4 + self.pick(7);
            for first in [row, row + 22, row + 44] {
                for x in col..col + 7 {
                    for y in first..first + 13 {
                        s.grid.block(x, y);
                    }
                }
            }
        }
        for i in 0..4 {
            let from = if i % 2 == 0 { 125. } else { 835. };
            let to = 960. - from;
            let y = 115. + 190. * i as f32;
            deploy(
                &mut s,
                Kind::Car,
                12,
                4,
                34.,
                vec2(from, y),
                Some(vec2(to, 115. + 190. * ((i + 2) % 4) as f32)),
            );
        }
        s
    }

    /// Block sizes and lane widths differ on each axis. Units must travel
    /// between distant streets, not just enter a single central intersection.
    pub(super) fn manhattan(&mut self) -> Scene {
        let mut s = course("manhattan", 144, 144, 54);
        let blocks = |layout: &mut Layout| {
            [24, 44, 64, 84, 104].map(|x| {
                let extra = layout.pick(5);
                x..x + 10 + extra
            })
        };
        let columns = blocks(self);
        let rows = blocks(self);
        for col in columns {
            for row in &rows {
                for x in col.clone() {
                    for y in row.clone() {
                        s.grid.block(x, y);
                    }
                }
            }
        }
        // A continuous ring road used to let every convoy skip the city.
        // Extend the middle blocks out to the edge on all four approaches.
        for i in 0..144 {
            if !(24..118).contains(&i) {
                for j in 64..74 {
                    s.grid.block(i, j);
                    s.grid.block(j, i);
                }
            }
        }
        let center = Vec2::splat(720.);
        let mut junctions = [410., 610., 810., 1010.];
        junctions.rotate_left(self.pick(4));
        for (axis, street) in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y]
            .into_iter()
            .zip(junctions)
        {
            let offset = axis * 590. + axis.perp() * (240. + self.pick(14) as f32 * 10.);
            let first = s.agents.len();
            deploy(
                &mut s,
                Kind::Car,
                16,
                4,
                34.,
                center - offset,
                Some(center + offset),
            );
            for (actor, x) in s.agents[first..].iter_mut().step_by(4).zip(junctions) {
                let post = vec2(x, street);
                actor.goal = Some(post);
                actor.heading = (post - actor.pos).to_angle();
            }
        }
        s
    }

    /// Four tight queues already occupy the junction. A simple policy of
    /// waiting behind any obstruction leaves all four first cars pinned.
    pub(super) fn gridlock(&mut self) -> Scene {
        let mut s = course("gridlock", 90, 90, 32);
        let center = Vec2::splat(450.);
        let gap = 27. + self.pick(4) as f32;
        let road = 6 + self.pick(4);
        for x in 0usize..90 {
            for y in 0usize..90 {
                if x.abs_diff(45) > road && y.abs_diff(45) > road {
                    s.grid.block(x, y);
                }
            }
        }
        for axis in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
            let start = center - axis * (23. + 2.5 * gap);
            let columns = if axis.x == 0. { 1 } else { 6 };
            deploy(
                &mut s,
                Kind::Car,
                6,
                columns,
                gap,
                start,
                Some(center + axis * 290.),
            );
        }
        s
    }

    pub(super) fn parking(&mut self) -> Scene {
        let mut s = course("parking", 120, 80, 43);
        // Twelve perpendicular bays on each side of an aisle. The posts are
        // deep inside the bays, so stopping at the entrance earns no arrival.
        let pitch = 5 + self.pick(2);
        let first = 35 + self.pick(5);
        for (side, sign) in [(18, -1.), (48, 1.)] {
            let rows = side..side + 14;
            for i in 0..=12 {
                let x = first + i * pitch;
                for y in rows.clone() {
                    s.grid.block(x, y);
                }
            }
            let back = if sign < 0. { rows.start } else { rows.end - 1 };
            for x in first..=first + 12 * pitch {
                s.grid.block(x, back);
            }
            let start = vec2(160., 400. + sign * 105.);
            for i in 0..12 {
                let x = (first + i * pitch) as f32 + (pitch + 1) as f32 * 0.5;
                let pos = start + vec2((i / 4) as f32 - 1., (i % 4) as f32 - 1.5) * 36.;
                let post = vec2(x * s.grid.cell, 400. + sign * 152.);
                s.agents.push(Agent {
                    kind: Kind::Car,
                    group: u16::from(sign > 0.),
                    pos,
                    heading: (post - pos).to_angle(),
                    velocity: Vec2::ZERO,
                    goal: Some(post),
                });
            }
        }
        s
    }

    pub(super) fn rush(&mut self) -> Scene {
        let mut s = course("rush", 126, 112, 54);
        let center = 48 + self.pick(8);
        let passage = center..center + 7 + self.pick(5);
        divider(&mut s.grid, 51..75, |y| passage.contains(&y));
        for (i, y) in [200., 560., 920.].into_iter().enumerate() {
            let x = if i == 1 { 1060. } else { 200. };
            if i > 0 {
                s.rules
                    .releases
                    .push((i as u16, (4 * i as u32 + self.pick(3) as u32) * HZ));
            }
            deploy(
                &mut s,
                Kind::Car,
                60,
                6,
                34.,
                vec2(x, y),
                Some(vec2(1260. - x, y)),
            );
        }
        s
    }
}

/// Hold density, displacement, duration and map margins constant. Population
/// is the only intentional independent variable in the scaling sweep.
pub(super) fn stress(name: &'static str, count: usize) -> Scene {
    let columns = count.isqrt();
    let rows = count.div_ceil(columns);
    let width = (9 * columns + 100 + 100).div_ceil(10);
    let height = (9 * rows + 100).div_ceil(10);
    let mut s = course(name, width, height, 4);
    let center = vec2(width as f32, height as f32) * 5.;
    deploy(
        &mut s,
        Kind::Infantry,
        count,
        columns,
        9.,
        center - 50. * Vec2::X,
        Some(center + 50. * Vec2::X),
    );
    s
}

/// An adversarial counterpart to the uniform scaling sweep. Ten ranks of
/// paired assembly areas exchange sides through staggered sections of fence.
pub(super) fn surge(mut layout: Layout) -> Scene {
    let mut s = course("surge", 310, 230, 16);
    for row in 0..10 {
        let y = 115. + 220. * row as f32;
        for pair in 0..5 {
            let wall = 35 + 60 * pair;
            let offset = layout.pick(8);
            for dy in 0..6 {
                s.grid.block(wall, row * 22 + 5 + offset + dy);
            }
            for sign in [1., -1.] {
                let mid = wall as f32 * 10. + 5.;
                let shift = sign * 150.;
                deploy(
                    &mut s,
                    Kind::Infantry,
                    500,
                    25,
                    9.,
                    vec2(mid - shift, y),
                    Some(vec2(mid + shift, y)),
                );
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_cars_have_private_bays_on_both_banks() {
        for seed in 0..16 {
            let short = build("dispatch", seed).unwrap();
            let long = build("marathon", seed).unwrap();
            assert_eq!(long.ticks, 600 * HZ);
            assert_eq!(short.ticks, 60 * HZ);
            assert!(short.rules.shuttle && long.rules.shuttle);
            assert_eq!(short.grid.blocked, long.grid.blocked);
            // All posts and start positions must be mutually compatible,
            // even after earlier arrivals have already begun a return leg.
            let bays: Vec<_> = short
                .agents
                .iter()
                .flat_map(|a| [a.pos, a.goal.unwrap()])
                .collect();
            for (i, bay) in bays.iter().enumerate() {
                for other in &bays[..i] {
                    assert!(bay.distance(*other) > 2. * Kind::Car.half().length());
                }
            }
        }
    }

    #[test]
    fn scale_sweep_changes_count_but_preserves_the_trip() {
        for &name in EXTRA_NAMES.iter().filter(|n| n.starts_with("stress")) {
            let scene = build(name, 7).unwrap();
            let expected = name
                .strip_prefix("stress-")
                .map_or(10_000, |n| n.parse().unwrap());
            assert_eq!(scene.name, name);
            assert_eq!(scene.agents.len(), expected);
            assert_eq!(scene.ticks, 4 * HZ);
            for a in scene.agents {
                let post = a.goal.unwrap();
                assert_eq!(a.pos.distance(post), 100.);
                assert!(!crate::physics::hits_wall(&scene.grid, &a));
                assert!(!crate::physics::hits_wall(
                    &scene.grid,
                    &Agent { pos: post, ..a }
                ));
            }
        }
        assert!(build("stress-999999999", 0).is_none());
    }
}
