//! Fixed referee. No simulation state is written by the planner.
use crate::{
    Agent, Command, DT, Grid, HZ, Scene,
    physics::{Physics, hits_wall},
    replay::Replay,
};
use glam::Vec2;
use serde::Serialize;
use std::{collections::BTreeMap, time::Instant};
#[cfg(all(feature = "demo", any(test, target_arch = "wasm32")))]
mod demo;
mod diagnostics;
mod mission;
pub use mission::FieldResult;
mod quality;
mod roster;
mod schedule;
mod scoring;
pub use quality::Control;
mod track;
mod transit;
use diagnostics::Diagnostics;
pub use diagnostics::Incident;
use schedule::Schedule;
use track::Track;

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
    pub field: FieldResult,
    pub control: Control,
    pub formations: Vec<Formation>,
    pub safe_arrivals: f32,
    pub worst_formation: f32,
    pub ordered: usize,
    pub parked: usize,
    pub settled: usize,
    pub missed: usize,
    pub settled_20s: usize,
    pub last_arrival_s: Option<f32>,
    pub jam_s_per_unit: f32,
    pub unproductive_s_per_unit: f32,
    pub detour: f32,
    pub turn_deg_per_unit: f32,
    pub overlap_pair_s: f32,
    pub correction_per_unit: f32,
    pub final_overlaps: usize,
    pub parked_peak_mean: f32,
    pub parked_away: usize,
    pub wall_ticks: usize,
    pub jobs_completed: u32,
    pub jobs_per_minute: f32,
    pub jerk_per_unit: f32,
    pub recovery_s: f32,
    pub priority_fraction: f32,
    pub escort_fraction: f32,
    pub on_time_fraction: f32,
    pub incidents: Vec<Incident>,
    pub score: f32,
}

mod cost;
pub use cost::Cost;

#[derive(Serialize, Debug, Default)]
pub struct Resources {
    pub first_tick_memory_bytes: usize,
    pub peak_memory_bytes: usize,
    pub fuel: u64,
    pub peak_tick_fuel: u64,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub objective: crate::Objective,
    // These conditions are known to the referee after play, never to the guest in advance.
    pub redirected: bool,
    pub exposure_zone: bool,
    pub resources: Resources,
    pub benchmark: &'static str,
    pub scene: &'static str,
    pub seed: u64,
    pub order: u64,
    pub ticks: u32,
    pub outcome: Outcome,
    pub planner: Cost,
    pub tick: Cost,
}

#[derive(Default)]
struct Contacts {
    accumulated: u64,
    correction_distance: f64,
    residual: usize,
    wall_ticks: usize,
    near_escort: u64,
    escort_samples: u64,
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
    let mut world = Schedule::new(scene);
    let mut mission = mission::Mission::default();
    let mut transit = transit::Transit::new(scene);
    let mut diagnostics = Diagnostics::default();
    let mut physics = Physics::default();
    let mut tracks: Vec<_> = scene.agents.iter().map(Track::new).collect();
    let mut commands = vec![Command::default(); scene.agents.len()];
    let mut contacts = Contacts::default();
    let mut planner = Vec::with_capacity(scene.ticks as usize);
    let mut ticks = Vec::with_capacity(scene.ticks as usize);
    for tick in 0..scene.ticks {
        world.advance(scene, tick);
        transit.prepare(scene, &mut world);
        commands.fill(Command::default());
        let before = Instant::now();
        plan(tick, &world.grid, &world.agents, &mut commands)?;
        let plan_ms = before.elapsed().as_secs_f64() * 1e3;
        planner.push(plan_ms);

        for (id, (c, a)) in commands.iter_mut().zip(&world.agents).enumerate() {
            if !c.velocity.length_squared().is_finite() {
                return Err(format!("non-finite command at tick {tick}, actor {id}"));
            }
            c.velocity = c.velocity.clamp_length_max(world.grid.speed(a.kind));
        }
        world.apply_authority(scene, &mut commands);
        contacts.residual = physics.step_with_barriers(
            &world.grid,
            world.barriers.as_ref(),
            &mut world.agents,
            &commands,
        );
        let tick_ms = before.elapsed().as_secs_f64() * 1e3;
        ticks.push(tick_ms);
        contacts.correction_distance += physics.correction_distance();
        contacts.accumulated += contacts.residual as u64;
        for (id, a) in world.agents.iter().enumerate() {
            if !a.active() {
                continue;
            }
            if !a.pos.is_finite() || !a.heading.is_finite() || !a.velocity.is_finite() {
                return Err(format!("non-finite pose at tick {tick}, actor {id}"));
            }
            contacts.wall_ticks += usize::from(hits_wall(&world.grid, a));
            tracks[id].pushed += physics.pushes()[id];
            let moving = scene.rules.orders.iter().any(|leg| {
                leg.group == a.group && leg.from != leg.to && (leg.start..leg.end).contains(&tick)
            });
            tracks[id].sample(tick + 1, &scene.agents[id], a, &world.grid, moving);
        }
        transit.observe(scene, &mut world, &mut tracks);
        mission.observe(tick + 1, scene, &world.agents);
        diagnostics.sample(tick + 1, &world.grid, &world.agents, &mut tracks);
        if let Some((guards, leaders, radius)) = scene.rules.escort {
            let done = |group| {
                world
                    .agents
                    .iter()
                    .zip(&tracks)
                    .filter(|(a, _)| a.group == group)
                    .all(|(_, t)| t.still >= HOLD)
            };
            if !done(leaders) {
                for guard in world.agents.iter().filter(|a| a.group == guards) {
                    contacts.escort_samples += 1;
                    contacts.near_escort += u64::from(world.agents.iter().any(|l| {
                        l.group == leaders && l.pos.distance_squared(guard.pos) <= radius * radius
                    }));
                }
            }
        }
        if let Some(out) = replay.as_deref_mut() {
            out.record(
                tick + 1,
                &world.agents,
                contacts.residual,
                scene.ticks,
                &world.grid,
                tick_ms,
                plan_ms,
            );
        }
        if scene.rules.shuttle {
            for ((actor, start), track) in world.agents.iter_mut().zip(&scene.agents).zip(&tracks) {
                if track.still == HOLD {
                    actor.goal = if track.jobs.is_multiple_of(2) {
                        start.goal
                    } else {
                        Some(start.pos)
                    };
                }
            }
        }
    }
    Ok(Report {
        objective: scene.grid.objective,
        redirected: scene.redirect.is_some(),
        exposure_zone: scene.grid.ground.contains(&crate::Ground::Exposed)
            || scene
                .rules
                .ground_changes
                .iter()
                .any(|e| e.ground == crate::Ground::Exposed),
        benchmark: crate::RELEASE,
        resources: Resources::default(),
        order: 0,
        scene: scene.name,
        seed,
        ticks: scene.ticks,
        outcome: scoring::summarize(
            scene,
            &tracks,
            contacts,
            diagnostics.finish(scene.ticks),
            transit.finish(mission.result(scene, &tracks)),
        ),
        planner: Cost::new(planner),
        tick: Cost::new(ticks),
    })
}
