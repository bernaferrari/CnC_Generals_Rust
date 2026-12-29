//! Exercises that require online decisions or have explicit service obligations.
use super::{generated::Layout, *};

impl Layout {
    pub(super) fn collapse(&mut self) -> Scene {
        let mut s = course("collapse", 132, 82, 50);
        let rows = 33 + self.pick(5);
        let bridge = rows..rows + 12;
        let alternate = 6 + self.pick(6);
        let south = 65 + self.pick(4);
        // The direct bridge fails before the lead tanks can reach it. Both
        // alternatives stay connected to both staging areas at every tick.
        divider(&mut s.grid, 60..72, |y| {
            bridge.contains(&y)
                || (alternate..alternate + 8).contains(&y)
                || (south..south + 8).contains(&y)
        });
        s.rules.change(&s.grid, 2, 60..72, bridge, true);
        for (x, y) in [(180., 320.), (1140., 500.)] {
            deploy(
                &mut s,
                Kind::Tank,
                15,
                3,
                40.,
                vec2(x, y),
                Some(vec2(1320. - x, y)),
            );
        }
        s
    }

    pub(super) fn construction(&mut self) -> Scene {
        let mut s = course("construction", 132, 86, 48);
        let work = 32 + self.pick(6);
        let middle = work..work + 14;
        let north = 7..18;
        let detour = 67 + self.pick(4);
        divider(&mut s.grid, 60..72, |y| {
            middle.contains(&y) || (detour..detour + 8).contains(&y)
        });
        // A temporary road opens before the work zone closes, then the
        // repaired road reopens while the queue is still approaching.
        let reopen = 11 + self.pick(5) as u32;
        s.rules.change(&s.grid, 1, 60..72, north.clone(), false);
        s.rules.change(&s.grid, 2, 60..72, middle.clone(), true);
        s.rules.change(&s.grid, reopen, 60..72, middle, false);
        s.rules.change(&s.grid, reopen + 6, 60..72, north, true);
        for (x, y, kind) in [(160., 360., Kind::Car), (1160., 500., Kind::Tank)] {
            deploy(
                &mut s,
                kind,
                20,
                4,
                40.,
                vec2(x, y),
                Some(vec2(1320. - x, y)),
            );
        }
        s
    }

    pub(super) fn reversal(&mut self) -> Scene {
        let mut s = course("reversal", 128, 88, 60);
        // Directional demand changes twice. Each change opens the near ramp
        // for the next wave and withdraws the previous ramp after a grace period.
        let first = 20 + self.pick(5);
        let near = first..first + 6;
        let far = 88 - first - 6..88 - first;
        divider(&mut s.grid, 55..73, |y| near.contains(&y));
        let switch = 13 + self.pick(4) as u32;
        let back = 2 * switch;
        s.rules.change(&s.grid, switch, 55..73, far.clone(), false);
        s.rules
            .change(&s.grid, switch + 4, 55..73, near.clone(), true);
        s.rules.change(&s.grid, back, 55..73, near, false);
        s.rules.change(&s.grid, back + 4, 55..73, far, true);
        s.rules.releases.extend([(1, switch * HZ), (2, back * HZ)]);
        for (x, y) in [(175., 200.), (1105., 660.), (175., 405.)] {
            deploy(
                &mut s,
                Kind::Car,
                12,
                3,
                36.,
                vec2(x, y),
                Some(vec2(1280. - x, y)),
            );
        }
        s
    }

    pub(super) fn emergency(&mut self) -> Scene {
        let mut s = course("emergency", 138, 90, 55);
        let gate = 38 + self.pick(7);
        let road = gate..gate + 8;
        divider(&mut s.grid, 58..80, |y| road.contains(&y));
        // The emergency car is released after ordinary vehicles have
        // committed to their approaches.
        s.rules.priority = Some(0);
        s.rules.releases.push((0, (3 + self.pick(2) as u32) * HZ));
        deploy(
            &mut s,
            Kind::Car,
            1,
            1,
            36.,
            vec2(85., 450.),
            Some(vec2(1295., 450.)),
        );
        for (x, y) in [(245., 270.), (1135., 630.)] {
            deploy(
                &mut s,
                Kind::Car,
                30,
                6,
                35.,
                vec2(x, y),
                Some(vec2(1380. - x, y)),
            );
        }
        s
    }

