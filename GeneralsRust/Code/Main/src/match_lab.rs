//! Match lab: whole skirmishes the computer plays against itself, no graphics,
//! faster than real time.
//!
//! It answers what a spectator would ask: do both sides grow, spend their
//! money, meet and finish, and what does a tick of a real match cost.
//! `match_lab [minutes] [seeds] [map]` plays every pairing, a few at once, and
//! ends with a tally. Every other seed swaps the two starting places.
//! `LAB_PAIR=AG` plays only one pairing. `LAB_STALLS=1` tells of every unit that
//! stops short of its order and stays there.

use crate::game_logic::{GameLogic, KindOf};
use crate::match_host::RetailWorldDefinitions;
use crate::parallel_harness::{HARNESS_THREAD_STACK, panic_message};
use crate::skirmish_config::{MatchExtras, SkirmishPlayerTemplateSelection, apply_skirmish_config};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::time::Instant;

pub(crate) mod stalls;

const PAIRS: &[(&str, &str)] =
    &[("America", "GLA"), ("China", "America"), ("GLA", "China")];
const MAP: &str = "Maps/TournamentA/TournamentA.map";
const TICKS_PER_MINUTE: u32 = 30 * 60;

/// How one match went, for the tally.
struct Outcome { pair: (&'static str, &'static str), winner: Option<String>, minutes: f64, report: String }

/// What a side raised over the whole match, by name.
#[derive(Default)]
struct Raised { seen: BTreeSet<u32>, units: BTreeMap<String, (u32, u32)>, alive: BTreeMap<u32, Last> }

/// How a unit was last seen, so its loss can be told.
struct Last { name: String, at: glam::Vec3, state: String }

impl Raised {
    fn look(&mut self, world: &GameLogic, player: u32, tag: &str, report: &mut String) {
        let mut alive = BTreeMap::new();
        for o in world.host_objects().registered_values() {
            if o.owner_player_id == Some(player) && o.is_alive() && !o.is_kind_of(KindOf::Projectile) && (o.is_mobile() || o.is_kind_of(KindOf::Structure)) {
                alive.insert(o.id.0, Last { name: o.identity.template_name.clone(), at: o.get_position(), state: format!("{:?}{}", o.ai_state(), if o.is_contained() { " inside" } else { "" }) });
            }
        }
        for (id, last) in &self.alive {
            if alive.contains_key(id) { continue; }
            let mut near: Vec<_> = world.host_objects().registered_values()
                .filter(|o| o.owner_player_id.is_some_and(|p| p != player && p != 0) && o.is_alive() && o.can_attack())
                .map(|o| (o.get_position().distance(last.at) as u32, o.identity.template_name.as_str())).filter(|(far, _)| *far < 400).collect();
            near.sort_unstable();
            let _ = writeln!(report, "{tag} lost at {}s: {} #{id} {} at {:.0},{:.0} near {:?}", world.timing.frame / 30, last.name, last.state, last.at.x, last.at.z, &near[..near.len().min(3)]);
        }
        self.alive = alive;
        for o in world.host_objects().registered_values() {
            if o.owner_player_id != Some(player) || o.is_kind_of(KindOf::Projectile) || !(o.is_mobile() || o.is_kind_of(KindOf::Structure)) || !self.seen.insert(o.id.0) { continue; }
            let entry = self.units.entry(o.identity.template_name.clone()).or_default();
            entry.0 += 1;
            entry.1 = o.thing().template.construction.build_cost.supplies;
        }
    }
}

/// What one side owns at one moment.
#[derive(Default)]
struct Side { cash: u32, buildings: usize, builders: usize, men: usize, vehicles: usize, aircraft: usize, moving: usize }

fn side(world: &GameLogic, player: u32) -> Side {
    let mut side = Side { cash: world.get_player(player).map_or(0, |p| p.resources.supplies), ..Side::default() };
    for o in world.host_objects().registered_values() {
        if o.owner_player_id != Some(player) || !o.is_alive() || o.is_kind_of(KindOf::Projectile) { continue; }
        if o.is_kind_of(KindOf::Structure) { side.buildings += 1; continue; }
        side.moving += usize::from(o.status.moving);
        if o.is_kind_of(KindOf::Dozer) || o.is_kind_of(KindOf::Harvester) { side.builders += 1; }
        else if o.is_kind_of(KindOf::Infantry) { side.men += 1; }
        else if o.is_kind_of(KindOf::Aircraft) { side.aircraft += 1; }
        else if o.is_kind_of(KindOf::Vehicle) { side.vehicles += 1; }
    }
    side
}

