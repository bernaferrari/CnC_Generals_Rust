//! Fixed referee. No simulation state is written by the planner.
use crate::{
    Agent, Command, DT, Grid, HZ, Scene,
    physics::{Physics, hits_wall},
    replay::Replay,
};
use glam::Vec2;
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};

/// Reward sustained arrivals. Merely passing through the goal does not count.
const HOLD: u32 = HZ / 2;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Formation {
    pub group: u16,
    pub ordered: usize,
    pub settled: usize,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Outcome {
    pub formations: Vec<Formation>,
    pub worst_formation: f32,
    pub ordered: usize,
    pub parked: usize,
    pub settled: usize,
    pub missed: usize,
    pub settled_20s: usize,
    pub last_arrival_s: Option<f32>,
    pub jam_s_per_unit: f32,
    pub detour: f32,
    pub turn_deg_per_unit: f32,
    pub overlap_pair_s: f32,
    pub final_overlaps: usize,
    pub parked_peak_mean: f32,
    pub parked_away: usize,
    pub wall_ticks: usize,
    pub score: f32,
}

#[derive(Serialize, Debug)]
pub struct Cost {
    pub mean_ms: f64,
    pub p95_ms: f64,
    pub peak_ms: f64,
}

impl Cost {
    fn new(mut samples: Vec<f64>) -> Self {
        samples.sort_unstable_by(f64::total_cmp);
        let n = samples.len();
        Self {
            mean_ms: samples.iter().sum::<f64>() / n as f64,
            p95_ms: samples[(n * 95).div_ceil(100) - 1],
            peak_ms: samples[n - 1],
        }
    }
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub benchmark: &'static str,
    pub scene: &'static str,
    pub seed: u64,
    pub order: u64,
    pub ticks: u32,
    pub outcome: Outcome,
    pub planner: Cost,
    pub tick: Cost,
}

struct Track {
    last: Vec2,
    facing: f32,
    window: Vec2,
    travel: f32,
    turn: f32,
    stalled_ticks: u32,
    max_drift: f32,
    still: u32,
}

impl Track {
    fn new(a: &Agent) -> Self {
        Self {
            last: a.pos,
            window: a.pos,
            facing: a.heading,
            travel: 0.,
            turn: 0.,
            stalled_ticks: 0,
            max_drift: 0.,
            still: 0,
        }
    }

    fn sample(&mut self, tick: u32, start: &Agent, a: &Agent) {
        let step = self.last.distance(a.pos);
        self.travel += step;
        let delta = (a.heading - self.facing).abs() % std::f32::consts::TAU;
        self.turn += delta.min(std::f32::consts::TAU - delta);
        self.facing = a.heading;
        self.last = a.pos;

        let Some(goal) = a.goal else {
            self.max_drift = self.max_drift.max(a.pos.distance(start.pos));
            return;
        };
        let home = a.pos.distance(goal) <= a.tolerance();
        if home && step <= DT * 2. && a.velocity.length_squared() <= 4. {
            self.still += 1;
        } else {
            self.still = 0;
        }
        if tick.is_multiple_of(HOLD) {
            if !home && self.window.distance(a.pos) < a.kind.speed() * 0.1 * HOLD as f32 * DT {
                self.stalled_ticks += HOLD;
            }
            self.window = a.pos;
        }
    }
}

#[derive(Default)]
struct Contacts {
    accumulated: u64,
    residual: usize,
    wall_ticks: usize,
}

fn summarize(scene: &Scene, tracks: &[Track], contacts: Contacts) -> Outcome {
    let mut groups = BTreeMap::new();
    let mut ordered = 0;
    let mut settled = 0;
    let mut settled_20s = 0;
    let mut last = 0;
    let mut jam = 0.;
    let mut turn = 0.;
    let mut direct = 0.;
    let mut travel = 0.;
    let mut drift = 0.;
    let mut parked_away = 0;
    let mut progress = 0.;
    let mut delayed = 0.;
    for (start, t) in scene.agents.iter().zip(tracks) {
        let Some(goal) = start.goal else {
            drift += t.max_drift;
            parked_away += usize::from(t.last.distance(start.pos) > start.tolerance());
            continue;
        };
        let group = groups.entry(start.group).or_insert(Formation {
            group: start.group,
            ordered: 0,
            settled: 0,
        });
        group.ordered += 1;
        ordered += 1;
        jam += t.stalled_ticks as f32 * DT;
        turn += t.turn.to_degrees();
        let distance = start.pos.distance(goal).max(start.tolerance());
        direct += distance;
        travel += t.travel;
        progress += (1. - t.last.distance(goal) / distance).clamp(0., 1.);
        if t.still >= HOLD {
            group.settled += 1;
            settled += 1;
            let arrived = scene.ticks - t.still;
            last = last.max(arrived);
            settled_20s += usize::from(arrived <= 20 * HZ);
            delayed += ((arrived as f32 * DT - distance / start.kind.speed())
                / (scene.ticks as f32 * DT))
                .clamp(0., 1.);
        }
    }
    let parked = tracks.len() - ordered;
    let n = ordered.max(1) as f32;
    let jam_s_per_unit = jam / n;
    let turn_deg_per_unit = turn / n;
    let detour = travel / direct.max(1.);
    let overlap_pair_s = contacts.accumulated as f32 * DT;
    let parked_peak_mean = drift / parked.max(1) as f32;
    // Missing every goal cannot win on low turning or fast ticks.
    // Machine-dependent CPU time is reported separately.
    let formations: Vec<_> = groups.into_values().collect();
    let fractions = formations
        .iter()
        .map(|g| g.settled as f32 / g.ordered as f32);
    let worst_formation = fractions.clone().reduce(f32::min).unwrap_or(0.);
    let mean_formation = fractions.sum::<f32>() / formations.len().max(1) as f32;
    let completion = 0.50 * settled as f32 / n
        + 0.20 * mean_formation
        + 0.20 * worst_formation
        + 0.10 * progress / n;
    let penalty = 0.15 * delayed / n
        + 0.08 * (jam_s_per_unit / 3.).min(1.)
        + 0.06 * (detour - 1.).clamp(0., 1.)
        + 0.06 * (turn_deg_per_unit / 720.).min(1.)
        + 0.10 * (overlap_pair_s / (2. * n)).min(1.)
        + 0.10 * (contacts.residual as f32 / n).min(1.)
        + 0.05 * (parked_peak_mean / 32.).min(1.)
        + 0.05 * parked_away as f32 / parked.max(1) as f32;
    let score = if contacts.wall_ticks == 0 {
        100. * completion * (1. - penalty)
    } else {
        0.
    };
    Outcome {
        formations,
        worst_formation,
        ordered,
        parked,
        settled,
        missed: ordered - settled,
        settled_20s,
        last_arrival_s: (ordered == settled).then_some(last as f32 * DT),
        jam_s_per_unit,
        detour,
        turn_deg_per_unit,
        overlap_pair_s,
        final_overlaps: contacts.residual,
        parked_peak_mean,
        parked_away,
        wall_ticks: contacts.wall_ticks,
        score,
    }
}

pub fn run(
    scene: &Scene,
    seed: u64,
    mut plan: impl FnMut(u32, &Grid, &[Agent], &mut [Command]),
    replay: Option<&mut Replay>,
) -> Result<Report, String> {
    try_run(
        scene,
        seed,
        |tick, grid, actors, out| {
            plan(tick, grid, actors, out);
            Ok(())
        },
        replay,
    )
}

pub fn try_run(
    scene: &Scene,
    seed: u64,
    mut plan: impl FnMut(u32, &Grid, &[Agent], &mut [Command]) -> Result<(), String>,
    mut replay: Option<&mut Replay>,
) -> Result<Report, String> {
    if scene.ticks < HOLD || scene.agents.is_empty() {
        return Err("a scene needs actors and a full settling interval".into());
    }
    let mut agents = scene.agents.clone();
    if let Some(event) = scene.redirect {
        for a in &mut agents {
            a.goal = a.goal.map(|g| g + event.initial_offset);
        }
    }
    let mut physics = Physics::default();
    let mut tracks: Vec<_> = agents.iter().map(Track::new).collect();
    let mut commands = vec![Command::default(); agents.len()];
    let mut contacts = Contacts::default();
    let mut planner = Vec::with_capacity(scene.ticks as usize);
    let mut ticks = Vec::with_capacity(scene.ticks as usize);
    for tick in 0..scene.ticks {
        if scene.redirect.is_some_and(|event| event.tick == tick) {
            for (a, target) in agents.iter_mut().zip(&scene.agents) {
                a.goal = target.goal;
            }
        }
        commands.fill(Command::default());
        let before = Instant::now();
        plan(tick, &scene.grid, &agents, &mut commands)?;
        planner.push(before.elapsed().as_secs_f64() * 1e3);
        for (id, (c, a)) in commands.iter_mut().zip(&agents).enumerate() {
            if !c.velocity.length_squared().is_finite() {
                return Err(format!("non-finite command at tick {tick}, actor {id}"));
            }
            c.velocity = c.velocity.clamp_length_max(a.kind.speed());
        }
        contacts.residual = physics.step(&scene.grid, &mut agents, &commands);
        ticks.push(before.elapsed().as_secs_f64() * 1e3);
        contacts.accumulated += contacts.residual as u64;
        for (id, a) in agents.iter().enumerate() {
            if !a.pos.is_finite() || !a.heading.is_finite() || !a.velocity.is_finite() {
                return Err(format!("non-finite pose at tick {tick}, actor {id}"));
            }
            contacts.wall_ticks += usize::from(hits_wall(&scene.grid, a));
            tracks[id].sample(tick + 1, &scene.agents[id], a);
        }
        if let Some(out) = replay.as_deref_mut() {
            out.record(tick + 1, &agents, contacts.residual, scene.ticks);
        }
    }
    Ok(Report {
        benchmark: crate::RELEASE,
        order: 0,
        scene: scene.name,
        seed,
        ticks: scene.ticks,
        outcome: summarize(scene, &tracks, contacts),
        planner: Cost::new(planner),
        tick: Cost::new(ticks),
    })
}
