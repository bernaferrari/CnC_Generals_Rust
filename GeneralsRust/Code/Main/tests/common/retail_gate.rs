//! Shared preconditions for the P0 retail executable gates (hq-x1j4u.9.x).
//!
//! Gates run with cwd = `Code/Main`, so every default location is anchored at
//! this crate's manifest. Missing retail data, Lone Eagle or the `generals`
//! binary is a gate FAILURE, not a silent pass; set
//! `GENERALS_GATES_ALLOW_SKIP=1` to explicitly opt out on machines without
//! retail assets.
#![allow(dead_code)]

use generals_main::executable_smoke::{ExecutableSmokeResult, SmokeOptions};
use std::path::{Path, PathBuf};

/// Explicit opt-out: unset / `0` / `false` means a missing precondition fails.
pub const ALLOW_SKIP_ENV: &str = "GENERALS_GATES_ALLOW_SKIP";

/// Repository root (holds `windows_game/`): `Code/Main` → `GeneralsRust` → root.
pub fn repo_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    root.canonicalize().unwrap_or(root)
}

fn skip_allowed() -> bool {
    std::env::var(ALLOW_SKIP_ENV).is_ok_and(|v| {
        let v = v.trim();
        !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false"))
    })
}

/// Fail the gate, unless the explicit opt-out is set (then the caller skips).
fn missing(gate: &str, what: &str) -> bool {
    assert!(
        skip_allowed(),
        "{gate}: {what}; set GENERALS_RETAIL_DIR / GENERALS_RUNTIME_EXE, or {ALLOW_SKIP_ENV}=1 to skip"
    );
    eprintln!("{gate}: SKIP ({ALLOW_SKIP_ENV}) — {what}");
    false
}

/// Resolve retail data into configuration owned by this smoke run.
pub fn require_retail(gate: &str) -> Option<SmokeOptions> {
    let Some(options) = SmokeOptions::discover_retail() else {
        missing(gate, "retail assets not found");
        return None;
    };
    Some(options)
}

/// [`require_retail`] plus the retail Lone Eagle map the skirmish gates load.
pub fn require_lone_eagle(gate: &str) -> Option<SmokeOptions> {
    let options = require_retail(gate)?;
    if options.lone_eagle_map().is_none() {
        missing(gate, "Lone Eagle.map not found");
        return None;
    }
    Some(options)
}

/// The runner reports `binary_missing` when no `generals` executable resolved.
pub fn ran(gate: &str, r: &ExecutableSmokeResult) -> bool {
    if r.status == "binary_missing" {
        return missing(gate, &format!("generals binary missing — {}", r.detail));
    }
    true
}

/// Timeout from `key`, else `default_secs`.
pub fn timeout(key: &str, default_secs: u64) -> std::time::Duration {
    std::time::Duration::from_secs(
        std::env::var(key)
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(default_secs),
    )
}
