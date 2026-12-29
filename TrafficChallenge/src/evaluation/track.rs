use super::*;

pub(super) struct Track {
    pub appeared: Option<u32>,
    pub pushed: f32,
    pub exposed: u32,
    pub last: Vec2,
    facing: f32,
    window: Vec2,
    window_ticks: u32,
    pub motion: quality::Motion,
    velocity: Vec2,
    acceleration: Vec2,
    pub(super) goal: Option<Vec2>,
    pub travel: f32,
    pub turn: f32,
    pub jerk: f32,
    pub stalled_ticks: u32,
    pub unproductive_ticks: u32,
    closest: f32,
    pub since_progress: u32,
    pub current_stall: u32,
    pub longest_stall: u32,
    pub max_drift: f32,
    pub still: u32,
    pub jobs: u32,
    pub first_arrival: Option<u32>,
}

impl Track {
    pub fn new(a: &Agent) -> Self {
        Self {
            appeared: None,
            pushed: 0.,
            exposed: 0,
            last: a.pos,
            facing: a.heading,
            window: a.pos,
            window_ticks: 0,
            motion: quality::Motion::default(),
            velocity: a.velocity,
            acceleration: Vec2::ZERO,
            goal: a.goal,
            travel: 0.,
            turn: 0.,
            jerk: 0.,
            stalled_ticks: 0,
            unproductive_ticks: 0,
            closest: a.goal.map_or(f32::INFINITY, |p| a.pos.distance(p)),
            since_progress: 0,
            current_stall: 0,
            longest_stall: 0,
            max_drift: 0.,
            still: 0,
            jobs: 0,
            first_arrival: None,
        }
    }

    /// The referee relocated the actor without a corresponding drive step.
    pub fn teleport(&mut self, pos: Vec2) {
        self.last = pos;
        self.reset_leg(pos, self.goal);
    }

    fn reset_leg(&mut self, origin: Vec2, goal: Option<Vec2>) {
        self.still = 0;
        self.closest = goal.map_or(f32::INFINITY, |p| origin.distance(p));
        self.since_progress = 0;
        self.current_stall = 0;
        self.window = origin;
        self.window_ticks = 0;
        self.motion.reset_order();
    }

    pub fn sample(&mut self, tick: u32, start: &Agent, a: &Agent, grid: &Grid, moving: bool) {
        self.appeared.get_or_insert(tick - 1);
        self.exposed += u32::from(grid.ground_at(a.pos) == crate::Ground::Exposed);
        let origin = self.last;
        let displacement = a.pos - origin;
        let step = displacement.length();
        let acceleration = (a.velocity - self.velocity) / DT;
        self.jerk += (acceleration - self.acceleration).length() / DT;
        self.acceleration = acceleration;
        self.velocity = a.velocity;
        self.travel += step;
        let delta = a.heading - self.facing;
        let turn = delta - (delta / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        self.turn += turn.abs();
        self.facing = a.heading;
        self.last = a.pos;
        if self.goal != a.goal {
            self.goal = a.goal;
            self.still = 0;
            // Moving posts change every tick. Resetting the sample origin
            // here would make even full-speed movement look stationary.
            if !moving {
                self.reset_leg(origin, a.goal);
            }
        }
        let Some(goal) = a.goal else {
            if start.goal.is_none() {
                self.max_drift = self.max_drift.max(a.pos.distance(start.pos));
            }
            return;
        };
        let range = a.pos.distance(goal);
        let tolerance = grid.objective.rally_radius.unwrap_or_else(|| a.tolerance());
        let home = range <= tolerance;
        if home && step <= DT * 2. && a.velocity.length_squared() <= 4. {
            self.still += 1;
            if self.still == HOLD {
                self.first_arrival.get_or_insert(tick - HOLD);
                if grid.objective.shuttle {
                    self.jobs += 1;
                }
            }
        } else {
            self.still = 0;
        }
        // Crossing queues and lateral detours get time to clear. A loop,
        // shuffling in place or nudging the throttle cannot reset the clock.
        let keeping_up = moving && range <= a.tolerance() + grid.speed(a.kind);
        if home || keeping_up || self.closest - range >= a.tolerance() * 0.5 {
            self.closest = range;
            self.since_progress = 0;
        } else {
            self.since_progress += 1;
            self.unproductive_ticks += u32::from(self.since_progress > 3 * HZ);
        }
        self.motion.worst_lull = self.motion.worst_lull.max(self.since_progress);
        self.motion.sample(
            tick,
            a,
            quality::Step {
                displacement,
                turn,
                moving,
                home,
                beyond_post: range > tolerance + a.tolerance() * 0.25,
                quiet: self.still > 0,
                speed_limit: grid.speed(a.kind),
                toward: goal - a.pos,
            },
        );

        self.window_ticks += 1;
        if tick.is_multiple_of(HOLD) {
            if self.window_ticks == HOLD
                && !home
                && self.window.distance(a.pos)
                    < grid.limits(a.kind, a.pos).speed * 0.1 * HOLD as f32 * DT
            {
                self.stalled_ticks += HOLD;
                self.current_stall += HOLD;
                self.longest_stall = self.longest_stall.max(self.current_stall);
            } else {
                self.current_stall = 0;
            }
            self.window = a.pos;
            self.window_ticks = 0;
        }
    }
}

#[test]
fn changing_target_positions_do_not_hide_or_invent_stalls() {
    let scene = crate::scenarios::build("open", 0).unwrap();
    let start = scene.agents[0];
    let simulate = |advance: bool| {
        let mut t = Track::new(&start);
        let mut a = start;
        for tick in 1..=6 * HZ {
            let x = tick as f32;
            a.goal = Some(start.pos + Vec2::X * (x + 20.));
            if advance {
                a.pos.x += 1.;
            }
            t.sample(tick, &start, &a, &scene.grid, true);
        }
        (t.stalled_ticks, t.unproductive_ticks)
    };
    assert_eq!(simulate(true), (0, 0));
    // The stationary actor falls outside the 58-unit tracking band on
    // tick 39, then has three seconds to resume progress.
    assert_eq!(simulate(false), (6 * HZ, 6 * HZ - 38 - 3 * HZ));
}
