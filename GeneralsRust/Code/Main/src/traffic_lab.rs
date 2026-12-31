//! Movement lab: real units on a real map, no graphics, faster than real time.
//!
//! Every scene gives orders the way a player does and reports what a player
//! would notice: how long until everybody stands, who stood in a jam, what
//! drove through what, how much of the way was wasted, and the cost.
//! `traffic_lab <scene> [picture.png]`; without a scene it lists them.
//! `traffic_lab --check` checks every ordinary order, including reinforcements,
//! against arrival, jam, detour, overlap and p95 tick budgets. Use --budget
//! to check the 1,000-unit mixed crossing for arrival, congestion, overlap
//! during travel, final separation and the same p95 target
//! (one logic tick, or LAB_MAX_P95_MS on a calibrated runner). Use
//! --stress to report all three mass crossings,
//! thousand-outbound, thousand-return and thousand-staggered to isolate
//! each stream and separate departures without changing the scored run,
//! thousand-return-clear to compare the return trip on open ground,
//! --battle [n] for two armies of n units fighting each other,
//! --arsenal [unit] to have every armed unit hurt something on a firing range,
//! --falls [name] to shoot buildings down and see whether they fall as foretold,
//! or --pileup for 1,000 to 2,000 infantry spawned on the exact same point.

use crate::command_executor::CommandExecutor;
use crate::game_logic::{AIState, GameLogic, KindOf, ObjectId};
use crate::parallel_harness::RetailWorldDefinitions;
use game_engine::common::fast_hash::FxHashMap;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::time::Instant;

mod arsenal;
mod battle;
mod capture;
pub use capture::export as export_trace;
mod diagnostics;
mod falls;
mod metrics;
mod scenes;
mod timing;

use diagnostics::Diagnostics;
use metrics::FormationGoals;
use scenes::{CROSSINGS, SCENES};

const HZ: usize = generals_sim::time::LOGIC_HZ as usize;
const DEADLINE_TICKS: usize = 20 * HZ;
const MAP: &str = "Maps/TournamentA/TournamentA.map";
const TANK: &str = "AmericaTankCrusader";
const CAR: &str = "AmericaVehicleHumvee";
const MAN: &str = "AmericaInfantryRanger";

/// Name (`-` first: somebody else's), how many, where.
struct Squad(&'static str, usize, [f32; 2]);
/// Tick, squads by index, destination.
struct Order(u32, &'static [usize], [f32; 2]);
/// A wall across the map at this x, with a gap this wide around this z.
struct Gate(f32, f32, f32);
struct Scene {
    name: &'static str,
    squads: &'static [Squad],
    orders: &'static [Order],
    ticks: u32,
    gate: Option<Gate>,
}

struct Actor {
    id: ObjectId,
    man: bool,
    half: Vec2,
    squad: usize,
    goal: Option<Vec2>,
    track: Vec<(Vec2, f32, bool)>,
}

fn tick_budget_ms() -> Result<f64, String> {
    match std::env::var("LAB_MAX_P95_MS") {
        Err(std::env::VarError::NotPresent) => Ok(1000. / HZ as f64),
        value => value
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.)
            .ok_or_else(|| "LAB_MAX_P95_MS must be a positive finite time in milliseconds".into()),
    }
}

pub fn run(name: &str, picture: Option<&str>) -> Result<String, String> {
    // Reuse the parsed retail definitions. Each run still gets a fresh world.
    let definitions =
        RetailWorldDefinitions::load_for_verification().map_err(|e| format!("{e:?}"))?;
    if name == "--pileup" {
        for opposed in [false, true] {
            for count in [1000, 1200, 2000] {
                pileup(&definitions, count, opposed)?;
            }
        }
        return Ok("Pileup contact checks complete.".into());
    }
    if name == "--battle" {
        let each = picture.and_then(|n| n.parse().ok()).unwrap_or(500);
        return battle::run(&definitions, each);
    }
    if name == "--arsenal" {
        return arsenal::run(&definitions, picture);
    }
    if name == "--falls" {
        return falls::run(&definitions, picture);
    }
    if name == "--stress" {
        for scene in CROSSINGS {
            println!("{}", measure(&definitions, scene, None)?.report);
        }
        return Ok("Mass crossings complete.".into());
    }
    if name == "--budget" {
        let budget = tick_budget_ms()?;
        let Measurement {
            report,
            movement_passed,
            p95_ms,
        } = measure(&definitions, &CROSSINGS[0], picture)?;
        if !movement_passed {
            return Err(format!(
                "{report} | mixed crossing missed its movement budget"
            ));
        }
        return if p95_ms <= budget {
            Ok(report)
        } else {
            Err(format!("{report} | exceeds p95 budget of {budget:.2} ms"))
        };
    }
    if name == "--check" {
        let budget = tick_budget_ms()?;
        let mut failed = Vec::new();
        for scene in SCENES {
            let Measurement {
                report,
                movement_passed,
                p95_ms,
            } = measure(&definitions, scene, None)?;
            println!("{report}");
            if !movement_passed || p95_ms > budget {
                failed.push(scene.name);
            }
        }
        return if failed.is_empty() {
            Ok(format!(
                "All formations passed movement checks and p95 <= {budget:.2} ms."
            ))
        } else {
            Err(format!(
                "Movement or p95 ({budget:.2} ms) budget exceeded in {}",
                failed.join(", ")
            ))
        };
    }
    let scene = scenes::all().find(|s| s.name == name).ok_or_else(|| {
        scenes::all().map(|s| s.name).collect::<Vec<_>>().join(" ")
    })?;
    Ok(measure(&definitions, scene, picture)?.report)
}

fn road_weight(name: &str, default: f32) -> Result<f32, String> {
    // A search expands at most 4096 nodes, each with pressure <= 6.
    // A u16-sized price leaves ample room in the u32 path cost for
    // the heuristic, diagonal steps and parked hulls.
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(default),
        value => value
            .ok()
            .and_then(|raw| raw.parse().ok())
            .filter(|value| (0.0..=f32::from(u16::MAX)).contains(value))
            .ok_or_else(|| format!("{name} must be a finite number from 0 to 65535")),
    }
}

