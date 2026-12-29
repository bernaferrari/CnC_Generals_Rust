"""Build your own module or evaluate compiled Wasm submissions with a clean judge."""
import argparse
import hashlib
from itertools import product
import json
import math
import os
from pathlib import Path
import platform
import secrets
import shutil
import subprocess
import sys
import tempfile
import time

from arena import split
from leaderboard import rank, summarize
from report import write_html

ROOT = Path(__file__).resolve().parents[1]
VERSION = "traffic-0.5"
TARGET = "wasm32-unknown-unknown"
MAX_BYTES = 4 * 1024 * 1024
PUBLIC_SEEDS = (0, 137)
PRACTICE = ("open gate through intersection warehouse chicane bypass merge evacuation "
            "redirect thousand legion dispatch collapse manhattan emergency reversal "
            "escort gridlock parking rush construction deadline").split()
STANDARD = PRACTICE + "airdrop withdrawal relief causeway crossfire civilian motorpool".split()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def save(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = json.dumps(data, indent=2, allow_nan=False) + "\n"
    with tempfile.NamedTemporaryFile("w", dir=path.parent, delete=False, encoding="utf-8") as tmp:
        tmp.write(text)
    os.replace(tmp.name, path)


def check_output(path, inputs):
    """Keep both generated artifacts separate from every input and each other."""
    destinations = (path, path.with_suffix(".html"))
    sources = {p.resolve() for p in inputs if p is not None}
    if path.suffix != ".json" or any(p.is_symlink() or p.resolve() in sources for p in destinations):
        raise ValueError("choose a separate .json report path and .html sibling")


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


def practice_suite(scene, courses):
    """A blind judge and a full judge both call their default suite 'all'."""
    if scene != "all":
        return False
    if sorted(courses) == sorted(PRACTICE):
        return True
    if sorted(courses) != sorted(STANDARD):
        raise ValueError("expected the complete practice or standard suite")
    return False


def load_report(path):
    """Recompute rankings from raw cases before sharing or scoring a ledger."""
    data = json.loads(path.read_bytes())
    manifest = data["pack"]
    validate(manifest)
    courses, repeat = data["courses"], data["repeat"]
    if not courses or len(set(courses)) != len(courses) or type(repeat) is not int or repeat <= 0:
        raise ValueError("invalid course or repetition manifest")
    data["practice"] = practice_suite(data["scene"], courses)
    expected = set(product(courses, manifest["seeds"], manifest["orders"]))
    names = set()
    for entry in data["contestants"]:
        if entry["name"] in names:
            raise ValueError("duplicate module filename")
        names.add(entry["name"])
        if "error" in entry:
            if "cases" in entry or "summary" in entry:
                raise ValueError("failed submissions must not have scores")
            continue
        remaining = expected.copy()
        for row in entry["cases"]:
            result = row["result"]
            key = (result["scene"], result["seed"], result["order"])
            if result["benchmark"] != VERSION or key not in remaining:
                raise ValueError("unexpected or duplicate case")
            if len(row["timings"]) != repeat:
                raise ValueError("missing or extra timing samples")
            remaining.remove(key)
        if remaining:
            raise ValueError("incomplete case matrix")
    rank(data, data.get("reference"))
    return data


def measure(binary, module, scene, seed, order, names, timeout):
    """Run one repeat in a fresh process. Keep timings separate from the outcome."""
    args = [str(binary), scene, "--wasm", str(module), "--seed", str(seed),
            "--order", str(order), "--json"]
    result = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    if result.returncode:
        raise ValueError(f"seed {seed}, order {order}: {result.stderr.strip()[:800]}")
    trial = json.loads(result.stdout)
    if [r["scene"] for r in trial] != names:
        raise ValueError("incomplete course list")
    rows = []
    for r in trial:
        if (r["benchmark"], r["seed"], r["order"]) != (VERSION, seed, order):
            raise ValueError("unexpected report identity")
        timing = {key: r.pop(key) for key in ("planner", "tick")}
        rows.append({"result": r, "timings": [timing]})
    return rows


def record_repeat(entry, rows, repeat):
    cases = entry.setdefault("cases", [])
    if repeat == 1:
        cases.extend(rows)
        return
    for previous, row in zip(cases[-len(rows):], rows, strict=True):
        result = row["result"]
        if previous["result"] != result:
            raise ValueError(f"nonrepeatable outcome on {result['scene']}, "
                             f"seed {result['seed']}, order {result['order']}")
        previous["timings"].extend(row["timings"])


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
    check_output(args.out, [args.pack, args.binary, *args.modules])
    if args.repeat < 1 or not math.isfinite(args.timeout) or args.timeout <= 0:
        raise ValueError("positive repeat count and timeout required")
    if args.fixed_binary and not args.binary:
        raise ValueError("--fixed-binary requires --binary")
    if args.scene == "standard":
        args.scene = "all"
    if args.reference and args.reference not in {p.name for p in args.modules}:
        raise ValueError("--reference must name a submitted module, including .wasm")
    pack_sha256 = None
    if args.pack:
        raw = args.pack.read_bytes()
        manifest = json.loads(raw)
        pack_sha256 = digest(raw)
    else:
        manifest = pack(list(PUBLIC_SEEDS), [0, 1]) if args.scene == "all" else pack([0], [0])
    validate(manifest)
    if len({p.name for p in args.modules}) != len(args.modules):
        raise ValueError("give each module a distinct filename")
    # A concurrent native cargo run can replace target/release/traffic-challenge.
    # Keep the exact executable whose digest is recorded throughout the round.
    with tempfile.TemporaryDirectory() as tmp:
        source = args.binary.resolve(strict=True) if args.binary else build()
        if args.fixed_binary:
            binary = source
        else:
            binary = Path(tmp) / "judge" / source.name
            binary.parent.mkdir()
            shutil.copy2(source, binary)
        return run_round(args, manifest, binary, Path(tmp), pack_sha256)


def course_names(binary, scene):
    try:
        version = subprocess.check_output([binary, "--judge-version"], text=True, timeout=20,
                                          stderr=subprocess.PIPE).strip()
    except subprocess.CalledProcessError as error:
        raise ValueError("expected a compatible judge built with --features judge") from error
    if version != VERSION:
        raise ValueError(f"expected {VERSION} judge, got {version}")

    def names(suite):
        return subprocess.check_output([binary, "--list", suite], text=True, timeout=20).splitlines()
    suites = ("all", "quick", "field", "tactics", "extreme", "groups", "control",
              "dynamics", "battlefield", "logistics", "scale", "endurance", "armor")
    if scene in suites:
        selected = names(scene)
        if not selected or len(set(selected)) != len(selected):
            raise ValueError("invalid course manifest")
        return selected
    if not any(scene in names(s) for s in ("all", "extras", "tactics", "battlefield", "groups", "logistics", "scale", "endurance", "armor")):
        raise ValueError("unknown scene")
    return [scene]


def schedule(entries, manifest, args, binary, work, names):
    """Interleave contestants across repeats, rotating the lead even on one layout."""
    index = 0
    for seed, order in product(manifest["seeds"], manifest["orders"]):
        for repeat in range(1, args.repeat + 1):
            active = [i for i, entry in enumerate(entries) if "error" not in entry]
            if not active:
                return
            lead = index % len(active)
            for i in active[lead:] + active[:lead]:
                entry = entries[i]
                try:
                    print(f"{entry['name']}  seed {seed}  order {order}  repeat {repeat}",
                          file=sys.stderr)
                    started = time.perf_counter()
                    before = os.times()
                    rows = measure(binary, work / str(i), args.scene, seed, order,
                                   names, args.timeout)
                    after = os.times()
                    cpu = (after.children_user - before.children_user
                           + after.children_system - before.children_system)
                    entry.setdefault("processes", []).append({
                        "seed": seed, "order": order, "repeat": repeat,
                        "wall_seconds": time.perf_counter() - started,
                        "cpu_seconds": cpu if os.name == "posix" else None,
                    })
                    record_repeat(entry, rows, repeat)
                except (ValueError, KeyError, TypeError, OSError, subprocess.TimeoutExpired) as error:
                    entry.pop("cases", None)
                    entry["error"] = str(error)
            index += 1


def run_round(args, manifest, binary, work, pack_sha256):
    names = course_names(binary, args.scene)
    entries = []
    report = {"pack": manifest, "scene": args.scene, "courses": names, "repeat": args.repeat,
              "practice": practice_suite(args.scene, names),
              "timeout_seconds": args.timeout, "judge_sha256": digest(binary.read_bytes()),
              "rustc": "Prebuilt judge" if args.binary else subprocess.check_output(
                  ["rustc", "-V"], text=True, cwd=ROOT).strip(),
              "machine": platform.platform(), "contestants": entries}
    if pack_sha256:
        report["pack_sha256"] = pack_sha256
    for i, path in enumerate(args.modules):
        entry = {"name": path.name}
        try:
            entry["sha256"] = freeze(path, work / str(i))
        except (ValueError, OSError) as error:
            entry["error"] = str(error)
        entries.append(entry)
    schedule(entries, manifest, args, binary, work, names)
    for entry in entries:
        if "error" in entry:
            print(f"{entry['name']} failed: {entry['error']}", file=sys.stderr)
    if args.fixed_binary and digest(binary.read_bytes()) != report["judge_sha256"]:
        raise ValueError("fixed judge changed during evaluation")
    valid = rank(report, args.reference)
    save(args.out, report)
    write_html(report, args.out.with_suffix(".html"))
    for entry in valid:
        s = entry["summary"]
        label = ("frontier" if s["pareto"] else "pass") if s["within_budget"] else "over budget"
        print(f"{entry['name']:<23} {s['score']:6.2f}  {s['settled']}/{s['ordered']} settled  "
              f"worst p95 {s['worst_p95_ms']:.3f} ms  {label}")
    print(f"Saved {args.out} and {args.out.with_suffix('.html')}", file=sys.stderr)
    return int(len(valid) != len(entries))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="action")
    copies = commands.add_parser("split", help="create new independent contestant checkouts")
    copies.add_argument("--blind", action="store_true", help="withhold field courses and alternative reference implementations")
    copies.add_argument("paths", nargs="+", type=Path)
    emit = commands.add_parser("build", help="compile your local trusted checkout")
    emit.add_argument("out", type=Path)
    emit.add_argument("--baseline", choices=["direct", "flow", "starter", "hybrid"], default="starter")
    generate = commands.add_parser("pack", help="create a fresh organizer-only evaluation pack")
    generate.add_argument("out", type=Path)
    generate.add_argument("--layouts", type=int, default=8)
    generate.add_argument("--orders", type=int, default=2)
    render = commands.add_parser("report", help="render a saved judge report as an offline website")
    render.add_argument("source", type=Path)
    render.add_argument("--out", type=Path, required=True)
    judge = commands.add_parser("judge", help="run only compiled modules against this judge")
    judge.add_argument("modules", nargs="+", type=Path)
    judge.add_argument("--pack", type=Path)
    judge.add_argument("--repeat", type=int, default=1)
    judge.add_argument("--scene", "--suite", default="all",
                       help="quick, field, tactics, armor, all (standard), control, dynamics, battlefield, groups, logistics, scale, endurance, extreme or course")
    judge.add_argument("--binary", type=Path, help="use a trusted prebuilt judge without Cargo")
    judge.add_argument("--fixed-binary", action="store_true",
                       help="use --binary in place on a read-only filesystem")
    judge.add_argument("--reference", help="module filename to use for paired score differences")
    judge.add_argument("--timeout", type=float, help="seconds per seed/order and repeat")
    judge.add_argument("--out", type=Path, default=Path("runs/results.json"))
    args = parser.parse_args()
    if args.action == "split":
        split(args.paths, blind=args.blind)
    elif args.action == "build":
        if args.out.suffix != ".wasm":
            parser.error("choose a .wasm filename")
        artifact = build(args.baseline)
        args.out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(artifact, args.out)
        print(f"{args.out}  {digest(args.out.read_bytes())}")
    elif args.action == "report":
        if args.out.suffix != ".html" or args.source.resolve() == args.out.resolve():
            parser.error("choose a separate .html path")
        args.out.parent.mkdir(parents=True, exist_ok=True)
        write_html(load_report(args.source), args.out)
    elif args.action == "pack":
        if not 1 <= args.orders <= 64:
            parser.error("choose 1–64 orders")
        if not 1 <= args.layouts <= 256 or args.out.exists() or args.out.suffix != ".json":
            parser.error("choose 1–256 layouts and a new .json file")
        seeds = secrets.SystemRandom().sample(range(1024, 2**50), args.layouts)
        save(args.out, pack([v * 8 + secrets.randbelow(8) for v in seeds], list(range(args.orders))))
        print(f"Pack SHA-256  {digest(args.out.read_bytes())}")
    else:
        if args.timeout is None:
            args.timeout = 600 if args.scene in ("extreme", "marathon", "surge", "scale", "endurance", "long-haul") else 120
        return compare(args)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError) as error:
        sys.exit(f"bench: {error}")
