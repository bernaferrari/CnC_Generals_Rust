//! Movement lab: real units on a real map, no graphics, faster than real time.
//!
//! Every scene gives orders the way a player does and reports what a player
//! would notice: how long until everybody stands, who stood in a jam, what
//! drove through what, how much of the way was wasted, and the cost.
//! `traffic_lab <scene> [picture.png]`; without a scene it lists them.
//! `traffic_lab --check` checks every ordinary order, including reinforcements,
//! against arrival, jam, detour, overlap and p95 tick budgets. Use --budget
//! to check the 1,000-unit mixed crossing for arrival, congestion, final
//! separation and the same p95 target
//! (one logic tick, or LAB_MAX_P95_MS on a calibrated runner). Use
//! --stress to report all three mass crossings
//! or --pileup for 1,000 to 2,000 infantry spawned on the exact same point.

use crate::command_executor::CommandExecutor;
use crate::game_logic::{AIState, GameLogic, KindOf, ObjectId};
use glam::{Vec2, Vec3, Vec3Swizzles};
use game_engine::common::fast_hash::FxHashMap;
use std::time::Instant;
use crate::parallel_harness::RetailWorldDefinitions;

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
struct Scene { name: &'static str, squads: &'static [Squad], orders: &'static [Order], ticks: u32, gate: Option<Gate> }

// Same map, simultaneous opposing orders and mix at three scales.
const CROSSINGS: &[Scene] = &[
    Scene { name: "thousand", squads: &[Squad(TANK, 210, [900., 900.]), Squad(TANK, 125, [1500., 1300.]), Squad(CAR, 250, [900., 1400.]), Squad(MAN, 415, [1300., 800.])],
        orders: &[Order(30, &[0, 2, 3], [1450., 1250.]), Order(30, &[1], [950., 950.])], ticks: 900, gate: None },
    Scene { name: "horde", squads: &[Squad(TANK, 250, [900., 900.]), Squad(TANK, 150, [1500., 1300.]), Squad(CAR, 300, [900., 1400.]), Squad(MAN, 500, [1300., 800.])],
        orders: &[Order(30, &[0, 2, 3], [1450., 1250.]), Order(30, &[1], [950., 950.])], ticks: 900, gate: None },
    Scene { name: "legion", squads: &[Squad(TANK, 420, [900., 900.]), Squad(TANK, 250, [1500., 1300.]), Squad(CAR, 500, [900., 1400.]), Squad(MAN, 830, [1300., 800.])],
        orders: &[Order(30, &[0, 2, 3], [1450., 1250.]), Order(30, &[1], [950., 950.])], ticks: 900, gate: None },
];

const SCENES: &[Scene] = &[
    Scene { name: "one", squads: &[Squad(TANK, 1, [1000., 1000.])], orders: &[Order(30, &[0], [1300., 1140.])], ticks: 700, gate: None },
    Scene { name: "tanks", squads: &[Squad(TANK, 20, [1000., 1000.])], orders: &[Order(30, &[0], [1300., 1140.])], ticks: 1100, gate: None },
    Scene { name: "men", squads: &[Squad(MAN, 60, [1000., 1000.])], orders: &[Order(30, &[0], [1300., 1140.])], ticks: 1300, gate: None },
    Scene { name: "army", squads: &[Squad(TANK, 50, [1000., 1000.]), Squad(CAR, 30, [900., 1250.]), Squad(MAN, 60, [1150., 850.])],
        orders: &[Order(30, &[0, 1, 2], [1400., 1200.])], ticks: 1700, gate: None },
    // A tank joins soldiers who already stand there, then five more do.
    Scene { name: "join", squads: &[Squad(MAN, 40, [1300., 1140.]), Squad(TANK, 1, [1100., 1000.]), Squad(TANK, 5, [1000., 1150.])],
        orders: &[Order(30, &[1], [1300., 1140.]), Order(330, &[2], [1300., 1140.])], ticks: 1300, gate: None },
    Scene { name: "swap", squads: &[Squad(TANK, 12, [1000., 1040.]), Squad(TANK, 12, [1300., 1140.])],
        orders: &[Order(30, &[0], [1300., 1140.]), Order(30, &[1], [1000., 1040.])], ticks: 1200, gate: None },
    // Through a parked group to the other side.
    Scene { name: "through", squads: &[Squad(TANK, 25, [1180., 1100.]), Squad(TANK, 8, [980., 1020.]), Squad(MAN, 24, [940., 1080.])],
        orders: &[Order(30, &[1, 2], [1420., 1200.])], ticks: 1500, gate: None },
    // A short step with a mixed crowd, and a change of mind halfway.
    Scene { name: "nudge", squads: &[Squad(TANK, 12, [1200., 1100.]), Squad(MAN, 40, [1230., 1130.])],
        orders: &[Order(30, &[0, 1], [1300., 1140.])], ticks: 1000, gate: None },
    Scene { name: "mind", squads: &[Squad(TANK, 20, [1000., 1000.]), Squad(MAN, 30, [950., 1080.])],
        orders: &[Order(30, &[0, 1], [1350., 1160.]), Order(150, &[0, 1], [950., 1040.])], ticks: 1300, gate: None },
    // One group after the other to the very same spot.
    Scene { name: "pile", squads: &[Squad(TANK, 10, [1000., 1000.]), Squad(CAR, 10, [1000., 1250.]), Squad(MAN, 30, [1250., 950.])],
        orders: &[Order(30, &[0], [1300., 1140.]), Order(200, &[1], [1300., 1140.]), Order(300, &[2], [1300., 1140.])], ticks: 1400, gate: None },
    // Two groups through one gap, one tank wide, from either side.
    Scene { name: "gate", squads: &[Squad(TANK, 6, [980., 1080.]), Squad(TANK, 6, [1300., 1080.]), Squad(MAN, 12, [930., 1080.])],
        orders: &[Order(30, &[0, 2], [1330., 1090.]), Order(30, &[1], [950., 1080.])], ticks: 1800, gate: Some(Gate(1150., 1080., 30.)) },
    // Tanks sent straight through a crowd of enemy soldiers.
    Scene { name: "mow", squads: &[Squad(TANK, 4, [1000., 1080.]), Squad("-GLAInfantryRebel", 20, [1160., 1080.])],
        orders: &[Order(30, &[0], [1350., 1080.])], ticks: 900, gate: None },
    // The same, but they are already shooting at each other.
    Scene { name: "break", squads: &[Squad(TANK, 4, [1000., 1080.]), Squad("-GLAInfantryRebel", 20, [1110., 1080.])],
        orders: &[Order(110, &[0], [1350., 1080.])], ticks: 900, gate: None },
    Scene { name: "duel", squads: &[Squad(TANK, 1, [1040., 1080.]), Squad(TANK, 1, [1260., 1080.])],
        orders: &[Order(30, &[0], [1260., 1080.]), Order(30, &[1], [1040., 1080.])], ticks: 900, gate: Some(Gate(1150., 1080., 30.)) },
];

struct Actor { id: ObjectId, man: bool, half: Vec2, squad: usize, goal: Option<Vec2>, track: Vec<(Vec2, f32, bool)> }

/// How deep two boxes sit in each other. Zero or less: apart.
fn sunk(a: (Vec2, f32, Vec2), b: (Vec2, f32, Vec2)) -> f32 {
    let axes = |turn: f32| { let x = Vec2::new(turn.cos(), -turn.sin()); [x, x.perp()] };
    let (ax, bx) = (axes(a.1), axes(b.1));
    ax.into_iter().chain(bx).map(|n| {
        let span = |axes: [Vec2; 2], half: Vec2| half.x * axes[0].dot(n).abs() + half.y * axes[1].dot(n).abs();
        span(ax, a.2) + span(bx, b.2) - (a.0 - b.0).dot(n).abs()
    }).fold(f32::INFINITY, f32::min)
}

fn tick_budget_ms() -> Result<f64, String> {
    match std::env::var("LAB_MAX_P95_MS") {
        Err(std::env::VarError::NotPresent) => Ok(1000. / 30.),
        value => value.ok().and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.)
            .ok_or_else(|| "LAB_MAX_P95_MS must be a positive finite time in milliseconds".into()),
    }
}

