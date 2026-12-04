//! Gate binary: SinglePlayer campaign residual path.
//!
//! Proves campaign start, mission scripts install/tick, frames advance, victory
//! path, and objectives residual without panicking. Fail-closed honesty:
//! - campaign_startup_ok — the SinglePlayer world advanced with scripts
//! - retail_campaign_map_loaded — full MD_*/GC_* load_map (default when assets present)
//! - objectives_from_campaign — mission objectives wired from CampaignManager
//!
//! Opt-out of retail load: GEN_CAMPAIGN_HOST_SAFE=1 or GEN_CAMPAIGN_FULL_LOAD=0
//!
//! Usage:
//!   golden_campaign_gate [--map NAME] [--frames N]
//!
//! The default gate requires a mounted retail map with installed scripts.
//! The host-safe opt-out accepts smoke coverage without retail content.
//! Exit 1 otherwise.

use generals_main::golden_campaign::{
    DEFAULT_CAMPAIGN_FRAME_ADVANCE, format_campaign_report, prefer_retail_campaign_load,
    run_golden_campaign_ex,
};

fn main() -> generals_sim::GameLogicResult<()> {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Usage: golden_campaign_gate [--map NAME_OR_PATH] [--frames N]");
        println!("SinglePlayer campaign residual: scripts tick + frames + victory + objectives.");
        println!("Default prefers retail MD_*/GC_* load; GEN_CAMPAIGN_HOST_SAFE=1 for host-safe.");
        return Ok(());
    }

    let mut map: Option<String> = None;
    let mut frames = DEFAULT_CAMPAIGN_FRAME_ADVANCE;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--map" if i + 1 < args.len() => {
                map = Some(args[i + 1].clone());
                i += 2;
            }
            "--frames" if i + 1 < args.len() => match args[i + 1].parse::<u32>() {
                Ok(n) if n > 0 => {
                    frames = n;
                    i += 2;
                }
                _ => {
                    eprintln!("invalid --frames value: {}", args[i + 1]);
                    std::process::exit(2);
                }
            },
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let require_retail = prefer_retail_campaign_load();
    let result = run_golden_campaign_ex(map.as_deref(), frames, require_retail)?;
    println!("{}", format_campaign_report(&result));

    let retail_start_ok = result.retail_campaign_map_loaded
        && result.campaign_sit_through_ok
        && result.mission_scripts_installed_count > 0;
    if result.campaign_playable_claim
        && result.status == "success"
        && (!require_retail || retail_start_ok)
    {
        println!(
            "golden_campaign_gate: PASS mode={} retail_campaign_map_loaded={} scripts={} scripts_installed={} objectives={} from_campaign={} frames={}",
            if require_retail {
                "retail-start"
            } else {
                "host-smoke"
            },
            result.retail_campaign_map_loaded,
            result.campaign_script_count,
            result.mission_scripts_installed_count,
            result.objective_count,
            result.objectives_from_campaign,
            result.frames_advanced
        );
        if !result.retail_campaign_map_loaded {
            eprintln!(
                "golden_campaign_gate: residual retail_campaign_map_loaded=false (assets missing or GEN_CAMPAIGN_HOST_SAFE=1 / GEN_CAMPAIGN_FULL_LOAD=0)"
            );
        }
        if !result.victory_rule_applied {
            eprintln!(
                "golden_campaign_gate: residual victory_rule_applied=false (campaign override not observed for host map key)"
            );
        }
        if !result.objectives_from_campaign {
            eprintln!(
                "golden_campaign_gate: residual objectives_from_campaign=false (sample fallback only)"
            );
        }
        if result.retail_campaign_map_loaded
            && result.mission_scripts_installed_count == 0
            && result.campaign_script_count > 0
        {
            eprintln!(
                "golden_campaign_gate: residual mission_scripts_installed_count=0 (decoded {} but not installed into SP lists)",
                result.campaign_script_count
            );
        }
        std::process::exit(0);
    }

    eprintln!(
        "golden_campaign_gate: FAIL require_retail={} retail_start_ok={} claim={} status={} started={} scripts_tick={} victory_eval={} frames={}",
        require_retail,
        retail_start_ok,
        result.campaign_playable_claim,
        result.status,
        result.campaign_started,
        result.scripts_tick_ok,
        result.victory_eval_ok,
        result.frames_advanced
    );
    std::process::exit(1)
}
