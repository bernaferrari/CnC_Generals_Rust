//! Interactive, unranked runs on courses with fixed terrain. The same planners, collision
//! solver and per-unit referee tracks run inside one browser Wasm instance.
use super::*;
use crate::{baselines, hybrid, scenarios, solver};

const CLASSIC: &[&str] = &["gate", "intersection", "bypass", "evacuation", "open"];

fn courses() -> impl Iterator<Item = &'static str> {
    CLASSIC.iter().chain(scenarios::ARMOR).copied()
}

enum Planner {
    Starter(Box<solver::Solver>),
    Hybrid(Box<hybrid::Solver>),
    Field(baselines::Solver, bool),
}

impl Planner {
    fn plan(&mut self, tick: u32, grid: &Grid, actors: &[Agent], commands: &mut [Command]) {
        match self {
            Self::Starter(s) => s.plan(tick, grid, actors, commands),
            Self::Hybrid(s) => s.plan(tick, grid, actors, commands),
            Self::Field(s, flow) => s.route(grid, actors, commands, *flow),
        }
    }
}

struct Demo {
    scene: Scene,
    world: Schedule,
    tracks: Vec<Track>,
    commands: Vec<Command>,
    planner: Planner,
    physics: Physics,
    tick: u32,
    frame: Vec<f32>,
    preview: Vec<f32>,
}

impl Demo {
    fn new(course: usize, policy: u32) -> Option<Self> {
        let scene = scenarios::build(courses().nth(course)?, 0)?;
        let mut world = Schedule::new(&scene);
        world.advance(&scene, 0);
        let planner = match policy {
            0 => Planner::Starter(Box::default()),
            1 => Planner::Hybrid(Box::default()),
            2 | 3 => Planner::Field(Default::default(), policy == 2),
            _ => return None,
        };
        Some(Self {
            world,
            tracks: scene.agents.iter().map(Track::new).collect(),
            commands: vec![Command::default(); scene.agents.len()],
            scene,
            planner,
            physics: Physics::default(),
            tick: 0,
            frame: Vec::new(),
            preview: Vec::new(),
        })
    }

    fn step(&mut self, reverse_groups: u32) {
        let g = &self.world.grid;
        let out = &mut self.commands;
        out.fill(Command::default());
        self.planner.plan(self.tick, g, &self.world.agents, out);
        for (cmd, a) in out.iter_mut().zip(&self.world.agents) {
            // The demo has at most four squad buttons. An override changes
            // only the gear. The planner still supplies the desired velocity.
            if reverse_groups & (1 << a.group) != 0 && a.kind.tracked() {
                cmd.reverse = true;
            }
            cmd.velocity = cmd.velocity.clamp_length_max(g.speed(a.kind));
        }
        self.world.apply_authority(&self.scene, out);
        self.physics.step(g, &mut self.world.agents, out);
        self.tick += 1;
        for ((track, start), a) in self
            .tracks
            .iter_mut()
            .zip(&self.scene.agents)
            .zip(&self.world.agents)
        {
            track.sample(self.tick, start, a, g, false);
        }
        // Prepare the next visible orders, including delayed departures and
        // the regroup waypoint. A manual order can supersede either one.
        self.world.advance(&self.scene, self.tick);
    }

    // Translate the entire original formation or reject the click. Never
    // squeeze individual posts through a wall or mutate another squad.
    fn aim(&mut self, group: u16, target: Vec2) -> Option<Vec2> {
        // The preview buffer contains [valid, x, y, blocked, ...]. Reuse it
        // across pointer events and never invalidate the current frame.
        self.preview.clear();
        self.preview.push(0.);
        let members = self.scene.agents.iter().filter(|a| a.group == group);
        let mut sum = Vec2::ZERO;
        let mut count = 0;
        for a in members.clone() {
            sum += a.goal?;
            count += 1;
        }
        let g = &self.world.grid;
        if count == 0
            || !target.is_finite()
            || target.min_element() < 0.
            || target.x >= g.width as f32 * g.cell
            || target.y >= g.height as f32 * g.cell
        {
            return None;
        }
        let offset = target - sum / count as f32;
        let mut valid = true;
        for a in members {
            let post = Agent {
                pos: a.goal? + offset,
                ..*a
            };
            let blocked = hits_wall(g, &post);
            self.preview
                .extend([post.pos.x, post.pos.y, u8::from(blocked) as f32]);
            valid &= !blocked;
        }
        self.preview[0] = u8::from(valid) as f32;
        valid.then_some(offset)
    }

