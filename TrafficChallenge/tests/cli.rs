use std::process::Command;

const EXE: &str = env!("CARGO_BIN_EXE_traffic-challenge");

#[test]
fn rejects_bad_options_and_reports_the_seed_as_json() {
    for args in [
        &["unknown"][..],
        &["--seed", "-1"],
        &["--replay", "x.html"],
        &["open", "gate"],
    ] {
        assert!(
            !Command::new(EXE)
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let run = Command::new(EXE)
        .args(["open", "--seed", "7", "--json"])
        .output()
        .unwrap();
    assert!(run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(value[0]["seed"], 7);
    assert_eq!(value[0]["scene"], "open");
    assert_eq!(value[0]["outcome"]["ordered"], 20);
}

#[test]
fn replay_contains_the_whole_recording_offline() {
    let path =
        std::env::temp_dir().join(format!("traffic-{}-open.replay.html", std::process::id()));
    let output = Command::new(EXE)
        .args(["open", "--replay"])
        .arg(&path)
        .output()
        .unwrap();
    assert!(output.status.success());
    let html = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(html.contains("\"tick\":600,"));
    assert!(!html.contains("/*DATA*/"));
    assert!(!html.contains("https://"));
}
