//! Bounded per-unit history. All tests use executed motion, never planner intent.
use super::*;

/// Reset comparisons at order boundaries. A commanded U-turn is not indecision.
#[derive(Default)]
struct Order {
    moving: bool,
    responded: bool,
    approach: f32,
    entered: bool,
    settled_at: Option<Vec2>,
    resting: u32,
    unsettled: u32,
    cruising: bool,
    queued: bool,
    queue_used: bool,
    stopped_for: u32,
    arc: f32,
    last_turn: i8,
    last_turn_at: u32,
    displacement: Vec2,
    previous: Vec2,
    samples: u32,
}

#[derive(Default)]
pub(in crate::evaluation) struct Motion {
    order: Order,
    pub orders: u32,
    pub waiting: u32,
    pub restarts: u32,
    pub yields: u32,
    pub detached: u32,
    pub formation_samples: u32,
    pub steering: u32,
    pub reversals: u32,
    pub overshoots: u32,
    pub drift: f32,
    pub worst_lull: u32,
}

pub(in crate::evaluation) struct Step {
    pub displacement: Vec2,
    pub turn: f32,
    pub moving: bool,
    pub home: bool,
    pub quiet: bool,
    pub beyond_post: bool,
    pub toward: Vec2,
    pub speed_limit: f32,
}

impl Motion {
    pub(in crate::evaluation) fn reset_order(&mut self) {
        self.order = Order::default();
    }

    pub(super) fn fidgeting(&self) -> bool {
        self.order.unsettled >= 6 * HZ
    }

    pub(super) fn notice_flow(&mut self) {
        self.order.queued |= self.order.cruising && self.order.stopped_for >= HZ / 5;
    }

    pub(in crate::evaluation) fn sample(&mut self, tick: u32, actor: &Agent, step: Step) {
        if self.order.samples == 0 || self.order.moving != step.moving {
            self.reset_order();
            self.order.moving = step.moving;
            self.orders += 1;
        }
        let order = &mut self.order;
        order.samples += 1;
        if !order.responded {
            // Measure *our* approach, not a moving destination coming closer.
            order.approach += step.displacement.dot(step.toward.normalize_or_zero());
            order.responded = step.home || order.approach >= 0.25 * actor.tolerance();
            self.waiting += u32::from(!order.responded);
        }
        if !step.moving {
            if step.home {
                order.entered = true;
            } else if order.entered && step.beyond_post {
                self.overshoots += 1;
                order.entered = false;
            }
            // A unit can slide or be pushed around inside a large rally
            // circle indefinitely. Count uninterrupted failures to rest,
            // independent of the referee's service and admission counters.
            order.resting = if step.quiet { order.resting + 1 } else { 0 };
            if order.resting >= HOLD {
                order.settled_at.get_or_insert(actor.pos);
            }
            order.unsettled = if step.home && order.resting < HOLD {
                order.unsettled + 1
            } else {
                0
            };
            if let Some(p) = order.settled_at {
                self.drift = self.drift.max(p.distance(actor.pos));
            }
        }
        let speed_sq = actor.velocity.length_squared();
        if speed_sq > (0.25 * step.speed_limit).powi(2) {
            if order.cruising && order.stopped_for >= HZ / 5 {
                self.restarts += 1;
                if order.queued && !order.queue_used {
                    self.yields += 1;
                    order.queue_used = true;
                }
            }
            order.queued = false;
            order.cruising = true;
            order.stopped_for = 0;
        } else if speed_sq < (0.05 * step.speed_limit).powi(2) {
            order.stopped_for += 1;
        } else if order.stopped_for < HZ / 5 {
            order.stopped_for = 0;
        }

        // Count opposite sweeps, not tiny changes of steering sign or the
        // wrap from +pi to -pi. Keep the freshest sweep on a long bend.
        if step.turn * order.arc < 0. {
            order.arc = 0.;
        }
        order.arc += step.turn;
        if order.arc.abs() >= 12_f32.to_radians() {
            let direction = order.arc.signum() as i8;
            self.steering +=
                u32::from(order.last_turn == -direction && tick - order.last_turn_at <= HZ);
            order.last_turn = direction;
            order.last_turn_at = tick;
            order.arc = 0.;
        }

        // A reversing tank can alternate its route without changing heading.
        order.displacement += step.displacement;
        if order.samples.is_multiple_of(HOLD) {
            let d = order.displacement;
            let p = order.previous;
            let threshold = 0.5 * actor.tolerance();
            if d.length_squared() >= threshold * threshold
                && p.length_squared() >= threshold * threshold
                && d.dot(p) < -0.5 * (d.length_squared() * p.length_squared()).sqrt()
            {
                self.reversals += 1;
            }
            order.previous = d;
            order.displacement = Vec2::ZERO;
        }
    }
}
