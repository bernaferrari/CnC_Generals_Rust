"""Build a static release site from the public benchmark runs and source archive."""
import argparse
from io import BytesIO
from itertools import groupby
import json
from pathlib import Path, PurePosixPath
from math import degrees
import re
import shutil
import stat
import subprocess
import tempfile
import zipfile

import bench
from report import write_html
from release_validation import validate_recording

ARCHIVE = "TrafficChallenge-0.5.zip"
STANDARD = bench.STANDARD
EXTREME = [f"stress-{n}" for n in (100, 1000, 5000, 10000, 25000, 50000, 100000)]
PUBLIC = {
    "reference": ("all", STANDARD, [0, 137], [0, 1], {"starter", "direct", "flow", "hybrid"}),
    "orders": ("tactics", ["screen", "waypoints", "scatter", "peel", "hull-down"], [0], [0], {"starter", "hybrid"}),
    "control": ("control", ["attack-move","command-spam","make-room","kite","squeeze","unreachable"], [0], [0], {"starter","hybrid"}),
    "dynamics": ("dynamics", ["artillery","reinforcements","wreck","factory-rush","slick"], [0], [0], {"starter","hybrid"}),
    "groups": ("groups", ["rally","occupied-rally","split-front"], [0], [0], {"starter","hybrid"}),
    "logistics": ("logistics", ["supply","repair","transport","tunnel","overpass"], [0], [0], {"starter","hybrid"}),
    "scale": ("scale", ["idle-city", "shared-front", "independent-posts", "local-closure",
                        "order-burst", "nearby-orders", "clusters", "attrition"],
              [0], [0], {"starter", "hybrid"}),
    "endurance": ("endurance", ["marathon", "long-haul"], [0], [0], {"starter", "hybrid"}),
    "scaling": ("extreme", EXTREME, [0], [0], {"direct", "hybrid"}),
}
# Evaluated separately with the mixed-vehicle judge. The original series
# still requires one identical judge and one binary per planner throughout.
ARMOR = ("armor", ["mixed-armor", "passing", "backout", "regroup", "right-of-way"],
         [0, 9, 194, 683, 724, 8085, 98310, 263455], [0, 1],
         {"starter", "hybrid", "flow", "direct"})
SAMPLE = ("parking", 137, 0)
MARKER = '<script id="traffic-data" type="application/json">'
MEMORY_LIMIT = "Exceeded the 64 MiB Wasm memory limit."


def check_public(data, name):
    suite, courses, seeds, orders, solvers = ARMOR if name == "armor" else PUBLIC[name]
    if (data["pack"] != bench.pack(seeds, orders) or data["scene"] != suite
            or sorted(data["courses"]) != sorted(courses)):
        raise ValueError(f"{name} must use only the public courses, seeds and orders")
    entries = data["contestants"]
    if len(entries) != len(solvers) or {e["name"] for e in entries} != {s + ".wasm" for s in solvers}:
        raise ValueError(f"missing or unexpected solver in {name}")
    digests = [data.get("judge_sha256"), *(e.get("sha256") for e in entries)]
    if any(not isinstance(d, str) or not re.fullmatch(r"[a-f0-9]{64}", d) for d in digests):
        raise ValueError(f"missing or invalid judge or solver digest in {name}")
    failures = [e for e in entries if "error" in e]
    if len(failures) == len(entries):
        raise ValueError(f"no completed run in {name}")
    for entry in failures:
        # Keep resource disqualifications visible. Never copy raw trap output
        # (which can contain local paths) or publish an infrastructure failure.
        limit = re.search(r"forcing trap when growing memory to (\d+) bytes$", entry["error"])
        exceeded = entry["error"] == MEMORY_LIMIT or (limit and int(limit[1]) > 64 * 2**20)
        if name not in {"scale", "endurance", "scaling"} or not exceeded:
            raise ValueError(f"unexpected failure in {name}")
        entry["error"] = MEMORY_LIMIT
    return {e["name"][:-5]: e for e in entries}


