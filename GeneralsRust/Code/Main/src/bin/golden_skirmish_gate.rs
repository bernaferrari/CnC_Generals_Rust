use generals_main::golden_skirmish::{SkirmishContinuation, format_golden_report, run_skirmish_continuation};

fn main() -> generals_sim::GameLogicResult<()> {
    env_logger::init();
    // Gate default: GameWorld damage last-writer for HP (opt out DAMAGE_AUTHORITY=0).

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut continuation = SkirmishContinuation::Uninterrupted;
    let mut map = None;
    let mut frames = 30u32;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--resume" => {
                continuation = SkirmishContinuation::ResumeFile;
                i += 1;
            }
            "--map" if i + 1 < args.len() => {
                map = Some(args[i + 1].clone());
                i += 2;
            }
            "--frames" if i + 1 < args.len() => {
                frames = args[i + 1].parse().unwrap_or(30);
                i += 2;
            }
            "--help" | "-h" => {
                println!("Usage: golden_skirmish_gate [--map PATH] [--frames N] [--resume]");
                return Ok(());
            }
            other => {
                eprintln!("unknown arg {other}");
                std::process::exit(2);
            }
        }
    }
    let result = run_skirmish_continuation(map.as_deref(), frames, continuation)?;
    println!("{}", format_golden_report(&result));
    let pass = result.map_loaded
        && result.config_applied
        && result.frames_advanced > 0
        && result.moved_units
        && result.gathered
        && result.constructed
        && result.produced
        && result.upgraded
        && result.fought
        && result.victory
        && result.save_load_ok
        && result.status == "success"
        && !result.ai_disabled_for_slice
        && !result.synthetic_combat
        && !result.playable_claim
        && result.map_host_playable_ok
        && result.ai_structure_templates_retained
        && result.map_combat_ok
        && result.same_world_production_ok
        && result.same_world_victory_ok
        && result.players_preserved_on_load
        && result.retail_production_chain_ok
        && result.retail_gather_ok
        && result.combat_no_teleport_ok
        && result.combat_no_mopup_ok
        && result.combat_realistic_speed_ok
        && result.combat_store_damage_ok;
    if pass {
        println!(
            "golden_skirmish_gate: PASS (AI on; map_loaded={} synthetic_combat={} playable_claim={} map_host_ok={}; ai_templates_retained=true; map_same_world_prod={} map_same_world_victory={} retail_prod={} retail_gather={} combat_no_teleport={} combat_no_mopup={} combat_realistic_speed={} combat_store_damage={})",
            result.map_loaded,
            result.synthetic_combat,
            result.playable_claim,
            result.map_host_playable_ok,
            result.same_world_production_ok,
            result.same_world_victory_ok,
            result.retail_production_chain_ok,
            result.retail_gather_ok,
            result.combat_no_teleport_ok,
            result.combat_no_mopup_ok,
            result.combat_realistic_speed_ok,
            result.combat_store_damage_ok
        );
        std::process::exit(0);
    }
    eprintln!(
        "golden_skirmish_gate: FAIL victory={} save_load={} status={} ai_off={} synthetic={} playable_claim={} map_host_ok={} ai_templates_retained={} map_combat={} same_world_prod={} same_world_victory={} players_preserved={} retail_prod={} retail_gather={} combat_no_teleport={} combat_no_mopup={} combat_realistic_speed={} combat_store_damage={} map_loaded={}",
        result.victory,
        result.save_load_ok,
        result.status,
        result.ai_disabled_for_slice,
        result.synthetic_combat,
        result.playable_claim,
        result.map_host_playable_ok,
        result.ai_structure_templates_retained,
        result.map_combat_ok,
        result.same_world_production_ok,
        result.same_world_victory_ok,
        result.players_preserved_on_load,
        result.retail_production_chain_ok,
        result.retail_gather_ok,
        result.combat_no_teleport_ok,
        result.combat_no_mopup_ok,
        result.combat_realistic_speed_ok,
        result.combat_store_damage_ok,
        result.map_loaded
    );
    std::process::exit(1)
}