fn field(definitions: &RetailWorldDefinitions) -> Result<GameLogic, String> {
    let mut world = definitions.boot_skirmish_world()?;
    world.with_own_services_mut(|world| -> Result<(), String> {
        crate::skirmish_config::apply_skirmish_config(world, &definitions.skirmish_config(MAP))?;
        if !world.load_map(MAP) {
            return Err(format!("{MAP} did not load"));
        }
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        let defaults = world.logistics.field_operations.fieldcraft.experiment;
        world.logistics.field_operations.fieldcraft.experiment = crate::game_logic::fieldcraft::TrafficExperiment {
            lane_strength: road_weight("ROAD_LAB", defaults.lane_strength)?,
            congestion_price: road_weight("ROAD_PRICE", defaults.congestion_price)?,
            rank_by_destination: match std::env::var("RIPPLE_LAB").as_deref() {
                Err(std::env::VarError::NotPresent) => defaults.rank_by_destination,
                Ok("0") => false,
                Ok("1") => true,
                _ => return Err("RIPPLE_LAB must be 0 or 1".into()),
            },
        };
        Ok(())
    })?;
    Ok(world)
}

fn participants(world: &GameLogic) -> Result<(u32, u32), String> {
    let player = world.local_player_id().ok_or("nobody plays")?;
    let foe = world
        .get_players()
        .keys()
        .copied()
        .filter(|&id| {
            id != player
                && world.player_relationship(player, id)
                    == game_engine::common::game_common::Relationship::Enemies
        })
        .min()
        .ok_or("no enemy")?;
    Ok((player, foe))
}

// Stress the actual partition pass without pathfinding, orders or rendering.
// One spawn point makes every pair a potential contact in the same bucket.
fn pileup(definitions: &RetailWorldDefinitions, count: usize, opposed: bool) -> Result<(), String> {
    let mut world = field(definitions)?;
    let (player, foe) = participants(&world)?;
    let mut at = Vec3::new(1200., 0., 1100.);
    at.y = world.terrain_ground_height_at(at).unwrap_or_default();
    let ids = world.with_own_services_mut(|w| {
        (0..count)
            .map(|i| {
                let owner = if opposed && i % 2 == 1 { foe } else { player };
                w.create_object_for_player_with_effects(
                    MAN,
                    owner,
                    at,
                    None,
                    &mut Default::default(),
                )
                .ok_or("missing infantry")
            })
            .collect::<Result<Vec<_>, _>>()
    })?;
    // This benchmark bypasses the normal movement tick which samples
    // terrain support before physical separation.
    for &id in &ids {
        world
            .host_object_mut(id)
            .ok_or("missing infantry")?
            .set_ground_height_residual(at.y, true);
    }
    let before = world.work.tick_work.contacts;
    let start = Instant::now();
    world
        .update_owned_partition_with_effects(&mut Default::default())
        .map_err(|e| format!("{e:?}"))?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let pairs = world.work.tick_work.contacts - before;
    let moved = ids
        .iter()
        .filter(|&&id| {
            world
                .host_object(id)
                .is_some_and(|o| o.get_position().xz().distance_squared(at.xz()) > 0.001)
        })
        .count();
    let label = if opposed { "opposed" } else { "friendly" };
    println!(
        "{label} pileup {count} units, {pairs} contacts including scenery, {moved} separating, {elapsed:.2} ms"
    );
    // A balanced set of simultaneous corrections may cancel on some
    // interior actors. The majority must start separating on the first tick.
    if moved <= count / 2 || pairs > count * 16 {
        return Err("Crowded contact pass stalled or exceeded its linear budget".into());
    }
    Ok(())
}

