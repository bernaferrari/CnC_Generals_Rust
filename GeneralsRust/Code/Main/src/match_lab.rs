//! Match lab: whole skirmishes the computer plays against itself, no graphics,
//! faster than real time.
//!
//! It answers what a spectator would ask: do both sides grow, spend their
//! money, meet and finish, and what does a tick of a real match cost.
//! `match_lab [minutes] [seeds]` plays every pairing at once.

use crate::game_logic::{GameLogic, KindOf};
use crate::parallel_harness::{HARNESS_THREAD_STACK, RetailWorldDefinitions, panic_message};
use crate::skirmish_config::{SkirmishPlayerTemplateSelection, apply_skirmish_config};
use std::fmt::Write;
use std::time::Instant;

const PAIRS: &[(&str, &str)] =
    &[("America", "GLA"), ("China", "America"), ("GLA", "China")];
const MAP: &str = "Maps/TournamentA/TournamentA.map";
const TICKS_PER_MINUTE: u32 = 30 * 60;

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

fn play(definitions: &RetailWorldDefinitions, map: &str, pair: (&str, &str), seed: u32, minutes: u32) -> Result<String, String> {
    let mut config = definitions.skirmish_config(map);
    config.random_seed = seed;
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
    world.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
    let mut players: Vec<_> = world.get_players().values()
        .filter(|p| pair.0 == p.name || pair.1 == p.name).map(|p| (p.id, p.name.clone())).collect();
    players.sort();
    let tag = format!("{}{}{seed}", &pair.0[..1], &pair.1[..1]);
    let plans = std::env::var("LAB_PLANS").is_ok();
    // `LAB_WATCH=id,from,to` follows one unit tick by tick.
    let watch = std::env::var("LAB_WATCH").ok().and_then(|w| {
        let n: Vec<u32> = w.split(',').filter_map(|n| n.parse().ok()).collect();
        (n.len() == 3).then(|| (n[0], n[1], n[2]))
    });
    let mut report = format!("{} against {}, seed {seed}\n min side       cash earned bldg dozr  men  veh  air moving  built(b/u) lost(b/u) killed | ms/tick worst objects\n", pair.0, pair.1);
    let (mut spent, mut worst) = (0f64, 0f64);
    let mut purse = [u32::MAX; 2];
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
            let _ = writeln!(report, "{tag} watch {tick} {:?} {:?} at {:.1?} to {:.0?} path {} cur {:?} waits {} queued {} stamp {} blocked {} {} {} max {:.1} yields {:?}", o.ai_state(), o.supply_truck_state, o.get_position(), o.requested_destination,
                o.movement.path.len(), o.movement.path_cursor.current(), o.waiting_for_path, o.queue_for_path_frame, o.path_timestamp, o.is_blocked, o.is_blocked_and_stuck, o.num_frames_blocked, o.cur_max_blocked_speed, o.movement_yield.is_moving_away());
        }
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
        if over.match_over { let _ = writeln!(report, "over: {:?}", over.outcome); }
        // Rows appear as the match goes, so a slow one can be stopped early.
        print!("{}", std::mem::take(&mut report));
        if over.match_over { break; }
    }
    Ok(report)
}

pub fn run(minutes: u32, seeds: u32, map: Option<&str>) -> Result<String, String> {
    let definitions = RetailWorldDefinitions::load().map_err(|e| format!("{e:?}"))?;
    let map = map.unwrap_or(MAP);
    std::thread::scope(|scope| {
        let games: Vec<_> = (0..seeds).flat_map(|seed| PAIRS.iter().map(move |&pair| (seed + 1, pair)))
            .map(|(seed, pair)| {
                let definitions = &definitions;
                std::thread::Builder::new().stack_size(HARNESS_THREAD_STACK)
                    .spawn_scoped(scope, move || play(definitions, map, pair, seed, minutes)).map_err(|e| e.to_string())
            }).collect();
        games.into_iter().map(|game| game?.join().unwrap_or_else(|p| Err(format!("the match crashed: {}", panic_message(&*p))))
            .or_else(|e| Ok(format!("{e}\n")))).collect()
    })
}
