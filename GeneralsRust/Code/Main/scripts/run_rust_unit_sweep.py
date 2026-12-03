#!/usr/bin/env python3
"""Run an unfiltered Rust library suite and rerun its failures in fresh processes."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile


WORKSPACE = Path(__file__).resolve().parents[3]
RESULT = re.compile(
    r"^test result: (?P<status>ok|FAILED)\. (?P<passed>\d+) passed; "
    r"(?P<failed>\d+) failed; (?P<ignored>\d+) ignored; \d+ measured; "
    r"(?P<filtered>\d+) filtered out;[^\n]*$",
    re.MULTILINE,
)


def build_suite(package: str, logs: Path) -> tuple[Path, Path]:
    build_log = logs / "cargo.jsonl"
    cargo = [
        "cargo", "test", "--locked", "-p", package, "--lib", "--no-run",
        "--message-format=json-render-diagnostics",
    ]
    with build_log.open("w", encoding="utf-8") as output:
        subprocess.run(cargo, cwd=WORKSPACE, stdout=output, check=True)
    executables = []
    for line in build_log.read_text(encoding="utf-8").splitlines():
        message = json.loads(line)
        if (message.get("reason") == "compiler-artifact"
                and message["profile"]["test"] and message["executable"]):
            executables.append((Path(message["executable"]), Path(message["manifest_path"]).parent))
    if len(executables) != 1:
        raise ValueError(f"expected one Cargo test executable, got {len(executables)}")
    return executables[0]


def suite_result(output: str) -> tuple[dict[str, int], list[str]]:
    summaries = list(RESULT.finditer(output))
    if not summaries:
        raise ValueError("test suite did not complete")
    summary = summaries[-1]
    counts = {key: int(summary[key]) for key in ("passed", "failed", "ignored", "filtered")}
    failures = []
    if counts["failed"]:
        # Nested test processes can print their own failure lists. The final
        # list above the parent summary is the authoritative failing set.
        _, heading, names = output[:summary.start()].rpartition("\nfailures:\n")
        failures = [name.strip() for name in names.splitlines() if name.strip()]
        if not heading or len(set(failures)) != len(failures) or len(failures) != counts["failed"]:
            raise ValueError("test summary and final failure list disagree")
    return counts, failures


def run_tests(binary: Path, package_dir: Path, args: list[str], log: Path, timeout: int) -> int | None:
    with log.open("w", encoding="utf-8") as output, subprocess.Popen(
        [str(binary), "--color", "never", *args], cwd=package_dir,
        stdout=output, stderr=subprocess.STDOUT, start_new_session=os.name == "posix",
    ) as process:
        try:
            return process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            if os.name == "posix":
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                process.kill()
            return None


def run_suite(binary: Path, package_dir: Path, logs: Path, timeout: int, exact_timeout: int) -> bool:
    suite_log = logs / "suite.log"
    result = run_tests(binary, package_dir, [], suite_log, timeout)
    if result is None:
        raise ValueError("test suite timed out")
    output = suite_log.read_text(encoding="utf-8", errors="replace")
    counts, failures = suite_result(output)
    started = re.search(r"^running (\d+) tests?$", output, re.MULTILINE)
    completed = counts["passed"] + counts["failed"] + counts["ignored"]
    if (counts["filtered"] or counts["passed"] + counts["failed"] == 0
            or started is None or int(started[1]) != completed):
        raise ValueError("expected a complete unfiltered suite with at least one executed test")
    report = {"executable": str(binary), "suite": counts, "exit_code": result, "reruns": []}
    for index, name in enumerate(failures, 1):
        exact_log = logs / f"exact-{index:03}.log"
        exact = run_tests(
            binary, package_dir, [name, "--exact", "--test-threads=1"], exact_log, exact_timeout,
        )
        isolated = "timed out" if exact is None else "incomplete"
        if exact is not None:
            try:
                exact_counts, _ = suite_result(exact_log.read_text(encoding="utf-8", errors="replace"))
                if exact == 0 and exact_counts["passed"] == 1 and exact_counts["failed"] == 0:
                    isolated = "passed"
                elif exact != 0 and exact_counts["passed"] == 0 and exact_counts["failed"] == 1:
                    isolated = "failed"
            except ValueError:
                pass
        report["reruns"].append({"test": name, "isolated": isolated, "log": exact_log.name})
        print(f"{isolated:>10}  {name}", flush=True)
    (logs / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(f'{counts["passed"]} passed, {counts["failed"]} failed, {counts["ignored"]} ignored')
    return result == 0 and counts["failed"] == 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", choices=("gamelogic", "generals_main"))
    parser.add_argument("--timeout-seconds", type=int, default=1800)
    parser.add_argument("--exact-timeout-seconds", type=int, default=120)
    args = parser.parse_args()
    if min(args.timeout_seconds, args.exact_timeout_seconds) < 1:
        parser.error("timeouts must be positive")

    output = WORKSPACE / "target" / "unit-sweeps"
    output.mkdir(parents=True, exist_ok=True)
    logs = Path(tempfile.mkdtemp(prefix=f"{args.package}-", dir=output))
    print(f"Logs in {logs}", flush=True)
    try:
        binary, package_dir = build_suite(args.package, logs)
        return 0 if run_suite(
            binary, package_dir, logs, args.timeout_seconds, args.exact_timeout_seconds,
        ) else 1
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