fn play(definitions: &RetailWorldDefinitions, map: &str, kind: (&'static str, &'static str), seed: u32, minutes: u32) -> Result<Outcome, String> {
    let pair = if seed.is_multiple_of(2) { (kind.1, kind.0) } else { kind };
    let mut config = definitions.skirmish_config(map);
    config.random_seed = seed;
    // `LAB_EXTRAS=0` plays without air drops and without laying the last bases open.
    let (_, extras) = MatchExtras::unpack(std::env::var("LAB_EXTRAS").ok().and_then(|n| n.parse().ok()).unwrap_or(6));
    config.rules.extras = extras;
    for (slot, faction) in config.slots.iter_mut().zip([pair.0, pair.1]) {
        slot.is_human = false;
        slot.ai_difficulty = Some("Hard".into());
        slot.player_template = SkirmishPlayerTemplateSelection::exact_template_name_in(&format!("Faction{faction}"), &definitions.player_templates);
        slot.faction = if faction == "America" { "USA" } else { faction }.into();
        slot.player_name = faction.into();
    }
    let mut world = definitions.boot_skirmish_world()?;
    world.with_own_services_mut(|world| -> Result<(), String> {
        apply_skirmish_config(world, &config)?;
        if world.load_map(map) { Ok(()) } else { Err(format!("{map} did not load")) }
    })?;
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut players: Vec<_> = world.get_players().values()
        .filter(|p| pair.0 == p.name || pair.1 == p.name).map(|p| (p.id, p.name.clone())).collect();
    players.sort();
    let tag = format!("{}{}{seed}", &kind.0[..1], &kind.1[..1]);
    let plans = std::env::var("LAB_PLANS").is_ok();
    // `LAB_WATCH=id,from,to` follows one unit tick by tick.
    let watch = std::env::var("LAB_WATCH").ok().and_then(|w| {
        let n: Vec<u32> = w.split(',').filter_map(|n| n.parse().ok()).collect();
        (n.len() == 3).then(|| (n[0], n[1], n[2]))
    });
    let mut report = format!("{} against {}, seed {seed}\n min side       cash earned bldg dozr  men  veh  air moving  built(b/u) lost(b/u) killed | ms/tick worst objects\n", pair.0, pair.1);
    let (mut spent, mut worst) = (0f64, 0f64);
    let mut purse = [u32::MAX; 2];
    let mut quiet = String::new();
    let (mut drop_seen, mut cornered) = ((None, None), Vec::new());
    let mut raised = [Raised::default(), Raised::default()];
    let mut outcome = Outcome { pair: kind, winner: None, minutes: f64::from(minutes), report: String::new() };
    let mut stalls = stalls::Stalls::default();
    let tell_stalls = std::env::var("LAB_STALLS").is_ok();
    for tick in 1..=minutes * TICKS_PER_MINUTE {
        let before = Instant::now();
        world.with_own_services_mut(GameLogic::update);
        world.settle_ground_units();
        let ms = before.elapsed().as_secs_f64() * 1e3;
        spent += ms;
        worst = worst.max(ms);
        if plans {
            for (slot, (id, name)) in players.iter().enumerate() {
                let now = world.get_player(*id).map_or(0, |p| p.resources.supplies);
                let gain = now.saturating_sub(purse[slot]);
                if gain >= 1_500 { let _ = writeln!(report, "{tag} {name} gained {gain} in one tick, at tick {tick}"); }
                purse[slot] = now;
            }
        }
        if let Some((id, from, to)) = watch && (from..to).contains(&tick) && let Some(o) = world.host_objects().registered_values().find(|o| o.id.0 == id) {
            let _ = writeln!(report, "{tag} watch {tick} {:?} {:?} at {:.1?} to {:.0?} path {} cur {:?} waits {} queued {} stamp {} blocked {} {} {} max {:.1} yields {:?}", o.ai_state(), o.work.supply.truck_state, o.get_position(), o.motion.navigation.requested_destination,
                o.movement.path.len(), o.movement.path_cursor.current(), o.motion.navigation.waiting_for_path, o.motion.navigation.queue_for_path_frame, o.motion.navigation.path_timestamp, o.motion.blocking.is_blocked, o.motion.blocking.is_blocked_and_stuck, o.motion.blocking.num_frames_blocked, o.motion.blocking.cur_max_blocked_speed, o.motion.movement_yield.is_moving_away());
        }
        if tick % 15 == 0 {
            for ((id, _), raised) in players.iter().zip(&mut raised) { raised.look(&world, *id, if plans { &tag } else { "" }, if plans { &mut report } else { &mut quiet }); quiet.clear(); }
        }
        if tick % 30 == 0 {
            stalls.look(&world, &tag, if tell_stalls { &mut report } else { &mut quiet });
            quiet.clear();
        }
        let drops = &world.logistics.field_operations.air_drops;
        let now = (drops.live.as_ref().map(|d| (std::mem::discriminant(&d.stage), d.holder, d.contested)), drops.last.as_ref().map(|t| t.frame));
        if now != drop_seen {
            if let Some(d) = &drops.live { let _ = writeln!(report, "{tag} drop at {}s: {:?} at {:.0},{:.0} {:?} held by {:?} for {} contested {}", tick / 30, d.prize, d.site.x, d.site.z, d.stage, d.holder, d.held, d.contested); }
            else if let Some(t) = &drops.last { let _ = writeln!(report, "{tag} drop ended at {}s: {:?} by {:?}", tick / 30, t.prize, t.by); }
            drop_seen = now;
        }
        let open: Vec<_> = world.logistics.field_operations.last_bases.cornered().map(|(id, _)| id).collect();
        if open != cornered { let _ = writeln!(report, "{tag} exposed at {}s: {open:?}", tick / 30); cornered = open; }
        let over = world.current_victory_observation();
        if tick % TICKS_PER_MINUTE != 0 && !over.match_over { continue; }
        for (id, name) in &players {
            let s = side(&world, *id);
            let t = world.get_player(*id).map(|p| p.statistics.score.clone()).unwrap_or_default();
            let _ = writeln!(report, "{tag} {:4.1} {name:9} {:6} {:6} {:4} {:4} {:4} {:4} {:4} {:6}  {:4}/{:<4}  {:4}/{:<4} {:5}  | {:6.2} {worst:6.1} {:6}",
                f64::from(tick) / f64::from(TICKS_PER_MINUTE), s.cash, t.get_total_money_earned(), s.buildings, s.builders, s.men, s.vehicles, s.aircraft, s.moving,
                t.get_total_buildings_built(), t.get_total_units_built(), t.get_total_buildings_lost(), t.get_total_units_lost(), t.get_total_units_destroyed(),
                spent / f64::from((tick - 1) % TICKS_PER_MINUTE + 1), world.host_objects().registered_len());
        }
        if plans { for (id, name) in &players { let _ = writeln!(report, "{tag} {name} {}", world.ai_plan_summary(*id)); } }
        (spent, worst) = (0., 0.);
        if over.match_over {
            let left: Vec<_> = players.iter().filter(|(id, _)| world.get_player(*id).is_some_and(|p| p.is_alive)).collect();
            if let [(_, name)] = left[..] { outcome.winner = Some(name.clone()); }
            outcome.minutes = f64::from(tick) / f64::from(TICKS_PER_MINUTE);
            let _ = writeln!(report, "{tag} over: {:?} {:?}", outcome.winner, over.outcome);
        }
        // Rows appear as the match goes, so a slow one can be stopped early.
        print!("{}", std::mem::take(&mut report));
        if over.match_over { break; }
    }
    stalls.finish(&world, &tag, if tell_stalls { &mut outcome.report } else { &mut quiet });
    let _ = writeln!(outcome.report, "{tag} stalls: {}, {}s in all", stalls.count, stalls.seconds);
    for ((_, name), raised) in players.iter().zip(raised) {
        let mut units: Vec<_> = raised.units.into_iter().collect();
        units.sort_by_key(|(name, (count, price))| (std::cmp::Reverse(count * price), name.clone()));
        let list: Vec<_> = units.iter().take(24).map(|(unit, (count, price))| format!("{count} {} ({})", unit.trim_start_matches(name.as_str()), count * price)).collect();
        let _ = writeln!(outcome.report, "{tag} {name} raised: {}", list.join(", "));
    }
    Ok(outcome)
}

