#!/usr/bin/env python3
"""Prepare independent solver checkouts and judge them with one fixed referee.

Use trusted Rust sources only. Temporary directories isolate builds, not processes.
"""
import argparse
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ("Cargo.toml", "Cargo.lock", "src")
EXTRAS = ("tests", "README.md", "AGENTS.md", ".gitignore", "scripts")


def copy_source(src, dst):
    """Only regular files and directories belong in a submission."""
    if src.is_symlink():
        raise ValueError(f"refusing to copy symbolic link {src}")
    if src.is_file():
        shutil.copy2(src, dst)
    elif src.is_dir():
        dst.mkdir()
        for entry in sorted(src.iterdir()):
            if entry.name not in (".git", "target", "__pycache__", ".DS_Store"):
                copy_source(entry, dst / entry.name)
    else:
        raise ValueError(f"missing or unsupported source {src}")


def baseline(directory):
    # A git invocation from a hook may inherit the parent repository's index.
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    git = ["git", "-c", "user.name=Traffic Challenge", "-c", "user.email=arena@example.invalid",
           "-c", "commit.gpgSign=false", "-c", f"core.hooksPath={os.devnull}"]
    try:
        for args in (["init", "--quiet", "--template="], ["add", "-f", "."],
                     ["commit", "--quiet", "-m", "Traffic challenge baseline"]):
            subprocess.run(git + args, cwd=directory, env=env, check=True)
    except (OSError, subprocess.CalledProcessError) as error:
        print(f"Warning: no Git baseline in {directory}: {error}", file=sys.stderr)


def split(paths):
    # Preflight the entire request before creating the first checkout.
    for path in paths:
        if path.exists() or path.is_symlink():
            raise ValueError(f"choose a new path, {path} already exists")
        if any(other.resolve() in path.resolve().parents for other in paths):
            raise ValueError("checkout paths must not contain one another")
    with tempfile.TemporaryDirectory() as tmp:
        snapshot = Path(tmp)
        for name in PROJECT + EXTRAS:
            # Git checkouts omit empty directories.
            if name == "tests" and not (ROOT / name).exists():
                continue
            copy_source(ROOT / name, snapshot / name)
        for path in paths:
            shutil.copytree(snapshot, path)
            baseline(path)
            print(f"Created {path}")


def submission(path, dst):
    src = path / "src"
    if path.is_symlink() or src.is_symlink():
        raise ValueError(f"submission must be a real directory: {path}")
    if not (src / "solver.rs").is_file():
        raise ValueError(f"missing {src / 'solver.rs'}")
    copy_source(src / "solver.rs", dst / "solver.rs")
    modules = src / "solver"
    if modules.is_symlink() or modules.exists():
        if not modules.is_dir():
            raise ValueError(f"expected a directory at {modules}")
        copy_source(modules, dst / "solver")


def build(directory, target):
    # Cargo can place the binary under a target triple, even for a native build.
    result = subprocess.run(
        ["cargo", "build", "--locked", "--release", "--quiet", "--message-format=json",
         "--bin", "traffic-challenge", "--target-dir", str(target)],
        cwd=directory, stdout=subprocess.PIPE, encoding="utf-8")
    binary = None
    for line in result.stdout.splitlines():
        event = json.loads(line)
        if event["reason"] == "compiler-message":
            diagnostic = event["message"]
            print(diagnostic.get("rendered") or diagnostic["message"], file=sys.stderr)
        elif (event["reason"] == "compiler-artifact" and event.get("executable")
              and event["target"]["name"] == "traffic-challenge" and "bin" in event["target"]["kind"]):
            binary = event["executable"]
    if result.returncode:
        raise ValueError(f"cargo build failed with exit code {result.returncode}")
    if not binary:
        raise ValueError("cargo build did not report a traffic-challenge executable")
    return binary


def judge(directory, target, scene, seeds, timeout):
    binary = build(directory, target)
    reports = []
    for seed in seeds:
        try:
            output = subprocess.check_output(
                [binary, scene, "--seed", str(seed), "--json"], cwd=directory,
                encoding="utf-8", timeout=timeout)
            rows = json.loads(output)
        except subprocess.TimeoutExpired as error:
            raise ValueError(f"seed {seed} timed out after {timeout:g} seconds") from error
        except subprocess.CalledProcessError as error:
            raise ValueError(f"seed {seed} failed with exit code {error.returncode}") from error
        except ValueError as error:
            raise ValueError(f"invalid JSON for seed {seed}: {error}") from error
        if not rows or any(row["seed"] != seed for row in rows):
            raise ValueError(f"missing or mismatched reports for seed {seed}")
        reports.extend(rows)
    return reports


def summary(rows):
    return {
        "mean_score": statistics.mean(row["outcome"]["score"] for row in rows),
        "settled": sum(row["outcome"]["settled"] for row in rows),
        "ordered": sum(row["outcome"]["ordered"] for row in rows),
        "mean_planner_p95_ms": statistics.mean(row["planner"]["p95_ms"] for row in rows),
        "mean_tick_p95_ms": statistics.mean(row["tick"]["p95_ms"] for row in rows),
    }


