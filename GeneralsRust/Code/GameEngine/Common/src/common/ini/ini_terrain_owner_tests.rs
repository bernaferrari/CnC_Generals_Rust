//! Owned parser and actual INI target contracts; no shared-registry fixture locks.
use super::*;
use crate::common::ini::{INI, INILoadType};

fn parse_target(base: TerrainTypes, text: &str) -> Result<TerrainTypes, String> {
    let mut ini = INI::new();
    ini.set_terrain_types_target(base);
    ini.with_inline_source_and_load_type(text, INILoadType::CreateOverrides, |ini| {
        ini.parse_current_file()
    })
    .map_err(|error| error.to_string())?;
    Ok(ini.take_terrain_types_target().unwrap())
}

#[cfg(not(target_arch = "wasm32"))]
fn isolated(name: &str, run: impl FnOnce()) {
    let full = format!("{}::{name}", module_path!().split_once("::").unwrap().1);
    if std::env::var("GENERALS_TERRAIN_DEFINITION_OWNER_TEST")
        .ok()
        .as_deref()
        == Some(full.as_str())
    {
        run();
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &full, "--nocapture", "--test-threads=1"])
        .env("GENERALS_TERRAIN_DEFINITION_OWNER_TEST", &full)
        .current_dir(directory.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "owned terrain child failed: {stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("running 1 test") && stdout.contains("1 passed; 0 failed"),
        "owned terrain child must execute exactly one test: {stdout}\n{stderr}"
    );
}
#[cfg(target_arch = "wasm32")]
fn isolated(_: &str, run: impl FnOnce()) {
    run();
}

