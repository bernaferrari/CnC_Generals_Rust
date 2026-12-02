//! Gate: production `generals` boots to live MainMenu.wnd (hq-x1j4u.9.1).
//!
//! Point GENERALS_ASSETS_DIR or GENERALS_RETAIL_DIR at the retail installation.

use generals_main::executable_smoke::{
    SmokeOptions, format_executable_smoke_report, run_boot_to_shell_menu,
};
use std::time::Duration;

fn main() {
    let timeout_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .or_else(|| {
            std::env::var("BOOT_SHELL_MENU_TIMEOUT_SECS")
                .ok()
                .and_then(|s| s.parse().ok())
        })
        .unwrap_or(180);

    let Some(options) = SmokeOptions::discover_retail() else {
        eprintln!(
            "boot_shell_menu_gate: FAIL retail assets missing (set GENERALS_RETAIL_DIR or GENERALS_ASSETS_DIR)"
        );
        std::process::exit(1);
    };
    let retail = options
        .assets_dir
        .as_deref()
        .expect("discovered retail path");
    eprintln!(
        "boot_shell_menu_gate: retail={} timeout={}s",
        retail.display(),
        timeout_secs
    );

    let r = run_boot_to_shell_menu(Duration::from_secs(timeout_secs), &options);
    println!("{}", format_executable_smoke_report(&r));

    if r.status == "binary_missing" {
        eprintln!("boot_shell_menu_gate: FAIL binary_missing — {}", r.detail);
        std::process::exit(1);
    }

    let pass = r.executable_host_ok
        && r.reached_menu
        && r.shell_wnd_ok
        && (r.status == "success" || r.status == "success_forced_exit");
    if pass {
        println!(
            "boot_shell_menu_gate: PASS menu={} shell_wnd={} frames={} status={}",
            r.reached_menu, r.shell_wnd_ok, r.frames_observed, r.status
        );
        std::process::exit(0);
    }
    eprintln!(
        "boot_shell_menu_gate: FAIL status={} host_ok={} menu={} shell_wnd={} — {}",
        r.status, r.executable_host_ok, r.reached_menu, r.shell_wnd_ok, r.detail
    );
    std::process::exit(1);
}
