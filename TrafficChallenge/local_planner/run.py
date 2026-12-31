"""Build out of tree so the game and benchmark never depend on an unpublished crate."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import sys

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
    kit = dependency(args.kit / "crates/kit")
    (build / "Cargo.toml").write_text(f"""[package]
name = "compare-motion"
publish = false
version = "0.1.0"
edition = "2024"
[dependencies]
glam = "0.33"
traffic-challenge = {{path={challenge}, features=["flow"]}}
rts-traffic = {{path={traffic}}}
rts-motion-kit = {{path={kit}}}
""")
    shutil.copy(args.challenge / "Cargo.lock", build / "Cargo.lock")
    (build / "src").mkdir()
    shutil.copy(HERE / "compare.rs", build / "src/main.rs")
    for module in ["coordinated.rs", "passage.rs"]:
        shutil.copy(HERE / module, build / "src" / module)
    if args.check:
        run("cargo", "test", "--release", "--quiet", cwd=build, stdout=sys.stderr)
    run(
        "cargo",
        "run",
        "--release",
        "--quiet",
        "--",
        *(args.courses or ["open", "gate", "intersection", "thousand", "legion"]),
        cwd=build,
    )


def game_metrics(line):
    match = re.search(
        r"missed\s+(?P<missed>\d+).*?95%\s+(?P<p95>[\d.]+)s all\s+(?P<settled>[\d.]+)s"
        r".*?turned\s+(?P<turn>\d+)°.*?left (?P<tanks>\d+)\+(?P<walkers>\d+).*?moving (?P<moving>\d+)",
        line,
    )
    if not match:
        raise ValueError("Unrecognized traffic_lab report")
    values = {k: float(v) for k, v in match.groupdict().items()}
    values["overlaps"] = values.pop("tanks") + values.pop("walkers")
    return values


def regressions(course, old, new):
    # Once units miss their destination, settling in the wrong place is
    # meaningless. Compare the remainder directly on incomplete runs.
    fields = ["missed", "overlaps", "moving"]
    if not old["missed"] and not old["moving"]:
        fields.extend(["settled", "turn"])
    return [
        f"{course} {k} increased from {old[k]} to {new[k]}"
        for k in fields
        if new[k] > old[k]
    ]


def install_adapter(main, kit):
    traffic = dependency(kit / "crates/traffic")
    tick = main / "src/game_logic/world_tick"
    source = tick / "crowd/steering.rs"
    original = source.read_text()
    start = "    pub(in super::super) fn look_ahead(&self, crowd: &mut Crowd) {"
    serial = "    pub(in super::super) fn find_way("
    end = "    ) -> Option<Course> {"
    if any(
        original.count(h) != 1 for h in [start, serial]
    ) or not original.rstrip().endswith("plan.course\n    }\n}"):
        raise SystemExit("Review changed steering hooks before running")
    signature = original[original.index(serial) :]
    signature = signature[: signature.index(end) + len(end)]
    # Replace both dispatches. An obsolete prediction follows the new route
    # directly until the next snapshot. Never consult the native search.
    source.write_text(
        original[: original.index(start)]
        + start
        + """
        self.plan_fleet(crowd);
    }
"""
        + signature
        + """
        if !self.rules.motion_rules.enhanced() || o.motion.locomotor.moving_backwards
            || GroundRole::active(o).is_none() {
            return None;
        }
        let index = *crowd.places.get(&o.id)? as usize;
        crowd.plans.get_mut(index)?.take()
            .filter(|p| p.fits(want, left))?.plan.course
    }
}
mod adapter;
"""
    )
    for name, hooks in {
        "movement_support.rs": [
            "            self.mind_doorways(&mut travel_pass.crowd);",
            "        self.step_aside(&mut travel_pass.crowd);",
        ],
        "crowd.rs": [
            "        let mut has_walkers = false;",
            "            has_walkers |= body.is_walker;",
            "        if has_walkers {\n            crowd.infantry = ranks::InfantryFlow::survey(&crowd.bodies);\n        }",
        ],
    }.items():
        path = tick / name
        text = path.read_text()
        for hook in hooks:
            if text.count(hook) != 1:
                raise SystemExit(f"Review changed hook in {name}: {hook}")
            text = text.replace(hook + "\n", "")
        path.write_text(text)
    with (main / "Cargo.toml").open("a") as manifest:
        manifest.write(f"\n[dependencies.rts-traffic]\npath = {traffic}\n")
    shutil.copy(HERE / "adapter.rs", source.with_suffix("") / "adapter.rs")


def game(args, build):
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
    courses = args.courses or [
        "men",
        "army",
        "gate",
        "thousand-return-clear",
        "thousand",
        "horde",
        "legion",
    ]
    target = rust / "target"
    environment = dict(os.environ, CARGO_TARGET_DIR=str(target))
    profile = ["--profile", "play", "-p", "generals_main"]
    executable = (
        target / "play" / ("traffic_lab.exe" if os.name == "nt" else "traffic_lab")
    )
    controls = {}
    failures = []
    for trial in ["control", "candidate"]:
        if trial == "candidate":
            install_adapter(main, args.kit)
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
                "steering::adapter::tests::local_planner_",
                cwd=rust,
                env=environment,
                stdout=subprocess.PIPE,
                text=True,
                check=False,
            )
            print(checked.stdout, flush=True)
            checked.check_returncode()
            if "3 passed;" not in checked.stdout:
                raise SystemExit("Expected three adapter regression tests")
        for course in courses:
            print(f"{trial} {course}", flush=True)
            before = os.times()
            output = run(
                executable,
                course,
                cwd=ROOT / "GeneralsRust",
                stdout=subprocess.PIPE,
                text=True,
            ).stdout
            after = os.times()
            print(output, end="", flush=True)
            if os.name == "posix":
                user = after.children_user - before.children_user
                system = after.children_system - before.children_system
                print(
                    f"Process CPU {user + system:.2f}s (user {user:.2f}s, system {system:.2f}s)",
                    flush=True,
                )
            if args.check:
                stats = game_metrics(output)
                if trial == "control":
                    controls[course] = stats
                else:
                    failures.extend(regressions(course, controls[course], stats))
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["compare", "game"])
    parser.add_argument("--kit", type=Path, default=ROOT.parent / "rts-motion-kit")
    parser.add_argument(
        "--challenge", type=Path, default=ROOT.parent / "TrafficChallenge"
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Run referee regression tests or fail on game movement regressions",
    )
    parser.add_argument("courses", nargs="*")
    options = parser.parse_intermixed_args()
    with tempfile.TemporaryDirectory(prefix="planner-") as scratch:
        {"compare": compare, "game": game}[options.mode](options, Path(scratch))
