"""Build a static release site from the public benchmark runs and source archive."""
import argparse
from io import BytesIO
import json
from pathlib import Path, PurePosixPath
from string import Template
import tempfile
import zipfile

import bench
from report import ICON, write_html

ARCHIVE = "TrafficChallenge-0.4.zip"
STANDARD = ("open gate through intersection warehouse chicane bypass merge evacuation "
            "redirect thousand legion dispatch collapse manhattan emergency reversal "
            "escort gridlock parking rush construction deadline "
            "airdrop withdrawal relief causeway crossfire civilian motorpool").split()
EXTREME = [f"stress-{n}" for n in (100, 1000, 5000, 10000, 25000, 50000, 100000)]
PUBLIC = {
    "reference": ("all", STANDARD, [0, 137], [0, 1], {"starter", "direct", "flow", "hybrid"}),
    "orders": ("tactics", ["screen", "waypoints", "scatter", "peel", "hull-down"], [0], [0], {"starter", "hybrid"}),
    "scaling": ("extreme", EXTREME, [0], [0], {"direct", "hybrid"}),
}
SAMPLE = ("parking", 137, 0)
MARKER = '<script id="traffic-data" type="application/json">'


def check_public(data, name):
    suite, courses, seeds, orders, solvers = PUBLIC[name]
    if (data["pack"] != bench.pack(seeds, orders) or data["scene"] != suite
            or sorted(data["courses"]) != sorted(courses)):
        raise ValueError(f"{name} must use only the public courses, seeds and orders")
    entries = data["contestants"]
    if ({e["name"] for e in entries} != {s + ".wasm" for s in solvers}
            or any("error" in e for e in entries)):
        raise ValueError(f"missing, failed or unexpected solver in {name}")
    return {e["name"][:-5]: e for e in entries}


def check_archive(path):
    """Reject work trees and packs accidentally bundled with the source."""
    roots = {"src", "tests", "scripts", "isolation"}
    files = {"Cargo.toml", "Cargo.lock", "AGENTS.md", "README.md", "PROTOCOL.md", "PILOT.md",
             ".gitignore", "LICENSE", "LICENSE.md"}
    with zipfile.ZipFile(path) as archive:
        names = [PurePosixPath(i.filename) for i in archive.infolist() if not i.is_dir()]
        manifests = [p for p in names if p.name == "Cargo.toml"]
        if len(manifests) != 1:
            raise ValueError("expected one Cargo.toml in source archive")
        root = manifests[0].parent
        seen = set()
        for member in names:
            p = member.relative_to(root)
            if (member.is_absolute() or ".." in member.parts or "\\" in str(p)
                    or (str(p) not in files and (p.parts[0] not in roots
                        or not (bench.ROOT / p).is_file()))
                    or p.suffix.lower() in {".json", ".wasm", ".zip", ".pyc"} or p in seen):
                raise ValueError(f"unexpected file in release archive: {member}")
            seen.add(p)
        if not {"README.md", "PROTOCOL.md", "src/solver.rs"}.issubset(map(str, seen)):
            raise ValueError("missing source or instructions in archive")
        if archive.testzip():
            raise ValueError("damaged archive")


def replay(path, entry, sample=SAMPLE):
    source = path.read_text(encoding="utf-8")
    data = json.loads(source.partition(MARKER)[2].partition("</script>")[0])
    report = data["report"]
    expected = next(row["result"] for row in entry["cases"]
                    if tuple(row["result"][key] for key in ("scene", "seed", "order")) == sample)
    if ((data["scene"]["name"], data["seed"], data["order"]) != tuple(map(str, sample))
            or any(report[k] != expected[k] for k in ("benchmark", "scene", "seed", "order", "outcome"))):
        raise ValueError(f"{path.name} does not match its public reference case")
    return data


def player(data):
    # Keep the viewer trusted and discard any unrelated HTML around imported data.
    src = bench.ROOT / "src"
    page = (src / "player.html").read_text(encoding="utf-8")
    for key, file in (("STYLE", "player.css"), ("MODEL", "model.js"),
                      ("DRAW", "draw.js"), ("CONTROLS", "controls.js")):
        page = page.replace(f"/*{key}*/", (src / "replay" / file).read_text(encoding="utf-8"))
    raw = json.dumps(data, separators=(",", ":"), allow_nan=False).replace("<", r"\u003c")
    return page.replace("/*DATA*/", raw)


