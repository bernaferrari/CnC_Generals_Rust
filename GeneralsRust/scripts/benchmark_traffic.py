"""Compare headless traffic cost and route progress on one fixed map.

    python3 scripts/benchmark_traffic.py
    python3 scripts/benchmark_traffic.py --baseline /tmp/previous --units 1024 --ticks 1500
    python3 scripts/benchmark_traffic.py --baseline /tmp/previous --require-same-result
    python3 scripts/benchmark_traffic.py --units 1024 --ticks 300 --min-progressed 1020 --max-stalled 16
    python3 scripts/benchmark_traffic.py --units 1024 --ticks 3600 --min-near-goal 800 --max-stalled 20

Use an existing Main test executable with --binary, or build it with Cargo.
Copy the executable printed on stderr before rebuilding another revision.
On POSIX, process_cpu_ms_per_tick includes all threads, setup and frame builds
amortized over the run. The logic tick percentiles measure elapsed time.
The stall count measures active targets that stayed within six ground units
of an anchor for at least 90 consecutive ticks at the end of the run. Older
binaries report steering patience instead. Use matching instrumentation for
--require-same-result.
"""
import argparse
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
SCENE = "world_scenarios_crowded_enhanced_tick_cost"


def build():
    command = [
        "cargo", "test", "--locked", "-p", "generals_main", "--lib", "--no-run",
        "--message-format=json-render-diagnostics",
        "--config", "profile.test.package.generals-sim.opt-level=2",
        "--config", "profile.test.package.generals_main.opt-level=2",
    ]
    env = dict(os.environ, CARGO_INCREMENTAL="0", CARGO_PROFILE_TEST_OPT_LEVEL="0")
    output = subprocess.check_output(command, cwd=ROOT, env=env, text=True)
    for line in output.splitlines():
        item = json.loads(line)
        if (item["reason"] == "compiler-artifact" and item["target"]["name"] == "generals_main"
                and item.get("executable") and item["profile"]["test"]):
            return Path(item["executable"])
    raise ValueError("Cargo did not produce the Main test executable")


def milliseconds(duration):
    # Rust Duration's debug output uses the smallest useful unit.
    number, unit = re.fullmatch(r"([0-9.]+)(ns|µs|us|ms|s)", duration).groups()
    return float(number) * {"ns": 1e-6, "µs": 1e-3, "us": 1e-3, "ms": 1, "s": 1000}[unit]


def parse(output, units, ticks):
    def field(pattern):
        match = re.search(pattern, output, re.MULTILINE)
        if not match:
            raise ValueError(f"Missing traffic result matching {pattern!r}\n{output[-1500:]}")
        return match.groups()

    field(r"^test result: ok\. 1 passed; 0 failed;")
    moved, = field(rf"^world_scenarios perf \(Enhanced\): {units} units \((\d+) moved\), .* {ticks} ticks,")
    mean, p95, p99, over = field(r"^  logic tick +([\d.]+) ms mean, (\S+) p95, (\S+) p99, (\d+) over budget")
    frame, = field(r"^  frame build +([\d.]+) ms mean")
    digest, = field(r"^  state digest +([0-9a-f]{16})$")
    # Older executables may have only displacement. Missing counts are
    # unknown, never zero. This also allows comparisons across rule changes.
    counts = {"moved": int(moved)}
    for key, label in [("closer", "closer"), ("progressed", "advanced by 5 or near goal"),
                       ("near_goal", "within 5 units of goal"),
                       ("stalled", "active within 6 ground units for at least 90 consecutive ticks"),
                       ("patience_ge_90", "stalled for 3 s or more")]:
        match = re.search(rf"(\d+) {label}", output)
        if match:
            counts[key] = int(match[1])
    return dict(digest=digest, counts=counts, over_budget=int(over), mean_ms=float(mean),
                p95_ms=milliseconds(p95), p99_ms=milliseconds(p99), frame_ms=float(frame))


def child_cpu_seconds():
    times = os.times()
    return times.children_user + times.children_system


