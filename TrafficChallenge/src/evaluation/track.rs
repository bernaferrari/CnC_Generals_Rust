use super::*;

pub(super) struct Track {
    pub last: Vec2,
    facing: f32,
    window: Vec2,
    velocity: Vec2,
    acceleration: Vec2,
    goal: Option<Vec2>,
    pub travel: f32,
    pub turn: f32,
    pub jerk: f32,
    pub stalled_ticks: u32,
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
            last: a.pos,
            facing: a.heading,
            window: a.pos,
            velocity: a.velocity,
            acceleration: Vec2::ZERO,
            goal: a.goal,
            travel: 0.,
            turn: 0.,
            jerk: 0.,
            stalled_ticks: 0,
            current_stall: 0,
            longest_stall: 0,
            max_drift: 0.,
            still: 0,
            jobs: 0,
            first_arrival: None,
        }
    }

    pub fn sample(&mut self, tick: u32, start: &Agent, a: &Agent, grid: &Grid) {
        let step = self.last.distance(a.pos);
        let acceleration = (a.velocity - self.velocity) / DT;
        self.jerk += (acceleration - self.acceleration).length() / DT;
        self.acceleration = acceleration;
        self.velocity = a.velocity;
        self.travel += step;
        let delta = (a.heading - self.facing).abs() % std::f32::consts::TAU;
        self.turn += delta.min(std::f32::consts::TAU - delta);
        self.facing = a.heading;
        self.last = a.pos;
        if self.goal != a.goal {
            self.goal = a.goal;
            self.still = 0;
            self.current_stall = 0;
            self.window = a.pos;
        }
        let Some(goal) = a.goal else {
            if start.goal.is_none() {
                self.max_drift = self.max_drift.max(a.pos.distance(start.pos));
            }
            return;
        };
        let home = a.pos.distance(goal) <= a.tolerance();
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
        if tick.is_multiple_of(HOLD) {
            if !home && self.window.distance(a.pos) < grid.speed(a.kind) * 0.1 * HOLD as f32 * DT {
                self.stalled_ticks += HOLD;
                self.current_stall += HOLD;
                self.longest_stall = self.longest_stall.max(self.current_stall);
            } else {
                self.current_stall = 0;
            }
            self.window = a.pos;
        }
    }
}
