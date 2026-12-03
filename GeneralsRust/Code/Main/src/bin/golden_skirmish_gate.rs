use generals_main::golden_skirmish::{format_golden_report, run_golden_skirmish};

fn main() -> generals_sim::GameLogicResult<()> {
    env_logger::init();
    // Gate default: GameWorld damage last-writer for HP (opt out DAMAGE_AUTHORITY=0).

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut map = None;
    let mut frames = 30u32;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--map" if i + 1 < args.len() => {
                map = Some(args[i + 1].clone());
                i += 2;
            }
            "--frames" if i + 1 < args.len() => {
                frames = args[i + 1].parse().unwrap_or(30);
                i += 2;
            }
            "--help" | "-h" => {
                println!("Usage: golden_skirmish_gate [--map PATH] [--frames N]");
                return Ok(());
            }
            other => {
                eprintln!("unknown arg {other}");
                std::process::exit(2);
            }
        }
    }
    let result = run_golden_skirmish(map.as_deref(), frames)?;
    println!("{}", format_golden_report(&result));
    // Full vertical-slice gate: config, frames, all gameplay steps, victory, save/load.
    // Map present: main combat on map armies — synthetic_combat=false,
    // map_host_playable_ok=true, playable_claim always false.
    // Map absent: the slice does not run (status=no_map, every step false,
    // synthetic_combat=true, map_host_ok=false), so the gate fails closed —
    // C++ has no map-less skirmish.
    let map_same_world_ok = !result.map_loaded
        || (result.map_combat_ok
            && result.same_world_production_ok
            && result.same_world_victory_ok
            && result.players_preserved_on_load);
    let combat_claim_ok = if result.map_loaded {
        !result.synthetic_combat && result.map_host_playable_ok && !result.playable_claim
    } else {
        result.synthetic_combat && !result.map_host_playable_ok && !result.playable_claim
    };
    // Map path: also require pure-march combat honesty (no teleport pull residual).
    let map_combat_honesty_ok =
        !result.map_loaded || (result.combat_no_teleport_ok && result.combat_realistic_speed_ok);
    let pass = result.config_applied
        && result.frames_advanced > 0
        && result.moved_units
        && result.gathered
        && result.constructed
        && result.produced
        && result.upgraded
        && result.fought
        // Wave 451: map path does not require mop-up wipe `victory`; same-world
        // combat victory residual is the honesty signal. No map: victory is false.
        && (if result.map_loaded {
            result.same_world_victory_ok
        } else {
            result.victory
        })
        && result.save_load_ok
        && result.status == "success"
        && !result.ai_disabled_for_slice
        && combat_claim_ok
        && result.ai_structure_templates_retained
        && map_same_world_ok
        && map_combat_honesty_ok;
    if pass {
        println!(
            "golden_skirmish_gate: PASS (AI on; map_loaded={} synthetic_combat={} playable_claim={} map_host_ok={}; ai_templates_retained=true; map_same_world_prod={} map_same_world_victory={} retail_prod={} retail_gather={} combat_no_teleport={} combat_realistic_speed={} combat_store_damage={})",
            result.map_loaded,
            result.synthetic_combat,
            result.playable_claim,
            result.map_host_playable_ok,
            result.same_world_production_ok,
            result.same_world_victory_ok,
            result.retail_production_chain_ok,
            result.retail_gather_ok,
            result.combat_no_teleport_ok,
            result.combat_realistic_speed_ok,
            result.combat_store_damage_ok
        );
        // Honesty residual only — does not fail the gate.
        if result.map_loaded && !result.combat_no_teleport_ok {
            eprintln!(
                "golden_skirmish_gate: residual combat_no_teleport_ok=false (set_position range pull still used on map path)"
            );
        }
        if result.map_loaded && !result.combat_realistic_speed_ok {
            eprintln!(
                "golden_skirmish_gate: residual combat_realistic_speed_ok=false (slice march speed above retail ~20)"
            );
        }
        if result.map_loaded && !result.combat_store_damage_ok {
            eprintln!(
                "golden_skirmish_gate: residual combat_store_damage_ok=false (slice damage floor above WeaponStore)"
            );
        }
        std::process::exit(0);
    }
    eprintln!(
        "golden_skirmish_gate: FAIL victory={} save_load={} status={} ai_off={} synthetic={} playable_claim={} map_host_ok={} ai_templates_retained={} map_combat={} same_world_prod={} same_world_victory={} players_preserved={} retail_prod={} retail_gather={} combat_no_teleport={} combat_realistic_speed={} combat_store_damage={} map_loaded={}",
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
        result.combat_realistic_speed_ok,
        result.combat_store_damage_ok,
        result.map_loaded
    );
    std::process::exit(1)
}
