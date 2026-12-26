//! C++ minimum-volume comparisons through the actual manager update.
//! Seeded playing state verifies culling policy, not backend playback success.

use super::*;
use crate::common::audio::audio_event_rts::ST_WORLD;
use std::io::Read;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

const CHILD_MODE: &str = "GENERALS_POSITIONAL_AUDIO_DIVISOR_CHILD";
const CHILD_TIMEOUT: Duration = Duration::from_secs(10);

fn read_pipe(mut pipe: impl Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn run_exact_child(test_name: &str) {
    let module = module_path!()
        .strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::"))
        .unwrap_or(module_path!());
    let exact_name = format!("{module}::{test_name}");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(&exact_name)
        .arg("--nocapture")
        .env(CHILD_MODE, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let out_reader = thread::spawn(move || read_pipe(stdout).unwrap());
    let err_reader = thread::spawn(move || read_pipe(stderr).unwrap());
    let deadline = Instant::now() + CHILD_TIMEOUT;
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break (status, false);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            break (child.wait().unwrap(), true);
        }
        thread::sleep(Duration::from_millis(10));
    };
    let stdout = String::from_utf8_lossy(&out_reader.join().unwrap()).into_owned();
    let stderr = String::from_utf8_lossy(&err_reader.join().unwrap()).into_owned();
    assert!(
        !timed_out,
        "isolated audio regression timed out: {stdout}{stderr}"
    );
    assert!(
        status.success(),
        "isolated audio regression failed: {stdout}{stderr}"
    );
    assert!(
        stdout.contains("1 passed; 0 failed"),
        "child did not run exactly one test: {stdout}{stderr}"
    );
}

fn max_range_event(
    name: &str,
    handle: AudioHandle,
    type_field: u32,
    priority: AudioPriority,
) -> AudioEventRts {
    let mut info = test_info(name, AudioType::SoundEffect, 0, 0);
    info.type_field = type_field | ST_WORLD;
    info.priority = priority;
    info.min_distance = 10.0;
    info.max_distance = 100.0;
    let mut event = event_with(info, 1.0);
    // Playing events already have generatePlayInfo applied (CPP lines358-361).
    event.set_volume_shift(1.0);
    event.set_playing_handle(handle);
    event.set_position(&Coord3D {
        x: 10_000.0,
        y: 0.0,
        z: 0.0,
    });
    event
}

fn assert_isolated_no_hook_and_inert_constructor() -> AudioManager {
    // A process child prevents a hook installed by another unit test from
    // making the result depend on test order. `AudioManager::new` must not
    // publish/register a process-wide playback hook.
    assert!(!crate::common::audio::sound_playback_hook_registered());
    let mut manager = AudioManager::new();
    assert!(!crate::common::audio::sound_playback_hook_registered());
    manager.init();
    assert!(!crate::common::audio::sound_playback_hook_registered());
    manager.audio_settings.min_volume = 0.1;
    manager
}