    fn order(&mut self, group: u16, target: Vec2) -> bool {
        let Some(offset) = self.aim(group, target) else {
            return false;
        };
        self.scene.rules.orders.retain(|leg| leg.group != group);
        self.scene.rules.releases.retain(|&(id, _)| id != group);
        for ((a, start), track) in self
            .world
            .agents
            .iter_mut()
            .zip(&self.scene.agents)
            .zip(&mut self.tracks)
        {
            if a.group == group {
                a.goal = start.goal.map(|p| p + offset);
                *track = Track::new(a);
            }
        }
        true
    }

    // One contiguous read per animation frame. The wall mask never changes.
    fn snapshot(&mut self) -> *const f32 {
        let g = &self.world.grid;
        if self.frame.is_empty() {
            self.frame.extend([
                g.width as f32,
                g.height as f32,
                g.cell,
                self.world.agents.len() as f32,
                HZ as f32,
                self.scene.ticks as f32,
                0.,
                0.,
            ]);
            self.frame
                .extend(g.blocked.iter().map(|&b| u8::from(b) as f32));
        }
        self.frame[6] = self.tick as f32;
        self.frame.truncate(8 + g.blocked.len());
        // The last unit to complete the hold determines the formation's time.
        // Use continuous holds so a new order or a drift resets the result.
        let mut shortest_hold = self.tick;
        for (a, track) in self.world.agents.iter().zip(&self.tracks) {
            let goal = a.goal.unwrap_or(a.pos);
            let half = g.half(a.kind);
            let status = if a.goal.is_none() {
                3. // Waiting for a release order.
            } else if a.goal != track.goal {
                0. // A new leg has yet to take its first step.
            } else if track.still >= HOLD {
                1.
            } else if quality::stuck(track) {
                2.
            } else {
                0.
            };
            shortest_hold = shortest_hold.min(if status == 1. { track.still } else { 0 });
            self.frame.extend([
                a.pos.x,
                a.pos.y,
                a.heading,
                goal.x,
                goal.y,
                half.x,
                half.y,
                a.kind as u8 as f32,
                a.group as f32,
                status,
                g.speed(a.kind),
            ]);
        }
        self.frame[7] = if shortest_hold >= HOLD {
            (self.tick - shortest_hold + HOLD) as f32
        } else {
            0.
        };
        self.frame.as_ptr()
    }
}

#[cfg(target_arch = "wasm32")]
mod bridge {
    use super::*;

    #[unsafe(no_mangle)]
    pub extern "C" fn demo_open(course: usize, policy: u32) -> *mut Demo {
        Demo::new(course, policy).map_or(std::ptr::null_mut(), |d| Box::into_raw(Box::new(d)))
    }

