//! Drive lab: how one unit moves, tick by tick, without graphics.
//!
//! Every scene gives one order the way a player does and measures what the eye
//! would catch: a hull that slides sideways, a heading that twitches, a stop on
//! the way, a jump. `traffic_lab drive [scene]`; `LAB_TRACE=n` prints every
//! n-th tick of the first unit.

use crate::command_executor::CommandExecutor;
use crate::game_logic::{AIState, GameLogic, KindOf, ObjectId};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::fmt::Write;
use std::time::Instant;

const MAP: &str = "Maps/TournamentA/TournamentA.map";
const HZ: f32 = 30.;

#[derive(Clone, Copy)]
enum Job {
    Move([f32; 2]),
    /// A building there, turned by so many degrees.
    Build(&'static str, [f32; 2], f32),
    /// One building, and another as soon as the builder is free.
    Twice(&'static str, [f32; 2], [f32; 2]),
    /// A damaged building stands there.
    Repair(&'static str, [f32; 2]),
    /// To a place behind that many enemy riflemen, who stand around the other point.
    Ram([f32; 2], [f32; 2], usize),
    /// Shoot at an enemy tank there while ten farmers stand around the other point.
    Shoot([f32; 2], [f32; 2]),
    /// The same as a move, with the ruin of a big building on the way.
    Ruin([f32; 2], [f32; 2]),
    /// A shell of so much damage goes off in the middle of them.
    Blast(f32),
}

struct Scene { name: &'static str, side: &'static str, unit: &'static str, count: usize, at: [f32; 2], turn: f32, job: Job, ticks: u32 }

const DOZER: &str = "AmericaVehicleDozer";
const POWER: &str = "AmericaPowerPlant";
const HUT: &str = "GLASupplyStash";

const SCENES: &[Scene] = &[
    Scene { name: "site", side: "America", unit: DOZER, count: 1, at: [900., 1000.], turn: 0., job: Job::Build(POWER, [1200., 1100.], 0.), ticks: 1500 },
    Scene { name: "site-back", side: "America", unit: DOZER, count: 1, at: [1300., 1140.], turn: 0., job: Job::Build(POWER, [1200., 1100.], 30.), ticks: 1300 },
    Scene { name: "site-near", side: "America", unit: DOZER, count: 1, at: [1200., 1040.], turn: 90., job: Job::Build(POWER, [1200., 1100.], -45.), ticks: 1300 },
    Scene { name: "site-on", side: "America", unit: DOZER, count: 1, at: [1200., 1100.], turn: 0., job: Job::Build(POWER, [1210., 1110.], 0.), ticks: 1300 },
    Scene { name: "twice", side: "America", unit: DOZER, count: 1, at: [1050., 1050.], turn: 0., job: Job::Twice(POWER, [1200., 1100.], [1330., 1180.]), ticks: 2300 },
    Scene { name: "mend", side: "America", unit: DOZER, count: 1, at: [1050., 1050.], turn: 0., job: Job::Repair(POWER, [1200., 1100.]), ticks: 1300 },
    Scene { name: "worker", side: "GLA", unit: "GLAInfantryWorker", count: 1, at: [1100., 1050.], turn: 0., job: Job::Build(HUT, [1200., 1100.], 0.), ticks: 1700 },
    Scene { name: "tank", side: "America", unit: "AmericaTankCrusader", count: 1, at: [1000., 1000.], turn: 180., job: Job::Move([1300., 1140.]), ticks: 600 },
    Scene { name: "tank-back", side: "America", unit: "AmericaTankCrusader", count: 1, at: [1200., 1100.], turn: 0., job: Job::Move([1160., 1104.]), ticks: 300 },
    Scene { name: "tanks", side: "America", unit: "AmericaTankCrusader", count: 9, at: [1000., 1000.], turn: 0., job: Job::Move([1300., 1140.]), ticks: 800 },
    Scene { name: "truck", side: "America", unit: "AmericaVehicleHumvee", count: 1, at: [1000., 1000.], turn: 180., job: Job::Move([1300., 1140.]), ticks: 600 },
    Scene { name: "truck-back", side: "America", unit: "AmericaVehicleHumvee", count: 1, at: [1200., 1100.], turn: 0., job: Job::Move([1160., 1104.]), ticks: 400 },
    Scene { name: "trucks", side: "America", unit: "AmericaVehicleHumvee", count: 6, at: [1000., 1000.], turn: 0., job: Job::Move([1300., 1140.]), ticks: 800 },
    Scene { name: "man", side: "America", unit: "AmericaInfantryRanger", count: 1, at: [1100., 1050.], turn: 180., job: Job::Move([1200., 1100.]), ticks: 400 },
    Scene { name: "men", side: "America", unit: "AmericaInfantryRanger", count: 12, at: [1000., 1000.], turn: 0., job: Job::Move([1200., 1100.]), ticks: 900 },
    Scene { name: "ram", side: "America", unit: "AmericaTankCrusader", count: 1, at: [1000., 1000.], turn: 0., job: Job::Ram([1300., 1140.], [1150., 1070.], 16), ticks: 700 },
    Scene { name: "ram-dozer", side: "America", unit: DOZER, count: 1, at: [1000., 1000.], turn: 0., job: Job::Ram([1300., 1140.], [1150., 1070.], 16), ticks: 700 },
    Scene { name: "ram-truck", side: "America", unit: "AmericaVehicleHumvee", count: 1, at: [1000., 1000.], turn: 0., job: Job::Ram([1300., 1140.], [1150., 1070.], 16), ticks: 700 },
    Scene { name: "ruin", side: "America", unit: "AmericaInfantryRanger", count: 6, at: [1000., 1000.], turn: 0., job: Job::Ruin([1200., 1100.], [1100., 1050.]), ticks: 1100 },
    Scene { name: "ruin-tank", side: "America", unit: "AmericaTankCrusader", count: 1, at: [1000., 1000.], turn: 0., job: Job::Ruin([1200., 1100.], [1100., 1050.]), ticks: 700 },
    Scene { name: "blast-100", side: "America", unit: "AmericaInfantryRanger", count: 8, at: [1100., 1050.], turn: 0., job: Job::Blast(130.), ticks: 200 },
    Scene { name: "blast-300", side: "America", unit: "AmericaInfantryRanger", count: 8, at: [1100., 1050.], turn: 0., job: Job::Blast(300.), ticks: 200 },
    Scene { name: "blast-2000", side: "America", unit: "AmericaInfantryRanger", count: 8, at: [1100., 1050.], turn: 0., job: Job::Blast(2000.), ticks: 200 },
    Scene { name: "farmers", side: "America", unit: "AmericaInfantryRanger", count: 5, at: [1050., 1050.], turn: 0., job: Job::Shoot([1160., 1100.], [1110., 1085.]), ticks: 500 },
];

struct Look { at: Vec3, turn: f32, state: AIState }

struct Rider { id: ObjectId, top: f32, looks: Vec<Look> }

/// What one unit's track looks like to somebody watching.
#[derive(Default)]
struct Feel {
    left: Option<u32>, rest: u32, way: f32, turned: f32, on_spot: f32,
    slip: f32, slip_most: f32, jerk: f32, twist: f32, flips: u32, stops: u32, gears: u32, hop: f32,
}

fn unwind(a: f32) -> f32 { (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI }

fn feel(rider: &Rider, from: usize, to: usize) -> Feel {
    let mut f = Feel::default();
    let looks = &rider.looks[from.min(rider.looks.len())..to.min(rider.looks.len())];
    let steps: Vec<_> = looks.windows(2).map(|w| {
        let step = (w[1].at - w[0].at).xz() * HZ;
        let turn = unwind(w[1].turn - w[0].turn);
        let mid = w[0].turn + turn / 2.;
        let nose = Vec2::new(mid.cos(), -mid.sin());
        (step.dot(nose), step.dot(nose.perp()), turn * HZ, w[1].at.y - w[0].at.y)
    }).collect();
    let (mut gear, mut lock, mut since, mut standing) = (0f32, 0f32, 0u32, 0u32);
    let mut last_move = 0;
    for (i, &(ahead, aside, turn, rise)) in steps.iter().enumerate() {
        let pace = ahead.hypot(aside);
        let moving = pace > 0.05 * rider.top;
        if pace > 0.5 || turn.abs() > 0.05 { f.left.get_or_insert(i as u32); last_move = i; }
        f.way += pace / HZ;
        f.turned += turn.abs() / HZ;
        if !moving { f.on_spot += turn.abs() / HZ; }
        f.slip += aside.abs() / HZ;
        f.slip_most = f.slip_most.max(aside.abs());
        if i > 0 {
            f.jerk = f.jerk.max((ahead - steps[i - 1].0).abs() / rider.top);
            f.twist = f.twist.max((turn - steps[i - 1].2).abs());
        }
        f.hop = f.hop.max(rise.abs());
        if turn.abs() > 0.15 {
            if lock != 0. && lock != turn.signum() && (i as u32) < since + 15 { f.flips += 1; }
            (lock, since) = (turn.signum(), i as u32);
        }
        if moving {
            if gear != 0. && gear != ahead.signum() { f.gears += 1; }
            if standing > 3 && f.way > 3. { f.stops += 1; }
            (gear, standing) = (ahead.signum(), 0);
        } else { standing += 1; }
    }
    f.rest = last_move as u32;
    f
}

fn line(tag: &str, f: &Feel, straight: f32) -> String {
    format!("{tag:18} off {:3} rest {:4} way {:5.0} ({:.2}) turned {:4.0} on spot {:4.0} slip {:4.1} most {:4.1}/s jerk {:.2} twist {:.2} flips {} stops {} gears {} hop {:.2}\n",
        f.left.unwrap_or(0), f.rest, f.way, f.way / straight.max(1.), f.turned.to_degrees(), f.on_spot.to_degrees(), f.slip, f.slip_most, f.jerk, f.twist, f.flips, f.stops, f.gears, f.hop)
}

fn free(world: &GameLogic, id: ObjectId) -> bool { world.host_object(id).is_some_and(|o| !o.busy(false)) }

pub fn run(only: Option<&str>) -> Result<String, String> {
    let definitions = crate::parallel_harness::RetailWorldDefinitions::load().map_err(|e| format!("{e:?}"))?;
    let mut report = String::new();
    for scene in SCENES.iter().filter(|s| only.is_none_or(|n| n == s.name)) { play(&definitions, scene, &mut report)?; }
    if report.is_empty() { return Err(SCENES.iter().map(|s| s.name).collect::<Vec<_>>().join(" ")); }
    Ok(report)
}

fn play(definitions: &crate::parallel_harness::RetailWorldDefinitions, scene: &Scene, report: &mut String) -> Result<(), String> {
    let mut world = definitions.boot_skirmish_world()?;
    let mut config = definitions.skirmish_config(MAP);
    config.random_seed = 7;
    if let Some(slot) = config.slots.first_mut() {
        slot.player_template = crate::skirmish_config::SkirmishPlayerTemplateSelection::exact_template_name_in(&format!("Faction{}", scene.side), &definitions.player_templates);
        slot.faction = if scene.side == "America" { "USA" } else { scene.side }.into();
    }
    world.with_own_services_mut(|world| -> Result<(), String> {
        crate::skirmish_config::apply_skirmish_config(world, &config)?;
        if !world.load_map(MAP) { return Err(format!("{MAP} did not load")); }
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        Ok(())
    })?;
    let player = world.local_player_id().ok_or("nobody plays")?;
    if let Some(p) = world.get_player_mut(player) { p.resources.supplies = 50_000; }
    crate::fow_rendering::reveal_entire_map_explored_for_player(&mut *world.services.world_services.shroud().lock().map_err(|e| e.to_string())?, player);
    let ground = |world: &GameLogic, at: [f32; 2]| {
        let at = Vec3::new(at[0], 0., at[1]);
        at.with_y(world.terrain_ground_height_at(at).unwrap_or_default())
    };
    let at_ground = |world: &GameLogic, at: Vec2| ground(world, at.into());
    let mut riders = Vec::new();
    let mut wreck = None;
    let mut others: Vec<(ObjectId, Vec3)> = Vec::new();
    world.with_own_services_mut(|world| -> Result<(), String> {
        for i in 0..scene.count {
            let gap = if scene.unit.contains("Infantry") { 9. } else { 26. };
            let off = Vec2::from_angle(i as f32 * 2.4) * gap * (i as f32).sqrt();
            let at = ground(world, [scene.at[0] + off.x, scene.at[1] + off.y]);
            let id = world.create_object_for_player_with_effects(scene.unit, player, at, None, &mut Default::default()).ok_or("the unit was not created")?;
            let (sin, cos) = scene.turn.to_radians().sin_cos();
            world.rotate_owned_pivot_with_effects(id, at + Vec3::new(cos, 0., -sin) * 1000., 10., 0, &mut Default::default());
            let o = world.host_object_mut(id).ok_or("gone")?;
            riders.push(Rider { id, top: o.effective_max_speed(), looks: Vec::new() });
        }
        let foe = world.get_players().iter().filter(|(id, p)| **id != player && p.is_computer()).map(|(id, _)| *id).min();
        let mut crowd = |world: &mut GameLogic, name: &str, owner: Option<u32>, middle: [f32; 2], count: usize, gap: f32| -> Result<(), String> {
            for i in 0..count {
                let off = Vec2::from_angle(i as f32 * 2.4) * gap * (i as f32).sqrt();
                let at = ground(world, [middle[0] + off.x, middle[1] + off.y]);
                let id = match owner {
                    Some(owner) => world.create_object_for_player_with_effects(name, owner, at, None, &mut Default::default()),
                    None => world.create_object(name, crate::game_logic::Team::Neutral, at),
                };
                others.push((id.ok_or("nobody came")?, at));
            }
            Ok(())
        };
        match scene.job {
            Job::Ram(_, at, count) => crowd(world, "GLAInfantryRebel", foe, at, count, 7.)?,
            Job::Shoot(target, at) => {
                crowd(world, "GLATankScorpion", foe, target, 1, 0.)?;
                crowd(world, "AmericanFarmer01", None, at, 10, 8.)?;
            }
            Job::Ruin(_, at) => {
                let at = ground(world, at);
                let house = world.create_object_for_player_with_effects("AmericaCommandCenter", player, at, None, &mut Default::default()).ok_or("no building")?;
                world.lab_demolish(house);
            }
            _ => {}
        }
        if let Job::Repair(name, at) = scene.job {
            let at = ground(world, at);
            let id = world.create_object_for_player_with_effects(name, player, at, None, &mut Default::default()).ok_or("no building")?;
            let o = world.host_object_mut(id).ok_or("gone")?;
            o.active_body_ledger.health.current = o.active_body_ledger.health.maximum * 0.8;
            wreck = Some(id);
        }
        Ok(())
    })?;
    let ids: Vec<_> = riders.iter().map(|r| r.id).collect();
    let trace: Option<u32> = std::env::var("LAB_TRACE").ok().and_then(|n| n.parse().ok());
    let began = Instant::now();
    let (mut arrived, mut done, mut second, mut site) = (None, None, None, None);
    let mut inside = 0;
    const ORDER: u32 = 40;
    for tick in 0..scene.ticks {
        let build = |world: &mut GameLogic, name: &str, at: [f32; 2], turn: f32| -> Result<ObjectId, String> {
            world.with_own_services_mut(|world| {
                // The nearest place that is flat enough.
                let team = world.host_objects().registered_values().find(|o| o.id == ids[0]).map(|o| o.team).ok_or("gone")?;
                let at = (0..400).map(|i| at_ground(world, Vec2::from(at) + Vec2::from_angle(i as f32 * 2.4) * 8. * (i as f32).sqrt()))
                    .find(|p| world.is_location_legal_to_build_for_builder_with_effects(team, *p, name, Some(ids[0]), &mut Default::default()))
                    .ok_or("no room to build")?;
                let result = CommandExecutor::new(world, player).execute_build(&ids, name, at, turn.to_radians());
                world.host_objects().registered_values().find(|o| o.work.construction.builder_id == Some(ids[0]) && o.status.under_construction)
                    .map(|o| o.id).ok_or_else(|| format!("{name} was refused: {result:?}"))
            })
        };
        if tick == ORDER {
            match scene.job {
                Job::Shoot(..) => world.with_own_services_mut(|world| {
                    let _ = CommandExecutor::new(world, player).execute_attack(&ids, others[0].0);
                }),
                Job::Blast(damage) => world.with_own_services_mut(|world| {
                    let at = ground(world, scene.at) + Vec3::new(3., 0., 2.);
                    world.lab_blast(at, damage);
                }),
                Job::Move(to) | Job::Ram(to, ..) | Job::Ruin(to, _) => world.with_own_services_mut(|world| {
                    let to = ground(world, to);
                    let _ = CommandExecutor::new(world, player).execute_move(&ids, to);
                }),
                Job::Build(name, at, turn) => site = Some(build(&mut world, name, at, turn)?),
                Job::Twice(name, at, _) => site = Some(build(&mut world, name, at, 0.)?),
                Job::Repair(..) => {
                    site = wreck;
                    world.with_own_services_mut(|world| world.dozer_new_task_repair(ids[0], wreck.unwrap_or(ids[0])).map_err(|e| format!("{e:?}")))?;
                }
            }
        }
        if let (Job::Twice(name, _, next), Some(_), None) = (scene.job, done, second) && free(&world, ids[0]) {
            build(&mut world, name, next, 0.)?;
            second = Some(tick);
        }
        world.with_own_services_mut(GameLogic::update);
        world.settle_ground_units();
        for r in &mut riders {
            let Some(o) = world.host_object(r.id) else { continue };
            // The axle that does not slide: wheels turn about it, not the middle.
            let at = o.get_position();
            let lever = o.motion.locomotor.turn_pivot_offset * o.geometry_info().bounding_circle_radius();
            let (sin, cos) = o.get_orientation().sin_cos();
            r.looks.push(Look { at: at + Vec3::new(cos, 0., -sin) * lever, turn: o.get_orientation(), state: o.ai_state() });
        }
        let Some(o) = world.host_object(ids[0]) else { continue };
        if let Some(house) = site.and_then(|id| world.host_object(id)) {
            let working = house.work.construction.percent > 0. && house.status.under_construction || house.active_body_ledger.health.current > 0.801 * house.active_body_ledger.health.maximum;
            if arrived.is_none() && working && tick > ORDER { arrived = Some(tick - ORDER); }
            let whole = if wreck.is_some() { house.active_body_ledger.health.current >= house.active_body_ledger.health.maximum } else { !house.status.under_construction };
            if done.is_none() && whole { done = Some(tick - ORDER); }
            // How deep the hull stands in the walls.
            let (shape, me) = (house.geometry_info(), o.geometry_info());
            let nose = Vec2::from_angle(-house.get_orientation());
            let off = (o.get_position() - house.get_position()).xz();
            let out = (Vec2::new(off.dot(nose).abs(), off.dot(nose.perp()).abs()) - Vec2::new(shape.major_radius, shape.minor_radius)).max(Vec2::ZERO).length();
            if arrived.is_some() && done.is_none() && out < 0.8 * me.minor_radius { inside += 1; }
        }
        if let (Some(n), [.., a, b]) = (trace, &riders[0].looks[..]) && tick % n.max(1) == 0 && tick + 5 >= ORDER {
            let step = (b.at - a.at).xz() * HZ;
            let nose = Vec2::new(b.turn.cos(), -b.turn.sin());
            eprintln!("{tick:4} at {:7.1} {:7.1} y {:5.2} turn {:6.1} rate {:5.2} ahead {:5.1} aside {:5.1} {:?} task {:?} next {:?} of {}", b.at.x, b.at.z, b.at.y, b.turn.to_degrees().rem_euclid(360.),
                unwind(b.turn - a.turn) * HZ, step.dot(nose), step.dot(nose.perp()), b.state, o.work.dozer_tasks.build_sub_task, o.movement.target_position.map(|p| p.xz().round()), o.movement.path.len());
        }
    }
    let cost = began.elapsed().as_secs_f64() * 1e3 / f64::from(scene.ticks);
    let start = ORDER as usize;
    let end = arrived.map_or(usize::MAX, |t| start + t as usize);
    for r in riders.iter().take(if scene.count > 1 { 3 } else { 1 }) {
        let f = feel(r, start, end);
        let to = r.looks.len().min(end.saturating_add(1)) - 1;
        report.push_str(&line(scene.name, &f, r.looks[start].at.distance(r.looks[to].at)));
    }
    if scene.count > 1 {
        let all: Vec<_> = riders.iter().map(|r| feel(r, start, end)).collect();
        let span = |of: fn(&Feel) -> u32| (all.iter().map(of).min().unwrap_or(0), all.iter().map(of).max().unwrap_or(0));
        let _ = writeln!(report, "   all: off {:?} rest {:?} flips {} stops {} gears {} slip most {:.1}", span(|f| f.left.unwrap_or(0)), span(|f| f.rest),
            all.iter().map(|f| f.flips).sum::<u32>(), all.iter().map(|f| f.stops).sum::<u32>(), all.iter().map(|f| f.gears).sum::<u32>(), all.iter().map(|f| f.slip_most).fold(0., f32::max));
    }
    if let Some(t) = arrived {
        let ready = done.map_or(riders[0].looks.len(), |d| start + d as usize);
        report.push_str(&line("   at work", &feel(&riders[0], end, ready), f32::INFINITY));
        report.push_str(&line("   afterwards", &feel(&riders[0], ready, usize::MAX), f32::INFINITY));
        let _ = writeln!(report, "   work began after {t}, done after {done:?}, next job given {:?} later, in the walls {inside} ticks", second.zip(done).map(|(s, d)| s - ORDER - d));
    }
    if let Job::Ram(..) = scene.job {
        let gone = others.iter().filter(|(id, _)| world.host_object(*id).is_none_or(|o| !o.is_alive())).count();
        let pace = |i: usize| (riders[0].looks[i].at - riders[0].looks[i - 1].at).xz().length() * HZ;
        let near = others.iter().map(|(_, p)| p.xz()).sum::<Vec2>() / others.len() as f32;
        let through: Vec<f32> = (start..riders[0].looks.len()).filter(|&i| riders[0].looks[i].at.xz().distance(near) < 35.).map(pace).collect();
        let _ = writeln!(report, "   {gone} of {} run down, speed in the crowd {:.1} at least and {:.1} on average of {:.0}", others.len(),
            through.iter().copied().fold(f32::INFINITY, f32::min), through.iter().sum::<f32>() / through.len().max(1) as f32, riders[0].top);
    }
    if let Job::Blast(damage) = scene.job {
        let mut up = 0f32;
        let (mut far, mut air) = (0f32, 0);
        for r in &riders {
            let (from, base) = (r.looks[start - 1].at, r.looks[start - 1].at.y);
            up = up.max(r.looks[start..].iter().map(|l| l.at.y - base).fold(0., f32::max));
            far = far.max(r.looks[start..].iter().map(|l| (l.at - from).xz().length()).fold(0., f32::max));
            air = air.max(r.looks[start..].iter().filter(|l| l.at.y - base > 0.3).count());
        }
        let _ = writeln!(report, "   {damage:.0} damage throws men {up:.1} up and {far:.1} far, {air} ticks off the ground");
    }
    if let Job::Ruin(..) = scene.job {
        // How even the pace is once everybody is on the way.
        let least = riders.iter().flat_map(|r| r.looks[start + 40..].windows(2).take(110)).map(|w| (w[1].at - w[0].at).xz().length() * HZ).fold(f32::MAX, f32::min);
        let _ = writeln!(report, "   slowest on the way {least:.1} of {:.1}", riders[0].top);
    }
    if let Job::Shoot(target, _) = scene.job {
        let guns = Vec2::from(scene.at);
        for (what, from) in [("the guns", guns), ("the target", Vec2::from(target))] {
            let mean = |now: bool| others[1..].iter().map(|(id, p)| if now { world.host_object(*id).map_or(*p, |o| o.get_position()) } else { *p }.xz().distance(from)).sum::<f32>() / (others.len() - 1) as f32;
            let _ = writeln!(report, "   farmers {:.0} from {what} before, {:.0} after", mean(false), mean(true));
        }
    }
    let _ = writeln!(report, "   {cost:.2} ms a tick");
    Ok(())
}