def source_files():
    """Public sources only. Never include arbitrary manifests, runs or build folders."""
    files = {
        "Cargo.toml", "Cargo.lock", "AGENTS.md", "README.md", "PROTOCOL.md", "PILOT.md",
        "CONTROL.md", "BATTLEFIELD.md", "PERFORMANCE.md", "TRACES.md", "LOGISTICS.md",
        ".gitignore", "web/package.json", "web/package-lock.json", "web/tsconfig.json",
        "web/components.json", "web/.prettierrc", "web/build.mjs", "web/NOTICE.txt",
        "web/public/mark.svg", "web/public/intersection.webp",
    }
    for pattern in ("LICENSE", "LICENSE.md", "src/**/*.rs", "src/player.html", "src/replay/*.css",
                    "src/replay/*.js", "tests/**/*.rs", "scripts/*.py", "scripts/*.css",
                    "isolation/Dockerfile*", "isolation/*.md", "isolation/*.sh", "isolation/*.py",
                    "web/src/**/*.ts", "web/src/**/*.tsx", "web/src/**/*.css"):
        files.update(p.relative_to(bench.ROOT).as_posix() for p in bench.ROOT.glob(pattern)
                     if p.is_file())
    return files


def check_archive(path):
    """Require a complete copy of the source tree used to build the release."""
    with zipfile.ZipFile(path) as archive:
        manifests = [PurePosixPath(i.filename) for i in archive.infolist()
                     if not i.is_dir() and PurePosixPath(i.filename).name == "Cargo.toml"]
        if len(manifests) != 1:
            raise ValueError("expected one Cargo.toml in source archive")
        root = manifests[0].parent
        expected = source_files()
        directories = {str(parent) for name in expected for parent in (root / name).parents}
        for item in archive.infolist():
            member = PurePosixPath(item.filename)
            kind = stat.S_IFMT(item.external_attr >> 16)
            if (member.is_absolute() or ".." in member.parts or "\\" in item.filename
                    or item.filename != str(member) + ("/" if item.is_dir() else "")
                    or kind not in (0, stat.S_IFDIR if item.is_dir() else stat.S_IFREG)):
                raise ValueError(f"invalid source archive entry: {item.filename}")
            if item.is_dir():
                if str(member) not in directories:
                    raise ValueError(f"unexpected directory in release archive: {member}")
                continue
            name = str(member.relative_to(root))
            if name not in expected:
                raise ValueError(f"unexpected or duplicate release source: {member}")
            expected.remove(name)
            source = bench.ROOT / name
            if (source.is_symlink() or item.file_size != source.stat().st_size
                    or archive.read(item) != source.read_bytes()):
                raise ValueError(f"release source differs from checkout: {name}")
        if expected:
            raise ValueError(f"missing release source: {min(expected)}")


def replay(path, entry, sample=SAMPLE):
    source = path.read_text(encoding="utf-8")
    body, closing, _ = source.partition(MARKER)[2].partition("</script>")
    if not closing:
        raise ValueError(f"{path.name} has no complete recording")
    data = json.loads(body)
    expected = next(row["result"] for row in entry["cases"]
                    if tuple(row["result"][key] for key in ("scene", "seed", "order")) == sample)
    try:
        validate_recording(data, expected)
    except (KeyError, IndexError, AttributeError, TypeError, ValueError, OverflowError) as error:
        raise ValueError(f"{path.name}: invalid recording ({error})") from error
    return data