    // SAFETY: the JS adapter owns one live handle, calls synchronously and
    // discards all borrowed frame views before advancing or closing it.
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn demo_frame(
        handle: *mut Demo,
        steps: u32,
        reverse_groups: u32,
    ) -> *const f32 {
        let demo = unsafe { &mut *handle };
        for _ in 0..steps.min(8) {
            demo.step(reverse_groups);
        }
        demo.snapshot()
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn demo_aim(handle: *mut Demo, group: u16, x: f32, y: f32) -> *const f32 {
        let demo = unsafe { &mut *handle };
        demo.aim(group, Vec2::new(x, y));
        if demo.preview.len() == 1 {
            std::ptr::null()
        } else {
            demo.preview.as_ptr()
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn demo_order(handle: *mut Demo, group: u16, x: f32, y: f32) -> bool {
        unsafe { &mut *handle }.order(group, Vec2::new(x, y))
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn demo_close(handle: *mut Demo) {
        drop(unsafe { Box::from_raw(handle) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn courses_match_referee_arrivals_and_stalls() {
        for i in 0..courses().count() {
            for policy in 0..4 {
                let mut d = Demo::new(i, policy).unwrap();
                let mut s = Demo::new(i, policy).unwrap().planner;
                let official = run(&d.scene, 0, |t, g, a, c| s.plan(t, g, a, c), None)
                    .unwrap()
                    .outcome;
                let mut complete_since = None;
                for _ in 0..d.scene.ticks {
                    d.step(0);
                    if d.tracks
                        .iter()
                        .zip(&d.world.agents)
                        .all(|(t, a)| t.goal == a.goal && t.still >= HOLD)
                    {
                        complete_since.get_or_insert(d.tick);
                    } else {
                        complete_since = None;
                    }
                }
                d.snapshot();
                assert_eq!(d.frame[7], complete_since.unwrap_or(0) as f32);
                assert_eq!(
                    d.frame.len(),
                    8 + d.scene.grid.blocked.len() + 11 * d.world.agents.len()
                );
                assert_eq!(
                    d.tracks.iter().filter(|t| t.still >= HOLD).count(),
                    official.settled
                );
                assert_eq!(
                    d.tracks.iter().filter(|t| quality::stuck(t)).count(),
                    official.control.stuck_units
                );
            }
        }
    }

    #[test]
    fn a_manual_order_cancels_only_its_own_pending_commands() {
        for (name, group, target) in [
            ("right-of-way", 2, Vec2::new(800., 445.)),
            ("regroup", 0, Vec2::new(630., 150.)),
        ] {
            let mut d = Demo::new(courses().position(|n| n == name).unwrap(), 3).unwrap();
            assert!(!d.order(group, Vec2::ZERO));
            assert!(d.order(group, target));
            let expected: Vec<_> = d.world.agents.iter().map(|a| a.goal).collect();
            for _ in 0..17 * HZ {
                d.step(0);
                assert!(
                    d.world
                        .agents
                        .iter()
                        .zip(&expected)
                        .all(|(a, g)| a.goal == *g)
                );
            }
        }
    }

    #[test]
    fn preview_uses_the_order_footprint_without_moving_posts() {
        let mut demo = Demo::new(0, 0).unwrap();
        let posts = |d: &Demo| {
            d.world
                .agents
                .iter()
                .filter(|a| a.group == 0)
                .map(|a| a.goal.unwrap())
                .collect::<Vec<_>>()
        };
        let original = posts(&demo);
        assert!(demo.aim(0, Vec2::new(380., 215.)).is_none());
        assert!(
            demo.preview[1..]
                .as_chunks::<3>()
                .0
                .iter()
                .any(|p| p[2] == 1.)
        );
        let target = Vec2::new(140., 120.);
        assert!(demo.aim(0, target).is_some());
        let expected: Vec<_> = demo.preview[1..]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| Vec2::new(p[0], p[1]))
            .collect();
        assert_eq!(original, posts(&demo));
        assert!(demo.order(0, target));
        assert_eq!(expected, posts(&demo));
    }

    #[test]
    fn order_is_atomic_and_preserves_inertia() {
        for planner in 0..4 {
            let mut d = Demo::new(0, planner).unwrap();
            for _ in 0..45 {
                d.step(0);
            }
            let old = d.world.agents.clone();
            assert!(!d.order(0, Vec2::new(380., 215.)));
            assert!(!d.order(0, Vec2::splat(f32::NAN)));
            assert!(
                old.iter()
                    .zip(&d.world.agents)
                    .all(|(a, b)| a.goal == b.goal)
            );
            assert!(d.order(0, Vec2::new(140., 120.)));
            for (a, b) in old.iter().zip(&d.world.agents) {
                assert_eq!(a.velocity, b.velocity);
                assert_eq!(a.goal != b.goal, a.group == 0);
            }
            d.step(0);
        }
    }
}