def routes(data):
    """Draw actual sampled paths and oriented car hulls at sixteen simulated seconds."""
    grid = data["scene"]["grid"]
    cell, width = grid["cell"], grid["width"]
    end = data["hz"] * 16
    frames = [f["poses"] for f in data["frames"] if f["tick"] <= end]
    walls = "".join(f"M{i%width*cell:g} {i//width*cell:g}h{cell:g}v{cell:g}h-{cell:g}Z"
                    for i, b in enumerate(grid["blocked"]) if b)
    parts = [f'<path d="{walls}" fill="#597570"/>']
    for i, agent in enumerate(data["scene"]["agents"]):
        k = 3*i
        color = ("#b7fa90", "#7ad6ff")[agent["group"]]
        trail = " ".join(f"{f[k]/10:g},{f[k+1]/10:g}" for f in frames[::3])
        x, y, heading = frames[-1][k:k+3]
        length, radius = data["actors"][i][:2]
        parts.append(f'<polyline points="{trail} {x/10:g},{y/10:g}" fill="none" '
                     f'stroke="{color}" stroke-opacity=".65" stroke-width="2.4"/>'
                     f'<rect x="{-length:g}" y="{-radius:g}" width="{length*2:g}" height="{radius*2:g}" '
                     f'rx="3" fill="{color}" transform="translate({x/10:g} {y/10:g}) '
                     f'rotate({heading*0.05729578:.1f})"/>')
    return "".join(parts)


def landing(reference, scaling, samples, archive):
    rows = []
    for name, entry in sorted(reference.items(), key=lambda pair: pair[1]["summary"]["rank"] or 99):
        s = entry["summary"]
        rows.append(f'<tr><th>{name.title()}</th><td>{s["score"]:.2f}</td>'
                    f'<td>{s["settled"] / s["ordered"]:.1%}</td>'
                    f'<td>{s["worst_p95_ms"]:.2f} ms</td><td>{"Pass" if s["within_budget"] else "Over"}</td></tr>')
    return Template(Path(__file__).with_name("landing.html").read_text(encoding="utf-8")).substitute(
        icon=ICON, routes=routes(samples["hybrid"]), rows="".join(rows), archive=ARCHIVE,
        sha256=bench.digest(archive), courses=len(STANDARD), cases=len(reference["starter"]["cases"]),
        scale=f'{scaling["hybrid"]["scaling"][-1]["p95_ms"]:.1f}',
        **{name: d["report"]["outcome"]["settled"] for name, d in samples.items()})


def publish(runs, destination, archive):
    if destination.exists() or destination.is_symlink():
        raise ValueError("choose a new destination directory")
    blob = archive.read_bytes()
    check_archive(BytesIO(blob))
    entries = {}
    with tempfile.TemporaryDirectory(dir=destination.parent) as tmp:
        site = Path(tmp) / "site"
        site.mkdir()
        judge = None
        modules = {}
        for name in PUBLIC:
            data = bench.load_report(runs / f"{name}.json")
            entries[name] = check_public(data, name)
            if judge is None:
                judge = data["judge_sha256"]
            if judge != data["judge_sha256"]:
                raise ValueError("public reports must use the same judge binary")
            for entry in entries[name].values():
                digest = modules.setdefault(entry["name"], entry["sha256"])
                if entry["sha256"] != digest:
                    raise ValueError(f"different builds for {entry['name']}")
            bench.save(site / f"{name}.json", data)
            (site / f"{name}.json").chmod(0o644)
            write_html(data, site / f"{name}.html")
        samples = {}
        for name in ("starter", "hybrid"):
            filename = f"{name}.replay.html"
            samples[name] = replay(runs / filename, entries["reference"][name])
            (site / filename).write_text(player(samples[name]), encoding="utf-8")
        if samples["starter"]["scene"] != samples["hybrid"]["scene"]:
            raise ValueError("replays must share the same initial scene")
        for name, report, seed in (("screen", "orders", 0), ("scatter", "orders", 0),
                                   ("airdrop", "reference", 137), ("crossfire", "reference", 137)):
            filename = f"{name}.replay.html"
            data = replay(runs / filename, entries[report]["starter"], (name, seed, 0))
            (site / filename).write_text(player(data), encoding="utf-8")
        page = landing(entries["reference"], entries["scaling"], samples, blob)
        (site / "index.html").write_text(page, encoding="utf-8")
        (site / ARCHIVE).write_bytes(blob)
        site.rename(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("runs", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--zip", type=Path, required=True)
    args = parser.parse_args()
    try:
        publish(args.runs, args.destination, args.zip)
    except (OSError, ValueError, TypeError, KeyError, StopIteration, zipfile.BadZipFile) as error:
        parser.error(str(error) or "incomplete public release inputs")
    print(args.destination / "index.html")