pub fn run(name: &str, picture: Option<&str>) -> Result<String, String> {
    // Reuse the parsed retail definitions. Each run still gets a fresh world.
    let definitions = RetailWorldDefinitions::load_for_verification().map_err(|e| format!("{e:?}"))?;
    if name == "--pileup" {
        for opposed in [false, true] {
            for count in [1000, 1200, 2000] { pileup(&definitions, count, opposed)?; }
        }
        return Ok("Pileup contact checks complete.".into());
    }
    if name == "--stress" {
        for scene in CROSSINGS {
            println!("{}", measure(&definitions, scene, None)?.0);
        }
        return Ok("Mass crossings complete.".into());
    }
    if name == "--budget" {
        let budget = tick_budget_ms()?;
        let (report, passed, p95) = measure(&definitions, &CROSSINGS[0], picture)?;
        if !passed {
            return Err(format!("{report} | mixed crossing missed its movement budget"));
        }
        return if p95 <= budget {
            Ok(report)
        } else {
            Err(format!("{report} | exceeds p95 budget of {budget:.2} ms"))
        };
    }
    if name == "--check" {
        let budget = tick_budget_ms()?;
        let mut failed = Vec::new();
        for scene in SCENES {
            let (report, passed, p95) = measure(&definitions, scene, None)?;
            println!("{report}");
            if !passed || p95 > budget {
                failed.push(scene.name);
            }
        }
        return if failed.is_empty() {
            Ok(format!("All formations passed movement checks and p95 <= {budget:.2} ms."))
        } else {
            Err(format!("Movement or p95 ({budget:.2} ms) budget exceeded in {}", failed.join(", ")))
        };
    }
    let scene = SCENES.iter().chain(CROSSINGS).find(|s| s.name == name)
        .ok_or_else(|| SCENES.iter().chain(CROSSINGS).map(|s| s.name).collect::<Vec<_>>().join(" "))?;
    Ok(measure(&definitions, scene, picture)?.0)
}