def results(path, rows):
    groups = {}
    for row in rows:
        groups.setdefault(row["scene"], []).append(row)
    by_scene = {name: summary(group) for name, group in groups.items()}
    overall = summary(rows)
    print(f"\n{path}")
    print(f"{'scene':<12} {'score':>8} {'settled':>15} {'plan ms':>10} {'tick ms':>10}")
    for name, stats in [*by_scene.items(), ("overall", overall)]:
        count = f"{stats['settled']}/{stats['ordered']}"
        print(f"{name:<12} {stats['mean_score']:8.2f} {count:>15} "
              f"{stats['mean_planner_p95_ms']:10.3f} {stats['mean_tick_p95_ms']:10.3f}")
    return {"path": str(path), "overall": overall, "scenes": by_scene, "reports": rows}


def compare(paths, scene, seeds, out, timeout):
    if out and (out.is_symlink() or out.suffix.lower() != ".json"
                or any(path.resolve() in out.resolve().parents for path in paths)):
        raise ValueError("--out needs a .json path outside the contestant directories")
    scores = []
    with tempfile.TemporaryDirectory() as tmp:
        frozen = Path(tmp) / "referee"
        frozen.mkdir()
        for name in PROJECT:
            copy_source(ROOT / name, frozen / name)
        (frozen / "src/solver.rs").unlink()
        modules = frozen / "src/solver"
        if modules.is_dir():
            shutil.rmtree(modules)

        # Freeze all entrants before running any of them. No contestant's
        # Cargo metadata, build scripts, scoring code or cached objects enter.
        entries = []
        invalid = {}
        for i, path in enumerate(paths):
            entry = Path(tmp) / str(i)
            shutil.copytree(frozen, entry)
            try:
                submission(path, entry / "src")
            except (OSError, ValueError) as error:
                invalid[path] = str(error)
            entries.append((path, entry))

        print("Scores average each scene and seed equally. Counts sum all runs.")
        print("Timings average per-run p95 values and do not affect the score.")
        expected = None
        for path, entry in entries:
            print(f"Evaluating {path}", file=sys.stderr)
            try:
                if path in invalid:
                    raise ValueError(invalid[path])
                # A clean target per entrant also caps disk use at one build.
                with tempfile.TemporaryDirectory(dir=tmp) as target:
                    rows = judge(entry, Path(target), scene, seeds, timeout)
                key = [(r["scene"], r["seed"], r["ticks"], r["outcome"]["ordered"]) for r in rows]
                if expected is not None and key != expected:
                    raise ValueError("mismatched evaluation cases")
                scores.append(results(path, rows))
                expected = key
            except (OSError, ValueError, KeyError, TypeError) as error:
                print(f"FAILED {path}: {error}", file=sys.stderr)
                scores.append({"path": str(path), "error": str(error)})

    if out:
        data = {"scene": scene, "seeds": seeds, "timeout_seconds": timeout, "contestants": scores}
        text = json.dumps(data, indent=2, allow_nan=False) + "\n"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text, encoding="utf-8")
        print(f"Saved {out}")
    return sum("error" in score for score in scores)


def seed_list(value):
    seeds = [int(item) for item in value.split(",")]
    if len(set(seeds)) != len(seeds) or not all(0 <= s < 2**64 for s in seeds):
        raise argparse.ArgumentTypeError("use distinct unsigned 64-bit seeds")
    return seeds


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    create = commands.add_parser("split", help="make independent copies in new directories")
    match = commands.add_parser("compare", help="score only the submitted solver modules")
    for command in (create, match):
        command.add_argument("paths", type=Path, nargs="+", metavar="PATH")
    match.add_argument("--seeds", type=seed_list, default="0,1", help="comma-separated seeds (default 0,1)")
    match.add_argument("--scene", default="all")
    match.add_argument("--timeout", type=float, default=120, metavar="SECONDS",
                       help="time limit per seed, excluding compilation (default 120)")
    match.add_argument("--out", type=Path, help="write JSON summaries and individual reports")
    args = parser.parse_args()
    try:
        if len({p.resolve() for p in args.paths}) != len(args.paths):
            raise ValueError("use distinct checkout paths")
        if args.command == "split":
            split(args.paths)
        else:
            if not math.isfinite(args.timeout) or args.timeout <= 0:
                parser.error("--timeout must be a positive, finite number of seconds")
            failures = compare(args.paths, args.scene, args.seeds, args.out, args.timeout)
            if failures:
                parser.exit(1, f"arena: {failures} of {len(args.paths)} entrants failed\n")
    except (OSError, ValueError, KeyError, TypeError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"arena: {error}\n")


if __name__ == "__main__":
    main()
