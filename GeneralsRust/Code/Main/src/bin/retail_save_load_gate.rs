//! Gate: retail Lone Eagle save/load round-trip + post-load orders.
use generals_main::executable_smoke::SmokeCommand;
use generals_main::executable_smoke::{
    SmokeOptions, format_executable_smoke_report, run_retail_skirmish_save_load,
};
use std::time::Duration;

fn main() {
    let timeout: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("RETAIL_SAVE_LOAD_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(900);
    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!("retail_save_load_gate: FAIL retail missing (set GENERALS_ASSETS_DIR)");
        std::process::exit(1);
    };
    if options.lone_eagle_map().is_none() {
        eprintln!(
            "retail_save_load_gate: FAIL Lone Eagle missing from the selected retail install"
        );
        std::process::exit(1);
    }
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    eprintln!(
        "retail_save_load_gate: retail={} timeout={}s",
        retail.display(),
        timeout
    );
    let r = run_retail_skirmish_save_load(Duration::from_secs(timeout), &options);
    println!("{}", format_executable_smoke_report(&r));
    if r.status == "binary_missing" {
        eprintln!("retail_save_load_gate: FAIL binary_missing — {}", r.detail);
        std::process::exit(1);
    }
    let empty_units = r.detail.contains("units=0")
        || r.detail.contains("unit count is 0")
        || r.detail.contains("world_restore_fail:unit count");
    let pass = r.executable_host_ok
        && r.reached_ingame
        && r.gameplay_cmd_ok
        && r.accepted.contains(SmokeCommand::Save)
        && r.accepted.contains(SmokeCommand::Load)
        && !empty_units
        && (r.status == "success" || r.status == "success_forced_exit");
    if pass {
        println!(
            "retail_save_load_gate: PASS map={} save={} load={} gameplay={} detail={}",
            r.map_seen, r.accepted.contains(SmokeCommand::Save), r.accepted.contains(SmokeCommand::Load), r.gameplay_cmd_ok, r.detail
        );
        std::process::exit(0);
    }
    eprintln!(
        "retail_save_load_gate: FAIL status={} host_ok={} ingame={} save={} load={} gameplay={} detail={}",
        r.status,
        r.executable_host_ok,
        r.reached_ingame,
        r.accepted.contains(SmokeCommand::Save),
        r.accepted.contains(SmokeCommand::Load),
        r.gameplay_cmd_ok,
        r.detail
    );
    std::process::exit(1);
}
