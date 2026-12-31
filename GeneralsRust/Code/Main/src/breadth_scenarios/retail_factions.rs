//! Retail skirmishes with each playable PlayerTemplate in both lobby roles.
use super::{
    BreadthCategoryResult, GameLogic, SkirmishPlayerTemplateSelection, apply_skirmish_config,
};
use crate::match_host::RetailWorldDefinitions;
use crate::parallel_harness::{HARNESS_THREAD_STACK, panic_message};
use game_engine::common::rts::player_template::MAX_MP_STARTING_UNITS;

// The playable roster excludes civilian, observer and the locked Boss persona.
// Keep the expected names independent of the catalog so omissions fail the gate.
const ROSTER: [&str; 12] = [
    "FactionAmerica",
    "FactionChina",
    "FactionGLA",
    "FactionAmericaSuperWeaponGeneral",
    "FactionChinaTankGeneral",
    "FactionGLAToxinGeneral",
    "FactionAmericaLaserGeneral",
    "FactionChinaInfantryGeneral",
    "FactionGLADemolitionGeneral",
    "FactionAmericaAirForceGeneral",
    "FactionChinaNukeGeneral",
    "FactionGLAStealthGeneral",
];

fn check_starters(world: &GameLogic, id: u32, name: &str) -> Result<(), String> {
    let player = world
        .get_player(id)
        .ok_or_else(|| format!("slot {id} missing"))?;
    let template = world
        .resolved_player_template(id)
        .ok_or_else(|| format!("slot {id} lost {name}"))?;
    if template.get_name() != name || !player.is_alive || player.is_human != (id == 0) {
        return Err(format!(
            "slot {id} expected {name}, got {} alive={} human={}",
            template.get_name(),
            player.is_alive,
            player.is_human
        ));
    }
    let mut owned: Vec<_> = world
        .host_objects()
        .registered_values()
        .filter(|obj| obj.owner_player_id == Some(id) && obj.is_alive())
        .map(|obj| obj.get_template().name.as_str())
        .collect();
    let units = (0..MAX_MP_STARTING_UNITS)
        .map(|index| template.get_starting_unit(index as i32))
        .filter(|unit| !unit.is_empty());
    if units.clone().next().is_none() || template.get_starting_building().is_empty() {
        return Err(format!("{name} has no authored starting building or unit"));
    }
    for starter in std::iter::once(template.get_starting_building()).chain(units) {
        let Some(index) = owned
            .iter()
            .position(|actual| actual.eq_ignore_ascii_case(starter))
        else {
            return Err(format!(
                "slot {id} missing live {starter}, remaining owned={owned:?}"
            ));
        };
        owned.swap_remove(index);
    }
    Ok(())
}

fn play(definitions: &RetailWorldDefinitions, map: &str, sides: [&str; 2]) -> Result<u64, String> {
    let path = format!("Maps/{map}/{map}.map");
    let mut world = definitions.boot_skirmish_world()?;
    world.with_own_services_mut(|world| {
        let mut config = definitions.skirmish_config(&path);
        let store = world
            .definitions.player_setup.player_template_definitions
            .as_ref()
            .ok_or("missing PlayerTemplate catalog")?;
        for (slot, name) in config.slots.iter_mut().zip(sides) {
            let index = store
                .find_template_index(name)
                .ok_or_else(|| format!("missing {name}"))?;
            let template = store
                .find_template(name)
                .ok_or_else(|| format!("unresolved {name}"))?;
            slot.player_template = SkirmishPlayerTemplateSelection::Exact {
                template_name: name.into(),
                template_index: i32::try_from(index)
                    .map_err(|_| format!("invalid index for {name}"))?,
            };
            slot.faction = template.get_base_side().into();
            slot.player_name = format!("{name}-{}", slot.slot_index);
        }
        apply_skirmish_config(world, &config)?;
        if !world.load_map(&path) {
            return Err(format!("cannot load {path}"));
        }
        for (id, name) in sides.into_iter().enumerate() {
            check_starters(world, id as u32, name)?;
        }
        // Other map-owned AI players cannot satisfy the opponent's progress check.
        let activity = |world: &GameLogic| {
            world
                .behavior.ai_manager
                .ai_players
                .get(&1)
                .map(|ai| ai.activity_count)
                .ok_or_else(|| "AI slot 1 not registered".to_owned())
        };
        let before = activity(world)?;
        for _ in 0..180 {
            let frame = world.get_frame();
            world.update();
            if world.get_frame() != frame.wrapping_add(1) {
                return Err(format!(
                    "expected one step after frame {frame}, got {}",
                    world.get_frame()
                ));
            }
        }
        if !world.is_host_ai_active(1)
            || world.host_ai_difficulty(1) != Some(crate::ai::AIDifficulty::Medium)
        {
            return Err("slot 1 lost active Medium AI".into());
        }
        let actions = activity(world)?.saturating_sub(before);
        if actions == 0 {
            return Err(format!(
                "no productive AI actions in 180 frames, {:?}",
                world.get_ai_status(1)
            ));
        }
        Ok(actions)
    })
}

/// Exercise all twelve human and AI factions on both maps. A missing install
/// returns an explicit failing result rather than an empty set of successes.
pub fn breadth_retail_factions() -> BreadthCategoryResult {
    let mut result = BreadthCategoryResult {
        category: "retail_factions".into(),
        ok: false,
        detail: String::new(),
    };
    let run = std::thread::Builder::new()
        .stack_size(HARNESS_THREAD_STACK)
        .spawn(|| {
            let definitions =
                RetailWorldDefinitions::load_for_verification().map_err(|e| e.to_string())?;
            let mut failures = Vec::new();
            let mut passed = 0;
            let mut actions = 0;
            for (map, offset) in [("Lone Eagle", 1), ("Tournament Desert", 5)] {
                for (i, human) in ROSTER.into_iter().enumerate() {
                    let ai = ROSTER[(i + offset) % ROSTER.len()];
                    match play(&definitions, map, [human, ai]) {
                        Ok(count) => {
                            passed += 1;
                            actions += count;
                        }
                        Err(reason) => failures.push(format!("{map} {human} vs {ai}: {reason}")),
                    }
                }
            }
            Ok::<_, String>((passed, actions, failures))
        });
    match run
        .map_err(|error| error.to_string())
        .and_then(|thread| thread.join().map_err(|panic| panic_message(&*panic)))
        .and_then(|report| report)
    {
        Ok((passed, actions, failures)) => {
            result.ok = failures.is_empty();
            result.detail =
                format!("{passed}/24 matches passed, 180 frames each, {actions} AI actions");
            for failure in failures {
                result.detail.push_str(&format!("\n  {failure}"));
            }
        }
        Err(reason) => result.detail = reason,
    }
    result
}
