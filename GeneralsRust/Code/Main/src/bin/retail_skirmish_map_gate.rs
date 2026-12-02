//! Gate: shell → skirmish start → retail non-shell map InGame (hq-x1j4u.9.2).

use generals_main::executable_smoke::{
    ExecutableSmokeResult, SmokeOptions, format_executable_smoke_report,
    run_load_retail_skirmish_map,
};
use std::time::Duration;

fn main() {
    let timeout_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("RETAIL_SKIRMISH_MAP_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(600);

    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!("retail_skirmish_map_gate: FAIL retail missing (set GENERALS_ASSETS_DIR)");
        std::process::exit(1);
    };
    if options.lone_eagle_map().is_none() {
        eprintln!(
            "retail_skirmish_map_gate: FAIL Lone Eagle missing from the selected retail install"
        );
        std::process::exit(1);
    }
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    eprintln!(
        "retail_skirmish_map_gate: retail={} timeout={}s",
        retail.display(),
        timeout_secs
    );

    let r = run_load_retail_skirmish_map(Duration::from_secs(timeout_secs), &options);
    println!("{}", format_executable_smoke_report(&r));

    if r.status == "binary_missing" {
        eprintln!(
            "retail_skirmish_map_gate: FAIL binary_missing — {}",
            r.detail
        );
        std::process::exit(1);
    }

    let retail_map = !ExecutableSmokeResult::map_is_shell_for_claim(&r.map_seen);
    let pass = r.executable_host_ok
        && r.reached_menu
        && r.shell_wnd_ok
        && r.reached_ingame
        && retail_map
        && (r.status == "success" || r.status == "success_forced_exit");
    if pass {
        println!(
            "retail_skirmish_map_gate: PASS map={} menu={} ingame={} frames={} status={}",
            r.map_seen, r.reached_menu, r.reached_ingame, r.frames_observed, r.status
        );
        std::process::exit(0);
    }
    eprintln!(
        "retail_skirmish_map_gate: FAIL status={} host_ok={} menu={} shell={} ingame={} map={} — {}",
        r.status,
        r.executable_host_ok,
        r.reached_menu,
        r.shell_wnd_ok,
        r.reached_ingame,
        r.map_seen,
        r.detail
    );
    std::process::exit(1);
}