def measure(binary, units, ticks):
    env = dict(os.environ, RUST_MIN_STACK="16777216", WORLD_SCENARIO_UNITS=str(units),
               WORLD_SCENARIO_TICKS=str(ticks), WORLD_SCENARIO_CELL_SIZE="40",
               WORLD_SCENARIO_RULES="enhanced")
    env.pop("WORLD_SCENARIO_TRACE", None)
    before = child_cpu_seconds()
    result = subprocess.run(
        [str(binary.resolve()), "--ignored", "--test-threads=1", "--nocapture", SCENE],
        cwd=ROOT / "Code/Main", env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
    )
    if result.returncode:
        sys.stderr.write(result.stdout)
        result.check_returncode()
    sample = parse(result.stdout, units, ticks)
    if os.name == "posix":
        sample["process_cpu_ms_per_tick"] = (child_cpu_seconds() - before) * 1000 / ticks
    return sample


def same_result(a, b):
    return a["digest"] == b["digest"] and a["counts"] == b["counts"]


def summarize(samples):
    first = samples[0]
    for sample in samples[1:]:
        if not same_result(first, sample):
            raise ValueError(f"Traffic diverged between repeats of one build: {first} vs {sample}")
    timing = {key: round(statistics.median(row[key] for row in samples), 4)
              for key in ("mean_ms", "p95_ms", "p99_ms", "frame_ms", "process_cpu_ms_per_tick")
              if key in first}
    return dict(digest=first["digest"], **first["counts"], **timing,
                over_budget=sum(row["over_budget"] for row in samples))


def violations(current, *, min_progressed=None, min_near_goal=None, max_stalled=None, max_p95_ms=None):
    """A fast tick can hide stalled orders. Check both on the current build."""
    for key, lower, limit in [
        ("progressed", True, min_progressed),
        ("near_goal", True, min_near_goal),
        ("stalled", False, max_stalled),
        ("p95_ms", False, max_p95_ms),
    ]:
        if limit is None:
            continue
        value = current.get(key)
        if value is None:
            yield f"missing {key} in current executable"
        elif (value < limit if lower else value > limit):
            yield f"{key} was {value}, expected {'at least' if lower else 'at most'} {limit}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--require-same-result", action="store_true",
                        help="fail if a performance change alters the baseline digest or route counts")
    parser.add_argument("--units", nargs="+", type=int, default=[400, 1024])
    parser.add_argument("--ticks", type=int, default=300)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--min-progressed", type=int, help="minimum movers five units closer or near their goal")
    parser.add_argument("--min-near-goal", type=int, help="minimum movers within five units of their goal")
    parser.add_argument("--max-stalled", type=int, help="maximum active movers within six ground units of an anchor for 90 consecutive ticks at the end")
    parser.add_argument("--max-p95-ms", type=float, help="maximum median p95 simulation tick in milliseconds")
    args = parser.parse_args()
    if args.require_same_result and not args.baseline:
        parser.error("--require-same-result needs --baseline")
    if min(args.ticks, args.repeats, *args.units) < 1:
        parser.error("ticks, repeats and unit counts must be positive")
    for name, minimum in [("--min-progressed", args.min_progressed), ("--min-near-goal", args.min_near_goal)]:
        if minimum is not None and not 0 <= minimum <= min(args.units):
            parser.error(f"{name} must be between zero and the smallest crowd size")
    if args.max_stalled is not None and args.max_stalled < 0:
        parser.error("--max-stalled must be nonnegative")
    if args.max_p95_ms is not None and not (math.isfinite(args.max_p95_ms) and args.max_p95_ms > 0):
        parser.error("--max-p95-ms must be a positive finite duration")
    binaries = [("baseline", args.baseline)] if args.baseline else []
    binaries.append(("current", args.binary or build()))
    for label, path in binaries:
        print(label, path, file=sys.stderr)
    failures = []
    for units in args.units:
        trials = {name: [] for name, _ in binaries}
        for i in range(args.repeats):
            for name, binary in (reversed(binaries) if i % 2 else binaries):
                trials[name].append(measure(binary, units, args.ticks))
        report = {name: summarize(rows) for name, rows in trials.items()}
        print(json.dumps(dict(units=units, ticks=args.ticks, repeats=args.repeats, **report)), flush=True)
        if args.require_same_result and not same_result(trials["baseline"][0], trials["current"][0]):
            failures.append(f"{units} movers: state digest or route counts changed")
        for failure in violations(
            report["current"], min_progressed=args.min_progressed, min_near_goal=args.min_near_goal,
            max_stalled=args.max_stalled, max_p95_ms=args.max_p95_ms,
        ):
            failures.append(f"{units} movers: {failure}")
    if failures:
        sys.exit("\n".join(failures))


if __name__ == "__main__":
    main()
