//! Gate: retail skirmish select → move → attack (hq-x1j4u.9.3).
use generals_main::executable_smoke::{
    SmokeOptions, format_executable_smoke_report, run_issue_player_orders,
};
use std::time::Duration;

fn main() {
    let timeout: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("PLAYER_ORDERS_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(720);
    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!("player_orders_gate: FAIL retail missing (set GENERALS_ASSETS_DIR)");
        std::process::exit(1);
    };
    if options.lone_eagle_map().is_none() {
        eprintln!("player_orders_gate: FAIL Lone Eagle missing from the selected retail install");
        std::process::exit(1);
    }
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    eprintln!(
        "player_orders_gate: retail={} timeout={}s",
        retail.display(),
        timeout
    );
    let r = run_issue_player_orders(Duration::from_secs(timeout), &options);
    println!("{}", format_executable_smoke_report(&r));
    if r.status == "binary_missing" {
        eprintln!("player_orders_gate: FAIL binary_missing — {}", r.detail);
        std::process::exit(1);
    }
    let pass = r.executable_host_ok
        && r.reached_ingame
        && r.gameplay_cmd_ok
        && (r.status == "success" || r.status == "success_forced_exit");
    if pass {
        println!(
            "player_orders_gate: PASS map={} gameplay={} frames={} status={}",
            r.map_seen, r.gameplay_cmd_ok, r.frames_observed, r.status
        );
        std::process::exit(0);
    }
    eprintln!(
        "player_orders_gate: FAIL status={} host_ok={} ingame={} gameplay={} detail={}",
        r.status, r.executable_host_ok, r.reached_ingame, r.gameplay_cmd_ok, r.detail
    );
    std::process::exit(1);
}