fn field(definitions: &RetailWorldDefinitions) -> Result<GameLogic, String> {
    let mut world = definitions.boot_skirmish_world()?;
    world.with_own_services_mut(|world| -> Result<(), String> {
        crate::skirmish_config::apply_skirmish_config(world, &definitions.skirmish_config(MAP))?;
        if !world.load_map(MAP) { return Err(format!("{MAP} did not load")); }
        world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        Ok(())
    })?;
    Ok(world)
}

// Stress the actual partition pass without pathfinding, orders or rendering.
// One spawn point makes every pair a potential contact in the same bucket.
fn pileup(definitions: &RetailWorldDefinitions, count: usize, opposed: bool) -> Result<(), String> {
    let mut world = field(definitions)?;
    let player = world.local_player_id().ok_or("nobody plays")?;
    let foe = world.get_players().keys().copied().filter(|&id| id != player &&
        world.player_relationship(player, id) == game_engine::common::game_common::Relationship::Enemies)
        .min().ok_or("no enemy")?;
    let mut at = Vec3::new(1200., 0., 1100.);
    at.y = world.terrain_ground_height_at(at).unwrap_or_default();
    let ids = world.with_own_services_mut(|w| {
        (0..count).map(|i| {
            let owner = if opposed && i % 2 == 1 { foe } else { player };
            w.create_object_for_player_with_effects(MAN, owner, at, None, &mut Default::default())
                .ok_or("missing infantry")
        }).collect::<Result<Vec<_>, _>>()
    })?;
    // This benchmark bypasses the normal movement tick which samples
    // terrain support before physical separation.
    for &id in &ids {
        world.host_object_mut(id).ok_or("missing infantry")?.set_ground_height_residual(at.y, true);
    }
    let before = world.tick_work.contacts;
    let start = Instant::now();
    world.update_owned_partition_with_effects(&mut Default::default()).map_err(|e| format!("{e:?}"))?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.;
    let pairs = world.tick_work.contacts - before;
    let moved = ids.iter().filter(|&&id| world.host_object(id).is_some_and(|o|
        o.get_position().xz().distance_squared(at.xz()) > 0.001)).count();
    let label = if opposed { "opposed" } else { "friendly" };
    println!("{label} pileup {count} units, {pairs} contacts including scenery, {moved} separating, {elapsed:.2} ms");
    // A balanced set of simultaneous corrections may cancel on some
    // interior actors. The majority must start separating on the first tick.
    if moved <= count / 2 || pairs > count * 16 {
        return Err("Crowded contact pass stalled or exceeded its linear budget".into());
    }
    Ok(())
}

