//! The firing range. Every armed unit in the game's own data gets an order to
//! attack something it can hit, and has to hurt it. A gun that never turns, a
//! launcher that never unpacks or a jet that never takes off shows up here.
use super::*;

const PATIENCE: usize = 60 * HZ;
/// Something on tracks, somebody on foot, something in the air.
const TARGETS: &[&str] = &["GLATankScorpion", "GLAInfantryRebel", "ChinaVehicleHelix"];

/// With a name, only that unit, told second by second.
pub(super) fn run(definitions: &RetailWorldDefinitions, only: Option<&str>) -> Result<String, String> {
    if let Some(name) = only {
        return Ok(trial(definitions, name, true)?.unwrap_or_else(|| "it hurts".into()));
    }
    let names: Vec<String> = {
        let world = field(definitions)?;
        let mut names: Vec<_> = world.definitions.templates.iter()
            .filter(|(_, t)| t.is_kind_of(KindOf::Vehicle) || t.is_kind_of(KindOf::Infantry) || t.is_kind_of(KindOf::Aircraft))
            // The lab knows retail units; hand-made stand-ins have no data here.
            .filter(|(_, t)| t.modules.receiving_object_definition.is_some() && t.construction.build_cost.supplies > 0 && !t.is_kind_of(KindOf::Projectile))
            .map(|(name, _)| name.clone()).collect();
        names.sort_unstable();
        names
    };
    let lanes = 4;
    let silent: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..lanes).map(|lane| {
            let names = &names;
            scope.spawn(move || -> Result<Vec<String>, String> {
                let mut silent = Vec::new();
                for name in names.iter().skip(lane).step_by(lanes) {
                    if let Some(why) = trial(definitions, name, false)? {
                        silent.push(format!("{name}: {why}"));
                    }
                }
                Ok(silent)
            })
        }).collect();
        runs.into_iter().map(|run| run.join().expect("range lane")).collect::<Result<Vec<_>, _>>()
    })?.concat();
    println!("{}", silent.join("\n"));
    Ok(format!("{} of {} units hurt nothing", silent.len(), names.len()))
}

/// Why this unit hurt nothing, or None if it did or carries no gun.
fn trial(definitions: &RetailWorldDefinitions, name: &str, tell: bool) -> Result<Option<String>, String> {
    let mut last = Some("takes no aim at anything".to_owned());
    for target in TARGETS {
        let mut world = field(definitions)?;
        let (player, foe) = participants(&world)?;
        // Nobody orders the targets about.
        world.set_ai_active(foe, false);
        let mut place = |name: &str, owner, x: f32| {
            let mut spot = Vec3::new(x, 0., 1100.);
            spot.y = world.terrain_ground_height_at(spot).unwrap_or_default();
            // Aircraft meet in the air, with room to get up to speed.
            if world.definitions.templates.get(name).is_some_and(|t| t.is_kind_of(KindOf::Aircraft)) {
                spot.y += 100.;
                spot.x -= if owner == player { 500. } else { 0. };
            }
            world.with_own_services_mut(|w| w.create_object_for_player_with_effects(name, owner, spot, None, &mut Default::default()))
        };
        let Some(id) = place(name, player, 1000.) else { return Ok(Some("cannot be made".into())) };
        let foe_id = place(target, foe, 1260.).ok_or_else(|| format!("no {target}"))?;
        let Some(unit) = world.host_object(id) else { return Ok(None) };
        if unit.armament.weapon.is_none() && unit.armament.secondary_weapon.is_none() && unit.armament.tertiary_weapon.is_none() {
            return Ok(None);
        }
        if let Some(foe) = world.host_object_mut(foe_id) {
            foe.status.weapons_jammed = true;
            foe.status.disabled_held = true;
        }
        let health = |world: &GameLogic| world.host_object(foe_id).filter(|o| o.is_alive()).map_or(0., |o| o.active_body_ledger.health.current);
        world.with_own_services_mut(GameLogic::update);
        let before = health(&world);
        let _ = world.with_own_services_mut(|w| CommandExecutor::new(w, player).execute_attack(&[id], foe_id));
        for tick in 0..PATIENCE {
            world.with_own_services_mut(GameLogic::update);
            if tell && tick % HZ == 0 && let Some(o) = world.host_object(id) {
                println!("{target} {:.0} | {}", health(&world), crate::match_lab::stalls::describe(&world, o));
            }
            if health(&world) < before {
                return Ok(None);
            }
            // Nothing it could aim at.
            if tick == HZ && world.host_object(id).is_some_and(|o| o.targeting.target.is_none() && o.ai_state() == AIState::Idle) {
                break;
            }
        }
        if world.host_object(id).is_some_and(|o| o.targeting.target.is_some() || o.ai_state() != AIState::Idle) {
            last = world.host_object(id).map(|o| crate::match_lab::stalls::describe(&world, o));
        }
    }
    Ok(last)
}
