//! Time-dependent objectives. Neutral traffic and released orders are scored
//! separately so a solver cannot farm arrivals by letting the referee drive.
use super::*;

#[derive(Default)]
pub(super) struct Mission {
    holding: u32,
    best: u32,
    secured: Option<u32>,
    initial_progress: f32,
    tracking: Vec<(f64, u32)>,
}

impl Mission {
    pub fn observe(&mut self, tick: u32, scene: &Scene, actors: &[Agent]) {
        // Observe the command that governed this step, before the next
        // planning tick can replace it. Score each leg independently.
        if !scene.rules.orders.is_empty() {
            self.tracking.resize(scene.rules.orders.len(), (0., 0));
            let step = tick - 1;
            for (leg, (total, samples)) in scene.rules.orders.iter().zip(&mut self.tracking) {
                if !(leg.start..leg.end).contains(&step) || !leg.sampled(step) {
                    continue;
                }
                for a in actors.iter().filter(|a| a.group == leg.group) {
                    let Some(goal) = a.goal else { continue };
                    let error = (a.pos.distance(goal) - a.tolerance()).max(0.);
                    let grace = scene.grid.speed(a.kind) * 1.5;
                    *total += f64::from((1. - error / grace).max(0.));
                    *samples += 1;
                }
            }
        }
        if let Some(zone) = scene.rules.capture.filter(|z| tick <= z.closes) {
            let present = actors
                .iter()
                .filter(|a| {
                    a.group == zone.group
                        && a.pos.distance_squared(zone.center) <= zone.radius * zone.radius
                })
                .count();
            self.holding = if present >= usize::from(zone.quorum) {
                self.holding + 1
            } else {
                0
            };
            self.best = self.best.max(self.holding);
            if self.holding >= zone.hold_ticks {
                self.secured.get_or_insert(tick);
            }
        }
        if scene.redirect.is_some_and(|r| r.tick == tick) {
            let mut n = 0;
            for (start, a) in scene.agents.iter().zip(actors) {
                let Some(target) = a.goal else { continue };
                let distance = start.pos.distance(target);
                let attainable = (scene.grid.speed(a.kind) * tick as f32 * DT)
                    .min(distance)
                    .max(1.);
                self.initial_progress +=
                    ((distance - a.pos.distance(target)) / attainable).clamp(0., 1.);
                n += 1;
            }
            self.initial_progress /= n.max(1) as f32;
        }
    }

    pub fn result(&self, scene: &Scene, tracks: &[Track]) -> FieldResult {
        let order_credits = self
            .tracking
            .iter()
            .filter(|&&(_, count)| count > 0)
            .map(|&(sum, count)| (sum / f64::from(count.max(1))) as f32)
            .collect();
        let mut r = FieldResult {
            order_credits,
            ..Default::default()
        };
        let mut damage = 0.;
        let mut movers = 0;
        let mut exposure = 0u64;
        for (a, t) in scene.agents.iter().zip(tracks) {
            if scene
                .rules
                .lifetimes
                .iter()
                .any(|l| l.group == a.group && l.remove < scene.ticks)
            {
                continue;
            }
            if scene.rules.independent == Some(a.group) {
                r.independent += 1;
                r.independent_settled += usize::from(t.still >= HOLD);
            } else if a.goal.is_some() {
                movers += 1;
                exposure += u64::from(t.exposed);
                damage += (t.exposed as f32 * DT / 6.).min(1.);
            }
        }
        r.exposure_s_per_unit = exposure as f32 * DT / movers.max(1) as f32;
        r.safe_fraction = 1. - damage / movers.max(1) as f32;
        r.first_order_fraction = if scene.redirect.is_some() {
            self.initial_progress
        } else {
            1.
        };
        r.capture_hold_s = self.best as f32 * DT;
        r.capture_at_s = self.secured.map(|t| t as f32 * DT);
        r.capture_fraction = scene
            .rules
            .capture
            .map_or(1., |z| (self.best as f32 / z.hold_ticks as f32).min(1.));
        r
    }
}

#[derive(Default, Debug, Clone, PartialEq, Serialize)]
pub struct FieldResult {
    pub service_fraction: Option<f32>,
    pub services_completed: u32,
    pub order_credits: Vec<f32>,
    pub independent: usize,
    pub independent_settled: usize,
    pub capture_at_s: Option<f32>,
    pub capture_hold_s: f32,
    pub capture_fraction: f32,
    pub first_order_fraction: f32,
    pub exposure_s_per_unit: f32,
    pub safe_fraction: f32,
}

impl FieldResult {
    pub(super) fn credit(&self) -> f32 {
        let neutral = if self.independent == 0 {
            1.
        } else {
            self.independent_settled as f32 / self.independent as f32
        };
        // Partial holds provide feedback but never equal a completed pickup.
        let pickup = if self.capture_fraction < 1. {
            0.35 + 0.35 * self.capture_fraction
        } else {
            1.
        };
        let response = if self.order_credits.is_empty() {
            1.
        } else {
            self.order_credits.iter().sum::<f32>() / self.order_credits.len() as f32
        };
        self.service_fraction.unwrap_or(1.)
            * pickup
            * (0.20 + 0.80 * response)
            * (0.70 + 0.30 * neutral)
            * (0.55 + 0.45 * self.first_order_fraction)
            * (0.45 + 0.55 * self.safe_fraction)
    }
}

#[test]
fn pickup_needs_an_unbroken_quorum_before_the_window_closes() {
    let mut scene = crate::scenarios::build("open", 0).unwrap();
    let center = scene.agents[0].pos;
    scene.rules.capture = Some(crate::Capture {
        group: scene.agents[0].group,
        center,
        radius: 1.,
        quorum: 2,
        hold_ticks: 3,
        closes: 6,
    });
    let mut m = Mission::default();
    let present = [scene.agents[0]; 2];
    for tick in 1..=5 {
        m.observe(tick, &scene, &present[..if tick == 3 { 1 } else { 2 }]);
    }
    assert_eq!(m.best, 2);
    assert_eq!(m.secured, None);
    m.observe(6, &scene, &present);
    assert_eq!(m.secured, Some(6));
    m.observe(7, &scene, &present);
    assert_eq!(m.best, 3);
}