def player(data, peers=None):
    # Keep the viewer trusted and discard any unrelated HTML around imported data.
    src = bench.ROOT / "src"
    page = (src / "player.html").read_text(encoding="utf-8")
    # Shared release assets enhance the standalone viewer. The embedded
    # player still contains its own controls for single-file distribution.
    page = page.replace("<style>", '<link rel="stylesheet" href="styles.css">'
                        '<script defer src="replay-controls.js"></script><style>', 1)
    for key, file in (("STYLE", "player.css"), ("MODEL", "model.js"),
                      ("DRAW", "draw.js"), ("CONTROLS", "controls.js")):
        page = page.replace(f"/*{key}*/", (src / "replay" / file).read_text(encoding="utf-8"))
    raw = json.dumps(data, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c")
    page = page.replace("/*DATA*/", raw)
    if peers:
        # The viewer also uses MARKER as a literal in its file import parser.
        payload = json.dumps(peers, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c")
        page = page.replace(MARKER, f'<script id="peers" type="application/json">{payload}</script>\n' + MARKER, 1)
    return page


def preview(name, recording):
    """Sample the recorded map and trajectories for a small, static thumbnail."""
    scene = recording["scene"]
    grid = scene["grid"]
    cell, width = grid["cell"], grid["width"]
    frames = recording["frames"]
    end = len(frames) * 2 // 3
    changes = scene["rules"].get("ground_changes", [])
    if name == "artillery" and changes:
        # Show the evacuation while the blast area is still active.
        tick = changes[len(changes)//2]["tick"]
        end = next((i for i, f in enumerate(frames) if f["tick"] > tick), end)
    ground = grid["ground"].copy()
    for change in changes:
        if change["tick"] < frames[end]["tick"]:
            for index in change["cells"]:
                ground[index] = change["ground"]
    stride = max(1, end // 18)

    def cells(mask, value):
        # Draw contiguous tiles as one rectangle per run, keeping rows separate.
        paths = []
        for start in range(0, len(mask), width):
            x, y = 0, start // width * cell
            for tile, run in groupby(mask[start:start+width]):
                span = sum(1 for _ in run) * cell
                if tile == value:
                    paths.append(f"M{x:g} {y:g}h{span:g}v{cell:g}h-{span:g}Z")
                x += span
        return "".join(paths)

    tracks = []
    for i, actor in enumerate(scene["agents"]):
        k = i * 3
        # Never draw a false trajectory across a boarding or spawn gap.
        start = next((j + 1 for j in range(end, -1, -1)
                      if frames[j]["poses"][k] == -(2**31)), 0)
        if start > end:
            continue
        trail = frames[start:end:stride] + [frames[end]]
        points = " ".join(f"{round(f['poses'][k]/10)},{round(f['poses'][k+1]/10)}"
                          for f in trail)
        x, y, angle = trail[-1]["poses"][k:k+3]
        length, radius = recording["actors"][i][:2]
        tracks.append(dict(group=actor["group"], kind=actor["kind"], points=points, x=x/10, y=y/10,
                           angle=round(degrees(angle / 1000)), width=max(13, 3*length),
                           height=max(13, 3*radius)))
    zone = scene["rules"]["capture"]
    return dict(name=name, count=len(scene["agents"]), facility=scene["rules"].get("facility"), seconds=scene["ticks"] / recording["hz"],
                width=width*cell, height=grid["height"]*cell, tracks=tracks,
                walls=cells(grid["blocked"], True), danger=cells(ground, "Exposed"),
                pickup=[*zone["center"], zone["radius"]] if zone else None)


def summarize(entries, report):
    fields = ("score", "settled", "ordered", "control", "worst_p50_ms", "worst_p95_ms",
              "worst_p99_ms", "worst_peak_ms", "worst_late_streak", "late_ticks", "ticks",
              "within_budget", "budget_failures", "rank", "starved_cases", "peak_memory_bytes",
              "peak_tick_fuel", "jobs_per_minute", "score_ci95", "layout_count", "worst_score")
    failures = {name: e["error"] for name, e in entries.items() if "error" in e}
    completed = ((name, e) for name, e in entries.items() if "error" not in e)
    ranked = sorted(completed, key=lambda pair: (pair[1]["summary"]["rank"] or 99,
                                                  -pair[1]["summary"]["score"]))
    rows = [dict(planner=name, scaling=e["scaling"], **{k: e["summary"][k] for k in fields})
            for name, e in ranked]
    return dict(courses=len(ranked[0][1]["courses"]), cases=len(ranked[0][1]["cases"]),
                rows=rows, failures=failures, repeats=report["repeat"], machine=report["machine"])


def sample_planner(name, sample):
    course = sample["scene"]["name"]
    if course == "parking":
        return name
    if course in ARMOR[1]:
        return name.removeprefix(course + "-")
    return "starter"


def copy_guides(site):
    """Keep relative links usable offline, restricted to the verified source archive."""
    allowed = source_files()
    pending = {"README.md", "PROTOCOL.md", "CONTROL.md", "BATTLEFIELD.md",
               "PERFORMANCE.md", "TRACES.md", "LOGISTICS.md", "PILOT.md"}
    copied = set()
    while pending:
        name = pending.pop()
        if name in copied:
            continue
        if name not in allowed:
            raise ValueError(f"missing or unpublished guide link: {name}")
        copied.add(name)
        source = bench.ROOT / name
        (site / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, site / name)
        if source.suffix == ".md":
            for link in re.findall(r"\]\(([^)]*)\)", source.read_text(encoding="utf-8")):
                target = link.partition("#")[0]
                if target and not target.startswith(("https://", "http://")):
                    pending.add((source.parent / target).resolve().relative_to(bench.ROOT).as_posix())


def website(site, summaries, samples, blob):
    web = bench.ROOT / "web"
    if not (web / "node_modules").is_dir():
        raise ValueError("install website dependencies with npm ci --prefix web")
    subprocess.run(["npm", "run", "build"], cwd=web, check=True)
    data = dict(archive=ARCHIVE, digest=bench.digest(blob), version=bench.VERSION.removeprefix("traffic-"),
                suites=summaries,
                replays=[dict(preview(name, d), course=d["scene"]["name"], planner=sample_planner(name, d),
                              settled=d["report"]["outcome"]["settled"])
                         for name, d in samples.items()])
    page = subprocess.run(["node", "dist/render.cjs"], cwd=web, check=True,
                          input=json.dumps(data, allow_nan=False), text=True, stdout=subprocess.PIPE)
    shutil.copytree(web / "dist/site", site, dirs_exist_ok=True)
    copy_guides(site)
    (site / "index.html").write_text(page.stdout, encoding="utf-8")


def publish_suite(site, name, data, summaries):
    entries = check_public(data, name)
    summaries[name] = summarize(entries, data)
    bench.save(site / f"{name}.json", data)
    (site / f"{name}.json").chmod(0o644)
    write_html(data, site / f"{name}.html", suite=name)
    return entries


def publish_armor(root, site, summaries, samples):
    data = bench.load_report(root / "comparison.json")
    entries = publish_suite(site, "armor", data, summaries)
    for course in ARMOR[1]:
        scene = None
        for planner in ("starter", "hybrid", "flow", "direct"):
            name = f"{course}-{planner}"
            recording = replay(root / "replays" / f"{name}.html",
                               entries[planner], (course, 0, 0))
            if scene is not None and scene != recording["scene"]:
                raise ValueError(f"inconsistent initial scene for {course}")
            scene = recording["scene"]
            samples[name] = recording
            (site / f"{name}.replay.html").write_text(player(recording), encoding="utf-8")


def publish(runs, destination, archive, armor=None):
    if destination.exists() or destination.is_symlink():
        raise ValueError("choose a new destination directory")
    blob = archive.read_bytes()
    check_archive(BytesIO(blob))
    entries = {}
    summaries = {}
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        site = Path(tmp) / "site"
        site.mkdir()
        judge = None
        modules = {}
        for name in PUBLIC:
            data = bench.load_report(runs / f"{name}.json")
            entries[name] = publish_suite(site, name, data, summaries)
            if judge is None:
                judge = data["judge_sha256"]
            if judge != data["judge_sha256"]:
                raise ValueError("public reports must use the same judge binary")
            for entry in entries[name].values():
                digest = modules.setdefault(entry["name"], entry["sha256"])
                if entry["sha256"] != digest:
                    raise ValueError(f"different builds for {entry['name']}")
        samples = {}
        for name in ("starter", "hybrid"):
            filename = f"{name}.replay.html"
            samples[name] = replay(runs / filename, entries["reference"][name])
            (site / filename).write_text(player(samples[name]), encoding="utf-8")
        if samples["starter"]["scene"] != samples["hybrid"]["scene"]:
            raise ValueError("replays must share the same initial scene")
        for name, report, seed in (("intersection", "reference", 137),
                                   ("artillery", "dynamics", 0), ("transport", "logistics", 0),
                                   ("screen", "orders", 0), ("scatter", "orders", 0),
                                   ("airdrop", "reference", 137), ("crossfire", "reference", 137)):
            filename = f"{name}.replay.html"
            samples[name] = replay(runs / filename, entries[report]["starter"], (name, seed, 0))
            (site / filename).write_text(player(samples[name]), encoding="utf-8")
        if armor is not None:
            publish_armor(armor, site, summaries, samples)
        # One standalone multi-run viewer per comparable course. Individual
        # downloads remain small and work as inputs to the native file picker.
        for course in ["parking", *(ARMOR[1] if armor else [])]:
            peers = {sample_planner(name, sample): sample for name, sample in samples.items()
                     if sample["scene"]["name"] == course}
            primary = peers.pop("starter")
            (site / f"{course}.match.html").write_text(player(primary, peers), encoding="utf-8")
        website(site, summaries, samples, blob)
        (site / ARCHIVE).write_bytes(blob)
        site.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--zip", type=Path, required=True)
    parser.add_argument("--armor", type=Path, help="Separate public armor series with replays/")
    args = parser.parse_args()
    try:
        publish(args.runs, args.destination, args.zip, args.armor)
    except (OSError, ValueError, TypeError, KeyError, StopIteration, subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        parser.error(str(error) or "incomplete public release inputs")
    print(args.destination / "index.html")
