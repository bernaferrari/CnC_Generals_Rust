//! Gate: production `generals` binary via runtime host bridge.
//!
//! Default NewGame queue path (Menu drain). Opt out with EXECUTABLE_SMOKE_NEW_GAME=0.
//! Headless `playable_claim` must stay false. Windowed results may be true when
//! all five retail flags are observed.

use generals_main::executable_smoke::SmokeCommand;
use generals_main::executable_smoke::{
    format_executable_smoke_report, run_executable_smoke, run_executable_smoke_windowed,
};
use std::time::Duration;

fn main() {
    // CLI seconds (e.g. `executable_smoke_gate 900`) > env > default 480.
    // Smoke command chain exceeds 120s after map load on debug builds.
    let timeout_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("EXECUTABLE_SMOKE_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(480);
    // Default: NewGame Menu drain (retail Start residual). Opt out with EXECUTABLE_SMOKE_NEW_GAME=0
    // to force direct start_game.
    let use_new_game = std::env::var("EXECUTABLE_SMOKE_NEW_GAME")
        .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
        .unwrap_or(true);
    // EXECUTABLE_SMOKE_WINDOWED=1: launch the child with
    // `-runtime_host=windowed -windowed` (real visible OS window) and drive
    // the same automated control-file chain. Physical five-flag latches
    // (wnd_widget_tree_nav / interactive_gameplay) still require real OS
    // mouse input; injects keep them honest.
    let windowed = std::env::var("EXECUTABLE_SMOKE_WINDOWED")
        .map(|v| !(v == "0" || v.eq_ignore_ascii_case("false")))
        .unwrap_or(false);

    let r = if windowed {
        run_executable_smoke_windowed(Duration::from_secs(timeout_secs), use_new_game)
    } else {
        run_executable_smoke(Duration::from_secs(timeout_secs), use_new_game)
    };
    println!("{}", format_executable_smoke_report(&r));

    // Headless: playable_claim must stay false.
    // Windowed: allow true only when the five retail flags are all observed.
    if let Err(reason) = r.playable_claim_gate_ok() {
        eprintln!("executable_smoke_gate: FAIL {reason}");
        std::process::exit(2);
    }

    // InGame world-draw: require presentation snapshot + stable mesh items.
    // Fail-closed: Menu→InGame without unit draw is not a playable host residual.
    if r.executable_host_ok && r.reached_ingame {
        if !r.presentation_frame_ok {
            eprintln!(
                "executable_smoke_gate: FAIL presentation_frame_ok=false (InGame without PresentationFrame)"
            );
            std::process::exit(5);
        }
        if !r.presentation_live_fallback_ok {
            eprintln!(
                "executable_smoke_gate: FAIL presentation_live_fallback_ok=false (InGame collect dual-read GameLogic)"
            );
            std::process::exit(7);
        }
        if !r.render_items_stable_ok || r.max_render_item_count == 0 {
            eprintln!(
                "executable_smoke_gate: FAIL render_items_stable={} max_render_items={} (InGame world mesh pass empty/unstable)",
                r.render_items_stable_ok, r.max_render_item_count
            );
            std::process::exit(6);
        }
    }

    if r.executable_host_ok && r.reached_ingame && (!r.accepted.contains(SmokeCommand::Construct) || !r.accepted.contains(SmokeCommand::Train)) {
        eprintln!("executable_smoke_gate: FAIL retail Barracks construction or Ranger production was not confirmed");
        std::process::exit(8);
    }

    // Soft environments without display/binary: non-zero but distinct for CI classification.
    match r.status.as_str() {
        "success" | "success_forced_exit" if r.executable_host_ok => {
            println!(
                "executable_smoke_gate: PASS (executable_host_ok=true playable_claim=false ingame={} menu={} gameplay_cmd={} skirmish_menu={} frames={} new_game={} presentation_ok={} live_fallback_ok={} render_items={} render_stable={})",
                r.reached_ingame,
                r.reached_menu,
                r.gameplay_cmd_ok,
                r.skirmish_menu_ok,
                r.frames_observed,
                r.new_game_path,
                r.presentation_frame_ok,
                r.presentation_live_fallback_ok,
                r.max_render_item_count,
                r.render_items_stable_ok
            );
            std::process::exit(0);
        }
        "binary_missing" => {
            eprintln!("executable_smoke_gate: SKIP binary_missing — {}", r.detail);
            // Treat missing binary as failure in this gate (caller should build first).
            std::process::exit(3);
        }
        "assets_or_display_unavailable" | "spawn_failed" | "no_menu" => {
            eprintln!(
                "executable_smoke_gate: FAIL env/display status={} — {}",
                r.status, r.detail
            );
            std::process::exit(4);
        }
        other => {
            eprintln!(
                "executable_smoke_gate: FAIL status={} host_ok={} — {}",
                other, r.executable_host_ok, r.detail
            );
            std::process::exit(1);
        }
    }
}