fn measure(definitions: &RetailWorldDefinitions, scene: &Scene, picture: Option<&str>) -> Result<(String, bool, f64), String> {
    let mut world = field(definitions)?;
    let player = world.local_player_id().ok_or("nobody plays")?;
    let foe = world.get_players().keys().copied().filter(|&id| id != player && world.player_relationship(player, id) == game_engine::common::game_common::Relationship::Enemies).min().ok_or("no enemy")?;
    if let Some(Gate(x, z, wide)) = scene.gate {
        let grid = &mut world.pathfinding_system.grid;
        for i in 0..60 {
            let at = z - 300. + 10. * i as f32 + 5.;
            if (at - z).abs() < wide / 2. { continue; }
            for deep in [-5., 5.] {
                let cell = grid.world_to_grid(Vec3::new(x + deep, 0., at));
                grid.set_cell_type(cell, generals_sim::pathfinding::PathfindCellType::Impassable);
            }
        }
    }
    let mut actors = Vec::new();
    world.with_own_services_mut(|world| -> Result<(), String> {
        for (squad, &Squad(name, count, at)) in scene.squads.iter().enumerate() {
            let mut gap = 9f32;
            let (name, player) = match name.strip_prefix('-') {
                Some(name) => (name, foe),
                None => (name, player),
            };
            for i in 0..count {
                let at = Vec2::from(at) + Vec2::from_angle(i as f32 * 2.4) * gap * (i as f32).sqrt();
                let mut at = Vec3::new(at.x, 0., at.y);
                at.y = world.terrain_ground_height_at(at).unwrap_or_default();
                let id = world.create_object_for_player_with_effects(name, player, at, None, &mut Default::default())
                    .ok_or("the unit was not created")?;
                let o = world.host_object(id).ok_or("gone")?;
                let g = o.geometry_info();
                let man = o.is_kind_of(KindOf::Infantry);
                if !man { gap = g.bounding_circle_radius() * 1.05; }
                let half = if man { Vec2::splat(2.5) } else { Vec2::new(g.major_radius, g.minor_radius) };
                actors.push(Actor { id, man, half, squad, goal: None, track: Vec::new() });
            }
        }
        Ok(())
    })?;
    let tail = std::env::var("LAB_TAIL").is_ok();
    let watch: Option<u32> = std::env::var("LAB_WATCH").ok().and_then(|v| v.parse().ok());

    let mut orders_ms = 0.;
    let (mut cost, mut worst) = (0f64, 0f64);
    let (mut waiting, mut last_wait, mut busy) = (0usize, 0u32, Vec::new());
    for tick in 0..scene.ticks {
        for Order(_, squads, to) in scene.orders.iter().filter(|o| o.0 == tick) {
            let group: Vec<_> = actors.iter().filter(|a| squads.contains(&a.squad)).map(|a| a.id).collect();
            world.with_own_services_mut(|world| -> Result<(), String> {
                let mut to = Vec3::new(to[0], 0., to[1]);
                to.y = world.terrain_ground_height_at(to).unwrap_or_default();
                let before = Instant::now();
                let outcome = CommandExecutor::new(world, player).execute_move(&group, to)
                    .map_err(|error| format!("move at tick {tick}: {error:?}"))?;
                if outcome != crate::command_system::CommandResult::Success {
                    return Err(format!("move at tick {tick}: {outcome:?}"));
                }
                let elapsed = before.elapsed().as_secs_f64() * 1e3;
                orders_ms += elapsed;
                for actor in actors.iter_mut().filter(|a| squads.contains(&a.squad)) {
                    actor.goal = world.host_object(actor.id).and_then(|o| o.requested_destination).map(|p| p.xz());
                }
                if tail { for &id in &group {
                    let Some(o) = world.host_object(id) else { continue };
                    if o.ai_state() != AIState::Moving || o.movement.path.is_empty() || o.requested_destination.is_some_and(|p| p.distance(o.get_position()) < 20.) {
                        eprintln!("did not leave: {id:?} {:?} goal {:?} path {} waiting {} queue {} stuck {}", o.ai_state(), o.requested_destination, o.movement.path.len(), o.waiting_for_path, o.queue_for_path_frame, o.is_blocked_and_stuck);
                    }
                } }
                eprintln!("order for {} took {:.2} ms", group.len(), elapsed);
                Ok(())
            })?;
        }
        let before = Instant::now();
        world.with_own_services_mut(GameLogic::update);
        world.settle_ground_units();
        let spent = before.elapsed().as_secs_f64() * 1e3;

        cost += spent;
        worst = worst.max(spent);
        busy.push(spent);
        let idle = actors.iter().filter(|a| world.host_object(a.id).is_some_and(|o| o.waiting_for_path)).count();
        waiting += idle;
        if idle > 0 { last_wait = tick; }
        for a in &mut actors {
            let Some(o) = world.host_object(a.id) else { continue };
            if watch == Some(a.id.0) {
                if tick % 30 == 0 && let Some(to) = o.movement.current_path_position() {
                    let grid = &world.pathfinding_system.grid;
                    let from = o.get_position();
                    let route = o.movement.path.iter_from_raw(o.movement.path_cursor.current())
                        .take(3).map(|(_, n)| n.position.xz().round()).collect::<Vec<_>>();
                    let hits = grid.ground_contact(o, from, to).map(|(p, _)| p.xz());
                    eprintln!("lane {tick} held {} layer {} ground {:?} contact {hits:?} route {route:?}",
                        o.standstill.1, o.pathfind_layer, grid.cell_type(grid.world_to_grid(from)));
                }
                eprintln!("watch {tick} at {:.0?} turn {:.0} speed {:.1} goal {:?} next {:?} of {} away {} {:?} stuck {} blocked {} waiting {} attack-path {}", o.get_position().xz(), o.get_orientation().to_degrees(),
                    o.movement.velocity.xz().length(), o.requested_destination.map(|p| p.xz().round()), o.movement.target_position.map(|p| p.xz().round()), o.movement.path.len(), o.movement_yield.is_moving_away(), o.ai_state(), o.is_blocked_and_stuck, o.num_frames_blocked, o.waiting_for_path, o.is_attack_path);
            }
            if tail && a.track.last().is_some_and(|t| t.2 != (o.ai_state() == AIState::Moving)) {
                eprintln!("{tick} {:?} {:?} at {} goal {:?} path {} away {} waiting {} queue {} source {:?}", a.id, o.ai_state(), o.get_position().xz(),
                    o.requested_destination.map(|p| p.xz()), o.movement.path.len(), o.movement_yield.is_moving_away(), o.waiting_for_path, o.queue_for_path_frame, o.last_command_source);
            }
            a.track.push((o.get_position().xz(), o.get_orientation(), o.ai_state() == AIState::Moving));
        }
    }
    // The quiet quarter says what the work costs, whatever else the machine does.
    let mut spikes: Vec<_> = busy.iter().copied().enumerate().collect();
    spikes.sort_by(|a, b| b.1.total_cmp(&a.1));
    eprintln!("longest: {}", spikes.iter().take(14).map(|(tick, ms)| format!("{tick}={ms:.0}")).collect::<Vec<_>>().join(" "));
    let tail_count = busy.len().min(60);
    let late = busy.iter().rev().take(tail_count).sum::<f64>() / tail_count as f64;
    busy.sort_unstable_by(f64::total_cmp);
    // A hostile casualty has no parking order. Score the entire friendly
    // formation through the final tick, retaining opponents in the drawing.
    let (friendly, opponents) = actors.split_at(actors.iter().position(|a|
        scene.squads[a.squad].0.starts_with('-')).unwrap_or(actors.len()));
    assert!(opponents.iter().all(|a| scene.squads[a.squad].0.starts_with('-')));
    let goals = FormationGoals::at_finish(friendly, &world);
    let (report, passed) = score(scene, friendly, &goals, cost / f64::from(scene.ticks), worst);
    let moving = friendly.iter().filter(|a| a.track.last().is_some_and(|t| t.2)).count();
    let at_twenty = scene.orders[0].0 as usize + 20 * 30 - 1;
    let moving_at_twenty = friendly.iter().filter(|a| a.track.get(at_twenty).is_some_and(|t| t.2)).count();
    let p95 = busy[(busy.len() * 95).div_ceil(100) - 1];
    let report = format!("{report}, p95 {p95:.2}, last 60 {late:.2} | orders {orders_ms:.2} ms | moving {moving} (at 20s {moving_at_twenty}) | quarter {:.2} median {:.2} p99 {:.2} | waited for a route {:.2}s each, last at {:.1}s",
        busy[busy.len() / 4], busy[busy.len() / 2], busy[busy.len() * 99 / 100],
        waiting as f64 / 30. / actors.len() as f64, f64::from(last_wait) / 30.);
    let report = if opponents.is_empty() { report } else {
        let remaining = opponents.iter().filter(|a| world.host_object(a.id).is_some_and(|o| o.is_alive())).count();
        format!("{report} | enemies remaining {remaining}/{}", opponents.len())
    };
    if tail {
        for (squad, s) in scene.squads.iter().enumerate() {
            let of: Vec<_> = actors.iter().filter(|a| a.squad == squad).collect();
            let turned = |a: &Actor| a.track.windows(2).map(|w| { let d = (w[1].1 - w[0].1).abs() % std::f32::consts::TAU; d.min(std::f32::consts::TAU - d) }).sum::<f32>().to_degrees();
            let way = |a: &Actor| a.track.windows(2).map(|w| w[0].0.distance(w[1].0)).sum::<f32>() / a.track[0].0.distance(a.track[a.track.len() - 1].0).max(10.);
            let n = of.len() as f32;
            eprintln!("squad {squad} {}: turned {:.0} way {:.2}", s.0, of.iter().map(|a| turned(a)).sum::<f32>() / n, of.iter().map(|a| way(a)).sum::<f32>() / n);
        }
        for a in &actors {
            let (Some(&(rest, ..)), Some(o)) = (a.track.last(), world.host_object(a.id)) else { continue };
            let last = a.track.iter().rposition(|t| t.0.distance(rest) > 2.).unwrap_or(0);
            let off = goals.distance(a);
            eprintln!("{:?} squad {} settled {last} off {off:.0} at {rest:.0} state {:?} goal {:?} away {}", a.id, a.squad, o.ai_state(), o.requested_destination, o.movement_yield.is_moving_away());
        }
    }
    if let Some(path) = picture {
        let grid = &world.pathfinding_system.grid;
        let blocked = |p: Vec2| !grid.cell_passable_for(grid.world_to_grid(Vec3::new(p.x, 0., p.y)), generals_sim::pathfinding::SURFACE_GROUND, false);
        let goals: Vec<_> = actors.iter().filter_map(|a| Some((a.goal?, a.man))).collect();
        draw(scene, &actors, blocked, &goals, path)?;
    }
    Ok((report, passed, p95))
}

