//! Run two linked retail mission starts by default, or one explicitly selected mission.
//! --require-victory also requires the simulation to report a local win.
//! GEN_CAMPAIGN_HOST_SAFE=1 runs only a non-campaign map smoke check.

use generals_main::golden_campaign::{
    DEFAULT_CAMPAIGN_FRAME_ADVANCE, format_campaign_report, prefer_retail_campaign_load,
    run_campaign_opening_route, run_golden_campaign_ex,
};

fn main() -> generals_sim::GameLogicResult<()> {
    env_logger::init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "Usage: golden_campaign_gate [--map NAME_OR_PATH] [--frames N] [--require-victory] [--require-caption]"
        );
        println!(
            "Default runs two linked retail mission starts, {DEFAULT_CAMPAIGN_FRAME_ADVANCE} frames each."
        );
        println!("--map, --require-victory or --require-caption targets one mission.");
        println!("--require-victory requires an observed local win.");
        println!("Default prefers retail MD_*/GC_* load; GEN_CAMPAIGN_HOST_SAFE=1 for host-safe.");
        return Ok(());
    }

    let mut map: Option<String> = None;
    let mut frames = DEFAULT_CAMPAIGN_FRAME_ADVANCE;
    let mut require_victory = false;
    let mut require_caption = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--require-caption" => {
                require_caption = true;
                i += 1;
            }
            "--require-victory" => {
                require_victory = true;
                i += 1;
            }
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
    if (require_caption || require_victory) && !require_retail {
        eprintln!("Caption and victory checks require retail campaign mode");
        std::process::exit(2);
    }
    let linked = require_retail && map.is_none() && !require_caption && !require_victory;
    let results = if linked {
        Vec::from(run_campaign_opening_route(frames)?)
    } else {
        vec![run_golden_campaign_ex(
            map.as_deref(),
            frames,
            require_retail,
        )?]
    };
    for result in &results {
        println!("{}", format_campaign_report(result));

        let retail_start_ok = result.retail_campaign_map_loaded
            && result.campaign_sit_through_ok
            && result.mission_scripts_installed_count > 0
            && result.frames_advanced >= result.frames_requested;
        let passed = if require_retail {
            result.campaign_playable_claim
                && result.status == "success"
                && retail_start_ok
                && (!require_caption || result.first_caption_frame.is_some())
                && (!require_victory || result.local_victory_observed)
        } else {
            result.single_player && result.host_map_loaded && result.frames_advanced > 0
        };
        if passed {
            // A linked run reports PASS only after both worlds meet the gate.
            if linked {
                continue;
            }
            println!(
                "golden_campaign_gate: PASS mode={} retail_campaign_map_loaded={} scripts={} scripts_installed={} objectives={} from_campaign={} frames={}",
                if require_victory {
                    "retail-win"
                } else if require_caption {
                    "retail-caption"
                } else if require_retail {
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
            continue;
        }

        eprintln!(
            "golden_campaign_gate: FAIL require_victory={require_victory} require_retail={} retail_start_ok={} claim={} status={} started={} scripts_tick={} victory_eval={} frames={}",
            require_retail,
            retail_start_ok,
            result.campaign_playable_claim,
            result.status,
            result.campaign_started,
            result.scripts_tick_ok,
            result.victory_eval_ok,
            result.frames_advanced
        );
        std::process::exit(1);
    }
    if linked {
        println!(
            "golden_campaign_gate: PASS mode=retail-linked {} -> {} ({} frames each)",
            results[0].mission_id, results[1].mission_id, frames
        );
    }
    Ok(())
}