pub fn run(minutes: u32, seeds: u32, map: Option<&str>) -> Result<String, String> {
    let definitions = RetailWorldDefinitions::load().map_err(|e| format!("{e:?}"))?;
    let map = map.unwrap_or(MAP);
    let only = std::env::var("LAB_PAIR").ok();
    let games: Vec<_> = (1..=seeds).flat_map(|seed| PAIRS.iter().map(move |&pair| (seed, pair)))
        .filter(|(_, pair)| only.as_ref().is_none_or(|only| *only == format!("{}{}", &pair.0[..1], &pair.1[..1]))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let hands = std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2).max(1)).min(games.len());
    let mut played: Vec<(usize, Result<Outcome, String>)> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..hands).map(|_| {
            let (definitions, games, next) = (&definitions, &games, &next);
            std::thread::Builder::new().stack_size(HARNESS_THREAD_STACK).spawn_scoped(scope, move || {
                let mut played = Vec::new();
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(seed, pair)) = games.get(index) else { return played };
                    let game = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(definitions, map, pair, seed, minutes)))
                        .unwrap_or_else(|p| Err(format!("the match crashed: {}", panic_message(&*p))));
                    played.push((index, game));
                }
            }).map_err(|e| e.to_string())
        }).collect();
        hands.into_iter().filter_map(|hand| hand.ok()?.join().ok()).flatten().collect()
    });
    played.sort_by_key(|(index, _)| *index);
    let mut report = String::new();
    let mut tally: BTreeMap<(&str, &str), (u32, u32, u32, f64)> = BTreeMap::new();
    for (_, game) in played {
        match game {
            Ok(game) => {
                report.push_str(&game.report);
                let t = tally.entry(game.pair).or_default();
                match game.winner.as_deref() {
                    Some(name) if name == game.pair.0 => t.0 += 1,
                    Some(_) => t.1 += 1,
                    None => t.2 += 1,
                }
                t.3 += game.minutes;
            }
            Err(error) => { let _ = writeln!(report, "{error}"); }
        }
    }
    for ((a, b), (first, second, open, minutes)) in tally {
        let _ = writeln!(report, "tally: {a} {first}, {b} {second}, undecided {open}, {:.0} minutes on average", minutes / f64::from(first + second + open));
    }
    Ok(report)
}