impl Gate {
    fn install(&self, world: &mut GameLogic) {
        let Gate(x, z, wide) = *self;
        let grid = &mut world.pathfinding_system.grid;
        for i in 0..60 {
            let at = z - 300. + 10. * i as f32 + 5.;
            if (at - z).abs() < wide / 2. {
                continue;
            }
            for deep in [-5., 5.] {
                let cell = grid.world_to_grid(Vec3::new(x + deep, 0., at));
                grid.set_cell_type(
                    cell,
                    generals_sim::pathfinding::PathfindCellType::Impassable,
                );
            }
        }
    }
}

fn spawn_squads(
    world: &mut GameLogic,
    scene: &Scene,
    player: u32,
    foe: u32,
) -> Result<Vec<Actor>, String> {
    let mut actors = Vec::new();
    world.with_own_services_mut(|world| -> Result<(), String> {
        for (squad, &Squad(name, count, at)) in scene.squads.iter().enumerate() {
            let mut gap = 9f32;
            let (name, player) = match name.strip_prefix('-') {
                Some(name) => (name, foe),
                None => (name, player),
            };
            for i in 0..count {
                let at =
                    Vec2::from(at) + Vec2::from_angle(i as f32 * 2.4) * gap * (i as f32).sqrt();
                let mut at = Vec3::new(at.x, 0., at.y);
                at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                let id = world
                    .create_object_for_player_with_effects(
                        name,
                        player,
                        at,
                        None,
                        &mut Default::default(),
                    )
                    .ok_or("the unit was not created")?;
                let o = world.host_object(id).ok_or("gone")?;
                let g = o.geometry_info();
                let man = o.is_kind_of(KindOf::Infantry);
                if !man {
                    gap = g.bounding_circle_radius() * 1.05;
                }
                let half = if man {
                    Vec2::splat(2.5)
                } else {
                    Vec2::new(g.major_radius, g.minor_radius)
                };
                actors.push(Actor {
                    id,
                    man,
                    half,
                    squad,
                    goal: None,
                    track: Vec::with_capacity(scene.ticks as usize),
                });
            }
        }
        Ok(())
    })?;
    Ok(actors)
}

/// Issue the same group command as the player. Only the executor time
/// contributes to the order cost, separately from the world tick.
fn issue_order(
    world: &mut GameLogic,
    player: u32,
    actors: &mut [Actor],
    order: &Order,
    diagnostics: &Diagnostics,
) -> Result<f64, String> {
    let Order(tick, squads, to) = order;
    let group: Vec<_> = actors
        .iter()
        .filter(|a| squads.contains(&a.squad))
        .map(|a| a.id)
        .collect();
    world.with_own_services_mut(|world| {
        let mut to = Vec3::new(to[0], 0., to[1]);
        to.y = world.terrain_ground_height_at(to).unwrap_or_default();
        let before = Instant::now();
        let outcome = CommandExecutor::new(world, player)
            .execute_move(&group, to)
            .map_err(|error| format!("move at tick {tick}: {error:?}"))?;
        if outcome != crate::command_system::CommandResult::Success {
            return Err(format!("move at tick {tick}: {outcome:?}"));
        }
        let elapsed_ms = before.elapsed().as_secs_f64() * 1e3;
        for actor in actors.iter_mut().filter(|a| squads.contains(&a.squad)) {
            actor.goal = world
                .host_object(actor.id)
                .and_then(|o| o.motion.navigation.requested_destination)
                .map(|p| p.xz());
        }
        diagnostics.order(world, &group);
        eprintln!("order for {} took {:.2} ms", group.len(), elapsed_ms);
        Ok(elapsed_ms)
    })
}