// Members may trade places, but a spot in the opposing column or in a
// superseded order does not count as arriving at this squad's destination.
struct FormationGoals {
    posts: crate::game_logic::fieldcraft::PositionIndex,
    active: FxHashMap<ObjectId, Vec2>,
}

impl FormationGoals {
    fn new(actors: &[Actor]) -> Self {
        let posts = actors.iter().filter_map(|a| {
            let p = a.goal?;
            Some((a.squad as u32, a.id, Vec3::new(p.x, 0., p.y)))
        }).collect::<Vec<_>>().into();
        Self { posts, active: FxHashMap::default() }
    }

    fn at_finish(friendly: &[Actor], world: &GameLogic) -> Self {
        let mut goals = Self::new(friendly);
        // The order may have traded places during the crossing. At the last
        // tick a unit that still has an active formation order must reach its
        // own post. A nearby teammate's slot cannot hide a blocked approach.
        for actor in friendly.iter().filter(|a| a.track.last().is_some_and(|t| t.2)) {
            if let Some(post) = world.host_object(actor.id).and_then(|o| o.requested_destination)
                && world.is_formation_post(actor.id, post)
            {
                goals.active.insert(actor.id, post.xz());
            }
        }
        goals
    }

    fn distance(&self, actor: &Actor) -> f32 {
        let (Some(&(at, ..)), Some(_)) = (actor.track.last(), actor.goal) else {
            return f32::INFINITY;
        };
        if let Some(post) = self.active.get(&actor.id) { return at.distance(*post); }
        self.posts.nearest(actor.squad as u32, at, f32::INFINITY).map_or(f32::INFINITY, |b| b.2)
    }
}

