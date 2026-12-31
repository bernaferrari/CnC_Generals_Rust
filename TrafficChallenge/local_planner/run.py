"""Build out of tree so the game and benchmark never depend on an unpublished crate."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def run(*args, cwd=ROOT, **opts):
    return subprocess.run(args, cwd=cwd, check=opts.pop("check", True), **opts)


def dependency(path):
    if not (path / "Cargo.toml").is_file():
        raise SystemExit(f"Missing package at {path}")
    return json.dumps(str(path.resolve()), ensure_ascii=False)


def compare(args, build):
    challenge = dependency(args.challenge)
    traffic = dependency(args.kit / "crates/traffic")
    (build / "Cargo.toml").write_text(f"""[package]
name = "compare-motion"
publish = false
version = "0.1.0"
edition = "2024"
[dependencies]
traffic-challenge = {{path={challenge}, features=["flow"]}}
rts-traffic = {{path={traffic}}}
""")
    shutil.copy(args.challenge / "Cargo.lock", build / "Cargo.lock")
    (build / "src").mkdir()
    shutil.copy(HERE / "compare.rs", build / "src/main.rs")
    run(
        "cargo",
        "run",
        "--release",
        "--quiet",
        "--",
        *(args.courses or ["open", "gate", "intersection", "thousand", "legion"]),
        cwd=build,
    )


def game(args, build):
    traffic = dependency(args.kit / "crates/traffic")
    revision = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
    ).strip()
    print(f"Testing committed game {revision}", flush=True)
    with subprocess.Popen(
        ["git", "archive", revision, "GeneralsRust"], cwd=ROOT, stdout=subprocess.PIPE
    ) as archive:
        run("tar", "-xf", "-", "-C", build, stdin=archive.stdout)
        if archive.wait():
            raise SystemExit("Could not export game sources")
    rust = build / "GeneralsRust"
    main = rust / "Code/Main"
    source = main / "src/game_logic/world_tick/crowd/steering.rs"
    hook = "    pub(in super::super) fn look_ahead(&self, crowd: &mut Crowd) {"
    original = source.read_text()
    if original.count(hook) != 1:
        raise SystemExit(
            "Check the planning hook against the current game before running"
        )
    courses = args.courses or ["men", "army", "thousand-return-clear", "thousand"]
    target = rust / "target"
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target))
    profile = ["--profile", "play", "-p", "generals_main"]
    executable = (
        target / "play" / ("traffic_lab.exe" if os.name == "nt" else "traffic_lab")
    )
    for trial in ["control", "candidate"]:
        if trial == "candidate":
            with (main / "Cargo.toml").open("a") as manifest:
                manifest.write(f"\n[dependencies.rts-traffic]\npath = {traffic}\n")
            shutil.copy(HERE / "adapter.rs", source.with_suffix("") / "adapter.rs")
            source.write_text(
                original.replace(
                    hook,
                    hook
                    + "\n        self.plan_walkers(crowd);\n    }\n    fn builtin_look_ahead(&self, crowd: &mut Crowd) {",
                )
                + "\nmod adapter;\n"
            )
        run(
            "cargo",
            "build",
            "--locked" if trial == "control" else "--offline",
            *profile,
            "--bin",
            "traffic_lab",
            cwd=rust,
            env=environment,
        )
        if trial == "candidate":
            # Keep the timed binaries optimized and compile only the separate
            # unit-test harness at a lower optimization level.
            checked = run(
                "cargo",
                "test",
                "--locked",
                *profile,
                "--config",
                "profile.play.package.generals_main.opt-level=0",
                "--config",
                "profile.play.package.generals_main.codegen-units=64",
                "--lib",
                "local_planner_is_enhanced_only",
                cwd=rust,
                env=environment,
                stdout=subprocess.PIPE,
                text=True,
                check=False,
            )
            print(checked.stdout, flush=True)
            checked.check_returncode()
            if "1 passed;" not in checked.stdout:
                raise SystemExit("Expected one adapter regression test")
        for course in courses:
            print(f"{trial} {course}", flush=True)
            run(executable, course, cwd=ROOT / "GeneralsRust")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["compare", "game"])
    parser.add_argument("--kit", type=Path, default=ROOT.parent / "rts-motion-kit")
    parser.add_argument(
        "--challenge", type=Path, default=ROOT.parent / "TrafficChallenge"
    )
    parser.add_argument("courses", nargs="*")
    options = parser.parse_intermixed_args()
    with tempfile.TemporaryDirectory(prefix="planner-") as scratch:
        {"compare": compare, "game": game}[options.mode](options, Path(scratch))
