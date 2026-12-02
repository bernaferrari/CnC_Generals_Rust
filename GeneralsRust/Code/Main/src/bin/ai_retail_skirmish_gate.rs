//! Gate: retail skirmish AI activity + concurrent human move (hq-x1j4u.9.5).
use generals_main::executable_smoke::{
    SmokeOptions, format_executable_smoke_report, run_ai_opponent_skirmish,
};
use std::time::Duration;

fn main() {
    let timeout: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("AI_RETAIL_SKIRMISH_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(900);
    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!("ai_retail_skirmish_gate: FAIL retail missing (set GENERALS_ASSETS_DIR)");
        std::process::exit(1);
    };
    if options.lone_eagle_map().is_none() {
        eprintln!(
            "ai_retail_skirmish_gate: FAIL Lone Eagle missing from the selected retail install"
        );
        std::process::exit(1);
    }
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    eprintln!(
        "ai_retail_skirmish_gate: retail={} timeout={}s",
        retail.display(),
        timeout
    );
    let r = run_ai_opponent_skirmish(Duration::from_secs(timeout), &options);
    println!("{}", format_executable_smoke_report(&r));
    if r.status == "binary_missing" {
        eprintln!(
            "ai_retail_skirmish_gate: FAIL binary_missing — {}",
            r.detail
        );
        std::process::exit(1);
    }
    let pass = r.executable_host_ok
        && r.reached_ingame
        && r.gameplay_cmd_ok
        && (r.status == "success" || r.status == "success_forced_exit");
    if pass {
        println!(
            "ai_retail_skirmish_gate: PASS map={} gameplay={} detail={}",
            r.map_seen, r.gameplay_cmd_ok, r.detail
        );
        std::process::exit(0);
    }
    eprintln!(
        "ai_retail_skirmish_gate: FAIL status={} host_ok={} ingame={} gameplay={} detail={}",
        r.status, r.executable_host_ok, r.reached_ingame, r.gameplay_cmd_ok, r.detail
    );
    std::process::exit(1);
}
