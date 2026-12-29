"""Build your own module or evaluate compiled Wasm submissions with a clean judge."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import secrets
import shutil
import statistics
import subprocess
import sys
import tempfile

from arena import split
from report import write_html

ROOT = Path(__file__).resolve().parents[1]
VERSION = "traffic-0.2"
TARGET = "wasm32-unknown-unknown"
MAX_BYTES = 4 * 1024 * 1024


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(data, indent=2, allow_nan=False) + "\n"
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False, encoding="utf-8") as tmp:
        tmp.write(text)
    os.replace(tmp.name, path)


def build(module=None):
    args = ["cargo", "build", "--locked", "--release", "--message-format=json-render-diagnostics"]
    if module is None:
        args += ["--features", "judge", "--bin", "traffic-challenge"]
    else:
        args += ["--target", TARGET, "--lib"]
        if module != "starter":
            args += ["--features", module]
    result = subprocess.run(args, cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True)
    for line in result.stdout.splitlines():
        e = json.loads(line)
        if e["reason"] != "compiler-artifact":
            continue
        if module is None and e["target"]["name"] == "traffic-challenge" and e.get("executable"):
            return Path(e["executable"])
        if module is not None and e["target"]["name"] == "traffic_challenge":
            return next(Path(f) for f in e["filenames"] if f.endswith(".wasm"))
    raise ValueError("Cargo did not produce the requested artifact")


def pack(seeds, orders):
    return {"benchmark": VERSION, "seeds": seeds, "orders": orders}


def validate(manifest):
    if not isinstance(manifest, dict) or manifest.get("benchmark") != VERSION:
        raise ValueError("wrong benchmark version")
    for field in ("seeds", "orders"):
        values = manifest[field]
        if (not isinstance(values, list) or not values
                or any(type(v) is not int or not 0 <= v < 2**64 for v in values)
                or len(set(values)) != len(values)):
            raise ValueError(f"{field} must contain distinct unsigned 64-bit integers")


def measure(binary, module, scene, seed, order, names, repeats, timeout):
    """Every repeat starts fresh. Retain raw timing samples and compare outcomes."""
    args = [str(binary), scene, "--wasm", str(module), "--seed", str(seed),
            "--order", str(order), "--json"]
    rows = []
    for _ in range(repeats):
        result = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
        if result.returncode:
            raise ValueError(f"seed {seed}, order {order}: {result.stderr.strip()[:800]}")
        trial = json.loads(result.stdout)
        if [r["scene"] for r in trial] != names:
            raise ValueError("incomplete course list")
        for i, r in enumerate(trial):
            if (r["benchmark"], r["seed"], r["order"]) != (VERSION, seed, order):
                raise ValueError("unexpected report identity")
            timing = {key: r.pop(key) for key in ("planner", "tick")}
            if len(rows) <= i:
                rows.append({"result": r, "timings": []})
            if rows[i]["result"] != r:
                raise ValueError(f"nonrepeatable outcome on {names[i]}, seed {seed}, order {order}")
            rows[i]["timings"].append(timing)
    return rows


def summarize(rows):
    outcomes = [r["result"]["outcome"] for r in rows]
    # Cartesian packs have equal order counts per seed and equal seeds per family.
    p95 = max(statistics.median(t["tick"]["p95_ms"] for t in row["timings"]) for row in rows)
    peak = max(statistics.median(t["tick"]["peak_ms"] for t in row["timings"]) for row in rows)
    walls = sum(o["wall_ticks"] for o in outcomes)
    return {
        "score": statistics.mean(o["score"] for o in outcomes),
        "settled": sum(o["settled"] for o in outcomes),
        "ordered": sum(o["ordered"] for o in outcomes),
        "mean_worst_formation": statistics.mean(o["worst_formation"] for o in outcomes),
        "final_overlaps": sum(o["final_overlaps"] for o in outcomes),
        "wall_ticks": walls,
        "worst_p95_ms": p95,
        "worst_peak_ms": peak,
        "within_budget": not walls and p95 <= 1000 / 30 and peak <= 250,
    }


def freeze(path, dest):
    if path.suffix != ".wasm" or path.is_symlink() or not path.is_file():
        raise ValueError("submit a regular .wasm file")
    with path.open("rb") as f:
        data = f.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES or data[:4] != b"\0asm":
        raise ValueError("expected a Wasm module up to 4 MiB")
    dest.write_bytes(data)
    return digest(data)


def compare(args):
    if args.out.suffix != ".json" or (args.pack and args.out.resolve() == args.pack.resolve()):
        raise ValueError("choose a separate .json report path")
    if args.repeat < 1 or not math.isfinite(args.timeout) or args.timeout <= 0:
        raise ValueError("positive repeat count and timeout required")
    manifest = json.loads(args.pack.read_text()) if args.pack else pack([0, 137], [0, 1])
    validate(manifest)
    if len({p.name for p in args.modules}) != len(args.modules):
        raise ValueError("give each module a distinct filename")
    # A concurrent native cargo run can replace target/release/traffic-challenge.
    # Keep the exact executable whose digest is recorded throughout the round.
    with tempfile.TemporaryDirectory() as tmp:
        source = build()
        binary = Path(tmp) / source.name
        shutil.copy2(source, binary)
        return run_round(args, manifest, binary, Path(tmp))


def run_round(args, manifest, binary, work):
    names = subprocess.check_output([binary, "--list"], text=True).splitlines()
    if args.scene != "all":
        if args.scene not in names + ["stress"]:
            raise ValueError("unknown scene")
        names = [args.scene]
    results = []
    report = {"pack": manifest, "scene": args.scene, "repeat": args.repeat,
              "timeout_seconds": args.timeout, "judge_sha256": digest(binary.read_bytes()),
              "rustc": subprocess.check_output(["rustc", "-V"], text=True, cwd=ROOT).strip(),
              "machine": platform.platform(), "contestants": results}
    for i, path in enumerate(args.modules):
        entry = {"name": path.name}
        try:
            entry["sha256"] = freeze(path, work / str(i))
        except (ValueError, OSError) as error:
            entry["error"] = str(error)
        results.append(entry)
    for i, entry in enumerate(results):
        if "error" not in entry:
            try:
                rows = []
                for seed in manifest["seeds"]:
                    for order in manifest["orders"]:
                        print(f"{entry['name']}  seed {seed}  order {order}", file=sys.stderr)
                        rows.extend(measure(binary, work / str(i), args.scene, seed, order,
                                            names, args.repeat, args.timeout))
                entry["cases"] = rows
                entry["courses"] = {n: summarize([r for r in rows if r["result"]["scene"] == n])
                                    for n in names}
                entry["summary"] = summarize(rows)
            except (ValueError, OSError, subprocess.TimeoutExpired) as error:
                entry["error"] = str(error)
        if "error" in entry:
            print(f"{entry['name']} failed: {entry['error']}", file=sys.stderr)
    save(args.out, report)
    valid = [e for e in results if "summary" in e]
    valid.sort(key=lambda e: (e["summary"]["within_budget"], e["summary"]["score"]), reverse=True)
    write_html(report, args.out.with_suffix(".html"))
    for entry in valid:
        s = entry["summary"]
        label = "pass" if s["within_budget"] else "over budget"
        print(f"{entry['name']:<23} {s['score']:6.2f}  {s['settled']}/{s['ordered']} settled  "
              f"worst p95 {s['worst_p95_ms']:.2f} ms  {label}")
    return int(len(valid) != len(results))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="action")
    copies = commands.add_parser("split", help="create new independent contestant checkouts")
    copies.add_argument("paths", nargs="+", type=Path)
    emit = commands.add_parser("build", help="compile your local trusted checkout")
    emit.add_argument("out", type=Path)
    emit.add_argument("--baseline", choices=["direct", "flow", "starter"], default="starter")
    generate = commands.add_parser("pack", help="create a fresh organizer-only evaluation pack")
    generate.add_argument("out", type=Path)
    generate.add_argument("--layouts", type=int, default=4)
    judge = commands.add_parser("judge", help="run only compiled modules against this judge")
    judge.add_argument("modules", nargs="+", type=Path)
    judge.add_argument("--pack", type=Path)
    judge.add_argument("--repeat", type=int, default=1)
    judge.add_argument("--scene", default="all")
    judge.add_argument("--timeout", type=float, default=120)
    judge.add_argument("--out", type=Path, default=Path("runs/results.json"))
    args = parser.parse_args()
    if args.action == "split":
        split(args.paths)
    elif args.action == "build":
        if args.out.suffix != ".wasm":
            parser.error("choose a .wasm filename")
        artifact = build(args.baseline)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(artifact, args.out)
        print(f"{args.out}  {digest(args.out.read_bytes())}")
    elif args.action == "pack":
        if not 1 <= args.layouts <= 256 or args.out.exists() or args.out.suffix != ".json":
            parser.error("choose 1–256 layouts and a new .json file")
        seeds = secrets.SystemRandom().sample(range(1024, 2**50), args.layouts)
        save(args.out, pack([v * 8 + secrets.randbelow(8) for v in seeds], [0, 1]))
        print(f"Pack SHA-256  {digest(args.out.read_bytes())}")
    else:
        return compare(args)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"bench: {error}")