fn overlaps(actors: &[Actor], ticks: usize) -> ([usize; 2], [usize; 2]) {
    let mut clash = [0usize; 2];
    let mut rest = [0usize; 2];
    // Every counted pair contains a vehicle. Insert men first, then
    // query each hull against prior arrivals only. Use the original
    // 50-unit broad phase in both dimensions, including cell boundaries.
    let mut cells = FxHashMap::<(i32, i32), Vec<&Actor>>::default();
    let order: Vec<_> = actors.iter().filter(|a| a.man)
        .chain(actors.iter().filter(|a| !a.man)).collect();
    // Sample at the end of each three-tick window. Even a partial window
    // must score the final pose, and only the ticks actually simulated.
    for start in (0..ticks).step_by(3) {
        let end = (start + 3).min(ticks);
        let t = end - 1;
        for bucket in cells.values_mut() { bucket.clear(); }
        for &a in &order {
            let p = a.track[t];
            let v = (p.0 / 50.).floor();
            let (x, y) = (v.x as i32, v.y as i32);
            if !a.man {
                for j in y-1..=y+1 {
                    for i in x-1..=x+1 {
                        let Some(near) = cells.get(&(i, j)) else { continue };
                        for b in near {
                            let q = b.track[t];
                            if p.0.distance_squared(q.0) > 2500. { continue; }
                            if sunk((p.0, p.1, a.half), (q.0, q.1, b.half)) > 1.5 {
                                clash[usize::from(b.man)] += end - start;
                                if end == ticks {
                                    rest[usize::from(b.man)] += 1;
                                    if std::env::var_os("LAB_TAIL").is_some() {
                                        eprintln!("unresolved overlap {:?} at {:?} with {:?} at {:?}", a.id, p, b.id, q);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            cells.entry((x, y)).or_default().push(a);
        }
    }
    (clash, rest)
}

#[cfg(test)]
#[test]
fn a_waiting_walker_cannot_claim_a_teammates_post() {
    let walker = |id, goal| Actor {
        id: ObjectId(id), man: true, half: Vec2::splat(2.5), squad: 0,
        goal: Some(goal), track: vec![(Vec2::ZERO, 0., id == 1)],
    };
    let assigned = Vec2::new(28., 0.);
    let actors = [walker(1, assigned), walker(2, Vec2::ZERO)];
    let mut goals = FormationGoals::new(&actors);
    goals.active.insert(actors[0].id, assigned);
    assert_eq!(goals.distance(&actors[0]), 28.);
    assert_eq!(goals.distance(&actors[1]), 0.);
}

#[test]
fn spatial_scoring_matches_exhaustive_measurements() {
    // Include a long vertical queue, negative cells, missing orders, and
    // posts belonging to different squads.
    let actors: Vec<_> = (0..160).map(|i| {
        let at = Vec2::new(if i < 75 { -50. } else { (i * 41 % 137) as f32 - 95. },
            (i * 21 % 301) as f32 - 150.);
        let man = i % 3 == 0;
        Actor {
            id: ObjectId(i), man, squad: (i % 4) as usize,
            goal: (i % 11 != 0).then_some(at + Vec2::new(26., 17.)),
            half: if man { Vec2::splat(2.5) } else { Vec2::new(17., 7.) },
            track: (0..7).map(|t| (at + Vec2::X * (t * (i % 7)) as f32, i as f32, true)).collect(),
        }
    }).collect();
    let goals = FormationGoals::new(&actors);
    let (mut clash, mut rest) = ([0; 2], [0; 2]);
    for (i, a) in actors.iter().enumerate() {
        let expected = actors.iter().filter(|b| a.goal.is_some() && b.squad == a.squad)
            .filter_map(|b| b.goal).map(|p| p.distance(a.track[6].0)).fold(f32::INFINITY, f32::min);
        assert_eq!(goals.distance(a), expected);
        for b in &actors[..i] {
            if a.man && b.man { continue; }
            for t in [2, 5, 6] {
                let (p, q) = (a.track[t], b.track[t]);
                if p.0.distance_squared(q.0) <= 2500.
                    && sunk((p.0, p.1, a.half), (q.0, q.1, b.half)) > 1.5 {
                    clash[usize::from(a.man || b.man)] += if t == 6 { 1 } else { 3 };
                    if t == 6 { rest[usize::from(a.man || b.man)] += 1; }
                }
            }
        }
    }
    assert_eq!(overlaps(&actors, 7), (clash, rest));
}

// Time spent waiting and overlap pair-seconds are normalized by group
// size. Catch formations that arrive in time only after a prolonged jam,
// repeatedly passing through each other, or taking a very long detour.
fn within_motion_budget(jam_seconds: f32, detour_ratio: f32, overlap_seconds: f32) -> bool {
    jam_seconds <= 3. && detour_ratio <= 2. && overlap_seconds <= 2.
}

// Simultaneous orders for a thousand mixed units spread across most of the
// map. Check the long tail separately from the strict small-formation gate.
// A missing actor or any unresolved overlap still fails the entire crossing.
fn crossing_arrivals(total: usize, missed: usize, moving: usize, settled_p95: f32) -> bool {
    total > 0 && missed <= total / 50 && moving <= total / 100 && settled_p95 < 20.
}

#[test]
fn a_fast_tick_alone_cannot_pass_a_stranded_crossing() {
    assert!(crossing_arrivals(1000, 0, 0, 15.));
    assert!(!crossing_arrivals(1000, 21, 0, 15.));
    assert!(!crossing_arrivals(1000, 0, 11, 15.));
    assert!(!crossing_arrivals(1000, 0, 0, 20.));
}

fn score(scene: &Scene, actors: &[Actor], goals: &FormationGoals, cost: f64, worst: f64) -> (String, bool) {
    // A missing friendly before the next order is a failed scene, not
    // a reason to index beyond its truncated history while measuring it.
    if actors.is_empty() || actors.iter().any(|a| a.track.len() != scene.ticks as usize) {
        return (format!("{}: missing friendly units or incomplete history", scene.name), false);
    }
    let first = scene.orders[0].0 as usize;
    let mut settled = Vec::new();
    let (mut jam, mut detour, mut ways, mut shoved) = (0usize, 0f32, 0f32, 0f32);
    for a in actors {
        let Some(&(rest, ..)) = a.track.last() else { continue };
        let last = a.track.iter().rposition(|t| t.0.distance(rest) > 2.).map_or(0, |i| i + 1);
        settled.push(last.saturating_sub(first) as f32 / 30.);
        let orders: Vec<_> = scene.orders.iter().filter(|o| o.1.contains(&a.squad)).map(|o| o.0 as usize).collect();
        let way = |from: usize, to: usize| a.track[from..to].windows(2).map(|w| w[0].0.distance(w[1].0)).sum::<f32>();
        if orders.is_empty() { shoved += way(first, a.track.len()); continue; }
        for (i, &from) in orders.iter().enumerate() {
            let to = orders.get(i + 1).copied().unwrap_or(a.track.len());
            detour += way(from, to);
            ways += a.track[from].0.distance(a.track[to - 1].0);
        }
        jam += (first + 45..a.track.len()).filter(|&t| a.track[t].2 && a.track[t].0.distance(a.track[t - 15].0) < 1.).count();
    }
    settled.sort_by(f32::total_cmp);
    let missed = actors.iter().filter(|a| {
        scene.orders.iter().any(|o| o.1.contains(&a.squad))
            && goals.distance(a) >= 2. * a.half.length() + 6.
    }).count();
    let at = |part: f32| settled[((settled.len() - 1) as f32 * part) as usize];
    let ticks = actors.iter().map(|a| a.track.len()).min().unwrap_or(0);
    let mut turned = 0f32;
    let (clash, rest) = overlaps(actors, ticks);
    for a in actors {
        turned += a.track.windows(2).map(|w| { let d = (w[1].1 - w[0].1).abs() % std::f32::consts::TAU; d.min(std::f32::consts::TAU - d) }).sum::<f32>();
    }
    let n = actors.len() as f32;
    // Check unrounded times and every remaining tick. A stranded unit can
    // be perfectly stationary with an outstanding move order.
    let deadline = first + 20 * 30;
    let jam_seconds = jam as f32 / 30. / n;
    let detour_ratio = detour / ways.max(1.);
    let overlap_seconds = (clash[0] + clash[1]) as f32 / 30. / n;
    let passed = rest == [0, 0] && ticks > deadline && if actors.len() >= 1000 {
        let moving = actors.iter().filter(|a| a.track[ticks - 1].2).count();
        crossing_arrivals(actors.len(), missed, moving, at(0.95))
            && jam_seconds <= 3. && detour_ratio <= 2.
    } else {
        missed == 0 && at(1.) < 20.
            && within_motion_budget(jam_seconds, detour_ratio, overlap_seconds)
            && actors.iter().all(|a| a.track[deadline - 1..].iter().all(|t| !t.2))
    };
    let report = format!("{:8} units {:3} missed {:2} | stand after 50% {:5.1}s 95% {:5.1}s all {:5.1}s | jammed {:5.2}s each | way x{:.2} | shoved {:4.1} | turned {:3.0}° | overlap tank-tank {:5.1}s tank-man {:5.1}s, left {}+{} | tick {:.2} ms, worst {:.1}",
        scene.name, actors.len(), missed, at(0.5), at(0.95), at(1.), jam_seconds, detour_ratio, shoved / n,
        turned.to_degrees() / n, clash[0] as f32 / 30., clash[1] as f32 / 30., rest[0], rest[1], cost, worst);
    (report, passed)
}

/// Six moments from above, with the way everyone came.
fn draw(scene: &Scene, actors: &[Actor], blocked: impl Fn(Vec2) -> bool, goals: &[(Vec2, bool)], path: &str) -> Result<(), String> {
    const SIDE: usize = 640;
    let ticks = actors.iter().map(|a| a.track.len()).min().unwrap_or(0);
    let all = || actors.iter().flat_map(|a| a.track.iter().map(|t| t.0));
    let (lo, hi) = (all().fold(Vec2::INFINITY, Vec2::min) - 20., all().fold(Vec2::NEG_INFINITY, Vec2::max) + 20.);
    let scale = SIDE as f32 / (hi - lo).max_element();
    let mut image = image::RgbImage::from_pixel(3 * SIDE as u32, 2 * SIDE as u32, image::Rgb([34, 40, 34]));
    for shot in 0..6 {
        let t = (scene.orders[0].0 as usize + (ticks - scene.orders[0].0 as usize) * [2, 3, 5, 7, 10, 15][shot] / 15).min(ticks) - 1;
        let origin = Vec2::new((shot % 3 * SIDE) as f32, (shot / 3 * SIDE) as f32);
        let mut dot = |p: Vec2, color: [u8; 3]| {
            let p = (p - lo) * scale;
            if p.min_element() < 0. || p.max_element() >= SIDE as f32 - 1. { return; }
            let p = origin + p;
            image.put_pixel(p.x as u32, p.y as u32, image::Rgb(color));
        };
        for i in 0..SIDE * SIDE {
            let p = lo + Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) / scale;
            if blocked(p) { dot(p, [70, 40, 60]); }
        }
        for a in actors {
            for k in 0..=t { dot(a.track[k].0, [62, 74, 60]); }
        }
        for a in actors {
            let (at, turn, moving) = a.track[t];
            let x = Vec2::new(turn.cos(), -turn.sin());
            let hue = [[235, 120, 90], [100, 170, 240], [240, 210, 90]][a.squad % 3];
            let hue = if moving { hue } else { hue.map(|c| (c as f32 * 0.6) as u8) };
            let step = 0.8 / scale;
            let (nx, ny) = ((a.half.x / step).ceil() as i32, (a.half.y / step).ceil() as i32);
            for i in -nx..=nx {
                for j in -ny..=ny {
                    let edge = i.abs() == nx || j.abs() == ny;
                    let nose = i > nx / 2 && j == 0;
                    dot(at + x * i as f32 * step + x.perp() * j as f32 * step, if edge || nose { [20, 20, 20] } else { hue });
                }
            }
        }
        for &(g, man) in goals { for i in 0..9 { dot(g + Vec2::new((i % 3) as f32, (i / 3) as f32) / scale, if man { [90, 255, 120] } else { [255, 255, 255] }); } }
    }
    image.save(path).map_err(|e| e.to_string())
}


#[cfg(test)]
#[test]
fn traffic_checks_reject_jams_detours_and_prolonged_interpenetration() {
    assert!(within_motion_budget(0.2, 1.3, 0.1));
    assert!(!within_motion_budget(4., 1.3, 0.1));
    assert!(!within_motion_budget(0.2, 2.5, 0.1));
    assert!(!within_motion_budget(0.2, 1.3, 3.));
    let actor = Actor { id: ObjectId(1), man: false, half: Vec2::ONE, squad: 0,
        goal: Some(Vec2::ZERO), track: vec![(Vec2::ZERO, 0., false); 3] };
    let actors = [actor];
    let goals = FormationGoals::new(&actors);
    assert!(!score(&SCENES[0], &actors, &goals, 0., 0.).1);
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
    let (report, passed, _) = measure(&definitions, scene, None).unwrap();
    println!("{report}");
    assert!(passed);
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
