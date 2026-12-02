//! Gate: windowed Lone Eagle present sit-through (hq-x1j4u.9.6).
use generals_main::executable_smoke::{
    ExecutableSmokeResult, SmokeOptions, format_executable_smoke_report, run_present_skirmish_frame,
};
use std::path::PathBuf;
use std::time::Duration;

// A crash or an observed window is not evidence that the display is unavailable.
fn no_window(r: &ExecutableSmokeResult) -> bool {
    !r.window_visible && r.exit_code.is_none() && r.status == "assets_or_display_unavailable"
}

fn passed(r: &ExecutableSmokeResult) -> bool {
    r.executable_host_ok
        && r.window_visible
        && r.reached_ingame
        && r.gameplay_cmd_ok
        && r.render_items_stable_ok
        && r.max_render_item_count > 0
        && r.max_shared_presentation_objects > 0
        && r.live_frame_ok
        && r.present_capture_ok
        && (r.status == "success" || r.status == "success_forced_exit")
}

fn main() {
    let timeout: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("PRESENT_FRAME_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(900);
    let Some(mut options) = SmokeOptions::discover_retail() else {
        eprintln!("present_frame_gate: FAIL retail missing (set GENERALS_ASSETS_DIR)");
        std::process::exit(1);
    };
    if options.lone_eagle_map().is_none() {
        eprintln!("present_frame_gate: FAIL Lone Eagle missing from the selected retail install");
        std::process::exit(1);
    }
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    let shot = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/present_frame_lone_eagle.png");
    if let Some(parent) = shot.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if options.screenshot_path.is_none() {
        options.screenshot_path = Some(shot);
    }
    eprintln!(
        "present_frame_gate: retail={} timeout={}s screenshot={}",
        retail.display(),
        timeout,
        options
            .screenshot_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    let r = run_present_skirmish_frame(Duration::from_secs(timeout), &options);
    println!("{}", format_executable_smoke_report(&r));
    if r.status == "binary_missing" {
        eprintln!("present_frame_gate: FAIL binary_missing — {}", r.detail);
        std::process::exit(1);
    }
    if no_window(&r) {
        eprintln!(
            "present_frame_gate: NO_WINDOW — launch ended before a visible window was observed; status={} detail={}",
            r.status, r.detail
        );
        std::process::exit(4);
    }
    if passed(&r) {
        println!(
            "present_frame_gate: PASS map={} window_visible={} render_items={} screenshot detail={}",
            r.map_seen, r.window_visible, r.max_render_item_count, r.detail
        );
        std::process::exit(0);
    }
    eprintln!(
        "present_frame_gate: FAIL status={} host_ok={} ingame={} gameplay={} render_stable={} items={} window_visible={} detail={}",
        r.status,
        r.executable_host_ok,
        r.reached_ingame,
        r.gameplay_cmd_ok,
        r.render_items_stable_ok,
        r.max_render_item_count,
        r.window_visible,
        r.detail
    );
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_evidence_survives_exit_summary() {
        let mut result = ExecutableSmokeResult {
            status: "success".into(),
            detail: "present_frame ok".into(),
            executable_host_ok: true,
            window_visible: true,
            reached_ingame: true,
            gameplay_cmd_ok: true,
            render_items_stable_ok: true,
            max_render_item_count: 3,
            max_shared_presentation_objects: 3,
            live_frame_ok: true,
            present_capture_ok: true,
            ..Default::default()
        };
        assert!(passed(&result));
        result.present_capture_ok = false;
        result.detail = "present_frame_pass; terrain=9".into();
        assert!(!passed(&result));
    }

    #[test]
    fn child_panic_is_not_classified_as_unavailable_display() {
        let mut result = ExecutableSmokeResult::default();
        result.status = "process_exited".into();
        result.windowed_launch = true;
        result.window_visible = true;
        result.exit_code = Some(101);
        result.detail = "display initialized; child panicked".into();
        assert!(!no_window(&result));

        result.window_visible = false;
        result.status = "assets_or_display_unavailable".into();
        assert!(
            !no_window(&result),
            "a child failure is not proof of display failure"
        );

        result.exit_code = None;
        result.status = "timeout".into();
        assert!(
            !no_window(&result),
            "a startup timeout has no established cause"
        );
    }
}