    pub(super) fn escort(&mut self) -> Scene {
        let mut s = course("escort", 132, 90, 55);
        for x in [42, 80] {
            let center = if x == 42 { 22 } else { 55 };
            let y = center + self.pick(6);
            let opening = y..y + 13 + self.pick(6);
            divider(&mut s.grid, x..x + 7, |row| opening.contains(&row));
        }
        let start = vec2(165., 450.);
        let end = vec2(1155., 450.);
        deploy(&mut s, Kind::Tank, 1, 1, 40., start, Some(end));
        // Open up the middle of a 4 by 5 car formation for the lead tank.
        deploy(&mut s, Kind::Car, 20, 4, 40., start, Some(end));
        s.agents
            .retain(|a| a.group == 0 || a.pos.distance(start) > 25.);
        s.rules.escort = Some((1, 0, 145.));
        s
    }

    pub(super) fn deadline(&mut self, dynamics: crate::Dynamics) -> Scene {
        let mut s = course("deadline", 92, 74, 35);
        s.grid.dynamics = dynamics;
        let primary = 33 + self.pick(5);
        let side = 8 + self.pick(6);
        let exits = [primary..primary + 4, side..side + 3];
        let banks = 43..49;
        divider(&mut s.grid, banks.clone(), |y| {
            exits.iter().any(|gap| gap.contains(&y))
        });
        for y in [130., 370., 610.] {
            deploy(
                &mut s,
                Kind::Infantry,
                80,
                10,
                9.,
                vec2(160., y),
                Some(vec2(760., y)),
            );
        }
        // Budget a clear three-segment walk through either opening. A half
        // tile of approach space clears the corners even at maximum radius.
        let cell = s.grid.cell;
        let routes = exits.map(|gap| {
            let y = (gap.start + gap.end) as f32 * 0.5 * cell;
            let entry = vec2((banks.start as f32 - 0.5) * cell, y);
            let exit = vec2((banks.end as f32 + 0.5) * cell, y);
            (entry, exit)
        });
        let longest = s
            .agents
            .iter()
            .map(|a| {
                routes
                    .iter()
                    .map(|&(entry, exit)| {
                        a.pos.distance(entry)
                            + entry.distance(exit)
                            + exit.distance(a.goal.unwrap())
                    })
                    .fold(f32::INFINITY, f32::min)
            })
            .fold(0., f32::max);
        // A rest-to-rest segment adds v/a to cruise time. Allow a full
        // stop at both bends, the required hold, then 1.5–3 s of queueing.
        let speed = s.grid.speed(Kind::Infantry);
        let walk = longest / speed + 3. * speed / s.grid.accel(Kind::Infantry);
        let queue = 1.5 + 0.5 * self.pick(4) as f32;
        s.rules.deadline = Some(((walk + 0.5 + queue) * HZ as f32).ceil() as u32);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_accounts_for_obstacles_speed_and_the_farthest_post() {
        // Layout 227 used to give 70 walkers physically unreachable deadlines.
        for seed in (0..512).map(|id| id * 8) {
            let scene = build("deadline", seed).unwrap();
            let deadline = scene.rules.deadline.unwrap();
            assert_eq!(scene.grid.objective.deadline, Some(deadline));
            let grid = &scene.grid;
            let openings: Vec<_> = (0..grid.height as i32)
                .filter(|&row| !grid.solid(46, row))
                .map(|row| grid.center(46, row))
                .collect();
            let slowest = scene
                .agents
                .iter()
                .map(|a| {
                    openings
                        .iter()
                        .map(|&p| a.pos.distance(p) + p.distance(a.goal.unwrap()))
                        .fold(f32::INFINITY, f32::min)
                        / grid.speed(a.kind)
                })
                .fold(0., f32::max);
            let slack = deadline as f32 / HZ as f32 - slowest;
            assert!((2.0..6.0).contains(&slack), "seed {seed}, {slack} s spare");
            assert!(deadline < scene.ticks);
        }
    }
}