#[derive(Default)]
struct Samples {
    tick_ms: Vec<f64>,
    orders_ms: f64,
    waiting_ticks: usize,
    last_wait: u32,
}

impl Samples {
    fn record(
        &mut self,
        tick: u32,
        actors: &mut [Actor],
        world: &GameLogic,
        diagnostics: &Diagnostics,
    ) {
        for actor in actors {
            let Some(unit) = world.host_object(actor.id) else {
                continue;
            };
            if unit.motion.navigation.waiting_for_path {
                self.waiting_ticks += 1;
                self.last_wait = tick;
            }
            diagnostics.sample(world, actor, unit, tick);
            actor.track.push((
                unit.get_position().xz(),
                unit.get_orientation(),
                unit.ai_state() == AIState::Moving,
            ));
        }
    }
}

fn simulate(
    world: &mut GameLogic,
    player: u32,
    scene: &Scene,
    actors: &mut [Actor],
    diagnostics: &Diagnostics,
    mut capture: Option<&mut capture::Capture>,
) -> Result<Samples, String> {
    let mut samples = Samples {
        tick_ms: Vec::with_capacity(scene.ticks as usize),
        ..Samples::default()
    };
    for tick in 0..scene.ticks {
        for order in scene.orders.iter().filter(|order| order.0 == tick) {
            samples.orders_ms += issue_order(world, player, actors, order, diagnostics)?;
        }
        if let Some(trace) = &mut capture {
            trace.observe(tick, world, scene, actors);
        }
        let before = Instant::now();
        world.with_own_services_mut(GameLogic::update);
        world.settle_ground_units();
        samples.tick_ms.push(before.elapsed().as_secs_f64() * 1e3);
        samples.record(tick, actors, world, diagnostics);
    }
    Ok(samples)
}

struct Measurement {
    report: String,
    movement_passed: bool,
    p95_ms: f64,
}

fn measure(
    definitions: &RetailWorldDefinitions,
    scene: &Scene,
    picture: Option<&str>,
) -> Result<Measurement, String> {
    let mut world = field(definitions)?;
    let (player, foe) = participants(&world)?;
    if let Some(gate) = &scene.gate {
        gate.install(&mut world);
    }
    let mut actors = spawn_squads(&mut world, scene, player, foe)?;
    let diagnostics = Diagnostics::from_env();
    let samples = simulate(&mut world, player, scene, &mut actors, &diagnostics, None)?;

    // Casualties have no parking order. Keep opponents in the drawing,
    // but score only the friendly formation through the final tick.
    let friendly_count = actors
        .iter()
        .take_while(|a| !scene.squads[a.squad].0.starts_with('-'))
        .count();
    let (friendly, opponents) = actors.split_at(friendly_count);
    let goals = FormationGoals::at_finish(friendly, &world);
    let result = samples.report(scene, friendly, opponents, &goals, &world);
    diagnostics.finish(&world, scene, &actors, &goals, picture)?;
    Ok(result)
}

#[cfg(test)]
#[test]
#[ignore = "requires retail assets and a calibrated performance runner"]
fn retail_traffic_budget() {
    println!("{}", run("--check", None).unwrap());
}

#[cfg(test)]
#[test]
#[ignore = "requires retail assets and a calibrated performance runner"]
fn retail_mixed_crossing_budget() {
    println!("{}", run("--budget", None).unwrap());
}

#[cfg(test)]
#[test]
#[ignore = "requires retail assets"]
fn retail_pileup_budget() {
    println!("{}", run("--pileup", None).unwrap());
}

#[cfg(test)]
fn verify_formation(name: &str) {
    let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
    let scene = SCENES.iter().find(|s| s.name == name).unwrap();
    let Measurement {
        report,
        movement_passed,
        ..
    } = measure(&definitions, scene, None).unwrap();
    println!("{report}");
    assert!(movement_passed);
}

#[test]
#[ignore = "requires retail assets"]
fn retail_gate_crossing() {
    verify_formation("gate");
}

#[test]
#[ignore = "requires retail assets"]
fn retail_through_crossing() {
    verify_formation("through");
}

#[test]
#[ignore = "requires retail assets"]
fn retail_army_crossing() {
    verify_formation("army");
}

#[test]
#[ignore = "requires retail assets"]
fn retail_nudge_crossing() {
    verify_formation("nudge");
}

#[test]
#[ignore = "requires retail assets"]
fn retail_mind_crossing() {
    verify_formation("mind");
}

#[test]
#[ignore = "requires retail assets"]
fn retail_one_crossing() {
    verify_formation("one");
}
