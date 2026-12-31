#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};
use std::time::Duration;

// Spawned only by the isolation test. Its command line deliberately matches
// the old cross-worktree pkill pattern, without launching another game.
#[test]
#[ignore]
fn unrelated_runtime_host() {
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
#[ignore]
fn concurrent_smoke_worker() {
    let results = std::thread::scope(|scope| {
        let launch =
            || generals_main::executable_smoke::run_executable_smoke(Duration::from_secs(1), false);
        let first = scope.spawn(launch);
        let second = scope.spawn(launch);
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert!(results.iter().all(|result| result.process_started));
}

#[test]
fn smoke_owns_only_its_child_and_preserves_an_unrelated_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let fake = dir.path().join("generals");
    let pid_log = dir.path().join("smoke-child-pids");
    let control_log = dir.path().join("smoke-control-paths");
    fs::write(
        &fake,
        b"#!/bin/sh\nprintf '%s\\n' $$ >> \"$SMOKE_CHILD_PID_LOG\"\ncontrol= profile= private=\nfor arg in \"$@\"; do case \"$arg\" in -gpui_control=*) control=${arg#*=};; -userdata=*) profile=${arg#*=};; -runtime_host_private_profile=*) private=${arg#*=};; esac; done\nprintf '%s|%s|%s\\n' \"$control\" \"$profile\" \"$private\" >> \"$SMOKE_CONTROL_LOG\"\nexec sleep 30\n",
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();

    let mut unrelated = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "unrelated_runtime_host",
            "--ignored",
            "--skip=generals-runtime_host=headless",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // Give the worker its own environment, so simultaneous tests do not mutate
    // the parent process's environment while other threads are running.
    let worker = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "concurrent_smoke_worker", "--ignored"])
        .env("GENERALS_RUNTIME_EXE", &fake)
        .env("SMOKE_CHILD_PID_LOG", &pid_log)
        .env("SMOKE_CONTROL_LOG", &control_log)
        .output();
    let survived = unrelated.try_wait().unwrap().is_none();
    let _ = unrelated.kill();
    let _ = unrelated.wait();

    let worker = worker.unwrap();
    assert!(
        worker.status.success(),
        "worker failed: {}",
        String::from_utf8_lossy(&worker.stdout)
    );
    assert!(survived, "smoke cleanup killed an unrelated runtime");
    let pids = fs::read_to_string(pid_log).unwrap();
    assert!(!pids.is_empty());
    let controls = fs::read_to_string(control_log).unwrap();
    let paths: Vec<_> = controls.lines().collect();
    assert!(paths.len() >= 2, "both smoke runs must start a child");
    assert_eq!(paths.len(), pids.lines().count());
    assert_eq!(
        paths.iter().collect::<std::collections::HashSet<_>>().len(),
        paths.len()
    );
    for line in &paths {
        let parts: Vec<_> = line.split('|').collect();
        assert_eq!(parts.len(), 3);
        let control = std::path::Path::new(parts[0]);
        let run_dir = control.parent().unwrap();
        assert_eq!(std::path::Path::new(parts[1]), run_dir.join("UserData"));
        assert_eq!(parts[2], "1");
        assert!(
            !run_dir.exists(),
            "run directory retained after child cleanup"
        );
    }
    for pid in pids.lines() {
        let pid = pid.parse::<u32>().expect("smoke child PID").to_string();
        // Probe process existence without sending a signal, as in executable_smoke.
        let alive = Command::new("/bin/kill")
            .args(["-0", &pid])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success();
        assert!(!alive, "smoke child still alive: {pid}");
    }
}
